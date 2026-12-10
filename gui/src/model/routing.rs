//! 连线几何：正交路由、线段命中、交叉跳线（crossing hop）。
//!
//! 网表只记录"引脚→网"，几何在这里推导：
//! * 无手动路由时，两个引脚之间走 L 形（水平段 + 竖直段）；
//! * `Scene::net_routes` 记录了手动中点（拖拽过线）时，走"中点偏移"的 3 段正交线；
//! * 不同网的两条正交线**交叉但不相连**——渲染时在交叉处画半圆跳线（junction 才画实心点）。

use std::collections::BTreeMap;

// 拆分后的子模块（行为不变）：障碍空间索引、线段查询（交叉跳线/命中/点线距离）。
// 在此重新导出，保持 `crate::model::routing::xxx` 调用路径不变。
pub use crate::model::obstacle_index::ObstacleIndex;
pub use crate::model::seg_query::{crossing_hops, dist_to_segment, net_at_indexed};
/// 线性版命中测试仅作为索引版的对照基准（测试用）。
#[cfg(test)]
pub use crate::model::seg_query::net_at;

/// 一条正交线段（两端点世界坐标）。
#[derive(Debug, Clone, PartialEq)]
pub struct Seg {
    pub net: String,
    pub a: (f32, f32),
    pub b: (f32, f32),
}

impl Seg {
    pub fn is_horizontal(&self) -> bool {
        (self.a.1 - self.b.1).abs() < 0.5
    }
    pub fn is_vertical(&self) -> bool {
        (self.a.0 - self.b.0).abs() < 0.5
    }
}

/// 一个网的路径点：优先用 `routes`（手动中点）生成 3 段折线，否则 L 形（测试用入口）。
#[allow(dead_code)]
pub fn net_path(a: (f32, f32), b: (f32, f32), route_mid: Option<(f32, f32)>) -> Vec<(f32, f32)> {
    net_path_avoiding(a, b, route_mid, &[])
}

/// 带障碍物避让的路由：
/// * 有手动中点 → 3 段正交（尊重用户走线）；
/// * 无手动中点 → 在"先竖后横/先横后竖"里选不穿元件盒子的那个；
/// * 两个 L 都穿 → 走元件下方的走廊（y = 所有障碍物底边 + 30）。
pub fn net_path_avoiding(
    a: (f32, f32),
    b: (f32, f32),
    route_mid: Option<(f32, f32)>,
    obstacles: &[(f32, f32, f32, f32)],
) -> Vec<(f32, f32)> {
    if let Some(m) = route_mid {
        if (a.0 - b.0).abs() >= (a.1 - b.1).abs() {
            return vec![a, (a.0, m.1), (b.0, m.1), b];
        }
        return vec![a, (m.0, a.1), (m.0, b.1), b];
    }
    if (a.0 - b.0).abs() < 0.5 || (a.1 - b.1).abs() < 0.5 {
        return vec![a, b];
    }
    let v_then_h = vec![a, (a.0, b.1), b];
    let h_then_v = vec![a, (b.0, a.1), b];
    if !path_hits_obstacle(&v_then_h, obstacles) {
        return v_then_h;
    }
    if !path_hits_obstacle(&h_then_v, obstacles) {
        return h_then_v;
    }
    // 都穿：走底部走廊（对每个障碍物集合取最大下沿）
    let corridor = obstacles
        .iter()
        .map(|o| o.3)
        .fold(a.1.max(b.1), f32::max)
        + 30.0;
    vec![a, (a.0, corridor), (b.0, corridor), b]
}

/// 引脚引出的小尾巴长度（px）：先垂直离开器件，再拐弯，走线更规范。
pub const PIN_STUB: f32 = 24.0;

