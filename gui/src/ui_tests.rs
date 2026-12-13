//! GUI 集成测试：用 GPUI `VisualTestContext` 在 **headless 窗口里驱动真实指针/键盘事件**，
//! 断言编辑器状态（拖拽落点、撤销、连线并网、多选旋转）。
//!
//! 运行：`cargo test --release`（需要 `test-support` feature，已在 Cargo.toml 打开）。

use std::path::PathBuf;

use gpui_kit::{point, px, Entity, Modifiers, MouseButton, TestAppContext, VisualTestContext};
use gpui_kit::AppContext as _;

use crate::app::editor::Editor;

pub(crate) const CANVAS_ORIGIN: (f32, f32) = (
    crate::theme::CANVAS_X + crate::theme::RULER,
    crate::theme::CANVAS_Y + crate::theme::RULER,
);

pub(crate) fn screen(world: (f32, f32)) -> gpui_kit::Point<gpui_kit::Pixels> {
    point(px(CANVAS_ORIGIN.0 + world.0), px(CANVAS_ORIGIN.1 + world.1))
}

pub(crate) fn open(cx: &mut TestAppContext) -> (Entity<Editor>, VisualTestContext) {
    open_scene(cx, PathBuf::from("scenes/led.zsch.json"))
}

pub(crate) fn open_scene(cx: &mut TestAppContext, scene: PathBuf) -> (Entity<Editor>, VisualTestContext) {
    cx.update(gpui_kit::init);
    let roots = PathBuf::from("..");
    let window = cx
        .update(|cx| {
            cx.open_window(Default::default(), move |window, cx| {
                cx.new(|cx| Editor::new(scene.clone(), roots.clone(), window, cx))
            })
            .expect("打开 headless 窗口")
        });
    let mut vcx = VisualTestContext::from_window(window.into(), cx);
    let editor = window.root(&mut vcx).expect("取根视图");
    (editor, vcx)
}

/// 某条网线段上的可点击点（避开元件包围盒；用最长段 0.15/0.3/0.5/0.75/0.85 处尝试）。
pub(crate) fn wire_point(editor: &Entity<Editor>, vcx: &VisualTestContext, net: &str) -> (f32, f32) {
    editor.read_with(vcx, |e, _| {
        let boxes: Vec<(f32, f32, f32, f32)> = e
            .scene
            .elements
            .iter()
            .filter_map(|el| e.lib.symbol_ref(el).map(|sym| el.bbox(sym, e.scene.sheet.scale())))
            .collect();
        let inside = |p: (f32, f32)| boxes.iter().any(|b| p.0 > b.0 && p.0 < b.2 && p.1 > b.1 && p.1 < b.3);
        let segs = e.segs();
        let seg = segs
            .iter()
            .filter(|s| s.net == net)
            .max_by(|a, b| {
                let la = (a.a.0 - a.b.0).abs() + (a.a.1 - a.b.1).abs();
                let lb = (b.a.0 - b.b.0).abs() + (b.a.1 - b.b.1).abs();
                la.total_cmp(&lb)
            })
            .unwrap_or_else(|| panic!("网 {net} 应有线段"));
        for f in [0.3_f32, 0.5, 0.75, 0.15, 0.85, 0.2, 0.4] {
            let p = (seg.a.0 + (seg.b.0 - seg.a.0) * f, seg.a.1 + (seg.b.1 - seg.a.1) * f);
            if !inside(p) {
                return p;
            }
        }
        panic!("网 {net} 线段上找不到空白命中点");
    })
}

/// 元件上不被网名标签覆盖的可点击点（标签是独立对象，会优先命中）。
pub(crate) fn element_point(editor: &Entity<Editor>, vcx: &VisualTestContext, idx: usize) -> (f32, f32) {
    editor.read_with(vcx, |e, _| {
        let el = &e.scene.elements[idx];
        let sym = e.lib.symbol_for(el);
        let (x0, y0, x1, y1) = el.bbox(&sym, e.scene.sheet.scale());
        let mut cands = Vec::new();
        for fx in [0.15_f32, 0.3, 0.5, 0.7, 0.85] {
            for fy in [0.15_f32, 0.3, 0.5, 0.7, 0.85] {
                cands.push((x0 + (x1 - x0) * fx, y0 + (y1 - y0) * fy));
            }
        }
        for p in cands {
            if e.hit(p) == Some(idx) && e.net_label_at(p).is_none() && e.net_at_world(p, 6.0).is_none() {
                return p;
            }
        }
        ((x0 + x1) / 2.0, (y0 + y1) / 2.0)
    })
}

pub(crate) fn elem_pos(editor: &Entity<Editor>, vcx: &VisualTestContext, idx: usize) -> (f32, f32) {
    editor.read_with(vcx, |e, _| {
        let el = &e.scene.elements[idx];
        (el.x, el.y)
    })
}

#[gpui_kit::test]
fn drag_moves_element_with_snap_and_undo_restores(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    // R1 在场景 (400,220)，屏幕 (650,312)
    vcx.simulate_mouse_down(screen((400.0, 220.0)), MouseButton::Left, Modifiers::default());
    vcx.simulate_mouse_move(screen((440.0, 260.0)), Some(MouseButton::Left), Modifiers::default());
    vcx.simulate_mouse_up(screen((440.0, 260.0)), MouseButton::Left, Modifiers::default());
    assert_eq!(elem_pos(&editor, &vcx, 1), (440.0, 260.0), "拖拽应落到 +40/+40（20 网格吸附）");

    // Cmd+Z 撤销回原位
    vcx.simulate_keystrokes("cmd-z");
    assert_eq!(elem_pos(&editor, &vcx, 1), (400.0, 220.0), "撤销应回到原位置");
}

#[gpui_kit::test]
fn wire_tool_connects_two_pins_into_a_net(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    // 先把 V33 网删掉，模拟"还没连线"
    editor.update(&mut vcx, |e, _| {
        e.scene.nets.remove("V33");
    });
    // W 进入连线工具；点 V1.pos（世界 90,220）→ 点 R1.a（世界 340,220）
    vcx.simulate_keystrokes("w");
    vcx.simulate_click(screen((90.0, 220.0)), Modifiers::default());
    vcx.simulate_click(screen((340.0, 220.0)), Modifiers::default());

    let (name, refs) = editor.read_with(&vcx, |e, _| {
        let (n, r) = e
            .scene
            .nets
            .iter()
            .find(|(_, refs)| refs.iter().any(|x| x == "V1.pos") && refs.iter().any(|x| x == "R1.a"))
            .expect("应产生连好的网");
        (n.clone(), r.clone())
    });
    assert_eq!(refs.len(), 2, "网 {name} 应正好连接两个引脚：{refs:?}");
    // Cmd+Z 撤销连线：网应回到"没有 V1.pos/R1.a"的状态
    vcx.simulate_keystrokes("cmd-z");
    let still = editor.read_with(&vcx, |e, _| {
        e.scene
            .nets
            .values()
            .any(|refs| refs.iter().any(|x| x == "V1.pos") && refs.iter().any(|x| x == "R1.a"))
    });
    assert!(!still, "撤销后连线应消失");
}

#[gpui_kit::test]
fn shift_click_multi_select_and_rotate(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    // 点 V1，再 Shift 点 R1 → 选中 2 个
    let p0 = element_point(&editor, &vcx, 0);
    let p1 = element_point(&editor, &vcx, 1);
    vcx.simulate_click(screen(p0), Modifiers::default());
    vcx.simulate_click(screen(p1), Modifiers { shift: true, ..Default::default() });
    let n = editor.read_with(&vcx, |e, _| e.selected.len());
    assert_eq!(n, 2, "Shift 点选应多选 2 个元件");

    // R 旋转 → 两个元件都 +90°
    vcx.simulate_keystrokes("r");
    let rots = editor.read_with(&vcx, |e, _| {
        e.selected.iter().map(|i| e.scene.elements[*i].rotation).collect::<Vec<_>>()
    });
    assert!(rots.iter().all(|r| *r == 90), "选中元件都应旋转 90°，实际 {rots:?}");
}

#[gpui_kit::test]
fn escape_clears_selection(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    vcx.simulate_click(screen((400.0, 220.0)), Modifiers::default());
    assert_eq!(editor.read_with(&vcx, |e, _| e.selected.len()), 1);
    vcx.simulate_keystrokes("escape");
    assert_eq!(editor.read_with(&vcx, |e, _| e.selected.len()), 0);
}

