//! 拖线推挤（app 胶水层）：按下时给邻居网拍快照，拖动中以快照为基准调用 `engine::shove_cascade`
//! （级联：被推开的线继续推它碰到的线，最多 [`SHOVE_MAX_DEPTH`] 波），
//! 释放时把被推的网与被拖网合成一步撤销，Esc 全部回快照。算法本身在 `engine/shove.rs`。
//!
//! 可被推的邻居分两类：
//! * **两端网且非 45° 网**：整条折线参与级联推挤，结果写回 `net_routes`；
//!   多端网的手动折线只作用于首对引脚（`model/routing.rs::all_segments`），写入整条折线会改变其语义，所以不在此列；
//! * **多端网主干**（P1 多端网推挤）：主干只有一段且完全由 `Trunk.coord` 描述，
//!   被推时只平移 `coord`（`engine::segment_shift`），分支由 `trunk_branch` 随之重算，引脚不动。
//!   主干只被**被拖线本身**推（单波），不参与级联：主干移动会同时改变所有分支，
//!   级联下去影响面过大，且很难保证确定性。
//!
//! 被拖的既可以是两端网折线，也可以是多端网主干（`drag.rs` 把主干新线段作为 `moved` 传入）。

use crate::app::commands::UndoCmd;
use crate::app::editor::Editor;
use crate::engine::{segment_shift, shove_cascade, Point, ShoveParams, Trunk};

/// 级联推挤的最大波数（交互耗时上限）。1 = 只推直接挡路的邻居；4 足以覆盖常见的密排总线式走线，
/// 更深的连锁在原理图里少见，且每波都要对全部未锁定邻居做一次单遍推挤。
pub(crate) const SHOVE_MAX_DEPTH: usize = 4;

/// 两端网快照条目：(网名, 按下时存储的手动走线, 按下时的实际折线)
pub(crate) type RouteSnap = (String, Option<Vec<(f32, f32)>>, Vec<(f32, f32)>);

/// 多端网主干快照条目：(网名, 按下时的主干定义, 按下时的主干线段两端)
pub(crate) type TrunkSnap = (String, Trunk, (Point, Point));

/// 推挤快照：按下时拍下，拖动全程以它为基准（幂等，不累积误差）。
#[derive(Default, Clone)]
pub(crate) struct ShoveSnap {
    /// 可被级联推挤的两端网
    pub routes: Vec<RouteSnap>,
    /// 可被平移的多端网主干
    pub trunks: Vec<TrunkSnap>,
}

impl ShoveSnap {
    /// 没有任何可推的邻居（端点拖拽 / 按在分支上时为空快照）。
    pub(crate) fn is_empty(&self) -> bool {
        self.routes.is_empty() && self.trunks.is_empty()
    }
}

impl Editor {
    /// 拍下可被推挤的邻居网（不含被拖网本身）。
    pub(crate) fn shove_snapshot(&self, dragged: &str) -> ShoveSnap {
        let segs = self.segs_shared();
        let mut by: std::collections::BTreeMap<&str, Vec<(f32, f32)>> = std::collections::BTreeMap::new();
        for s in segs.iter() {
            if s.net == dragged || self.scene.wire_45.contains(&s.net) {
                continue;
            }
            if self.scene.nets.get(&s.net).map(|r| r.len() != 2).unwrap_or(true) {
                continue;
            }
            // 把同一网的连续线段拼成一条折线（首尾相接的段只追加终点）
            let v = by.entry(s.net.as_str()).or_default();
            let joined = v.last().map(|l| (l.0 - s.a.0).abs() < 0.5 && (l.1 - s.a.1).abs() < 0.5).unwrap_or(false);
            if !joined {
                v.push(s.a);
            }
            v.push(s.b);
        }
        let routes = by
            .into_iter()
            .map(|(n, pts)| (n.to_string(), self.scene.net_routes.get(n).cloned(), pts))
            .collect();
        // 多端网主干：只收主干未退化（两点）的网；BTreeMap 迭代保证顺序确定
        let trunks = self
            .scene
            .net_trunks
            .keys()
            .filter(|n| n.as_str() != dragged)
            .filter_map(|n| {
                let (t, l) = self.trunk_layout(n)?;
                (l.trunk.len() == 2).then(|| (n.clone(), t, (l.trunk[0], l.trunk[1])))
            })
            .collect();
        ShoveSnap { routes, trunks }
    }

