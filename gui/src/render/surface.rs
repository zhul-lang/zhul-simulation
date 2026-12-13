//! 解耦的元器件动态表面渲染器（`display.framebuffer` / `display.segments` / `instrument.scope` / `audio.*`）。
//!
//! 设计原则：元器件包与 GUI 渲染器通过 [`SurfaceState`] 数据协议完全解耦——
//! 任何第三方元器件（OLED、数码管、示波器、扬声器、麦克风）只需按协议输出 `surfaces.<id>`，
//! 即可直接在原理图画布中呈现动态视觉效果，无需修改 GUI 核心代码。

use crate::model::trace::SurfaceState;
use crate::prelude::*;
use crate::render::Prim;

fn rect_pts(x0: f32, y0: f32, x1: f32, y1: f32) -> Vec<(f32, f32)> {
    vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1)]
}

/// 5×7 点阵字库（用于 `display.framebuffer` 在无原始像素行时渲染文本，如 SSD1306 OLED）。
fn glyph_5x7(ch: char) -> [u8; 7] {
    match ch.to_ascii_uppercase() {
        'A' => [0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'B' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110],
        'C' => [0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110],
        'D' => [0b11100, 0b10010, 0b10001, 0b10001, 0b10001, 0b10010, 0b11100],
        'E' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111],
        'F' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000],
        'G' => [0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01110],
        'H' => [0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'I' => [0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        'L' => [0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111],
        'M' => [0b10001, 0b11011, 0b10101, 0b10001, 0b10001, 0b10001, 0b10001],
        'N' => [0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001],
        'O' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'P' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000],
        'R' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001],
        'S' => [0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110],
        'T' => [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
        'U' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'V' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100],
        'W' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10101, 0b11011, 0b10001],
        'X' => [0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001],
        'Z' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111],
        '0' => [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110],
        '1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        '2' => [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111],
        '3' => [0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110],
        '4' => [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
        '5' => [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
        '6' => [0b01110, 0b10000, 0b11110, 0b10001, 0b10001, 0b10001, 0b01110],
        '7' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
        '8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
        '9' => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00001, 0b01110],
        '-' => [0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000],
        ':' => [0b00000, 0b00100, 0b00100, 0b00000, 0b00100, 0b00100, 0b00000],
        '.' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b01100, 0b01100],
        '!' => [0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00000, 0b00100],
        _ => [0; 7],
    }
}

