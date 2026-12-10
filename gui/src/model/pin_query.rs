//! 引脚命中查询（纯逻辑，不依赖 GPUI）：全场景引脚世界坐标表 + 线性 / 空间索引两版最近引脚查询。
//!
//! 索引版候选按升序遍历、"严格更近才替换"，结果（含并列取先出现者）与线性版逐点一致。

use crate::model::{Library, Scene};

/// 一个引脚的世界坐标：(元件下标, 引脚 id, 位置)。
#[derive(Clone, Debug, PartialEq)]
pub struct PinPos {
    pub el: usize,
    pub pin: String,
    pub pos: (f32, f32),
}

/// 全场景引脚表：按元件顺序、符号内引脚顺序展开（与原 `pin_at` 遍历顺序一致）。
pub fn scene_pins(scene: &Scene, lib: &Library) -> Vec<PinPos> {
    let scale = scene.sheet.scale();
    let mut out = Vec::new();
    for (i, el) in scene.elements.iter().enumerate() {
        let owned;
        let sym = match lib.symbol_ref(el) {
            Some(s) => s,
            None => {
                owned = crate::model::library::builtin_mcu_symbol(&el.id);
                &owned
            }
        };
        for p in &sym.pins {
            out.push(PinPos { el: i, pin: p.id.clone(), pos: el.to_world(p.at, scale) });
        }
    }
    out
}

/// 引脚点索引（退化为点的包围盒；下标与 `pins` 一一对应）。
pub fn index_pins(pins: &[PinPos]) -> crate::engine::SegIndex {
    crate::engine::SegIndex::build(pins.iter().map(|p| crate::engine::Rect::new(p.pos.0, p.pos.1, p.pos.0, p.pos.1)), 64.0)
}

fn dist(a: (f32, f32), b: (f32, f32)) -> f32 {
    ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt()
}

/// 线性版：距 `p` 不超过 `tol` 的最近引脚。
pub fn pin_at(pins: &[PinPos], p: (f32, f32), tol: f32) -> Option<&PinPos> {
    let mut best: Option<(f32, &PinPos)> = None;
    for q in pins {
        let d = dist(q.pos, p);
        if d <= tol && best.map(|b| d < b.0).unwrap_or(true) {
            best = Some((d, q));
        }
    }
    best.map(|(_, q)| q)
}

/// 索引版；索引与 `pins` 不同源、容差非有限或查询区域过大时回退线性扫描。
pub fn pin_at_indexed<'a>(pins: &'a [PinPos], ix: &crate::engine::SegIndex, p: (f32, f32), tol: f32) -> Option<&'a PinPos> {
    if ix.len() != pins.len() || !tol.is_finite() {
        return pin_at(pins, p, tol);
    }
    let area = crate::engine::Rect::new(p.0 - tol, p.1 - tol, p.0 + tol, p.1 + tol);
    let Some(cand) = ix.candidates(area) else {
        return pin_at(pins, p, tol);
    };
    let mut best: Option<(f32, &PinPos)> = None;
    for i in cand {
        let q = &pins[i];
        let d = dist(q.pos, p);
        if d <= tol && best.map(|b| d < b.0).unwrap_or(true) {
            best = Some((d, q));
        }
    }
    best.map(|(_, q)| q)
}