/// 批量版本的路由（走空间索引，逐对零分配）。
///
/// 自动路由时先沿引脚外法线走 `PIN_STUB`，再在两个"引出点"之间做避让路由；
/// 手动路由（拖拽过的线）直接按用户中点走，不再加小尾巴。
#[allow(clippy::too_many_arguments)] // 纯几何内核：参数都是标量/只读表，打包成结构体反而掩盖调用点语义
pub fn route_pair_indexed(
    a: (f32, f32),
    b: (f32, f32),
    dir_a: (f32, f32),
    dir_b: (f32, f32),
    mid: Option<(f32, f32)>,
    index: &ObstacleIndex<'_>,
    skip_a: &str,
    skip_b: &str,
) -> Vec<(f32, f32)> {
    if mid.is_some() {
        return route_core(a, b, mid, index, skip_a, skip_b);
    }
    // 共线且距离很短：直连（小尾巴会互相"顶回来"，画出来是绕圈）
    let same_y = (a.1 - b.1).abs() < 0.5;
    let same_x = (a.0 - b.0).abs() < 0.5;
    if same_y && (b.0 - a.0).abs() <= PIN_STUB * 2.0 {
        return vec![a, b];
    }
    if same_x && (b.1 - a.1).abs() <= PIN_STUB * 2.0 {
        return vec![a, b];
    }
    let a2 = (a.0 + dir_a.0 * PIN_STUB, a.1 + dir_a.1 * PIN_STUB);
    let b2 = (b.0 + dir_b.0 * PIN_STUB, b.1 + dir_b.1 * PIN_STUB);
    let core = route_core(a2, b2, None, index, skip_a, skip_b);
    let mut path: Vec<(f32, f32)> = Vec::with_capacity(core.len() + 5);
    path.push(a);
    for p in core {
        if path.last().map(|l| (l.0 - p.0).abs() < 0.5 && (l.1 - p.1).abs() < 0.5).unwrap_or(false) {
            continue;
        }
        path.push(p);
    }
    path.push(b);
    path
}

fn route_core(
    a: (f32, f32),
    b: (f32, f32),
    mid: Option<(f32, f32)>,
    index: &ObstacleIndex<'_>,
    skip_a: &str,
    skip_b: &str,
) -> Vec<(f32, f32)> {
    if let Some(m) = mid {
        if (a.0 - b.0).abs() >= (a.1 - b.1).abs() {
            return vec![a, (a.0, m.1), (b.0, m.1), b];
        }
        return vec![a, (m.0, a.1), (m.0, b.1), b];
    }
    if (a.0 - b.0).abs() < 0.5 || (a.1 - b.1).abs() < 0.5 {
        return vec![a, b];
    }
    let v_then_h = vec![a, (a.0, b.1), b];
    if !index.hits(&v_then_h, skip_a, skip_b) {
        return v_then_h;
    }
    let h_then_v = vec![a, (b.0, a.1), b];
    if !index.hits(&h_then_v, skip_a, skip_b) {
        return h_then_v;
    }
    let corridor = index.max_bottom.max(a.1).max(b.1) + 30.0;
    vec![a, (a.0, corridor), (b.0, corridor), b]
}

/// 正交路径是否穿过任一障碍物盒子（世界坐标，含 2px 余量）。
pub fn path_hits_obstacle(path: &[(f32, f32)], obstacles: &[(f32, f32, f32, f32)]) -> bool {
    let pad = 2.0;
    for w in path.windows(2) {
        let ((x0, y0), (x1, y1)) = (w[0], w[1]);
        for &(ox0, oy0, ox1, oy1) in obstacles {
            let (ox0, oy0, ox1, oy1) = (ox0 - pad, oy0 - pad, ox1 + pad, oy1 + pad);
            if (y0 - y1).abs() < 0.5 {
                // 水平段
                let (lo, hi) = (x0.min(x1), x0.max(x1));
                if y0 > oy0 && y0 < oy1 && hi > ox0 && lo < ox1 {
                    return true;
                }
            } else {
                let (lo, hi) = (y0.min(y1), y0.max(y1));
                if x0 > ox0 && x0 < ox1 && hi > oy0 && lo < oy1 {
                    return true;
                }
            }
        }
    }
    false
}

/// 由路径点生成线段（去掉零长度段）。
pub fn path_segments(net: &str, pts: &[(f32, f32)]) -> Vec<Seg> {
    let mut out = Vec::new();
    for w in pts.windows(2) {
        let (a, b) = (w[0], w[1]);
        if (a.0 - b.0).abs() < 0.5 && (a.1 - b.1).abs() < 0.5 {
            continue;
        }
        out.push(Seg { net: net.to_string(), a, b });
    }
    out
}