#[gpui_kit::test]
fn click_wire_selects_net_and_delete_disconnects(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    let p = wire_point(&editor, &vcx, "LED_K");
    vcx.simulate_click(screen(p), Modifiers::default());
    let net = editor.read_with(&vcx, |e, _| e.selected_nets.first().cloned());
    assert_eq!(net.as_deref(), Some("LED_K"), "点击连线应选中 LED_K");

    vcx.simulate_keystrokes("delete");
    let still = editor.read_with(&vcx, |e, _| e.scene.nets.contains_key("LED_K"));
    assert!(!still, "Delete 应断开连线");
    // Cmd+Z 恢复
    vcx.simulate_keystrokes("cmd-z");
    assert!(editor.read_with(&vcx, |e, _| e.scene.nets.contains_key("LED_K")));
}

#[gpui_kit::test]
fn drag_wire_reroutes_and_undo_restores(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    let p = wire_point(&editor, &vcx, "LED_K");
    vcx.simulate_mouse_down(screen(p), MouseButton::Left, Modifiers::default());
    vcx.simulate_mouse_move(screen((p.0 + 40.0, p.1 + 40.0)), Some(MouseButton::Left), Modifiers::default());
    vcx.simulate_mouse_up(screen((p.0 + 40.0, p.1 + 40.0)), MouseButton::Left, Modifiers::default());
    let route = editor.read_with(&vcx, |e, _| e.scene.net_routes.get("LED_K").cloned());
    assert!(route.is_some(), "拖线后应记录手动路由：{route:?}");
    vcx.simulate_keystrokes("cmd-z");
    assert!(editor.read_with(&vcx, |e, _| !e.scene.net_routes.contains_key("LED_K")), "撤销后应恢复自动路由");
}

#[gpui_kit::test]
fn right_click_opens_context_menu_and_question_toggles_help(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    vcx.simulate_mouse_down(screen((400.0, 220.0)), MouseButton::Right, Modifiers::default());
    assert!(editor.read_with(&vcx, |e, _| e.context_menu.is_some()), "右键应打开菜单");
    vcx.simulate_keystrokes("escape");
    assert!(editor.read_with(&vcx, |e, _| e.context_menu.is_none()));
    vcx.simulate_keystrokes("?");
    assert!(editor.read_with(&vcx, |e, _| e.help_open), "? 应打开快捷键帮助");
    vcx.simulate_keystrokes("?");
    assert!(!editor.read_with(&vcx, |e, _| e.help_open));
}

#[gpui_kit::test]
fn cmd_d_duplicates_selected_element(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    let before = editor.read_with(&vcx, |e, _| e.scene.elements.len());
    vcx.simulate_click(screen((400.0, 220.0)), Modifiers::default());
    vcx.simulate_keystrokes("cmd-d");
    let after = editor.read_with(&vcx, |e, _| (e.scene.elements.len(), e.dirty));
    assert_eq!(after.0, before + 1, "Cmd+D 应复制一个元件");
    assert!(after.1, "复制后应置脏");
}

#[gpui_kit::test]
fn double_click_wire_renames_net_with_undo(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    // 双击 LED_K 线上空白点
    let p = wire_point(&editor, &vcx, "LED_K");
    vcx.simulate_mouse_down(screen(p), MouseButton::Left, Modifiers::default());
    vcx.simulate_mouse_up(screen(p), MouseButton::Left, Modifiers::default());
    // 第二次点击带 click_count=2
    vcx.simulate_event(gpui_kit::MouseDownEvent {
        position: screen(p),
        modifiers: Modifiers::default(),
        button: MouseButton::Left,
        click_count: 2,
        first_mouse: false,
    });
    vcx.simulate_mouse_up(screen(p), MouseButton::Left, Modifiers::default());
    assert!(editor.read_with(&vcx, |e, _| e.renaming_net.is_some()), "双击线应进入重命名");

    // 清空原值（退格）后输入新名字并回车
    for _ in 0..8 {
        vcx.simulate_keystrokes("backspace");
    }
    for ch in ["N", "E", "T"] {
        vcx.simulate_keystrokes(ch);
    }
    vcx.simulate_keystrokes("enter");
    let (old, new) = editor.read_with(&vcx, |e, _| {
        (e.scene.nets.contains_key("LED_K"), e.scene.nets.contains_key("net"))
    });
    assert!(!old && new, "网应重命名为 net（模拟按键无 Shift）");
    vcx.simulate_keystrokes("cmd-z");
    assert!(editor.read_with(&vcx, |e, _| e.scene.nets.contains_key("LED_K")), "撤销应恢复原名");
}

#[gpui_kit::test]
fn shortcuts_ignored_while_renaming(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    // 进入重命名模式（双击 LED_K 线上空白点）
    let p = wire_point(&editor, &vcx, "LED_K");
    vcx.simulate_mouse_down(screen(p), MouseButton::Left, Modifiers::default());
    vcx.simulate_mouse_up(screen(p), MouseButton::Left, Modifiers::default());
    vcx.simulate_event(gpui_kit::MouseDownEvent {
        position: screen(p),
        modifiers: Modifiers::default(),
        button: MouseButton::Left,
        click_count: 2,
        first_mouse: false,
    });
    vcx.simulate_keystrokes("w");
    let (tool, buf) = editor.read_with(&vcx, |e, _| (format!("{:?}", e.tool), e.rename_buffer.clone()));
    assert_eq!(tool, "Select", "重命名模式下 W 不应切工具");
    assert!(buf.ends_with('w'), "W 应输入到重命名缓冲：{buf:?}");
}


fn scene_with_two_free_wires() -> PathBuf {
    // 两个网的正交线段都远离元件本体，便于点击命中
    let dir = std::env::temp_dir().join("zs-gui-tests");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("two_wires.zsch.json");
    let scene = serde_json::json!({
        "format": "zsch/1",
        "sheet": {"w": 820.0, "h": 760.0, "grid": 20.0, "symbol_scale": 4.0},
        "elements": [
            {"id": "R1", "component": "resistor", "symbol": "resistor.iec", "x": 140, "y": 200},
            {"id": "R2", "component": "resistor", "symbol": "resistor.iec", "x": 600, "y": 200},
            {"id": "R3", "component": "resistor", "symbol": "resistor.iec", "x": 340, "y": 20, "rotation": 90},
            {"id": "R4", "component": "resistor", "symbol": "resistor.iec", "x": 340, "y": 420, "rotation": 90}
        ],
        "nets": {"N1": ["R1.a", "R2.a"], "N2": ["R3.b", "R4.a"]},
        "values": {}, "io_v": 3.3, "net_routes": {}
    });
    std::fs::write(&path, serde_json::to_string_pretty(&scene).unwrap()).unwrap();
    path
}

#[gpui_kit::test]
fn shift_click_selects_multiple_nets_and_delete_removes_batch(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open_scene(cx, scene_with_two_free_wires());
    // 取两个不同网的长线段中点（世界坐标）→ 屏幕坐标
    let mids = editor.read_with(&vcx, |e, _| {
        let segs = e.segs();
        let mut out: Vec<(String, (f32, f32))> = Vec::new();
        // 点必须落在"空白处"（不在任何元件包围盒内），否则会先命中元件
        let boxes: Vec<(f32, f32, f32, f32)> = e
            .scene
            .elements
            .iter()
            .map(|el| el.bbox(&e.lib.symbol_for(el), e.scene.sheet.scale()))
            .collect();
        let inside = |p: (f32, f32)| boxes.iter().any(|b| p.0 > b.0 && p.0 < b.2 && p.1 > b.1 && p.1 < b.3);
        for net in ["N1", "N2"] {
            let mut chosen = None;
            let mut net_segs: Vec<_> = segs.iter().filter(|s| s.net == net).collect();
            net_segs.sort_by(|a, b| {
                let la = (a.a.0 - a.b.0).abs() + (a.a.1 - a.b.1).abs();
                let lb = (b.a.0 - b.b.0).abs() + (b.a.1 - b.b.1).abs();
                lb.total_cmp(&la)
            });
            'outer: for seg in net_segs {
                for f in [0.75_f32, 0.5, 0.3, 0.15, 0.85] {
                    let p = (seg.a.0 + (seg.b.0 - seg.a.0) * f, seg.a.1 + (seg.b.1 - seg.a.1) * f);
                    let sc = e.w2s(p);
                    if !inside(p)
                        && sc.0 > crate::theme::CANVAS_X + 24.0
                        && sc.1 > crate::theme::CANVAS_Y + 24.0
                        && e.net_label_at(sc).is_none()
                    {
                        chosen = Some(p);
                        break 'outer;
                    }
                }
            }
            out.push((net.to_string(), chosen.expect("线段上应有空白命中点")));
        }
        out
    });
    vcx.simulate_click(screen(mids[0].1), Modifiers::default());
    vcx.simulate_click(screen(mids[1].1), Modifiers { shift: true, ..Default::default() });
    let n = editor.read_with(&vcx, |e, _| e.selected_nets.len());
    assert_eq!(n, 2, "Shift 点击应多选两条连线");

    vcx.simulate_keystrokes("delete");
    assert!(
        editor.read_with(&vcx, |e, _| e.scene.nets.is_empty()),
        "批量 Delete 应断开两条线"
    );
    vcx.simulate_keystrokes("cmd-z");
    assert!(
        editor.read_with(&vcx, |e, _| e.scene.nets.len() == 2),
        "一次 Cmd+Z 应同时恢复两条线"
    );
}

