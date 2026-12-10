//! 叠加文字层视口裁剪不变量（P2 脏区/增量重绘）：
//! 1. 大场景下叠加文字只为可见区域（含边距）生成，数量与视口相关、与场景规模无关；
//! 2. 可见区域内部的每个标签（文本 + 位置）与不裁剪的全量结果一致；
//! 3. 平移相机后，新进入视口的标签出现、离开视口的标签消失。

use std::collections::BTreeSet;
use std::path::PathBuf;

use gpui_kit::{Entity, TestAppContext, VisualTestContext};

use crate::app::editor::Editor;
use crate::theme as t;
use crate::ui_tests::open;

/// 叠加文字锚点允许落在画布外的边距（与实现中的 OVERLAY_CULL_MARGIN 一致）。
const M: f32 = 120.0;

fn load_perf(editor: &Entity<Editor>, vcx: &mut VisualTestContext, n: usize) {
    editor.update(vcx, |e, _| {
        let (lib, scene) = crate::model::perf_scene(&PathBuf::from(".."), n);
        e.lib = lib;
        e.scene = scene;
        e.selected.clear();
        e.selected_nets.clear();
        e.cam = (0.0, 0.0);
        e.zoom = 1.0;
    });
}

fn in_view(x: f32, y: f32) -> bool {
    (-M..=t::CANVAS_W + M).contains(&x) && (-M..=t::CANVAS_H + M).contains(&y)
}

#[gpui_kit::test]
fn overlay_labels_are_viewport_culled_on_large_scene(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    load_perf(&editor, &mut vcx, 2000);
    let labels = editor.read_with(&vcx, |e, _| e.overlay_labels_with_net());
    let outside: Vec<String> =
        labels.iter().filter(|l| !in_view(l.0, l.1)).take(5).map(|l| format!("{:?}@({:.0},{:.0})", l.2, l.0, l.1)).collect();
    assert!(outside.is_empty(), "叠加文字应只生成视口内（含边距）的标签，越界示例：{outside:?}");
    // 2000 个元件 → 元件名 2000 + 网名 2000；视口里只放得下几百个
    assert!(labels.len() < 600, "大场景叠加文字数量应与视口相关：{} 个", labels.len());
}

#[gpui_kit::test]
fn culled_overlay_labels_match_full_labels_inside_view(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    load_perf(&editor, &mut vcx, 300);
    let culled = editor.read_with(&vcx, |e, _| e.overlay_labels_with_net());
    let full = editor.read_with(&vcx, |e, _| e.overlay_labels_unculled());
    // 只比对画布内部（远离边缘）的标签：边缘处的避让可能受视口外邻居影响
    let inner = |x: f32, y: f32| (60.0..=t::CANVAS_W - 160.0).contains(&x) && (60.0..=t::CANVAS_H - 60.0).contains(&y);
    let key = |l: &crate::ui::canvas::OverlayLabel| format!("{}@{:.1},{:.1}", l.2, l.0, l.1);
    let a: BTreeSet<String> = culled.iter().filter(|l| inner(l.0, l.1)).map(key).collect();
    let b: BTreeSet<String> = full.iter().filter(|l| inner(l.0, l.1)).map(key).collect();
    assert!(!b.is_empty(), "参照里画布内部应有标签");
    assert_eq!(a, b, "视口内部的标签（文本+位置）必须与全量结果一致");
}

#[gpui_kit::test]
fn panning_brings_offscreen_labels_into_view(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    load_perf(&editor, &mut vcx, 2000);
    let far = "R1999".to_string();
    let has = |editor: &Entity<Editor>, vcx: &VisualTestContext, id: &str| {
        editor.read_with(vcx, |e, _| e.overlay_labels_with_net().iter().any(|l| l.2 == id))
    };
    assert!(has(&editor, &vcx, "R0"), "原点附近的元件名初始应生成");
    assert!(!has(&editor, &vcx, &far), "远处元件名初始不应生成");
    let (x, y) = editor.read_with(&vcx, |e, _| {
        let el = e.scene.elements.iter().find(|el| el.id == far).unwrap();
        (el.x, el.y)
    });
    editor.update(&mut vcx, |e, _| e.cam = (x - 300.0, y - 200.0));
    assert!(has(&editor, &vcx, &far), "平移到远处后该元件名应出现");
    assert!(!has(&editor, &vcx, "R0"), "原点附近的元件名平移后应消失");
}

/// 性能报告（不对耗时断言，避免 CI 抖动）：大场景叠加文字裁剪前后的数量与耗时。
/// 运行：`cargo test --release overlay_cull_perf -- --nocapture`
#[gpui_kit::test]
fn overlay_cull_perf_report(cx: &mut TestAppContext) {
    let (editor, mut vcx) = open(cx);
    for n in [1000usize, 5000] {
        load_perf(&editor, &mut vcx, n);
        let (nc, tc, nf, tf) = editor.read_with(&vcx, |e, _| {
            let _ = e.segs_shared(); // 预热走线缓存，只测叠加文字本身
            let t0 = std::time::Instant::now();
            let c = e.overlay_labels_with_net().len();
            let tc = t0.elapsed().as_secs_f64() * 1000.0;
            let t1 = std::time::Instant::now();
            let f = e.overlay_labels_unculled().len();
            (c, tc, f, t1.elapsed().as_secs_f64() * 1000.0)
        });
        eprintln!("overlay-cull: 元件 {n} · 裁剪 {nc} 个 {tc:.2} ms · 全量 {nf} 个 {tf:.2} ms");
        assert!(nc * 5 < nf, "元件 {n}: 裁剪后叠加文字应显著减少（{nc} vs {nf}）");
    }
}
