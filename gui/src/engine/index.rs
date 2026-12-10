//! 均匀网格空间索引：矩形障碍查询（R-tree 的轻量替代）。

use std::collections::HashMap;

use super::geom::Rect;

pub struct RectIndex {
    cell: f32,
    cells: HashMap<(i32, i32), Vec<usize>>,
    rects: Vec<(String, Rect)>,
}

impl RectIndex {
    pub fn new(cell: f32) -> Self {
        Self { cell: cell.max(8.0), cells: HashMap::new(), rects: Vec::new() }
    }

    pub fn insert(&mut self, id: impl Into<String>, r: Rect) {
        let idx = self.rects.len();
        self.rects.push((id.into(), r));
        let (cx0, cy0) = self.cell_of(r.x0, r.y0);
        let (cx1, cy1) = self.cell_of(r.x1, r.y1);
        for cx in cx0..=cx1 {
            for cy in cy0..=cy1 {
                self.cells.entry((cx, cy)).or_default().push(idx);
            }
        }
    }

    pub fn len(&self) -> usize {
        self.rects.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rects.is_empty()
    }

    fn cell_of(&self, x: f32, y: f32) -> (i32, i32) {
        ((x / self.cell).floor() as i32, (y / self.cell).floor() as i32)
    }

    /// 与给定矩形相交的障碍（去重；排除给定 id）。
    pub fn query(&self, area: Rect, exclude: &[&str]) -> Vec<(&str, Rect)> {
        let (cx0, cy0) = self.cell_of(area.x0, area.y0);
        let (cx1, cy1) = self.cell_of(area.x1, area.y1);
        let mut seen = std::collections::HashSet::new();
        let mut out = Vec::new();
        for cx in cx0..=cx1 {
            for cy in cy0..=cy1 {
                if let Some(ids) = self.cells.get(&(cx, cy)) {
                    for &i in ids {
                        if !seen.insert(i) {
                            continue;
                        }
                        let (id, r) = &self.rects[i];
                        if exclude.contains(&id.as_str()) {
                            continue;
                        }
                        if r.intersects(area) {
                            out.push((id.as_str(), *r));
                        }
                    }
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_only_returns_intersecting() {
        let mut idx = RectIndex::new(50.0);
        idx.insert("A", Rect::new(0.0, 0.0, 40.0, 40.0));
        idx.insert("B", Rect::new(500.0, 500.0, 540.0, 540.0));
        let hits = idx.query(Rect::new(-10.0, -10.0, 60.0, 60.0), &[]);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].0, "A");
        let none = idx.query(Rect::new(200.0, 200.0, 260.0, 260.0), &[]);
        assert!(none.is_empty());
    }
}
