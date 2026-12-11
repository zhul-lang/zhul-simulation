//! P0 拖拽手感回归测试（真实事件序列：down → 多次 move → up / Esc）。
//!
//! 覆盖 docs/36 §5 验收清单：点选不飞、死区（屏幕像素，随 zoom）、慢速拖动可撤销、
//! Esc 取消恢复快照、端点脱线/改接作用于**端点下的那个引脚**、方向键微调可撤销。

use gpui_kit::{Entity, Modifiers, MouseButton, VisualTestContext};
use gpui_kit::TestAppContext;

use crate::app::editor::Editor;
use crate::ui_tests::{elem_pos, element_point, open, screen, wire_point};

fn down(vcx: &mut VisualTestContext, p: (f32, f32)) {
    vcx.simulate_mouse_down(screen(p), MouseButton::Left, Modifiers::default());
}
fn mv(vcx: &mut VisualTestContext, p: (f32, f32)) {
    vcx.simulate_mouse_move(screen(p), Some(MouseButton::Left), Modifiers::default());
}
fn up(vcx: &mut VisualTestContext, p: (f32, f32)) {
    vcx.simulate_mouse_up(screen(p), MouseButton::Left, Modifiers::default());
}

/// 场景几何快照：元件位置 + 网表 + 手动路由 + 线段。
pub(crate) fn geometry(editor: &Entity<Editor>, vcx: &VisualTestContext) -> String {
    editor.read_with(vcx, |e, _| {
        let els: Vec<_> = e.scene.elements.iter().map(|x| (x.id.clone(), x.x, x.y, x.rotation, x.mirror)).collect();
        format!("{els:?}|{:?}|{:?}|{:?}", e.scene.nets, e.scene.net_routes, e.segs())
    })
}

pub(crate) fn undo_len(editor: &Entity<Editor>, vcx: &VisualTestContext) -> usize {
    editor.read_with(vcx, |e, _| e.undo.len())
}

/// 已选中网 net 的端点 (idx, 世界坐标, 该处的引脚引用)。
fn endpoint_with_ref(editor: &Entity<Editor>, vcx: &VisualTestContext, net: &str, last: bool) -> (usize, (f32, f32), String) {
    editor.read_with(vcx, |e, _| {
        let pts = e.net_polyline(net);
        let idx = if last { pts.len() - 1 } else { 0 };
        let p = pts[idx];
        let refs = e.scene.nets.get(net).cloned().unwrap_or_default();
        let r = refs
            .iter()
            .min_by(|a, b| {
                let da = e.pin_world_ref(a).map(|q| (q.0 - p.0).hypot(q.1 - p.1)).unwrap_or(f32::MAX);
                let db = e.pin_world_ref(b).map(|q| (q.0 - p.0).hypot(q.1 - p.1)).unwrap_or(f32::MAX);
                da.total_cmp(&db)
            })
            .cloned()
            .expect("网应有引脚");
        (idx, p, r)
    })
}

// ── 点选不飞 ─────────────────────────────────────────────────────────

#[gpui_kit::test]
fn click_element_and_wire_changes_no_geometry(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    let g0 = geometry(&editor, &vcx);
    let ep = element_point(&editor, &vcx, 1);
    down(&mut vcx, ep);
    up(&mut vcx, ep);
    let wp = wire_point(&editor, &vcx, "LED_K");
    down(&mut vcx, wp);
    up(&mut vcx, wp);
    // 已选中线上再点一次（端点手柄出现后）
    down(&mut vcx, wp);
    up(&mut vcx, wp);
    assert_eq!(geometry(&editor, &vcx), g0, "点选不应改变任何几何");
    assert_eq!(undo_len(&editor, &vcx), 0, "点选不应产生撤销条目");
}

