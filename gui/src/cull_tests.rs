//! 底图视口裁剪不变量：裁剪输出 ⊆ 全量输出；全量里完全落在画布内的线条一条不少；体量显著变小。

use std::collections::HashMap;
use std::path::PathBuf;

use crate::render::prim::{build_base_prims, Prim, PrimsInput};
use crate::theme as t;

fn base(lib: &crate::model::Library, scene: &crate::model::Scene, cam: (f32, f32), zoom: f32, cull: bool) -> Vec<Prim> {
    base_with(lib, scene, cam, zoom, cull, None)
}

fn base_with(
    lib: &crate::model::Library,
    scene: &crate::model::Scene,
    cam: (f32, f32),
    zoom: f32,
    cull: bool,
    segs: Option<&[crate::model::routing::Seg]>,
) -> Vec<Prim> {
    build_base_prims(&PrimsInput {
        lib,
        scene,
        cam,
        zoom,
        selected: &[],
        rubber: None,
        ghost: &[],
        wire_preview: None,
        values: None,
        pins: &Default::default(),
        nodes: &Default::default(),
        selected_nets: &[],
        hover_net: None,
        hover_pin: None,
        erc_marks: &[],
        probes: &[],
        show_grid: true,
        cull,
        segs,
        seg_index: None,
    })
}

fn key(p: &Prim) -> String {
    format!("{p:?}")
}

fn on_canvas(p: &Prim) -> bool {
    let inside = |q: &(f32, f32)| {
        q.0 >= t::CANVAS_X && q.0 <= t::CANVAS_X + t::CANVAS_W && q.1 >= t::CANVAS_Y && q.1 <= t::CANVAS_Y + t::CANVAS_H
    };
    match p {
        Prim::Stroke { pts, .. } | Prim::Fill { pts, .. } => !pts.is_empty() && pts.iter().all(inside),
        _ => false,
    }
}

#[test]
fn viewport_cull_keeps_every_visible_prim_and_drops_offscreen() {
    let (lib, scene) = crate::model::perf_scene(&PathBuf::from(".."), 600);
    for (cam, zoom) in [((0.0_f32, 0.0_f32), 1.0_f32), ((1300.0, 1700.0), 0.5), ((900.0, 600.0), 2.0)] {
        let full = base(&lib, &scene, cam, zoom, false);
        let culled = base(&lib, &scene, cam, zoom, true);
        let mut pool: HashMap<String, usize> = HashMap::new();
        for p in &full {
            *pool.entry(key(p)).or_default() += 1;
        }
        for p in &culled {
            let k = key(p);
            let n = pool.get_mut(&k).unwrap_or_else(|| panic!("cam {cam:?} zoom {zoom}: 裁剪输出出现全量没有的 Prim：{k}"));
            assert!(*n > 0, "cam {cam:?} zoom {zoom}: Prim 重复多于全量：{k}");
            *n -= 1;
        }
        let mut kept: HashMap<String, usize> = HashMap::new();
        for p in &culled {
            *kept.entry(key(p)).or_default() += 1;
        }
        for p in full.iter().filter(|p| on_canvas(p)) {
            let k = key(p);
            let n = kept.get_mut(&k).unwrap_or_else(|| panic!("cam {cam:?} zoom {zoom}: 画布内的 Prim 被裁掉：{k}"));
            assert!(*n > 0, "cam {cam:?} zoom {zoom}: 画布内 Prim 数量不足：{k}");
            *n -= 1;
        }
        assert!(culled.len() * 2 < full.len(), "cam {cam:?} zoom {zoom}: 裁剪应显著减少 Prim：{} vs {}", culled.len(), full.len());
    }
}

