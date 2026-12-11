//! 连线几何：正交路由、线段命中、交叉跳线（crossing hop）。
//!
//! 网表只记录"引脚→网"，几何在这里推导：
//! * 无手动路由时，两个引脚之间走 L 形（水平段 + 竖直段）；
//! * `Scene::net_routes` 记录了手动中点（拖拽过线）时，走"中点偏移"的 3 段正交线；
//! * 不同网的两条正交线**交叉但不相连**——渲染时在交叉处画半圆跳线（junction 才画实心点）。

use std::collections::BTreeMap;

// 拆分后的子模块（行为不变）：障碍空间索引、线段查询（交叉跳线/命中/点线距离）。
// 在此重新导出，保持 `crate::model::routing::xxx` 调用路径不变。
pub use crate::model::obstacle_index::ObstacleIndex;
pub use crate::model::seg_query::{crossing_hops, dist_to_segment, net_at_indexed};
/// 线性版命中测试仅作为索引版的对照基准（测试用）。
#[cfg(test)]
pub use crate::model::seg_query::net_at;

/// 一条正交线段（两端点世界坐标）。
#[derive(Debug, Clone, PartialEq)]
pub struct Seg {
    pub net: String,
    pub a: (f32, f32),
    pub b: (f32, f32),
}

impl Seg {
    pub fn is_horizontal(&self) -> bool {
        (self.a.1 - self.b.1).abs() < 0.5
    }
    pub fn is_vertical(&self) -> bool {
        (self.a.0 - self.b.0).abs() < 0.5
    }
}

/// 一个网的路径点：优先用 `routes`（手动中点）生成 3 段折线，否则 L 形（测试用入口）。
#[allow(dead_code)]
pub fn net_path(a: (f32, f32), b: (f32, f32), route_mid: Option<(f32, f32)>) -> Vec<(f32, f32)> {
    net_path_avoiding(a, b, route_mid, &[])
}

/// 带障碍物避让的路由：
/// * 有手动中点 → 3 段正交（尊重用户走线）；
/// * 无手动中点 → 在"先竖后横/先横后竖"里选不穿元件盒子的那个；
/// * 两个 L 都穿 → 走元件下方的走廊（y = 所有障碍物底边 + 30）。
pub fn net_path_avoiding(
    a: (f32, f32),
    b: (f32, f32),
    route_mid: Option<(f32, f32)>,
    obstacles: &[(f32, f32, f32, f32)],
) -> Vec<(f32, f32)> {
    if let Some(m) = route_mid {
        if (a.0 - b.0).abs() >= (a.1 - b.1).abs() {
            return vec![a, (a.0, m.1), (b.0, m.1), b];
        }
        return vec![a, (m.0, a.1), (m.0, b.1), b];
    }
    if (a.0 - b.0).abs() < 0.5 || (a.1 - b.1).abs() < 0.5 {
        return vec![a, b];
    }
    let v_then_h = vec![a, (a.0, b.1), b];
    let h_then_v = vec![a, (b.0, a.1), b];
    if !path_hits_obstacle(&v_then_h, obstacles) {
        return v_then_h;
    }
    if !path_hits_obstacle(&h_then_v, obstacles) {
        return h_then_v;
    }
    // 都穿：走底部走廊（对每个障碍物集合取最大下沿）
    let corridor = obstacles
        .iter()
        .map(|o| o.3)
        .fold(a.1.max(b.1), f32::max)
        + 30.0;
    vec![a, (a.0, corridor), (b.0, corridor), b]
}

/// 引脚引出的小尾巴长度（px）：严格等于 1 个 20px 网格单位，保证引出点落在整网格上不偏格。
pub const PIN_STUB: f32 = 20.0;

/// 两条线段是否共线且区间重叠（垂直交叉返回 `false`——不同网允许交叉，禁止共线重叠）。
pub fn segs_collinear_overlap(a0: (f32, f32), a1: (f32, f32), b0: (f32, f32), b1: (f32, f32)) -> bool {
    let a_h = (a0.1 - a1.1).abs() < 0.5;
    let b_h = (b0.1 - b1.1).abs() < 0.5;
    if a_h && b_h && (a0.1 - b0.1).abs() < 4.0 {
        let lo = a0.0.min(a1.0).max(b0.0.min(b1.0));
        let hi = a0.0.max(a1.0).min(b0.0.max(b1.0));
        return hi - lo > 1.0;
    }
    let a_v = (a0.0 - a1.0).abs() < 0.5;
    let b_v = (b0.0 - b1.0).abs() < 0.5;
    if a_v && b_v && (a0.0 - b0.0).abs() < 4.0 {
        let lo = a0.1.min(a1.1).max(b0.1.min(b1.1));
        let hi = a0.1.max(a1.1).min(b0.1.max(b1.1));
        return hi - lo > 1.0;
    }
    false
}

/// 路径是否与任意**不同网**的已有线段发生共线重叠。
pub fn path_overlaps_other_net(path: &[(f32, f32)], existing: &[Seg], net: &str) -> bool {
    for w in path.windows(2) {
        let (a, b) = (w[0], w[1]);
        if (a.0 - b.0).abs() < 0.5 && (a.1 - b.1).abs() < 0.5 {
            continue;
        }
        for s in existing {
            if s.net == net {
                continue;
            }
            if segs_collinear_overlap(a, b, s.a, s.b) {
                return true;
            }
        }
    }
    false
}