#[gpui_kit::test]
fn tiny_jitter_under_deadzone_is_a_click_for_element_and_wire(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    let g0 = geometry(&editor, &vcx);
    let ep = element_point(&editor, &vcx, 1);
    down(&mut vcx, ep);
    mv(&mut vcx, (ep.0 + 2.0, ep.1 + 1.0));
    up(&mut vcx, (ep.0 + 2.0, ep.1 + 1.0));
    let wp = wire_point(&editor, &vcx, "LED_K");
    down(&mut vcx, wp);
    mv(&mut vcx, (wp.0 + 2.0, wp.1 + 2.0));
    up(&mut vcx, (wp.0 + 2.0, wp.1 + 2.0));
    assert_eq!(geometry(&editor, &vcx), g0, "2px 抖动应视为点击");
    assert_eq!(undo_len(&editor, &vcx), 0);
}

/// 死区是**屏幕像素**：缩小到 0.5 倍时，4 屏幕像素（=8 世界单位）仍然是点击。
#[gpui_kit::test]
fn deadzone_is_in_screen_pixels_at_any_zoom(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    editor.update(&mut vcx, |e, _| {
        e.zoom = 0.5;
        e.cam = (0.0, 0.0);
    });
    let g0 = geometry(&editor, &vcx);
    // 世界点 → 屏幕：screen() 假定 zoom=1，这里自己换算
    let wp = wire_point(&editor, &vcx, "LED_K");
    let s = (wp.0 * 0.5, wp.1 * 0.5); // 传给 screen() 的“屏幕偏移”
    down(&mut vcx, s);
    mv(&mut vcx, (s.0 + 4.0, s.1));
    up(&mut vcx, (s.0 + 4.0, s.1));
    let ep = element_point(&editor, &vcx, 1);
    let s = (ep.0 * 0.5, ep.1 * 0.5);
    down(&mut vcx, s);
    mv(&mut vcx, (s.0 + 4.0, s.1));
    up(&mut vcx, (s.0 + 4.0, s.1));
    assert_eq!(geometry(&editor, &vcx), g0, "zoom=0.5 下 4px 不应超过 5px 死区");
}

// ── 拖线 ─────────────────────────────────────────────────────────────

#[gpui_kit::test]
fn drag_selected_wire_60px_in_many_moves_follows_and_undoes(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    let g0 = geometry(&editor, &vcx);
    let p = wire_point(&editor, &vcx, "LED_K");
    vcx.simulate_click(screen(p), Modifiers::default());
    down(&mut vcx, p);
    for k in 1..=12 {
        mv(&mut vcx, (p.0 + 5.0 * k as f32, p.1 + 5.0 * k as f32));
    }
    up(&mut vcx, (p.0 + 60.0, p.1 + 60.0));
    // 抓的是水平段（y=p.1）则沿 y 平移到 snap(p.1+60)，抓的是竖直段（x=p.0）则沿 x 平移到 snap(p.0+60)
    let (g, after) = editor.read_with(&vcx, |e, _| (e.grid(), e.net_polyline("LED_K")));
    let want_x = ((p.0 + 60.0) / g).round() * g;
    let want_y = ((p.1 + 60.0) / g).round() * g;
    let moved_h = after.windows(2).any(|w| {
        (w[0].1 - want_y).abs() < 0.01
            && (w[1].1 - want_y).abs() < 0.01
            && w[0].0.min(w[1].0) <= p.0
            && w[0].0.max(w[1].0) >= p.0
    });
    let moved_v = after.windows(2).any(|w| {
        (w[0].0 - want_x).abs() < 0.01
            && (w[1].0 - want_x).abs() < 0.01
            && w[0].1.min(w[1].1) <= p.1
            && w[0].1.max(w[1].1) >= p.1
    });
    assert!(
        moved_h || moved_v,
        "被抓线段应跟手移动到 x={want_x} 或 y={want_y}：{after:?}"
    );
    assert!(after.windows(2).all(|w| (w[0].0 - w[1].0).abs() < 0.01 || (w[0].1 - w[1].1).abs() < 0.01), "拖后仍正交：{after:?}");
    assert_eq!(undo_len(&editor, &vcx), 1, "一次拖动一步撤销");
    vcx.simulate_keystrokes("cmd-z");
    assert_eq!(geometry(&editor, &vcx), g0, "Cmd+Z 应完全恢复");
}