/// 场景所有网的线段（按网名排序，保证可复现）。
/// 整个场景的走线（建障碍表/引脚坐标与朝向表 + 全量路由）。画布底图、叠加层、命中测试共用这一份，
/// GUI 侧再按场景签名缓存（`Editor::segs_shared`）。MCU 无组件包时用内置方块符号兜底。
pub fn scene_segments(scene: &crate::model::Scene, lib: &crate::model::Library) -> Vec<Seg> {
    let scale = scene.sheet.scale();
    let mut obstacles: Vec<Obstacle<'_>> = Vec::with_capacity(scene.elements.len());
    let mut pins: BTreeMap<String, (f32, f32)> = BTreeMap::new();
    let mut pin_dirs: BTreeMap<String, (f32, f32)> = BTreeMap::new();
    for el in &scene.elements {
        let sym: std::borrow::Cow<'_, crate::model::Symbol> = match lib.symbol_ref(el) {
            Some(s) => std::borrow::Cow::Borrowed(s),
            None => std::borrow::Cow::Owned(crate::model::library::builtin_mcu_symbol(&el.id)),
        };
        obstacles.push((el.id.as_str(), el.bbox(&sym, scale)));
        for p in &sym.pins {
            let key = format!("{}.{}", el.id, p.id);
            if let Some(d) = el.pin_dir(&sym, &p.id) {
                pin_dirs.insert(key.clone(), d);
            }
            pins.insert(key, el.pin_world(&sym, &p.id, scale).unwrap_or((0.0, 0.0)));
        }
    }
    all_segments(&scene.nets, &scene.net_routes, &scene.net_trunks, &obstacles, &pins, &pin_dirs, &scene.wire_45)
}