/// 在屏幕矩形 `(x0, y0, x1, y1)` 内渲染任意解耦元器件动态表面。
pub fn emit_surface(out: &mut Vec<Prim>, rect: (f32, f32, f32, f32), surface: &SurfaceState) {
    let (x0, y0, x1, y1) = rect;
    let w = (x1 - x0).max(4.0);
    let h = (y1 - y0).max(4.0);
    match surface {
        SurfaceState::Framebuffer { power_on, text, rows, .. } => {
            // 1. OLED 玻璃底板（通电时微蓝深黑，断电时纯暗灰）
            let bg = if *power_on { rgb(0x04121f) } else { rgb(0x090d14) };
            out.push(Prim::Fill { pts: rect_pts(x0, y0, x1, y1), color: bg });
            let border = if *power_on { rgb(0x38bdf8) } else { rgb(t::LINE2()) };
            out.push(Prim::Stroke { pts: rect_pts(x0, y0, x1, y1), w: 1.4, color: border, dashed: false, closed: true });
            if !*power_on {
                return;
            }
            let px_on = rgb(0x38bdf8);
            let mut px_glow = rgb(0x7dd3fc);
            px_glow.a = 0.25;
            if !rows.is_empty() {
                let rh = rows.len().max(1) as f32;
                let rw = rows.iter().map(|r| r.chars().count()).max().unwrap_or(1).max(1) as f32;
                let pad = (w.min(h) * 0.05).clamp(2.0, 5.0);
                let inner_w = (w - pad * 2.0).max(1.0);
                let inner_h = (h - pad * 2.0).max(1.0);
                let cell = (inner_w / rw).min(inner_h / rh);
                let ox = x0 + (w - cell * rw) * 0.5;
                let oy = y0 + (h - cell * rh) * 0.5;
                let gap = if cell >= 2.0 { (cell * 0.14).min(0.8) } else { 0.0 };
                let px_size = (cell - gap).max(0.75);
                let min_x = x0 + 1.0;
                let min_y = y0 + 1.0;
                let max_x = (x1 - 1.0).max(min_x);
                let max_y = (y1 - 1.0).max(min_y);
                for (ry, line) in rows.iter().enumerate() {
                    for (rx, ch) in line.chars().enumerate() {
                        if ch == '#' || ch == '1' {
                            let px0 = (ox + rx as f32 * cell).clamp(min_x, max_x);
                            let py0 = (oy + ry as f32 * cell).clamp(min_y, max_y);
                            let pw = px_size.min((max_x - px0).max(0.0));
                            let ph = px_size.min((max_y - py0).max(0.0));
                            if pw > 0.0 && ph > 0.0 {
                                out.push(Prim::Rect {
                                    x: px0,
                                    y: py0,
                                    w: pw,
                                    h: ph,
                                    color: px_on,
                                });
                            }
                        }
                    }
                }
            } else if let Some(txt) = text.as_deref() {
                let lines: Vec<&str> = txt.lines().collect();
                let max_chars = lines.iter().map(|l| l.chars().count()).max().unwrap_or(1).max(1);
                let cols = (max_chars * 6).saturating_sub(1).max(5) as f32;
                let total_rows = (lines.len() * 9).saturating_sub(2).max(7) as f32;
                let pad = (w.min(h) * 0.08).clamp(2.0, 7.0);
                let cell = (((w - pad * 2.0).max(1.0)) / cols).min(((h - pad * 2.0).max(1.0)) / total_rows);
                let ox = x0 + (w - cols * cell) * 0.5;
                let oy = y0 + (h - total_rows * cell) * 0.5;
                for (li, line) in lines.iter().enumerate() {
                    let ly = oy + (li * 9) as f32 * cell;
                    for (ci, ch) in line.chars().enumerate() {
                        let bits = glyph_5x7(ch);
                        let lx = ox + (ci * 6) as f32 * cell;
                        for (r, &row_bits) in bits.iter().enumerate() {
                            for c in 0..5 {
                                if (row_bits >> (4 - c)) & 1 == 1 {
                                    let px0 = lx + c as f32 * cell;
                                    let py0 = ly + r as f32 * cell;
                                    let gap = (cell * 0.15).min(0.9);
                                    out.push(Prim::Rect {
                                        x: px0 - 0.5,
                                        y: py0 - 0.5,
                                        w: cell + 1.0,
                                        h: cell + 1.0,
                                        color: px_glow,
                                    });
                                    out.push(Prim::Rect {
                                        x: px0,
                                        y: py0,
                                        w: (cell - gap).max(1.0),
                                        h: (cell - gap).max(1.0),
                                        color: px_on,
                                    });
                                }
                            }
                        }
                    }
                }
            }
        }
        SurfaceState::Segments { mask, dp } => {
            out.push(Prim::Fill { pts: rect_pts(x0, y0, x1, y1), color: rgb(0x0b0f17) });
            let pad = (w.min(h) * 0.18).max(4.0);
            let (sx0, sy0, sx1, sy1) = (x0 + pad, y0 + pad, x1 - pad, y1 - pad);
            let my = (sy0 + sy1) * 0.5;
            let segs = [
                ((sx0, sy0), (sx1, sy0)), // a
                ((sx1, sy0), (sx1, my)),  // b
                ((sx1, my), (sx1, sy1)),  // c
                ((sx0, sy1), (sx1, sy1)), // d
                ((sx0, my), (sx0, sy1)),  // e
                ((sx0, sy0), (sx0, my)),  // f
                ((sx0, my), (sx1, my)),   // g
            ];
            for (bit, (a, b)) in segs.iter().enumerate() {
                let on = (mask >> bit) & 1 == 1;
                let col = if on { rgb(t::POWER()) } else { rgb(0x1f2937) };
                out.push(Prim::Stroke { pts: vec![*a, *b], w: if on { 3.2 } else { 2.0 }, color: col, dashed: false, closed: false });
            }
            if *dp {
                out.push(Prim::Rect { x: sx1 + 2.0, y: sy1 - 3.0, w: 4.0, h: 4.0, color: rgb(t::POWER()) });
            }
        }
        SurfaceState::Scope { channels } => {
            out.push(Prim::Fill { pts: rect_pts(x0, y0, x1, y1), color: rgb(0x071318) });
            out.push(Prim::Stroke { pts: rect_pts(x0, y0, x1, y1), w: 1.2, color: rgb(t::LINE2()), dashed: false, closed: true });
            let colors = [t::OK(), t::LED(), t::SIGNAL(), t::POWER()];
            for (ci, samples) in channels.iter().enumerate() {
                if samples.len() < 2 {
                    continue;
                }
                let pts: Vec<(f32, f32)> = samples
                    .iter()
                    .enumerate()
                    .map(|(i, &v)| {
                        let tx = i as f32 / (samples.len() - 1) as f32;
                        let ty = 0.5 - v.clamp(-1.0, 1.0) * 0.42;
                        (x0 + 4.0 + tx * (w - 8.0), y0 + 4.0 + ty * (h - 8.0))
                    })
                    .collect();
                out.push(Prim::Stroke { pts, w: 1.6, color: rgb(colors[ci % colors.len()]), dashed: false, closed: false });
            }
        }
        SurfaceState::Audio { active, level, .. } => {
            out.push(Prim::Fill { pts: rect_pts(x0, y0, x1, y1), color: rgb(0x0d111a) });
            let bars = 7usize;
            let bw = (w - 12.0) / bars as f32;
            let amp = if *active { level.clamp(0.1, 1.0) } else { 0.08 };
            for i in 0..bars {
                let shape = 1.0 - ((i as f32 - 3.0).abs() / 3.5);
                let bh = (h - 10.0) * amp * shape.max(0.2);
                let bx = x0 + 6.0 + i as f32 * bw;
                let by = y0 + (h - bh) * 0.5;
                let col = if *active { rgb(t::OK()) } else { rgb(t::LINE2()) };
                out.push(Prim::Rect { x: bx, y: by, w: (bw - 2.0).max(2.0), h: bh.max(2.0), color: col });
            }
        }
        SurfaceState::Terminal { title, lines } => {
            out.push(Prim::Fill { pts: rect_pts(x0, y0, x1, y1), color: rgb(0x0b1017) });
            out.push(Prim::Stroke { pts: rect_pts(x0, y0, x1, y1), w: 1.2, color: rgb(0x2a3b4c), dashed: false, closed: true });
            let row_h = ((h - 6.0) / 6.0).clamp(6.0, 14.0);
            let font_sz = (row_h * 0.78).clamp(5.0, 11.5);
            out.push(Prim::Text {
                x: x0 + 4.0,
                y: y0 + 3.0,
                size: font_sz,
                color: rgb(0x58a6ff),
                text: title.clone(),
            });
            let start = lines.len().saturating_sub(5);
            for (i, ln) in lines[start..].iter().enumerate() {
                let ly = y0 + 3.0 + (i + 1) as f32 * row_h;
                if ly + font_sz > y1 - 2.0 {
                    break;
                }
                let clipped: String = ln.chars().take(28).collect();
                out.push(Prim::Text {
                    x: x0 + 4.0,
                    y: ly,
                    size: font_sz,
                    color: rgb(0x3fb950),
                    text: clipped,
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn framebuffer_pixels_never_escape_screen_rect_at_low_zoom() {
        let mut rows = vec![".".repeat(128); 64];
        rows[0] = "#".repeat(128);
        rows[63] = "#".repeat(128);
        let surf = SurfaceState::Framebuffer {
            width: 128,
            height: 64,
            power_on: true,
            text: None,
            rows,
        };
        let rect = (100.0_f32, 200.0_f32, 210.0_f32, 255.0_f32);
        let mut prims = Vec::new();
        emit_surface(&mut prims, rect, &surf);
        let mut pixel_count = 0usize;
        for p in &prims {
            if let Prim::Rect { x, y, w, h, .. } = p {
                pixel_count += 1;
                assert!(*x >= rect.0 && *x + *w <= rect.2, "x out of bounds: ({x}, {w}) vs {:?}", rect);
                assert!(*y >= rect.1 && *y + *h <= rect.3, "y out of bounds: ({y}, {h}) vs {:?}", rect);
            }
        }
        assert_eq!(pixel_count, 256);
    }
}
