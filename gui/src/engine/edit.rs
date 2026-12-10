//! 线段编辑：拖段/拖拐点（保持正交），带死区与原始折线基准，避免"一按就飞"。

use super::geom::{orthogonalize, snap_point, Point};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Grab {
    /// 抓某一段：水平段沿 y 移动，竖直段沿 x 移动
    Segment { idx: usize, horizontal: bool },
    /// 抓某个拐点：两轴自由移动
    Corner { idx: usize },
    /// 抓端点（0 或末尾）：拖动可脱线/改接
    Endpoint { idx: usize },
}

/// 拖拽会话（与 UI 无关）：记录按下点、原始折线、抓取方式。
#[derive(Debug, Clone)]
pub struct RouteDrag {
    pub origin: Vec<Point>,
    pub grab: Grab,
    pub press: Point,
    pub started: bool,
    pub deadzone: f32,
}

impl RouteDrag {
    pub fn new(origin: Vec<Point>, grab: Grab, press: Point, deadzone: f32) -> Self {
        Self { origin, grab, press, started: false, deadzone }
    }

    /// 光标移动 → 新的正交折线；死区内返回原始折线。
    pub fn update(&mut self, cursor: Point, grid: f32) -> Vec<Point> {
        if !self.started {
            if cursor.dist(self.press) < self.deadzone {
                return self.origin.clone();
            }
            self.started = true;
        }
        let delta = (cursor.x - self.press.x, cursor.y - self.press.y);
        let mut pts = self.origin.clone();
        match self.grab {
            Grab::Corner { idx } | Grab::Endpoint { idx } => {
                if idx < pts.len() {
                    pts[idx] = snap_point(Point::new(self.origin[idx].x + delta.0, self.origin[idx].y + delta.1), grid);
                }
            }
            Grab::Segment { idx, horizontal } => {
                let n = pts.len();
                if idx + 1 < n {
                    if horizontal {
                        let y = super::geom::snap(self.origin[idx].y + delta.1, grid);
                        pts[idx].y = y;
                        pts[idx + 1].y = y;
                    } else {
                        let x = super::geom::snap(self.origin[idx].x + delta.0, grid);
                        pts[idx].x = x;
                        pts[idx + 1].x = x;
                    }
                    // 端点钉在引脚上：拖首/末段时保留原端点，由正交化补肘点连回平移后的段
                    if idx + 2 == n {
                        pts.push(self.origin[n - 1]);
                    }
                    if idx == 0 {
                        pts.insert(0, self.origin[0]);
                    }
                }
            }
        }
        orthogonalize(&pts)
    }
}

/// 折线的纯编辑操作。
pub struct RouteEditor;

impl RouteEditor {
    /// 在第 i 段中点插入一个可拖动的拐点（返回新的折线）。
    pub fn insert_bend(points: &[Point], seg: usize) -> Vec<Point> {
        if seg + 1 >= points.len() {
            return points.to_vec();
        }
        let mid = Point::new(
            (points[seg].x + points[seg + 1].x) / 2.0,
            (points[seg].y + points[seg + 1].y) / 2.0,
        );
        let mut out = points.to_vec();
        out.insert(seg + 1, mid);
        out
    }

    /// 删除第 i 个拐点（端点不可删），再正交化。
    pub fn remove_bend(points: &[Point], idx: usize) -> Vec<Point> {
        if idx == 0 || idx + 1 >= points.len() {
            return points.to_vec();
        }
        let mut out = points.to_vec();
        out.remove(idx);
        orthogonalize(&out)
    }

    /// 端点重锚：引脚移动后把折线首/末点移到新位置，并平移相邻拐点以保持首/末段原走向，
    /// 再统一正交化（中间段不动，保留用户走线意图）。`keep_diagonal`=45° 网：只换端点。
    pub fn reanchor(points: &[Point], a: Point, b: Point, keep_diagonal: bool) -> Vec<Point> {
        let n = points.len();
        if n < 2 {
            return orthogonalize(&[a, b]);
        }
        let mut out = points.to_vec();
        if keep_diagonal || n == 2 {
            out[0] = a;
            out[n - 1] = b;
            return if keep_diagonal { out } else { orthogonalize(&out) };
        }
        // 首段：水平段 → 相邻拐点跟随 y；竖直段 → 跟随 x
        let (p0, p1) = (points[0], points[1]);
        if (p0.y - p1.y).abs() < 0.01 {
            out[1].y = a.y;
        } else if (p0.x - p1.x).abs() < 0.01 {
            out[1].x = a.x;
        }
        out[0] = a;
        // 末段（n==3 时与首段共享拐点：顺序应用恰好得到 L 形）
        let (q0, q1) = (points[n - 1], points[n - 2]);
        if (q0.y - q1.y).abs() < 0.01 {
            out[n - 2].y = b.y;
        } else if (q0.x - q1.x).abs() < 0.01 {
            out[n - 2].x = b.x;
        }
        out[n - 1] = b;
        orthogonalize(&out)
    }

