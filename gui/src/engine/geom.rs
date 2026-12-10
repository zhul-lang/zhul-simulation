//! 基础几何：点、矩形、吸附、正交化。

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

impl Point {
    pub fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
    pub fn dist(self, o: Point) -> f32 {
        ((self.x - o.x).powi(2) + (self.y - o.y).powi(2)).sqrt()
    }
    pub fn approx(self, o: Point, eps: f32) -> bool {
        (self.x - o.x).abs() < eps && (self.y - o.y).abs() < eps
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
}

impl Rect {
    pub fn new(x0: f32, y0: f32, x1: f32, y1: f32) -> Self {
        Self { x0, y0, x1, y1 }
    }
    pub fn from_points(a: Point, b: Point) -> Self {
        Self::new(a.x.min(b.x), a.y.min(b.y), a.x.max(b.x), a.y.max(b.y))
    }
    pub fn expand(self, m: f32) -> Self {
        Self::new(self.x0 - m, self.y0 - m, self.x1 + m, self.y1 + m)
    }
    pub fn union(self, o: Rect) -> Self {
        Self::new(self.x0.min(o.x0), self.y0.min(o.y0), self.x1.max(o.x1), self.y1.max(o.y1))
    }
    pub fn intersects(self, o: Rect) -> bool {
        self.x0 < o.x1 && o.x0 < self.x1 && self.y0 < o.y1 && o.y0 < self.y1
    }
    pub fn contains_rect(self, o: Rect) -> bool {
        self.x0 <= o.x0 && self.y0 <= o.y0 && self.x1 >= o.x1 && self.y1 >= o.y1
    }
    /// 线段是否与矩形内部相交（正交线段）。
    pub fn hits_segment(self, a: Point, b: Point) -> bool {
        if (a.y - b.y).abs() < 0.01 {
            let (lo, hi) = (a.x.min(b.x), a.x.max(b.x));
            a.y > self.y0 && a.y < self.y1 && hi > self.x0 && lo < self.x1
        } else if (a.x - b.x).abs() < 0.01 {
            let (lo, hi) = (a.y.min(b.y), a.y.max(b.y));
            a.x > self.x0 && a.x < self.x1 && hi > self.y0 && lo < self.y1
        } else {
            false
        }
    }
}

pub fn snap(v: f32, grid: f32) -> f32 {
    if grid <= 0.0 {
        v
    } else {
        (v / grid).round() * grid
    }
}

pub fn snap_point(p: Point, grid: f32) -> Point {
    Point::new(snap(p.x, grid), snap(p.y, grid))
}

pub fn dist_to_segment(p: Point, a: Point, b: Point) -> f32 {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let len2 = dx * dx + dy * dy;
    if len2 < 1e-6 {
        return p.dist(a);
    }
    let t = (((p.x - a.x) * dx + (p.y - a.y) * dy) / len2).clamp(0.0, 1.0);
    p.dist(Point::new(a.x + t * dx, a.y + t * dy))
}

pub fn is_orthogonal(a: Point, b: Point) -> bool {
    (a.x - b.x).abs() < 0.01 || (a.y - b.y).abs() < 0.01
}

/// 把任意折线强制正交化：插入肘点（保持上一条段的走向），可指定每段优先方向。
pub fn orthogonalize(points: &[Point]) -> Vec<Point> {
    let mut out: Vec<Point> = Vec::new();
    for &p in points {
        if out.last().map(|l| l.approx(p, 0.01)).unwrap_or(false) {
            continue;
        }
        if let Some(prev) = out.last().copied() {
            if (prev.x - p.x).abs() > 0.01 && (prev.y - p.y).abs() > 0.01 {
                let horizontal_prev = out.len() >= 2 && (out[out.len() - 2].y - prev.y).abs() < 0.01;
                out.push(if horizontal_prev {
                    Point::new(prev.x, p.y)
                } else {
                    Point::new(p.x, prev.y)
                });
            }
        }
        out.push(p);
    }
    simplify(&out)
}

/// 合并重复点与共线中间点。
pub fn simplify(points: &[Point]) -> Vec<Point> {
    let mut out: Vec<Point> = Vec::new();
    for (i, p) in points.iter().enumerate() {
        if i > 0 && i + 1 < points.len() {
            let (a, b) = (points[i - 1], points[i + 1]);
            let same_x = (a.x - p.x).abs() < 0.01 && (p.x - b.x).abs() < 0.01;
            let same_y = (a.y - p.y).abs() < 0.01 && (p.y - b.y).abs() < 0.01;
            if same_x || same_y {
                continue;
            }
        }
        out.push(*p);
    }
    out
}

pub fn count_bends(points: &[Point]) -> usize {
    if points.len() < 3 {
        return 0;
    }
    let mut bends = 0;
    for w in points.windows(3) {
        let h1 = (w[0].y - w[1].y).abs() < 0.01;
        let h2 = (w[1].y - w[2].y).abs() < 0.01;
        if h1 != h2 {
            bends += 1;
        }
    }
    bends
}

/// 45° 布线：先沿 45° 斜走一段，再直走剩余（KiCad 的 45° 模式思路）。
pub fn route_45(from: Point, to: Point) -> Vec<Point> {
    let dx = to.x - from.x;
    let dy = to.y - from.y;
    if dx.abs() < 0.01 || dy.abs() < 0.01 {
        return vec![from, to];
    }
    let diag = dx.abs().min(dy.abs());
    let sx = if dx > 0.0 { 1.0 } else { -1.0 };
    let sy = if dy > 0.0 { 1.0 } else { -1.0 };
    let mid = Point::new(from.x + sx * diag, from.y + sy * diag);
    vec![from, mid, to]
}

/// 折线是否只包含正交段。
pub fn is_orthogonal_path(points: &[Point]) -> bool {
    points.windows(2).all(|w| is_orthogonal(w[0], w[1]))
}
