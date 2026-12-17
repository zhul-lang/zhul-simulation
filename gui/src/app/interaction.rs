//! 画布交互状态机（纯决策层）：命中优先级 + 拖拽意图分类。
//!
//! `input.rs` 只负责"取候选 → 问 resolve/classify → 执行动作"，
//! 优先级与意图规则集中在这里，可单测，避免特例散落在鼠标分支里。
//!
//! 命中优先级（EDA 习惯）：
//! 1. 手柄（拐点/段中点/端点）
//! 2. 网名标签（文字是独立对象）
//! 3. 引脚
//! 4. 线（5px 内；贴器件的线也能抓）
//! 5. 元件本体
//! 6. 空白 → 框选

use crate::app::types::{Tool, WireGrab};

/// 一次点击的候选命中（由画布各命中函数分别给出，未命中为 None）。
#[derive(Debug, Default, Clone)]
pub struct HitCandidates {
    pub handle: Option<(String, WireGrab)>,
    pub label: Option<String>,
    pub pin: Option<(String, String)>,
    /// 可作为拉线起点的引脚（任意引脚，含未连网的）：(元件下标, 引脚 id, 世界坐标)
    pub pin_start: Option<(usize, String, (f32, f32))>,
    /// 拉线起点引脚已属于的网（为空 = 悬空引脚）
    pub pin_start_nets: Vec<String>,
    pub wire: Option<String>,
    pub element: Option<usize>,
    pub bus: Option<usize>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum HitTarget {
    Handle(String, WireGrab),
    NetLabel(String),
    Pin { net: String, pin_ref: String },
    PinStart { elem: usize, pin: String, pos: (f32, f32) },
    Wire(String),
    Element(usize),
    Bus(usize),
    Empty,
}

pub fn resolve(c: HitCandidates) -> HitTarget {
    if let Some((net, grab)) = c.handle {
        return HitTarget::Handle(net, grab);
    }
    if let Some(net) = c.label {
        return HitTarget::NetLabel(net);
    }
    if let Some((net, pin_ref)) = c.pin {
        return HitTarget::Pin { net, pin_ref };
    }
    if let Some((elem, pin, pos)) = c.pin_start {
        // 线从无关引脚上经过时，点线 = 选线；引脚就是该线自己的端点（同网）时才从引脚拉分支
        let joins_wire = c.wire.as_ref().map(|w| c.pin_start_nets.contains(w)).unwrap_or(true);
        if joins_wire {
            return HitTarget::PinStart { elem, pin, pos };
        }
    }
    if let Some(net) = c.wire {
        return HitTarget::Wire(net);
    }
    if let Some(i) = c.element {
        return HitTarget::Element(i);
    }
    if let Some(i) = c.bus {
        return HitTarget::Bus(i);
    }
    HitTarget::Empty
}

#[derive(Debug, Clone, Copy, Default)]
pub struct InputMods {
    pub alt: bool,
    #[allow(dead_code)]
    pub shift: bool,
    pub double_click: bool,
    /// 双击的线是否已经是当前选中网（双击线=重命名；双击未选中线=普通拖线）
    pub wire_selected: bool,
}

/// 拖拽/点击意图。
#[derive(Debug, Clone, PartialEq)]
pub enum Intent {
    /// 断开该引脚的连线（Alt+点击引脚）
    DetachPin { net: String, pin_ref: String },
    /// 重命名网（双击网名标签）
    RenameNet(String),
    /// 拖线：有 grab 表示抓了手柄，None 表示抓线本体（按命中点自动判段/拐点）
    DragWire { net: String, grab: Option<WireGrab> },
    /// 拖动网名标签：沿所属导线滑动（点一下 = 选中该网）
    DragLabel(String),
    /// 点引脚（连线工具下 = 起点/终点；选择工具下 = 选中元件）
    Pin { net: String, pin_ref: String },
    /// 选择工具按在引脚端点上：拖动拉出新连线（点一下 = 只选中元件）
    StartWire { elem: usize, pin: String, pos: (f32, f32) },
    /// 拖动/选中元件
    Element(usize),
    /// 选中总线
    Bus(usize),
    /// 空白：框选
    RubberBand,
}

/// 工具 + 命中 + 修饰键 → 意图。
pub fn classify(tool: Tool, hit: HitTarget, mods: InputMods) -> Intent {
    match tool {
        Tool::Wire => match hit {
            HitTarget::Pin { net, pin_ref } => Intent::Pin { net, pin_ref },
            _ => Intent::RubberBand,
        },
        Tool::Place | Tool::Pan | Tool::ModuleBox | Tool::NetLabel => Intent::RubberBand,
        Tool::Select => match hit {
            HitTarget::Handle(net, grab) => Intent::DragWire { net, grab: Some(grab) },
            HitTarget::NetLabel(net) if mods.double_click => Intent::RenameNet(net),
            HitTarget::NetLabel(net) => Intent::DragLabel(net),
            HitTarget::Pin { net, pin_ref } if mods.alt => Intent::DetachPin { net, pin_ref },
            HitTarget::Pin { .. } => Intent::RubberBand,
            HitTarget::PinStart { elem, pin, pos } => Intent::StartWire { elem, pin, pos },
            HitTarget::Wire(net) if mods.double_click && mods.wire_selected => Intent::RenameNet(net),
            HitTarget::Wire(net) => Intent::DragWire { net, grab: None },
            HitTarget::Element(i) => Intent::Element(i),
            HitTarget::Bus(i) => Intent::Bus(i),
            HitTarget::Empty => Intent::RubberBand,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mods() -> InputMods {
        InputMods::default()
    }

    #[test]
    fn priority_handle_over_everything() {
        let c = HitCandidates {
            handle: Some(("N1".into(), WireGrab::Corner { idx: 1 })),
            label: Some("N1".into()),
            pin: Some(("N1".into(), "R1.a".into())),
            pin_start: Some((3, "a".into(), (0.0, 0.0))),
            pin_start_nets: vec!["N1".into()],
            wire: Some("N1".into()),
            element: Some(3),
            bus: Some(0),
        };
        assert_eq!(resolve(c), HitTarget::Handle("N1".into(), WireGrab::Corner { idx: 1 }));
    }

    #[test]
    fn pin_start_priority_vs_wire_element_label_and_alt_pin() {
        let ps = Some((3, "a".into(), (1.0, 2.0)));
        // 引脚就在该线的网上（线的端点）→ 拉线
        let c = HitCandidates {
            pin_start: ps.clone(),
            pin_start_nets: vec!["N1".into()],
            wire: Some("N1".into()),
            element: Some(3),
            ..Default::default()
        };
        let hit = resolve(c);
        assert_eq!(hit, HitTarget::PinStart { elem: 3, pin: "a".into(), pos: (1.0, 2.0) });
        assert_eq!(
            classify(Tool::Select, hit, mods()),
            Intent::StartWire { elem: 3, pin: "a".into(), pos: (1.0, 2.0) }
        );
        // 悬空引脚、无线 → 拉线，且优先于元件本体
        let free = HitCandidates { pin_start: ps.clone(), element: Some(3), ..Default::default() };
        assert!(matches!(resolve(free), HitTarget::PinStart { .. }));
        // 线从无关引脚上经过 → 选线
        let foreign = HitCandidates { pin_start: ps.clone(), wire: Some("N1".into()), element: Some(3), ..Default::default() };
        assert_eq!(resolve(foreign), HitTarget::Wire("N1".into()));
        let l = HitCandidates { pin_start: ps.clone(), label: Some("N1".into()), ..Default::default() };
        assert!(matches!(resolve(l), HitTarget::NetLabel(_)));
        let p = HitCandidates { pin_start: ps, pin: Some(("N1".into(), "R1.a".into())), ..Default::default() };
        assert!(matches!(resolve(p), HitTarget::Pin { .. }));
    }

    #[test]
    fn priority_label_pin_wire_element() {
        let base = HitCandidates { label: Some("N1".into()), pin: Some(("N1".into(), "R1.a".into())), wire: Some("N1".into()), element: Some(3), bus: Some(0), ..Default::default() };
        assert!(matches!(resolve(base.clone()), HitTarget::NetLabel(_)));
        let l = HitCandidates { label: None, ..base.clone() };
        assert!(matches!(resolve(l), HitTarget::Pin { .. }));
        let w = HitCandidates { label: None, pin: None, ..base.clone() };
        assert!(matches!(resolve(w), HitTarget::Wire(_)));
        let e = HitCandidates { label: None, pin: None, wire: None, ..base };
        assert_eq!(resolve(e), HitTarget::Element(3));
    }

    #[test]
    fn alt_on_pin_detaches_and_alt_on_wire_drags() {
        let pin = HitTarget::Pin { net: "V33".into(), pin_ref: "R1.a".into() };
        assert!(matches!(classify(Tool::Select, pin, InputMods { alt: true, ..mods() }), Intent::DetachPin { .. }));
        let wire = HitTarget::Wire("V33".into());
        assert!(matches!(classify(Tool::Select, wire, InputMods { alt: true, ..mods() }), Intent::DragWire { .. }));
    }

    #[test]
    fn double_click_label_renames() {
        let label = HitTarget::NetLabel("LED_K".into());
        assert!(matches!(
            classify(Tool::Select, label.clone(), InputMods { double_click: true, ..mods() }),
            Intent::RenameNet(_)
        ));
        assert!(matches!(classify(Tool::Select, label, mods()), Intent::DragLabel(_)));
    }

    #[test]
    fn wire_tool_pin_is_connection_point() {
        let pin = HitTarget::Pin { net: "V33".into(), pin_ref: "R1.a".into() };
        assert!(matches!(classify(Tool::Wire, pin, mods()), Intent::Pin { .. }));
        assert!(matches!(classify(Tool::Wire, HitTarget::Empty, mods()), Intent::RubberBand));
    }
}
