//! 查找增强（P1）：按引脚引用查找与跳转。headless 窗口里用真实按键驱动查找面板（Cmd+F → 输入 → Enter）。
//!
//! 守护：
//! 1. 已连网引脚 `R1.a`：跳转后选中其所属网、相机以引脚为中心、吸附环落在引脚上，几何零变化；
//! 2. 悬空引脚：led 场景去掉 V33 网后 `V1.pos` 悬空，跳转应选中所属元件 V1。

use gpui_kit::{Entity, TestAppContext, VisualTestContext};

use crate::app::editor::Editor;
use crate::app::find::MatchKind;
use crate::theme as t;
use crate::ui_tests::open;

/// 几何快照：元件位置 + 网表 + 走线（跳转只应改选择/相机，不改几何）。
fn geometry(editor: &Entity<Editor>, vcx: &VisualTestContext) -> String {
    editor.read_with(vcx, |e, _| {
        format!(
            "{:?}|{:?}|{:?}",
            e.scene.elements.iter().map(|el| (el.x, el.y)).collect::<Vec<_>>(),
            e.scene.nets,
            e.scene.net_routes
        )
    })
}

/// 设置查找输入并跳到第一条引脚结果（等价于面板里选中该行），返回该引脚引用。
fn goto_first_pin(editor: &Entity<Editor>, vcx: &mut VisualTestContext, query: &str) -> String {
    editor.update(vcx, |e, cx| {
        e.find_open = true;
        e.find_buffer = query.to_string();
        let m = e
            .find_matches()
            .into_iter()
            .find(|m| matches!(m.kind, MatchKind::Pin(_)))
            .unwrap_or_else(|| panic!("查询 {query} 应有引脚结果"));
        let MatchKind::Pin(r) = m.kind.clone() else { unreachable!() };
        e.goto_match(m.kind, cx);
        r
    })
}

#[gpui_kit::test]
fn find_connected_pin_selects_its_net_and_centers(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    let g0 = geometry(&editor, &vcx);
    let r = goto_first_pin(&editor, &mut vcx, "r1.a");
    assert_eq!(r, "R1.a");
    let (sel, nets, cam, hover, pos, open) = editor.read_with(&vcx, |e, _| {
        (e.selected.clone(), e.selected_nets.clone(), e.cam, e.hover_pin, e.pin_world_ref("R1.a"), e.find_open)
    });
    let pos = pos.expect("R1.a 坐标");
    let owner = editor.read_with(&vcx, |e, _| {
        e.scene.nets.iter().find(|(_, refs)| refs.iter().any(|x| x == "R1.a")).map(|(n, _)| n.clone())
    });
    assert_eq!(nets, vec![owner.expect("前置：R1.a 应在某个网里")], "应选中引脚所属网");
    assert!(sel.is_empty(), "不选元件");
    assert_eq!(hover, Some(pos), "吸附环应标在引脚上");
    // 与其它跳转一致的居中公式
    let want = (pos.0 - t::CANVAS_W / 2.0 + t::RULER * 0.5, pos.1 - t::CANVAS_H / 2.0 + t::RULER * 0.5);
    assert!((cam.0 - want.0).abs() < 1e-3 && (cam.1 - want.1).abs() < 1e-3, "相机应以引脚为中心：{cam:?} vs {want:?}");
    assert!(!open, "跳转后关闭查找面板");
    assert_eq!(geometry(&editor, &vcx), g0, "查找跳转不改几何");
}

#[gpui_kit::test]
fn find_dangling_pin_selects_owner_element(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    editor.update(&mut vcx, |e, _| {
        e.scene.nets.remove("V33");
        e.scene.net_routes.remove("V33");
    });
    let dangling = editor.read_with(&vcx, |e, _| !e.scene.nets.values().any(|r| r.iter().any(|x| x == "V1.pos")));
    assert!(dangling, "前置：V1.pos 应悬空");
    let r = goto_first_pin(&editor, &mut vcx, "v1.pos");
    assert_eq!(r, "V1.pos");
    let (sel, nets) = editor.read_with(&vcx, |e, _| {
        (e.selected.iter().map(|i| e.scene.elements[*i].id.clone()).collect::<Vec<_>>(), e.selected_nets.clone())
    });
    assert_eq!(sel, vec!["V1".to_string()], "悬空引脚应选中所属元件");
    assert!(nets.is_empty());
}
