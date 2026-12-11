//! 叠加层文字避让（纯几何，与渲染/GPUI 解耦）。
//!
//! 规则：`fixed` 的盒子（网名标签：可点击重命名、命中测试按其位置判定）保持原位；
//! 其余按输入顺序贪心放置——与已放置的盒子相交时，依次尝试候选偏移，取第一个不相交的；
//! 全部候选都冲突则保持原位（宁可重叠也不乱飞）。不冲突的文字位置完全不变。

/// 文字包围盒估算（与命中测试 `net_label_at` 一致）：宽 = 字符数 × 7 + 8，高 = 16。
pub fn text_box(x: f32, y: f32, txt: &str) -> (f32, f32, f32, f32) {
    (x, y, x + txt.chars().count() as f32 * 7.0 + 8.0, y + 16.0)
}

pub fn overlaps(a: (f32, f32, f32, f32), b: (f32, f32, f32, f32)) -> bool {
    a.0 < b.2 && b.0 < a.2 && a.1 < b.3 && b.1 < a.3
}

/// 候选偏移（屏幕像素）：先上下错开一行，再两行，最后左右。
const CANDIDATES: [(f32, f32); 8] =
    [(0.0, -16.0), (0.0, 16.0), (0.0, -32.0), (0.0, 32.0), (-40.0, 0.0), (40.0, 0.0), (-40.0, -16.0), (40.0, 16.0)];

/// 返回每个盒子的偏移量 (dx, dy)。
pub fn resolve(boxes: &[(f32, f32, f32, f32)], fixed: &[bool]) -> Vec<(f32, f32)> {
    let mut offsets = vec![(0.0_f32, 0.0_f32); boxes.len()];
    let mut placed: Vec<(f32, f32, f32, f32)> = boxes.iter().zip(fixed).filter(|(_, f)| **f).map(|(b, _)| *b).collect();
    let shift = |b: (f32, f32, f32, f32), d: (f32, f32)| (b.0 + d.0, b.1 + d.1, b.2 + d.0, b.3 + d.1);
    for (i, b) in boxes.iter().enumerate() {
        if fixed[i] {
            continue;
        }
        let free = |c: (f32, f32, f32, f32), placed: &[(f32, f32, f32, f32)]| !placed.iter().any(|p| overlaps(c, *p));
        let d = if free(*b, &placed) {
            (0.0, 0.0)
        } else {
            CANDIDATES.iter().copied().find(|d| free(shift(*b, *d), &placed)).unwrap_or((0.0, 0.0))
        };
        offsets[i] = d;
        placed.push(shift(*b, d));
    }
    offsets
}

/// 世界坐标线段 `(起点, 终点)`：网名锚点沿走线找空白处时使用。
///
/// 单独起别名是为了满足 clippy `type_complexity`（嵌套元组过深），同时让签名一眼能读出含义；
/// 与 `model/routing.rs` 线段的 `a`/`b` 字段一一对应，调用方按 `(s.a, s.b)` 构造即可。
pub type WSeg = ((f32, f32), (f32, f32));

/// 把任意世界坐标点 `p` 投影到 `segs`（所属网的走线线段）上的最近点，保证标签严格长在线上。
pub fn project_onto_segs(p: (f32, f32), segs: &[WSeg]) -> Option<(f32, f32)> {
    let mut best: Option<(f32, (f32, f32))> = None;
    for &(a, b) in segs {
        let dx = b.0 - a.0;
        let dy = b.1 - a.1;
        let len2 = dx * dx + dy * dy;
        let proj = if len2 < 1e-6 {
            a
        } else {
            let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len2).clamp(0.0, 1.0);
            (a.0 + dx * t, a.1 + dy * t)
        };
        let d2 = (p.0 - proj.0).powi(2) + (p.1 - proj.1).powi(2);
        if best.map(|(bd, _)| d2 < bd).unwrap_or(true) {
            best = Some((d2, proj));
        }
    }
    best.map(|(_, q)| q)
}

