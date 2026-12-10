//! 多端网主干-分支（P1-4）UI 测试：真实指针事件驱动（down → 多次 move → up）。
//!
//! 场景：三个电阻的 `a` 脚组成三端网 N1，并预置水平主干 y=100。守护：
//! 1. 渲染：N1 按"主干 + 垂直分支"出线，主干覆盖所有引脚的 x 投影；
//! 2. 拖主干：只改主干坐标（吸附网格），一步撤销；Esc 复原且不写撤销；点击零变化；
//! 3. 并网：把第三个引脚接进两端网 → 自动建主干，并清掉旧的两端手动走线，撤销整体回退。

use std::path::PathBuf;

use gpui_kit::{Entity, Modifiers, MouseButton, TestAppContext, VisualTestContext};

use crate::app::editor::Editor;
use crate::engine::{Trunk, TrunkAxis};
use crate::ui_tests::{open_scene, screen};

/// 写出测试场景；`with_trunk = false` 时 N1 只有两端（R1.a / R2.a），用于测试并网自动建主干。
fn scene(name: &str, with_trunk: bool) -> PathBuf {
    let dir = std::env::temp_dir().join("zs-gui-tests");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    let nets = if with_trunk {
        serde_json::json!({"N1": ["R1.a", "R2.a", "R3.a"]})
    } else {
        serde_json::json!({"N1": ["R1.a", "R2.a"]})
    };
    let mut scene = serde_json::json!({
        "format": "zsch/1",
        "sheet": {"w": 1200.0, "h": 900.0, "grid": 20.0, "symbol_scale": 4.0},
        "elements": [
            {"id": "R1", "component": "resistor", "symbol": "resistor.iec", "x": 140, "y": 200},
            {"id": "R2", "component": "resistor", "symbol": "resistor.iec", "x": 600, "y": 200},
            {"id": "R3", "component": "resistor", "symbol": "resistor.iec", "x": 380, "y": 500}
        ],
        "nets": nets,
        "values": {}, "io_v": 3.3
    });
    if with_trunk {
        scene["net_trunks"] = serde_json::json!({"N1": {"axis": "Horizontal", "coord": 100.0}});
    } else {
        // 两端网带一条手动走线：并网建主干后它应被清掉（否则成为不参与渲染的脏数据）
        scene["net_routes"] = serde_json::json!({"N1": [[-20.0, 200.0], [-20.0, 100.0], [440.0, 100.0], [440.0, 200.0]]});
    }
    std::fs::write(&path, serde_json::to_string_pretty(&scene).unwrap()).unwrap();
    path
}

fn trunk(editor: &Entity<Editor>, vcx: &VisualTestContext) -> Option<Trunk> {
    editor.read_with(vcx, |e, _| e.scene.net_trunks.get("N1").copied())
}

fn undo_len(editor: &Entity<Editor>, vcx: &VisualTestContext) -> usize {
    editor.read_with(vcx, |e, _| e.undo.len())
}

/// 主干上的一个空白抓取点：主干 1/4 处（远离三条分支的接点），并断言前置条件。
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

/// 按下后分 4 步纵向移动 dy（越过死区，模拟真实拖动）。
fn press_and_drag(vcx: &mut VisualTestContext, from: (f32, f32), dy: f32) {
    vcx.simulate_mouse_down(screen(from), MouseButton::Left, Modifiers::default());
    for k in 1..=4 {
        let f = k as f32 / 4.0;
        vcx.simulate_mouse_move(screen((from.0, from.1 + dy * f)), Some(MouseButton::Left), Modifiers::default());
    }
}

#[gpui_kit::test]
fn multi_pin_net_renders_as_trunk_and_branches(cx: &mut TestAppContext) {
    let (editor, vcx) = open_scene(cx, scene("trunk_render.zsch.json", true));
    editor.read_with(&vcx, |e, _| {
        let pins: Vec<(f32, f32)> = ["R1.a", "R2.a", "R3.a"].iter().map(|r| e.pin_world_ref(r).expect("引脚")).collect();
        let segs: Vec<_> = e.segs().into_iter().filter(|s| s.net == "N1").collect();
        let (lo, hi) = pins.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), p| (a.min(p.0), b.max(p.0)));
        // 主干：y=100 的水平段覆盖全部引脚 x 投影
        assert!(
            segs.iter().any(|s| s.is_horizontal() && (s.a.1 - 100.0).abs() < 1e-3 && s.a.0.min(s.b.0) <= lo + 1e-3 && s.a.0.max(s.b.0) >= hi - 1e-3),
            "应有覆盖 [{lo},{hi}] 的主干：{segs:?}"
        );
        // 每个引脚都有一条竖直分支连到主干
        for p in &pins {
            assert!(
                segs.iter().any(|s| s.is_vertical() && (s.a.0 - p.0).abs() < 1e-3 && [s.a.1, s.b.1].contains(&p.1) && [s.a.1, s.b.1].contains(&100.0)),
                "引脚 {p:?} 应有竖直分支接到主干：{segs:?}"
            );
        }
        assert!(segs.iter().all(|s| s.is_horizontal() || s.is_vertical()), "全部正交");
    });
}

