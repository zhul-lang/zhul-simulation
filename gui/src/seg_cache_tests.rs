//! 走线缓存不变量：任何编辑（真实拖拽/撤销/直接改场景）后，缓存结果 == 现算结果；
//! 场景未变时重复取用命中同一份缓存（不重复路由）。

use std::rc::Rc;

use gpui_kit::{Entity, Modifiers, MouseButton, TestAppContext, VisualTestContext};

use crate::app::editor::Editor;
use crate::ui_tests::{element_point, open, screen, wire_point};

fn assert_fresh(editor: &Entity<Editor>, vcx: &VisualTestContext, step: &str) {
    editor.read_with(vcx, |e, _| {
        let cached = e.segs_shared();
        let fresh = crate::model::routing::scene_segments(&e.scene, &e.lib);
        assert!(*cached == fresh, "{step}：缓存走线应与现算一致（{} vs {} 段）", cached.len(), fresh.len());
        assert!(Rc::ptr_eq(&cached, &e.segs_shared()), "{step}：场景未变时应命中同一份缓存");
        let ix = e.seg_index_shared();
        assert_eq!(ix.len(), fresh.len(), "{step}：线段索引应与当前线段同步");
        assert!(Rc::ptr_eq(&ix, &e.seg_index_shared()), "{step}：场景未变时应命中同一份线段索引");
    });
}

fn drag(vcx: &mut VisualTestContext, from: (f32, f32), d: (f32, f32)) {
    vcx.simulate_mouse_down(screen(from), MouseButton::Left, Modifiers::default());
    for k in 1..=4 {
        let f = k as f32 / 4.0;
        vcx.simulate_mouse_move(screen((from.0 + d.0 * f, from.1 + d.1 * f)), Some(MouseButton::Left), Modifiers::default());
    }
    vcx.simulate_mouse_up(screen((from.0 + d.0, from.1 + d.1)), MouseButton::Left, Modifiers::default());
}

#[gpui_kit::test]
fn route_cache_matches_fresh_routing_after_every_edit(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    assert_fresh(&editor, &vcx, "初始");
    let before = editor.read_with(&vcx, |e, _| e.segs_shared());

    let p = element_point(&editor, &vcx, 1);
    drag(&mut vcx, p, (60.0, 40.0));
    assert_fresh(&editor, &vcx, "拖动元件后");
    let after = editor.read_with(&vcx, |e, _| e.segs_shared());
    assert!(!Rc::ptr_eq(&before, &after), "移动元件后缓存应失效");

    let w = wire_point(&editor, &vcx, "LED_K");
    vcx.simulate_click(screen(w), Modifiers::default());
    drag(&mut vcx, w, (0.0, 60.0));
    assert_fresh(&editor, &vcx, "拖线段后");

    vcx.simulate_keystrokes("cmd-z");
    assert_fresh(&editor, &vcx, "撤销后");
    vcx.simulate_keystrokes("cmd-z");
    assert_fresh(&editor, &vcx, "再撤销后");

    // 不经编辑器命令直接改场景（脚本/加载路径）也必须失效
    editor.update(&mut vcx, |e, _| {
        e.scene.elements[0].rotation = (e.scene.elements[0].rotation + 90) % 360;
    });
    assert_fresh(&editor, &vcx, "直接旋转元件后");
    editor.update(&mut vcx, |e, _| {
        e.scene.wire_45.insert("LED_K".into());
    });
    assert_fresh(&editor, &vcx, "切换 45° 后");
}
