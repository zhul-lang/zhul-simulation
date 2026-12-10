//! 拉线实时避让预览（P1）：真实指针事件驱动（down → 多次 move → up）。
//!
//! 场景：led 场景去掉 V33 网，把 R1 右移拉开两引脚间距，再把 D1 挪到 V1.pos → R1.a 的直线正中当"挡路器件"。
//! （D1 包围盒约 240 宽，原 V1.pos→R1.a 只有 210，放不下且会盖住引脚，所以先拉开 R1。）
//! 守护三件事：
//! 1. 选择工具从引脚拉线时，预览折线正交、端点为两引脚、且不穿过 D1 包围盒；
//! 2. 松手提交的走线 == 最后一帧预览（预览与提交共用 `avoid_route`），且只记一步撤销；
//! 3. W 工具点起点后移动光标，预览同样避让。

use gpui_kit::{Entity, Modifiers, MouseButton, TestAppContext, VisualTestContext};

use crate::app::editor::Editor;
use crate::ui_tests::{open, screen};

/// 包围盒 (x0, y0, x1, y1)。
type BBox = (f32, f32, f32, f32);

/// 搭好的挡路场景：起点引脚 V1.pos、终点引脚 R1.a 的世界坐标，以及 D1 的包围盒。
struct Blocked {
    a: (f32, f32),
    b: (f32, f32),
    bb: BBox,
}

/// R1 右移量（世界单位，网格整数倍）：把 R1.a 拉到 D1 能完整放进两引脚之间的位置。
const R1_SHIFT: f32 = 400.0;

/// 打开场景并搭建挡路场景；随后断言前置条件（D1 横跨两引脚连线、且不覆盖任一引脚），
/// 否则测试本身无意义。
fn open_blocked(cx: &mut TestAppContext) -> (Entity<Editor>, VisualTestContext, Blocked) {
    let (editor, mut vcx) = open(cx);
    let blk = editor.update(&mut vcx, |e, _| {
        e.scene.nets.remove("V33");
        e.scene.net_routes.remove("V33");
        let idx = |e: &Editor, id: &str| e.scene.elements.iter().position(|x| x.id == id).expect("场景应含该元件");
        // 1) R1 右移，拉开两引脚
        let r1 = idx(e, "R1");
        e.scene.elements[r1].x += R1_SHIFT;
        let a = e.pin_world_ref("V1.pos").expect("V1.pos");
        let b = e.pin_world_ref("R1.a").expect("R1.a");
        // 2) D1 包围盒中心对齐到两引脚中点（平移量取网格整数倍，避免元件落到半格）
        let d1 = idx(e, "D1");
        let scale = e.scene.sheet.scale();
        let sym = e.lib.symbol_for(&e.scene.elements[d1]);
        let (x0, y0, x1, y1) = e.scene.elements[d1].bbox(&sym, scale);
        let g = e.grid();
        let dx = (((a.0 + b.0) / 2.0 - (x0 + x1) / 2.0) / g).round() * g;
        let dy = (((a.1 + b.1) / 2.0 - (y0 + y1) / 2.0) / g).round() * g;
        e.scene.elements[d1].x += dx;
        e.scene.elements[d1].y += dy;
        let sym = e.lib.symbol_for(&e.scene.elements[d1]);
        Blocked { a, b, bb: e.scene.elements[d1].bbox(&sym, scale) }
    });
    let Blocked { a, b, bb } = blk;
    assert!((a.1 - b.1).abs() < 0.01, "前置：两引脚应在同一水平线：{a:?} {b:?}");
    assert!(bb.1 < a.1 && bb.3 > a.1, "前置：D1 应横跨两引脚连线：{bb:?}");
    assert!(bb.0 > a.0.min(b.0) && bb.2 < a.0.max(b.0), "前置：D1 不应覆盖两端引脚：{bb:?} a={a:?} b={b:?}");
    (editor, vcx, Blocked { a, b, bb })
}

/// 折线是否全部正交。
fn orthogonal(p: &[(f32, f32)]) -> bool {
    p.windows(2).all(|w| (w[0].0 - w[1].0).abs() < 0.01 || (w[0].1 - w[1].1).abs() < 0.01)
}

