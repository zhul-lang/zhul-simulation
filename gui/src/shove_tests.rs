//! 推挤布线 UI 测试：拖一条网的中段压到平行邻居上 → 邻居被推开、引脚端点不动；
//! 拖动中退回 → 邻居复原；一次 Cmd+Z 两网同时复原；Esc 全部复原。真实指针事件驱动。

use std::path::PathBuf;

use gpui_kit::{Entity, Modifiers, MouseButton, TestAppContext, VisualTestContext};

use crate::app::editor::Editor;
use crate::ui_tests::{open_scene, screen, wire_point};

type Route = Option<Vec<(f32, f32)>>;

fn scene() -> PathBuf {
    let dir = std::env::temp_dir().join("zs-gui-tests");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("shove.zsch.json");
    let scene = serde_json::json!({
        "format": "zsch/1",
        "sheet": {"w": 1200.0, "h": 900.0, "grid": 20.0, "symbol_scale": 4.0},
        "elements": [
            {"id": "R1", "component": "resistor", "symbol": "resistor.iec", "x": 140, "y": 200},
            {"id": "R2", "component": "resistor", "symbol": "resistor.iec", "x": 600, "y": 200},
            {"id": "R3", "component": "resistor", "symbol": "resistor.iec", "x": 180, "y": 400},
            {"id": "R4", "component": "resistor", "symbol": "resistor.iec", "x": 560, "y": 400}
        ],
        "nets": {"N1": ["R1.a", "R2.a"], "N2": ["R3.a", "R4.a"]},
        // N1 中段 y=100；N2 中段 y=140（相距 40，互不干扰）
        "net_routes": {
            "N1": [[-20.0, 200.0], [-20.0, 100.0], [440.0, 100.0], [440.0, 200.0]],
            "N2": [[20.0, 400.0], [20.0, 140.0], [400.0, 140.0], [400.0, 400.0]]
        },
        "values": {}, "io_v": 3.3
    });
    std::fs::write(&path, serde_json::to_string_pretty(&scene).unwrap()).unwrap();
    path
}

fn routes(editor: &Entity<Editor>, vcx: &VisualTestContext) -> (Route, Route, usize) {
    editor.read_with(vcx, |e, _| (e.scene.net_routes.get("N1").cloned(), e.scene.net_routes.get("N2").cloned(), e.undo.len()))
}

fn move_to(vcx: &mut VisualTestContext, from: (f32, f32), dy: f32) {
    for k in 1..=4 {
        let f = k as f32 / 4.0;
        vcx.simulate_mouse_move(screen((from.0, from.1 + dy * f)), Some(MouseButton::Left), Modifiers::default());
    }
}

fn has_y(r: &Route, y: f32) -> bool {
    r.as_ref().map(|v| v.iter().any(|p| (p.1 - y).abs() < 1e-3)).unwrap_or(false)
}

#[gpui_kit::test]
fn dragging_wire_onto_parallel_neighbor_shoves_it_with_one_undo(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open_scene(cx, scene());
    let (n1_0, n2_0, undo0) = routes(&editor, &vcx);

    let w = wire_point(&editor, &vcx, "N1");
    assert!((w.1 - 100.0).abs() < 1e-3, "应抓到 N1 中段：{w:?}");
    vcx.simulate_click(screen(w), Modifiers::default());
    vcx.simulate_mouse_down(screen(w), MouseButton::Left, Modifiers::default());
    move_to(&mut vcx, w, 40.0);
    let (n1, n2, _) = routes(&editor, &vcx);
    assert!(has_y(&n1, 140.0), "N1 中段应拖到 y=140：{n1:?}");
    assert!(has_y(&n2, 160.0) && !has_y(&n2, 140.0), "N2 中段应被推到 y=160：{n2:?}");
    let n2v = n2.clone().unwrap();
    assert_eq!((n2v.first().copied(), n2v.last().copied()), (Some((20.0, 400.0)), Some((400.0, 400.0))), "N2 引脚端点不动");

    // 拖动中退回原处 → 邻居复原（以快照为基准，不累积）
    move_to(&mut vcx, (w.0, w.1 + 40.0), -40.0);
    assert_eq!(routes(&editor, &vcx).1, n2_0, "退回后 N2 应复原");
    move_to(&mut vcx, w, 40.0);
    vcx.simulate_mouse_up(screen((w.0, w.1 + 40.0)), MouseButton::Left, Modifiers::default());
    let (n1, n2, undo1) = routes(&editor, &vcx);
    assert!(has_y(&n1, 140.0) && has_y(&n2, 160.0), "释放后保持推挤结果");
    assert_eq!(undo1, undo0 + 1, "拖线 + 推挤应合成一步撤销");

    vcx.simulate_keystrokes("cmd-z");
    let (n1, n2, _) = routes(&editor, &vcx);
    assert_eq!((n1, n2), (n1_0.clone(), n2_0.clone()), "一次撤销应同时恢复两条网");

    // Esc：拖动中取消 → 两条网都回到按下前
    let w = wire_point(&editor, &vcx, "N1");
    vcx.simulate_click(screen(w), Modifiers::default());
    vcx.simulate_mouse_down(screen(w), MouseButton::Left, Modifiers::default());
    move_to(&mut vcx, w, 40.0);
    assert!(has_y(&routes(&editor, &vcx).1, 160.0), "再次拖动应推开 N2");
    vcx.simulate_keystrokes("escape");
    vcx.simulate_mouse_up(screen((w.0, w.1 + 40.0)), MouseButton::Left, Modifiers::default());
    let (n1, n2, undo2) = routes(&editor, &vcx);
    assert_eq!((n1, n2), (n1_0, n2_0), "Esc 后两条网都应复原");
    assert_eq!(undo2, undo0, "Esc 不写撤销");
}

