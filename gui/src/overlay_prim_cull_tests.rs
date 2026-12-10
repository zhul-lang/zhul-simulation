//! 叠加 Prim（选中网高亮 / 悬停网 / 探针光晕与三角 / 选中网引脚环）视口裁剪不变量（P2 脏区）：
//! 1. 大场景下 cull=true 的叠加 Prim 数量显著少于全量（与视口相关、与场景规模无关）；
//! 2. 裁剪结果是全量结果的子集，且完全落在画布内部的全量 Prim 一个不少；
//! 3. 探针三角仍取该网全场景第一段中点（不因裁剪换位置）。

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use crate::render::prim::{build_overlay_prims, Prim, PrimsInput};
use crate::theme as t;

static NO_PINS: BTreeMap<String, (f64, String)> = BTreeMap::new();
static NO_NODES: BTreeMap<String, f64> = BTreeMap::new();

fn overlay(lib: &crate::model::Library, scene: &crate::model::Scene, cam: (f32, f32), nets: &[String], probes: &[String], cull: bool) -> Vec<Prim> {
    build_overlay_prims(&PrimsInput {
        lib,
        scene,
        cam,
        zoom: 1.0,
        selected: &[],
        rubber: None,
        ghost: &[],
        wire_preview: None,
        values: None,
        pins: &NO_PINS,
        nodes: &NO_NODES,
        selected_nets: nets,
        hover_net: None,
        hover_pin: None,
        erc_marks: &[],
        probes,
        show_grid: false,
        cull,
        segs: None,
        seg_index: None,
    })
}

fn pts(p: &Prim) -> Vec<(f32, f32)> {
    match p {
        Prim::Stroke { pts, .. } | Prim::Fill { pts, .. } => pts.clone(),
        Prim::Rect { x, y, w, h, .. } => vec![(*x, *y), (x + w, y + h)],
        Prim::Text { x, y, .. } => vec![(*x, *y)],
    }
}

fn key(p: &Prim) -> String {
    match p {
        Prim::Stroke { pts, w, dashed, closed, color } => format!("S{pts:?}{w}{dashed}{closed}{:?}", (color.r, color.g, color.b, color.a)),
        Prim::Fill { pts, color } => format!("F{pts:?}{:?}", (color.r, color.g, color.b, color.a)),
        Prim::Rect { x, y, w, h, .. } => format!("R{x},{y},{w},{h}"),
        Prim::Text { x, y, text, .. } => format!("T{x},{y},{text}"),
    }
}

fn inside_canvas(p: &Prim) -> bool {
    pts(p).iter().all(|&(x, y)| (t::CANVAS_X + 20.0..=t::CANVAS_X + t::CANVAS_W - 20.0).contains(&x) && (t::CANVAS_Y + 20.0..=t::CANVAS_Y + t::CANVAS_H - 20.0).contains(&y))
}

#[test]
fn overlay_prims_are_viewport_culled_on_large_scene() {
    let (lib, scene) = crate::model::perf_scene(&PathBuf::from(".."), 2000);
    let nets: Vec<String> = scene.nets.keys().cloned().collect();
    for (sel, probes) in [(&nets[..], &[][..]), (&[][..], &nets[..]), (&nets[..], &nets[..])] {
        let full = overlay(&lib, &scene, (0.0, 0.0), sel, probes, false);
        let culled = overlay(&lib, &scene, (0.0, 0.0), sel, probes, true);
        assert!(!culled.is_empty(), "视口内应有高亮/探针 Prim");
        assert!(culled.len() * 5 < full.len(), "裁剪后叠加 Prim 应显著减少：{} vs {}", culled.len(), full.len());
        let full_keys: BTreeSet<String> = full.iter().map(key).collect();
        let culled_keys: BTreeSet<String> = culled.iter().map(key).collect();
        for k in &culled_keys {
            assert!(full_keys.contains(k), "裁剪结果必须是全量子集：{k}");
        }
        for p in full.iter().filter(|p| inside_canvas(p)) {
            assert!(culled_keys.contains(&key(p)), "画布内部的 Prim 不能被裁掉：{}", key(p));
        }
    }
}

#[test]
fn overlay_cull_is_identity_on_small_scene() {
    let (lib, scene) = crate::model::perf_scene(&PathBuf::from(".."), 4);
    let nets: Vec<String> = scene.nets.keys().cloned().collect();
    // cam=(0,0) 时部分引脚/走线在画布外（本就该被裁）。按全量 Prim 包围盒把场景居中到画布：
    // zoom=1 时屏幕坐标随相机平移一一对应，cam += 包围盒中心 - 画布中心。
    let p0 = overlay(&lib, &scene, (0.0, 0.0), &nets, &nets, false);
    let all: Vec<(f32, f32)> = p0.iter().flat_map(pts).collect();
    let (x0, x1) = all.iter().fold((f32::MAX, f32::MIN), |a, p| (a.0.min(p.0), a.1.max(p.0)));
    let (y0, y1) = all.iter().fold((f32::MAX, f32::MIN), |a, p| (a.0.min(p.1), a.1.max(p.1)));
    let cam = ((x0 + x1) / 2.0 - (t::CANVAS_X + t::CANVAS_W / 2.0), (y0 + y1) / 2.0 - (t::CANVAS_Y + t::CANVAS_H / 2.0));
    let full_p = overlay(&lib, &scene, cam, &nets, &nets, false);
    assert!(full_p.iter().all(inside_canvas), "测试前提：小场景叠加 Prim 应全部在画布内部");
    let full: Vec<String> = full_p.iter().map(key).collect();
    let culled: Vec<String> = overlay(&lib, &scene, cam, &nets, &nets, true).iter().map(key).collect();
    assert_eq!(full, culled, "场景全在视口内时裁剪不应改变任何叠加 Prim（含顺序）");
}