#[gpui_kit::test]
fn escape_during_wire_drag_restores_and_writes_no_undo(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    let g0 = geometry(&editor, &vcx);
    let p = wire_point(&editor, &vcx, "LED_K");
    down(&mut vcx, p);
    mv(&mut vcx, (p.0 + 20.0, p.1 + 20.0));
    mv(&mut vcx, (p.0 + 40.0, p.1 + 40.0));
    vcx.simulate_keystrokes("escape");
    assert_eq!(geometry(&editor, &vcx), g0, "Esc 应恢复拖动前快照");
    up(&mut vcx, (p.0 + 40.0, p.1 + 40.0));
    assert_eq!(geometry(&editor, &vcx), g0, "Esc 后释放不应提交");
    assert_eq!(undo_len(&editor, &vcx), 0);
}

// ── 拖元件 ───────────────────────────────────────────────────────────

/// 慢速拖动（每次 0.5px，触控板常见）也必须能撤销。
#[gpui_kit::test]
fn slow_element_drag_is_undoable(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    let p0 = elem_pos(&editor, &vcx, 1);
    let ep = element_point(&editor, &vcx, 1);
    down(&mut vcx, ep);
    for k in 1..=80 {
        mv(&mut vcx, (ep.0 + 0.5 * k as f32, ep.1));
    }
    up(&mut vcx, (ep.0 + 40.0, ep.1));
    assert_eq!(elem_pos(&editor, &vcx, 1), (p0.0 + 40.0, p0.1), "应移动 40");
    assert_eq!(undo_len(&editor, &vcx), 1, "慢速拖动也应写一步撤销");
    vcx.simulate_keystrokes("cmd-z");
    assert_eq!(elem_pos(&editor, &vcx, 1), p0);
}

#[gpui_kit::test]
fn escape_during_element_drag_restores_position(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    let g0 = geometry(&editor, &vcx);
    let ep = element_point(&editor, &vcx, 1);
    down(&mut vcx, ep);
    mv(&mut vcx, (ep.0 + 40.0, ep.1 + 40.0));
    vcx.simulate_keystrokes("escape");
    assert_eq!(geometry(&editor, &vcx), g0, "Esc 应把元件放回原位");
    mv(&mut vcx, (ep.0 + 80.0, ep.1 + 80.0));
    up(&mut vcx, (ep.0 + 80.0, ep.1 + 80.0));
    assert_eq!(geometry(&editor, &vcx), g0, "Esc 后继续移动/释放不应再拖");
    assert_eq!(undo_len(&editor, &vcx), 0);
}

// ── 端点：脱线 / 改接 ────────────────────────────────────────────────

/// 拖端点离开引脚 → 移除的是**端点所在的那个引脚**（不是 refs.first/last）。
#[gpui_kit::test]
fn endpoint_drag_off_pin_detaches_the_pin_under_it(cx: &mut TestAppContext) {
    for last in [false, true] {
        let (editor, mut vcx) = open(cx);
        let p = wire_point(&editor, &vcx, "LED_K");
        vcx.simulate_click(screen(p), Modifiers::default());
        let (_, at, r) = endpoint_with_ref(&editor, &vcx, "LED_K", last);
        let before = editor.read_with(&vcx, |e, _| e.scene.nets.clone());
        down(&mut vcx, at);
        mv(&mut vcx, (at.0 + 20.0, at.1 - 60.0));
        mv(&mut vcx, (at.0 + 40.0, at.1 - 120.0));
        up(&mut vcx, (at.0 + 40.0, at.1 - 120.0));
        let refs = editor.read_with(&vcx, |e, _| e.scene.nets.get("LED_K").cloned().unwrap_or_default());
        assert!(!refs.contains(&r), "端点下的引脚 {r} 应被脱开：{refs:?}");
        assert_eq!(refs.len(), before["LED_K"].len() - 1, "只脱开一个引脚：{refs:?}");
        assert_eq!(undo_len(&editor, &vcx), 1);
        vcx.simulate_keystrokes("cmd-z");
        assert_eq!(editor.read_with(&vcx, |e, _| e.scene.nets.clone()), before);
    }
}

