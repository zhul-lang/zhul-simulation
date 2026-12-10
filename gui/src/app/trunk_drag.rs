//! 多端网主干编辑（P1-4，app 胶水层）：算法在 `engine/topology.rs`，本模块只做交互。
//!
//! * 并网后网达到 ≥3 引脚且尚无主干 → [`Editor::ensure_trunk`] 按引脚分布自动建主干（与网表同一步撤销）；
//! * 选中多端网后按在**主干**上拖动 → 只改主干垂直方向坐标 `coord`（吸附网格），引脚与分支自动跟随；
//! * 按在**分支**上拖动 → 不改任何几何（分支由主干位置唯一决定），避免写入无效的手动走线；
//! * 生命周期与两端网拖段一致：屏幕像素死区 → 预览 → 释放提交一步撤销（单网 `UndoCmd::Trunk`，
//!   与被推开的邻居合成 `Group`，见 `app/shove_drag.rs`）→ Esc 回快照。

use crate::app::commands::UndoCmd;
use crate::app::editor::Editor;
use crate::engine::{auto_trunk, trunk_branch, Point, Trunk, TrunkAxis, TrunkLayout};

/// 主干命中半径（屏幕像素）：与网命中的 7px 一致，按 zoom 换算到世界坐标。
pub const TRUNK_GRAB_TOL_PX: f32 = 7.0;

impl Editor {
    /// 网是否按"主干 + 分支"渲染：≥3 引脚且有主干记录（与 `model/routing.rs::all_segments` 的判定一致）。
    pub(crate) fn is_trunk_net(&self, net: &str) -> bool {
        self.scene.nets.get(net).map(|r| r.len() >= 3).unwrap_or(false) && self.scene.net_trunks.contains_key(net)
    }

    /// 网当前的主干定义与布局；不是主干网或可用引脚不足 2 个时返回 `None`。
    pub(crate) fn trunk_layout(&self, net: &str) -> Option<(Trunk, TrunkLayout)> {
        if !self.is_trunk_net(net) {
            return None;
        }
        let t = *self.scene.net_trunks.get(net)?;
        let pts = self.net_pin_points(net);
        if pts.len() < 2 {
            return None;
        }
        Some((t, trunk_branch(&pts, t)))
    }

    /// 网内所有可解析引脚的世界坐标（顺序与网表一致；坐标缺失的引用跳过）。
    fn net_pin_points(&self, net: &str) -> Vec<Point> {
        self.scene
            .nets
            .get(net)
            .map(|refs| refs.iter().filter_map(|r| self.pin_world_ref(r)).map(|p| Point::new(p.0, p.1)).collect())
            .unwrap_or_default()
    }

    /// 按下点 `w`（世界坐标）是否落在主干上：是则返回按下时的主干快照（拖动基准）。
    pub(crate) fn trunk_grab(&self, net: &str, w: (f32, f32)) -> Option<Trunk> {
        let (t, l) = self.trunk_layout(net)?;
        if l.trunk.len() < 2 {
            return None; // 所有引脚投影重合：主干退化，没有可拖的线
        }
        let (a, b) = ((l.trunk[0].x, l.trunk[0].y), (l.trunk[1].x, l.trunk[1].y));
        let d = crate::model::routing::dist_to_segment(w, a, b);
        (d <= TRUNK_GRAB_TOL_PX / self.zoom).then_some(t)
    }

    /// 拖动预览：以按下时主干 `t0` 为基准，加上垂直于主干方向的位移并吸附网格（幂等，不累积误差）。
    ///
    /// 水平主干只看光标 y 位移，竖直主干只看 x 位移；沿主干方向的位移被忽略（主干端点由引脚投影决定）。
    pub(crate) fn preview_trunk(&mut self, net: &str, t0: Trunk, press_w: (f32, f32), cur_w: (f32, f32)) -> f32 {
        let g = self.grid();
        let d = match t0.axis {
            TrunkAxis::Horizontal => cur_w.1 - press_w.1,
            TrunkAxis::Vertical => cur_w.0 - press_w.0,
        };
        let coord = ((t0.coord + d) / g).round() * g;
        self.scene.net_trunks.insert(net.to_string(), Trunk { axis: t0.axis, coord });
        coord
    }

    /// Esc：主干回到按下时快照。
    pub(crate) fn restore_trunk(&mut self, net: &str, t0: Trunk) {
        self.scene.net_trunks.insert(net.to_string(), t0);
    }

    /// 释放：主干确实变化时生成一步撤销。
    ///
    /// 用单网的 `UndoCmd::Trunk` 而不是整体 `Wiring` 快照：拖主干时可能同时推开邻居走线，
    /// 二者要合进同一个 `Group`；整体快照回滚时会把同组 `Route` 的恢复结果再覆盖掉。
    pub(crate) fn trunk_cmd(&self, net: &str, t0: Trunk) -> Option<UndoCmd> {
        let after = self.scene.net_trunks.get(net).copied();
        if after == Some(t0) {
            return None; // 拖回原位：几何零变化，不写撤销
        }
        Some(UndoCmd::Trunk { net: net.to_string(), before: Some(t0), after })
    }

    /// 并网后补主干：网 ≥3 引脚且尚无主干时，按引脚分布自动建一条（`engine::auto_trunk`）。
    ///
    /// 同时移除该网旧的两端手动走线：它只作用于首对引脚，主干建立后不再参与渲染，留着只会成为脏数据。
    /// 调用方负责在 `commit_wiring` 之前调用，使主干与网表变化同属一步撤销。
    pub(crate) fn ensure_trunk(&mut self, net: &str) {
        if self.scene.nets.get(net).map(|r| r.len() < 3).unwrap_or(true) || self.scene.net_trunks.contains_key(net) {
            return;
        }
        let pts = self.net_pin_points(net);
        if pts.len() < 2 {
            return;
        }
        let t = auto_trunk(&pts, self.grid());
        self.scene.net_trunks.insert(net.to_string(), t);
        self.scene.net_routes.remove(net);
    }
}