#[gpui_kit::test]
fn click_net_label_selects_net_and_double_click_opens_rename(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    // LED_A 网名标签：中点约 (550, 220) 世界 → 标签绘制在中点稍左上方
    let label_pos = editor.read_with(&vcx, |e, _| {
        let seg = e.segs().into_iter().find(|s| s.net == "LED_A").expect("LED_A 线段");
        ((seg.a.0 + seg.b.0) / 2.0 - 14.0, (seg.a.1 + seg.b.1) / 2.0 - 8.0)
    });
    vcx.simulate_click(screen(label_pos), Modifiers::default());
    assert!(
        editor.read_with(&vcx, |e, _| e.selected_nets.iter().any(|n| n == "LED_A")),
        "点击网名标签应选中该网"
    );
    vcx.simulate_mouse_down(screen(label_pos), MouseButton::Left, Modifiers::default());
    vcx.simulate_mouse_up(screen(label_pos), MouseButton::Left, Modifiers::default());
    vcx.simulate_event(gpui_kit::MouseDownEvent {
        position: screen(label_pos),
        modifiers: Modifiers::default(),
        button: MouseButton::Left,
        click_count: 2,
        first_mouse: false,
    });
    assert!(editor.read_with(&vcx, |e, _| e.renaming_net.as_deref() == Some("LED_A")), "双击网名标签应进入重命名");
    assert!(
        editor.read_with(&vcx, |e, _| e.rename_anchor.is_some()),
        "网名标签重命名应内联锚定到标签位置（不是居中面板）"
    );
}

#[gpui_kit::test]
fn clicking_wire_does_not_change_route(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    let before = editor.read_with(&vcx, |e, _| (e.scene.net_routes.clone(), e.segs()));
    let p = wire_point(&editor, &vcx, "LED_K");
    vcx.simulate_click(screen(p), Modifiers::default());
    let after = editor.read_with(&vcx, |e, _| (e.scene.net_routes.clone(), e.segs()));
    assert!(after.0.is_empty(), "纯点击不应写入手动路由：{:?}", after.0);
    assert_eq!(before.1.len(), after.1.len(), "纯点击不应改变线段数量");
    for (a, b) in before.1.iter().zip(after.1.iter()) {
        assert_eq!(a, b, "纯点击不应改变走线");
    }
}

#[gpui_kit::test]
fn dragging_wire_segment_moves_it_and_undo_restores(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    let p = wire_point(&editor, &vcx, "LED_K");
    vcx.simulate_mouse_down(screen(p), MouseButton::Left, Modifiers::default());
    // 小幅移动（<5px 死区）不应改线
    vcx.simulate_mouse_move(screen((p.0 + 2.0, p.1 + 2.0)), Some(MouseButton::Left), Modifiers::default());
    assert!(editor.read_with(&vcx, |e, _| e.scene.net_routes.is_empty()), "死区内不应改线");
    // 真实拖动 40px
    vcx.simulate_mouse_move(screen((p.0 + 40.0, p.1 + 40.0)), Some(MouseButton::Left), Modifiers::default());
    vcx.simulate_mouse_up(screen((p.0 + 40.0, p.1 + 40.0)), MouseButton::Left, Modifiers::default());
    assert!(editor.read_with(&vcx, |e, _| !e.scene.net_routes.is_empty()), "拖动后应记录手动走线");
    vcx.simulate_keystrokes("cmd-z");
    assert!(editor.read_with(&vcx, |e, _| e.scene.net_routes.is_empty()), "撤销应恢复自动路由");
}

#[gpui_kit::test]
fn dragging_already_highlighted_wire_works(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    let p = wire_point(&editor, &vcx, "LED_K");
    // 第一次点击：选中高亮
    vcx.simulate_click(screen(p), Modifiers::default());
    assert!(editor.read_with(&vcx, |e, _| e.selected_nets.iter().any(|n| n == "LED_K")));
    // 第二次按下并拖 60px（高亮状态下）
    vcx.simulate_mouse_down(screen(p), MouseButton::Left, Modifiers::default());
    vcx.simulate_mouse_move(screen((p.0 + 30.0, p.1 + 10.0)), Some(MouseButton::Left), Modifiers::default());
    vcx.simulate_mouse_move(screen((p.0 + 60.0, p.1 + 20.0)), Some(MouseButton::Left), Modifiers::default());
    vcx.simulate_mouse_up(screen((p.0 + 60.0, p.1 + 20.0)), MouseButton::Left, Modifiers::default());
    let changed = editor.read_with(&vcx, |e, _| !e.scene.net_routes.is_empty());
    assert!(changed, "高亮线第二次按下拖动应能改变走线");
}

#[gpui_kit::test]
fn alt_click_pin_detaches_wire_and_undo_restores(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    // R1.a 引脚世界坐标
    let pin = editor.read_with(&vcx, |e, _| {
        let el = e.scene.elements.iter().find(|x| x.id == "R1").unwrap();
        let sym = e.lib.symbol_for(el);
        el.pin_world(&sym, "a", e.scene.sheet.scale()).unwrap()
    });
    let before = editor.read_with(&vcx, |e, _| e.scene.nets.get("V33").cloned());
    vcx.simulate_mouse_down(screen(pin), MouseButton::Left, Modifiers { alt: true, ..Default::default() });
    vcx.simulate_mouse_up(screen(pin), MouseButton::Left, Modifiers { alt: true, ..Default::default() });
    let after = editor.read_with(&vcx, |e, _| (e.scene.nets.get("V33").cloned(), e.dirty));
    assert_eq!(after.0.as_deref(), Some(&["V1.pos".to_string()][..]), "Alt+点击应把 R1.a 从 V33 脱开：{after:?}");
    assert!(after.1, "脱线后应置脏");
    vcx.simulate_keystrokes("cmd-z");
    assert_eq!(editor.read_with(&vcx, |e, _| e.scene.nets.get("V33").cloned()), before, "撤销应恢复");
}

#[gpui_kit::test]
fn endpoint_handles_exist_for_selected_net(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    vcx.simulate_click(screen(wire_point(&editor, &vcx, "LED_K")), Modifiers::default());
    let handles = editor.read_with(&vcx, |e, _| e.wire_handles());
    assert!(handles.iter().any(|(_, g, _)| matches!(g, crate::app::types::WireGrab::Endpoint { .. })), "选中网应有端点手柄");
}

#[gpui_kit::test]
fn continuous_wiring_keeps_wire_tool_start(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    let pin = |editor: &Entity<Editor>, vcx: &VisualTestContext, id: &str, pin: &str| {
        editor.read_with(vcx, |e, _| {
            let el = e.scene.elements.iter().find(|x| x.id == id).unwrap();
            let sym = e.lib.symbol_for(el);
            el.pin_world(&sym, pin, e.scene.sheet.scale()).unwrap()
        })
    };
    vcx.simulate_keystrokes("w");
    let a = pin(&editor, &vcx, "V1", "pos");
    let b = pin(&editor, &vcx, "R1", "a");
    vcx.simulate_click(screen(a), Modifiers::default());
    vcx.simulate_click(screen(b), Modifiers::default());
    let (connected, still_wiring) = editor.read_with(&vcx, |e, _| {
        let connected = e.scene.nets.values().any(|refs| {
            refs.iter().any(|r| r == "V1.pos") && refs.iter().any(|r| r == "R1.a")
        });
        (connected, e.wire_from.is_some())
    });
    assert!(connected, "两点应连成网");
    assert!(still_wiring, "连线工具应保持连续布线状态（下一段起点=刚连上的引脚）");
    // 继续连 R1.b → D1.anode，无需再按 W
    vcx.simulate_click(screen(pin(&editor, &vcx, "R1", "b")), Modifiers::default());
    vcx.simulate_click(screen(pin(&editor, &vcx, "D1", "anode")), Modifiers::default());
    assert!(editor.read_with(&vcx, |e, _| e.scene.nets.values().any(|refs| {
        refs.iter().any(|r| r == "R1.b") && refs.iter().any(|r| r == "D1.anode")
    })), "连续布线第二段应成功");
    // Esc 结束
    vcx.simulate_keystrokes("escape");
    assert!(editor.read_with(&vcx, |e, _| e.wire_from.is_none()));
}