#[gpui_kit::test]
fn endpoint_drag_onto_other_pin_reattaches(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    let p = wire_point(&editor, &vcx, "LED_K");
    vcx.simulate_click(screen(p), Modifiers::default());
    let (_, at, r) = endpoint_with_ref(&editor, &vcx, "LED_K", true);
    let target = editor.read_with(&vcx, |e, _| e.pin_world_ref("V1.neg").expect("V1.neg"));
    let before = editor.read_with(&vcx, |e, _| e.scene.nets.clone());
    down(&mut vcx, at);
    mv(&mut vcx, ((at.0 + target.0) / 2.0, (at.1 + target.1) / 2.0));
    mv(&mut vcx, target);
    up(&mut vcx, target);
    let nets = editor.read_with(&vcx, |e, _| e.scene.nets.clone());
    let net_of = |x: &str| nets.iter().find(|(_, v)| v.iter().any(|q| q == x)).map(|(k, _)| k.clone());
    assert!(net_of(&r).is_none() || net_of(&r) != net_of("V1.neg"), "旧引脚 {r} 应离开 LED_K：{nets:?}");
    let other: Vec<_> = before["LED_K"].iter().filter(|x| **x != r).cloned().collect();
    assert_eq!(net_of(&other[0]), net_of("V1.neg"), "另一端应与 V1.neg 同网：{nets:?}");
    assert_eq!(undo_len(&editor, &vcx), 1);
    vcx.simulate_keystrokes("cmd-z");
    assert_eq!(editor.read_with(&vcx, |e, _| e.scene.nets.clone()), before);
}

/// 按住线身（不是端点手柄）靠近末端处拖动 → 只改走线，端点始终钉在引脚上，网表不变（不脱线）。
#[gpui_kit::test]
fn dragging_wire_body_near_its_end_keeps_pins_connected(cx: &mut TestAppContext) {
    for last in [false, true] {
        let (editor, mut vcx) = open(cx);
        let nets0 = editor.read_with(&vcx, |e, _| e.scene.nets.clone());
        let (a, b) = editor.read_with(&vcx, |e, _| {
            let pts = e.net_polyline("LED_K");
            if last {
                (pts[pts.len() - 1], pts[pts.len() - 2])
            } else {
                (pts[0], pts[1])
            }
        });
        let len = (b.0 - a.0).hypot(b.1 - a.1);
        assert!(len >= 20.0, "端段太短，无法构造用例：{len}");
        // 端点内 10px 的线身：在旧 12px 端点容差内，但不在 8px 手柄上
        let at = (a.0 + (b.0 - a.0) / len * 10.0, a.1 + (b.1 - a.1) / len * 10.0);
        let horizontal = (a.1 - b.1).abs() < 0.5;
        let to = if horizontal { (at.0, at.1 + 40.0) } else { (at.0 + 40.0, at.1) };
        down(&mut vcx, at);
        mv(&mut vcx, ((at.0 + to.0) / 2.0, (at.1 + to.1) / 2.0));
        mv(&mut vcx, to);
        up(&mut vcx, to);
        let nets = editor.read_with(&vcx, |e, _| e.scene.nets.clone());
        assert_eq!(nets, nets0, "拖线身不应脱线（last={last}）");
        let ends_ok = editor.read_with(&vcx, |e, _| {
            let pts = e.net_polyline("LED_K");
            let on_pin = |p: (f32, f32)| {
                e.scene.nets["LED_K"].iter().any(|r| e.pin_world_ref(r).map(|q| (q.0 - p.0).hypot(q.1 - p.1) < 0.5).unwrap_or(false))
            };
            pts.len() >= 2 && on_pin(pts[0]) && on_pin(pts[pts.len() - 1])
        });
        assert!(ends_ok, "两端必须仍在引脚上（last={last}）");
        assert!(undo_len(&editor, &vcx) <= 1, "一步一撤销");
    }
}

