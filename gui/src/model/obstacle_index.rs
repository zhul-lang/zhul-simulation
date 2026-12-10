//! 路由障碍空间索引（从 `routing.rs` 拆出，行为不变）：按 x 分桶查询候选障碍，再逐条精确判定。

use crate::model::routing::Obstacle;

/// 障碍物空间索引：按 x 分桶（桶宽 200），查询时只取覆盖区间内的候选。
///
/// 先查候选再逐条精确判定；B 树桶保持确定性顺序。
pub struct ObstacleIndex<'a> {
    list: Vec<Obstacle<'a>>,
    cells: std::collections::BTreeMap<i32, Vec<usize>>,
    pub max_bottom: f32,
    cell: f32,
}

impl<'a> ObstacleIndex<'a> {
    pub fn new(obstacles: &[Obstacle<'a>]) -> Self {
        let cell = 200.0_f32;
        let mut cells: std::collections::BTreeMap<i32, Vec<usize>> = std::collections::BTreeMap::new();
        let mut max_bottom = f32::NEG_INFINITY;
        for (i, (_, bb)) in obstacles.iter().enumerate() {
            let b0 = (bb.0 / cell).floor() as i32;
            let b1 = (bb.2 / cell).floor() as i32;
            for b in b0..=b1 {
                cells.entry(b).or_default().push(i);
            }
            max_bottom = max_bottom.max(bb.3);
        }
        Self { list: obstacles.to_vec(), cells, max_bottom, cell }
    }

    /// 路径是否穿过障碍（按 x 分桶查询，无逐段分配；跳过两端元件）。
    pub fn hits(&self, path: &[(f32, f32)], skip_a: &str, skip_b: &str) -> bool {
        let pad = 2.0;
        for w in path.windows(2) {
            let ((x0, y0), (x1, y1)) = (w[0], w[1]);
            let (lo_x, hi_x) = (x0.min(x1), x0.max(x1));
            let b0 = (lo_x / self.cell).floor() as i32;
            let b1 = (hi_x / self.cell).floor() as i32;
            for b in b0..=b1 {
                let Some(indices) = self.cells.get(&b) else { continue };
                for &i in indices {
                    let (id, bb) = self.list[i];
                    if id == skip_a || id == skip_b {
                        continue;
                    }
                    let (ox0, oy0, ox1, oy1) = (bb.0 - pad, bb.1 - pad, bb.2 + pad, bb.3 + pad);
                    if (y0 - y1).abs() < 0.5 {
                        if y0 > oy0 && y0 < oy1 && hi_x > ox0 && lo_x < ox1 {
                            return true;
                        }
                    } else {
                        let (lo_y, hi_y) = (y0.min(y1), y0.max(y1));
                        if x0 > ox0 && x0 < ox1 && hi_y > oy0 && lo_y < oy1 {
                            return true;
                        }
                    }
                }
            }
        }
        false
    }
}