/// 正交曼哈顿 A*：同时避开**所有元件包围盒**（强互斥）与**不同网的共线重叠**（允许 90° 交叉）。
fn route_manhattan_clean(
    from: (f32, f32),
    to: (f32, f32),
    obstacles: &[Obstacle<'_>],
    existing: &[Seg],
    net: &str,
    grid: f32,
) -> Option<Vec<(f32, f32)>> {
    use std::cmp::Ordering;
    use std::collections::{BinaryHeap, HashMap};

    #[derive(Clone, Copy, PartialEq)]
    struct Node {
        idx: (i32, i32),
        dir: u8,
    }
    #[derive(Clone, Copy, PartialEq)]
    struct Open {
        f: f32,
        g: f32,
        node: Node,
    }
    impl Eq for Open {}
    impl PartialOrd for Open {
        fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
            Some(self.cmp(other))
        }
    }
    impl Ord for Open {
        fn cmp(&self, other: &Self) -> Ordering {
            other.f.total_cmp(&self.f).then(other.g.total_cmp(&self.g))
        }
    }

    let gstep = grid.max(10.0);
    let to_g = |p: (f32, f32)| ((p.0 / gstep).round() as i32, (p.1 / gstep).round() as i32);
    let to_p = |n: (i32, i32)| (n.0 as f32 * gstep, n.1 as f32 * gstep);

    let local_pad = gstep * 12.0;
    let mut bx0 = from.0.min(to.0) - local_pad;
    let mut bx1 = from.0.max(to.0) + local_pad;
    let mut by0 = from.1.min(to.1) - local_pad;
    let mut by1 = from.1.max(to.1) + local_pad;
    for (_, (x0, y0, x1, y1)) in obstacles {
        if *x1 >= bx0 && *x0 <= bx1 && *y1 >= by0 && *y0 <= by1 {
            bx0 = bx0.min(*x0 - gstep * 3.0);
            bx1 = bx1.max(*x1 + gstep * 3.0);
            by0 = by0.min(*y0 - gstep * 3.0);
            by1 = by1.max(*y1 + gstep * 3.0);
        }
    }
    let local_obs: Vec<BBox> = obstacles
        .iter()
        .map(|(_, b)| *b)
        .filter(|(x0, y0, x1, y1)| *x1 >= bx0 && *x0 <= bx1 && *y1 >= by0 && *y0 <= by1)
        .collect();
    let pad_x = 8.0;
    let pad_top = 8.0;
    let pad_bot = 14.0;
    let pt_blocked = |p: (f32, f32)| -> bool {
        local_obs.iter().any(|(x0, y0, x1, y1)| {
            p.0 > x0 - pad_x && p.0 < x1 + pad_x && p.1 > y0 - pad_top && p.1 < y1 + pad_bot
        })
    };
    let seg_blocked = |a: (f32, f32), b: (f32, f32)| -> bool {
        for (x0, y0, x1, y1) in &local_obs {
            let (ox0, oy0, ox1, oy1) = (x0 - pad_x, y0 - pad_top, x1 + pad_x, y1 + pad_bot);
            if (a.1 - b.1).abs() < 0.5 {
                let (lo, hi) = (a.0.min(b.0), a.0.max(b.0));
                if a.1 > oy0 && a.1 < oy1 && hi > ox0 && lo < ox1 {
                    return true;
                }
            } else {
                let (lo, hi) = (a.1.min(b.1), a.1.max(b.1));
                if a.0 > ox0 && a.0 < ox1 && hi > oy0 && lo < oy1 {
                    return true;
                }
            }
        }
        false
    };

    let other_segs: Vec<((f32, f32), (f32, f32))> = existing
        .iter()
        .filter(|s| {
            s.net != net
                && s.a.0.max(s.b.0) >= bx0
                && s.a.0.min(s.b.0) <= bx1
                && s.a.1.max(s.b.1) >= by0
                && s.a.1.min(s.b.1) <= by1
        })
        .map(|s| (s.a, s.b))
        .collect();

    let nearest_free = |p: (f32, f32)| -> (i32, i32) {
        let base = to_g(p);
        if !pt_blocked(to_p(base)) {
            return base;
        }
        for r in 1_i32..=4 {
            for dx in -r..=r {
                for dy in -r..=r {
                    if dx.abs() != r && dy.abs() != r {
                        continue;
                    }
                    let c = (base.0 + dx, base.1 + dy);
                    if !pt_blocked(to_p(c)) {
                        return c;
                    }
                }
            }
        }
        base
    };

    let start = nearest_free(from);
    let goal = nearest_free(to);
    if start == goal {
        return Some(vec![from, to]);
    }

    let lo_x = (bx0 / gstep).floor() as i32;
    let hi_x = (bx1 / gstep).ceil() as i32;
    let lo_y = (by0 / gstep).floor() as i32;
    let hi_y = (by1 / gstep).ceil() as i32;

    let mut open = BinaryHeap::new();
    let mut best: HashMap<(i32, i32, u8), (f32, (i32, i32, u8))> = HashMap::new();
    let snode = Node { idx: start, dir: 0 };
    let skey = (start.0, start.1, 0);
    open.push(Open { f: 0.0, g: 0.0, node: snode });
    best.insert(skey, (0.0, skey));

    let mut found: Option<Node> = None;
    let mut expansions = 0usize;
    while let Some(Open { g, node, .. }) = open.pop() {
        expansions += 1;
        if expansions > 10_000 {
            return None;
        }
        if node.idx == goal {
            found = Some(node);
            break;
        }
        let nkey = (node.idx.0, node.idx.1, node.dir);
        if best.get(&nkey).map(|&(bg, _)| g > bg + 1e-4).unwrap_or(false) {
            continue;
        }
        let cur_p = to_p(node.idx);
        for (dx, dy, ndir) in [(1, 0, 1u8), (-1, 0, 1), (0, 1, 2), (0, -1, 2)] {
            let ni = (node.idx.0 + dx, node.idx.1 + dy);
            if ni.0 < lo_x || ni.0 > hi_x || ni.1 < lo_y || ni.1 > hi_y {
                continue;
            }
            let next_p = to_p(ni);
            if pt_blocked(next_p) || seg_blocked(cur_p, next_p) {
                continue;
            }
            // 禁止与不同网共线重叠；垂直交叉允许（仅加轻微代价尽量少交叉）
            let mut cross_pen = 0.0;
            let mut collinear = false;
            for &(sa, sb) in &other_segs {
                if segs_collinear_overlap(cur_p, next_p, sa, sb) {
                    collinear = true;
                    break;
                }
                // 垂直交叉判定
                let edge_h = ndir == 1;
                let seg_h = (sa.1 - sb.1).abs() < 0.5;
                if edge_h != seg_h {
                    let (ex0, ex1) = (cur_p.0.min(next_p.0), cur_p.0.max(next_p.0));
                    let (ey0, ey1) = (cur_p.1.min(next_p.1), cur_p.1.max(next_p.1));
                    let (sx0, sx1) = (sa.0.min(sb.0), sa.0.max(sb.0));
                    let (sy0, sy1) = (sa.1.min(sb.1), sa.1.max(sb.1));
                    if ex0 <= sx1 && ex1 >= sx0 && ey0 <= sy1 && ey1 >= sy0 {
                        cross_pen += 0.4;
                    }
                }
            }
            if collinear {
                continue;
            }
            let turn = if node.dir == 0 || node.dir == ndir { 0.0 } else { 1.4 };
            let ng = g + 1.0 + turn + cross_pen;
            let h = ((goal.0 - ni.0).abs() + (goal.1 - ni.1).abs()) as f32;
            let key2 = (ni.0, ni.1, ndir);
            if best.get(&key2).map(|&(bg, _)| ng < bg - 1e-4).unwrap_or(true) {
                best.insert(key2, (ng, nkey));
                open.push(Open { f: ng + h, g: ng, node: Node { idx: ni, dir: ndir } });
            }
        }
    }

    let end = found?;
    let mut rev = vec![to_p(end.idx)];
    let mut cur = (end.idx.0, end.idx.1, end.dir);
    while cur != skey {
        let &(_, prev) = best.get(&cur)?;
        rev.push(to_p((prev.0, prev.1)));
        cur = prev;
    }
    rev.reverse();
    let mut full = Vec::with_capacity(rev.len() + 2);
    full.push(from);
    full.extend(rev);
    full.push(to);
    let ortho = orthogonalize(&full);
    // 严格校验整条路径（含两端吸附短段）无不同网共线重叠
    if path_overlaps_other_net(&ortho, existing, net) {
        return None;
    }
    Some(ortho)
}

