//! 画布标尺：上/左刻度与分隔线（Prim 指令）。

use gpui_kit::rgb;

use crate::render::prim::Prim;
use crate::theme as t;
// ── 标尺 ────────────────────────────────────────────────────────────
pub fn ruler_prims(cam: (f32, f32), zoom: f32) -> Vec<Prim> {
    let mut out = Vec::new();
    let cx0 = t::canvas_x();
    let cy0 = t::canvas_y();
    let cw = t::canvas_w();
    let ch = t::canvas_h();
    // 背景条
    out.push(Prim::Rect { x: cx0, y: cy0, w: cw, h: t::RULER, color: rgb(t::BG1()) });
    out.push(Prim::Rect { x: cx0, y: cy0, w: t::RULER, h: ch, color: rgb(t::BG1()) });
    // 主刻度间隔：>=60px
    let mut step = 10.0f32;
    while step * zoom < 60.0 {
        step *= 2.0;
    }
    let origin_x = t::canvas_x() + t::RULER;
    let origin_y = t::canvas_y() + t::RULER;
    let w0 = (cx0 - origin_x) / zoom + cam.0;
    let w1 = (cx0 + cw - origin_x) / zoom + cam.0;
    let mut v = (w0 / step).floor() * step;
    while v < w1 {
        let sx = origin_x + (v - cam.0) * zoom;
        out.push(Prim::Stroke { pts: vec![(sx, cy0 + t::RULER - 5.0), (sx, cy0 + t::RULER)], w: 1.0, color: rgb(t::LINE2()), dashed: false, closed: false });
        if (v / step).round() as i64 % 2 == 0 {
            out.push(Prim::Text { x: sx + 3.0, y: cy0 + t::RULER - 5.0, size: t::FS_XS, color: rgb(t::TEXT2()), text: format!("{v:.0}") });
        }
        v += step;
    }
    let h0 = (cy0 - origin_y) / zoom + cam.1;
    let h1 = (cy0 + ch - origin_y) / zoom + cam.1;
    let mut v = (h0 / step).floor() * step;
    while v < h1 {
        let sy = origin_y + (v - cam.1) * zoom;
        out.push(Prim::Stroke { pts: vec![(cx0 + t::RULER - 5.0, sy), (cx0 + t::RULER, sy)], w: 1.0, color: rgb(t::LINE2()), dashed: false, closed: false });
        if (v / step).round() as i64 % 2 == 0 {
            out.push(Prim::Text { x: cx0 + 2.0, y: sy + 10.0, size: t::FS_XS, color: rgb(t::TEXT2()), text: format!("{v:.0}") });
        }
        v += step;
    }
    // 分隔线
    out.push(Prim::Stroke { pts: vec![(cx0, cy0 + t::RULER), (cx0 + cw, cy0 + t::RULER)], w: 1.0, color: rgb(t::LINE2()), dashed: false, closed: false });
    out.push(Prim::Stroke { pts: vec![(cx0 + t::RULER, cy0), (cx0 + t::RULER, cy0 + ch)], w: 1.0, color: rgb(t::LINE2()), dashed: false, closed: false });
    out
}

