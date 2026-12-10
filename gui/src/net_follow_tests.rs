//! 多端网（>2 引脚）走线跟随引脚：移动网上任意元件后，网内每个引脚都必须落在某条线段端点上（不断线）。
//!
//! 不变量来源：`model/routing.rs::all_segments` —— 手动折线只作用于首对引脚（由 `app/route_follow.rs` 重锚），
//! 其余引脚对每帧按当前引脚坐标自动路由。这里用真实指针事件守护整条链路。

use std::path::PathBuf;

use gpui_kit::{Entity, Modifiers, MouseButton, TestAppContext, VisualTestContext};

use crate::app::editor::Editor;
use crate::ui_tests::{element_point, elem_pos, open_scene, screen};

const NET: &str = "N1";

fn scene_three_pin_net() -> PathBuf {
    let dir = std::env::temp_dir().join("zs-gui-tests");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("three_pin_net.zsch.json");
    let scene = serde_json::json!({
        "format": "zsch/1",
        "sheet": {"w": 1200.0, "h": 900.0, "grid": 20.0, "symbol_scale": 4.0},
        "elements": [
            {"id": "R1", "component": "resistor", "symbol": "resistor.iec", "x": 140, "y": 200},
            {"id": "R2", "component": "resistor", "symbol": "resistor.iec", "x": 600, "y": 200},
            {"id": "R3", "component": "resistor", "symbol": "resistor.iec", "x": 340, "y": 520, "rotation": 90}
        ],
        "nets": {"N1": ["R1.a", "R2.a", "R3.a"]},
        // 首对引脚 R1.a(-20,200) → R2.a(440,200) 的手动折线：从上方绕开 R1/R2 本体
        "net_routes": {"N1": [[-20.0, 200.0], [-20.0, 100.0], [440.0, 100.0], [440.0, 200.0]]},
        "values": {}, "io_v": 3.3
    });
    std::fs::write(&path, serde_json::to_string_pretty(&scene).unwrap()).unwrap();
    path
}

/// 网内不在任何线段端点上的引脚（空 = 全部连着）。
fn detached_pins(editor: &Entity<Editor>, vcx: &VisualTestContext) -> Vec<String> {
    editor.read_with(vcx, |e, _| {
        let segs: Vec<_> = e.segs().into_iter().filter(|s| s.net == NET).collect();
        let refs = e.scene.nets.get(NET).cloned().unwrap_or_default();
        refs.into_iter()
            .filter(|r| {
                let Some(p) = e.pin_world_ref(r) else { return true };
                let near = |q: (f32, f32)| (q.0 - p.0).abs() < 0.5 && (q.1 - p.1).abs() < 0.5;
                !segs.iter().any(|s| near(s.a) || near(s.b))
            })
            .collect()
    })
}

fn drag_element(editor: &Entity<Editor>, vcx: &mut VisualTestContext, idx: usize, d: (f32, f32)) {
    let from = element_point(editor, vcx, idx);
    vcx.simulate_mouse_down(screen(from), MouseButton::Left, Modifiers::default());
    for k in 1..=4 {
        let f = k as f32 / 4.0;
        vcx.simulate_mouse_move(screen((from.0 + d.0 * f, from.1 + d.1 * f)), Some(MouseButton::Left), Modifiers::default());
    }
    let to = (from.0 + d.0, from.1 + d.1);
    vcx.simulate_mouse_up(screen(to), MouseButton::Left, Modifiers::default());
}

#[gpui_kit::test]
fn moving_any_element_of_multi_pin_net_keeps_every_pin_wired(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open_scene(cx, scene_three_pin_net());
    assert!(detached_pins(&editor, &vcx).is_empty(), "初始：三个引脚都应连着：{:?}", detached_pins(&editor, &vcx));

    // 依次拖动第三个引脚所在元件（非首对）、首对两端元件
    for (idx, d) in [(2usize, (80.0, 40.0)), (0, (-40.0, 60.0)), (1, (60.0, -40.0))] {
        let p0 = elem_pos(&editor, &vcx, idx);
        drag_element(&editor, &mut vcx, idx, d);
        assert_ne!(elem_pos(&editor, &vcx, idx), p0, "元件 {idx} 应被拖动");
        let bad = detached_pins(&editor, &vcx);
        assert!(bad.is_empty(), "拖动元件 {idx} 后引脚不应断线：{bad:?}");
        let route_ok = editor.read_with(&vcx, |e, _| e.scene.net_routes.get(NET).map(|r| r.len() >= 2).unwrap_or(false));
        assert!(route_ok, "手动折线应保留（跟随，而不是被清掉）");
    }

    // 三步撤销：每一步都不断线，最后回到初始位置
    for _ in 0..3 {
        vcx.simulate_keystrokes("cmd-z");
        let bad = detached_pins(&editor, &vcx);
        assert!(bad.is_empty(), "撤销后引脚不应断线：{bad:?}");
    }
    assert_eq!(elem_pos(&editor, &vcx, 2), (340.0, 520.0), "撤销应回到初始位置");
}