/// 端点拖走又拖回原引脚释放 → 什么都不变、不写撤销。
#[gpui_kit::test]
fn endpoint_drag_back_onto_same_pin_is_noop(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    let p = wire_point(&editor, &vcx, "LED_K");
    vcx.simulate_click(screen(p), Modifiers::default());
    let g0 = geometry(&editor, &vcx);
    let (_, at, _) = endpoint_with_ref(&editor, &vcx, "LED_K", true);
    down(&mut vcx, at);
    mv(&mut vcx, (at.0 + 60.0, at.1 - 60.0));
    mv(&mut vcx, at);
    up(&mut vcx, at);
    assert_eq!(geometry(&editor, &vcx), g0, "拖回原引脚应无变化");
    assert_eq!(undo_len(&editor, &vcx), 0);
}

// ── 键盘 ─────────────────────────────────────────────────────────────

#[gpui_kit::test]
fn arrow_nudge_moves_by_grid_and_is_undoable(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    let p0 = elem_pos(&editor, &vcx, 1);
    vcx.simulate_click(screen(element_point(&editor, &vcx, 1)), Modifiers::default());
    let g = editor.read_with(&vcx, |e, _| e.grid());
    vcx.simulate_keystrokes("right");
    assert_eq!(elem_pos(&editor, &vcx, 1), (p0.0 + g, p0.1), "→ 应右移一格");
    vcx.simulate_keystrokes("cmd-z");
    assert_eq!(elem_pos(&editor, &vcx, 1), p0, "方向键微调应可撤销");
}

// ── 拖拐点 / 拖拽中途插入中键 ───────────────────────────────────────

/// 选中线后抓拐点手柄拖 (+40,+40)：拐点两轴跟手（吸附网格），拖后仍正交，一步撤销。
#[gpui_kit::test]
fn drag_corner_handle_moves_both_axes_and_undoes(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    let p = wire_point(&editor, &vcx, "LED_K");
    vcx.simulate_click(screen(p), Modifiers::default());
    let g0 = geometry(&editor, &vcx);
    let corner = editor.read_with(&vcx, |e, _| {
        e.wire_handles()
            .into_iter()
            .find(|(n, g, _)| n == "LED_K" && matches!(g, crate::app::types::WireGrab::Corner { .. }))
            .map(|(_, _, pos)| pos)
    });
    let c = corner.expect("选中的 LED_K 应有拐点手柄");
    down(&mut vcx, c);
    for k in 1..=8 {
        mv(&mut vcx, (c.0 + 5.0 * k as f32, c.1 + 5.0 * k as f32));
    }
    up(&mut vcx, (c.0 + 40.0, c.1 + 40.0));
    let (g, after) = editor.read_with(&vcx, |e, _| (e.grid(), e.net_polyline("LED_K")));
    let want = (((c.0 + 40.0) / g).round() * g, ((c.1 + 40.0) / g).round() * g);
    assert!(
        after.iter().any(|q| (q.0 - want.0).abs() < 0.01 && (q.1 - want.1).abs() < 0.01),
        "拐点应两轴跟手到 {want:?}：{after:?}"
    );
    assert!(after.windows(2).all(|w| (w[0].0 - w[1].0).abs() < 0.01 || (w[0].1 - w[1].1).abs() < 0.01), "拖后仍正交：{after:?}");
    pins_on_wire(&editor, &vcx, "LED_K").expect("拖拐点不应让端点离开引脚");
    assert_eq!(undo_len(&editor, &vcx), 1, "拖拐点一步撤销");
    vcx.simulate_keystrokes("cmd-z");
    assert_eq!(geometry(&editor, &vcx), g0, "Cmd+Z 应完全恢复");
}