    /// 找最近的段（命中测试）。
    pub fn nearest_segment(points: &[Point], p: Point) -> Option<(usize, bool, f32)> {
        let mut best: Option<(usize, bool, f32)> = None;
        for i in 0..points.len().saturating_sub(1) {
            let d = super::geom::dist_to_segment(p, points[i], points[i + 1]);
            if best.as_ref().map(|b| d < b.2).unwrap_or(true) {
                let horizontal = (points[i].y - points[i + 1].y).abs() < 0.01;
                best = Some((i, horizontal, d));
            }
        }
        best
    }

    /// 找最近的拐点（内点）。
    pub fn nearest_corner(points: &[Point], p: Point, max_dist: f32) -> Option<usize> {
        let mut best: Option<(usize, f32)> = None;
        for (i, q) in points.iter().enumerate() {
            if i == 0 || i + 1 == points.len() {
                continue;
            }
            let d = p.dist(*q);
            if d <= max_dist && best.as_ref().map(|b| d < b.1).unwrap_or(true) {
                best = Some((i, d));
            }
        }
        best.map(|b| b.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::geom::Point;

    #[test]
    fn drag_deadzone_keeps_route() {
        let mut d = RouteDrag::new(
            vec![Point::new(0.0, 0.0), Point::new(0.0, 100.0), Point::new(100.0, 100.0)],
            Grab::Segment { idx: 1, horizontal: true },
            Point::new(50.0, 100.0),
            5.0,
        );
        let r = d.update(Point::new(52.0, 102.0), 20.0);
        assert_eq!(r.len(), 3);
        assert!(!d.started);
    }

    #[test]
    fn drag_segment_moves_perpendicular_and_stays_orthogonal() {
        let mut d = RouteDrag::new(
            vec![Point::new(0.0, 0.0), Point::new(0.0, 100.0), Point::new(100.0, 100.0)],
            Grab::Segment { idx: 1, horizontal: true },
            Point::new(50.0, 100.0),
            5.0,
        );
        let r = d.update(Point::new(50.0, 160.0), 20.0);
        assert!(d.started);
        assert!(r.windows(2).all(|w| (w[0].x - w[1].x).abs() < 0.01 || (w[0].y - w[1].y).abs() < 0.01));
        assert!(r.iter().any(|p| (p.y - 160.0).abs() < 0.01), "段应平移到 y=160：{r:?}");
    }

    #[test]
    fn drag_corner_moves_both_axes_with_elbow() {
        let mut d = RouteDrag::new(
            vec![Point::new(0.0, 0.0), Point::new(0.0, 100.0), Point::new(100.0, 100.0)],
            Grab::Corner { idx: 1 },
            Point::new(0.0, 100.0),
            5.0,
        );
        let r = d.update(Point::new(60.0, 140.0), 20.0);
        assert!(r.iter().any(|p| p.approx(Point::new(60.0, 140.0), 0.01)), "拐点应移动到光标：{r:?}");
        assert!(r.windows(2).all(|w| (w[0].x - w[1].x).abs() < 0.01 || (w[0].y - w[1].y).abs() < 0.01));
    }

    #[test]
    fn reanchor_keeps_endpoints_on_pins_and_orthogonal() {
        let ok = |r: &[Point]| r.windows(2).all(|w| (w[0].x - w[1].x).abs() < 0.01 || (w[0].y - w[1].y).abs() < 0.01);
        // L 形：起点下移 20
        let l = vec![Point::new(0.0, 0.0), Point::new(100.0, 0.0), Point::new(100.0, 100.0)];
        let r = RouteEditor::reanchor(&l, Point::new(0.0, 20.0), Point::new(100.0, 100.0), false);
        assert_eq!(r, vec![Point::new(0.0, 20.0), Point::new(100.0, 20.0), Point::new(100.0, 100.0)]);
        // 4 点 Z 形：两端都移动，中间竖段保持 x=50
        let z = vec![Point::new(0.0, 0.0), Point::new(50.0, 0.0), Point::new(50.0, 100.0), Point::new(120.0, 100.0)];
        let (a, b) = (Point::new(40.0, 40.0), Point::new(160.0, 140.0));
        let r = RouteEditor::reanchor(&z, a, b, false);
        assert!(r[0].approx(a, 0.01) && r.last().unwrap().approx(b, 0.01), "{r:?}");
        assert!(ok(&r), "{r:?}");
        assert!(r.iter().any(|p| (p.x - 50.0).abs() < 0.01), "中间段应保留：{r:?}");
        // 两点直线 → 补肘点
        let r = RouteEditor::reanchor(&[Point::new(0.0, 0.0), Point::new(100.0, 0.0)], Point::new(0.0, 0.0), Point::new(100.0, 40.0), false);
        assert!(ok(&r) && r.last().unwrap().approx(Point::new(100.0, 40.0), 0.01), "{r:?}");
        // 45°：只换端点
        let d = vec![Point::new(0.0, 0.0), Point::new(40.0, 40.0), Point::new(100.0, 40.0)];
        let r = RouteEditor::reanchor(&d, Point::new(10.0, 0.0), Point::new(100.0, 40.0), true);
        assert_eq!(r[1], Point::new(40.0, 40.0));
        assert_eq!(r[0], Point::new(10.0, 0.0));
    }

    /// 拖首/末段：端点必须留在引脚上（补正交肘点），不能跟着段一起离开引脚。
    #[test]
    fn drag_first_or_last_segment_keeps_endpoints_on_pins() {
        let ok = |r: &[Point]| r.windows(2).all(|w| (w[0].x - w[1].x).abs() < 0.01 || (w[0].y - w[1].y).abs() < 0.01);
        let l = vec![Point::new(0.0, 0.0), Point::new(100.0, 0.0), Point::new(100.0, 100.0)];
        let (a, b) = (l[0], l[2]);
        // 首段（水平）下移 40
        let mut d = RouteDrag::new(l.clone(), Grab::Segment { idx: 0, horizontal: true }, Point::new(50.0, 0.0), 0.0);
        let r = d.update(Point::new(50.0, 40.0), 20.0);
        assert!(r[0].approx(a, 0.01) && r.last().unwrap().approx(b, 0.01), "端点应留在引脚：{r:?}");
        assert!(ok(&r), "{r:?}");
        assert!(r.iter().any(|p| (p.y - 40.0).abs() < 0.01), "段应平移到 y=40：{r:?}");
        // 末段（竖直）右移 60
        let mut d = RouteDrag::new(l.clone(), Grab::Segment { idx: 1, horizontal: false }, Point::new(100.0, 50.0), 0.0);
        let r = d.update(Point::new(160.0, 50.0), 20.0);
        assert!(r[0].approx(a, 0.01) && r.last().unwrap().approx(b, 0.01), "端点应留在引脚：{r:?}");
        assert!(ok(&r), "{r:?}");
        assert!(r.iter().any(|p| (p.x - 160.0).abs() < 0.01), "段应平移到 x=160：{r:?}");
        // 两点直线（唯一段同时是首段和末段）
        let s = vec![Point::new(0.0, 0.0), Point::new(100.0, 0.0)];
        let mut d = RouteDrag::new(s.clone(), Grab::Segment { idx: 0, horizontal: true }, Point::new(50.0, 0.0), 0.0);
        let r = d.update(Point::new(50.0, -40.0), 20.0);
        assert!(r[0].approx(s[0], 0.01) && r.last().unwrap().approx(s[1], 0.01), "{r:?}");
        assert!(ok(&r) && r.iter().any(|p| (p.y + 40.0).abs() < 0.01), "{r:?}");
    }

    #[test]
    fn insert_and_remove_bend() {
        let pts = vec![Point::new(0.0, 0.0), Point::new(100.0, 0.0)];
        let with = RouteEditor::insert_bend(&pts, 0);
        assert_eq!(with.len(), 3);
        let back = RouteEditor::remove_bend(&with, 1);
        assert_eq!(back.len(), 2);
    }
}