/// 性能报告（不对耗时断言）：`cargo test --release overlay_prim_cull_perf -- --nocapture`
#[test]
fn overlay_prim_cull_perf_report() {
    for n in [1000usize, 5000] {
        let (lib, scene) = crate::model::perf_scene(&PathBuf::from(".."), n);
        let nets: Vec<String> = scene.nets.keys().cloned().collect();
        let segs = crate::model::routing::scene_segments(&scene, &lib);
        let run = |cull: bool| {
            let t0 = std::time::Instant::now();
            let v = build_overlay_prims(&PrimsInput {
                lib: &lib, scene: &scene, cam: (0.0, 0.0), zoom: 1.0, selected: &[], rubber: None, ghost: &[],
                wire_preview: None, values: None, pins: &NO_PINS, nodes: &NO_NODES, selected_nets: &nets,
                hover_net: None, hover_pin: None, erc_marks: &[], probes: &nets, show_grid: false, cull, segs: Some(&segs[..]), seg_index: None,
            });
            (v.len(), t0.elapsed().as_secs_f64() * 1000.0)
        };
        let (nf, tf) = run(false);
        let (nc, tc) = run(true);
        eprintln!("overlay-prim-cull: 元件 {n} · 全选+全探针 · 裁剪 {nc} 个 {tc:.2} ms · 全量 {nf} 个 {tf:.2} ms");
        assert!(nc * 5 < nf);
    }
}

fn overlay_ix(lib: &crate::model::Library, scene: &crate::model::Scene, cam: (f32, f32), zoom: f32, nets: &[String], segs: &[crate::model::routing::Seg], ix: Option<&crate::engine::SegIndex>) -> Vec<String> {
    build_overlay_prims(&PrimsInput {
        lib, scene, cam, zoom, selected: &[], rubber: None, ghost: &[], wire_preview: None, values: None,
        pins: &NO_PINS, nodes: &NO_NODES, selected_nets: nets, hover_net: nets.first().map(String::as_str), hover_pin: None,
        erc_marks: &[], probes: nets, show_grid: false, cull: true, segs: Some(segs), seg_index: ix,
    })
    .iter()
    .map(key)
    .collect()
}

/// 叠加层走线段空间索引后，输出与线性扫描逐项一致（含顺序）；覆盖多相机/缩放（含极度缩小回退扫描）。
#[test]
fn overlay_seg_index_matches_linear_scan() {
    let (lib, scene) = crate::model::perf_scene(&PathBuf::from(".."), 2000);
    let nets: Vec<String> = scene.nets.keys().cloned().collect();
    let segs = crate::model::routing::scene_segments(&scene, &lib);
    let ix = crate::model::seg_query::index_segments(&segs);
    assert_eq!(ix.len(), segs.len());
    for (cam, zoom) in [((0.0, 0.0), 1.0), ((1500.0, 900.0), 1.0), ((-300.0, -200.0), 2.5), ((4000.0, 2500.0), 0.4), ((0.0, 0.0), 0.01)] {
        let a = overlay_ix(&lib, &scene, cam, zoom, &nets, &segs, None);
        let b = overlay_ix(&lib, &scene, cam, zoom, &nets, &segs, Some(&ix));
        assert_eq!(a, b, "cam {cam:?} zoom {zoom}：索引结果必须与线性扫描完全一致");
    }
}

/// 性能报告：`cargo test --release overlay_seg_index_perf -- --nocapture`
#[test]
fn overlay_seg_index_perf_report() {
    for n in [1000usize, 5000] {
        let (lib, scene) = crate::model::perf_scene(&PathBuf::from(".."), n);
        let nets: Vec<String> = scene.nets.keys().cloned().collect();
        let segs = crate::model::routing::scene_segments(&scene, &lib);
        let t0 = std::time::Instant::now();
        let ix = crate::model::seg_query::index_segments(&segs);
        let tb = t0.elapsed().as_secs_f64() * 1000.0;
        let time = |ix: Option<&crate::engine::SegIndex>| {
            let t0 = std::time::Instant::now();
            for _ in 0..20 {
                let _ = overlay_ix(&lib, &scene, (0.0, 0.0), 1.0, &nets[..1], &segs, ix);
            }
            t0.elapsed().as_secs_f64() * 1000.0 / 20.0
        };
        let (tl, ti) = (time(None), time(Some(&ix)));
        eprintln!("overlay-seg-index: 元件 {n} · 段 {} · 建索引 {tb:.2} ms（缓存，仅编辑后一次）· 叠加 线性 {tl:.3} ms → 索引 {ti:.3} ms", segs.len());
    }
}