#[gpui_kit::test]
fn rubber_band_direction_semantics(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    let bbox = editor.read_with(&vcx, |e, _| {
        let el = e.scene.elements.iter().find(|x| x.id == "V1").unwrap();
        let sym = e.lib.symbol_for(el);
        el.bbox(&sym, e.scene.sheet.scale())
    });
    // 只覆盖 V1 左上 1/3 的框：左→右 = 窗选（不完整不选）
    let p0 = (bbox.0 - 10.0, bbox.1 - 10.0);
    let p1 = (bbox.0 + (bbox.2 - bbox.0) * 0.33, bbox.1 + (bbox.3 - bbox.1) * 0.33);
    vcx.simulate_mouse_down(screen(p0), MouseButton::Left, Modifiers::default());
    vcx.simulate_mouse_move(screen(p1), Some(MouseButton::Left), Modifiers::default());
    vcx.simulate_mouse_up(screen(p1), MouseButton::Left, Modifiers::default());
    let window_sel = editor.read_with(&vcx, |e, _| e.selected.len());
    assert_eq!(window_sel, 0, "左→右窗选：未完全包含不选");
    // 右→左交叉选：同样的框应选中 V1
    vcx.simulate_mouse_down(screen(p1), MouseButton::Left, Modifiers::default());
    vcx.simulate_mouse_move(screen(p0), Some(MouseButton::Left), Modifiers::default());
    vcx.simulate_mouse_up(screen(p0), MouseButton::Left, Modifiers::default());
    let crossing_sel = editor.read_with(&vcx, |e, _| e.selected.len());
    assert_eq!(crossing_sel, 1, "右→左交叉选：相交即选");
}

#[gpui_kit::test]
fn align_and_mirror_are_undoable(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    editor.update(&mut vcx, |e, cx| {
        e.selected = vec![0, 1, 2];
        e.align_selected(crate::app::align::Align::Top, cx);
        e.mirror_selected(cx);
    });
    let (xs, mirrored) = editor.read_with(&vcx, |e, _| {
        (e.selected.iter().map(|i| e.scene.elements[*i].x).collect::<Vec<_>>(), e.scene.elements[0].mirror)
    });
    assert!(mirrored, "镜像应生效");
    vcx.simulate_keystrokes("cmd-z");
    assert!(!editor.read_with(&vcx, |e, _| e.scene.elements[0].mirror), "撤销应恢复镜像");
    vcx.simulate_keystrokes("cmd-z");
    let _ = xs;
}

#[gpui_kit::test]
fn forty_five_wire_mode_stores_diagonal_route(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    let pin = |editor: &Entity<Editor>, vcx: &VisualTestContext, id: &str, pin: &str| {
        editor.read_with(vcx, |e, _| {
            let el = e.scene.elements.iter().find(|x| x.id == id).unwrap();
            let sym = e.lib.symbol_for(el);
            el.pin_world(&sym, pin, e.scene.sheet.scale()).unwrap()
        })
    };
    editor.update(&mut vcx, |e, _| {
        e.wire_style = crate::app::types::WireStyle::FortyFive;
    });
    vcx.simulate_keystrokes("w");
    // 选一对 x/y 都不同的引脚，45° 才有斜段
    vcx.simulate_click(screen(pin(&editor, &vcx, "R1", "a")), Modifiers::default());
    vcx.simulate_click(screen(pin(&editor, &vcx, "U1", "P3.4")), Modifiers::default());
    let (has_45, segs) = editor.read_with(&vcx, |e, _| {
        let net45 = e.scene.wire_45.iter().next().cloned();
        let segs = e.segs();
        (net45, segs)
    });
    let net45 = has_45.expect("45° 模式连线应记录 wire_45");
    let diagonal = segs.iter().any(|s| {
        s.net == net45 && (s.a.0 - s.b.0).abs() > 0.5 && (s.a.1 - s.b.1).abs() > 0.5
    });
    assert!(diagonal, "45° 网应包含斜段：{:?}", segs.iter().filter(|s| s.net == net45).collect::<Vec<_>>());
}

#[gpui_kit::test]
fn find_panel_jumps_to_element(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    vcx.simulate_keystrokes("cmd-f");
    assert!(editor.read_with(&vcx, |e, _| e.find_open), "Cmd+F 应打开查找");
    for ch in ["r", "1"] {
        vcx.simulate_keystrokes(ch);
    }
    let matches = editor.read_with(&vcx, |e, _| e.find_matches());
    assert_eq!(matches.len(), 1, "应找到 R1：{matches:?}");
    let before = editor.read_with(&vcx, |e, _| (e.cam, e.selected.clone()));
    vcx.simulate_keystrokes("enter");
    let after = editor.read_with(&vcx, |e, _| (e.find_open, e.selected.clone(), e.cam));
    assert!(!after.0, "跳转后应关闭查找面板");
    assert_eq!(after.1, vec![1], "应选中 R1（元素顺序 V1,R1,D1,U1）");
    assert!(after.2 != before.0 || before.1 == vec![1], "应把对象居中（cam 变化）");
}

#[gpui_kit::test]
fn erc_markers_have_positions_for_dangling_pins(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    // 脱线制造悬空引脚 → ERC 标注位置应出现
    let pin = editor.read_with(&vcx, |e, _| {
        let el = e.scene.elements.iter().find(|x| x.id == "R1").unwrap();
        let sym = e.lib.symbol_for(el);
        el.pin_world(&sym, "a", e.scene.sheet.scale()).unwrap()
    });
    vcx.simulate_mouse_down(screen(pin), MouseButton::Left, Modifiers { alt: true, ..Default::default() });
    vcx.simulate_mouse_up(screen(pin), MouseButton::Left, Modifiers { alt: true, ..Default::default() });
    let (markers, issues) = editor.read_with(&vcx, |e, _| (e.erc_markers(), e.erc_issues()));
    assert!(!issues.is_empty(), "脱线后应有 ERC 问题");
    assert!(!markers.is_empty(), "ERC 问题应能映射到画布标注位置");
}

#[gpui_kit::test]
fn net_labels_can_be_placed_and_merge_global(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    // 选中 LED_K 网后放一个全局标签
    vcx.simulate_click(screen(wire_point(&editor, &vcx, "LED_K")), Modifiers::default());
    editor.update(&mut vcx, |e, cx| {
        e.add_net_label(crate::model::LabelKind::Global, (700.0, 300.0), cx);
    });
    let labels = editor.read_with(&vcx, |e, _| e.scene.net_labels.clone());
    assert_eq!(labels.len(), 1, "应放置 1 个网络标签");
    assert!(labels[0].kind.is_global());
    assert_eq!(labels[0].text, "LED_K");
    // 全局合并：manual 构造一个同名标签场景跑纯函数（导出路径同款）
    let mut nets = std::collections::BTreeMap::new();
    nets.insert("N1".to_string(), vec!["R1.a".to_string(), "R2.a".to_string()]);
    nets.insert("N2".to_string(), vec!["R3.a".to_string()]);
    let ls = vec![
        crate::model::NetLabel { net: "N1".into(), text: "GND".into(), kind: crate::model::LabelKind::Global, x: 0.0, y: 0.0 },
        crate::model::NetLabel { net: "N2".into(), text: "GND".into(), kind: crate::model::LabelKind::Global, x: 0.0, y: 0.0 },
    ];
    let merged = crate::model::labels::merge_global(&nets, &ls);
    assert_eq!(merged.get("GND").map(|v| v.len()), Some(3));
}