pub fn all_segments(
    nets: &BTreeMap<String, Vec<String>>,
    routes: &BTreeMap<String, Vec<(f32, f32)>>,
    trunks: &BTreeMap<String, crate::engine::Trunk>,
    obstacles: &[Obstacle<'_>],
    pins: &BTreeMap<String, (f32, f32)>,
    pin_dirs: &BTreeMap<String, (f32, f32)>,
    diagonal_nets: &std::collections::BTreeSet<String>,
) -> Vec<Seg> {
    let mut out = Vec::new();
    let index = ObstacleIndex::new(obstacles);
    for (net, refs) in nets {
        // 多端网（≥3 引脚）有主干记录：按"主干 + 垂直分支"渲染（engine::topology），不再逐对串联。
        // 引脚坐标缺失的引用直接跳过；可用引脚不足 2 个时回退到逐对路由。
        if refs.len() >= 3 {
            if let Some(trunk) = trunks.get(net) {
                let pts: Vec<crate::engine::Point> =
                    refs.iter().filter_map(|r| pins.get(r)).map(|p| crate::engine::Point::new(p.0, p.1)).collect();
                if pts.len() >= 2 {
                    let layout = crate::engine::trunk_branch(&pts, *trunk);
                    let to_xy = |v: &[crate::engine::Point]| v.iter().map(|p| (p.x, p.y)).collect::<Vec<_>>();
                    out.extend(path_segments(net, &to_xy(&layout.trunk)));
                    for b in &layout.branches {
                        out.extend(path_segments(net, &to_xy(b)));
                    }
                    continue;
                }
            }
        }
        let waypoints = routes.get(net).cloned();
        for (i, pair) in refs.windows(2).enumerate() {
            let (Some(a), Some(b)) = (pins.get(&pair[0]), pins.get(&pair[1])) else {
                continue;
            };
            let skip_a = pair[0].split('.').next().unwrap_or_default();
            let skip_b = pair[1].split('.').next().unwrap_or_default();
            let da = pin_dirs.get(&pair[0]).copied().unwrap_or((0.0, 0.0));
            let db = pin_dirs.get(&pair[1]).copied().unwrap_or((0.0, 0.0));
            let path = if i == 0 {
                match &waypoints {
                    // 多拐点手动路由：直接按存储的折线渲染（45° 网保留斜段，其余正交化）
                    Some(w) if w.len() >= 2 => {
                        if diagonal_nets.contains(net) {
                            w.clone()
                        } else {
                            orthogonalize(w)
                        }
                    }
                    Some(w) if w.len() == 1 => route_pair_indexed(*a, *b, da, db, Some(w[0]), &index, skip_a, skip_b),
                    _ => route_pair_indexed(*a, *b, da, db, None, &index, skip_a, skip_b),
                }
            } else {
                route_pair_indexed(*a, *b, da, db, None, &index, skip_a, skip_b)
            };
            out.extend(path_segments(net, &path));
        }
    }
    out
}

/// 把任意折线正交化：相邻两点不共线时插入一个拐点（默认 (前点.x, 后点.y)），
/// 再合并共线/重复点。这样"斜着拖拐点"也能得到合法正交走线。
#[allow(dead_code)] // 兼容旧调用；新代码统一走 engine
pub fn orthogonalize(points: &[(f32, f32)]) -> Vec<(f32, f32)> {
    let pts: Vec<crate::engine::Point> = points.iter().map(|p| crate::engine::Point::new(p.0, p.1)).collect();
    crate::engine::orthogonalize(&pts)
        .into_iter()
        .map(|p| (p.x, p.y))
        .collect()
}

/// 轴对齐包围盒 `(x0, y0, x1, y1)`（世界坐标）。
pub type BBox = (f32, f32, f32, f32);
/// 路由障碍：(元件 id, 包围盒)。
pub type Obstacle<'a> = (&'a str, BBox);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn net_path_is_orthogonal() {
        let p = net_path((0.0, 0.0), (100.0, 60.0), None);
        assert_eq!(p, vec![(0.0, 0.0), (0.0, 60.0), (100.0, 60.0)]);
        let p = net_path((0.0, 0.0), (0.0, 60.0), None);
        assert_eq!(p.len(), 2, "同 x 直接竖线");
        let p = net_path((0.0, 0.0), (100.0, 0.0), None);
        assert_eq!(p.len(), 2, "同 y 直接横线");
    }

    #[test]
    fn route_mid_makes_three_segments_on_long_axis() {
        let p = net_path((0.0, 0.0), (200.0, 40.0), Some((100.0, 80.0)));
        assert_eq!(p.len(), 4, "手动中点应生成 3 段");
        assert_eq!(p[1], (0.0, 80.0), "横向长的网 → 水平主干在 mid.y");
        let p = net_path((0.0, 0.0), (40.0, 200.0), Some((100.0, 80.0)));
        assert_eq!(p[1], (100.0, 0.0), "竖向长的网 → 竖直主干在 mid.x");
    }

    #[test]
    fn routing_avoids_element_boxes_or_takes_corridor() {
        // 障碍挡住"先竖后横"的竖线（x=a.x=0），但不挡"先横后竖"的横线（y=a.y=0）
        let obstacle = vec![(-10.0, 20.0, 10.0, 80.0)];
        let p = net_path_avoiding((0.0, 0.0), (100.0, 100.0), None, &obstacle);
        assert_eq!(p, vec![(0.0, 0.0), (100.0, 0.0), (100.0, 100.0)], "应选不穿元件的 L：{p:?}");

        // 两个 L 都穿：走底部走廊（y = 障碍底边 + 30）
        let both = vec![(-10.0, 20.0, 10.0, 80.0), (20.0, -10.0, 80.0, 10.0)];
        let p = net_path_avoiding((0.0, 0.0), (100.0, 100.0), None, &both);
        assert_eq!(p.len(), 4, "走廊路由应有 4 点：{p:?}");
        assert!((p[1].1 - 130.0).abs() < 1e-3, "走廊 y 应在障碍下方：{p:?}");
    }

    #[test]
    fn bucketed_crossings_match_bruteforce() {
        let mut segs = Vec::new();
        for k in 0..40 {
            let y = k as f32 * 17.0;
            segs.push(Seg { net: format!("H{k}"), a: (0.0, y), b: (600.0, y) });
            let x = k as f32 * 13.0;
            segs.push(Seg { net: format!("V{k}"), a: (x, 0.0), b: (x, 700.0) });
        }
        let fast = crossing_hops(&segs);
        // 暴力对照
        let mut brute = Vec::new();
        for h in segs.iter().filter(|s| s.is_horizontal()) {
            for v in segs.iter().filter(|s| s.is_vertical()) {
                if h.net == v.net {
                    continue;
                }
                let (hy, hx0, hx1) = (h.a.1, h.a.0.min(h.b.0), h.a.0.max(h.b.0));
                let (vx, vy0, vy1) = (v.a.0, v.a.1.min(v.b.1), v.a.1.max(v.b.1));
                if vx > hx0 + 1.5 && vx < hx1 - 1.5 && hy > vy0 + 1.5 && hy < vy1 - 1.5 {
                    brute.push((vx, hy));
                }
            }
        }
        brute.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.total_cmp(&b.0)));
        brute.dedup_by(|a, b| (a.0 - b.0).abs() < 0.5 && (a.1 - b.1).abs() < 0.5);
        assert_eq!(fast, brute, "分桶结果应与暴力一致");
    }

    /// 二维分桶等价性：短线段散布（含负坐标、恰在格子边界、同网交叉）与暴力结果逐点一致。
    #[test]
    fn grid_bucketed_crossings_match_bruteforce_on_scattered_segments() {
        let mut seed: u32 = 0x9E37_79B9;
        let mut rnd = |m: f32| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            (seed % 10_000) as f32 / 10_000.0 * m
        };
        let mut segs = Vec::new();
        for k in 0..600 {
            let net = format!("N{}", k % 150);
            let (x, y) = (rnd(3000.0) - 500.0, rnd(3000.0) - 500.0);
            let len = 20.0 + rnd(300.0);
            if k % 2 == 0 {
                segs.push(Seg { net, a: (x, y), b: (x + len, y) });
            } else {
                segs.push(Seg { net, a: (x, y), b: (x, y + len) });
            }
        }
        // 恰落在格子边界上的线
        segs.push(Seg { net: "EH".into(), a: (-100.0, 50.0), b: (200.0, 50.0) });
        segs.push(Seg { net: "EV".into(), a: (100.0, -50.0), b: (100.0, 150.0) });
        segs.push(Seg { net: "EV2".into(), a: (0.0, 0.0), b: (0.0, 100.0) });
        let fast = crossing_hops(&segs);
        let mut brute = Vec::new();
        for h in segs.iter().filter(|s| s.is_horizontal()) {
            for v in segs.iter().filter(|s| s.is_vertical()) {
                if h.net == v.net {
                    continue;
                }
                let (hy, hx0, hx1) = (h.a.1, h.a.0.min(h.b.0), h.a.0.max(h.b.0));
                let (vx, vy0, vy1) = (v.a.0, v.a.1.min(v.b.1), v.a.1.max(v.b.1));
                if vx > hx0 + 1.5 && vx < hx1 - 1.5 && hy > vy0 + 1.5 && hy < vy1 - 1.5 {
                    brute.push((vx, hy));
                }
            }
        }
        brute.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.total_cmp(&b.0)));
        brute.dedup_by(|a, b| (a.0 - b.0).abs() < 0.5 && (a.1 - b.1).abs() < 0.5);
        assert!(brute.len() > 20, "测试数据应包含足够多交叉：{}", brute.len());
        assert!(brute.contains(&(100.0, 50.0)) && brute.contains(&(0.0, 50.0)), "格子边界交叉应被检出");
        assert_eq!(fast, brute, "二维分桶结果应与暴力一致");
    }

    #[test]
    fn crossing_hops_detects_only_inner_crossings() {
        let segs = vec![
            Seg { net: "A".into(), a: (0.0, 50.0), b: (100.0, 50.0) },
            Seg { net: "B".into(), a: (50.0, 0.0), b: (50.0, 100.0) },
            // 端点相交不算交叉
            Seg { net: "C".into(), a: (100.0, 50.0), b: (150.0, 50.0) },
            Seg { net: "D".into(), a: (100.0, 50.0), b: (100.0, 100.0) },
        ];
        let hops = crossing_hops(&segs);
        assert_eq!(hops, vec![(50.0, 50.0)], "只应有一条内部交叉");
    }

    #[test]
    fn segment_distance_and_net_hit() {
        let segs = vec![Seg { net: "N1".into(), a: (0.0, 0.0), b: (100.0, 0.0) }];
        assert!((dist_to_segment((50.0, 10.0), (0.0, 0.0), (100.0, 0.0)) - 10.0).abs() < 1e-3);
        assert_eq!(net_at(&segs, (50.0, 4.0), 5.0), Some("N1".into()));
        assert_eq!(net_at(&segs, (50.0, 40.0), 5.0), None);
        assert_eq!(net_at(&segs, (150.0, 0.0), 5.0), None, "端点外不算命中");
    }
}
