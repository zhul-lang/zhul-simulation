//! 多端网拓扑（P1-4）：主干-分支（trunk + branches）梳状 Steiner 近似。
//!
//! 背景：原先 ≥3 引脚的网按 `refs.windows(2)` 逐对串联，引脚顺序一变走线就乱，且手动走线只作用于首对引脚。
//! 本模块给出与 UI/渲染解耦的纯几何布局：
//! * 一条**主干**：水平（y = 常数）或竖直（x = 常数），覆盖所有引脚在主干轴上的投影范围；
//! * 每个不在主干上的引脚一条**分支**：从引脚垂直走到主干（单段，天然正交）；
//! * **T 形连接点**：分支落在主干内部（非主干端点）的位置，渲染为实心连接点（EDA 约定）。
//!
//! 主干方向与坐标由 [`auto_trunk`] 按引脚分布自动选（长轴方向、另一轴取中位数并吸附网格），
//! 也可以由调用方存储后传入（用户拖动主干只改 `coord`）。

use super::geom::Point;

/// 主干方向。
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum TrunkAxis {
    /// 水平主干：`coord` 是主干的 y
    Horizontal,
    /// 竖直主干：`coord` 是主干的 x
    Vertical,
}

/// 主干定义（可持久化）：方向 + 垂直于主干方向的坐标。
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Trunk {
    pub axis: TrunkAxis,
    pub coord: f32,
}

/// 主干-分支布局结果。
#[derive(Debug, Clone, PartialEq)]
pub struct TrunkLayout {
    /// 主干折线（两点；所有引脚投影重合时退化为空）
    pub trunk: Vec<Point>,
    /// 每条分支（两点：引脚 → 主干上的接点），顺序与输入引脚一致，已在主干上的引脚不产生分支
    pub branches: Vec<Vec<Point>>,
    /// T 形连接点（分支接在主干内部的位置，去重、按坐标排序）
    pub junctions: Vec<Point>,
}

/// 判等容差（世界坐标）。
const EPS: f32 = 0.01;

/// 中位数（偶数个取下中位数，保证确定性且落在某个真实引脚坐标上）。
fn median(mut v: Vec<f32>) -> f32 {
    v.sort_by(f32::total_cmp);
    v[(v.len() - 1) / 2]
}

/// 按引脚分布自动选主干：
/// * x 跨度 ≥ y 跨度 → 水平主干，y = 引脚 y 中位数（吸附网格）；否则竖直主干，x = 引脚 x 中位数；
/// * 中位数使分支总长（∑|y_i − c|）最小，是一维 Steiner 问题的最优解；
/// * `pins` 为空时返回 y=0 的水平主干（调用方应保证 ≥2 个引脚）。
pub fn auto_trunk(pins: &[Point], grid: f32) -> Trunk {
    if pins.is_empty() {
        return Trunk { axis: TrunkAxis::Horizontal, coord: 0.0 };
    }
    let span = |f: fn(&Point) -> f32| {
        let (lo, hi) = pins.iter().map(f).fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), v| (a.min(v), b.max(v)));
        hi - lo
    };
    let snap = |v: f32| if grid > 0.0 { (v / grid).round() * grid } else { v };
    if span(|p| p.x) >= span(|p| p.y) {
        Trunk { axis: TrunkAxis::Horizontal, coord: snap(median(pins.iter().map(|p| p.y).collect())) }
    } else {
        Trunk { axis: TrunkAxis::Vertical, coord: snap(median(pins.iter().map(|p| p.x).collect())) }
    }
}

