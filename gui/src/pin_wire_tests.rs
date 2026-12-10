//! 选择工具从引脚直接拉线：headless 窗口里的真实指针事件序列（down → 多次 move → up）。

use gpui_kit::{Entity, Modifiers, MouseButton, TestAppContext, VisualTestContext};

use crate::app::editor::Editor;
use crate::ui_tests::{open, screen};

/// led 场景里 V1.pos / R1.a 的世界坐标（与 wire_tool_connects_two_pins_into_a_net 一致）。
const V1_POS: (f32, f32) = (30.0, 220.0);
const R1_A: (f32, f32) = (240.0, 220.0);

type Nets = std::collections::BTreeMap<String, Vec<String>>;

fn open_unwired(cx: &mut TestAppContext) -> (Entity<Editor>, VisualTestContext) {
    let (editor, mut vcx) = open(cx);
    editor.update(&mut vcx, |e, _| {
        e.scene.nets.remove("V33");
        e.scene.net_routes.remove("V33");
    });
    (editor, vcx)
}

fn linked(editor: &Entity<Editor>, vcx: &VisualTestContext) -> bool {
    editor.read_with(vcx, |e, _| {
        e.scene.nets.values().any(|r| r.iter().any(|x| x == "V1.pos") && r.iter().any(|x| x == "R1.a"))
    })
}

fn snapshot(editor: &Entity<Editor>, vcx: &VisualTestContext) -> (Nets, Vec<(f32, f32)>, usize) {
    editor.read_with(vcx, |e, _| {
        (
            e.scene.nets.clone().into_iter().collect(),
            e.scene.elements.iter().map(|el| (el.x, el.y)).collect(),
            e.undo.len(),
        )
    })
}

fn press_and_move(vcx: &mut VisualTestContext, from: (f32, f32), to: (f32, f32)) {
    vcx.simulate_mouse_down(screen(from), MouseButton::Left, Modifiers::default());
    for k in 1..=4 {
        let f = k as f32 / 4.0;
        let p = (from.0 + (to.0 - from.0) * f, from.1 + (to.1 - from.1) * f);
        vcx.simulate_mouse_move(screen(p), Some(MouseButton::Left), Modifiers::default());
    }
}

#[gpui_kit::test]
fn select_tool_drag_from_pin_to_pin_connects_in_one_undo(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open_unwired(cx);
    let (_, pos0, undo0) = snapshot(&editor, &vcx);
    assert!(!linked(&editor, &vcx));

    press_and_move(&mut vcx, V1_POS, R1_A);
    let preview = editor.read_with(&vcx, |e, _| e.wire_from.is_some());
    assert!(preview, "拖动中应显示拉线预览");
    vcx.simulate_mouse_up(screen(R1_A), MouseButton::Left, Modifiers::default());

    assert!(linked(&editor, &vcx), "松在 R1.a 上应连成一个网");
    let (_, pos1, undo1) = snapshot(&editor, &vcx);
    assert_eq!(pos1, pos0, "拉线不应移动任何元件");
    assert_eq!(undo1, undo0 + 1, "拉线应正好记一步撤销");
    assert!(editor.read_with(&vcx, |e, _| e.wire_from.is_none() && e.drag_session.is_none()), "释放后预览与会话应结束");

    vcx.simulate_keystrokes("cmd-z");
    assert!(!linked(&editor, &vcx), "撤销后连线应消失");
}

#[gpui_kit::test]
fn click_on_pin_only_selects_element(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open_unwired(cx);
    let before = snapshot(&editor, &vcx);
    vcx.simulate_mouse_down(screen(V1_POS), MouseButton::Left, Modifiers::default());
    // 2px 抖动：在死区内
    vcx.simulate_mouse_move(screen((V1_POS.0 + 2.0, V1_POS.1)), Some(MouseButton::Left), Modifiers::default());
    assert!(editor.read_with(&vcx, |e, _| e.wire_from.is_none()), "死区内不应出预览");
    vcx.simulate_mouse_up(screen((V1_POS.0 + 2.0, V1_POS.1)), MouseButton::Left, Modifiers::default());
    assert_eq!(snapshot(&editor, &vcx), before, "点引脚：网表/元件位置/撤销栈都不变");
    let sel = editor.read_with(&vcx, |e, _| {
        e.selected.iter().map(|i| e.scene.elements[*i].id.clone()).collect::<Vec<_>>()
    });
    assert_eq!(sel, vec!["V1".to_string()], "点引脚应选中所属元件");
}

#[gpui_kit::test]
fn drag_from_pin_to_empty_space_changes_nothing(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open_unwired(cx);
    let before = snapshot(&editor, &vcx);
    let empty = (V1_POS.0 + 60.0, V1_POS.1 + 300.0);
    let on_pin = editor.read_with(&vcx, |e, _| e.pin_at(empty, 14.0).is_some());
    assert!(!on_pin, "测试落点应是空白");
    press_and_move(&mut vcx, V1_POS, empty);
    vcx.simulate_mouse_up(screen(empty), MouseButton::Left, Modifiers::default());
    assert_eq!(snapshot(&editor, &vcx), before, "松在空白：不连线、不移动、不写撤销");
    assert!(editor.read_with(&vcx, |e, _| e.wire_from.is_none()));
}

#[gpui_kit::test]
fn escape_cancels_pin_wire_preview(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open_unwired(cx);
    let before = snapshot(&editor, &vcx);
    press_and_move(&mut vcx, V1_POS, R1_A);
    vcx.simulate_keystrokes("escape");
    assert!(editor.read_with(&vcx, |e, _| e.wire_from.is_none() && e.drag_session.is_none()), "Esc 应结束拉线会话");
    vcx.simulate_mouse_up(screen(R1_A), MouseButton::Left, Modifiers::default());
    assert_eq!(snapshot(&editor, &vcx), before, "Esc 后松手不应连线");
    assert!(!linked(&editor, &vcx));
}
