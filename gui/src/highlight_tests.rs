//! 网络高亮联动（P1）测试：选中网后，引脚环 / 标签 / 波形行判定一致。
//!
//! 守护：
//! 1. `net_pin_points` 返回所选网全部引脚，坐标与 `pin_world_ref` 一致，脏引用跳过；
//! 2. 真实点击选中网后，`net_highlighted` 对该网为真、对其它网为假；取消选择（点空白）后全部为假；
//! 3. 高亮只是叠加态：几何零变化。

use gpui_kit::{Modifiers, TestAppContext};

use crate::ui_tests::{open, screen, wire_point};

#[gpui_kit::test]
fn selected_net_pins_are_listed_with_world_coords(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    editor.update(&mut vcx, |e, _| {
        // 混入一个脏引用：应被跳过而不是崩溃
        e.scene.nets.get_mut("V33").expect("V33").push("NOPE.x".into());
    });
    editor.read_with(&vcx, |e, _| {
        let pts = crate::model::net_highlight::net_pin_points(&e.scene, &e.lib, &["V33".to_string(), "不存在".to_string()]);
        let refs: Vec<&str> = pts.iter().map(|(_, r, _)| r.as_str()).collect();
        assert_eq!(refs, vec!["V1.pos", "R1.a"], "应列出 V33 的两个引脚，跳过脏引用与不存在的网：{pts:?}");
        for (net, r, p) in &pts {
            assert_eq!(net, "V33");
            assert_eq!(Some(*p), e.pin_world_ref(r), "坐标应与 pin_world_ref 一致");
        }
    });
}

#[gpui_kit::test]
fn clicking_a_net_highlights_it_everywhere_without_geometry_change(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    let geom = |e: &crate::app::editor::Editor| {
        format!("{:?}|{:?}|{:?}", e.scene.elements.iter().map(|el| (el.x, el.y)).collect::<Vec<_>>(), e.scene.nets, e.scene.net_routes)
    };
    let g0 = editor.read_with(&vcx, |e, _| geom(e));
    // LED_A 线段全在 R1/D1 包围盒内、没有空白命中点；用 LED_K（其它 UI 测试同款），LED_A 作对照
    let w = wire_point(&editor, &vcx, "LED_K");
    vcx.simulate_click(screen(w), Modifiers::default());
    let (sel, a, k) = editor.read_with(&vcx, |e, _| (e.selected_nets.clone(), e.net_highlighted("LED_K"), e.net_highlighted("LED_A")));
    assert_eq!(sel, vec!["LED_K".to_string()], "前置：点击应选中 LED_K");
    assert!(a && !k, "只高亮被选中的网");
    assert_eq!(editor.read_with(&vcx, |e, _| geom(e)), g0, "高亮不改几何");

    // 点空白取消选择 → 联动高亮全部消失
    let blank = editor.read_with(&vcx, |e, _| {
        let (w0, h0) = (e.scene.sheet.w, e.scene.sheet.h);
        (w0 - 30.0, h0 - 30.0)
    });
    let on_something = editor.read_with(&vcx, |e, _| e.net_at_world(blank, 7.0).is_some() || e.pin_at(blank, 14.0).is_some());
    assert!(!on_something, "前置：取消选择的点击位置应为空白");
    vcx.simulate_click(screen(blank), Modifiers::default());
    assert!(!editor.read_with(&vcx, |e, _| e.net_highlighted("LED_K")), "取消选择后不再高亮");
}