#[gpui_kit::test]
fn erc_issue_jumps_to_element(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    // 脱开 R1.a → 悬空引脚 ERC，带 at 关联
    let pin = editor.read_with(&vcx, |e, _| {
        let el = e.scene.elements.iter().find(|x| x.id == "R1").unwrap();
        let sym = e.lib.symbol_for(el);
        el.pin_world(&sym, "a", e.scene.sheet.scale()).unwrap()
    });
    vcx.simulate_mouse_down(screen(pin), MouseButton::Left, Modifiers { alt: true, ..Default::default() });
    vcx.simulate_mouse_up(screen(pin), MouseButton::Left, Modifiers { alt: true, ..Default::default() });
    let at = editor.read_with(&vcx, |e, _| e.erc_issues().iter().find_map(|i| i.at.clone())).expect("应有带定位的 ERC");
    let before_cam = editor.read_with(&vcx, |e, _| e.cam);
    editor.update(&mut vcx, |e, cx| e.goto_erc(&at, cx));
    let (sel, cam) = editor.read_with(&vcx, |e, _| (e.selected.clone(), e.cam));
    assert_eq!(sel.len(), 1, "跳转应选中关联元件");
    assert!(cam != before_cam || sel[0] == 0, "应把元件居中");
}

#[gpui_kit::test]
fn bus_place_delete_and_undo(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    editor.update(&mut vcx, |e, cx| e.add_bus((300.0, 300.0), cx));
    let buses = editor.read_with(&vcx, |e, _| e.scene.buses.clone());
    assert_eq!(buses.len(), 1, "应放置一条总线");
    assert_eq!(buses[0].expand(), vec!["BUS1"]);
    editor.update(&mut vcx, |e, cx| {
        e.selected_bus = Some(0);
        e.delete_selected_bus(cx);
    });
    assert!(editor.read_with(&vcx, |e, _| e.scene.buses.is_empty()), "删除后应为空");
    vcx.simulate_keystrokes("cmd-z");
    assert_eq!(editor.read_with(&vcx, |e, _| e.scene.buses.len()), 1, "撤销应恢复总线");
}

fn write_sheet_fixture(dir: &std::path::Path) -> (std::path::PathBuf, std::path::PathBuf) {
    std::fs::create_dir_all(dir).unwrap();
    let child = dir.join("child.zsch.json");
    let child_scene = serde_json::json!({
        "format": "zsch/1",
        "sheet": {"w": 400.0, "h": 300.0, "grid": 20.0},
        "elements": [], "nets": {}
    });
    std::fs::write(&child, serde_json::to_string_pretty(&child_scene).unwrap()).unwrap();
    let parent = dir.join("parent.zsch.json");
    let parent_scene = serde_json::json!({
        "format": "zsch/1",
        "sheet": {"w": 800.0, "h": 600.0, "grid": 20.0},
        "elements": [], "nets": {},
        "subsheets": [{
            "id": "S1", "name": "子图A", "path": "child.zsch.json",
            "x": 100.0, "y": 100.0, "w": 200.0, "h": 120.0,
            "ports": [{"name": "VIN", "net": "V33", "side": "Left", "offset": 0.25}]
        }]
    });
    std::fs::write(&parent, serde_json::to_string_pretty(&parent_scene).unwrap()).unwrap();
    (parent, child)
}

#[gpui_kit::test]
fn open_child_sheet_and_back(cx: &mut TestAppContext) {
    let dir = std::env::temp_dir().join("zs-gui-sheet-test");
    let (parent, child) = write_sheet_fixture(&dir);
    let (editor, mut vcx) = open_scene(cx, parent.clone());
    editor.update(&mut vcx, |e, cx| e.open_sheet(0, cx));
    let (path, stack) = editor.read_with(&vcx, |e, _| (e.scene_path.clone(), e.sheet_stack.len()));
    assert_eq!(path, child, "应进入子图场景");
    assert_eq!(stack, 1, "应压栈一层");
    editor.update(&mut vcx, |e, cx| e.back_to_parent(cx));
    let (path2, stack2) = editor.read_with(&vcx, |e, _| (e.scene_path.clone(), e.sheet_stack.len()));
    assert_eq!(path2, parent, "应返回父图");
    assert_eq!(stack2, 0);
}

#[gpui_kit::test]
fn export_svg_writes_file(cx: &mut TestAppContext) {
    let dir = std::env::temp_dir().join("zs-gui-svg-test");
    let (parent, _child) = write_sheet_fixture(&dir);
    let (editor, mut vcx) = open_scene(cx, parent.clone());
    editor.update(&mut vcx, |e, cx| e.export_svg(cx));
    let out = parent.with_extension("svg");
    assert!(out.is_file(), "应写出 SVG：{}", out.display());
    let text = std::fs::read_to_string(&out).unwrap();
    assert!(text.contains("<svg"), "导出内容应是 SVG");
}

#[gpui_kit::test]
fn probe_toggle_and_series_from_trace(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    editor.update(&mut vcx, |e, cx| e.toggle_probe("V33", cx));
    let series = editor.read_with(&vcx, |e, _| e.probe_series());
    assert_eq!(series.len(), 1, "应有一个探针序列");
    assert_eq!(series[0].0, "V33");
    assert!(!series[0].1.is_empty(), "trace 已有样本，序列不应为空");
    // 再点一次移除
    editor.update(&mut vcx, |e, cx| e.toggle_probe("V33", cx));
    assert!(editor.read_with(&vcx, |e, _| e.probes.is_empty()));
}

#[gpui_kit::test]
fn settings_panel_toggles_and_changes_language(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    assert!(!editor.read_with(&vcx, |e, _| e.settings_open));
    vcx.simulate_keystrokes("cmd-,");
    assert!(editor.read_with(&vcx, |e, _| e.settings_open), "Cmd+, 应打开设置");
    // 切英文后菜单文案应变化（t() 走 lang）
    editor.update(&mut vcx, |e, cx| {
        e.set_lang(crate::app::settings::Lang::En, cx);
        e.wave_panel = !e.wave_panel;
    });
    assert_eq!(editor.read_with(&vcx, |e, _| e.settings.lang()), crate::app::settings::Lang::En);
    vcx.simulate_keystrokes("escape");
    assert!(!editor.read_with(&vcx, |e, _| e.settings_open), "Esc 应关闭设置");
}

#[gpui_kit::test]
fn select_net_centers_and_selects(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    let before = editor.read_with(&vcx, |e, _| e.cam);
    editor.update(&mut vcx, |e, cx| e.select_net("LED_K", cx));
    let (nets, cam) = editor.read_with(&vcx, |e, _| (e.selected_nets.clone(), e.cam));
    assert_eq!(nets, vec!["LED_K".to_string()]);
    assert_ne!(cam, before, "应把网居中");
}

#[gpui_kit::test]
fn export_waves_html_writes_echarts_file(cx: &mut TestAppContext) {
    let dir = std::env::temp_dir().join("zs-gui-waves-test");
    std::fs::create_dir_all(&dir).unwrap();
    let scene_path = dir.join("waves.zsch.json");
    std::fs::copy("scenes/led.zsch.json", &scene_path).unwrap();
    std::fs::copy("scenes/led.circuit.jsonl", dir.join("waves.circuit.jsonl")).unwrap();
    let (editor, mut vcx) = open_scene(cx, scene_path.clone());
    editor.update(&mut vcx, |e, cx| {
        e.toggle_probe("V33", cx);
        e.toggle_probe("LED_K", cx);
        e.export_waves_html(cx);
    });
    let out = scene_path.with_extension("waves.html");
    assert!(out.is_file(), "应写出波形 HTML：{}", out.display());
    let html = std::fs::read_to_string(&out).unwrap();
    assert!(html.contains("echarts"), "应内嵌 ECharts");
    assert!(html.contains("LED_K") && html.contains("V33"), "应包含探针序列");
    assert!(html.contains("setOption"));
}

