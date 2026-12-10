//! "一步一撤销"不变量（docs/36 §5）：每个用户动作（含多选）只压**一条**撤销，Cmd+Z 完全恢复；
//! 会改变引脚位置的动作（旋转/镜像/对齐）手动走线随之重锚，且与动作本身合为同一步撤销。

use gpui_kit::{Entity, Modifiers, MouseButton, TestAppContext, VisualTestContext};

use crate::app::editor::Editor;
use crate::drag_tests::{geometry, pins_on_wire, undo_len};
use crate::ui_tests::{element_point, open, screen, wire_point};

/// 点一下元件让画布拿到键盘焦点（点击不改几何），再用代码设定选择集。
fn select(editor: &Entity<Editor>, vcx: &mut VisualTestContext, idx: &[usize]) {
    let p = element_point(editor, vcx, 0);
    vcx.simulate_click(screen(p), Modifiers::default());
    let v = idx.to_vec();
    editor.update(vcx, |e, cx| {
        e.selected = v;
        e.selected_nets.clear();
        cx.notify();
    });
}

fn element_count(editor: &Entity<Editor>, vcx: &VisualTestContext) -> usize {
    editor.read_with(vcx, |e, _| e.scene.elements.len())
}

/// 拖一下 net 的线，使其变成存储在 net_routes 里的手动走线；返回首个引脚所属元件下标。
fn make_manual_route(editor: &Entity<Editor>, vcx: &mut VisualTestContext, net: &str) -> usize {
    let p = wire_point(editor, vcx, net);
    vcx.simulate_mouse_down(screen(p), MouseButton::Left, Modifiers::default());
    vcx.simulate_mouse_move(screen((p.0 + 20.0, p.1 + 30.0)), Some(MouseButton::Left), Modifiers::default());
    vcx.simulate_mouse_move(screen((p.0 + 40.0, p.1 + 60.0)), Some(MouseButton::Left), Modifiers::default());
    vcx.simulate_mouse_up(screen((p.0 + 40.0, p.1 + 60.0)), MouseButton::Left, Modifiers::default());
    assert!(editor.read_with(vcx, |e, _| e.scene.net_routes.contains_key(net)), "前置：{net} 应有手动走线");
    pins_on_wire(editor, vcx, net).expect("前置：拖线后引脚应在线上");
    editor.read_with(vcx, |e, _| {
        let id = e.scene.nets[net][0].split('.').next().unwrap().to_string();
        e.scene.elements.iter().position(|x| x.id == id).expect("引脚所属元件")
    })
}

// ── 多选动作 = 一步撤销 ──────────────────────────────────────────────

#[gpui_kit::test]
fn multi_rotate_is_one_undo_step(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    select(&editor, &mut vcx, &[0, 1]);
    let (g0, u0) = (geometry(&editor, &vcx), undo_len(&editor, &vcx));
    vcx.simulate_keystrokes("r");
    assert_ne!(geometry(&editor, &vcx), g0, "R 应旋转选中元件");
    assert_eq!(undo_len(&editor, &vcx), u0 + 1, "多选旋转应只压一条撤销");
    vcx.simulate_keystrokes("cmd-z");
    assert_eq!(geometry(&editor, &vcx), g0, "一次 Cmd+Z 应恢复全部旋转");
}

#[gpui_kit::test]
fn multi_delete_is_one_undo_step(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    select(&editor, &mut vcx, &[0, 1]);
    let (g0, u0, n0) = (geometry(&editor, &vcx), undo_len(&editor, &vcx), element_count(&editor, &vcx));
    vcx.simulate_keystrokes("backspace");
    assert_eq!(element_count(&editor, &vcx), n0 - 2, "应删除 2 个元件");
    assert_eq!(undo_len(&editor, &vcx), u0 + 1, "多选删除应只压一条撤销");
    vcx.simulate_keystrokes("cmd-z");
    assert_eq!(geometry(&editor, &vcx), g0, "一次 Cmd+Z 应恢复全部被删元件（含原下标顺序）");
}

#[gpui_kit::test]
fn duplicate_is_one_undo_step_and_selects_all_copies(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    select(&editor, &mut vcx, &[0, 1]);
    let (g0, u0, n0) = (geometry(&editor, &vcx), undo_len(&editor, &vcx), element_count(&editor, &vcx));
    vcx.simulate_keystrokes("cmd-d");
    assert_eq!(element_count(&editor, &vcx), n0 + 2, "应复制 2 个元件");
    let sel = editor.read_with(&vcx, |e, _| e.selected.clone());
    assert_eq!(sel, vec![n0, n0 + 1], "复制后应选中全部副本");
    assert_eq!(undo_len(&editor, &vcx), u0 + 1, "复制应压一条撤销");
    vcx.simulate_keystrokes("cmd-z");
    assert_eq!(geometry(&editor, &vcx), g0, "Cmd+Z 应移除副本");
}

// ── 改变引脚位置的动作：手动走线跟随 ─────────────────────────────────

