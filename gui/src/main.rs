//! zhul-simulation 原理图编辑器（GPUI 原生壳，M1）。
//!
//! 跑法（在 `gui/` 下）：`cargo run --release [场景.json]`
//! 组件包默认取 `../components`（即 `zhul-simulation/components`）。

mod app;
mod cli;
mod engine;
mod i18n;
mod model;
mod paths;
mod prelude;
mod render;
mod runtime;
mod theme;
#[cfg(test)]
mod ui_tests;
#[cfg(test)]
mod drag_tests;
#[cfg(test)]
mod undo_tests;
#[cfg(test)]
mod undo_roundtrip_tests;
#[cfg(test)]
mod pin_wire_tests;
#[cfg(test)]
mod net_follow_tests;
#[cfg(test)]
mod zoom_hit_tests;
#[cfg(test)]
mod erc_sync_tests;
#[cfg(test)]
mod cull_tests;
#[cfg(test)]
mod overlay_cull_tests;
#[cfg(test)]
mod seg_cache_tests;
#[cfg(test)]
mod overlay_layout_tests;
#[cfg(test)]
mod shove_tests;
#[cfg(test)]
mod wire_route_tests;
#[cfg(test)]
mod trunk_tests;
#[cfg(test)]
mod trunk_shove_tests;
#[cfg(test)]
mod pdf_export_tests;
#[cfg(test)]
mod find_pin_tests;
#[cfg(test)]
mod highlight_tests;
#[cfg(test)]
mod overlay_prim_cull_tests;
#[cfg(test)]
mod net_at_index_tests;
#[cfg(test)]
mod pin_at_index_tests;
#[cfg(test)]
mod i18n_audit_tests;
mod ui;

use std::path::PathBuf;

use gpui_kit::{px, size, App, AppContext, Bounds, WindowBounds, WindowOptions};

