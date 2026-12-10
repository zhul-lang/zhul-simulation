//! 线段查询（从 `routing.rs` 拆出，行为不变）：交叉跳线检测、点到线段距离、按坐标命中网。
//! 单测仍在 `routing.rs` 的测试模块中（经重新导出访问），覆盖分桶与暴力结果一致、端点不算交叉、命中容差。

use crate::model::routing::Seg;

/// 交叉跳线：不同网的正交线段相交（交点在两段内部）→ 在水平段上画半圆跳线。
///
/// 返回 `(交点, 跳线半径方向是水平段)`；顺序固定（按 (y,x) 排序），保证可复现。
pub fn crossing_hops(segs: &[Seg]) -> Vec<(f32, f32)> {
    // ZS_HOPS_2D：二维网格分桶（桶宽 50）。竖直段放入其 x 列中 y 范围覆盖的每个格子；
    // 水平段只查自己 y 所在那一行、x 范围覆盖的格子。只按 x 分桶时同一列竖线随行数累积，
    // 大场景退化为接近 O(H×列高)（5k 元件 14.5 ms）。每对 (h, v) 最多在一个格子相遇，不会重复。
    const BUCKET: f32 = 50.0;
    let cell = |v: f32| (v / BUCKET).floor() as i32;
    let mut verticals: std::collections::HashMap<(i32, i32), Vec<&Seg>> = std::collections::HashMap::new();
    for s in segs.iter().filter(|s| s.is_vertical()) {
        let bx = cell(s.a.0);
        let (y0, y1) = (s.a.1.min(s.b.1), s.a.1.max(s.b.1));
        for by in cell(y0)..=cell(y1) {
            verticals.entry((bx, by)).or_default().push(s);
        }
    }
    let mut out = Vec::new();
    for h in segs.iter().filter(|s| s.is_horizontal()) {
        let (hy, hx0, hx1) = (h.a.1, h.a.0.min(h.b.0), h.a.0.max(h.b.0));
        let by = cell(hy);
        let (b0, b1) = (cell(hx0), cell(hx1));
        for b in b0..=b1 {
            let Some(cands) = verticals.get(&(b, by)) else { continue };
            for v in cands {
                if v.net == h.net {
                    continue;
                }
                let (vx, vy0, vy1) = (v.a.0, v.a.1.min(v.b.1), v.a.1.max(v.b.1));
                let eps = 1.5;
                if vx > hx0 + eps && vx < hx1 - eps && hy > vy0 + eps && hy < vy1 - eps {
                    out.push((vx, hy));
                }
            }
        }
    }
    out.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.total_cmp(&b.0)));
    out.dedup_by(|a, b| (a.0 - b.0).abs() < 0.5 && (a.1 - b.1).abs() < 0.5);
    out
}

/// 点到线段距离（世界坐标；命中测试用）。
pub fn dist_to_segment(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    if len2 < 1e-6 {
        return ((p.0 - a.0).powi(2) + (p.1 - a.1).powi(2)).sqrt();
    }
    let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len2).clamp(0.0, 1.0);
    let q = (a.0 + t * dx, a.1 + t * dy);
    ((p.0 - q.0).powi(2) + (p.1 - q.1).powi(2)).sqrt()
}

/// 命中哪条网（返回网名），容差单位与坐标一致。
pub fn net_at(segs: &[Seg], p: (f32, f32), tol: f32) -> Option<String> {
    let mut best: Option<(f32, String)> = None;
    for s in segs {
        let d = dist_to_segment(p, s.a, s.b);
        if d <= tol && best.as_ref().map(|b| d < b.0).unwrap_or(true) {
            best = Some((d, s.net.clone()));
        }
    }
    best.map(|(_, n)| n)
}

/// `net_at` 的索引加速版：只检查包围盒与 `p±tol` 相交的候选线段。
/// 候选按升序遍历、同样"严格更近才替换"，因此结果（含并列时取先出现者）与线性版完全一致；
/// 索引与 `segs` 不同源或查询区域过大时回退线性扫描。
pub fn net_at_indexed(segs: &[Seg], ix: &crate::engine::SegIndex, p: (f32, f32), tol: f32) -> Option<String> {
    if ix.len() != segs.len() || !tol.is_finite() {
        return net_at(segs, p, tol);
    }
    let area = crate::engine::Rect::new(p.0 - tol, p.1 - tol, p.0 + tol, p.1 + tol);
    let Some(cand) = ix.candidates(area) else {
        return net_at(segs, p, tol);
    };
    let mut best: Option<(f32, &str)> = None;
    for i in cand {
        let s = &segs[i];
        let d = dist_to_segment(p, s.a, s.b);
        if d <= tol && best.map(|b| d < b.0).unwrap_or(true) {
            best = Some((d, s.net.as_str()));
        }
    }
    best.map(|(_, n)| n.to_string())
}

/// 线段空间索引（按包围盒装桶；下标与 `segs` 一一对应）。
pub fn index_segments(segs: &[crate::model::routing::Seg]) -> crate::engine::SegIndex {
    crate::engine::SegIndex::build(
        segs.iter().map(|s| crate::engine::Rect::new(s.a.0.min(s.b.0), s.a.1.min(s.b.1), s.a.0.max(s.b.0), s.a.1.max(s.b.1))),
        64.0,
    )
}
