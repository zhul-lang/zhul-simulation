//! 命中测试 `net_at` 走线段空间索引后与线性扫描逐点一致；附性能报告。

use std::path::PathBuf;

use crate::model::routing::{net_at, net_at_indexed, scene_segments};
use crate::model::seg_query::index_segments;

/// 确定性伪随机（不引依赖）。
fn lcg(state: &mut u64) -> f32 {
    *state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    ((*state >> 33) as f32) / ((1u64 << 31) as f32)
}

/// 段端点、段中点附近、随机点、远离点 × 多种容差：索引版与线性版结果完全一致。
#[test]
fn net_at_indexed_matches_linear() {
    let (lib, scene) = crate::model::perf_scene(&PathBuf::from(".."), 1000);
    let segs = scene_segments(&scene, &lib);
    let ix = index_segments(&segs);
    let (mut x1, mut y1) = (f32::MIN, f32::MIN);
    for s in &segs {
        x1 = x1.max(s.a.0.max(s.b.0));
        y1 = y1.max(s.a.1.max(s.b.1));
    }
    let mut pts: Vec<(f32, f32)> = Vec::new();
    for s in segs.iter().step_by(7) {
        pts.push(s.a);
        pts.push(((s.a.0 + s.b.0) / 2.0 + 3.0, (s.a.1 + s.b.1) / 2.0 - 2.0));
    }
    let mut st = 42u64;
    for _ in 0..2000 {
        pts.push((lcg(&mut st) * (x1 + 200.0) - 100.0, lcg(&mut st) * (y1 + 200.0) - 100.0));
    }
    pts.push((-1.0e6, -1.0e6));
    let mut hits = 0;
    for tol in [0.5f32, 5.0, 9.0, 70.0, 700.0, 1.0e6] {
        for &p in &pts {
            let a = net_at(&segs, p, tol);
            hits += a.is_some() as usize;
            assert_eq!(a, net_at_indexed(&segs, &ix, p, tol), "p {p:?} tol {tol}");
        }
    }
    assert!(hits > 0, "测试点应至少命中部分线段");
}

/// 索引与线段不同源（长度不符）时必须回退线性扫描而不是越界/漏检。
#[test]
fn net_at_indexed_falls_back_on_stale_index() {
    let (lib, scene) = crate::model::perf_scene(&PathBuf::from(".."), 50);
    let segs = scene_segments(&scene, &lib);
    let stale = index_segments(&segs[..segs.len() / 2]);
    for s in segs.iter() {
        assert_eq!(net_at(&segs, s.b, 5.0), net_at_indexed(&segs, &stale, s.b, 5.0));
    }
}

/// 性能报告：`cargo test --release net_at_index_perf -- --nocapture`
#[test]
fn net_at_index_perf_report() {
    for n in [1000usize, 5000] {
        let (lib, scene) = crate::model::perf_scene(&PathBuf::from(".."), n);
        let segs = scene_segments(&scene, &lib);
        let ix = index_segments(&segs);
        let pts: Vec<(f32, f32)> = segs.iter().step_by((segs.len() / 200).max(1)).map(|s| s.a).collect();
        let time = |f: &dyn Fn((f32, f32)) -> Option<String>| {
            let t0 = std::time::Instant::now();
            for &p in &pts {
                std::hint::black_box(f(p));
            }
            t0.elapsed().as_secs_f64() * 1.0e6 / pts.len() as f64
        };
        let tl = time(&|p| net_at(&segs, p, 7.0));
        let ti = time(&|p| net_at_indexed(&segs, &ix, p, 7.0));
        eprintln!("net-at-index: 元件 {n} · 段 {} · 每次命中 线性 {tl:.2} µs → 索引 {ti:.2} µs", segs.len());
    }
}