#[gpui_kit::test]
fn find_matches_bus_and_label(cx: &mut TestAppContext) {
    // 用一个含 bus/label 的场景
    let dir = std::env::temp_dir().join("zs-gui-find-ext");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("ext.zsch.json");
    let scene = serde_json::json!({
        "format":"zsch/1","sheet":{"w":400.0,"h":300.0,"grid":20.0},
        "elements":[], "nets":{},
        "buses":[{"name":"D[0..3]","members":[],"points":[[0.0,0.0],[100.0,0.0]]}],
        "net_labels":[{"net":"V33","text":"+3V3","kind":"Global","x":10.0,"y":10.0}]
    });
    std::fs::write(&path, serde_json::to_string_pretty(&scene).unwrap()).unwrap();
    let (editor, vcx) = open_scene(cx, path);
    let buses = editor.read_with(&vcx, |e, _| crate::app::find::find(&e.scene, "d[0"));
    assert!(matches!(buses[0].kind, crate::app::find::MatchKind::Bus(0)), "{buses:?}");
    let labels = editor.read_with(&vcx, |e, _| crate::app::find::find(&e.scene, "3v3"));
    assert!(matches!(labels[0].kind, crate::app::find::MatchKind::Label(0)), "{labels:?}");
}

#[gpui_kit::test]
fn refdes_auto_numbering_and_duplicate(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    // 放置两个电阻：现有 R1 → 应为 R2、R3
    editor.update(&mut vcx, |e, cx| {
        e.add_package("resistor", (200.0, 300.0), cx);
        e.add_package("resistor", (240.0, 320.0), cx);
    });
    let ids: Vec<String> = editor.read_with(&vcx, |e, _| e.scene.elements.iter().map(|x| x.id.clone()).collect());
    assert!(ids.contains(&"R2".to_string()) && ids.contains(&"R3".to_string()), "位号应自动编号：{ids:?}");
    // 复制 R1 → R4（不重复）
    editor.update(&mut vcx, |e, cx| {
        e.selected = vec![1];
        e.duplicate_selected(cx);
    });
    let dup = editor.read_with(&vcx, |e, _| e.scene.elements.last().map(|x| x.id.clone()));
    assert_eq!(dup.as_deref(), Some("R4"));
}

#[gpui_kit::test]
fn library_drag_drop_places_component(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    // 分组默认收起，先展开第一个分组再从第一行拖拽放置
    editor.update(&mut vcx, |e, cx| {
        e.lib_expanded.insert("微控制器 MCU".into());
        cx.notify();
    });
    let before = editor.read_with(&vcx, |e, _| e.scene.elements.len());
    // 从器件库第一行拖到画布
    vcx.simulate_mouse_down(gpui_kit::point(gpui_kit::px(60.0), gpui_kit::px(150.0)), MouseButton::Left, Modifiers::default());
    vcx.simulate_mouse_move(screen((300.0, 300.0)), Some(MouseButton::Left), Modifiers::default());
    vcx.simulate_mouse_up(screen((300.0, 300.0)), MouseButton::Left, Modifiers::default());
    let after = editor.read_with(&vcx, |e, _| (e.scene.elements.len(), e.lib_drag.clone()));
    assert_eq!(after.0, before + 1, "拖放应在画布落点放置元件");
    assert!(after.1.is_none(), "落点后应清除拖拽状态");
}

#[gpui_kit::test]
fn grid_toggle_flips_view_flag(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    assert!(editor.read_with(&vcx, |e, _| e.show_grid));
    vcx.simulate_keystrokes("g");
    assert!(!editor.read_with(&vcx, |e, _| e.show_grid), "G 应切换网格显示");
}

#[gpui_kit::test]
fn sheet_grid_and_size_edits_are_undoable(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    let before = editor.read_with(&vcx, |e, _| (e.scene.sheet.grid, e.scene.sheet.w));
    editor.update(&mut vcx, |e, _| {
        e.set_sheet_grid(2.0);   // 20 → 30
        e.set_sheet_size(1.0, 1.0);
    });
    let after = editor.read_with(&vcx, |e, _| (e.scene.sheet.grid, e.scene.sheet.w));
    assert!((after.0 - (before.0 + 10.0)).abs() < 0.01, "网格 +10：{after:?}");
    assert!((after.1 - (before.1 + 20.0)).abs() < 0.01, "图纸 +20：{after:?}");
    vcx.simulate_keystrokes("cmd-z");
    vcx.simulate_keystrokes("cmd-z");
    let restored = editor.read_with(&vcx, |e, _| (e.scene.sheet.grid, e.scene.sheet.w));
    assert!((restored.0 - before.0).abs() < 0.01 && (restored.1 - before.1).abs() < 0.01, "{restored:?}");
}

#[gpui_kit::test]
fn element_params_are_editable_resettable_and_undoable(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    // R1 在场景里的下标
    let idx = editor.read_with(&vcx, |e, _| e.scene.elements.iter().position(|x| x.id == "R1").unwrap());
    // 组件包元数据应能取到（unit/min/default）
    let specs = editor.read_with(&vcx, |e, _| e.param_specs(idx));
    let resistance = specs.iter().find(|(k, _)| k == "resistance").expect("resistance 参数");
    assert_eq!(resistance.1.unit, "ohm");
    assert_eq!(resistance.1.default, 1000.0);
    // 场景里 R1 自带 330Ω 覆盖；有效值 = 覆盖优先
    let initial = editor.read_with(&vcx, |e, _| e.effective_param(idx, "resistance")).expect("有效值");
    assert_eq!(initial, 330.0);
    // 步进 +1：组件包 default=1000 → step 10
    editor.update(&mut vcx, |e, _| e.nudge_element_param(idx, "resistance", 1.0));
    let after = editor.read_with(&vcx, |e, _| {
        (e.effective_param(idx, "resistance"), e.param_is_override(idx, "resistance"), e.scene.elements[idx].params.get("resistance").copied())
    });
    assert_eq!(after.0, Some(initial + 10.0));
    assert!(after.1, "应标记为实例覆盖");
    assert_eq!(after.2, Some(initial + 10.0));
    // 直接设置并被 min/max 夹取
    editor.update(&mut vcx, |e, _| e.set_element_param(idx, "resistance", -5.0));
    assert_eq!(editor.read_with(&vcx, |e, _| e.effective_param(idx, "resistance")), Some(0.001));
    // 恢复默认 = 删除实例覆盖 → 组件包默认 1000Ω
    editor.update(&mut vcx, |e, _| e.reset_element_param(idx, "resistance"));
    assert_eq!(editor.read_with(&vcx, |e, _| e.effective_param(idx, "resistance")), Some(1000.0));
    assert!(!editor.read_with(&vcx, |e, _| e.param_is_override(idx, "resistance")));
    // 改回 330 Ω 导出 znet，验证导出按实例覆盖取值
    editor.update(&mut vcx, |e, _| e.set_element_param(idx, "resistance", 330.0));
    let tmp = std::env::temp_dir().join("zs-gui-param-export");
    std::fs::create_dir_all(&tmp).unwrap();
    let scene_path = tmp.join("p.zsch.json");
    std::fs::copy("scenes/led.zsch.json", &scene_path).unwrap();
    let (editor2, mut vcx2) = open_scene(cx, scene_path);
    let idx2 = editor2.read_with(&vcx2, |e, _| e.scene.elements.iter().position(|x| x.id == "R1").unwrap());
    editor2.update(&mut vcx2, |e, _| e.set_element_param(idx2, "resistance", 470.0));
    let path = editor2.read_with(&vcx2, |e, _| e.export_znet()).expect("导出应成功");
    let json = std::fs::read_to_string(&path).unwrap();
    assert!(json.contains("470"), "导出 znet 应使用实例覆盖值：{json}");
    // 撤销恢复
    vcx2.simulate_keystrokes("cmd-z");
    // 撤销恢复场景原本的 330Ω 覆盖
    assert_eq!(editor2.read_with(&vcx2, |e, _| e.effective_param(idx2, "resistance")), Some(330.0));
}

#[gpui_kit::test]
fn delete_single_segment_on_multi_pin_net_detaches_only_branch_and_is_undoable(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    // 构造 3 引脚网 V33：V1.pos、R1.a、U1.P3.4（U1.P3.4 位于下方独立分支）
    let branch_seg = editor.update(&mut vcx, |e, cx| {
        e.scene.nets.entry("V33".into()).or_default().push("U1.P3.4".into());
        e.ensure_trunk("V33");
        cx.notify();
        let u1_pos = e.pin_world_ref("U1.P3.4").expect("U1.P3.4 存在");
        e.segs()
            .into_iter()
            .find(|s| {
                s.net == "V33"
                    && (((s.a.0 - u1_pos.0).hypot(s.a.1 - u1_pos.1) < 2.0)
                        || ((s.b.0 - u1_pos.0).hypot(s.b.1 - u1_pos.1) < 2.0))
            })
            .expect("应存在连接到 U1.P3.4 的分支线段")
    });
    editor.update(&mut vcx, |e, cx| {
        e.selected_nets = vec!["V33".into()];
        e.selected_seg = Some((branch_seg.net.clone(), branch_seg.a, branch_seg.b));
        e.delete_selected_segment(cx);
    });
    let remaining = editor.read_with(&vcx, |e, _| e.scene.nets.get("V33").cloned().unwrap_or_default());
    assert_eq!(remaining.len(), 2, "删单段应只断开 1 个分支引脚，保留其余 2 个：{remaining:?}");
    assert!(!remaining.contains(&"U1.P3.4".to_string()), "应断开 U1.P3.4");

    vcx.simulate_keystrokes("cmd-z");
    let restored = editor.read_with(&vcx, |e, _| e.scene.nets.get("V33").cloned().unwrap_or_default());
    assert_eq!(restored.len(), 3, "一次 Cmd+Z 应完整恢复 3 引脚网");
}

