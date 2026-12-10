//! 拉线实时避让预览（P1）：拉线 / W 工具画线时，预览走线用 A* 绕开元件，释放后按**同一函数**提交。
//!
//! 分工：
//! * 算法在 `engine::router::route_or_elbow`（纯函数：A* 优先，失败退化 L 形，始终正交）；
//! * 本模块只做交互胶水：收集障碍（排除起点/目标元件，否则引脚落在自身膨胀区内 A* 必失败）、
//!   决定终点（吸附到附近其它元件引脚，否则吸附网格）、按 key 缓存结果；
//! * `net_edit::connect` 在正交模式下新建两端网时调用 [`Editor::avoid_route`] 写入 `net_routes`，
//!   所以"松手后看到的线 == 拖动中看到的预览"。

use std::cell::RefCell;

use crate::app::pin_wire::PIN_DROP_TOL_PX;
use crate::app::types::WireStyle;
use crate::engine::{route_or_elbow, Point, Rect, RouteOptions};
use crate::prelude::*;

/// 交互预览的 A* 扩展上限：远小于批量自动布线的 80k，保证单帧耗时可控；超限即退化为 L 形。
pub const PREVIEW_MAX_EXPANSIONS: usize = 20_000;

/// 缓存 key：(场景签名, 起点, 终点, 终点是否吸附到引脚)。坐标按 0.1 世界单位量化，避免浮点抖动误判。
pub type WireRouteKey = (u64, (i32, i32), (i32, i32), Option<usize>);

/// 单条缓存（拉线同一时刻只有一条预览，无需更大的表）。
pub type WireRouteCache = RefCell<Option<(WireRouteKey, Vec<(f32, f32)>)>>;

/// 世界坐标量化为缓存用整数。
fn quant(p: (f32, f32)) -> (i32, i32) {
    ((p.0 * 10.0).round() as i32, (p.1 * 10.0).round() as i32)
}

impl Editor {
    /// 拉线终点：光标附近若有**其它**元件的引脚则吸附到该引脚（返回其下标），否则吸附到网格。
    ///
    /// 与 `finish_pin_wire` 的落点判定使用同一半径 `PIN_DROP_TOL_PX`，保证预览终点就是实际连接点。
    pub(crate) fn wire_target(&self, from_elem: usize, cursor: (f32, f32)) -> (Option<usize>, (f32, f32)) {
        match self.pin_at(cursor, PIN_DROP_TOL_PX) {
            Some((ei, _, pos)) if ei != from_elem => (Some(ei), pos),
            _ => {
                let g = self.grid();
                (None, ((cursor.0 / g).round() * g, (cursor.1 / g).round() * g))
            }
        }
    }

    /// 拉线障碍：除 `skip` 中元件外所有元件的包围盒。
    ///
    /// 起点/目标元件必须排除：其引脚就在包围盒边上，计入障碍会让端点处于膨胀区而直接失败。
    fn wire_obstacles(&self, skip: &[usize]) -> Vec<(String, Rect)> {
        let scale = self.scene.sheet.scale();
        self.scene
            .elements
            .iter()
            .enumerate()
            .filter(|(i, _)| !skip.contains(i))
            .map(|(_, el)| {
                let (x0, y0, x1, y1) = el.bbox(&self.lib.symbol_for(el), scale);
                (el.id.clone(), Rect::new(x0, y0, x1, y1))
            })
            .collect()
    }

    /// 计算一条避让走线（预览与提交共用）。
    ///
    /// * `from_elem` / `to_elem`：起点、终点所属元件下标（终点悬空时为 `None`），这些元件不作为障碍；
    /// * 返回正交折线，首点 = `from`、末点 = `to`（A* 失败时为 L 形）。
    pub(crate) fn avoid_route(
        &self,
        from_elem: usize,
        from: (f32, f32),
        to_elem: Option<usize>,
        to: (f32, f32),
    ) -> Vec<(f32, f32)> {
        let mut skip = vec![from_elem];
        skip.extend(to_elem);
        let obs = self.wire_obstacles(&skip);
        let refs: Vec<(&str, Rect)> = obs.iter().map(|(id, r)| (id.as_str(), *r)).collect();
        let opts = RouteOptions { grid: self.grid(), max_expansions: PREVIEW_MAX_EXPANSIONS, ..Default::default() };
        route_or_elbow(Point::new(from.0, from.1), Point::new(to.0, to.1), &refs, opts)
            .into_iter()
            .map(|p| (p.x, p.y))
            .collect()
    }

    /// 当前拉线预览折线（无拉线会话时为 `None`）。
    ///
    /// * 45° 模式：沿用 `route_45`（斜走 + 直走），终点跟随原始光标；
    /// * 正交模式：终点吸附（引脚/网格）后做 A* 避让；结果按 key 缓存，光标在同一格内移动不重算。
    pub(crate) fn wire_preview_points(&self) -> Option<Vec<(f32, f32)>> {
        let (from_elem, _, from) = self.wire_from.as_ref()?;
        let cursor = self.hover.unwrap_or(*from);
        if self.wire_style == WireStyle::FortyFive {
            let pts = crate::engine::geom::route_45(Point::new(from.0, from.1), Point::new(cursor.0, cursor.1));
            return Some(pts.into_iter().map(|p| (p.x, p.y)).collect());
        }
        let (to_elem, to) = self.wire_target(*from_elem, cursor);
        let key: WireRouteKey =
            (crate::app::render_cache::scene_signature(&self.scene), quant(*from), quant(to), to_elem);
        if let Some((k, pts)) = self.wire_route_cache.borrow().as_ref() {
            if *k == key {
                return Some(pts.clone());
            }
        }
        let pts = self.avoid_route(*from_elem, *from, to_elem, to);
        *self.wire_route_cache.borrow_mut() = Some((key, pts.clone()));
        Some(pts)
    }
}
