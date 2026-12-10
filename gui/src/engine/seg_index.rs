//! 线段均匀网格空间索引：按包围盒把线段下标装桶，视口查询返回**升序**候选下标。
//!
//! 升序 = 与原始线性遍历同序，调用方再做精确可见判定后输出与全量扫描逐项一致。
//! 两种退化路径保证正确性：跨格过多的长线段进 `huge`（每次都作为候选）；
//! 查询区域跨格过多（极度缩小）时返回 `None`，调用方回退线性扫描。

use std::collections::HashMap;

use super::geom::Rect;

/// 单条线段最多登记的格子数；超过则进 `huge` 列表。
const MAX_CELLS_PER_ITEM: i64 = 256;
/// 单次查询最多遍历的格子数；超过返回 `None`（回退线性扫描更快）。
const MAX_QUERY_CELLS: i64 = 4096;

pub struct SegIndex {
    cell: f32,
    cells: HashMap<(i32, i32), Vec<u32>>,
    huge: Vec<u32>,
    len: usize,
}

impl SegIndex {
    pub fn build(boxes: impl IntoIterator<Item = Rect>, cell: f32) -> Self {
        let cell = if cell.is_finite() { cell.max(8.0) } else { 64.0 };
        let mut s = Self { cell, cells: HashMap::new(), huge: Vec::new(), len: 0 };
        for (i, r) in boxes.into_iter().enumerate() {
            s.len = i + 1;
            let (cx0, cy0) = s.cell_of(r.x0.min(r.x1), r.y0.min(r.y1));
            let (cx1, cy1) = s.cell_of(r.x0.max(r.x1), r.y0.max(r.y1));
            let n = (cx1 as i64 - cx0 as i64 + 1) * (cy1 as i64 - cy0 as i64 + 1);
            if n > MAX_CELLS_PER_ITEM {
                s.huge.push(i as u32);
                continue;
            }
            for cx in cx0..=cx1 {
                for cy in cy0..=cy1 {
                    s.cells.entry((cx, cy)).or_default().push(i as u32);
                }
            }
        }
        s
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    fn cell_of(&self, x: f32, y: f32) -> (i32, i32) {
        ((x / self.cell).floor() as i32, (y / self.cell).floor() as i32)
    }

    /// 包围盒可能与 `area` 相交的线段下标（升序去重，是精确结果的超集）；`None` = 请线性扫描。
    pub fn candidates(&self, area: Rect) -> Option<Vec<usize>> {
        let (cx0, cy0) = self.cell_of(area.x0.min(area.x1), area.y0.min(area.y1));
        let (cx1, cy1) = self.cell_of(area.x0.max(area.x1), area.y0.max(area.y1));
        let n = (cx1 as i64 - cx0 as i64 + 1) * (cy1 as i64 - cy0 as i64 + 1);
        if n > MAX_QUERY_CELLS {
            return None;
        }
        let mut v: Vec<u32> = self.huge.clone();
        for cx in cx0..=cx1 {
            for cy in cy0..=cy1 {
                if let Some(ids) = self.cells.get(&(cx, cy)) {
                    v.extend_from_slice(ids);
                }
            }
        }
        v.sort_unstable();
        v.dedup();
        Some(v.into_iter().map(|i| i as usize).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn boxes() -> Vec<Rect> {
        let mut v = Vec::new();
        for i in 0..400 {
            let x = (i % 20) as f32 * 37.0 - 200.0;
            let y = (i / 20) as f32 * 41.0 - 300.0;
            v.push(if i % 2 == 0 { Rect::new(x, y, x + 55.0, y) } else { Rect::new(x, y, x, y + 70.0) });
        }
        v.push(Rect::new(-50000.0, 10.0, 50000.0, 10.0)); // 超长线段 → huge
        v
    }

    #[test]
    fn candidates_are_sorted_superset_of_exact_hits() {
        let b = boxes();
        let idx = SegIndex::build(b.iter().copied(), 64.0);
        assert_eq!(idx.len(), b.len());
        for area in [Rect::new(-100.0, -100.0, 120.0, 90.0), Rect::new(300.0, 200.0, 301.0, 201.0), Rect::new(-9000.0, 5.0, -8000.0, 15.0)] {
            let c = idx.candidates(area).expect("小区域应走索引");
            assert!(c.windows(2).all(|w| w[0] < w[1]), "候选必须严格升序");
            for (i, r) in b.iter().enumerate() {
                let hit = r.x1 >= area.x0 && r.x0 <= area.x1 && r.y1 >= area.y0 && r.y0 <= area.y1;
                if hit {
                    assert!(c.contains(&i), "相交线段 {i} 不能漏掉");
                }
            }
        }
    }

    #[test]
    fn huge_query_falls_back_to_scan() {
        let idx = SegIndex::build(boxes(), 8.0);
        assert!(idx.candidates(Rect::new(-1.0e6, -1.0e6, 1.0e6, 1.0e6)).is_none());
    }
}
