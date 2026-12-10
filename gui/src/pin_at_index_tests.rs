//! 引脚命中 `pin_at` 走点索引后与线性扫描逐点一致；引脚表与逐元件重算一致；附性能报告。

use std::path::PathBuf;

use crate::model::pin_query::{index_pins, pin_at, pin_at_indexed, scene_pins};

fn lcg(state: &mut u64) -> f32 {
    *state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    ((*state >> 33) as f32) / ((1u64 << 31) as f32)
}

/// 引脚表与"逐元件取符号 → to_world"的原始算法逐项一致（顺序也一致）。
#[test]
fn scene_pins_match_per_element_symbol() {
    let (lib, scene) = crate::model::perf_scene(&PathBuf::from(".."), 200);
    let pins = scene_pins(&scene, &lib);
    let scale = scene.sheet.scale();
    let mut k = 0;
    for (i, el) in scene.elements.iter().enumerate() {
        let sym = lib.symbol_for(el);
        for p in &sym.pins {
            assert_eq!((pins[k].el, pins[k].pin.as_str(), pins[k].pos), (i, p.id.as_str(), el.to_world(p.at, scale)));
            k += 1;
        }
    }
    assert_eq!(k, pins.len());
    assert!(k > 0);
}

/// 引脚点、引脚附近、随机点、远点 × 多档容差：索引版与线性版结果完全一致（含重合引脚的并列）。
#[test]
fn pin_at_indexed_matches_linear() {
    let (lib, scene) = crate::model::perf_scene(&PathBuf::from(".."), 1000);
    let pins = scene_pins(&scene, &lib);
    let ix = index_pins(&pins);
    let (mut x1, mut y1) = (f32::MIN, f32::MIN);
    for q in &pins {
        x1 = x1.max(q.pos.0);
        y1 = y1.max(q.pos.1);
    }
    let mut pts: Vec<(f32, f32)> = Vec::new();
    for q in pins.iter().step_by(5) {
        pts.push(q.pos);
        pts.push((q.pos.0 + 3.0, q.pos.1 - 4.0));
    }
    let mut st = 7u64;
    for _ in 0..2000 {
        pts.push((lcg(&mut st) * (x1 + 200.0) - 100.0, lcg(&mut st) * (y1 + 200.0) - 100.0));
    }
    pts.push((-1.0e6, 1.0e6));
    let mut hits = 0;
    for tol in [0.5f32, 6.0, 14.0, 70.0, 700.0, 1.0e6] {
        for &p in &pts {
            let a = pin_at(&pins, p, tol);
            hits += a.is_some() as usize;
            assert_eq!(a, pin_at_indexed(&pins, &ix, p, tol), "p {p:?} tol {tol}");
        }
    }
    assert!(hits > 0);
}

/// 索引过期（与引脚表长度不符）必须回退线性扫描。
#[test]
fn pin_at_indexed_falls_back_on_stale_index() {
    let (lib, scene) = crate::model::perf_scene(&PathBuf::from(".."), 50);
    let pins = scene_pins(&scene, &lib);
    let stale = index_pins(&pins[..pins.len() / 2]);
    for q in &pins {
        assert_eq!(pin_at(&pins, q.pos, 5.0), pin_at_indexed(&pins, &stale, q.pos, 5.0));
    }
}

/// 性能报告：`cargo test --release pin_at_index_perf -- --nocapture`
#[test]
fn pin_at_index_perf_report() {
    for n in [1000usize, 5000] {
        let (lib, scene) = crate::model::perf_scene(&PathBuf::from(".."), n);
        let pts: Vec<(f32, f32)> = scene.elements.iter().step_by((n / 200).max(1)).map(|e| (e.x + 5.0, e.y)).collect();
        let scale = scene.sheet.scale();
        // 改前算法：每次命中逐元件 symbol_for（克隆符号）+ to_world
        let old = |w: (f32, f32)| {
            let mut best: Option<(f32, usize)> = None;
            for (i, el) in scene.elements.iter().enumerate() {
                let sym = lib.symbol_for(el);
                for p in &sym.pins {
                    let pos = el.to_world(p.at, scale);
                    let d = ((pos.0 - w.0).powi(2) + (pos.1 - w.1).powi(2)).sqrt();
                    if d <= 14.0 && best.map(|b| d < b.0).unwrap_or(true) {
                        best = Some((d, i));
                    }
                }
            }
            best
        };
        let t0 = std::time::Instant::now();
        for &p in &pts {
            std::hint::black_box(old(p));
        }
        let to = t0.elapsed().as_secs_f64() * 1e6 / pts.len() as f64;
        let t0 = std::time::Instant::now();
        let pins = scene_pins(&scene, &lib);
        let ix = index_pins(&pins);
        let tb = t0.elapsed().as_secs_f64() * 1e3;
        let t0 = std::time::Instant::now();
        for &p in &pts {
            std::hint::black_box(pin_at_indexed(&pins, &ix, p, 14.0));
        }
        let ti = t0.elapsed().as_secs_f64() * 1e6 / pts.len() as f64;
        eprintln!("pin-at-index: 元件 {n} · 引脚 {} · 每次命中 改前 {to:.2} µs → 索引 {ti:.2} µs（建表+索引 {tb:.2} ms，场景变化才重建）", pins.len());
    }
}