#[gpui_kit::test]
fn dragging_trunk_moves_only_its_coord_with_one_undo(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open_scene(cx, scene("trunk_drag.zsch.json", true));
    let t0 = trunk(&editor, &vcx);
    assert_eq!(t0, Some(Trunk { axis: TrunkAxis::Horizontal, coord: 100.0 }));
    let undo0 = undo_len(&editor, &vcx);
    let w = trunk_point(&editor, &vcx);

    // 点击（2px 抖动在死区内）：只选中，几何零变化
    vcx.simulate_mouse_down(screen(w), MouseButton::Left, Modifiers::default());
    vcx.simulate_mouse_move(screen((w.0, w.1 + 2.0)), Some(MouseButton::Left), Modifiers::default());
    vcx.simulate_mouse_up(screen((w.0, w.1 + 2.0)), MouseButton::Left, Modifiers::default());
    assert_eq!((trunk(&editor, &vcx), undo_len(&editor, &vcx)), (t0, undo0), "点击主干：几何与撤销栈不变");

    // 拖 40px：主干 y 100 → 140，引脚不动，一步撤销
    press_and_drag(&mut vcx, w, 40.0);
    assert_eq!(trunk(&editor, &vcx).map(|t| t.coord), Some(140.0), "拖动中主干应跟手（吸附网格）");
    vcx.simulate_mouse_up(screen((w.0, w.1 + 40.0)), MouseButton::Left, Modifiers::default());
    assert_eq!(trunk(&editor, &vcx), Some(Trunk { axis: TrunkAxis::Horizontal, coord: 140.0 }));
    assert_eq!(undo_len(&editor, &vcx), undo0 + 1, "拖主干应正好一步撤销");
    let no_route = editor.read_with(&vcx, |e, _| !e.scene.net_routes.contains_key("N1"));
    assert!(no_route, "主干网拖动不应写两端手动走线");
    vcx.simulate_keystrokes("cmd-z");
    assert_eq!(trunk(&editor, &vcx), t0, "Cmd+Z 主干回到 y=100");

    // Esc：拖动中取消 → 回到按下前，不写撤销
    let w = trunk_point(&editor, &vcx);
    press_and_drag(&mut vcx, w, -60.0);
    assert_eq!(trunk(&editor, &vcx).map(|t| t.coord), Some(40.0), "再次拖动应跟手");
    vcx.simulate_keystrokes("escape");
    vcx.simulate_mouse_up(screen((w.0, w.1 - 60.0)), MouseButton::Left, Modifiers::default());
    assert_eq!(trunk(&editor, &vcx), t0, "Esc 后主干复原");
    assert_eq!(undo_len(&editor, &vcx), undo0, "Esc 不写撤销");
}

#[gpui_kit::test]
fn connecting_third_pin_builds_trunk_in_one_undo(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open_scene(cx, scene("trunk_connect.zsch.json", false));
    assert!(trunk(&editor, &vcx).is_none(), "前置：两端网无主干");
    let (routes0, undo0) = editor.read_with(&vcx, |e, _| (e.scene.net_routes.clone(), e.undo.len()));
    editor.update(&mut vcx, |e, cx| {
        let idx = |id: &str| e.scene.elements.iter().position(|x| x.id == id).expect("元件");
        let (r3, r1) = (idx("R3"), idx("R1"));
        e.connect((r3, "a".into()), (r1, "a".into()), cx);
    });
    let (refs, t, has_route) = editor.read_with(&vcx, |e, _| {
        (e.scene.nets.get("N1").cloned().unwrap_or_default(), e.scene.net_trunks.get("N1").copied(), e.scene.net_routes.contains_key("N1"))
    });
    assert_eq!(refs.len(), 3, "R3.a 应并入 N1：{refs:?}");
    let t = t.expect("并网成三端后应自动建主干");
    assert_eq!(t.axis, TrunkAxis::Horizontal, "引脚横向铺开 → 水平主干：{t:?}");
    assert_eq!(t.coord % 20.0, 0.0, "主干坐标应吸附网格：{t:?}");
    assert!(!has_route, "建主干后旧的两端手动走线应清除");
    assert_eq!(undo_len(&editor, &vcx), undo0 + 1, "并网 + 建主干一步撤销");

    vcx.simulate_keystrokes("cmd-z");
    let (n, t, routes) = editor.read_with(&vcx, |e, _| {
        (e.scene.nets.get("N1").map(|r| r.len()), e.scene.net_trunks.get("N1").copied(), e.scene.net_routes.clone())
    });
    assert_eq!((n, t), (Some(2), None), "撤销后回到两端网、无主干");
    assert_eq!(routes, routes0, "撤销后手动走线恢复");
}