/// 左键拖元件途中按/松中键：进行中的 Move 不得被中键平移覆盖（否则快照丢失、元件停半路且无撤销）。
/// 不变量：无论中途发生什么，最终 Cmd+Z（若有撤销）后几何必须回到拖动前。
#[gpui_kit::test]
fn middle_button_during_element_drag_does_not_lose_snapshot(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    let g0 = geometry(&editor, &vcx);
    let ep = element_point(&editor, &vcx, 1);
    down(&mut vcx, ep);
    mv(&mut vcx, (ep.0 + 40.0, ep.1 + 40.0));
    vcx.simulate_mouse_down(screen((ep.0 + 40.0, ep.1 + 40.0)), MouseButton::Middle, Modifiers::default());
    vcx.simulate_mouse_up(screen((ep.0 + 40.0, ep.1 + 40.0)), MouseButton::Middle, Modifiers::default());
    mv(&mut vcx, (ep.0 + 60.0, ep.1 + 60.0));
    up(&mut vcx, (ep.0 + 60.0, ep.1 + 60.0));
    let n = undo_len(&editor, &vcx);
    assert!(n <= 1, "一次拖动最多一步撤销：{n}");
    if n == 1 {
        vcx.simulate_keystrokes("cmd-z");
    }
    assert_eq!(geometry(&editor, &vcx), g0, "拖动被中键打断后，几何必须可完全恢复（快照不得丢失）");
}

// ── 元件移动后手动走线跟随引脚 ───────────────────────────────────────

/// 网 net 的每个引脚是否都落在该网某条线段上（容差 0.5 世界单位）。
pub(crate) fn pins_on_wire(editor: &Entity<Editor>, vcx: &VisualTestContext, net: &str) -> Result<(), String> {
    editor.read_with(vcx, |e, _| {
        let segs: Vec<_> = e.segs().into_iter().filter(|s| s.net == net).collect();
        for r in e.scene.nets.get(net).cloned().unwrap_or_default() {
            let Some(pin) = e.pin_world_ref(&r) else { continue };
            let on = segs.iter().any(|s| crate::model::routing::dist_to_segment(pin, s.a, s.b) < 0.5);
            if !on {
                return Err(format!("引脚 {r}@{pin:?} 脱离了走线 {:?}", e.net_polyline(net)));
            }
        }
        Ok(())
    })
}

/// 拖过的线（net_routes 存绝对折线）在移动其引脚所属元件后，端点必须仍落在引脚上；
/// 且元件移动 + 走线跟随是**一步**撤销。
#[gpui_kit::test]
fn moving_element_keeps_manual_route_attached_to_pins(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    let p = wire_point(&editor, &vcx, "LED_K");
    down(&mut vcx, p);
    mv(&mut vcx, (p.0 + 20.0, p.1 + 30.0));
    mv(&mut vcx, (p.0 + 40.0, p.1 + 60.0));
    up(&mut vcx, (p.0 + 40.0, p.1 + 60.0));
    assert!(editor.read_with(&vcx, |e, _| e.scene.net_routes.contains_key("LED_K")), "前置：应已有手动走线");
    pins_on_wire(&editor, &vcx, "LED_K").expect("前置：拖线后引脚应在线上");
    let g1 = geometry(&editor, &vcx);
    let undo1 = undo_len(&editor, &vcx);

    let idx = editor.read_with(&vcx, |e, _| {
        let r = &e.scene.nets["LED_K"][0];
        let id = r.split('.').next().unwrap().to_string();
        e.scene.elements.iter().position(|x| x.id == id).expect("引脚所属元件")
    });
    vcx.simulate_keystrokes("escape");
    let p0 = elem_pos(&editor, &vcx, idx);
    let ep = element_point(&editor, &vcx, idx);
    down(&mut vcx, ep);
    for k in 1..=8 {
        mv(&mut vcx, (ep.0 + 5.0 * k as f32, ep.1 + 5.0 * k as f32));
    }
    up(&mut vcx, (ep.0 + 40.0, ep.1 + 40.0));
    assert_ne!(elem_pos(&editor, &vcx, idx), p0, "元件应被移动");
    if let Err(msg) = pins_on_wire(&editor, &vcx, "LED_K") {
        panic!("移动元件后手动走线必须跟随引脚：{msg}");
    }
    assert_eq!(undo_len(&editor, &vcx), undo1 + 1, "元件移动 + 走线跟随应是一步撤销");
    vcx.simulate_keystrokes("cmd-z");
    assert_eq!(geometry(&editor, &vcx), g1, "一次 Cmd+Z 应同时恢复元件与走线");
}

