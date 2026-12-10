//! 多端网推挤（P1）UI 测试：真实指针事件驱动（down → 多次 move → up）。
//!
//! 场景：三端网 N1（R1.a / R2.a / R3.a）预置水平主干 y=100，x 投影 [-20, 440]；
//! 两端网 N2（R4.a / R5.a）手动走线中段 y=140，x 范围 [20, 400]，与主干平行且投影重叠、间距 40（互不干扰）。
//! 守护：
//! 1. 拖主干压到 N2 上 → N2 被推开（引脚端点不动），主干 + N2 一步撤销；Esc 两者都复原、不写撤销；
//! 2. 拖 N2 压到主干上 → 主干只平移 `coord`（吸附网格、方向不变），N2 + 主干一步撤销，重做可恢复。

use std::path::PathBuf;

use gpui_kit::{Entity, Modifiers, MouseButton, TestAppContext, VisualTestContext};

use crate::app::editor::Editor;
use crate::engine::{Trunk, TrunkAxis};
use crate::ui_tests::{open_scene, screen, wire_point};

type Route = Option<Vec<(f32, f32)>>;

/// 写出测试场景（每个测试用不同文件名，避免并行测试互相覆盖）。
fn scene(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join("zs-gui-tests");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    let scene = serde_json::json!({
        "format": "zsch/1",
        "sheet": {"w": 1200.0, "h": 900.0, "grid": 20.0, "symbol_scale": 4.0},
        "elements": [
            {"id": "R1", "component": "resistor", "symbol": "resistor.iec", "x": 140, "y": 200},
            {"id": "R2", "component": "resistor", "symbol": "resistor.iec", "x": 600, "y": 200},
            // R3 放在 x=300：分支 x 远离主干抓取点与 N2 中段抓取点
            {"id": "R3", "component": "resistor", "symbol": "resistor.iec", "x": 300, "y": 560},
            {"id": "R4", "component": "resistor", "symbol": "resistor.iec", "x": 180, "y": 400},
            {"id": "R5", "component": "resistor", "symbol": "resistor.iec", "x": 560, "y": 400}
        ],
        "nets": {"N1": ["R1.a", "R2.a", "R3.a"], "N2": ["R4.a", "R5.a"]},
        "net_trunks": {"N1": {"axis": "Horizontal", "coord": 100.0}},
        "net_routes": {"N2": [[20.0, 400.0], [20.0, 140.0], [400.0, 140.0], [400.0, 400.0]]},
        "values": {}, "io_v": 3.3
    });
    std::fs::write(&path, serde_json::to_string_pretty(&scene).unwrap()).unwrap();
    path
}

/// 当前 (N1 主干, N2 走线, 撤销栈长度)。
fn state(editor: &Entity<Editor>, vcx: &VisualTestContext) -> (Option<Trunk>, Route, usize) {
    editor.read_with(vcx, |e, _| (e.scene.net_trunks.get("N1").copied(), e.scene.net_routes.get("N2").cloned(), e.undo.len()))
}

/// 走线是否有点落在 y 上。
fn has_y(r: &Route, y: f32) -> bool {
    r.as_ref().map(|v| v.iter().any(|p| (p.1 - y).abs() < 1e-3)).unwrap_or(false)
}

/// 主干 1/4 处的抓取点（远离分支），并断言前置条件。
fn trunk_point(editor: &Entity<Editor>, vcx: &VisualTestContext) -> (f32, f32) {
    editor.read_with(vcx, |e, _| {
        let (_, l) = e.trunk_layout("N1").expect("N1 应是主干网");
        assert_eq!(l.trunk.len(), 2, "前置：主干应有两端点：{l:?}");
        let (a, b) = (l.trunk[0], l.trunk[1]);
        let p = (a.x + (b.x - a.x) * 0.25, a.y);
        for br in &l.branches {
            assert!((br[0].x - p.0).abs() > 30.0, "前置：抓取点应远离分支：{p:?} {br:?}");
        }
        p
    })
}

/// 分 4 步纵向移动 dy（按键已按下，越过死区，模拟真实拖动）。
fn move_by(vcx: &mut VisualTestContext, from: (f32, f32), dy: f32) {
    for k in 1..=4 {
        let f = k as f32 / 4.0;
        vcx.simulate_mouse_move(screen((from.0, from.1 + dy * f)), Some(MouseButton::Left), Modifiers::default());
    }
}

