//! "所有编辑一步一个 Undo；Cmd+Z 完全恢复"（docs/36 §5）逐项验收。
//!
//! 每个用户动作都走同一个往返：动作 → 恰好 +1 条撤销 → Cmd+Z 整个场景（序列化快照，
//! 不只是几何）回到动作前 → Cmd+Shift+Z 回到动作后 → 再 Cmd+Z 又回到动作前。
//! 比对整份 `Scene` 的 JSON，任何字段（网表/走线/45°/标签/总线/图纸/元件属性）漏记都会被抓到。

use gpui_kit::{Entity, Modifiers, MouseButton, TestAppContext, VisualTestContext};

use crate::app::editor::Editor;
use crate::drag_tests::undo_len;
use crate::ui_tests::{element_point, open, screen, wire_point};

/// 整个场景的序列化快照。
fn snapshot(editor: &Entity<Editor>, vcx: &VisualTestContext) -> String {
    editor.read_with(vcx, |e, _| serde_json::to_string(&e.scene).expect("场景可序列化"))
}

/// 点一下空白处让画布拿到键盘焦点（点击空白不改场景）。
fn focus_canvas(editor: &Entity<Editor>, vcx: &mut VisualTestContext) {
    let p = element_point(editor, vcx, 0);
    vcx.simulate_click(screen(p), Modifiers::default());
    editor.update(vcx, |e, cx| {
        e.selected.clear();
        e.selected_nets.clear();
        cx.notify();
    });
}

/// 往返断言：`action` 必须改变场景、恰好压一条撤销，且撤销/重做/再撤销完全往返。
fn roundtrip(name: &str, editor: &Entity<Editor>, vcx: &mut VisualTestContext, action: impl FnOnce(&Entity<Editor>, &mut VisualTestContext)) {
    let (s0, u0) = (snapshot(editor, vcx), undo_len(editor, vcx));
    action(editor, vcx);
    let s1 = snapshot(editor, vcx);
    assert_ne!(s1, s0, "[{name}] 动作应改变场景");
    assert_eq!(undo_len(editor, vcx), u0 + 1, "[{name}] 一个动作应只压一条撤销");
    vcx.simulate_keystrokes("cmd-z");
    assert_eq!(snapshot(editor, vcx), s0, "[{name}] Cmd+Z 应完全恢复动作前的场景");
    vcx.simulate_keystrokes("cmd-shift-z");
    assert_eq!(snapshot(editor, vcx), s1, "[{name}] Cmd+Shift+Z 应完全重做到动作后的场景");
    vcx.simulate_keystrokes("cmd-z");
    assert_eq!(snapshot(editor, vcx), s0, "[{name}] 重做后再 Cmd+Z 应再次完全恢复");
}

fn drag(vcx: &mut VisualTestContext, from: (f32, f32), to: (f32, f32), m: Modifiers) {
    vcx.simulate_mouse_down(screen(from), MouseButton::Left, m);
    let mid = ((from.0 + to.0) / 2.0, (from.1 + to.1) / 2.0);
    vcx.simulate_mouse_move(screen(mid), Some(MouseButton::Left), m);
    vcx.simulate_mouse_move(screen(to), Some(MouseButton::Left), m);
    vcx.simulate_mouse_up(screen(to), MouseButton::Left, m);
}

fn select_net(editor: &Entity<Editor>, vcx: &mut VisualTestContext, net: &str) {
    let p = wire_point(editor, vcx, net);
    vcx.simulate_click(screen(p), Modifiers::default());
    assert_eq!(editor.read_with(vcx, |e, _| e.selected_nets.clone()), vec![net.to_string()], "前置：应选中 {net}");
}

fn select_elements(editor: &Entity<Editor>, vcx: &mut VisualTestContext, idx: &[usize]) {
    focus_canvas(editor, vcx);
    let v = idx.to_vec();
    editor.update(vcx, |e, cx| {
        e.selected = v;
        cx.notify();
    });
}

fn pin_world(editor: &Entity<Editor>, vcx: &VisualTestContext, r: &str) -> (f32, f32) {
    editor.read_with(vcx, |e, _| e.pin_world_ref(r).unwrap_or_else(|| panic!("前置：引脚 {r} 存在")))
}

// ── 元件 ────────────────────────────────────────────────────────────

#[gpui_kit::test]
fn roundtrip_place_from_library(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    editor.update(&mut vcx, |e, cx| {
        e.lib_expanded.insert("微控制器 MCU".into());
        cx.notify();
    });
    roundtrip("放置元件", &editor, &mut vcx, |_, vcx| {
        vcx.simulate_mouse_down(gpui_kit::point(gpui_kit::px(60.0), gpui_kit::px(150.0)), MouseButton::Left, Modifiers::default());
        vcx.simulate_mouse_move(screen((300.0, 300.0)), Some(MouseButton::Left), Modifiers::default());
        vcx.simulate_mouse_up(screen((300.0, 300.0)), MouseButton::Left, Modifiers::default());
    });
}