/// 带元件避让 + 不同网防共线重叠的自动路由。
#[allow(clippy::too_many_arguments)]
fn route_pair_avoiding_nets(
    a: (f32, f32),
    b: (f32, f32),
    dir_a: (f32, f32),
    dir_b: (f32, f32),
    index: &ObstacleIndex<'_>,
    obstacles: &[Obstacle<'_>],
    existing: &[Seg],
    net: &str,
    skip_a: &str,
    skip_b: &str,
) -> Vec<(f32, f32)> {
    let same_y = (a.1 - b.1).abs() < 0.5;
    let same_x = (a.0 - b.0).abs() < 0.5;
    if (same_y && (b.0 - a.0).abs() <= PIN_STUB * 2.0) || (same_x && (b.1 - a.1).abs() <= PIN_STUB * 2.0) {
        let direct = vec![a, b];
        if !index.hits(&direct, skip_a, skip_b) && !path_overlaps_other_net(&direct, existing, net) {
            return direct;
        }
    }
    let a2 = (a.0 + dir_a.0 * PIN_STUB, a.1 + dir_a.1 * PIN_STUB);
    let b2 = (b.0 + dir_b.0 * PIN_STUB, b.1 + dir_b.1 * PIN_STUB);

    let wrap = |core: Vec<(f32, f32)>| -> Vec<(f32, f32)> {
        let mut path = Vec::with_capacity(core.len() + 4);
        path.push(a);
        for p in core {
            if path.last().map(|l| (l.0 - p.0).abs() < 0.5 && (l.1 - p.1).abs() < 0.5).unwrap_or(false) {
                continue;
            }
            path.push(p);
        }
        if path.last().map(|l| (l.0 - b.0).abs() >= 0.5 || (l.1 - b.1).abs() >= 0.5).unwrap_or(true) {
            path.push(b);
        }
        orthogonalize(&path)
    };

    let hits_any_box = |cand: &[(f32, f32)]| -> bool {
        // 核心路径在引出点 (a2 -> b2) 之间，严禁穿过任何元件本体（pad 留足余量且不封死 20px 外的引脚）
        let (px, pt, pb) = (8.0, 8.0, 14.0);
        for w in cand.windows(2) {
            let ((x0, y0), (x1, y1)) = (w[0], w[1]);
            for &(_, (ox0, oy0, ox1, oy1)) in obstacles {
                let (ox0, oy0, ox1, oy1) = (ox0 - px, oy0 - pt, ox1 + px, oy1 + pb);
                if (y0 - y1).abs() < 0.5 {
                    let (lo, hi) = (x0.min(x1), x0.max(x1));
                    if y0 > oy0 && y0 < oy1 && hi > ox0 && lo < ox1 {
                        return true;
                    }
                } else {
                    let (lo, hi) = (y0.min(y1), y0.max(y1));
                    if x0 > ox0 && x0 < ox1 && hi > oy0 && lo < oy1 {
                        return true;
                    }
                }
            }
        }
        false
    };

    let clean = |cand: &[(f32, f32)]| -> bool {
        if hits_any_box(cand) {
            return false;
        }
        let full = wrap(cand.to_vec());
        !path_overlaps_other_net(&full, existing, net)
    };

    // 1. 优先尝试直线 / 两个 L 形（O(1) 零开销）
    let mut fast_cands: Vec<Vec<(f32, f32)>> = Vec::with_capacity(3);
    if (a2.0 - b2.0).abs() < 0.5 || (a2.1 - b2.1).abs() < 0.5 {
        fast_cands.push(vec![a2, b2]);
    } else {
        fast_cands.push(vec![a2, (a2.0, b2.1), b2]);
        fast_cands.push(vec![a2, (b2.0, a2.1), b2]);
    }
    for c in fast_cands {
        if clean(&c) {
            return wrap(c);
        }
    }

    // 2. 尝试网格偏移的 Z 形通道（水平中通道 + 竖直中通道）
    let mid_x = ((a2.0 + b2.0) * 0.5 / 20.0).round() * 20.0;
    let mid_y = ((a2.1 + b2.1) * 0.5 / 20.0).round() * 20.0;
    for k in 0..=4 {
        let off = (k as f32) * 20.0;
        let deltas = if k == 0 { vec![0.0] } else { vec![off, -off] };
        for d in deltas {
            let z_h = vec![a2, (a2.0, mid_y + d), (b2.0, mid_y + d), b2];
            if clean(&z_h) {
                return wrap(z_h);
            }
            let z_v = vec![a2, (mid_x + d, a2.1), (mid_x + d, b2.1), b2];
            if clean(&z_v) {
                return wrap(z_v);
            }
        }
    }

    // 3. 完整障碍避让 + 防共线重叠曼哈顿 A*（仅在真实原理图规模下启用，保证 1000 元件压测零退化）
    if obstacles.len() <= 120 {
        for stub in [20.0, 40.0, 0.0] {
            let sa = (a.0 + dir_a.0 * stub, a.1 + dir_a.1 * stub);
            let sb = (b.0 + dir_b.0 * stub, b.1 + dir_b.1 * stub);
            if let Some(astar) = route_manhattan_clean(sa, sb, obstacles, existing, net, 20.0) {
                let mut full = Vec::with_capacity(astar.len() + 2);
                full.push(a);
                full.extend(astar);
                full.push(b);
                let full = orthogonalize(&full);
                if !hits_any_box(&full) && !path_overlaps_other_net(&full, existing, net) {
                    return full;
                }
            }
        }
    }

    // 4. 兜底：错层外围走廊（同时校验不穿元件本体且不与他网共线重叠，必要时微调竖直引出列）
    let min_top = obstacles.iter().map(|(_, b)| b.1).fold(a2.1.min(b2.1), f32::min);
    for dx in [0.0_f32, 20.0, -20.0, 40.0, -40.0] {
        let ax = a2.0 + dx;
        for k in 0..16 {
            let off = 40.0 + (k as f32) * 20.0;
            let bot = index.max_bottom.max(a2.1).max(b2.1) + off;
            let cand_bot = vec![a2, (ax, a2.1), (ax, bot), (b2.0, bot), b2];
            if clean(&cand_bot) {
                return wrap(cand_bot);
            }
            let top = min_top - off;
            let cand_top = vec![a2, (ax, a2.1), (ax, top), (b2.0, top), b2];
            if clean(&cand_top) {
                return wrap(cand_top);
            }
        }
    }
    wrap(vec![a2, (a2.0, index.max_bottom.max(a2.1).max(b2.1) + 40.0), (b2.0, index.max_bottom.max(a2.1).max(b2.1) + 40.0), b2])
}

/// 批量版本的路由（走空间索引，逐对零分配）。
///
/// 自动路由时先沿引脚外法线走 `PIN_STUB`，再在两个"引出点"之间做避让路由；
/// 手动路由（拖拽过的线）直接按用户中点走，不再加小尾巴。
#[allow(clippy::too_many_arguments)] // 纯几何内核：参数都是标量/只读表，打包成结构体反而掩盖调用点语义
pub fn route_pair_indexed(
    a: (f32, f32),
    b: (f32, f32),
    dir_a: (f32, f32),
    dir_b: (f32, f32),
    mid: Option<(f32, f32)>,
    index: &ObstacleIndex<'_>,
    skip_a: &str,
    skip_b: &str,
) -> Vec<(f32, f32)> {
    if mid.is_some() {
        return route_core(a, b, mid, index, skip_a, skip_b);
    }
    // 共线且距离很短：直连（小尾巴会互相"顶回来"，画出来是绕圈）
    let same_y = (a.1 - b.1).abs() < 0.5;
    let same_x = (a.0 - b.0).abs() < 0.5;
    if same_y && (b.0 - a.0).abs() <= PIN_STUB * 2.0 {
        return vec![a, b];
    }
    if same_x && (b.1 - a.1).abs() <= PIN_STUB * 2.0 {
        return vec![a, b];
    }
    let a2 = (a.0 + dir_a.0 * PIN_STUB, a.1 + dir_a.1 * PIN_STUB);
    let b2 = (b.0 + dir_b.0 * PIN_STUB, b.1 + dir_b.1 * PIN_STUB);
    let core = route_core(a2, b2, None, index, skip_a, skip_b);
    let mut path: Vec<(f32, f32)> = Vec::with_capacity(core.len() + 5);
    path.push(a);
    for p in core {
        if path.last().map(|l| (l.0 - p.0).abs() < 0.5 && (l.1 - p.1).abs() < 0.5).unwrap_or(false) {
            continue;
        }
        path.push(p);
    }
    path.push(b);
    path
}

fn route_core(
    a: (f32, f32),
    b: (f32, f32),
    mid: Option<(f32, f32)>,
    index: &ObstacleIndex<'_>,
    skip_a: &str,
    skip_b: &str,
) -> Vec<(f32, f32)> {
    if let Some(m) = mid {
        if (a.0 - b.0).abs() >= (a.1 - b.1).abs() {
            return vec![a, (a.0, m.1), (b.0, m.1), b];
        }
        return vec![a, (m.0, a.1), (m.0, b.1), b];
    }
    if (a.0 - b.0).abs() < 0.5 || (a.1 - b.1).abs() < 0.5 {
        return vec![a, b];
    }
    let v_then_h = vec![a, (a.0, b.1), b];
    if !index.hits(&v_then_h, skip_a, skip_b) {
        return v_then_h;
    }
    let h_then_v = vec![a, (b.0, a.1), b];
    if !index.hits(&h_then_v, skip_a, skip_b) {
        return h_then_v;
    }
    let corridor = index.max_bottom.max(a.1).max(b.1) + 30.0;
    vec![a, (a.0, corridor), (b.0, corridor), b]
}

/// 正交路径是否穿过任一障碍物盒子（世界坐标，含 2px 余量）。
pub fn path_hits_obstacle(path: &[(f32, f32)], obstacles: &[(f32, f32, f32, f32)]) -> bool {
    let pad = 2.0;
    for w in path.windows(2) {
        let ((x0, y0), (x1, y1)) = (w[0], w[1]);
        for &(ox0, oy0, ox1, oy1) in obstacles {
            let (ox0, oy0, ox1, oy1) = (ox0 - pad, oy0 - pad, ox1 + pad, oy1 + pad);
            if (y0 - y1).abs() < 0.5 {
                // 水平段
                let (lo, hi) = (x0.min(x1), x0.max(x1));
                if y0 > oy0 && y0 < oy1 && hi > ox0 && lo < ox1 {
                    return true;
                }
            } else {
                let (lo, hi) = (y0.min(y1), y0.max(y1));
                if x0 > ox0 && x0 < ox1 && hi > oy0 && lo < oy1 {
                    return true;
                }
            }
        }
    }
    false
}

/// 由路径点生成线段（去掉零长度段）。
pub fn path_segments(net: &str, pts: &[(f32, f32)]) -> Vec<Seg> {
    let mut out = Vec::new();
    for w in pts.windows(2) {
        let (a, b) = (w[0], w[1]);
        if (a.0 - b.0).abs() < 0.5 && (a.1 - b.1).abs() < 0.5 {
            continue;
        }
        out.push(Seg { net: net.to_string(), a, b });
    }
    out
}

/// 场景所有网的线段（按网名排序，保证可复现）。
/// 整个场景的走线（建障碍表/引脚坐标与朝向表 + 全量路由）。画布底图、叠加层、命中测试共用这一份，
/// GUI 侧再按场景签名缓存（`Editor::segs_shared`）。MCU 无组件包时用内置方块符号兜底。
pub fn scene_segments(scene: &crate::model::Scene, lib: &crate::model::Library) -> Vec<Seg> {
    let scale = scene.sheet.scale();
    let mut obstacles: Vec<Obstacle<'_>> = Vec::with_capacity(scene.elements.len());
    let mut pins: BTreeMap<String, (f32, f32)> = BTreeMap::new();
    let mut pin_dirs: BTreeMap<String, (f32, f32)> = BTreeMap::new();
    for el in &scene.elements {
        let sym: std::borrow::Cow<'_, crate::model::Symbol> = match lib.symbol_ref(el) {
            Some(s) => std::borrow::Cow::Borrowed(s),
            None => std::borrow::Cow::Owned(crate::model::library::builtin_mcu_symbol(el)),
        };
        obstacles.push((el.id.as_str(), el.body_bbox(&sym, scale)));
        for p in &sym.pins {
            let key = format!("{}.{}", el.id, p.id);
            if let Some(d) = el.pin_dir(&sym, &p.id) {
                pin_dirs.insert(key.clone(), d);
            }
            pins.insert(key, el.pin_world(&sym, &p.id, scale).unwrap_or((0.0, 0.0)));
        }
    }
    let mut out = Vec::new();
    all_segments_into(
        &mut out,
        &scene.nets,
        &scene.net_routes,
        &scene.net_trunks,
        &obstacles,
        &pins,
        &pin_dirs,
        &scene.wire_45,
        &scene.label_nets,
        &scene.net_port_pos,
    );
    out
}

