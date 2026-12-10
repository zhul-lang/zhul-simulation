//! 曼哈顿 A* 布线器：网格吸附 + 正交扩展 + 转弯惩罚 + 障碍（可膨胀间距）。

use std::collections::{BinaryHeap, HashMap};

use super::geom::{count_bends, is_orthogonal, Point, Rect};

#[derive(Debug, Clone, Copy)]
pub struct RouteOptions {
    pub grid: f32,
    /// 障碍膨胀（器件到线的安全间距）
    pub clearance: f32,
    /// 每次转弯的额外代价（越大越少拐弯）
    pub bend_penalty: f32,
    /// 扩展节点上限，防止大场景卡死
    pub max_expansions: usize,
}

impl Default for RouteOptions {
    fn default() -> Self {
        Self { grid: 20.0, clearance: 6.0, bend_penalty: 1.2, max_expansions: 80_000 }
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Node {
    idx: (i32, i32),
    dir: u8, // 0 = 起点, 1 = 水平, 2 = 竖直
}

#[derive(Clone, Copy, PartialEq)]
struct Open {
    f: f32,
    g: f32,
    node: Node,
}

impl Eq for Open {}
impl PartialOrd for Open {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Open {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        other.f.total_cmp(&self.f).then(other.g.total_cmp(&self.g))
    }
}

fn to_grid(p: Point, grid: f32) -> (i32, i32) {
    ((p.x / grid).round() as i32, (p.y / grid).round() as i32)
}

fn to_point(n: (i32, i32), grid: f32) -> Point {
    Point::new(n.0 as f32 * grid, n.1 as f32 * grid)
}

fn key(n: Node) -> (i32, i32, u8) {
    (n.idx.0, n.idx.1, n.dir)
}

/// 在障碍之间布一条正交路径；失败返回 `None`。
pub fn route_manhattan(
    from: Point,
    to: Point,
    obstacles: &[(&str, Rect)],
    opts: RouteOptions,
) -> Option<Vec<Point>> {
    let grid = opts.grid.max(4.0);
    let start = to_grid(from, grid);
    let goal = to_grid(to, grid);
    if start == goal {
        return Some(vec![from, to]);
    }
    // 边界：两端点 + 障碍外扩，留出绕行空间
    let mut area = Rect::from_points(from, to).expand(grid * 6.0);
    for (_, r) in obstacles {
        area = area.union(r.expand(grid * 2.0));
    }
    let blocked = |n: (i32, i32)| -> bool {
        let p = to_point(n, grid);
        obstacles.iter().any(|(_, r)| {
            let rr = r.expand(opts.clearance);
            p.x > rr.x0 && p.x < rr.x1 && p.y > rr.y0 && p.y < rr.y1
        })
    };
    if blocked(start) || blocked(goal) {
        return None;
    }
    let lo_x = ((area.x0 / grid).floor() as i32) - 1;
    let hi_x = ((area.x1 / grid).ceil() as i32) + 1;
    let lo_y = ((area.y0 / grid).floor() as i32) - 1;
    let hi_y = ((area.y1 / grid).ceil() as i32) + 1;

    let mut open = BinaryHeap::new();
    let mut best: HashMap<NodeKey, (f32, NodeKey)> = HashMap::new();
    let start_node = Node { idx: start, dir: 0 };
    open.push(Open { f: 0.0, g: 0.0, node: start_node });
    best.insert(key(start_node), (0.0, key(start_node)));
    let mut expansions = 0usize;
    let mut found: Option<Node> = None;

    while let Some(Open { g, node, .. }) = open.pop() {
        expansions += 1;
        if expansions > opts.max_expansions {
            return None;
        }
        if node.idx == goal {
            found = Some(node);
            break;
        }
        let dirs = [(1, 0, 1u8), (-1, 0, 1), (0, 1, 2), (0, -1, 2)];
        for (dx, dy, ndir) in dirs {
            let ni = (node.idx.0 + dx, node.idx.1 + dy);
            if ni.0 < lo_x || ni.0 > hi_x || ni.1 < lo_y || ni.1 > hi_y {
                continue;
            }
            if blocked(ni) {
                continue;
            }
            let turn = if node.dir == 0 || node.dir == ndir { 0.0 } else { opts.bend_penalty };
            let ng = g + 1.0 + turn;
            let nn = Node { idx: ni, dir: ndir };
            let k = key(nn);
            let better = best.get(&k).map(|(bg, _)| ng < *bg).unwrap_or(true);
            if better {
                best.insert(k, (ng, key(node)));
                let h = ((ni.0 - goal.0).abs() + (ni.1 - goal.1).abs()) as f32;
                let f = ng + h;
                open.push(Open { f, g: ng, node: nn });
            }
        }
    }

    let end = found?;
    // 回溯
    let mut rev = Vec::new();
    let mut cur = key(end);
    loop {
        rev.push(to_point((cur.0, cur.1), grid));
        let (_, prev) = *best.get(&cur)?;
        if prev == key(start_node) {
            break;
        }
        if prev == cur {
            break;
        }
        cur = prev;
    }
    rev.reverse();
    let mut path = vec![from];
    path.extend(rev);
    path.push(to);
    // 端点不在网格上时（如引脚 x=30、网格 20），首/末点到最近格点会是一段斜线：
    // 统一走 geom::orthogonalize 补肘点，保证结果严格正交；再收敛为最少拐点。
    let path = super::geom::simplify(&super::geom::orthogonalize(&path));
    Some(path)
}

/// 路径总长度与拐点数（测试/评分用）。
pub fn path_len(points: &[Point]) -> f32 {
    points.windows(2).map(|w| w[0].dist(w[1])).sum()
}

pub fn path_bends(points: &[Point]) -> usize {
    count_bends(points)
}

pub fn path_is_orthogonal(points: &[Point]) -> bool {
    points.windows(2).all(|w| is_orthogonal(w[0], w[1]))
}

/// A* 搜索节点键：(网格 x, 网格 y, 来向)。
type NodeKey = (i32, i32, u8);

/// 交互拉线（预览与提交共用）：优先 A* 避障；失败时退化为 L 形正交折线。
///
/// 失败包括：端点落在障碍膨胀区内、超过 `opts.max_expansions`、或端点不在网格上导致结果含斜段。
/// 退化形状与旧版预览一致（先竖直后水平），保证拉线过程中**始终**有一条正交线可看、可提交。
pub fn route_or_elbow(from: Point, to: Point, obstacles: &[(&str, Rect)], opts: RouteOptions) -> Vec<Point> {
    match route_manhattan(from, to, obstacles, opts) {
        Some(p) if p.len() >= 2 && path_is_orthogonal(&p) => p,
        _ => elbow(from, to),
    }
}

/// L 形兜底：同一水平/竖直线上直接两点，否则先竖直到目标 y 再水平到目标。
fn elbow(from: Point, to: Point) -> Vec<Point> {
    if is_orthogonal(from, to) {
        vec![from, to]
    } else {
        vec![from, Point::new(from.x, to.y), to]
    }
}

#[cfg(test)]
mod preview_tests {
    use super::*;

    fn opts() -> RouteOptions {
        RouteOptions { grid: 20.0, max_expansions: 6_000, ..Default::default() }
    }

    /// 正中挡一个器件：结果应正交、端点不变、且不穿过障碍。
    #[test]
    fn route_or_elbow_detours_around_obstacle() {
        let obs = [("U", Rect::new(80.0, -40.0, 120.0, 40.0))];
        let (a, b) = (Point::new(0.0, 0.0), Point::new(200.0, 0.0));
        let p = route_or_elbow(a, b, &obs, opts());
        assert_eq!(p.first(), Some(&a));
        assert_eq!(p.last(), Some(&b));
        assert!(path_is_orthogonal(&p), "{p:?}");
        assert!(path_bends(&p) >= 2, "应绕行而不是直穿：{p:?}");
        let r = obs[0].1;
        for w in p.windows(2) {
            // 水平段若与障碍同 y 区间，x 区间不得与障碍重叠（反之亦然）
            let (x0, x1) = (w[0].x.min(w[1].x), w[0].x.max(w[1].x));
            let (y0, y1) = (w[0].y.min(w[1].y), w[0].y.max(w[1].y));
            let overlap = x1 > r.x0 && x0 < r.x1 && y1 > r.y0 && y0 < r.y1;
            assert!(!overlap, "段 {w:?} 穿过障碍");
        }
    }

    /// 终点埋在障碍里（A* 失败）：退化为 L 形，仍正交且端点正确。
    #[test]
    fn route_or_elbow_falls_back_to_l_shape() {
        let obs = [("U", Rect::new(180.0, 80.0, 220.0, 120.0))];
        let (a, b) = (Point::new(0.0, 0.0), Point::new(200.0, 100.0));
        let p = route_or_elbow(a, b, &obs, opts());
        assert_eq!(p, vec![a, Point::new(0.0, 100.0), b]);
    }

    /// 端点不在网格上（引脚常见情况，如 x=30、网格 20）：A* 结果仍须严格正交且绕开障碍，
    /// 不能因首/末段是斜线而被 `route_or_elbow` 判废、退化为直穿障碍的 L 形。
    #[test]
    fn route_or_elbow_handles_off_grid_endpoints() {
        let obs = [("U", Rect::new(80.0, -40.0, 120.0, 40.0))];
        let (a, b) = (Point::new(10.0, 0.0), Point::new(210.0, 0.0));
        let raw = route_manhattan(a, b, &obs, opts()).expect("应能布通");
        assert!(path_is_orthogonal(&raw), "A* 原始结果应正交：{raw:?}");
        let p = route_or_elbow(a, b, &obs, opts());
        assert_eq!(p.first(), Some(&a));
        assert_eq!(p.last(), Some(&b));
        assert!(path_is_orthogonal(&p), "{p:?}");
        assert!(path_bends(&p) >= 2, "应绕行而不是直穿：{p:?}");
    }

    /// 无障碍同一直线：两点直连。
    #[test]
    fn route_or_elbow_straight_when_aligned() {
        let (a, b) = (Point::new(0.0, 40.0), Point::new(160.0, 40.0));
        assert_eq!(route_or_elbow(a, b, &[], opts()), vec![a, b]);
    }
}
