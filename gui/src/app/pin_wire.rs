//! 选择工具下从引脚直接拉线（EDA 习惯：按在引脚端点上拖动 = 拉出新连线）。
//!
//! 生命周期走统一拖拽状态机（`app/drag.rs`，`DragKind::Wire`）：
//! * 按下引脚：只选中所属元件，几何零变化；
//! * 越过屏幕像素死区：显示连线预览（复用 `wire_from` 预览通道）；
//! * 松在另一元件的引脚上：`connect` 建网/并网（`commit_wiring` 保证一步一撤销）；
//! * 松在空白 / 同一元件：不改网表；Esc：取消预览。
//!
//! 命中优先级在 `interaction.rs`（手柄 > 标签 > Alt 引脚 > 拉线起点 > 线 > 元件）。

use crate::app::events::EditorEvent;
use crate::app::types::{Drag, DragKind, DragSession};
use crate::prelude::*;

/// 拉线起点命中半径（屏幕像素）：小于连线工具的 14px，元件本体仍可抓取拖动。
pub const PIN_START_TOL_PX: f32 = 8.0;
/// 拉线落点吸附半径（屏幕像素），与连线工具一致。
pub const PIN_DROP_TOL_PX: f32 = 14.0;

/// 拉线起点：(元件下标, 引脚 id, 引脚世界坐标)。
pub type PinStart = (usize, String, (f32, f32));

impl Editor {
    /// 在引脚上按下：选中元件并建立拉线会话（不改几何）。
    pub(crate) fn begin_pin_wire(&mut self, from: PinStart, s: (f32, f32), w: (f32, f32), cx: &mut Context<Self>) {
        self.selected = vec![from.0];
        self.selected_nets.clear();
        self.selected_bus = None;
        let id = self.scene.elements.get(from.0).map(|e| e.id.clone()).unwrap_or_default();
        self.status = format!("引脚 {id}·{}：拖动拉出连线", from.1);
        let mut d = Drag::new(DragKind::Wire, s, w);
        d.pin = Some(from);
        self.drag_session = Some(DragSession::Element(d));
        cx.emit(EditorEvent::SelectionChanged(1));
    }

    /// 引脚所属的网名（悬空引脚为空）。
    pub(crate) fn nets_of_pin(&self, elem: usize, pin: &str) -> Vec<String> {
        let Some(el) = self.scene.elements.get(elem) else { return Vec::new() };
        let r = format!("{}.{pin}", el.id);
        self.scene.nets.iter().filter(|(_, refs)| refs.contains(&r)).map(|(n, _)| n.clone()).collect()
    }

    /// 释放：落在其它元件引脚上则连线（一步撤销），否则不改网表。
    pub(crate) fn finish_pin_wire(&mut self, from: PinStart, release: (f32, f32), cx: &mut Context<Self>) {
        match self.pin_at(release, PIN_DROP_TOL_PX) {
            Some((ei, pin, _)) if ei != from.0 => self.connect((from.0, from.1), (ei, pin), cx),
            Some(_) => self.status = "同一元件内两引脚相连：暂不支持（请跨元件连线）".into(),
            None => self.status = "未落在引脚上：未连线".into(),
        }
    }
}