/// 远程标签接线（`scene.label_nets`）每个引脚的短线桩外端坐标与外法线方向 `(pin_ref, net, tip_world, dir)`。
pub const REMOTE_STUB_LEN: f32 = 20.0;

pub fn remote_port_stubs(
    scene: &crate::model::Scene,
    lib: &crate::model::Library,
) -> Vec<(String, String, (f32, f32), (f32, f32))> {
    if scene.label_nets.is_empty() {
        return Vec::new();
    }
    let scale = scene.sheet.scale();
    let mut pins: BTreeMap<String, ((f32, f32), (f32, f32))> = BTreeMap::new();
    for el in &scene.elements {
        let sym: std::borrow::Cow<'_, crate::model::Symbol> = match lib.symbol_ref(el) {
            Some(s) => std::borrow::Cow::Borrowed(s),
            None => std::borrow::Cow::Owned(crate::model::library::builtin_mcu_symbol(el)),
        };
        for p in &sym.pins {
            if let Some(pos) = el.pin_world(&sym, &p.id, scale) {
                let dir = el.pin_dir(&sym, &p.id).unwrap_or((1.0, 0.0));
                pins.insert(format!("{}.{}", el.id, p.id), (pos, dir));
            }
        }
    }
    let mut out = Vec::new();
    for (net, refs) in &scene.nets {
        if !scene.label_nets.contains(net) {
            continue;
        }
        for r in refs {
            if let Some(&(pos, dir)) = pins.get(r) {
                let tip = scene
                    .net_port_pos
                    .get(r)
                    .copied()
                    .unwrap_or((pos.0 + dir.0 * REMOTE_STUB_LEN, pos.1 + dir.1 * REMOTE_STUB_LEN));
                let eff_dir = if let Some(&custom) = scene.net_port_pos.get(r) {
                    let dx = custom.0 - pos.0;
                    let dy = custom.1 - pos.1;
                    if dx.abs() < 1.0 && dy.abs() < 1.0 {
                        dir
                    } else if dx.abs() >= dy.abs() {
                        (if dx >= 0.0 { 1.0 } else { -1.0 }, 0.0)
                    } else {
                        (0.0, if dy >= 0.0 { 1.0 } else { -1.0 })
                    }
                } else {
                    dir
                };
                out.push((r.clone(), net.clone(), tip, eff_dir));
            }
        }
    }
    out
}