/// 网名标签锚点（世界坐标）：**严格贴在所属网的实际导线上**，且尽量避开元件包围盒。
///
/// * 若 `default` 本身已落在该网某条导线上（距离 ≤ 2px）且不在任何元件盒内，保留 `default`；
/// * 否则沿该网实际走线 `segs` 找最优位置：优先选较长的水平段，按长度从长到短依次尝试
///   1/2、1/3、2/3、1/4、3/4 处，返回第一个不在元件包围盒（外扩 `pad`）内的点；
/// * 若全部候选都在元件内，退回最长段中点（仍然贴在线上）；仅当 `segs` 为空时退回 `default`。
pub fn net_label_anchor(
    default: (f32, f32),
    segs: &[WSeg],
    boxes: &[(f32, f32, f32, f32)],
    pad: f32,
) -> (f32, f32) {
    let inside = |p: (f32, f32)| boxes.iter().any(|b| p.0 > b.0 - pad && p.0 < b.2 + pad && p.1 > b.1 - pad && p.1 < b.3 + pad);
    if !inside(default) {
        if let Some(proj) = project_onto_segs(default, segs) {
            let d2 = (default.0 - proj.0).powi(2) + (default.1 - proj.1).powi(2);
            if d2 <= 4.0 {
                return default;
            }
        }
    }
    if segs.is_empty() {
        return default;
    }
    // 长线段优先，且水平段略微加权（横向标签胶囊长在横线上更清晰）
    let mut order: Vec<&WSeg> = segs.iter().collect();
    let score = |s: &WSeg| {
        let dx = (s.0 .0 - s.1 .0).abs();
        let dy = (s.0 .1 - s.1 .1).abs();
        let len = dx + dy;
        if dy < 0.5 && dx >= 40.0 { len * 1.15 } else { len }
    };
    order.sort_by(|a, b| score(b).total_cmp(&score(a)));
    for (a, b) in &order {
        for f in [0.5_f32, 1.0 / 3.0, 2.0 / 3.0, 0.25, 0.75] {
            let p = (a.0 + (b.0 - a.0) * f, a.1 + (b.1 - a.1) * f);
            if !inside(p) {
                return p;
            }
        }
    }
    // 全在元件内时仍尽量落在该网最长段上，除非 default 本身就是唯一参考
    if let Some((a, b)) = order.first() {
        if !inside(default) {
            return default;
        }
        return ((a.0 + b.0) * 0.5, (a.1 + b.1) * 0.5);
    }
    default
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn non_overlapping_labels_do_not_move() {
        let boxes = vec![text_box(0.0, 0.0, "R1"), text_box(100.0, 0.0, "R2"), text_box(0.0, 40.0, "3.30 V")];
        assert_eq!(resolve(&boxes, &[false, false, false]), vec![(0.0, 0.0); 3]);
    }

    #[test]
    fn fixed_labels_stay_and_others_are_pushed_clear() {
        // 第 0 个（网名，固定）与第 1、2 个相互重叠
        let boxes = vec![text_box(10.0, 10.0, "LED_K"), text_box(12.0, 12.0, "U1"), text_box(8.0, 10.0, "P3.4 0.089 V low")];
        let fixed = [true, false, false];
        let off = resolve(&boxes, &fixed);
        assert_eq!(off[0], (0.0, 0.0), "固定标签不应移动");
        let moved: Vec<_> = boxes.iter().zip(&off).map(|(b, d)| (b.0 + d.0, b.1 + d.1, b.2 + d.0, b.3 + d.1)).collect();
        for i in 0..moved.len() {
            for j in i + 1..moved.len() {
                assert!(!overlaps(moved[i], moved[j]), "避让后 {i} 与 {j} 仍重叠：{moved:?}");
            }
        }
    }

    #[test]
    fn anchor_keeps_default_when_clear() {
        let boxes = [(100.0, 100.0, 200.0, 200.0)];
        assert_eq!(net_label_anchor((10.0, 10.0), &[((0.0, 10.0), (300.0, 10.0))], &boxes, 4.0), (10.0, 10.0));
    }

    #[test]
    fn anchor_moves_onto_wire_outside_elements() {
        // 默认点 (150,150) 落在元件里；网走线是 y=300 的长横线 + 进出元件的竖线
        let boxes = [(100.0, 100.0, 200.0, 200.0)];
        let segs = [((150.0, 150.0), (150.0, 300.0)), ((150.0, 300.0), (600.0, 300.0))];
        let p = net_label_anchor((150.0, 150.0), &segs, &boxes, 4.0);
        assert_eq!(p, (375.0, 300.0), "应取最长段中点");
    }

    #[test]
    fn anchor_stays_on_wire_when_wire_fully_covered() {
        let boxes = [(0.0, 0.0, 400.0, 400.0)];
        let segs = [((10.0, 10.0), (300.0, 10.0))];
        // 线完全被元件覆盖时仍然贴在线上（取最长段中点），绝不悬空
        assert_eq!(net_label_anchor((50.0, 50.0), &segs, &boxes, 4.0), (155.0, 10.0));
    }

    #[test]
    fn project_snaps_to_nearest_wire_point() {
        let segs = [((0.0, 0.0), (100.0, 0.0)), ((100.0, 0.0), (100.0, 80.0))];
        assert_eq!(project_onto_segs((40.0, 25.0), &segs), Some((40.0, 0.0)));
        assert_eq!(project_onto_segs((130.0, 60.0), &segs), Some((100.0, 60.0)));
        assert_eq!(project_onto_segs((500.0, -40.0), &segs), Some((100.0, 0.0)));
    }
}
