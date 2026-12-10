//! 命中优先级与容差随缩放稳定：容差以**屏幕像素**计（`tol_px / zoom`），
//! 同一屏幕距离在 zoom 0.5 / 1 / 2 下命中结果必须一致。用真实指针事件驱动。

use std::path::PathBuf;

use gpui_kit::{point, px, Entity, Modifiers, MouseButton, TestAppContext, VisualTestContext};

use crate::app::editor::Editor;
use crate::ui_tests::{element_point, open_scene};

const NET: &str = "N1";
const WIRE_Y: f32 = 100.0;

fn scene() -> PathBuf {
    let dir = std::env::temp_dir().join("zs-gui-tests");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("zoom_hit.zsch.json");
    let scene = serde_json::json!({
        "format": "zsch/1",
        "sheet": {"w": 1200.0, "h": 900.0, "grid": 20.0, "symbol_scale": 4.0},
        "elements": [
            {"id": "R1", "component": "resistor", "symbol": "resistor.iec", "x": 140, "y": 200},
            {"id": "R2", "component": "resistor", "symbol": "resistor.iec", "x": 600, "y": 200},
            {"id": "R3", "component": "resistor", "symbol": "resistor.iec", "x": 340, "y": 520}
        ],
        "nets": {"N1": ["R1.a", "R2.a"]},
        "net_routes": {"N1": [[-20.0, 200.0], [-20.0, 100.0], [440.0, 100.0], [440.0, 200.0]]},
        "values": {}, "io_v": 3.3
    });
    std::fs::write(&path, serde_json::to_string_pretty(&scene).unwrap()).unwrap();
    path
}

/// 设定缩放，并把相机对准世界点 `w`（让目标落在窗口内 (600,400) 附近），返回 `w` 的窗口坐标。
fn aim(editor: &Entity<Editor>, vcx: &mut VisualTestContext, zoom: f32, w: (f32, f32)) -> (f32, f32) {
    editor.update(vcx, |e, cx| {
        e.zoom = zoom;
        let probe = e.w2s(e.cam);
        e.cam = (w.0 - (600.0 - probe.0) / zoom, w.1 - (400.0 - probe.1) / zoom);
        cx.notify();
        e.w2s(w)
    })
}

fn click(vcx: &mut VisualTestContext, s: (f32, f32)) {
    let p = point(px(s.0), px(s.1));
    vcx.simulate_mouse_down(p, MouseButton::Left, Modifiers::default());
    vcx.simulate_mouse_up(p, MouseButton::Left, Modifiers::default());
}

fn selection(editor: &Entity<Editor>, vcx: &VisualTestContext) -> (Vec<usize>, Vec<String>) {
    editor.read_with(vcx, |e, _| (e.selected.to_vec(), e.selected_nets.clone()))
}

/// 线上一个不被网名标签/元件覆盖的点（在当前缩放下判断）。
fn clear_wire_x(editor: &Entity<Editor>, vcx: &VisualTestContext) -> f32 {
    editor.read_with(vcx, |e, _| {
        for x in [60.0_f32, 100.0, 140.0, 260.0, 300.0, 340.0, 200.0] {
            let ok = |y: f32| e.net_label_at((x, y)).is_none() && e.hit((x, y)).is_none();
            if ok(WIRE_Y) && ok(WIRE_Y - 12.0 / e.zoom) && ok(WIRE_Y - 3.0 / e.zoom) {
                return x;
            }
        }
        panic!("找不到不被标签覆盖的线上点");
    })
}

#[gpui_kit::test]
fn hit_tolerance_and_priority_are_stable_across_zoom(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open_scene(cx, scene());
    let nets0 = editor.read_with(&vcx, |e, _| e.scene.nets.clone());
    for zoom in [0.5_f32, 1.0, 2.0] {
        // 1) 离线 3 屏幕像素 → 选中网
        aim(&editor, &mut vcx, zoom, (200.0, WIRE_Y));
        let x = clear_wire_x(&editor, &vcx);
        let s = aim(&editor, &mut vcx, zoom, (x, WIRE_Y - 3.0 / zoom));
        click(&mut vcx, s);
        let (sel, nets) = selection(&editor, &vcx);
        assert_eq!(nets, vec![NET.to_string()], "zoom {zoom}: 离线 3px 应选中网 N1（元件选择 {sel:?}）");
        assert!(sel.is_empty(), "zoom {zoom}: 点线不应选中元件：{sel:?}");

        // 2) 离线 12 屏幕像素 → 不命中，清空选择
        let s = aim(&editor, &mut vcx, zoom, (x, WIRE_Y - 12.0 / zoom));
        click(&mut vcx, s);
        let (sel, nets) = selection(&editor, &vcx);
        assert!(nets.is_empty() && sel.is_empty(), "zoom {zoom}: 离线 12px 不应命中：nets={nets:?} sel={sel:?}");

        // 3) 元件本体 → 只选中元件
        aim(&editor, &mut vcx, zoom, (340.0, 520.0));
        let w = element_point(&editor, &vcx, 2);
        let s = aim(&editor, &mut vcx, zoom, w);
        click(&mut vcx, s);
        let (sel, nets) = selection(&editor, &vcx);
        assert_eq!(sel, vec![2], "zoom {zoom}: 点元件本体应只选中 R3");
        assert!(nets.is_empty(), "zoom {zoom}: 点元件不应选中网：{nets:?}");

        // 4) 悬空引脚旁 4 屏幕像素 → 只选中元件，网表不变（单击不拉线）
        let pin = editor.read_with(&vcx, |e, _| e.pin_world_ref("R3.a")).expect("R3.a 坐标");
        let s = aim(&editor, &mut vcx, zoom, (pin.0, pin.1 + 4.0 / zoom));
        click(&mut vcx, s);
        let (sel, _) = selection(&editor, &vcx);
        assert_eq!(sel, vec![2], "zoom {zoom}: 单击悬空引脚应只选中 R3");
        let nets1 = editor.read_with(&vcx, |e, _| e.scene.nets.clone());
        assert_eq!(nets1, nets0, "zoom {zoom}: 单击引脚不应改网表");
    }
}