#[test]
fn svg_export_path_is_not_culled() {
    let (lib, scene) = crate::model::perf_scene(&PathBuf::from(".."), 600);
    let full = base(&lib, &scene, (0.0, 0.0), 1.0, false);
    let dir = std::env::temp_dir().join("zs-gui-tests");
    std::fs::create_dir_all(&dir).unwrap();
    let out = dir.join("cull_export.svg");
    crate::render::svg::export_scene_svg(&scene, &lib, &out).expect("导出 SVG");
    let svg = std::fs::read_to_string(&out).unwrap();
    let strokes = full.iter().filter(|p| matches!(p, Prim::Stroke { .. })).count();
    assert!(svg.matches("<polyline").count() + svg.matches("<polygon").count() + svg.matches("<line").count() + svg.matches("<path").count() >= strokes / 2,
        "SVG 导出应包含全部元件/连线（不受视口裁剪影响）");
}

/// 导出坐标系不变量：`sheet_prims`（SVG / PDF 共用）输出的必须是图纸世界坐标，
/// 不能带画布在窗口里的原点偏移 (CANVAS_X + RULER, CANVAS_Y + RULER) = (250, 92)。
/// 判据：世界 x = 0 / y = 0 必然是一条主网格线，导出结果里应恰好有一条竖线落在 x = 0、一条横线落在 y = 0；
/// 旧实现把整张图往右下平移了 (250, 92)，PDF 预览里 R2 被页面右边裁掉就是这个原因。
#[test]
fn sheet_export_prims_use_world_coordinates() {
    let lib = crate::model::Library::load(&PathBuf::from(".."));
    let scene = crate::model::Scene::load(&PathBuf::from("scenes/led.zsch.json")).expect("led 场景");
    let prims = crate::render::svg::sheet_prims(&scene, &lib);
    // 两点直线且两端在同一坐标上：竖线看 x，横线看 y（容差 1e-3，避免浮点累加误差）
    let line_at = |axis: usize, v: f32| {
        prims.iter().any(|p| match p {
            Prim::Stroke { pts, .. } if pts.len() == 2 => {
                let c = |q: &(f32, f32)| if axis == 0 { q.0 } else { q.1 };
                (c(&pts[0]) - v).abs() < 1e-3 && (c(&pts[1]) - v).abs() < 1e-3
            }
            _ => false,
        })
    };
    assert!(line_at(0, 0.0), "导出应在世界 x=0 处有一条竖向网格线（说明未叠加画布原点偏移）");
    assert!(line_at(1, 0.0), "导出应在世界 y=0 处有一条横向网格线（说明未叠加画布原点偏移）");
}

/// 画布传缓存走线（按需查结点坐标）与现算全表的底图输出逐项一致（含多端网结点、手动走线、MCU 兜底符号）。
#[test]
fn base_prims_identical_with_cached_segments() {
    let lib = crate::model::Library::load(&PathBuf::from(".."));
    let mut scenes = vec![crate::model::perf_scene(&PathBuf::from(".."), 300).1];
    let led = crate::model::Scene::load(&PathBuf::from("scenes/led.zsch.json")).expect("led 场景");
    scenes.push(led);
    // 多端网 + 手动走线（触发结点绘制）+ 引用不存在的引脚
    let mut multi = scenes[0].clone();
    multi.nets.insert("M".into(), vec!["R0.a".into(), "R1.a".into(), "R2.b".into(), "R3.zz".into()]);
    multi.net_routes.insert("N5".into(), vec![(0.0, 0.0), (40.0, 0.0), (40.0, 40.0)]);
    scenes.push(multi);
    for (si, scene) in scenes.iter().enumerate() {
        let segs = crate::model::routing::scene_segments(scene, &lib);
        for (cam, zoom, cull) in [((0.0_f32, 0.0_f32), 1.0_f32, false), ((300.0, 200.0), 0.5, true), ((0.0, 0.0), 2.0, true)] {
            let a: Vec<String> = base_with(&lib, scene, cam, zoom, cull, None).iter().map(key).collect();
            let b: Vec<String> = base_with(&lib, scene, cam, zoom, cull, Some(&segs)).iter().map(key).collect();
            assert_eq!(a.len(), b.len(), "场景 {si} cam {cam:?} zoom {zoom}: Prim 数应一致");
            assert!(a == b, "场景 {si} cam {cam:?} zoom {zoom}: 缓存走线与现算底图应逐项一致");
        }
    }
}