    /// 所有邻居回到快照（只动确实变了的）。
    pub(crate) fn restore_shove(&mut self, snap: &ShoveSnap) {
        for (net, before, _) in &snap.routes {
            if self.scene.net_routes.get(net) != before.as_ref() {
                match before {
                    Some(p) => {
                        self.scene.net_routes.insert(net.clone(), p.clone());
                    }
                    None => {
                        self.scene.net_routes.remove(net);
                    }
                }
            }
        }
        for (net, t0, _) in &snap.trunks {
            if self.scene.net_trunks.get(net) != Some(t0) {
                self.scene.net_trunks.insert(net.clone(), *t0);
            }
        }
    }

    /// 以快照为基准重新推挤（幂等）：先全部回快照，再写入本次被推开的邻居。
    ///
    /// `moved` 是被拖网当前的折线（两端网）或主干线段（多端网）。返回被推的网数（走线 + 主干）。
    pub(crate) fn apply_shove(&mut self, snap: &ShoveSnap, moved: &[(f32, f32)]) -> usize {
        self.restore_shove(snap);
        if snap.is_empty() || moved.len() < 2 {
            return 0;
        }
        let grid = self.grid();
        let params = ShoveParams { clearance: grid, grid };
        let moved: Vec<Point> = moved.iter().map(|p| Point::new(p.0, p.1)).collect();
        let others: Vec<(String, Vec<Point>)> = snap
            .routes
            .iter()
            .map(|(n, _, pts)| (n.clone(), pts.iter().map(|p| Point::new(p.0, p.1)).collect()))
            .collect();
        // 级联推挤：分波推开，被推过的网锁定不回推（防循环），深度受 SHOVE_MAX_DEPTH 限制
        let res = shove_cascade(&moved, &others, params, SHOVE_MAX_DEPTH);
        for r in &res {
            self.scene.net_routes.insert(r.net.clone(), r.points.iter().map(|p| (p.x, p.y)).collect());
        }
        // 主干：单波，只被被拖线推；返回值已吸附网格，直接写回 coord
        let mut pushed_trunks = 0;
        for (net, t0, seg) in &snap.trunks {
            if let Some(c) = segment_shift(*seg, &moved, params) {
                if (c - t0.coord).abs() > f32::EPSILON {
                    self.scene.net_trunks.insert(net.clone(), Trunk { axis: t0.axis, coord: c });
                    pushed_trunks += 1;
                }
            }
        }
        res.len() + pushed_trunks
    }

    /// 被推网的撤销命令（与被拖网合成一个 Group）：走线用 `Route`，主干用单网 `Trunk`。
    pub(crate) fn shove_cmds(&self, snap: &ShoveSnap) -> Vec<UndoCmd> {
        let routes = snap.routes.iter().filter_map(|(net, before, _)| {
            let after = self.scene.net_routes.get(net).cloned();
            (after != *before).then(|| UndoCmd::Route { net: net.clone(), before: before.clone(), after })
        });
        let trunks = snap.trunks.iter().filter_map(|(net, t0, _)| {
            let after = self.scene.net_trunks.get(net).copied();
            (after != Some(*t0)).then(|| UndoCmd::Trunk { net: net.clone(), before: Some(*t0), after })
        });
        routes.chain(trunks).collect()
    }

    /// 被拖主干当前的线段（作为推挤的 `moved`）；主干退化时为空。
    pub(crate) fn trunk_segment(&self, net: &str) -> Vec<(f32, f32)> {
        match self.trunk_layout(net) {
            Some((_, l)) if l.trunk.len() == 2 => l.trunk.iter().map(|p| (p.x, p.y)).collect(),
            _ => Vec::new(),
        }
    }
}