#[gpui_kit::test]
fn rotate_and_mirror_keep_manual_route_on_pins(cx: &mut TestAppContext) {
    for key in ["r", "x"] {
        let (editor, mut vcx) = open(cx);
        let owner = make_manual_route(&editor, &mut vcx, "LED_K");
        select(&editor, &mut vcx, &[owner]);
        let (g1, u1) = (geometry(&editor, &vcx), undo_len(&editor, &vcx));
        vcx.simulate_keystrokes(key);
        assert_ne!(geometry(&editor, &vcx), g1, "`{key}` 应改变元件");
        if let Err(msg) = pins_on_wire(&editor, &vcx, "LED_K") {
            panic!("`{key}` 后手动走线必须跟随引脚：{msg}");
        }
        assert_eq!(undo_len(&editor, &vcx), u1 + 1, "`{key}` + 走线跟随应是一步撤销");
        vcx.simulate_keystrokes("cmd-z");
        assert_eq!(geometry(&editor, &vcx), g1, "`{key}` 一次 Cmd+Z 应同时恢复元件与走线");
    }
}

#[gpui_kit::test]
fn align_keeps_manual_route_on_pins(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    let owner = make_manual_route(&editor, &mut vcx, "LED_K");
    let n = element_count(&editor, &vcx);
    let all: Vec<usize> = (0..n).collect();
    select(&editor, &mut vcx, &all);
    let (g1, u1) = (geometry(&editor, &vcx), undo_len(&editor, &vcx));
    editor.update(&mut vcx, |e, cx| e.align_selected(crate::app::align::Align::Left, cx));
    let moved = editor.read_with(&vcx, |e, _| e.scene.elements[owner].x);
    assert_ne!(geometry(&editor, &vcx), g1, "左对齐应移动元件（owner.x={moved}）");
    if let Err(msg) = pins_on_wire(&editor, &vcx, "LED_K") {
        panic!("对齐后手动走线必须跟随引脚：{msg}");
    }
    assert_eq!(undo_len(&editor, &vcx), u1 + 1, "对齐 + 走线跟随应是一步撤销");
    vcx.simulate_keystrokes("cmd-z");
    assert_eq!(geometry(&editor, &vcx), g1, "一次 Cmd+Z 应同时恢复元件与走线");
}

// ── 连线状态（nets + net_routes + wire_45）一步撤销 ───────────────────

/// 删除带手动走线的网 → Cmd+Z 必须连走线一起恢复（不能只恢复网表）。
#[gpui_kit::test]
fn delete_net_with_manual_route_undo_restores_route(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    make_manual_route(&editor, &mut vcx, "LED_K");
    let p = wire_point(&editor, &vcx, "LED_K");
    vcx.simulate_click(screen(p), Modifiers::default());
    assert_eq!(editor.read_with(&vcx, |e, _| e.selected_nets.clone()), vec!["LED_K".to_string()], "前置：应选中 LED_K");
    let (g1, u1) = (geometry(&editor, &vcx), undo_len(&editor, &vcx));
    vcx.simulate_keystrokes("backspace");
    assert!(editor.read_with(&vcx, |e, _| !e.scene.nets.contains_key("LED_K")), "应删除网 LED_K");
    assert_eq!(undo_len(&editor, &vcx), u1 + 1, "删网一步撤销");
    vcx.simulate_keystrokes("cmd-z");
    assert_eq!(geometry(&editor, &vcx), g1, "Cmd+Z 应同时恢复网表与手动走线");
}

/// 45° 模式连线会写 net_routes 与 wire_45 → Cmd+Z 必须三者一起恢复。
#[gpui_kit::test]
fn connect_in_45_mode_undo_restores_routes_and_style(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    let p = element_point(&editor, &vcx, 0);
    vcx.simulate_click(screen(p), Modifiers::default());
    // 两个不同网上的引脚（GND 的 V1.neg 与 LED_K 的 D1.cathode）：连线会并网并写 45° 走线
    let (a, b) = editor.read_with(&vcx, |e, _| {
        let idx = |id: &str| e.scene.elements.iter().position(|x| x.id == id).expect("场景应含该元件");
        assert!(e.pin_world_ref("V1.neg").is_some() && e.pin_world_ref("D1.cathode").is_some(), "前置：引脚存在");
        ((idx("V1"), "neg".to_string()), (idx("D1"), "cathode".to_string()))
    });
    let (g0, u0) = (geometry(&editor, &vcx), undo_len(&editor, &vcx));
    let w0 = editor.read_with(&vcx, |e, _| e.scene.wire_45.clone());
    editor.update(&mut vcx, |e, cx| {
        e.wire_style = crate::app::types::WireStyle::FortyFive;
        e.connect(a.clone(), b.clone(), cx);
    });
    assert_ne!(geometry(&editor, &vcx), g0, "45° 连线应改变网表/走线");
    assert_ne!(editor.read_with(&vcx, |e, _| e.scene.wire_45.clone()), w0, "前置：45° 连线应登记 wire_45");
    assert_eq!(undo_len(&editor, &vcx), u0 + 1, "连线一步撤销");
    vcx.simulate_keystrokes("cmd-z");
    assert_eq!(geometry(&editor, &vcx), g0, "Cmd+Z 应恢复网表与走线");
    assert_eq!(editor.read_with(&vcx, |e, _| e.scene.wire_45.clone()), w0, "Cmd+Z 应恢复 wire_45");
}

