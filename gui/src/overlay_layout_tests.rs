//! 叠加层文字不重叠：元件名 / 仿真读数 / MCU 引脚读数 / 网名，两两包围盒不相交。
//! 文本盒估算与命中测试 `net_label_at` 一致：宽 = 字符数 × 7 + 8，高 = 16。

use gpui_kit::TestAppContext;

use crate::ui_tests::open;

use crate::render::label_layout::{overlaps, text_box};

#[gpui_kit::test]
fn overlay_labels_do_not_overlap_on_default_scene(cx: &mut TestAppContext) {
    let (editor, vcx) = open(cx);
    let labels = editor.read_with(&vcx, |e, _| e.overlay_labels_with_net());
    let boxes: Vec<(String, (f32, f32, f32, f32))> =
        labels.iter().map(|(x, y, txt, ..)| (txt.clone(), text_box(*x, *y, txt))).collect();
    let mut bad = Vec::new();
    for i in 0..boxes.len() {
        for j in i + 1..boxes.len() {
            if overlaps(boxes[i].1, boxes[j].1) {
                bad.push(format!("{:?} × {:?}", boxes[i].0, boxes[j].0));
            }
        }
    }
    assert!(bad.is_empty(), "叠加文字重叠 {} 对：\n{}", bad.len(), bad.join("\n"));
}