/// 三网级联场景：在基础场景上再加 N3（中段 y=170，竖段在 x=-60/480，避开 N1/N2 的竖段）。
/// N1 中段拖到 y=140 → N2 被推到 160 → N2 与 N3 只剩 10 → N3 被级联推到 180。
fn scene3() -> PathBuf {
    let dir = std::env::temp_dir().join("zs-gui-tests");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("shove3.zsch.json");
    let scene = serde_json::json!({
        "format": "zsch/1",
        "sheet": {"w": 1200.0, "h": 900.0, "grid": 20.0, "symbol_scale": 4.0},
        "elements": [
            {"id": "R1", "component": "resistor", "symbol": "resistor.iec", "x": 140, "y": 200},
            {"id": "R2", "component": "resistor", "symbol": "resistor.iec", "x": 600, "y": 200},
            {"id": "R3", "component": "resistor", "symbol": "resistor.iec", "x": 180, "y": 400},
            {"id": "R4", "component": "resistor", "symbol": "resistor.iec", "x": 560, "y": 400},
            {"id": "R5", "component": "resistor", "symbol": "resistor.iec", "x": 100, "y": 600},
            {"id": "R6", "component": "resistor", "symbol": "resistor.iec", "x": 640, "y": 600}
        ],
        "nets": {"N1": ["R1.a", "R2.a"], "N2": ["R3.a", "R4.a"], "N3": ["R5.a", "R6.a"]},
        "net_routes": {
            "N1": [[-20.0, 200.0], [-20.0, 100.0], [440.0, 100.0], [440.0, 200.0]],
            "N2": [[20.0, 400.0], [20.0, 140.0], [400.0, 140.0], [400.0, 400.0]],
            "N3": [[-60.0, 600.0], [-60.0, 170.0], [480.0, 170.0], [480.0, 600.0]]
        },
        "values": {}, "io_v": 3.3
    });
    std::fs::write(&path, serde_json::to_string_pretty(&scene).unwrap()).unwrap();
    path
}

fn route_of(editor: &Entity<Editor>, vcx: &VisualTestContext, net: &str) -> Route {
    editor.read_with(vcx, |e, _| e.scene.net_routes.get(net).cloned())
}

#[gpui_kit::test]
fn cascade_shove_pushes_neighbor_of_neighbor_with_one_undo(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open_scene(cx, scene3());
    let (n2_0, n3_0) = (route_of(&editor, &vcx, "N2"), route_of(&editor, &vcx, "N3"));
    let undo0 = editor.read_with(&vcx, |e, _| e.undo.len());

    let w = wire_point(&editor, &vcx, "N1");
    assert!((w.1 - 100.0).abs() < 1e-3, "应抓到 N1 中段：{w:?}");
    vcx.simulate_click(screen(w), Modifiers::default());
    vcx.simulate_mouse_down(screen(w), MouseButton::Left, Modifiers::default());
    move_to(&mut vcx, w, 40.0);
    let (n2, n3) = (route_of(&editor, &vcx, "N2"), route_of(&editor, &vcx, "N3"));
    assert!(has_y(&n2, 160.0), "N2 应被直接推到 y=160：{n2:?}");
    assert!(has_y(&n3, 180.0) && !has_y(&n3, 170.0), "N3 应被 N2 级联推到 y=180：{n3:?}");
    let n3v = n3.clone().unwrap();
    assert_eq!((n3v.first().copied(), n3v.last().copied()), (Some((-60.0, 600.0)), Some((480.0, 600.0))), "N3 引脚端点不动");

    // 拖动中退回原处 → 整条推挤链复原（以快照为基准，不累积）
    move_to(&mut vcx, (w.0, w.1 + 40.0), -40.0);
    assert_eq!((route_of(&editor, &vcx, "N2"), route_of(&editor, &vcx, "N3")), (n2_0.clone(), n3_0.clone()), "退回后 N2/N3 应复原");
    move_to(&mut vcx, w, 40.0);
    vcx.simulate_mouse_up(screen((w.0, w.1 + 40.0)), MouseButton::Left, Modifiers::default());
    assert_eq!(editor.read_with(&vcx, |e, _| e.undo.len()), undo0 + 1, "拖线 + 级联推挤应合成一步撤销");

    vcx.simulate_keystrokes("cmd-z");
    assert_eq!((route_of(&editor, &vcx, "N2"), route_of(&editor, &vcx, "N3")), (n2_0, n3_0), "一次撤销应恢复整条推挤链");
}