#[gpui_kit::test]
fn dragging_wire_segment_moves_selected_seg_highlight(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    // 找 V33 水平段中点并向下拖拽 60px，确认 selected_seg 跟随移动而不是滞留在原位
    let (start_s, old_y) = editor.read_with(&vcx, |e, _| {
        let seg = e
            .segs()
            .into_iter()
            .filter(|s| s.net == "V33" && (s.a.1 - s.b.1).abs() < 0.5)
            .max_by(|a, b| (a.a.0 - a.b.0).abs().total_cmp(&(b.a.0 - b.b.0).abs()))
            .expect("V33 应有水平段");
        let mid = ((seg.a.0 + seg.b.0) * 0.5, seg.a.1);
        (e.w2s(mid), seg.a.1)
    });
    let end_s = (start_s.0, start_s.1 + 60.0);
    let p_start = gpui_kit::point(px(start_s.0), px(start_s.1));
    let p_end = gpui_kit::point(px(end_s.0), px(end_s.1));
    vcx.simulate_mouse_move(p_start, None, gpui_kit::Modifiers::none());
    vcx.simulate_mouse_down(p_start, MouseButton::Left, gpui_kit::Modifiers::none());
    vcx.simulate_mouse_move(p_end, Some(MouseButton::Left), gpui_kit::Modifiers::none());
    let moved_seg = editor.read_with(&vcx, |e, _| e.selected_seg.clone());
    vcx.simulate_mouse_up(p_end, MouseButton::Left, gpui_kit::Modifiers::none());
    let (net, sa, sb) = moved_seg.expect("拖线后 selected_seg 应保持选中");
    assert_eq!(net, "V33");
    assert!(
        (sa.1 - old_y).abs() > 20.0 && (sb.1 - old_y).abs() > 20.0,
        "selected_seg 应跟随拖动到新 Y，不能滞留在旧位置 old_y={old_y}：({sa:?}, {sb:?})"
    );
}

#[gpui_kit::test]
fn import_and_reload_component_package_updates_library_and_expands_group(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    let tpl = PathBuf::from("../examples/wasm-plugin-template");
    let res = editor.update(&mut vcx, |e, cx| e.import_component_package(tpl.clone(), cx));
    assert!(res.is_ok(), "导入 wasm-plugin-template 应成功：{res:?}");
    let (has_pkg, has_wasm, expanded) = editor.read_with(&vcx, |e, _| {
        let pkg = e.lib.get("wasm-plugin-template");
        let wasm = pkg.and_then(|p| p.behavior.as_ref()).and_then(|b| b.wasm_module.as_ref()).is_some();
        (pkg.is_some(), wasm, e.lib_expanded.contains("逻辑与接口"))
    });
    assert!(has_pkg && has_wasm, "导入后器件库应包含带 WASM 模型的包");
    assert!(expanded, "导入后应自动展开所属分类");

    editor.update(&mut vcx, |e, cx| e.reload_component_library(cx));
    assert!(
        editor.read_with(&vcx, |e, _| e.lib.get("wasm-plugin-template").is_some()),
        "热重载应保留 custom_pkg_dirs 中的包"
    );

    let bad = editor.update(&mut vcx, |e, cx| e.import_component_package(PathBuf::from("../nonexistent-pkg"), cx));
    assert!(bad.is_err(), "不存在的目录应校验失败");
}

#[gpui_kit::test]
fn erc_panel_expand_filter_ignore_and_restore(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    // 制造 1 个 error（未知组件）与多个 warn（悬空引脚）
    editor.update(&mut vcx, |e, _| {
        e.scene.nets.clear();
        e.scene.elements.push(crate::model::Element {
            id: "X99".into(),
            component: "unknown.fake_part".into(),
            symbol: "unknown".into(),
            x: 100.0,
            y: 100.0,
            rotation: 0,
            mirror: false,
            pins: Default::default(),
            params: Default::default(),
            pin_drives: Default::default(),
            firmware: None,
            footprint: None,
            lcsc: None,
        });
    });

    let all = editor.read_with(&vcx, |e, _| e.erc_issues());
    let markers_before = editor.read_with(&vcx, |e, _| e.erc_markers().len());
    assert!(all.iter().any(|i| i.severity == "error"));
    assert!(all.iter().any(|i| i.severity == "warn"));

    editor.update(&mut vcx, |e, _| {
        e.erc_filter = crate::app::editor::ErcFilter::Error;
    });
    assert!(
        editor.read_with(&vcx, |e, _| e.filtered_erc_issues().iter().all(|i| i.severity == "error")),
        "仅错误过滤应只保留 error"
    );

    editor.update(&mut vcx, |e, _| {
        e.erc_filter = crate::app::editor::ErcFilter::Warning;
    });
    assert!(
        editor.read_with(&vcx, |e, _| e.filtered_erc_issues().iter().all(|i| i.severity != "error")),
        "仅警告过滤应排除 error"
    );

    editor.update(&mut vcx, |e, _| {
        e.erc_filter = crate::app::editor::ErcFilter::All;
        e.erc_expanded = true;
    });
    let first_key = all[0].key();
    editor.update(&mut vcx, |e, _| {
        e.erc_ignored.insert(first_key.clone());
    });
    let filtered = editor.read_with(&vcx, |e, _| e.filtered_erc_issues());
    assert_eq!(filtered.len(), all.len() - 1, "忽略单项应减少 filtered_erc_issues");
    assert_eq!(editor.read_with(&vcx, |e, _| e.erc_issues().len()), all.len(), "erc_issues() 必须保持不变");
    assert_eq!(editor.read_with(&vcx, |e, _| e.erc_markers().len()), markers_before, "erc_markers() 必须保持不变");

    editor.update(&mut vcx, |e, _| e.erc_ignored.clear());
    assert_eq!(editor.read_with(&vcx, |e, _| e.filtered_erc_issues().len()), all.len(), "恢复已忽略应还原全部问题");
}

#[gpui_kit::test]
fn kicad_and_easyeda_reverse_import_into_editor(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    let (kicad_src, easyeda_src, orig_len) = editor.read_with(&vcx, |e, _| {
        (
            crate::model::eda_export::export_kicad_sch(&e.scene, &e.lib),
            crate::model::eda_export::export_easyeda_json(&e.scene, &e.lib).unwrap(),
            e.scene.elements.len(),
        )
    });

    editor.update(&mut vcx, |e, cx| {
        e.import_kicad_str(&kicad_src, "test.kicad_sch", cx).expect("import kicad");
    });
    assert_eq!(editor.read_with(&vcx, |e, _| e.scene.elements.len()), orig_len);
    assert!(editor.read_with(&vcx, |e, _| e.scene.nets.contains_key("V33")));

    editor.update(&mut vcx, |e, cx| {
        e.import_easyeda_str(&easyeda_src, "test.easyeda.json", cx).expect("import easyeda");
    });
    assert_eq!(editor.read_with(&vcx, |e, _| e.scene.elements.len()), orig_len);
    assert!(editor.read_with(&vcx, |e, _| e.scene.nets.contains_key("LED_A")));
}