/// 按给定主干生成布局。
///
/// 水平主干（竖直对称）：
/// * 主干从 `min(x_i)` 到 `max(x_i)`，y = `coord`；
/// * 引脚 y ≠ coord → 分支 `[(x_i, y_i), (x_i, coord)]`；
/// * 分支接点 x 严格位于主干两端之间 → T 形连接点（落在端点的是 L 形拐角，不画点）；
///   多个引脚共用同一接点（上下各一条分支）时也只记一个连接点。
pub fn trunk_branch(pins: &[Point], trunk: Trunk) -> TrunkLayout {
    let horizontal = trunk.axis == TrunkAxis::Horizontal;
    // along = 沿主干方向的坐标；across = 垂直主干方向的坐标
    let along = |p: &Point| if horizontal { p.x } else { p.y };
    let across = |p: &Point| if horizontal { p.y } else { p.x };
    let mk = |a: f32, c: f32| if horizontal { Point::new(a, c) } else { Point::new(c, a) };
    let c = trunk.coord;
    if pins.is_empty() {
        return TrunkLayout { trunk: Vec::new(), branches: Vec::new(), junctions: Vec::new() };
    }
    let lo = pins.iter().map(along).fold(f32::INFINITY, f32::min);
    let hi = pins.iter().map(along).fold(f32::NEG_INFINITY, f32::max);
    let trunk_pts = if hi - lo > EPS { vec![mk(lo, c), mk(hi, c)] } else { Vec::new() };
    let mut branches = Vec::new();
    let mut junctions: Vec<Point> = Vec::new();
    // 主干内部的接点：计数 ≥1 条分支即为 T 形连接（主干本身贡献 2 度）
    for p in pins {
        let on_trunk = (across(p) - c).abs() < EPS;
        let a = along(p);
        if !on_trunk {
            branches.push(vec![*p, mk(a, c)]);
        }
        let interior = a > lo + EPS && a < hi - EPS;
        // 分支接在主干内部 → T 形；引脚本身位于主干内部（无分支）不是 T（只是引脚端点贴线）
        if !on_trunk && interior {
            let j = mk(a, c);
            if !junctions.iter().any(|q| q.approx(j, EPS)) {
                junctions.push(j);
            }
        }
    }
    // 主干两端若同时接了两条以上分支（上下各一）也是三度连接 → 连接点
    for end in [lo, hi] {
        let deg = pins.iter().filter(|p| (across(p) - c).abs() >= EPS && (along(p) - end).abs() < EPS).count();
        let has_trunk = !trunk_pts.is_empty();
        if has_trunk && deg >= 2 {
            let j = mk(end, c);
            if !junctions.iter().any(|q| q.approx(j, EPS)) {
                junctions.push(j);
            }
        }
    }
    junctions.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    TrunkLayout { trunk: trunk_pts, branches, junctions }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::geom::is_orthogonal_path;

    fn pts(v: &[(f32, f32)]) -> Vec<Point> {
        v.iter().map(|p| Point::new(p.0, p.1)).collect()
    }

    /// 所有折线（主干 + 分支）。
    fn all_paths(l: &TrunkLayout) -> Vec<Vec<Point>> {
        let mut v = vec![l.trunk.clone()];
        v.extend(l.branches.iter().cloned());
        v.into_iter().filter(|p| p.len() >= 2).collect()
    }

    /// 点是否落在某条折线上（端点或段内）。
    fn on_path(p: Point, path: &[Point]) -> bool {
        path.windows(2).any(|w| {
            let (x0, x1) = (w[0].x.min(w[1].x), w[0].x.max(w[1].x));
            let (y0, y1) = (w[0].y.min(w[1].y), w[0].y.max(w[1].y));
            p.x >= x0 - EPS && p.x <= x1 + EPS && p.y >= y0 - EPS && p.y <= y1 + EPS
        })
    }

    #[test]
    fn auto_trunk_picks_long_axis_and_median() {
        // 横向铺开的 3 个引脚 → 水平主干，y 取中位数 100
        let p = pts(&[(0.0, 40.0), (200.0, 100.0), (400.0, 160.0)]);
        assert_eq!(auto_trunk(&p, 20.0), Trunk { axis: TrunkAxis::Horizontal, coord: 100.0 });
        // 纵向铺开 → 竖直主干，x 取中位数并吸附网格（30 → 40）
        let p = pts(&[(0.0, 0.0), (30.0, 200.0), (60.0, 400.0)]);
        assert_eq!(auto_trunk(&p, 20.0), Trunk { axis: TrunkAxis::Vertical, coord: 40.0 });
    }

    #[test]
    fn comb_layout_connects_every_pin_orthogonally() {
        let p = pts(&[(0.0, 40.0), (200.0, 160.0), (400.0, 40.0), (300.0, 100.0)]);
        let t = auto_trunk(&p, 20.0);
        let l = trunk_branch(&p, t);
        assert_eq!(l.trunk.len(), 2, "{l:?}");
        for path in all_paths(&l) {
            assert!(is_orthogonal_path(&path), "{path:?}");
        }
        // 每个引脚都是某条折线的端点；每条分支的另一端都落在主干上
        for q in &p {
            assert!(all_paths(&l).iter().any(|path| path.first() == Some(q) || on_path(*q, path)), "引脚 {q:?} 未连接");
        }
        for b in &l.branches {
            assert!(on_path(*b.last().unwrap(), &l.trunk), "分支 {b:?} 未接到主干");
        }
    }

    #[test]
    fn junctions_only_at_interior_tees() {
        // 水平主干 y=100，从 x=0 到 x=400；x=200 的分支接在内部 → 1 个 T 形连接点；两端是 L 形拐角
        let p = pts(&[(0.0, 40.0), (200.0, 160.0), (400.0, 40.0)]);
        let l = trunk_branch(&p, Trunk { axis: TrunkAxis::Horizontal, coord: 100.0 });
        assert_eq!(l.junctions, vec![Point::new(200.0, 100.0)]);
        // 引脚本身就在主干上：不产生分支
        let p = pts(&[(0.0, 100.0), (200.0, 160.0), (400.0, 100.0)]);
        let l = trunk_branch(&p, Trunk { axis: TrunkAxis::Horizontal, coord: 100.0 });
        assert_eq!(l.branches.len(), 1);
        assert_eq!(l.junctions, vec![Point::new(200.0, 100.0)]);
    }

    #[test]
    fn trunk_end_shared_by_two_branches_is_a_junction() {
        // x=0 上下各一个引脚，共用主干左端 → 三度连接，要画点
        let p = pts(&[(0.0, 40.0), (0.0, 160.0), (400.0, 100.0)]);
        let l = trunk_branch(&p, Trunk { axis: TrunkAxis::Horizontal, coord: 100.0 });
        assert_eq!(l.junctions, vec![Point::new(0.0, 100.0)]);
    }

    #[test]
    fn comb_is_not_longer_than_pairwise_chain() {
        // 梳状 Steiner 近似总长不应超过逐对 L 形串联（每对曼哈顿距离之和）
        let p = pts(&[(0.0, 40.0), (400.0, 40.0), (200.0, 160.0), (300.0, 100.0)]);
        let l = trunk_branch(&p, auto_trunk(&p, 20.0));
        let len = |v: &[Point]| v.windows(2).map(|w| (w[0].x - w[1].x).abs() + (w[0].y - w[1].y).abs()).sum::<f32>();
        let comb: f32 = all_paths(&l).iter().map(|v| len(v)).sum();
        let chain: f32 = p.windows(2).map(|w| (w[0].x - w[1].x).abs() + (w[0].y - w[1].y).abs()).sum();
        assert!(comb <= chain + EPS, "梳状 {comb} 应 ≤ 串联 {chain}");
    }

    #[test]
    fn vertical_trunk_is_symmetric_and_deterministic() {
        let p = pts(&[(40.0, 0.0), (160.0, 200.0), (40.0, 400.0)]);
        let t = auto_trunk(&p, 20.0);
        assert_eq!(t.axis, TrunkAxis::Vertical);
        let l = trunk_branch(&p, t);
        assert_eq!(l, trunk_branch(&p, t), "确定性");
        assert_eq!(l.junctions, vec![Point::new(40.0, 200.0)], "{l:?}");
        assert_eq!(l.branches.len(), 1);
    }
}