/// 局部重算走线：拖拽期间仅重算 `affected` 里的网，其余无关网直接复用 `frozen` 冻结线段，避免拖拽触发全图自动布线跳动。
pub fn scene_segments_partial(
    scene: &crate::model::Scene,
    lib: &crate::model::Library,
    affected: &std::collections::HashSet<String>,
    frozen: &[Seg],
) -> Vec<Seg> {
    let scale = scene.sheet.scale();
    let mut obstacles: Vec<Obstacle<'_>> = Vec::with_capacity(scene.elements.len());
    let mut pins: BTreeMap<String, (f32, f32)> = BTreeMap::new();
    let mut pin_dirs: BTreeMap<String, (f32, f32)> = BTreeMap::new();
    for el in &scene.elements {
        let sym: std::borrow::Cow<'_, crate::model::Symbol> = match lib.symbol_ref(el) {
            Some(s) => std::borrow::Cow::Borrowed(s),
            None => std::borrow::Cow::Owned(crate::model::library::builtin_mcu_symbol(el)),
        };
        obstacles.push((el.id.as_str(), el.body_bbox(&sym, scale)));
        for p in &sym.pins {
            let key = format!("{}.{}", el.id, p.id);
            if let Some(d) = el.pin_dir(&sym, &p.id) {
                pin_dirs.insert(key.clone(), d);
            }
            pins.insert(key, el.pin_world(&sym, &p.id, scale).unwrap_or((0.0, 0.0)));
        }
    }
    let subset: BTreeMap<String, Vec<String>> = scene
        .nets
        .iter()
        .filter(|(k, _)| affected.contains(*k))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    let mut out = frozen.to_vec();
    all_segments_into(
        &mut out,
        &subset,
        &scene.net_routes,
        &scene.net_trunks,
        &obstacles,
        &pins,
        &pin_dirs,
        &scene.wire_45,
        &scene.label_nets,
        &scene.net_port_pos,
    );
    out
}