/// 折线是否有任一段与包围盒内部相交（严格不等式：贴边不算穿过）。
fn crosses(p: &[(f32, f32)], bb: BBox) -> bool {
    p.windows(2).any(|w| {
        let (x0, x1) = (w[0].0.min(w[1].0), w[0].0.max(w[1].0));
        let (y0, y1) = (w[0].1.min(w[1].1), w[0].1.max(w[1].1));
        x1 > bb.0 && x0 < bb.2 && y1 > bb.1 && y0 < bb.3
    })
}

/// 当前预览折线（无会话时 panic，便于定位）。
fn preview(editor: &Entity<Editor>, vcx: &VisualTestContext) -> Vec<(f32, f32)> {
    editor.read_with(vcx, |e, _| e.wire_preview_points()).expect("应有拉线预览")
}

/// 断言一条预览是"合格的避让线"：正交、两端是引脚、不穿 D1、且确实绕行（≥2 个拐点）。
fn assert_avoids(p: &[(f32, f32)], blk: &Blocked) {
    assert!(p.len() >= 2, "{p:?}");
    assert_eq!(p.first(), Some(&blk.a), "预览起点应是 V1.pos：{p:?}");
    assert_eq!(p.last(), Some(&blk.b), "预览终点应吸附到 R1.a：{p:?}");
    assert!(orthogonal(p), "预览应正交：{p:?}");
    assert!(!crosses(p, blk.bb), "预览不应穿过 D1 {:?}：{p:?}", blk.bb);
    // 旧版 L 形预览在同一水平线上就是直线，必然直穿 D1：避让后至少要有 2 个拐点
    assert!(p.len() >= 4, "应绕行（≥2 个拐点）：{p:?}");
}

/// 按下并分 4 步移动（越过死区，模拟真实拖动）。
fn press_and_move(vcx: &mut VisualTestContext, from: (f32, f32), to: (f32, f32)) {
    vcx.simulate_mouse_down(screen(from), MouseButton::Left, Modifiers::default());
    for k in 1..=4 {
        let f = k as f32 / 4.0;
        let p = (from.0 + (to.0 - from.0) * f, from.1 + (to.1 - from.1) * f);
        vcx.simulate_mouse_move(screen(p), Some(MouseButton::Left), Modifiers::default());
    }
}

#[gpui_kit::test]
fn pin_drag_preview_routes_around_element(cx: &mut TestAppContext) {
    let (editor, mut vcx, blk) = open_blocked(cx);
    press_and_move(&mut vcx, blk.a, blk.b);
    let p = preview(&editor, &vcx);
    assert_avoids(&p, &blk);
}

#[gpui_kit::test]
fn release_commits_exactly_the_preview(cx: &mut TestAppContext) {
    let (editor, mut vcx, blk) = open_blocked(cx);
    let undo0 = editor.read_with(&vcx, |e, _| e.undo.len());
    press_and_move(&mut vcx, blk.a, blk.b);
    let p = preview(&editor, &vcx);
    vcx.simulate_mouse_up(screen(blk.b), MouseButton::Left, Modifiers::default());

    let (net, route, undo1) = editor.read_with(&vcx, |e, _| {
        let net = e
            .scene
            .nets
            .iter()
            .find(|(_, r)| r.iter().any(|x| x == "V1.pos") && r.iter().any(|x| x == "R1.a"))
            .map(|(n, _)| n.clone())
            .expect("应连成一个网");
        let route = e.scene.net_routes.get(&net).cloned();
        (net, route, e.undo.len())
    });
    assert_eq!(route.as_deref(), Some(&p[..]), "网 {net} 的提交走线应等于最后一帧预览");
    assert_avoids(&p, &blk);
    assert_eq!(undo1, undo0 + 1, "拉线（含走线）应只记一步撤销");

    vcx.simulate_keystrokes("cmd-z");
    let gone = editor.read_with(&vcx, |e, _| !e.scene.net_routes.contains_key(&net) && !e.scene.nets.contains_key(&net));
    assert!(gone, "撤销后网与走线都应消失");
}

#[gpui_kit::test]
fn wire_tool_preview_routes_around_element(cx: &mut TestAppContext) {
    let (editor, mut vcx, blk) = open_blocked(cx);
    editor.update(&mut vcx, |e, _| e.tool = crate::app::types::Tool::Wire);
    vcx.simulate_click(screen(blk.a), Modifiers::default());
    assert!(editor.read_with(&vcx, |e, _| e.wire_from.is_some()), "W 工具点引脚应开始连线");
    vcx.simulate_mouse_move(screen(blk.b), None, Modifiers::default());
    let p = preview(&editor, &vcx);
    assert_avoids(&p, &blk);
}