fn main() {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    // `--cli <subcommand> [args...]`：本地 AI / 脚本操控正在运行的 zs-gui 窗口与截图。
    if let Some(pos) = argv.iter().position(|a| a == "--cli") {
        let code = app::ipc::run_cli_client(&argv[pos + 1..]);
        std::process::exit(code);
    }
    // `--export-znet <out.json>`：把场景导出成 znet/1（CLI/CI 用）。
    if let Some(pos) = argv.iter().position(|a| a == "--export-znet") {
        let out = argv.get(pos + 1).cloned().unwrap_or_else(|| "out.znet.json".into());
        let scene_arg = argv.iter().find(|a| !a.starts_with("--") && *a != &out).cloned();
        let scene = paths::resolve_scene(scene_arg.as_deref());
        let roots = paths::roots();
        if std::env::var("ZS_DEBUG").is_ok() {
            let scene_obj = model::Scene::load(&scene).ok();
            let lib = model::Library::load(&roots);
            eprintln!("packages: {:?}", lib.packages.iter().map(|p| p.dir.clone()).collect::<Vec<_>>());
            if let Some(sc) = &scene_obj {
                for el in &sc.elements {
                    let sym = lib.symbol_for(el);
                    eprintln!("{} {} pins={:?}", el.id, el.component, sym.pins.iter().map(|p| p.id.clone()).collect::<Vec<_>>());
                }
            }
        }
        match model::export_znet_file(&scene, &roots, &PathBuf::from(out)) {
            Ok(()) => {
                println!("已导出 znet/1");
                std::process::exit(0);
            }
            Err(e) => {
                eprintln!("导出失败：{e}");
                std::process::exit(1);
            }
        }
    }
    // `--perf [N]`：生成 N 个元件的场景，测 build_prims 的耗时（P4 性能基准）。
    if let Some(pos) = argv.iter().position(|a| a == "--perf") {
        let n = argv
            .get(pos + 1)
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(1000);
        let (lib, scene) = model::perf_scene(&paths::roots(), n);
        let t0 = std::time::Instant::now();
        let prims = render::build_prims(&render::prim::PrimsInput {
            lib: &lib,
            scene: &scene,
            cam: (0.0, 0.0),
            zoom: 1.0,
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
        cull: false,
        segs: None,
        seg_index: None,
        });
        let dt = t0.elapsed();
        println!(
            "perf: 元件 {n} · prims {} · build_prims {:.2} ms（{:.1} µs/元件）",
            prims.len(),
            dt.as_secs_f64() * 1000.0,
            dt.as_secs_f64() * 1e6 / n as f64
        );
        // 底图缓存每帧都要算场景签名：单独报其耗时（取 20 次平均）
        let t1 = std::time::Instant::now();
        let mut acc = 0u64;
        for _ in 0..20 {
            acc ^= app::render_cache::scene_signature(std::hint::black_box(&scene));
        }
        let sig = t1.elapsed().as_secs_f64() * 1000.0 / 20.0;
        println!("sig: 元件 {n} · scene_signature {sig:.3} ms/帧（{acc:x}）");
        // 鼠标移动/命中测试取走线：未缓存 = 建表 + 全量路由；缓存命中 = 仅算场景签名比对
        let t3 = std::time::Instant::now();
        let segs_full = model::routing::scene_segments(&scene, &lib);
        let route_ms = t3.elapsed().as_secs_f64() * 1000.0;
        println!("route: 元件 {n} · 线段 {} · scene_segments {route_ms:.2} ms（缓存命中≈scene_signature {sig:.3} ms）", segs_full.len());
        // GUI 画布实际路径：底图视口裁剪（cull=true）
        let t2 = std::time::Instant::now();
        let view_prims = render::prim::build_base_prims(&render::prim::PrimsInput {
            lib: &lib,
            scene: &scene,
            cam: (0.0, 0.0),
            zoom: 1.0,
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
            cull: true,
            segs: Some(&segs_full[..]),
            seg_index: None,
        });
        println!(
            "perf-view: 元件 {n} · 可见底图 prims {} · build_base_prims(cull+缓存走线) {:.2} ms",
            view_prims.len(),
            t2.elapsed().as_secs_f64() * 1000.0
        );
        std::process::exit(0);
    }
    // `--shot <out.png>`：headless 渲染**真实 GPUI 界面**并截图（设计评审/CI 视觉基线）。
    if let Some(pos) = argv.iter().position(|a| a == "--shot") {
        let out = argv.get(pos + 1).cloned().unwrap_or_else(|| "shot.png".into());
        let scene_arg = argv.iter().find(|a| !a.starts_with("--") && *a != &out).cloned();
        let scene = paths::resolve_scene(scene_arg.as_deref());
        if let Err(e) = shot(&scene, &paths::roots(), &PathBuf::from(out)) {
            eprintln!("截图失败：{e}");
            std::process::exit(1);
        }
        std::process::exit(0);
    }
    if let Some(pos) = argv.iter().position(|a| a == "--svg") {
        let out = argv.get(pos + 1).cloned().unwrap_or_else(|| "out.svg".into());
        let scene_arg = argv.iter().find(|a| !a.starts_with("--") && *a != &out).cloned();
        let scene = paths::resolve_scene(scene_arg.as_deref());
        let roots = paths::roots();
        match render::render_svg_preview(&scene, &roots, &PathBuf::from(out)) {
            Ok(()) => std::process::exit(0),
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
    }
    // `--compare-png <基线.png> <实际.png> [最大差异比例]`：截图基线对比（门禁用；通道容差 8）
    if let Some(pos) = argv.iter().position(|a| a == "--compare-png") {
        let (Some(base), Some(actual)) = (argv.get(pos + 1), argv.get(pos + 2)) else {
            eprintln!("用法：zs-gui --compare-png <基线.png> <实际.png> [最大差异比例，默认 0.005]");
            std::process::exit(2);
        };
        let max_ratio: f64 = argv.get(pos + 3).and_then(|s| s.parse().ok()).unwrap_or(0.005);
        match render::pixel_diff::diff_png(&PathBuf::from(base), &PathBuf::from(actual), 8) {
            Ok(r) => {
                println!(
                    "shot-diff: {}×{} · 差异像素 {} · {:.4}% · 区域 {:?}（阈值 {:.2}%）",
                    r.width, r.height, r.diff_pixels, r.ratio * 100.0, r.bbox, max_ratio * 100.0
                );
                std::process::exit(if r.ratio <= max_ratio { 0 } else { 1 });
            }
            Err(e) => {
                eprintln!("截图对比失败：{e}");
                std::process::exit(1);
            }
        }
    }
    let launch = match cli::parse_launch(&argv) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2);
        }
    };
    let scene = paths::resolve_scene(launch.scene.as_deref());
    let roots = launch.roots.map(PathBuf::from).unwrap_or_else(paths::roots);

    let user_settings = app::settings::load();
    app::settings::apply(&user_settings);

    gpui_kit::application().with_assets(gpui_kit::assets::AllAssets).run(move |cx: &mut App| {
        gpui_kit::init(cx);
        let bounds = Bounds::centered(None, size(px(1320.0), px(860.0)), cx);
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                focus: true,
                ..Default::default()
            },
            cx,
            {
                let scene = scene.clone();
                let roots = roots.clone();
                move |window, cx| {
                    let editor = cx.new(|cx| crate::app::editor::Editor::new(scene.clone(), roots.clone(), window, cx));
                    crate::app::native_menu::set_editor(cx, editor.downgrade());
                    editor
                }
            },
        )
        .expect("打开窗口");
        crate::app::native_menu::install(cx);
        cx.activate(true);
    });
}


/// Headless 截图：真实 GPUI 渲染（Metal 离屏）→ PNG。
fn shot(scene: &std::path::Path, roots: &std::path::Path, out: &std::path::Path) -> Result<(), String> {
    use std::sync::Arc;
    let text_system = gpui_kit::platform::current_platform(true).text_system();
    let assets: Arc<dyn gpui_kit::AssetSource> = Arc::new(gpui_kit::assets::AllAssets);
    let mut cx = gpui_kit::HeadlessAppContext::with_platform(text_system, assets, || {
        gpui_kit::platform::current_headless_renderer()
    });
    {
        let mut app = cx.app.borrow_mut();
        gpui_kit::init(&mut app);
    }
    let (scene, roots) = (scene.to_path_buf(), roots.to_path_buf());
    let handle = cx
        .open_window(gpui_kit::size(gpui_kit::px(1320.0), gpui_kit::px(860.0)), move |window, cx| {
            cx.new(|cx| crate::app::editor::Editor::new(scene.clone(), roots.clone(), window, cx))
        })
        .map_err(|e| format!("打开 headless 窗口失败：{e}"))?;
    cx.run_until_parked();
    let img = cx
        .capture_screenshot(handle.into())
        .map_err(|e| format!("截图失败：{e}"))?;
    img.save(out).map_err(|e| format!("写 {}：{e}", out.display()))?;
    println!("已写出截图：{}（{}×{}）", out.display(), img.width(), img.height());
    Ok(())
}
