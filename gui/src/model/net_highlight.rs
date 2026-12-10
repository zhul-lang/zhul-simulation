//! 网络高亮联动（P1）：选中网时，画布引脚环 / 网络标签 / 波形行同步高亮。
//!
//! 本模块只做纯数据推导（不依赖 GPUI）：给定选中网集合，列出这些网的全部引脚世界坐标。
//! 绘制在 `render/prim.rs::build_overlay_prims`（引脚环），标签与波形行用 `Editor::net_highlighted` 判定。

use crate::model::{Library, Scene};

/// 选中网的全部引脚：`(网名, 引脚引用, 世界坐标)`。
///
/// * 顺序：按 `nets` 参数顺序，再按网表内引用顺序（确定性，便于测试）；
/// * 不存在的网、找不到元件或引脚的引用直接跳过（悬空/脏引用不应让高亮崩溃）；
/// * 元件无组件包时用内置 MCU 方块符号兜底（与 `routing::scene_segments` 一致）。
pub fn net_pin_points(scene: &Scene, lib: &Library, nets: &[String]) -> Vec<(String, String, (f32, f32))> {
    let scale = scene.sheet.scale();
    // 元件 id → 下标：大场景全选网时避免 O(引用 × 元件) 线性查找（同 id 取第一个，与原 find 语义一致）
    let mut by_id: std::collections::HashMap<&str, usize> = std::collections::HashMap::with_capacity(scene.elements.len());
    for (i, e) in scene.elements.iter().enumerate() {
        by_id.entry(e.id.as_str()).or_insert(i);
    }
    let mut out = Vec::new();
    for net in nets {
        let Some(refs) = scene.nets.get(net) else { continue };
        for r in refs {
            let Some((id, pin)) = r.split_once('.') else { continue };
            let Some(el) = by_id.get(id).map(|&i| &scene.elements[i]) else { continue };
            let sym: std::borrow::Cow<'_, crate::model::Symbol> = match lib.symbol_ref(el) {
                Some(s) => std::borrow::Cow::Borrowed(s),
                None => std::borrow::Cow::Owned(crate::model::library::builtin_mcu_symbol(&el.id)),
            };
            if let Some(p) = el.pin_world(&sym, pin, scale) {
                out.push((net.clone(), r.clone(), p));
            }
        }
    }
    out
}
