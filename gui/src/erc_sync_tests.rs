//! 连线/脱线/撤销/重做后 ERC 与网表同步：每一步"悬空引脚"告警集合 == 不在任何网里的引脚集合，
//! 且画布 ERC 标注数 == 带定位的 issue 数。真实指针事件驱动。

use std::collections::BTreeSet;

use gpui_kit::{Entity, Modifiers, MouseButton, TestAppContext, VisualTestContext};

use crate::app::editor::Editor;
use crate::ui_tests::{open, screen};

const V1_POS: (f32, f32) = (90.0, 220.0);
const R1_A: (f32, f32) = (340.0, 220.0);

/// (ERC 报的悬空引脚, 独立计算的未入网引脚, 标注数, 带定位 issue 数)
fn erc_state(editor: &Entity<Editor>, vcx: &VisualTestContext) -> (BTreeSet<String>, BTreeSet<String>, usize, usize) {
    editor.read_with(vcx, |e, _| {
        let issues = e.erc_issues();
        let dangling: BTreeSet<String> = issues
            .iter()
            .filter(|i| i.msg.contains("悬空"))
            .filter_map(|i| i.at.clone())
            .collect();
        let in_nets: BTreeSet<&String> = e.scene.nets.values().flatten().collect();
        let mut expected = BTreeSet::new();
        for el in &e.scene.elements {
            let sym = e.lib.symbol_for(el);
            for p in &sym.pins {
                let r = format!("{}.{}", el.id, p.id);
                if !in_nets.contains(&r) {
                    expected.insert(r);
                }
            }
        }
        let located = issues.iter().filter(|i| i.at.is_some()).count();
        (dangling, expected, e.erc_markers().len(), located)
    })
}

fn assert_synced(editor: &Entity<Editor>, vcx: &VisualTestContext, step: &str) -> BTreeSet<String> {
    let (dangling, expected, markers, located) = erc_state(editor, vcx);
    assert_eq!(dangling, expected, "{step}：ERC 悬空引脚应与网表一致");
    assert_eq!(markers, located, "{step}：每个带定位的 ERC 问题都应有画布标注");
    dangling
}

#[gpui_kit::test]
fn erc_stays_in_sync_through_wire_detach_undo_redo(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    editor.update(&mut vcx, |e, _| {
        e.scene.nets.remove("V33");
        e.scene.net_routes.remove("V33");
    });
    let d0 = assert_synced(&editor, &vcx, "初始");
    assert!(d0.contains("V1.pos") && d0.contains("R1.a"), "初始两引脚都应悬空：{d0:?}");

    // 选择工具从 V1.pos 拉线到 R1.a
    vcx.simulate_mouse_down(screen(V1_POS), MouseButton::Left, Modifiers::default());
    for k in 1..=4 {
        let f = k as f32 / 4.0;
        let p = (V1_POS.0 + (R1_A.0 - V1_POS.0) * f, V1_POS.1 + (R1_A.1 - V1_POS.1) * f);
        vcx.simulate_mouse_move(screen(p), Some(MouseButton::Left), Modifiers::default());
    }
    vcx.simulate_mouse_up(screen(R1_A), MouseButton::Left, Modifiers::default());
    let d1 = assert_synced(&editor, &vcx, "连线后");
    assert!(!d1.contains("V1.pos") && !d1.contains("R1.a"), "连线后两引脚不应再报悬空：{d1:?}");

    vcx.simulate_keystrokes("cmd-z");
    let d2 = assert_synced(&editor, &vcx, "撤销后");
    assert_eq!(d2, d0, "撤销后 ERC 应回到初始");

    vcx.simulate_keystrokes("cmd-shift-z");
    let d3 = assert_synced(&editor, &vcx, "重做后");
    assert_eq!(d3, d1, "重做后 ERC 应与连线后一致");

    // Alt+点击 R1.a 脱线
    let alt = Modifiers { alt: true, ..Default::default() };
    vcx.simulate_mouse_down(screen(R1_A), MouseButton::Left, alt);
    vcx.simulate_mouse_up(screen(R1_A), MouseButton::Left, alt);
    let d4 = assert_synced(&editor, &vcx, "脱线后");
    assert!(d4.contains("R1.a"), "Alt+点击后 R1.a 应重新报悬空：{d4:?}");

    vcx.simulate_keystrokes("cmd-z");
    let d5 = assert_synced(&editor, &vcx, "撤销脱线后");
    assert_eq!(d5, d1, "撤销脱线后 ERC 应与连线后一致");
}
