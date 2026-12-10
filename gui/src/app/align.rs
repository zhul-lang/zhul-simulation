//! 对齐/分布（纯函数）：输入每个对象的位置与包围盒尺寸，输出新位置。
//!
//! 与 UI 解耦：`ui` 只负责把菜单动作翻译成 `Align`/`Distribute` 调用。

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Align {
    Left,
    CenterX,
    Right,
    Top,
    CenterY,
    Bottom,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Distribute {
    Horizontal,
    Vertical,
}

/// 位置 + 尺寸（宽高）。
pub type Item = ((f32, f32), (f32, f32));

fn extents(items: &[Item]) -> (f32, f32, f32, f32) {
    let mut x0 = f32::INFINITY;
    let mut y0 = f32::INFINITY;
    let mut x1 = f32::NEG_INFINITY;
    let mut y1 = f32::NEG_INFINITY;
    for ((x, y), (w, h)) in items {
        x0 = x0.min(*x);
        y0 = y0.min(*y);
        x1 = x1.max(x + w);
        y1 = y1.max(y + h);
    }
    (x0, y0, x1, y1)
}

pub fn align(items: &[Item], a: Align) -> Vec<(f32, f32)> {
    if items.is_empty() {
        return Vec::new();
    }
    let (x0, y0, x1, y1) = extents(items);
    items
        .iter()
        .map(|((x, y), (w, h))| match a {
            Align::Left => (x0, *y),
            Align::CenterX => ((x0 + x1) / 2.0 - w / 2.0, *y),
            Align::Right => (x1 - w, *y),
            Align::Top => (*x, y0),
            Align::CenterY => (*x, (y0 + y1) / 2.0 - h / 2.0),
            Align::Bottom => (*x, y1 - h),
        })
        .collect()
}

/// 等距分布：保持首尾不动，中间对象按中心均匀分布。
pub fn distribute(items: &[Item], d: Distribute) -> Vec<(f32, f32)> {
    let n = items.len();
    if n < 3 {
        return items.iter().map(|(p, _)| *p).collect();
    }
    let horizontal = d == Distribute::Horizontal;
    let center = |i: usize| if horizontal { items[i].0 .0 + items[i].1 .0 / 2.0 } else { items[i].0 .1 + items[i].1 .1 / 2.0 };
    // 按中心排序，但返回顺序与输入一致
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|a, b| center(*a).total_cmp(&center(*b)));
    let first = center(order[0]);
    let last = center(order[n - 1]);
    let step = (last - first) / (n - 1) as f32;
    let mut out: Vec<(f32, f32)> = items.iter().map(|(p, _)| *p).collect();
    for (rank, &idx) in order.iter().enumerate().skip(1).take(n - 2) {
        let target = first + step * rank as f32;
        let (w, h) = items[idx].1;
        if horizontal {
            out[idx].0 = target - w / 2.0;
        } else {
            out[idx].1 = target - h / 2.0;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items() -> Vec<Item> {
        vec![
            ((0.0, 0.0), (20.0, 10.0)),
            ((100.0, 50.0), (20.0, 10.0)),
            ((40.0, 90.0), (20.0, 10.0)),
        ]
    }

    #[test]
    fn align_left_and_right() {
        let out = align(&items(), Align::Left);
        assert!(out.iter().all(|(x, _)| (*x - 0.0).abs() < 1e-3));
        let out = align(&items(), Align::Right);
        assert!(out.iter().all(|(x, _)| (*x - 100.0).abs() < 1e-3));
    }

    #[test]
    fn align_vertical_center() {
        let out = align(&items(), Align::CenterY);
        // 包围盒 y 0..100 → 中心 50，高 10 → y = 45
        assert!(out.iter().all(|(_, y)| (*y - 45.0).abs() < 1e-3));
    }

    #[test]
    fn distribute_keeps_ends_and_centers() {
        let out = distribute(&items(), Distribute::Horizontal);
        assert_eq!(out[0], (0.0, 0.0));
        assert_eq!(out[1], (100.0, 50.0));
        // 中间对象中心 60 → 目标 60 → x=50
        assert!((out[2].0 - 50.0).abs() < 1e-3, "{out:?}");
        let out = distribute(&items(), Distribute::Vertical);
        assert_eq!(out[0], (0.0, 0.0));
    }
}
