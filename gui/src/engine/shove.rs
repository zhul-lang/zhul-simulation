//! 推挤布线（push/shove）：拖动一条走线时，把挡路的**其它网平行段**推到安全间距之外。
//! [`shove`] 是单遍基元；[`shove_cascade`] 在其上做分波级联（被推开的线继续推它碰到的线）。
//!
//! 规则（纯几何，与 UI/渲染解耦）：
//! * 只处理与被拖折线某段**平行**、在另一轴上投影**重叠**、且间距 < `clearance` 的段；
//! * 推向邻居原本所在的一侧（重合时推向正方向），目标坐标向外吸附到网格；
//! * 首/末段连着引脚：只平移段本身，补肘点连回原端点（与 `RouteDrag` 拖首末段一致），端点不动；
//! * `shove` 单遍、不级联：被推的线不再推别人；级联见 [`shove_cascade`]（分波 + 锁定，防循环、有深度上限）。
//!
//! 调用方应以**拖动开始时的快照**为输入，每次光标移动重新计算（幂等，不累积误差）。

use super::geom::{orthogonalize, Point};

#[derive(Debug, Clone, Copy)]
pub struct ShoveParams {
    /// 平行段最小间距（世界坐标）
    pub clearance: f32,
    pub grid: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Shoved {
    pub net: String,
    pub points: Vec<Point>,
}

fn is_h(a: Point, b: Point) -> bool {
    (a.y - b.y).abs() < 0.5 && (a.x - b.x).abs() >= 0.5
}

fn is_v(a: Point, b: Point) -> bool {
    (a.x - b.x).abs() < 0.5 && (a.y - b.y).abs() >= 0.5
}

/// 区间 [a0,a1] 与 [b0,b1]（无序）的重叠长度。
fn overlap(a0: f32, a1: f32, b0: f32, b1: f32) -> f32 {
    a0.max(a1).min(b0.max(b1)) - a0.min(a1).max(b0.min(b1))
}

/// 向外吸附到网格（side > 0 向上取整，否则向下取整）。
fn snap_out(v: f32, side: f32, grid: f32) -> f32 {
    if grid <= 0.0 {
        return v;
    }
    if side > 0.0 { (v / grid).ceil() * grid } else { (v / grid).floor() * grid }
}

/// 某个邻居段需要移到的新坐标（水平段 = 新 y，竖直段 = 新 x）；不受影响返回 None。
fn required(seg: (Point, Point), moved: &[Point], p: ShoveParams) -> Option<f32> {
    let (a, b) = seg;
    let horizontal = is_h(a, b);
    if !horizontal && !is_v(a, b) {
        return None;
    }
    let mut best: Option<f32> = None;
    for w in moved.windows(2) {
        let (m0, m1) = (w[0], w[1]);
        let (parallel, ov, d, base) = if horizontal {
            (is_h(m0, m1), overlap(a.x, b.x, m0.x, m1.x), a.y - m0.y, m0.y)
        } else {
            (is_v(m0, m1), overlap(a.y, b.y, m0.y, m1.y), a.x - m0.x, m0.x)
        };
        if !parallel || ov <= 0.5 || d.abs() >= p.clearance {
            continue;
        }
        let side = if d.abs() < 0.01 { 1.0 } else { d.signum() };
        let target = snap_out(base + side * p.clearance, side, p.grid);
        let cur = if horizontal { a.y } else { a.x };
        // 多个被拖段同时挤压：取离原位最远的（保证与每一段都拉开）
        best = Some(match best {
            Some(prev) if (prev - cur).abs() >= (target - cur).abs() => prev,
            _ => target,
        });
    }
    best
}

/// 单段推挤基元（公开给多端网主干使用）：段 `seg` 若与 `moved` 某段平行、投影重叠且间距 < clearance，
/// 返回它应移到的新坐标（水平段 = 新 y，竖直段 = 新 x，已向外吸附网格）；不受影响返回 `None`。
///
/// 主干只有一段且由 `coord` 唯一描述，所以调用方直接把返回值写回 `Trunk.coord`，分支随之重算。
pub fn segment_shift(seg: (Point, Point), moved: &[Point], p: ShoveParams) -> Option<f32> {
    required(seg, moved, p)
}

/// 计算被推开的邻居走线（只返回确实改变了的网）。
pub fn shove(moved: &[Point], others: &[(String, Vec<Point>)], p: ShoveParams) -> Vec<Shoved> {
    let mut out = Vec::new();
    if moved.len() < 2 {
        return out;
    }
    for (net, pts) in others {
        if pts.len() < 2 {
            continue;
        }
        let n = pts.len();
        let shifts: Vec<Option<f32>> = (0..n - 1).map(|i| required((pts[i], pts[i + 1]), moved, p)).collect();
        if shifts.iter().all(Option::is_none) {
            continue;
        }
        let mut w = pts.clone();
        let mut pin_first = false;
        let mut pin_last = false;
        for (i, s) in shifts.iter().enumerate() {
            let Some(v) = *s else { continue };
            if is_h(pts[i], pts[i + 1]) {
                w[i].y = v;
                w[i + 1].y = v;
            } else {
                w[i].x = v;
                w[i + 1].x = v;
            }
            pin_first |= i == 0;
            pin_last |= i + 2 == n;
        }
        if pin_last {
            w.push(pts[n - 1]);
        }
        if pin_first {
            w.insert(0, pts[0]);
        }
        let w = orthogonalize(&w);
        if w != *pts {
            out.push(Shoved { net: net.clone(), points: w });
        }
    }
    out
}

/// 级联推挤：被推开的线继续推它碰到的线，直到没有新冲突或达到 `max_depth` 波。
///
/// 算法（分波 BFS）：
/// * 第 0 波推挤者 = 被拖网新折线 `moved`；每一波里，对每个推挤者调用单遍 [`shove`]，
///   候选只包含**尚未锁定**的邻居，结果立即写回当前状态（同一波内多个推挤者可叠加推同一条网）；
/// * 一波结束后，本波被推动的网全部**锁定**，并作为下一波的推挤者；
/// * 锁定保证不会出现"A 推 B、B 再把 A 推回去"的循环：每波至少锁定一条新网，
///   所以最多 `others.len()` 波必然终止，`max_depth` 再给交互耗时加一道上限；
/// * `max_depth == 1` 时与单遍 [`shove`] 结果相同；`max_depth == 0` 按 1 处理。
///
/// 返回：相对输入 `others` 确实改变了的网（顺序与输入一致，确定性）。
pub fn shove_cascade(moved: &[Point], others: &[(String, Vec<Point>)], p: ShoveParams, max_depth: usize) -> Vec<Shoved> {
    // 当前状态：每条邻居网的最新折线；locked[i] = 该网已被推过（不再被推）
    let mut cur: Vec<(String, Vec<Point>)> = others.to_vec();
    let mut locked = vec![false; cur.len()];
    let mut frontier: Vec<Vec<Point>> = vec![moved.to_vec()];
    for _ in 0..max_depth.max(1) {
        // 本波被推动的网下标（去重，保持首次出现顺序）
        let mut touched: Vec<usize> = Vec::new();
        for pusher in &frontier {
            let cand: Vec<(String, Vec<Point>)> = cur
                .iter()
                .zip(&locked)
                .filter(|(_, l)| !**l)
                .map(|(o, _)| o.clone())
                .collect();
            for r in shove(pusher, &cand, p) {
                if let Some(i) = cur.iter().position(|(n, _)| *n == r.net) {
                    cur[i].1 = r.points;
                    if !touched.contains(&i) {
                        touched.push(i);
                    }
                }
            }
        }
        if touched.is_empty() {
            break;
        }
        // 本波结果锁定，并成为下一波的推挤者
        for &i in &touched {
            locked[i] = true;
        }
        frontier = touched.iter().map(|&i| cur[i].1.clone()).collect();
    }
    cur.into_iter()
        .zip(others)
        .filter(|((_, now), (_, orig))| now != orig)
        .map(|((net, points), _)| Shoved { net, points })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::geom::is_orthogonal_path;

    fn pts(v: &[(f32, f32)]) -> Vec<Point> {
        v.iter().map(|p| Point::new(p.0, p.1)).collect()
    }

    const P: ShoveParams = ShoveParams { clearance: 20.0, grid: 20.0 };

    /// 邻居：两端在 x=0 / x=200 的引脚上，中间水平段在 y=110
    fn neighbor(y: f32) -> (String, Vec<Point>) {
        ("B".into(), pts(&[(0.0, 200.0), (0.0, y), (200.0, y), (200.0, 200.0)]))
    }

    #[test]
    fn parallel_overlapping_neighbor_below_is_pushed_below_by_clearance() {
        let moved = pts(&[(-50.0, 100.0), (250.0, 100.0)]);
        let r = shove(&moved, &[neighbor(110.0)], P);
        assert_eq!(r.len(), 1);
        let b = &r[0].points;
        assert_eq!(b.first(), Some(&Point::new(0.0, 200.0)), "引脚端点不动");
        assert_eq!(b.last(), Some(&Point::new(200.0, 200.0)), "引脚端点不动");
        assert!(is_orthogonal_path(b), "推后仍正交：{b:?}");
        assert!(b.iter().any(|q| (q.y - 120.0).abs() < 1e-3), "中段应推到 y=120（100+20，吸附 20）：{b:?}");
        assert!(b.iter().all(|q| (q.y - 100.0).abs() >= 20.0 - 1e-3 || q.x < -1.0 || q.x > 251.0), "推后与被拖段间距 ≥ clearance：{b:?}");
    }

    #[test]
    fn neighbor_above_is_pushed_up_and_stays_on_its_side() {
        let moved = pts(&[(-50.0, 100.0), (250.0, 100.0)]);
        let r = shove(&moved, &[("B".into(), pts(&[(0.0, 0.0), (0.0, 95.0), (200.0, 95.0), (200.0, 0.0)]))], P);
        assert_eq!(r.len(), 1);
        assert!(r[0].points.iter().any(|q| (q.y - 80.0).abs() < 1e-3), "上方邻居应推到 y=80：{:?}", r[0].points);
    }

    #[test]
    fn far_perpendicular_or_non_overlapping_neighbors_are_untouched() {
        let moved = pts(&[(-50.0, 100.0), (250.0, 100.0)]);
        assert!(shove(&moved, &[neighbor(130.0)], P).is_empty(), "间距 ≥ clearance 不推");
        let right = ("C".into(), pts(&[(400.0, 200.0), (400.0, 105.0), (600.0, 105.0), (600.0, 200.0)]));
        assert!(shove(&moved, &[right], P).is_empty(), "投影不重叠不推");
        let perp = ("D".into(), pts(&[(100.0, 0.0), (100.0, 300.0)]));
        assert!(shove(&moved, &[perp], P).is_empty(), "垂直交叉不推（交给跳线）");
    }

    #[test]
    fn vertical_case_is_symmetric() {
        let moved = pts(&[(100.0, -50.0), (100.0, 250.0)]);
        let other = ("B".into(), pts(&[(200.0, 0.0), (110.0, 0.0), (110.0, 200.0), (200.0, 200.0)]));
        let r = shove(&moved, &[other], P);
        assert_eq!(r.len(), 1);
        assert!(r[0].points.iter().any(|q| (q.x - 120.0).abs() < 1e-3), "竖直邻居应推到 x=120：{:?}", r[0].points);
        assert!(is_orthogonal_path(&r[0].points));
    }

    #[test]
    fn pushing_a_pin_segment_keeps_the_pin_endpoint_and_adds_an_elbow() {
        // 邻居是一条两点直线（首段 = 末段，两端都在引脚上）
        let moved = pts(&[(-50.0, 100.0), (250.0, 100.0)]);
        let other = ("B".into(), pts(&[(0.0, 110.0), (200.0, 110.0)]));
        let r = shove(&moved, &[other], P);
        assert_eq!(r.len(), 1);
        let b = &r[0].points;
        assert_eq!(b.first(), Some(&Point::new(0.0, 110.0)));
        assert_eq!(b.last(), Some(&Point::new(200.0, 110.0)));
        assert!(b.len() >= 4 && is_orthogonal_path(b), "应补肘点并保持正交：{b:?}");
        assert!(b.iter().any(|q| (q.y - 120.0).abs() < 1e-3), "中段推到 y=120：{b:?}");
    }

    #[test]
    fn result_is_deterministic_and_idempotent_from_snapshot() {
        let moved = pts(&[(-50.0, 100.0), (250.0, 100.0)]);
        let others = vec![neighbor(110.0), neighbor(90.0)];
        assert_eq!(shove(&moved, &others, P), shove(&moved, &others, P));
    }

    /// 三层叠放：被拖段 y=100、B 中段 y=110、C 中段 y=130（C 的竖段放在 x=-60/260，避开 B 的竖段）。
    fn stacked() -> Vec<(String, Vec<Point>)> {
        vec![
            ("B".into(), pts(&[(0.0, 200.0), (0.0, 110.0), (200.0, 110.0), (200.0, 200.0)])),
            ("C".into(), pts(&[(-60.0, 200.0), (-60.0, 130.0), (260.0, 130.0), (260.0, 200.0)])),
        ]
    }

    fn mid_y(r: &[Shoved], net: &str) -> Option<f32> {
        r.iter().find(|s| s.net == net).map(|s| s.points[1].y)
    }

    #[test]
    fn cascade_pushes_the_neighbor_of_the_neighbor() {
        let moved = pts(&[(-50.0, 100.0), (250.0, 100.0)]);
        // 单遍：C 与被拖段相距 30 ≥ clearance，不动
        let single = shove(&moved, &stacked(), P);
        assert_eq!(single.len(), 1, "单遍只推 B：{single:?}");
        // 级联：B 推到 120 后与 C 相距 10，C 被继续推到 140
        let r = shove_cascade(&moved, &stacked(), P, 4);
        assert_eq!(mid_y(&r, "B"), Some(120.0), "{r:?}");
        assert_eq!(mid_y(&r, "C"), Some(140.0), "{r:?}");
        let c = &r.iter().find(|s| s.net == "C").unwrap().points;
        assert_eq!((c.first(), c.last()), (Some(&Point::new(-60.0, 200.0)), Some(&Point::new(260.0, 200.0))), "C 引脚端点不动");
        assert!(r.iter().all(|s| is_orthogonal_path(&s.points)), "级联结果仍正交：{r:?}");
    }

    #[test]
    fn cascade_depth_one_equals_single_pass() {
        let moved = pts(&[(-50.0, 100.0), (250.0, 100.0)]);
        assert_eq!(shove_cascade(&moved, &stacked(), P, 1), shove(&moved, &stacked(), P));
        assert_eq!(shove_cascade(&moved, &stacked(), P, 0), shove(&moved, &stacked(), P), "depth 0 按 1 处理");
    }

    #[test]
    fn cascade_terminates_on_dense_stack_without_pushing_back() {
        // 10 条紧挨的平行网（间距 5，交错的竖段 x 避免竖段互推），被拖段压在最上面
        let moved = pts(&[(-50.0, 100.0), (250.0, 100.0)]);
        let others: Vec<(String, Vec<Point>)> = (0..10)
            .map(|k| {
                let y = 105.0 + 5.0 * k as f32;
                let x0 = -40.0 * (k as f32 + 1.0) - 100.0;
                let x1 = 300.0 + 40.0 * k as f32;
                (format!("N{k}"), pts(&[(x0, 400.0), (x0, y), (x1, y), (x1, 400.0)]))
            })
            .collect();
        let r = shove_cascade(&moved, &others, P, 64);
        assert!(!r.is_empty());
        for s in &r {
            let orig = &others.iter().find(|o| o.0 == s.net).unwrap().1;
            assert!(s.points[1].y > orig[1].y, "{} 应只向下推（锁定后不回推）：{:?}", s.net, s.points);
            assert_eq!((s.points.first(), s.points.last()), (orig.first(), orig.last()), "引脚端点不动");
            assert!(is_orthogonal_path(&s.points));
        }
    }

    #[test]
    fn cascade_is_deterministic() {
        let moved = pts(&[(-50.0, 100.0), (250.0, 100.0)]);
        assert_eq!(shove_cascade(&moved, &stacked(), P, 4), shove_cascade(&moved, &stacked(), P, 4));
    }
}