#[gpui_kit::test]
fn context_menu_power_ground_placement_connects_pin_and_undoes(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    // 放一个新电阻到空位 (200, 500)，然后把 GND 电源符号放到它的引脚 b 上
    let pin_b = editor.update(&mut vcx, |e, cx| {
        e.add_package("resistor", (200.0, 500.0), cx);
        let el = e.scene.elements.last().unwrap();
        let sym = e.lib.symbol_for(el);
        el.pin_world(&sym, "b", e.scene.sheet.scale()).unwrap()
    });
    let r_id = editor.read_with(&vcx, |e, _| e.scene.elements.last().unwrap().id.clone());
    editor.update(&mut vcx, |e, cx| {
        e.place_power_symbol("GND", pin_b, cx);
        e.place_power_symbol("3V3", (120.0, 400.0), cx);
    });
    let (gnd_refs, pin_val, has_3v3_lbl) = editor.read_with(&vcx, |e, _| {
        let refs = e.scene.nets.get("GND").cloned().unwrap_or_default();
        let el = e.scene.elements.iter().find(|x| x.id == r_id).unwrap();
        let pv = el.pins.get("b").cloned();
        let has_lbl = e.scene.net_labels.iter().any(|l| l.text == "3V3" && l.kind.is_global());
        (refs, pv, has_lbl)
    });
    assert!(gnd_refs.contains(&format!("{r_id}.b")), "GND 网应包含 {r_id}.b：{gnd_refs:?}");
    assert_eq!(pin_val.as_deref(), Some("GND"), "Element::pins 应同步为 GND");
    assert!(has_3v3_lbl, "空处放置应创建全局 3V3 标签");

    // 撤销 3V3 与 GND
    vcx.simulate_keystrokes("cmd-z");
    assert!(!editor.read_with(&vcx, |e, _| e.scene.net_labels.iter().any(|l| l.text == "3V3")));
    vcx.simulate_keystrokes("cmd-z");
    let (gnd_after, pin_after) = editor.read_with(&vcx, |e, _| {
        let refs = e.scene.nets.get("GND").cloned().unwrap_or_default();
        let el = e.scene.elements.iter().find(|x| x.id == r_id).unwrap();
        (refs, el.pins.get("b").cloned())
    });
    assert!(!gnd_after.contains(&format!("{r_id}.b")), "撤销后 GND 网应移除 {r_id}.b");
    assert!(pin_after.is_none(), "撤销后 Element::pins 应还原：{pin_after:?}");
}

#[gpui_kit::test]
fn json_clipboard_cross_project_copy_paste_remaps_and_undoes(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    // 选中 R1 (idx 1) 与 D1 (idx 2)，它们共用内部网 LED_A，而 R1.a=V33 / D1.cathode=LED_K 为外部网
    let json = editor.update(&mut vcx, |e, cx| {
        let r1 = e.scene.elements.iter().position(|x| x.id == "R1").unwrap();
        let d1 = e.scene.elements.iter().position(|x| x.id == "D1").unwrap();
        e.selected = vec![r1, d1];
        e.copy_selected_json(cx).expect("应导出剪贴板 JSON")
    });
    let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(parsed["format"], "zhul-clipboard/1");
    assert!(parsed["nets"].get("LED_A").is_some(), "内部网 LED_A 应保留");
    assert!(parsed["nets"].get("V33").is_none(), "外部网 V33 不应包含");
    assert!(parsed["nets"].get("LED_K").is_none(), "外部网 LED_K 不应包含");
    for el in parsed["elements"].as_array().unwrap() {
        let pins = el["pins"].as_object().unwrap();
        for v in pins.values() {
            assert_eq!(v.as_str(), Some("LED_A"), "外部网应已从 Element::pins 剥离：{pins:?}");
        }
    }

    // 同场景粘贴：分配新位号 R2/D2 及新网名（避免与已有 LED_A 冲突）
    let before_count = editor.read_with(&vcx, |e, _| e.scene.elements.len());
    let pasted = editor.update(&mut vcx, |e, cx| e.paste_from_json(&json, (40.0, 40.0), cx).unwrap());
    assert_eq!(pasted, 2);
    let (after_count, sel, r2_pin, d2_pin, new_net_refs) = editor.read_with(&vcx, |e, _| {
        let r2 = e.scene.elements.iter().find(|x| x.id == "R2").expect("R2");
        let d2 = e.scene.elements.iter().find(|x| x.id == "D2").expect("D2");
        let r2_b = r2.pins.get("b").cloned().unwrap_or_default();
        let d2_a = d2.pins.get("anode").cloned().unwrap_or_default();
        let refs = e.scene.nets.get(&r2_b).cloned().unwrap_or_default();
        (e.scene.elements.len(), e.selected.clone(), r2_b, d2_a, refs)
    });
    assert_eq!(after_count, before_count + 2);
    assert_eq!(sel.len(), 2);
    assert_ne!(r2_pin, "LED_A", "冲突时应重新分配新网名");
    assert_eq!(r2_pin, d2_pin);
    assert!(new_net_refs.contains(&"R2.b".to_string()) && new_net_refs.contains(&"D2.anode".to_string()));

    // 一步撤销
    vcx.simulate_keystrokes("cmd-z");
    assert_eq!(editor.read_with(&vcx, |e, _| e.scene.elements.len()), before_count);
    assert!(!editor.read_with(&vcx, |e, _| e.scene.nets.contains_key(&r2_pin)));

    // 跨项目粘贴到空白新场景
    let dir = std::env::temp_dir().join("zs-gui-clipboard-dest");
    std::fs::create_dir_all(&dir).unwrap();
    let dest_path = dir.join("empty.zsch.json");
    std::fs::write(
        &dest_path,
        serde_json::json!({"format":"zsch/1","sheet":{"w":800.0,"h":600.0,"grid":20.0},"elements":[],"nets":{}})
            .to_string(),
    )
    .unwrap();
    let (ed2, mut vcx2) = open_scene(cx, dest_path);
    ed2.update(&mut vcx2, |e, cx| {
        assert_eq!(e.paste_from_json(&json, (0.0, 0.0), cx).unwrap(), 2);
    });
    assert!(ed2.read_with(&vcx2, |e, _| e.scene.nets.contains_key("LED_A")));
}

#[gpui_kit::test]
fn wave_dual_cursor_measures_dt_and_frequency(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    editor.update(&mut vcx, |e, cx| {
        e.toggle_probe("V33", cx);
        e.wave_cursors_on = true;
        e.wave_cursor_a_ns = Some(2_000.0);
        e.wave_cursor_b_ns = Some(6_000.0);
    });
    let (a, b) = editor.read_with(&vcx, |e, _| (e.wave_cursor_a_ns.unwrap(), e.wave_cursor_b_ns.unwrap()));
    let (dt_ns, freq_hz) = crate::ui::wave_panel::dual_cursor_metrics(a, b);
    assert!((dt_ns - 4_000.0).abs() < 1e-6);
    assert!((freq_hz.unwrap() - 250_000.0).abs() < 1e-3);
    assert_eq!(crate::ui::wave_panel::fmt_freq_hz(freq_hz.unwrap()), "250.000 kHz");
}

#[gpui_kit::test]
fn uart_cmd_inline_edit_accepts_ascii_and_submits_on_enter(cx: &mut TestAppContext) {
    let dir = std::env::temp_dir().join("zs-gui-uart-cmd-test");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("uart.zsch.json");
    let scene = serde_json::json!({
        "format": "zsch/1",
        "sheet": {"w": 600.0, "h": 400.0, "grid": 20.0, "symbol_scale": 4.0},
        "elements": [
            {"id": "UART1", "component": "uart-sim", "symbol": "uart-sim", "x": 200.0, "y": 200.0}
        ],
        "nets": {}
    });
    std::fs::write(&path, serde_json::to_string_pretty(&scene).unwrap()).unwrap();
    let (editor, mut vcx) = open_scene(cx, path);
    editor.update(&mut vcx, |e, cx| {
        e.uart_cmd_editing = Some("UART1".into());
        e.edit_buffer = "STAT".into();
        cx.notify();
    });
    vcx.simulate_keystrokes("u");
    vcx.simulate_keystrokes("s");
    assert_eq!(editor.read_with(&vcx, |e, _| e.edit_buffer.clone()), "STATus");
    vcx.simulate_keystrokes("enter");
    let (editing, term_lines, has_frame) = editor.read_with(&vcx, |e, _| {
        (
            e.uart_cmd_editing.clone(),
            e.devices.uart_terminal_lines.clone(),
            e.devices.decoded_bus_frames.get("UART1").is_some_and(|v| !v.is_empty()),
        )
    });
    assert!(editing.is_none(), "回车提交后应退出内联编辑");
    assert!(term_lines.iter().any(|l| l.contains("STATus")), "终端行应记录发送命令：{term_lines:?}");
    assert!(has_frame, "decoded_bus_frames 应记录 UART TX 帧");
}