#[gpui_kit::test]
fn dragging_trunk_onto_two_pin_net_shoves_it_with_one_undo(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open_scene(cx, scene("trunk_shove_a.zsch.json"));
    let (t0, n2_0, undo0) = state(&editor, &vcx);
    assert_eq!(t0, Some(Trunk { axis: TrunkAxis::Horizontal, coord: 100.0 }), "前置：主干 y=100");
    assert!(has_y(&n2_0, 140.0), "前置：N2 中段 y=140：{n2_0:?}");

    // 主干 100 → 140：压到 N2 中段上，N2 应被推到 160（向外吸附网格）
    let w = trunk_point(&editor, &vcx);
    vcx.simulate_mouse_down(screen(w), MouseButton::Left, Modifiers::default());
    move_by(&mut vcx, w, 40.0);
    let (t, n2, _) = state(&editor, &vcx);
    assert_eq!(t.map(|t| t.coord), Some(140.0), "主干应跟手");
    assert!(has_y(&n2, 160.0) && !has_y(&n2, 140.0), "N2 中段应被推到 y=160：{n2:?}");
    let v = n2.clone().unwrap();
    assert_eq!((v.first().copied(), v.last().copied()), (Some((20.0, 400.0)), Some((400.0, 400.0))), "N2 引脚端点不动");

    // 拖动中退回 → N2 复原（以快照为基准，不累积）
    move_by(&mut vcx, (w.0, w.1 + 40.0), -40.0);
    assert_eq!(state(&editor, &vcx).1, n2_0, "主干退回后 N2 应复原");
    move_by(&mut vcx, w, 40.0);
    vcx.simulate_mouse_up(screen((w.0, w.1 + 40.0)), MouseButton::Left, Modifiers::default());
    let (t, n2, undo1) = state(&editor, &vcx);
    assert_eq!(t.map(|t| t.coord), Some(140.0));
    assert!(has_y(&n2, 160.0), "释放后保持推挤结果");
    assert_eq!(undo1, undo0 + 1, "拖主干 + 推挤应合成一步撤销");

    vcx.simulate_keystrokes("cmd-z");
    let (t, n2, _) = state(&editor, &vcx);
    assert_eq!((t, n2), (t0, n2_0.clone()), "一次撤销应同时恢复主干与 N2");

    // Esc：拖动中取消 → 主干与 N2 都回到按下前，不写撤销
    let w = trunk_point(&editor, &vcx);
    vcx.simulate_mouse_down(screen(w), MouseButton::Left, Modifiers::default());
    move_by(&mut vcx, w, 40.0);
    assert!(has_y(&state(&editor, &vcx).1, 160.0), "再次拖动应推开 N2");
    vcx.simulate_keystrokes("escape");
    vcx.simulate_mouse_up(screen((w.0, w.1 + 40.0)), MouseButton::Left, Modifiers::default());
    let (t, n2, undo2) = state(&editor, &vcx);
    assert_eq!((t, n2), (t0, n2_0), "Esc 后全部复原");
    assert_eq!(undo2, undo0, "Esc 不写撤销");
}

#[gpui_kit::test]
fn dragging_two_pin_net_onto_trunk_shifts_trunk_coord_with_one_undo(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open_scene(cx, scene("trunk_shove_b.zsch.json"));
    let (t0, n2_0, undo0) = state(&editor, &vcx);
    let pins0 = editor.read_with(&vcx, |e, _| e.scene.nets.get("N1").cloned());

    // N2 中段 140 → 100：压到主干上，主干应只平移 coord（吸附网格，方向不变）
    let w = wire_point(&editor, &vcx, "N2");
    assert!((w.1 - 140.0).abs() < 1e-3, "应抓到 N2 中段：{w:?}");
    vcx.simulate_click(screen(w), Modifiers::default());
    vcx.simulate_mouse_down(screen(w), MouseButton::Left, Modifiers::default());
    move_by(&mut vcx, w, -40.0);
    let (t, n2, _) = state(&editor, &vcx);
    assert!(has_y(&n2, 100.0), "N2 中段应拖到 y=100：{n2:?}");
    let t = t.expect("主干仍在");
    assert_eq!(t.axis, TrunkAxis::Horizontal, "推挤不改主干方向");
    assert!((t.coord - 100.0).abs() >= 20.0 - 1e-3, "主干应被推开至少一个间距：{t:?}");
    assert_eq!(t.coord % 20.0, 0.0, "被推主干应吸附网格：{t:?}");
    vcx.simulate_mouse_up(screen((w.0, w.1 - 40.0)), MouseButton::Left, Modifiers::default());
    let (t1, n2_1, undo1) = state(&editor, &vcx);
    assert_eq!(t1, Some(t), "释放后保持推挤结果");
    assert_eq!(undo1, undo0 + 1, "拖线 + 推主干应合成一步撤销");
    let pins1 = editor.read_with(&vcx, |e, _| e.scene.nets.get("N1").cloned());
    assert_eq!(pins1, pins0, "主干被推不改网表");

    vcx.simulate_keystrokes("cmd-z");
    let (t, n2, _) = state(&editor, &vcx);
    assert_eq!((t, n2), (t0, n2_0), "一次撤销应同时恢复 N2 与主干");
    vcx.simulate_keystrokes("cmd-shift-z");
    let (t, n2, _) = state(&editor, &vcx);
    assert_eq!((t, n2), (t1, n2_1), "重做应同时恢复推挤结果");
}