#[allow(dead_code)]
pub fn all_segments(
    nets: &BTreeMap<String, Vec<String>>,
    routes: &BTreeMap<String, Vec<(f32, f32)>>,
    trunks: &BTreeMap<String, crate::engine::Trunk>,
    obstacles: &[Obstacle<'_>],
    pins: &BTreeMap<String, (f32, f32)>,
    pin_dirs: &BTreeMap<String, (f32, f32)>,
    diagonal_nets: &std::collections::BTreeSet<String>,
) -> Vec<Seg> {
    let mut out = Vec::new();
    let empty = std::collections::BTreeSet::new();
    let empty_pos = BTreeMap::new();
    all_segments_into(&mut out, nets, routes, trunks, obstacles, pins, pin_dirs, diagonal_nets, &empty, &empty_pos);
    out
}

#[allow(clippy::too_many_arguments)]
fn all_segments_into(
    out: &mut Vec<Seg>,
    nets: &BTreeMap<String, Vec<String>>,
    routes: &BTreeMap<String, Vec<(f32, f32)>>,
    trunks: &BTreeMap<String, crate::engine::Trunk>,
    obstacles: &[Obstacle<'_>],
    pins: &BTreeMap<String, (f32, f32)>,
    pin_dirs: &BTreeMap<String, (f32, f32)>,
    diagonal_nets: &std::collections::BTreeSet<String>,
    label_nets: &std::collections::BTreeSet<String>,
    net_port_pos: &BTreeMap<String, (f32, f32)>,
) {
    let index = ObstacleIndex::new(obstacles);
    for (net, refs) in nets {
        if label_nets.contains(net) {
            // 远程标签接线（模块化原理图）：在每个引脚向外拉出短线桩（支持用户拖拽偏移）
            for r in refs {
                let Some(&a) = pins.get(r) else { continue };
                let dir = pin_dirs.get(r).copied().unwrap_or((1.0, 0.0));
                let b = net_port_pos
                    .get(r)
                    .copied()
                    .unwrap_or((a.0 + dir.0 * REMOTE_STUB_LEN, a.1 + dir.1 * REMOTE_STUB_LEN));
                if (a.0 - b.0).abs() < 0.5 || (a.1 - b.1).abs() < 0.5 {
                    out.push(Seg { net: net.clone(), a, b });
                } else if dir.0.abs() >= dir.1.abs() {
                    let mid = (b.0, a.1);
                    out.push(Seg { net: net.clone(), a, b: mid });
                    out.push(Seg { net: net.clone(), a: mid, b });
                } else {
                    let mid = (a.0, b.1);
                    out.push(Seg { net: net.clone(), a, b: mid });
                    out.push(Seg { net: net.clone(), a: mid, b });
                }
            }
            continue;
        }
        // 多端网（≥3 引脚）有主干记录：按"主干 + 垂直分支"渲染（engine::topology），不再逐对串联。
        // 引脚坐标缺失的引用直接跳过；可用引脚不足 2 个时回退到逐对路由。
        if refs.len() >= 3 {
            if let Some(trunk) = trunks.get(net) {
                let pts: Vec<crate::engine::Point> =
                    refs.iter().filter_map(|r| pins.get(r)).map(|p| crate::engine::Point::new(p.0, p.1)).collect();
                if pts.len() >= 2 {
                    let layout = crate::engine::trunk_branch(&pts, *trunk);
                    let to_xy = |v: &[crate::engine::Point]| v.iter().map(|p| (p.x, p.y)).collect::<Vec<_>>();
                    out.extend(path_segments(net, &to_xy(&layout.trunk)));
                    for b in &layout.branches {
                        out.extend(path_segments(net, &to_xy(b)));
                    }
                    continue;
                }
            }
        }
        let waypoints = routes.get(net).cloned();
        let covered_by_waypoints = |pt: (f32, f32), wp: &[(f32, f32)]| -> bool {
            wp.iter().any(|p| (p.0 - pt.0).abs() < 1.5 && (p.1 - pt.1).abs() < 1.5)
        };
        for (i, pair) in refs.windows(2).enumerate() {
            let (Some(a), Some(b)) = (pins.get(&pair[0]), pins.get(&pair[1])) else {
                continue;
            };
            // 若该网已有手动折线且已覆盖当前引脚对，跳过重复自动路由，防止多端网拖线时出现“复制一根线”
            if i > 0 {
                if let Some(w) = &waypoints {
                    if w.len() >= 2 && covered_by_waypoints(*a, w) && covered_by_waypoints(*b, w) {
                        continue;
                    }
                }
            }
            let skip_a = pair[0].split('.').next().unwrap_or_default();
            let skip_b = pair[1].split('.').next().unwrap_or_default();
            let da = pin_dirs.get(&pair[0]).copied().unwrap_or((0.0, 0.0));
            let db = pin_dirs.get(&pair[1]).copied().unwrap_or((0.0, 0.0));
            let path = if i == 0 {
                match &waypoints {
                    // 多拐点手动路由：直接按存储的折线渲染（45° 网保留斜段，其余正交化）
                    Some(w) if w.len() >= 2 => {
                        if diagonal_nets.contains(net) {
                            w.clone()
                        } else {
                            orthogonalize(w)
                        }
                    }
                    Some(w) if w.len() == 1 => route_pair_indexed(*a, *b, da, db, Some(w[0]), &index, skip_a, skip_b),
                    _ => route_pair_avoiding_nets(*a, *b, da, db, &index, obstacles, out, net, skip_a, skip_b),
                }
            } else {
                route_pair_avoiding_nets(*a, *b, da, db, &index, obstacles, out, net, skip_a, skip_b)
            };
            out.extend(path_segments(net, &path));
        }
    }
}

/// 把任意折线正交化：相邻两点不共线时插入一个拐点（默认 (前点.x, 后点.y)），
/// 再合并共线/重复点。这样"斜着拖拐点"也能得到合法正交走线。
#[allow(dead_code)] // 兼容旧调用；新代码统一走 engine
pub fn orthogonalize(points: &[(f32, f32)]) -> Vec<(f32, f32)> {
    let pts: Vec<crate::engine::Point> = points.iter().map(|p| crate::engine::Point::new(p.0, p.1)).collect();
    crate::engine::orthogonalize(&pts)
        .into_iter()
        .map(|p| (p.x, p.y))
        .collect()
}

/// 轴对齐包围盒 `(x0, y0, x1, y1)`（世界坐标）。
pub type BBox = (f32, f32, f32, f32);
/// 路由障碍：(元件 id, 包围盒)。
pub type Obstacle<'a> = (&'a str, BBox);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn net_path_is_orthogonal() {
        let p = net_path((0.0, 0.0), (100.0, 60.0), None);
        assert_eq!(p, vec![(0.0, 0.0), (0.0, 60.0), (100.0, 60.0)]);
        let p = net_path((0.0, 0.0), (0.0, 60.0), None);
        assert_eq!(p.len(), 2, "同 x 直接竖线");
        let p = net_path((0.0, 0.0), (100.0, 0.0), None);
        assert_eq!(p.len(), 2, "同 y 直接横线");
    }

    #[test]
    fn route_mid_makes_three_segments_on_long_axis() {
        let p = net_path((0.0, 0.0), (200.0, 40.0), Some((100.0, 80.0)));
        assert_eq!(p.len(), 4, "手动中点应生成 3 段");
        assert_eq!(p[1], (0.0, 80.0), "横向长的网 → 水平主干在 mid.y");
        let p = net_path((0.0, 0.0), (40.0, 200.0), Some((100.0, 80.0)));
        assert_eq!(p[1], (100.0, 0.0), "竖向长的网 → 竖直主干在 mid.x");
    }

    #[test]
    fn routing_avoids_element_boxes_or_takes_corridor() {
        // 障碍挡住"先竖后横"的竖线（x=a.x=0），但不挡"先横后竖"的横线（y=a.y=0）
        let obstacle = vec![(-10.0, 20.0, 10.0, 80.0)];
        let p = net_path_avoiding((0.0, 0.0), (100.0, 100.0), None, &obstacle);
        assert_eq!(p, vec![(0.0, 0.0), (100.0, 0.0), (100.0, 100.0)], "应选不穿元件的 L：{p:?}");

        // 两个 L 都穿：走底部走廊（y = 障碍底边 + 30）
        let both = vec![(-10.0, 20.0, 10.0, 80.0), (20.0, -10.0, 80.0, 10.0)];
        let p = net_path_avoiding((0.0, 0.0), (100.0, 100.0), None, &both);
        assert_eq!(p.len(), 4, "走廊路由应有 4 点：{p:?}");
        assert!((p[1].1 - 130.0).abs() < 1e-3, "走廊 y 应在障碍下方：{p:?}");
    }

    #[test]
    fn bucketed_crossings_match_bruteforce() {
        let mut segs = Vec::new();
        for k in 0..40 {
            let y = k as f32 * 17.0;
            segs.push(Seg { net: format!("H{k}"), a: (0.0, y), b: (600.0, y) });
            let x = k as f32 * 13.0;
            segs.push(Seg { net: format!("V{k}"), a: (x, 0.0), b: (x, 700.0) });
        }
        let fast = crossing_hops(&segs);
        // 暴力对照
        let mut brute = Vec::new();
        for h in segs.iter().filter(|s| s.is_horizontal()) {
            for v in segs.iter().filter(|s| s.is_vertical()) {
                if h.net == v.net {
                    continue;
                }
                let (hy, hx0, hx1) = (h.a.1, h.a.0.min(h.b.0), h.a.0.max(h.b.0));
                let (vx, vy0, vy1) = (v.a.0, v.a.1.min(v.b.1), v.a.1.max(v.b.1));
                if vx > hx0 + 1.5 && vx < hx1 - 1.5 && hy > vy0 + 1.5 && hy < vy1 - 1.5 {
                    brute.push((vx, hy));
                }
            }
        }
        brute.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.total_cmp(&b.0)));
        brute.dedup_by(|a, b| (a.0 - b.0).abs() < 0.5 && (a.1 - b.1).abs() < 0.5);
        assert_eq!(fast, brute, "分桶结果应与暴力一致");
    }

    /// 二维分桶等价性：短线段散布（含负坐标、恰在格子边界、同网交叉）与暴力结果逐点一致。
    #[test]
    fn grid_bucketed_crossings_match_bruteforce_on_scattered_segments() {
        let mut seed: u32 = 0x9E37_79B9;
        let mut rnd = |m: f32| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            (seed % 10_000) as f32 / 10_000.0 * m
        };
        let mut segs = Vec::new();
        for k in 0..600 {
            let net = format!("N{}", k % 150);
            let (x, y) = (rnd(3000.0) - 500.0, rnd(3000.0) - 500.0);
            let len = 20.0 + rnd(300.0);
            if k % 2 == 0 {
                segs.push(Seg { net, a: (x, y), b: (x + len, y) });
            } else {
                segs.push(Seg { net, a: (x, y), b: (x, y + len) });
            }
        }
        // 恰落在格子边界上的线
        segs.push(Seg { net: "EH".into(), a: (-100.0, 50.0), b: (200.0, 50.0) });
        segs.push(Seg { net: "EV".into(), a: (100.0, -50.0), b: (100.0, 150.0) });
        segs.push(Seg { net: "EV2".into(), a: (0.0, 0.0), b: (0.0, 100.0) });
        let fast = crossing_hops(&segs);
        let mut brute = Vec::new();
        for h in segs.iter().filter(|s| s.is_horizontal()) {
            for v in segs.iter().filter(|s| s.is_vertical()) {
                if h.net == v.net {
                    continue;
                }
                let (hy, hx0, hx1) = (h.a.1, h.a.0.min(h.b.0), h.a.0.max(h.b.0));
                let (vx, vy0, vy1) = (v.a.0, v.a.1.min(v.b.1), v.a.1.max(v.b.1));
                if vx > hx0 + 1.5 && vx < hx1 - 1.5 && hy > vy0 + 1.5 && hy < vy1 - 1.5 {
                    brute.push((vx, hy));
                }
            }
        }
        brute.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.total_cmp(&b.0)));
        brute.dedup_by(|a, b| (a.0 - b.0).abs() < 0.5 && (a.1 - b.1).abs() < 0.5);
        assert!(brute.len() > 20, "测试数据应包含足够多交叉：{}", brute.len());
        assert!(brute.contains(&(100.0, 50.0)) && brute.contains(&(0.0, 50.0)), "格子边界交叉应被检出");
        assert_eq!(fast, brute, "二维分桶结果应与暴力一致");
    }

    #[test]
    fn adc_scene_has_zero_collinear_net_overlaps() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
        let scene = crate::model::Scene::load(&root.join("gui/scenes/adc.zsch.json")).expect("读 adc 场景");
        let lib = crate::model::Library::load(&root);
        let segs = scene_segments(&scene, &lib);
        let mut overlaps = Vec::new();
        for i in 0..segs.len() {
            for j in (i + 1)..segs.len() {
                if segs[i].net == segs[j].net {
                    continue;
                }
                if segs_collinear_overlap(segs[i].a, segs[i].b, segs[j].a, segs[j].b) {
                    overlaps.push((
                        segs[i].net.clone(),
                        segs[i].a,
                        segs[i].b,
                        segs[j].net.clone(),
                        segs[j].a,
                        segs[j].b,
                    ));
                }
            }
        }
        assert!(overlaps.is_empty(), "发现不同网共线重叠：{overlaps:#?}");
    }

    #[test]
    fn examples_have_zero_body_hits_and_zero_collinear_overlaps() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
        let lib = crate::model::Library::load(&root);
        for rel in [
            "examples/stm32-ssd1306/circuit.zsch.json",
            "examples/stm32-chaser/circuit.zsch.json",
            "examples/avr-adc/circuit.zsch.json",
            "examples/wifi-video-doorbell/door.zsch.json",
            "examples/wifi-video-doorbell/indoor.zsch.json",
        ] {
            let scene = crate::model::Scene::load(&root.join(rel)).expect(rel);
            let scale = scene.sheet.scale();
            let segs = scene_segments(&scene, &lib);
            let mut overlaps = Vec::new();
            for i in 0..segs.len() {
                for j in (i + 1)..segs.len() {
                    if segs[i].net != segs[j].net && segs_collinear_overlap(segs[i].a, segs[i].b, segs[j].a, segs[j].b) {
                        overlaps.push((segs[i].net.clone(), segs[i].a, segs[i].b, segs[j].net.clone(), segs[j].a, segs[j].b));
                    }
                }
            }
            assert!(overlaps.is_empty(), "{rel}: 发现不同网共线重叠：{overlaps:#?}");

            let mut body_hits = Vec::new();
            for el in &scene.elements {
                let sym = lib.symbol_for(el);
                let (x0, y0, x1, y1) = el.body_bbox(&sym, scale);
                for s in &segs {
                    let h = (s.a.1 - s.b.1).abs() < 0.5;
                    let hit = if h {
                        let (lo, hi) = (s.a.0.min(s.b.0), s.a.0.max(s.b.0));
                        s.a.1 > y0 + 1.0 && s.a.1 < y1 - 1.0 && hi > x0 + 1.0 && lo < x1 - 1.0
                    } else {
                        let (lo, hi) = (s.a.1.min(s.b.1), s.a.1.max(s.b.1));
                        s.a.0 > x0 + 1.0 && s.a.0 < x1 - 1.0 && hi > y0 + 1.0 && lo < y1 - 1.0
                    };
                    if hit {
                        body_hits.push((el.id.clone(), (x0, y0, x1, y1), s.net.clone(), s.a, s.b));
                    }
                }
            }
            assert!(body_hits.is_empty(), "{rel}: 发现导线穿过元件本体：{body_hits:#?}");
        }
    }

    #[test]
    fn crossing_hops_detects_only_inner_crossings() {
        let segs = vec![
            Seg { net: "A".into(), a: (0.0, 50.0), b: (100.0, 50.0) },
            Seg { net: "B".into(), a: (50.0, 0.0), b: (50.0, 100.0) },
            // 端点相交不算交叉
            Seg { net: "C".into(), a: (100.0, 50.0), b: (150.0, 50.0) },
            Seg { net: "D".into(), a: (100.0, 50.0), b: (100.0, 100.0) },
        ];
        let hops = crossing_hops(&segs);
        assert_eq!(hops, vec![(50.0, 50.0)], "只应有一条内部交叉");
    }

    #[test]
    fn segment_distance_and_net_hit() {
        let segs = vec![Seg { net: "N1".into(), a: (0.0, 0.0), b: (100.0, 0.0) }];
        assert!((dist_to_segment((50.0, 10.0), (0.0, 0.0), (100.0, 0.0)) - 10.0).abs() < 1e-3);
        assert_eq!(net_at(&segs, (50.0, 4.0), 5.0), Some("N1".into()));
        assert_eq!(net_at(&segs, (50.0, 40.0), 5.0), None);
        assert_eq!(net_at(&segs, (150.0, 0.0), 5.0), None, "端点外不算命中");
    }
}