#[gpui_kit::test]
fn roundtrip_move_rotate_mirror_duplicate_delete(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    roundtrip("拖动元件", &editor, &mut vcx, |editor, vcx| {
        let p = element_point(editor, vcx, 1);
        drag(vcx, p, (p.0 + 60.0, p.1 + 40.0), Modifiers::default());
    });
    for (name, key) in [("旋转", "r"), ("镜像", "x"), ("复制", "cmd-d"), ("删除元件", "backspace")] {
        roundtrip(name, &editor, &mut vcx, |editor, vcx| {
            select_elements(editor, vcx, &[0, 1]);
            vcx.simulate_keystrokes(key);
        });
    }
}

// ── 连线 ────────────────────────────────────────────────────────────

#[gpui_kit::test]
fn roundtrip_connect_and_delete_net(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    roundtrip("连线（并网）", &editor, &mut vcx, |editor, vcx| {
        focus_canvas(editor, vcx);
        let (a, b) = (pin_world(editor, vcx, "V1.neg"), pin_world(editor, vcx, "D1.cathode"));
        vcx.simulate_keystrokes("w");
        vcx.simulate_click(screen(a), Modifiers::default());
        vcx.simulate_click(screen(b), Modifiers::default());
        vcx.simulate_keystrokes("escape");
    });
    roundtrip("删网", &editor, &mut vcx, |editor, vcx| {
        select_net(editor, vcx, "LED_K");
        vcx.simulate_keystrokes("backspace");
    });
}

#[gpui_kit::test]
fn roundtrip_drag_wire_and_endpoint_edits(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    roundtrip("拖线段", &editor, &mut vcx, |editor, vcx| {
        select_net(editor, vcx, "LED_K");
        let p = wire_point(editor, vcx, "LED_K");
        drag(vcx, p, (p.0 + 40.0, p.1 + 60.0), Modifiers::default());
    });
    roundtrip("Alt+点击引脚脱线", &editor, &mut vcx, |editor, vcx| {
        let pin = pin_world(editor, vcx, "R1.a");
        let alt = Modifiers { alt: true, ..Default::default() };
        vcx.simulate_mouse_down(screen(pin), MouseButton::Left, alt);
        vcx.simulate_mouse_up(screen(pin), MouseButton::Left, alt);
    });
}

#[gpui_kit::test]
fn roundtrip_rename_net(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    // 先放一个引用该网的标签，重命名会连带改标签，撤销也必须连带恢复
    select_net(&editor, &mut vcx, "LED_K");
    editor.update(&mut vcx, |e, cx| e.add_net_label(crate::model::LabelKind::Local, (700.0, 300.0), cx));
    roundtrip("重命名网", &editor, &mut vcx, |editor, vcx| {
        let p = wire_point(editor, vcx, "LED_K");
        vcx.simulate_mouse_down(screen(p), MouseButton::Left, Modifiers::default());
        vcx.simulate_mouse_up(screen(p), MouseButton::Left, Modifiers::default());
        vcx.simulate_event(gpui_kit::MouseDownEvent {
            position: screen(p),
            modifiers: Modifiers::default(),
            button: MouseButton::Left,
            click_count: 2,
            first_mouse: false,
        });
        vcx.simulate_mouse_up(screen(p), MouseButton::Left, Modifiers::default());
        assert!(editor.read_with(vcx, |e, _| e.renaming_net.is_some()), "前置：双击线应进入重命名");
        for _ in 0..8 {
            vcx.simulate_keystrokes("backspace");
        }
        for ch in ["N", "E", "T"] {
            vcx.simulate_keystrokes(ch);
        }
        vcx.simulate_keystrokes("enter");
    });
}

// ── 标签 / 总线 / 图纸 ─────────────────────────────────────────────

#[gpui_kit::test]
fn roundtrip_labels_buses_sheet(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    roundtrip("放网络标签", &editor, &mut vcx, |editor, vcx| {
        select_net(editor, vcx, "LED_K");
        editor.update(vcx, |e, cx| e.add_net_label(crate::model::LabelKind::Global, (700.0, 300.0), cx));
    });
    roundtrip("放总线", &editor, &mut vcx, |editor, vcx| {
        focus_canvas(editor, vcx);
        editor.update(vcx, |e, cx| e.add_bus((300.0, 300.0), cx));
    });
    // 前置：先放一条总线（独立一步，不属于被测动作），再只对"删总线"做往返
    editor.update(&mut vcx, |e, cx| e.add_bus((300.0, 300.0), cx));
    assert_eq!(editor.read_with(&vcx, |e, _| e.scene.buses.len()), 1, "前置：应有一条总线");
    roundtrip("删总线", &editor, &mut vcx, |editor, vcx| {
        editor.update(vcx, |e, cx| {
            e.selected_bus = Some(0);
            e.delete_selected_bus(cx);
        });
    });
    roundtrip("图纸网格", &editor, &mut vcx, |editor, vcx| editor.update(vcx, |e, _| e.set_sheet_grid(1.0)));
    roundtrip("图纸尺寸", &editor, &mut vcx, |editor, vcx| editor.update(vcx, |e, _| e.set_sheet_size(1.0, 1.0)));
}
