//! PCB 2D 交互画布（`Cmd+3`）、360° 双面稳定 3D 渲染视图（`Cmd+4`）与 PCB/3D 专属右侧属性面板。

use gpui_kit::{Bounds, PathBuilder, Pixels, canvas, fill, point};
use zs_pcb::connectors::ConnectorKind;
use zs_pcb::{BoardMaterial, BoardShape, PadLayer, PcbLayer, SurfaceFinish};

use crate::prelude::*;

fn stroke_line(w: &mut Window, a: (f32, f32), b: (f32, f32), width: f32, color: u32, alpha: f32) {
    let mut pb = PathBuilder::stroke(px(width.max(1.0)));
    pb.move_to(point(px(a.0), px(a.1)));
    pb.line_to(point(px(b.0), px(b.1)));
    if let Ok(path) = pb.build() {
        let mut c: gpui_kit::Hsla = rgb(color).into();
        c.a = alpha;
        w.paint_path(path, c);
    }
}

fn fill_circle(w: &mut Window, center: (f32, f32), radius: f32, color: u32, alpha: f32) {
    if radius < 0.6 {
        return;
    }
    let segs = if radius >= 6.0 { 16 } else { 10 };
    let mut pb = PathBuilder::fill();
    for i in 0..segs {
        let ang = (i as f32) * std::f32::consts::TAU / (segs as f32);
        let (s, c) = ang.sin_cos();
        let p = point(px(center.0 + radius * c), px(center.1 + radius * s));
        if i == 0 {
            pb.move_to(p);
        } else {
            pb.line_to(p);
        }
    }
    pb.close();
    if let Ok(path) = pb.build() {
        let mut col: gpui_kit::Hsla = rgb(color).into();
        col.a = alpha;
        w.paint_path(path, col);
    }
}

/// 绘制带真实圆形端帽与平滑圆角拐点（无切口）的 PCB 铜箔折线。
fn stroke_copper_polyline(w: &mut Window, pts: &[(f32, f32)], width: f32, color: u32, alpha: f32) {
    if pts.len() < 2 {
        return;
    }
    let lw = width.max(1.2);
    for seg in pts.windows(2) {
        stroke_line(w, seg[0], seg[1], lw, color, alpha);
    }
    // 在每个拐点与端点补绘半径 = lw/2 的实心圆帽，完全消除 45°/90° 拐角切口（与 Gerber D01 圆形光圈一致）
    if lw >= 2.0 {
        let r = lw * 0.5;
        for &p in pts {
            fill_circle(w, p, r, color, alpha);
        }
    }
}

fn fill_tri(w: &mut Window, pts: [(f32, f32); 3], color: u32, alpha: f32) {
    // 沿重心向外微扩 0.40px，彻底消除相邻共面三角面之间抗锯齿造成的亚像素裂纹/锯齿缝
    let cx = (pts[0].0 + pts[1].0 + pts[2].0) * (1.0 / 3.0);
    let cy = (pts[0].1 + pts[1].1 + pts[2].1) * (1.0 / 3.0);
    let bleed = 0.40f32;
    let exp = pts.map(|(x, y)| {
        let dx = x - cx;
        let dy = y - cy;
        let d = dx.hypot(dy).max(1e-3);
        (x + dx / d * bleed, y + dy / d * bleed)
    });
    let mut pb = PathBuilder::fill();
    pb.move_to(point(px(exp[0].0), px(exp[0].1)));
    pb.line_to(point(px(exp[1].0), px(exp[1].1)));
    pb.line_to(point(px(exp[2].0), px(exp[2].1)));
    pb.close();
    if let Ok(path) = pb.build() {
        let mut c: gpui_kit::Hsla = rgb(color).into();
        c.a = alpha;
        w.paint_path(path, c);
    }
}

fn signed_area_tri(a: (f32, f32), b: (f32, f32), c: (f32, f32)) -> f32 {
    (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0)
}

fn fill_quad(w: &mut Window, pts: [(f32, f32); 4], color: u32, alpha: f32) {
    let mut pb = PathBuilder::fill();
    pb.move_to(point(px(pts[0].0), px(pts[0].1)));
    pb.line_to(point(px(pts[1].0), px(pts[1].1)));
    pb.line_to(point(px(pts[2].0), px(pts[2].1)));
    pb.line_to(point(px(pts[3].0), px(pts[3].1)));
    pb.close();
    if let Ok(path) = pb.build() {
        let mut c: gpui_kit::Hsla = rgb(color).into();
        c.a = alpha;
        w.paint_path(path, c);
    }
}

fn stroke_quad(w: &mut Window, pts: [(f32, f32); 4], width: f32, color: u32, alpha: f32) {
    for i in 0..4 {
        stroke_line(w, pts[i], pts[(i + 1) % 4], width, color, alpha);
    }
}

fn dist_pt_seg(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let dx = bx - ax;
    let dy = by - ay;
    let len2 = dx * dx + dy * dy;
    let t = if len2 < 1e-6 {
        0.0
    } else {
        (((px - ax) * dx + (py - ay) * dy) / len2).clamp(0.0, 1.0)
    };
    (px - (ax + dx * t)).hypot(py - (ay + dy * t))
}

/// 计算 45° 斜角拐点折线（先走 45° 斜段再走水平/竖直段，对齐 KiCad / 嘉立创手动布线）。
fn route_45_elbow(a: (f32, f32), b: (f32, f32)) -> Vec<(f32, f32)> {
    let dx = b.0 - a.0;
    let dy = b.1 - a.1;
    let adx = dx.abs();
    let ady = dy.abs();
    if adx < 0.05 || ady < 0.05 || (adx - ady).abs() < 0.05 {
        return vec![b];
    }
    let diag = adx.min(ady);
    let mid = (a.0 + dx.signum() * diag, a.1 + dy.signum() * diag);
    vec![mid, b]
}

fn fill_poly(w: &mut Window, pts: &[(f32, f32)], color: u32, alpha: f32) {
    if pts.len() < 3 {
        return;
    }
    let mut pb = PathBuilder::fill();
    pb.move_to(point(px(pts[0].0), px(pts[0].1)));
    for &(x, y) in &pts[1..] {
        pb.line_to(point(px(x), px(y)));
    }
    pb.close();
    if let Ok(path) = pb.build() {
        let mut c: gpui_kit::Hsla = rgb(color).into();
        c.a = alpha;
        w.paint_path(path, c);
    }
}

fn stroke_poly(w: &mut Window, pts: &[(f32, f32)], width: f32, color: u32, alpha: f32) {
    if pts.len() < 2 {
        return;
    }
    for i in 0..pts.len() {
        stroke_line(w, pts[i], pts[(i + 1) % pts.len()], width, color, alpha);
    }
}

/// 射线法判断 2D 点是否位于任意简单多边形板框内部（用于异形板 2D 网格裁剪）。
fn point_in_poly(x: f32, y: f32, poly: &[(f32, f32)]) -> bool {
    let mut inside = false;
    let n = poly.len();
    if n < 3 {
        return false;
    }
    let mut j = n - 1;
    for i in 0..n {
        let (xi, yi) = poly[i];
        let (xj, yj) = poly[j];
        if ((yi > y) != (yj > y)) && (x < (xj - xi) * (y - yi) / (yj - yi + 1e-9) + xi) {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// 在 3D 板面平面 `z` 上透视投影绘制贴合板面的扁平圆盘（安装孔沉金环 / 钻孔 / 过孔，侧视时自然压扁为椭圆而非竖立广告牌）。
#[allow(clippy::too_many_arguments)]
fn fill_3d_disk<F>(
    w: &mut Window,
    proj: &F,
    cx: f32,
    cy: f32,
    z: f32,
    radius_mm: f32,
    segs: usize,
    color: u32,
    alpha: f32,
) where
    F: Fn(f32, f32, f32) -> ((f32, f32), f32),
{
    if radius_mm < 0.05 || segs < 4 {
        return;
    }
    let mut pts = Vec::with_capacity(segs);
    for i in 0..segs {
        let ang = (i as f32) * std::f32::consts::TAU / (segs as f32);
        let (s, c) = ang.sin_cos();
        pts.push(proj(cx + radius_mm * c, cy + radius_mm * s, z).0);
    }
    fill_poly(w, &pts, color, alpha);
}

fn shade_rgb_pbr(rgb_hex: u32, diffuse: f32, spec: f32) -> u32 {
    let r = (((rgb_hex >> 16) & 0xFF) as f32 * diffuse + spec * 255.0).clamp(0.0, 255.0) as u32;
    let g = (((rgb_hex >> 8) & 0xFF) as f32 * diffuse + spec * 255.0).clamp(0.0, 255.0) as u32;
    let b = ((rgb_hex & 0xFF) as f32 * diffuse + spec * 255.0).clamp(0.0, 255.0) as u32;
    (r << 16) | (g << 8) | b
}

fn shade_rgb(rgb_hex: u32, factor: f32) -> u32 {
    shade_rgb_pbr(rgb_hex, factor, 0.0)
}

/// 判断基色是否属于金属（沉金/镀锡/屏蔽壳/螺丝），用于高保真 Blinn-Phong 镜面高光。
fn is_metallic_rgb(c: u32) -> bool {
    let r = ((c >> 16) & 0xFF) as i32;
    let g = ((c >> 8) & 0xFF) as i32;
    let b = (c & 0xFF) as i32;
    let is_gold = r > 170 && g > 130 && b < 110;
    let is_silver = r > 155 && g > 155 && b > 155 && (r - b).abs() < 28 && r < 235;
    is_gold || is_silver
}

/// 工业级单线矢量丝印字库（A-Z / 0-9 / 符号，归一化在 [0..1]×[0..1]，用于 3D 透视投影板面丝印钢印与芯片顶面镭雕型号）。
fn vector_glyph(ch: char) -> &'static [&'static [(f32, f32)]] {
    match ch.to_ascii_uppercase() {
        '0' => &[&[(0.15, 0.0), (0.85, 0.0), (0.85, 1.0), (0.15, 1.0), (0.15, 0.0)], &[(0.2, 0.8), (0.8, 0.2)]],
        '1' => &[&[(0.3, 0.2), (0.55, 0.0), (0.55, 1.0)], &[(0.25, 1.0), (0.85, 1.0)]],
        '2' => &[&[(0.15, 0.2), (0.35, 0.0), (0.75, 0.0), (0.85, 0.2), (0.85, 0.42), (0.15, 1.0), (0.85, 1.0)]],
        '3' => &[&[(0.15, 0.15), (0.35, 0.0), (0.75, 0.0), (0.85, 0.2), (0.85, 0.4), (0.45, 0.48), (0.85, 0.58), (0.85, 0.85), (0.7, 1.0), (0.3, 1.0), (0.15, 0.85)]],
        '4' => &[&[(0.7, 1.0), (0.7, 0.0), (0.15, 0.65), (0.9, 0.65)]],
        '5' => &[&[(0.85, 0.0), (0.2, 0.0), (0.2, 0.45), (0.7, 0.45), (0.85, 0.6), (0.85, 0.85), (0.7, 1.0), (0.25, 1.0), (0.15, 0.88)]],
        '6' => &[&[(0.8, 0.12), (0.65, 0.0), (0.3, 0.0), (0.15, 0.25), (0.15, 0.85), (0.3, 1.0), (0.7, 1.0), (0.85, 0.85), (0.85, 0.6), (0.7, 0.48), (0.15, 0.48)]],
        '7' => &[&[(0.15, 0.0), (0.85, 0.0), (0.42, 1.0)]],
        '8' => &[&[(0.3, 0.48), (0.18, 0.35), (0.18, 0.15), (0.32, 0.0), (0.68, 0.0), (0.82, 0.15), (0.82, 0.35), (0.7, 0.48), (0.3, 0.48), (0.15, 0.62), (0.15, 0.85), (0.3, 1.0), (0.7, 1.0), (0.85, 0.85), (0.85, 0.62), (0.7, 0.48)]],
        '9' => &[&[(0.85, 0.48), (0.3, 0.48), (0.15, 0.35), (0.15, 0.15), (0.3, 0.0), (0.7, 0.0), (0.85, 0.15), (0.85, 0.8), (0.7, 1.0), (0.3, 1.0), (0.18, 0.9)]],
        'A' => &[&[(0.1, 1.0), (0.5, 0.0), (0.9, 1.0)], &[(0.24, 0.68), (0.76, 0.68)]],
        'B' => &[&[(0.15, 1.0), (0.15, 0.0), (0.68, 0.0), (0.82, 0.15), (0.82, 0.36), (0.68, 0.48), (0.15, 0.48)], &[(0.68, 0.48), (0.85, 0.62), (0.85, 0.85), (0.7, 1.0), (0.15, 1.0)]],
        'C' => &[&[(0.85, 0.2), (0.7, 0.0), (0.3, 0.0), (0.15, 0.2), (0.15, 0.8), (0.3, 1.0), (0.7, 1.0), (0.85, 0.8)]],
        'D' => &[&[(0.15, 1.0), (0.15, 0.0), (0.62, 0.0), (0.85, 0.22), (0.85, 0.78), (0.62, 1.0), (0.15, 1.0)]],
        'E' => &[&[(0.85, 0.0), (0.15, 0.0), (0.15, 1.0), (0.85, 1.0)], &[(0.15, 0.48), (0.72, 0.48)]],
        'F' => &[&[(0.85, 0.0), (0.15, 0.0), (0.15, 1.0)], &[(0.15, 0.48), (0.72, 0.48)]],
        'G' => &[&[(0.85, 0.2), (0.7, 0.0), (0.3, 0.0), (0.15, 0.2), (0.15, 0.8), (0.3, 1.0), (0.72, 1.0), (0.85, 0.82), (0.85, 0.55), (0.52, 0.55)]],
        'H' => &[&[(0.15, 0.0), (0.15, 1.0)], &[(0.85, 0.0), (0.85, 1.0)], &[(0.15, 0.48), (0.85, 0.48)]],
        'I' => &[&[(0.28, 0.0), (0.72, 0.0)], &[(0.5, 0.0), (0.5, 1.0)], &[(0.28, 1.0), (0.72, 1.0)]],
        'J' => &[&[(0.78, 0.0), (0.78, 0.8), (0.6, 1.0), (0.28, 1.0), (0.15, 0.82)]],
        'K' => &[&[(0.15, 0.0), (0.15, 1.0)], &[(0.85, 0.0), (0.15, 0.55)], &[(0.35, 0.42), (0.85, 1.0)]],
        'L' => &[&[(0.18, 0.0), (0.18, 1.0), (0.85, 1.0)]],
        'M' => &[&[(0.12, 1.0), (0.12, 0.0), (0.5, 0.55), (0.88, 0.0), (0.88, 1.0)]],
        'N' => &[&[(0.15, 1.0), (0.15, 0.0), (0.85, 1.0), (0.85, 0.0)]],
        'O' => &[&[(0.3, 0.0), (0.7, 0.0), (0.85, 0.2), (0.85, 0.8), (0.7, 1.0), (0.3, 1.0), (0.15, 0.8), (0.15, 0.2), (0.3, 0.0)]],
        'P' => &[&[(0.15, 1.0), (0.15, 0.0), (0.7, 0.0), (0.85, 0.15), (0.85, 0.4), (0.7, 0.54), (0.15, 0.54)]],
        'Q' => &[&[(0.3, 0.0), (0.7, 0.0), (0.85, 0.2), (0.85, 0.8), (0.7, 1.0), (0.3, 1.0), (0.15, 0.8), (0.15, 0.2), (0.3, 0.0)], &[(0.58, 0.72), (0.9, 1.0)]],
        'R' => &[&[(0.15, 1.0), (0.15, 0.0), (0.7, 0.0), (0.85, 0.15), (0.85, 0.38), (0.7, 0.52), (0.15, 0.52)], &[(0.52, 0.52), (0.85, 1.0)]],
        'S' => &[&[(0.82, 0.15), (0.68, 0.0), (0.3, 0.0), (0.15, 0.18), (0.15, 0.35), (0.32, 0.48), (0.68, 0.54), (0.85, 0.68), (0.85, 0.85), (0.68, 1.0), (0.3, 1.0), (0.15, 0.85)]],
        'T' => &[&[(0.1, 0.0), (0.9, 0.0)], &[(0.5, 0.0), (0.5, 1.0)]],
        'U' => &[&[(0.15, 0.0), (0.15, 0.8), (0.32, 1.0), (0.68, 1.0), (0.85, 0.8), (0.85, 0.0)]],
        'V' => &[&[(0.12, 0.0), (0.5, 1.0), (0.88, 0.0)]],
        'W' => &[&[(0.1, 0.0), (0.28, 1.0), (0.5, 0.45), (0.72, 1.0), (0.9, 0.0)]],
        'X' => &[&[(0.15, 0.0), (0.85, 1.0)], &[(0.85, 0.0), (0.15, 1.0)]],
        'Y' => &[&[(0.15, 0.0), (0.5, 0.5), (0.85, 0.0)], &[(0.5, 0.5), (0.5, 1.0)]],
        'Z' => &[&[(0.15, 0.0), (0.85, 0.0), (0.15, 1.0), (0.85, 1.0)]],
        '-' => &[&[(0.2, 0.5), (0.8, 0.5)]],
        '_' => &[&[(0.1, 1.0), (0.9, 1.0)]],
        '.' => &[&[(0.45, 0.9), (0.55, 0.9), (0.55, 1.0), (0.45, 1.0), (0.45, 0.9)]],
        '/' => &[&[(0.2, 1.0), (0.8, 0.0)]],
        '+' => &[&[(0.5, 0.2), (0.5, 0.8)], &[(0.2, 0.5), (0.8, 0.5)]],
        ':' => &[&[(0.45, 0.25), (0.55, 0.25)], &[(0.45, 0.78), (0.55, 0.78)]],
        _ => &[],
    }
}

/// 在 3D 板卡空间指定平面 `z` 上透视投影绘制单线矢量丝印文本（居中于 `center_xy`，支持旋转与背面镜像）。
#[allow(clippy::too_many_arguments)]
fn draw_3d_vector_text<F>(
    w: &mut Window,
    proj: &F,
    center_xy: (f32, f32),
    z: f32,
    rot_deg: f32,
    text: &str,
    char_h_mm: f32,
    stroke_px: f32,
    color: u32,
    alpha: f32,
    mirror_x: bool,
) where
    F: Fn(f32, f32, f32) -> ((f32, f32), f32),
{
    let chars: Vec<char> = text.chars().collect();
    if chars.is_empty() || char_h_mm < 0.25 {
        return;
    }
    let cw = char_h_mm * 0.62;
    let adv = char_h_mm * 0.80;
    let total_w = (chars.len() as f32 - 1.0) * adv + cw;
    let (sr, cr) = rot_deg.to_radians().sin_cos();
    let x_start = -total_w * 0.5;
    let y_start = -char_h_mm * 0.5;

    for (ci, ch) in chars.iter().enumerate() {
        let strokes = vector_glyph(*ch);
        if strokes.is_empty() {
            continue;
        }
        let gx0 = x_start + ci as f32 * adv;
        for poly in strokes {
            for seg in poly.windows(2) {
                let lx0 = gx0 + seg[0].0 * cw;
                let ly0 = y_start + seg[0].1 * char_h_mm;
                let lx1 = gx0 + seg[1].0 * cw;
                let ly1 = y_start + seg[1].1 * char_h_mm;
                let mx0 = if mirror_x { -lx0 } else { lx0 };
                let mx1 = if mirror_x { -lx1 } else { lx1 };
                let (pa, _) = proj(center_xy.0 + mx0 * cr - ly0 * sr, center_xy.1 + mx0 * sr + ly0 * cr, z);
                let (pb, _) = proj(center_xy.0 + mx1 * cr - ly1 * sr, center_xy.1 + mx1 * sr + ly1 * cr, z);
                stroke_line(w, pa, pb, stroke_px, color, alpha);
            }
        }
    }
}

/// 屏幕空间 2D 叉积，用于严格背面剔除（> 0 表示朝向相机）。
fn signed_area_2d(pts: [(f32, f32); 4]) -> f32 {
    let ax = pts[1].0 - pts[0].0;
    let ay = pts[1].1 - pts[0].1;
    let bx = pts[2].0 - pts[0].0;
    let by = pts[2].1 - pts[0].1;
    ax * by - ay * bx
}

impl Editor {
    /// 交互式 PCB 2D 布局与多层布线画布（`Cmd+3`）。
    pub(crate) fn pcb_canvas(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let board = self.pcb.board.clone();
        let zoom = self.pcb.zoom;
        let pan = self.pcb.pan;
        let show_top = self.pcb.show_top;
        let show_in1 = self.pcb.show_inner1;
        let show_in2 = self.pcb.show_inner2;
        let show_bot = self.pcb.show_bottom;
        let show_silk = self.pcb.show_silk;
        let show_rat = self.pcb.show_ratsnest;
        let solo_layer = self.pcb.solo_layer;
        let flip_view = self.pcb.flip_view;
        let outline_edit_mode = self.pcb.outline_edit_mode;
        let cutout_draw_mode = self.pcb.cutout_draw_mode;
        let cutout_drag = self.pcb.cutout_drag;
        let sel_fp = self.pcb.selected_fp;
        let sel_fps = self.pcb.selected_fps.clone();
        let sel_track = self.pcb.selected_track;
        let box_select = self.pcb.box_select;
        let hl_net = self.pcb.highlighted_net.clone();
        let measure_mode = self.pcb.measure_mode;
        let measure_pts = self.pcb.measure_pts;
        let routing_mode = self.pcb.routing_mode;
        let route_45 = self.pcb.route_45;
        let active_layer = self.pcb.active_layer;
        let active_trace = self.pcb.active_trace.clone();
        let hover_mm = self.pcb.hover_mm;
        let grid_mm = self.pcb.grid_mm;
        let bounds_cell = self.pcb.bounds.clone();
        let pad_metal = board.finish.pad_rgb();

        let view_side_tag = if flip_view {
            format!("[{}] ", self.t("背面镜像"))
        } else {
            String::new()
        };
        let solo_tag = if solo_layer {
            format!("[{}] ", self.t("独显"))
        } else {
            String::new()
        };
        let mode_tag = if outline_edit_mode {
            format!("{view_side_tag}{solo_tag}{} · ", self.t("编辑板框"))
        } else if cutout_draw_mode {
            format!("{view_side_tag}{solo_tag}{} · ", self.t("画镂空槽"))
        } else if measure_mode {
            if let Some((a, b)) = measure_pts {
                let dx = b.0 - a.0;
                let dy = b.1 - a.1;
                let dist = dx.hypot(dy);
                format!("{view_side_tag}{} D={dist:.2}mm (ΔX={dx:.2}, ΔY={dy:.2}) · ", self.t("测距尺"))
            } else {
                format!("{view_side_tag}{} · ", self.t("测距尺"))
            }
        } else if routing_mode {
            format!("{view_side_tag}{solo_tag}{} ({}) · ", self.t("手动走线"), active_layer.name())
        } else if let Some(ref hn) = hl_net {
            format!("{view_side_tag}{solo_tag}{} [{hn}] · {} · ", self.t("高亮网"), active_layer.name())
        } else {
            format!("{view_side_tag}{solo_tag}{} · ", active_layer.name())
        };
        let stats_txt = if let Some(st) = &board.last_route_stats {
            format!(
                "{mode_tag}{}L · {:.0}×{:.0}mm · Grid {:.2}mm · {}/{} {} · {} {} · W/V/R/F/0",
                board.layer_count,
                board.width_mm,
                board.height_mm,
                grid_mm,
                st.routed_links,
                st.total_links,
                self.t("已布通"),
                st.via_count,
                self.t("过孔")
            )
        } else {
            format!(
                "{mode_tag}{}L · {:.0}×{:.0}mm · Grid {:.2}mm · {} {} · {} {} · W/V/R/F/0",
                board.layer_count,
                board.width_mm,
                board.height_mm,
                grid_mm,
                board.footprints.len(),
                self.t("封装"),
                board.ratsnest.len(),
                self.t("飞线"),
            )
        };

        // 2D PCB 丝印标签：按缩放自适应字号 + 图层显隐过滤 + 器件面积优先级 + 屏幕空间 AABB 防碰撞剔除（彻底消灭密集压字）
        let font_px = (zoom * 1.15).clamp(8.0, 11.0);
        let (_, _, vw, vh) = bounds_cell.get();
        let fp_labels: Vec<(f32, f32, String, bool, bool)> = if show_silk {
            let mut order: Vec<usize> = (0..board.footprints.len()).collect();
            order.sort_by(|&a, &b| {
                let sa = sel_fp == Some(a);
                let sb = sel_fp == Some(b);
                sb.cmp(&sa).then_with(|| {
                    let fa = &board.footprints[a];
                    let fb = &board.footprints[b];
                    let aa = fa.body_w * fa.body_h;
                    let ab = fb.body_w * fb.body_h;
                    ab.partial_cmp(&aa).unwrap_or(std::cmp::Ordering::Equal)
                })
            });
            let mut placed_boxes: Vec<(f32, f32, f32, f32)> = Vec::new();
            let mut out = Vec::new();
            for fi in order {
                let fp = &board.footprints[fi];
                let is_sel = sel_fp == Some(fi);
                let is_bot = fp.side == PcbLayer::Bottom;
                // 尊重正/背面图层显隐
                if !is_sel && ((is_bot && !show_bot) || (!is_bot && !show_top)) {
                    continue;
                }
                // 缩小时自动隐藏 0402/0603 微小贴片位号，放大后自动显现
                let is_tiny = fp.body_w.max(fp.body_h) <= 2.2;
                if !is_sel && is_tiny && zoom < 10.0 {
                    continue;
                }
                let side_tag = if is_bot { " [B]" } else { "" };
                let txt = if is_sel || zoom >= 16.0 {
                    format!("{} {}{side_tag}", fp.refdes, fp.footprint)
                } else {
                    format!("{}{side_tag}", fp.refdes)
                };
                let est_w = (txt.chars().count() as f32 * font_px * 0.62).max(16.0);
                let est_h = font_px + 2.0;
                let cx_l = pan.0 + (if flip_view { board.width_mm - fp.x } else { fp.x }) * zoom;
                let sx = cx_l - est_w * 0.5;
                let sy = pan.1 + (fp.y - fp.body_h * 0.5) * zoom - est_h - 1.0;
                // 视口裁剪
                if vw > 10.0 && vh > 10.0 && (sx + est_w < -20.0 || sx > vw + 20.0 || sy + est_h < -20.0 || sy > vh + 20.0) {
                    continue;
                }
                // 屏幕空间 AABB 防重叠检测（选中器件始终优先显示）
                let pad = 3.0;
                let bx0 = sx - pad;
                let by0 = sy - pad;
                let bx1 = sx + est_w + pad;
                let by1 = sy + est_h + pad;
                if !is_sel && placed_boxes.iter().any(|&(ax0, ay0, ax1, ay1)| bx0 < ax1 && bx1 > ax0 && by0 < ay1 && by1 > ay0) {
                    continue;
                }
                placed_boxes.push((bx0, by0, bx1, by1));
                out.push((sx, sy, txt, is_bot, is_sel));
            }
            out
        } else {
            Vec::new()
        };

        div()
            .id("pcb-canvas-root")
            .relative()
            .flex_1()
            .h_full()
            .overflow_hidden()
            .bg(rgb(0x0b111b))
            .on_scroll(cx.listener(|this, ev: &ScrollEvent, _w, cx| {
                let dy = match ev.delta {
                    ScrollDelta::Pixels(p) => f32::from(p.y),
                    ScrollDelta::Lines(p) => p.y * 24.0,
                };
                let factor = (dy * 0.0025).exp();
                let old_z = this.pcb.zoom;
                let new_z = (old_z * factor).clamp(1.5, 28.0);
                let (ox, oy, _, _) = this.pcb.bounds.get();
                let mx = f32::from(ev.position.x) - ox;
                let my = f32::from(ev.position.y) - oy;
                let wx = (mx - this.pcb.pan.0) / old_z;
                let wy = (my - this.pcb.pan.1) / old_z;
                this.pcb.zoom = new_z;
                this.pcb.pan = (mx - wx * new_z, my - wy * new_z);
                cx.notify();
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, ev: &MouseDownEvent, w, cx| {
                    w.focus(&this.ui.focus, cx);
                    let (ox, oy, _, _) = this.pcb.bounds.get();
                    let raw_wx = (f32::from(ev.position.x) - ox - this.pcb.pan.0) / this.pcb.zoom;
                    let wx = if this.pcb.flip_view { this.pcb.board.width_mm - raw_wx } else { raw_wx };
                    let wy = (f32::from(ev.position.y) - oy - this.pcb.pan.1) / this.pcb.zoom;

                    // 手绘板内镂空槽模式（K）：左键拖拽开矩形槽
                    if this.pcb.cutout_draw_mode {
                        let g = this.pcb.grid_mm.max(0.5);
                        let p = ((wx / g).round() * g, (wy / g).round() * g);
                        this.pcb.cutout_drag = Some((p, p));
                        cx.notify();
                        return;
                    }

                    // 测距尺模式（M）：点击起止点实时测距
                    if this.pcb.measure_mode {
                        let g = this.pcb.grid_mm.max(0.1);
                        let p = ((wx / g).round() * g, (wy / g).round() * g);
                        this.pcb.measure_pts = Some((p, p));
                        cx.notify();
                        return;
                    }

                    // 手动走线模式：吸附最近焊盘（自动拾取网络名）或吸附栅格落点
                    if this.pcb.routing_mode {
                        let mut best_pad: Option<(f32, (f32, f32), String)> = None;
                        for fp in &this.pcb.board.footprints {
                            for pad in &fp.pads {
                                let (px_w, py_w) = fp.pad_world_pos(pad);
                                let d = (wx - px_w).hypot(wy - py_w);
                                if d <= 1.25 && best_pad.as_ref().map(|b| d < b.0).unwrap_or(true) {
                                    best_pad = Some((d, (px_w, py_w), pad.net.clone()));
                                }
                            }
                        }
                        let g = this.pcb.grid_mm.max(0.1);
                        let (pt_mm, hit_net) = if let Some((_, p, net)) = best_pad {
                            (p, Some(net))
                        } else {
                            (((wx / g).round() * g, (wy / g).round() * g), None)
                        };
                        if let Some((cur_net, pts)) = &mut this.pcb.active_trace {
                            if let Some(&last_p) = pts.last() {
                                if (last_p.0 - pt_mm.0).hypot(last_p.1 - pt_mm.1) > 0.05 {
                                    if this.pcb.route_45 {
                                        pts.extend(route_45_elbow(last_p, pt_mm));
                                    } else {
                                        pts.push(pt_mm);
                                    }
                                }
                            } else {
                                pts.push(pt_mm);
                            }
                            // 落点命中同网络目标焊盘时自动结束并提交走线
                            if let Some(hn) = hit_net {
                                if !hn.is_empty() && (cur_net.is_empty() || *cur_net == hn) && pts.len() >= 2 {
                                    if cur_net.is_empty() {
                                        *cur_net = hn;
                                    }
                                    this.pcb_commit_active_trace(cx);
                                    return;
                                }
                            }
                        } else {
                            let net = hit_net.unwrap_or_default();
                            this.pcb.active_trace = Some((net, vec![pt_mm]));
                        }
                        cx.notify();
                        return;
                    }

                    // 选择/板框编辑模式：1) 自定义多边形顶点拖拽 2) 边中点 `+` 插入新顶点 3) 拖拽已有镂空槽 4) 右下角缩放手柄
                    let vtx_tol = (10.0 / this.pcb.zoom).clamp(1.2, 4.0);
                    if let Some((vi, _)) = this.pcb.board.custom_outline.iter().enumerate().find(|(_, &(vx, vy))| {
                        (wx - vx).hypot(wy - vy) <= vtx_tol
                    }) {
                        this.pcb_push_undo();
                        this.pcb.dragging_vertex = Some(vi);
                        cx.notify();
                        return;
                    }
                    // 点击自定义板框任意边的绿色 `+` 中点手柄：立即拆分该边插入新顶点并进入拖拽！
                    if !this.pcb.board.custom_outline.is_empty() {
                        let n = this.pcb.board.custom_outline.len();
                        let mut hit_mid: Option<(usize, (f32, f32))> = None;
                        for i in 0..n {
                            let a = this.pcb.board.custom_outline[i];
                            let b = this.pcb.board.custom_outline[(i + 1) % n];
                            let mx = (a.0 + b.0) * 0.5;
                            let my = (a.1 + b.1) * 0.5;
                            if (wx - mx).hypot(wy - my) <= vtx_tol {
                                hit_mid = Some((i + 1, (mx, my)));
                                break;
                            }
                        }
                        if let Some((ins_idx, mid_pt)) = hit_mid {
                            this.pcb_push_undo();
                            this.pcb.board.custom_outline.insert(ins_idx, mid_pt);
                            this.pcb.dragging_vertex = Some(ins_idx);
                            cx.notify();
                            return;
                        }
                    }
                    // 拖拽已选中走线的任意拐点/顶点进行修线（无需删除重画）
                    if let Some(ti) = this.pcb.selected_track {
                        if let Some(tr) = this.pcb.board.tracks.get(ti) {
                            if let Some((vi, _)) = tr.points.iter().enumerate().find(|(_, &(px_t, py_t))| {
                                (wx - px_t).hypot(wy - py_t) <= vtx_tol
                            }) {
                                this.pcb_push_undo();
                                this.pcb.dragging_track_vtx = Some((ti, vi));
                                cx.notify();
                                return;
                            }
                        }
                    }
                    // 拖拽板面自定义丝印文字
                    if let Some((si, _)) = this.pcb.board.silk_texts.iter().enumerate().find(|(_, st)| {
                        (wx - st.x).abs() <= (st.text.len() as f32 * st.size_mm * 0.45).max(3.0)
                            && (wy - st.y).abs() <= st.size_mm.max(2.0)
                    }) {
                        this.pcb_push_undo();
                        this.pcb.dragging_silk = Some((si, (wx, wy)));
                        cx.notify();
                        return;
                    }
                    // 拖拽已有板内镂空槽（Cutout）调整位置
                    if let Some(ci) = this.pcb.board.cutouts.iter().position(|poly| point_in_poly(wx, wy, poly)) {
                        this.pcb_push_undo();
                        this.pcb.dragging_cutout = Some((ci, (wx, wy)));
                        cx.notify();
                        return;
                    }
                    let corner_tol = (10.0 / this.pcb.zoom).clamp(1.2, 4.0);
                    if this.pcb.board.custom_outline.is_empty()
                        && (wx - this.pcb.board.width_mm).abs() <= corner_tol
                        && (wy - this.pcb.board.height_mm).abs() <= corner_tol
                    {
                        this.pcb_push_undo();
                        this.pcb.resizing_board = true;
                        this.pcb.selected_fp = None;
                        this.pcb.selected_fps.clear();
                        this.pcb.selected_track = None;
                        cx.notify();
                        return;
                    }
                    if ev.modifiers.shift {
                        this.pcb.box_select = Some(((wx, wy), (wx, wy)));
                        cx.notify();
                        return;
                    }
                    // 检查是否点中某焊盘（直接高亮整条网络！）
                    let mut hit_pad_net: Option<String> = None;
                    'pad_hit: for fp in &this.pcb.board.footprints {
                        for pad in &fp.pads {
                            let (px_w, py_w) = fp.pad_world_pos(pad);
                            if (wx - px_w).abs() <= (pad.w * 0.6).max(0.6) && (wy - py_w).abs() <= (pad.h * 0.6).max(0.6) {
                                if !pad.net.is_empty() {
                                    hit_pad_net = Some(pad.net.clone());
                                }
                                break 'pad_hit;
                            }
                        }
                    }
                    let hit = this.pcb.board.footprints.iter().enumerate().rev().find(|(_, fp)| {
                        let r = fp.body_w.max(fp.body_h) * 0.5;
                        (wx - fp.x).abs() <= r.max(2.5) && (wy - fp.y).abs() <= r.max(2.5)
                    });
                    if let Some((idx, fp)) = hit {
                        let off = (wx - fp.x, wy - fp.y);
                        this.pcb_push_undo();
                        this.pcb.selected_fp = Some(idx);
                        if !this.pcb.selected_fps.contains(&idx) {
                            this.pcb.selected_fps = vec![idx];
                        }
                        this.pcb.selected_track = None;
                        if let Some(hn) = hit_pad_net {
                            this.pcb.highlighted_net = Some(hn);
                        }
                        this.pcb.dragging_fp = Some((idx, off));
                    } else {
                        let tol = (6.0 / this.pcb.zoom).clamp(0.45, 1.5);
                        let hit_tr = this.pcb.board.tracks.iter().enumerate().rev().find(|(_, tr)| {
                            tr.points.windows(2).any(|s| dist_pt_seg(wx, wy, s[0].0, s[0].1, s[1].0, s[1].1) <= tol)
                        });
                        if let Some((ti, tr)) = hit_tr {
                            this.pcb.selected_fp = None;
                            this.pcb.selected_fps.clear();
                            this.pcb.selected_track = Some(ti);
                            if !tr.net.is_empty() {
                                this.pcb.highlighted_net = Some(tr.net.clone());
                            }
                        } else {
                            this.pcb.selected_fp = None;
                            this.pcb.selected_fps.clear();
                            this.pcb.selected_track = None;
                            this.pcb.highlighted_net = None;
                            this.pcb.panning = Some((f32::from(ev.position.x), f32::from(ev.position.y)));
                        }
                    }
                    cx.notify();
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, ev: &MouseDownEvent, w, cx| {
                    w.focus(&this.ui.focus, cx);
                    // 右键点击自定义板框黄色顶点：删除该顶点（保留至少 3 个顶点）
                    if this.pcb.board.custom_outline.len() >= 4 {
                        let (ox, oy, _, _) = this.pcb.bounds.get();
                        let raw_wx = (f32::from(ev.position.x) - ox - this.pcb.pan.0) / this.pcb.zoom;
                        let wx = if this.pcb.flip_view { this.pcb.board.width_mm - raw_wx } else { raw_wx };
                        let wy = (f32::from(ev.position.y) - oy - this.pcb.pan.1) / this.pcb.zoom;
                        let vtx_tol = (10.0 / this.pcb.zoom).clamp(1.2, 4.0);
                        if let Some((vi, _)) = this.pcb.board.custom_outline.iter().enumerate().find(|(_, &(vx, vy))| {
                            (wx - vx).hypot(wy - vy) <= vtx_tol
                        }) {
                            this.pcb_push_undo();
                            this.pcb.board.custom_outline.remove(vi);
                            this.rebake_pcb_3d();
                            cx.notify();
                            return;
                        }
                    }
                    if this.pcb.active_trace.is_some() {
                        this.pcb_commit_active_trace(cx);
                    } else if this.pcb.routing_mode {
                        this.pcb.routing_mode = false;
                        cx.notify();
                    }
                }),
            )
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _w, cx| {
                let (ox, oy, _, _) = this.pcb.bounds.get();
                let raw_wx = (f32::from(ev.position.x) - ox - this.pcb.pan.0) / this.pcb.zoom;
                let wx = if this.pcb.flip_view { this.pcb.board.width_mm - raw_wx } else { raw_wx };
                let wy = (f32::from(ev.position.y) - oy - this.pcb.pan.1) / this.pcb.zoom;
                if let Some((a, _)) = this.pcb.cutout_drag {
                    let g = this.pcb.grid_mm.max(0.5);
                    let b = ((wx / g).round() * g, (wy / g).round() * g);
                    this.pcb.cutout_drag = Some((a, b));
                    cx.notify();
                } else if let Some((ti, vi)) = this.pcb.dragging_track_vtx {
                    let g = this.pcb.grid_mm.max(0.1);
                    if let Some(tr) = this.pcb.board.tracks.get_mut(ti) {
                        if let Some(pt_v) = tr.points.get_mut(vi) {
                            pt_v.0 = (wx / g).round() * g;
                            pt_v.1 = (wy / g).round() * g;
                        }
                    }
                    if this.pcb.push_shove {
                        zs_pcb::highspeed::shove_tracks_away_from(&mut this.pcb.board, ti);
                    }
                    cx.notify();
                } else if let Some((si, last)) = this.pcb.dragging_silk {
                    let dx = ((wx - last.0) * 2.0).round() * 0.5;
                    let dy = ((wy - last.1) * 2.0).round() * 0.5;
                    if dx.abs() > 1e-4 || dy.abs() > 1e-4 {
                        if let Some(st) = this.pcb.board.silk_texts.get_mut(si) {
                            st.x += dx;
                            st.y += dy;
                        }
                        this.pcb.dragging_silk = Some((si, (last.0 + dx, last.1 + dy)));
                        cx.notify();
                    }
                } else if let Some((ci, last)) = this.pcb.dragging_cutout {
                    let dx = ((wx - last.0) * 2.0).round() * 0.5;
                    let dy = ((wy - last.1) * 2.0).round() * 0.5;
                    if dx.abs() > 1e-4 || dy.abs() > 1e-4 {
                        if let Some(poly) = this.pcb.board.cutouts.get_mut(ci) {
                            for p in poly.iter_mut() {
                                p.0 += dx;
                                p.1 += dy;
                            }
                        }
                        this.pcb.dragging_cutout = Some((ci, (last.0 + dx, last.1 + dy)));
                        cx.notify();
                    }
                } else if this.pcb.measure_mode {
                    if let Some((a, _)) = this.pcb.measure_pts {
                        let g = this.pcb.grid_mm.max(0.1);
                        let b = ((wx / g).round() * g, (wy / g).round() * g);
                        this.pcb.measure_pts = Some((a, b));
                        cx.notify();
                    }
                } else if let Some(vi) = this.pcb.dragging_vertex {
                    if let Some(pt) = this.pcb.board.custom_outline.get_mut(vi) {
                        pt.0 = (wx * 2.0).round() * 0.5;
                        pt.1 = (wy * 2.0).round() * 0.5;
                        cx.notify();
                    }
                } else if let Some((a, _)) = this.pcb.box_select {
                    this.pcb.box_select = Some((a, (wx, wy)));
                    cx.notify();
                } else if this.pcb.resizing_board {
                    this.pcb.board.width_mm = ((wx * 2.0).round() * 0.5).clamp(25.0, 400.0);
                    this.pcb.board.height_mm = ((wy * 2.0).round() * 0.5).clamp(25.0, 400.0);
                    cx.notify();
                } else if let Some((idx, (dx, dy))) = this.pcb.dragging_fp {
                    let g = this.pcb.grid_mm.max(0.1);
                    if let Some(fp0) = this.pcb.board.footprints.get(idx) {
                        let nx = ((wx - dx) / g).round() * g;
                        let ny = ((wy - dy) / g).round() * g;
                        let dmx = nx - fp0.x;
                        let dmy = ny - fp0.y;
                        if dmx.abs() > 1e-4 || dmy.abs() > 1e-4 {
                            let group = if this.pcb.selected_fps.len() > 1 && this.pcb.selected_fps.contains(&idx) {
                                this.pcb.selected_fps.clone()
                            } else {
                                vec![idx]
                            };
                            for gi in group {
                                if let Some(fp) = this.pcb.board.footprints.get_mut(gi) {
                                    fp.x += dmx;
                                    fp.y += dmy;
                                }
                            }
                            this.pcb.board.rebuild_ratsnest();
                            cx.notify();
                        }
                    }
                } else if let Some((px, py)) = this.pcb.panning {
                    let nx = f32::from(ev.position.x);
                    let ny = f32::from(ev.position.y);
                    this.pcb.pan.0 += nx - px;
                    this.pcb.pan.1 += ny - py;
                    this.pcb.panning = Some((nx, ny));
                    cx.notify();
                } else if this.pcb.routing_mode {
                    let g = this.pcb.grid_mm.max(0.1);
                    this.pcb.hover_mm = Some(((wx / g).round() * g, (wy / g).round() * g));
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _ev: &MouseUpEvent, _w, cx| {
                    if let Some((a, b)) = this.pcb.cutout_drag.take() {
                        let x0 = a.0.min(b.0);
                        let x1 = a.0.max(b.0);
                        let y0 = a.1.min(b.1);
                        let y1 = a.1.max(b.1);
                        if x1 - x0 >= 2.0 && y1 - y0 >= 2.0 {
                            this.pcb_push_undo();
                            this.pcb.board.cutouts.push(vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1)]);
                            this.pcb.cutout_draw_mode = false;
                            this.show_toast(this.t("已添加板内镂空槽（Cutout）"), t::OK(), cx);
                        }
                        cx.notify();
                        return;
                    }
                    if let Some((a, b)) = this.pcb.box_select.take() {
                        let x0 = a.0.min(b.0);
                        let x1 = a.0.max(b.0);
                        let y0 = a.1.min(b.1);
                        let y1 = a.1.max(b.1);
                        this.pcb.selected_fps = this
                            .pcb
                            .board
                            .footprints
                            .iter()
                            .enumerate()
                            .filter(|(_, fp)| fp.x >= x0 && fp.x <= x1 && fp.y >= y0 && fp.y <= y1)
                            .map(|(i, _)| i)
                            .collect();
                        this.pcb.selected_fp = this.pcb.selected_fps.first().copied();
                        cx.notify();
                        return;
                    }
                    let moved_fp = this.pcb.dragging_fp.take().is_some();
                    let moved_vtx = this.pcb.dragging_vertex.take().is_some();
                    let moved_cut = this.pcb.dragging_cutout.take().is_some();
                    let moved_tv = this.pcb.dragging_track_vtx.take().is_some();
                    let moved_silk = this.pcb.dragging_silk.take().is_some();
                    let resized = this.pcb.resizing_board;
                    this.pcb.resizing_board = false;
                    this.pcb.panning = None;
                    if moved_fp || resized || moved_vtx || moved_cut || moved_tv || moved_silk {
                        this.rebake_pcb_3d();
                        this.pcb.drc_issues = this.pcb.board.check_drc();
                    }
                    cx.notify();
                }),
            )
            .child(
                canvas(
                    move |b: Bounds<Pixels>, _, _| {
                        bounds_cell.set((
                            f32::from(b.origin.x),
                            f32::from(b.origin.y),
                            f32::from(b.size.width),
                            f32::from(b.size.height),
                        ));
                    },
                    move |b: Bounds<Pixels>, _, w: &mut Window, _| {
                        let ox = f32::from(b.origin.x) + pan.0;
                        let oy = f32::from(b.origin.y) + pan.1;
                        let bw_ref = board.width_mm;
                        let pt = |x: f32, y: f32| {
                            let dx = if flip_view { bw_ref - x } else { x };
                            (ox + dx * zoom, oy + y * zoom)
                        };

                        // 1. 异形板卡基板底色 + 动态覆铜 / 内电层平面可视化 + 裁剪网格 + Edge.Cuts 边框 + 镂空槽 + 安装定位孔
                        let outline = board.outline_polygon();
                        let screen_outline: Vec<(f32, f32)> = outline.iter().map(|&(x, y)| pt(x, y)).collect();
                        fill_poly(w, &screen_outline, 0x10281c, 1.0);
                        // 单层独显/内电层视角：完整渲染 In1.Cu (GND) / In2.Cu (5V/3V3) 整面铜箔平面与反焊盘隔离
                        let in1_active = board.layer_count >= 4 && show_in1 && board.inner1_plane_net.is_some()
                            && (!solo_layer || active_layer == PcbLayer::Inner1);
                        let in2_active = board.layer_count >= 4 && show_in2 && board.inner2_plane_net.is_some()
                            && (!solo_layer || active_layer == PcbLayer::Inner2);
                        if in1_active && active_layer == PcbLayer::Inner1 {
                            fill_poly(w, &screen_outline, 0x10b981, if solo_layer { 0.34 } else { 0.14 });
                        }
                        if in2_active && active_layer == PcbLayer::Inner2 {
                            fill_poly(w, &screen_outline, 0xa855f7, if solo_layer { 0.34 } else { 0.14 });
                        }
                        // 顶/底层真实裁剪动态覆铜（自动挖空异网焊盘/过孔/镂空槽，并剔除 < 1.5mm 死铜孤岛）
                        let bot_pour_on = show_bot && board.bottom_pour_net.is_some() && (!solo_layer || active_layer == PcbLayer::Bottom);
                        let top_pour_on = show_top && board.top_pour_net.is_some() && (!solo_layer || active_layer == PcbLayer::Top);
                        let pour_pitch = if board.width_mm.max(board.height_mm) > 120.0 { 1.4 } else { 0.9 };
                        if bot_pour_on {
                            if let Some(pn) = board.bottom_pour_net.as_deref() {
                                let strips = zs_pcb::highspeed::build_clipped_pour_strips(&board, PcbLayer::Bottom, pn, pour_pitch);
                                let sh = (pour_pitch * zoom * 0.95).max(1.2);
                                let alpha = if solo_layer { 0.34 } else { 0.18 };
                                for (y, x0, x1) in strips {
                                    stroke_line(w, pt(x0, y), pt(x1, y), sh, 0x3b82f6, alpha);
                                }
                            }
                        }
                        if top_pour_on {
                            if let Some(pn) = board.top_pour_net.as_deref() {
                                let strips = zs_pcb::highspeed::build_clipped_pour_strips(&board, PcbLayer::Top, pn, pour_pitch);
                                let sh = (pour_pitch * zoom * 0.95).max(1.2);
                                let alpha = if solo_layer { 0.34 } else { 0.18 };
                                for (y, x0, x1) in strips {
                                    stroke_line(w, pt(x0, y), pt(x1, y), sh, 0xef4444, alpha);
                                }
                            }
                        }
                        // 在铜皮层上为非覆铜走线绘制深色隔离带（Clearance Halo），还原真实覆铜避让效果
                        if top_pour_on || bot_pour_on {
                            let clr_px = (board.rules.clearance_mm * 2.0 * zoom).max(2.0);
                            let mut halo_pts: Vec<(f32, f32)> = Vec::new();
                            for tr in &board.tracks {
                                let pour_net = match tr.layer {
                                    PcbLayer::Top if top_pour_on => board.top_pour_net.as_deref(),
                                    PcbLayer::Bottom if bot_pour_on => board.bottom_pour_net.as_deref(),
                                    _ => None,
                                };
                                if let Some(pn) = pour_net {
                                    if tr.net != pn {
                                        halo_pts.clear();
                                        halo_pts.extend(tr.points.iter().map(|&(x, y)| pt(x, y)));
                                        stroke_copper_polyline(w, &halo_pts, (tr.width_mm * zoom).max(1.5) + clr_px, 0x10281c, 0.95);
                                    }
                                }
                            }
                        }
                        let grid_step = if zoom >= 6.0 { 2.0 } else { 5.0 };
                        let mut gx = grid_step;
                        while gx < board.width_mm {
                            let mut gy = grid_step;
                            while gy < board.height_mm {
                                if point_in_poly(gx, gy, &outline) {
                                    let (sx, sy) = pt(gx, gy);
                                    w.paint_quad(fill(
                                        Bounds { origin: point(px(sx), px(sy)), size: gpui_kit::size(px(1.5), px(1.5)) },
                                        rgb(0x214432),
                                    ));
                                }
                                gy += grid_step;
                            }
                            gx += grid_step;
                        }
                        stroke_poly(w, &screen_outline, 2.0, 0xeab308, 0.95);
                        // 板内镂空槽（Cutouts）
                        for hole in &board.cutouts {
                            let sh: Vec<(f32, f32)> = hole.iter().map(|&(x, y)| pt(x, y)).collect();
                            fill_poly(w, &sh, 0x0b111b, 1.0);
                            stroke_poly(w, &sh, 1.8, 0xeab308, 0.95);
                        }
                        // 自定义多边形顶点拖拽手柄（黄点拖移/右键删除 + 绿点 `+` 中点插入）或 参数化板框右下角缩放手柄
                        if !board.custom_outline.is_empty() {
                            let n = board.custom_outline.len();
                            for i in 0..n {
                                let a = board.custom_outline[i];
                                let b_pt = board.custom_outline[(i + 1) % n];
                                let (mx, my) = pt((a.0 + b_pt.0) * 0.5, (a.1 + b_pt.1) * 0.5);
                                fill_circle(w, (mx, my), 3.8, 0x22c55e, 0.92);
                            }
                            for &(vx, vy) in &board.custom_outline {
                                let (sx, sy) = pt(vx, vy);
                                fill_circle(w, (sx, sy), 5.2, 0xeab308, 1.0);
                                fill_circle(w, (sx, sy), 2.2, 0x0b111b, 1.0);
                            }
                        } else {
                            let (rhx, rhy) = pt(board.width_mm, board.height_mm);
                            w.paint_quad(fill(
                                Bounds { origin: point(px(rhx - 4.5), px(rhy - 4.5)), size: gpui_kit::size(px(9.0), px(9.0)) },
                                rgb(0xeab308),
                            ));
                        }
                        if let Some((ca, cb)) = cutout_drag {
                            let (x0, y0) = pt(ca.0.min(cb.0), ca.1.min(cb.1));
                            let (x1, y1) = pt(ca.0.max(cb.0), ca.1.max(cb.1));
                            fill_quad(w, [(x0, y0), (x1, y0), (x1, y1), (x0, y1)], 0xeab308, 0.18);
                            stroke_quad(w, [(x0, y0), (x1, y0), (x1, y1), (x0, y1)], 1.6, 0xeab308, 0.95);
                        }
                        // 2D 安装定位孔（沉金铜环 + 钻孔）
                        let mh_drill_r = board.mounting_hole_drill_mm * 0.5;
                        let mh_outer_r = mh_drill_r + 1.0;
                        for (mx, my) in board.mounting_hole_positions() {
                            let mc = pt(mx, my);
                            fill_circle(w, mc, (mh_outer_r * zoom).max(3.5), pad_metal, 0.95);
                            fill_circle(w, mc, (mh_drill_r * zoom).max(2.0), 0x0b111b, 1.0);
                        }

                        // 2. 多层铜箔走线（支持单层独显：非激活层自动降暗至 0.10，当前层 1.0 高亮！）
                        let layer_alpha = |l: PcbLayer| -> f32 {
                            if solo_layer && l != active_layer { 0.10 } else { 1.0 }
                        };
                        let layers = [
                            (PcbLayer::Bottom, show_bot, 0x3b82f6, layer_alpha(PcbLayer::Bottom)),
                            (PcbLayer::Inner2, show_in2, 0xa855f7, layer_alpha(PcbLayer::Inner2)),
                            (PcbLayer::Inner1, show_in1, 0x10b981, layer_alpha(PcbLayer::Inner1)),
                            (PcbLayer::Top, show_top, 0xef4444, layer_alpha(PcbLayer::Top)),
                        ];
                        let mut screen_pts: Vec<(f32, f32)> = Vec::new();
                        for (layer, vis, col, alpha) in layers {
                            if !vis { continue; }
                            for (ti, tr) in board.tracks.iter().enumerate() {
                                if tr.layer != layer { continue; }
                                let is_sel = sel_track == Some(ti) || hl_net.as_deref() == Some(tr.net.as_str());
                                let lw = (tr.width_mm * zoom).max(1.5) + if is_sel { 2.0 } else { 0.0 };
                                screen_pts.clear();
                                screen_pts.extend(tr.points.iter().map(|&(x, y)| pt(x, y)));
                                let t_col = if is_sel { 0x38bdf8 } else { col };
                                stroke_copper_polyline(w, &screen_pts, lw, t_col, alpha);
                                // 泪滴补强（Teardrops）：在走线首尾连接焊盘/过孔处绘制渐扩三角形铜皮过渡
                                if board.teardrops && screen_pts.len() >= 2 {
                                    let td_len = (0.45 * zoom).clamp(3.0, 10.0);
                                    let td_w = (lw * 0.95).clamp(2.0, 7.0);
                                    for &(a, b) in &[
                                        (screen_pts[0], screen_pts[1]),
                                        (screen_pts[screen_pts.len() - 1], screen_pts[screen_pts.len() - 2]),
                                    ] {
                                        let dx = b.0 - a.0;
                                        let dy = b.1 - a.1;
                                        let len = (dx * dx + dy * dy).sqrt();
                                        if len > 1.5 {
                                            let ux = dx / len;
                                            let uy = dy / len;
                                            let nx = -uy;
                                            let ny = ux;
                                            let tip = (a.0 + ux * td_len.min(len * 0.6), a.1 + uy * td_len.min(len * 0.6));
                                            let base1 = (a.0 + nx * td_w, a.1 + ny * td_w);
                                            let base2 = (a.0 - nx * td_w, a.1 - ny * td_w);
                                            fill_tri(w, [base1, base2, tip], t_col, alpha);
                                        }
                                    }
                                }
                                // 选中单条走线时显示可拖拽拐点手柄（直接拖动修线）
                                if sel_track == Some(ti) {
                                    for &sp_v in &screen_pts {
                                        fill_circle(w, sp_v, 4.0, 0x38bdf8, 1.0);
                                        fill_circle(w, sp_v, 1.8, 0x0b111b, 1.0);
                                    }
                                }
                            }
                        }

                        // 2b. 手动走线实时 45° 橡皮筋预览 + 实时 DRC 短路间距预警红圈
                        if routing_mode {
                            let route_col = match active_layer {
                                PcbLayer::Top => 0xef4444,
                                PcbLayer::Bottom => 0x3b82f6,
                                PcbLayer::Inner1 => 0x10b981,
                                PcbLayer::Inner2 => 0xa855f7,
                            };
                            let rlw = (board.rules.track_width_mm * zoom).max(2.0);
                            let mut drc_warn = false;
                            if let Some((cur_net, pts)) = &active_trace {
                                screen_pts.clear();
                                screen_pts.extend(pts.iter().map(|&(x, y)| pt(x, y)));
                                if let Some(h) = hover_mm {
                                    if let Some(&last_p) = pts.last() {
                                        if route_45 {
                                            for p45 in route_45_elbow(last_p, h) {
                                                screen_pts.push(pt(p45.0, p45.1));
                                            }
                                        } else {
                                            screen_pts.push(pt(h.0, h.1));
                                        }
                                    }
                                    // 实时检测光标是否侵入不同网络焊盘安全间距
                                    if !cur_net.is_empty() {
                                        let lim = board.rules.clearance_mm + board.rules.track_width_mm * 0.5;
                                        'drc_chk: for fp in &board.footprints {
                                            for pad in &fp.pads {
                                                if !pad.net.is_empty() && pad.net != *cur_net {
                                                    let (px_w, py_w) = fp.pad_world_pos(pad);
                                                    if (h.0 - px_w).abs() < pad.w * 0.5 + lim && (h.1 - py_w).abs() < pad.h * 0.5 + lim {
                                                        drc_warn = true;
                                                        break 'drc_chk;
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                                stroke_copper_polyline(w, &screen_pts, rlw, if drc_warn { 0xf43f5e } else { route_col }, 0.90);
                            }
                            if let Some(h) = hover_mm {
                                let hc = pt(h.0, h.1);
                                fill_circle(w, hc, if drc_warn { 7.5 } else { 4.0 }, if drc_warn { 0xf43f5e } else { route_col }, 0.92);
                            }
                        }

                        // 3. 过孔（Via：真实圆形焊环 + 钻孔）
                        for v in &board.vias {
                            let (vx, vy) = pt(v.x, v.y);
                            let r = (v.outer_mm * 0.5 * zoom).max(2.5);
                            let dr = (v.drill_mm * 0.5 * zoom).max(1.2);
                            fill_circle(w, (vx, vy), r, pad_metal, 1.0);
                            fill_circle(w, (vx, vy), dr, 0x0b111b, 1.0);
                        }

                        // 4. 封装旋转外框 + 焊盘（区分正面 Top 与背面 Bottom）
                        for (fi, fp) in board.footprints.iter().enumerate() {
                            let rad = fp.rotation_deg.to_radians();
                            let (sr, cr) = rad.sin_cos();
                            let hw = fp.body_w * 0.5;
                            let hh = fp.body_h * 0.5;
                            let local = [(-hw, -hh), (hw, -hh), (hw, hh), (-hw, hh)];
                            let corners: [(f32, f32); 4] = local.map(|(lx, ly)| {
                                pt(fp.x + lx * cr - ly * sr, fp.y + lx * sr + ly * cr)
                            });
                            let is_fp_sel = sel_fp == Some(fi) || sel_fps.contains(&fi);
                            let silk = if is_fp_sel {
                                0x38bdf8
                            } else if fp.side == PcbLayer::Bottom {
                                0x60a5fa
                            } else {
                                0xe2e8f0
                            };
                            if show_silk || is_fp_sel {
                                stroke_quad(w, corners, if is_fp_sel { 2.0 } else { 1.2 }, silk, 0.9);
                            }

                            for pad in &fp.pads {
                                let (wx, wy) = fp.pad_world_pos(pad);
                                let (sx, sy) = pt(wx, wy);
                                let pw = (pad.w * zoom).max(3.0);
                                let ph = (pad.h * zoom).max(3.0);
                                let is_net_hl = !pad.net.is_empty() && hl_net.as_deref() == Some(pad.net.as_str());
                                // 热焊盘十字连接线（Thermal Relief：当焊盘属于当前铺铜网时显示十字花连接）
                                let is_pour_pad = !pad.net.is_empty()
                                    && (board.top_pour_net.as_deref() == Some(pad.net.as_str())
                                        || board.bottom_pour_net.as_deref() == Some(pad.net.as_str()));
                                if is_pour_pad && zoom >= 4.0 {
                                    let sp = (pw.max(ph) * 0.85).max(5.0);
                                    stroke_line(w, (sx - sp, sy), (sx + sp, sy), 1.4, 0xf59e0b, 0.75);
                                    stroke_line(w, (sx, sy - sp), (sx, sy + sp), 1.4, 0xf59e0b, 0.75);
                                }
                                let col = if is_net_hl {
                                    0x38bdf8
                                } else {
                                    match pad.layer {
                                        PadLayer::Top => pad_metal,
                                        PadLayer::Bottom => 0x60a5fa,
                                        PadLayer::Through => pad_metal,
                                    }
                                };
                                w.paint_quad(fill(
                                    Bounds { origin: point(px(sx - pw * 0.5), px(sy - ph * 0.5)), size: gpui_kit::size(px(pw), px(ph)) },
                                    rgb(col),
                                ));
                                if pad.drill_mm > 0.05 {
                                    let d = (pad.drill_mm * zoom).max(1.8);
                                    w.paint_quad(fill(
                                        Bounds { origin: point(px(sx - d * 0.5), px(sy - d * 0.5)), size: gpui_kit::size(px(d), px(d)) },
                                        rgb(0x0b111b),
                                    ));
                                }
                            }
                        }

                        // 5. 飞线（Ratsnest）+ 框选虚线框 + 测距尺
                        if show_rat {
                            for l in &board.ratsnest {
                                let is_hl = hl_net.as_deref() == Some(l.net.as_str());
                                stroke_line(w, pt(l.a.0, l.a.1), pt(l.b.0, l.b.1), if is_hl { 1.8 } else { 1.0 }, if is_hl { 0x38bdf8 } else { 0xfde047 }, if is_hl { 0.92 } else { 0.42 });
                            }
                        }
                        // 5b. 板面自定义丝印文字（2D 可直接拖拽定位）
                        if show_silk {
                            for st in &board.silk_texts {
                                let col = if st.layer == PcbLayer::Bottom { 0x93c5fd } else { 0xf8fafc };
                                draw_3d_vector_text(
                                    w,
                                    &|x, y, _| (pt(x, y), 0.0),
                                    (st.x, st.y),
                                    0.0,
                                    0.0,
                                    &st.text,
                                    st.size_mm,
                                    (zoom * 0.22).clamp(1.0, 2.2),
                                    col,
                                    0.92,
                                    flip_view ^ (st.layer == PcbLayer::Bottom),
                                );
                            }
                        }
                        if let Some((a, b)) = box_select {
                            let (x0, y0) = pt(a.0.min(b.0), a.1.min(b.1));
                            let (x1, y1) = pt(a.0.max(b.0), a.1.max(b.1));
                            fill_quad(w, [(x0, y0), (x1, y0), (x1, y1), (x0, y1)], 0x38bdf8, 0.12);
                            stroke_quad(w, [(x0, y0), (x1, y0), (x1, y1), (x0, y1)], 1.4, 0x38bdf8, 0.9);
                        }
                        if let Some((a, b)) = measure_pts {
                            let sa = pt(a.0, a.1);
                            let sb = pt(b.0, b.1);
                            stroke_line(w, sa, sb, 1.8, 0x38bdf8, 0.95);
                            fill_circle(w, sa, 3.5, 0x38bdf8, 1.0);
                            fill_circle(w, sb, 3.5, 0x38bdf8, 1.0);
                        }
                    },
                )
                .size_full(),
            )
            .children(fp_labels.into_iter().map(|(sx, sy, txt, is_bot, is_sel)| {
                div()
                    .absolute()
                    .left(px(sx))
                    .top(px(sy))
                    .text_size(px(font_px))
                    .text_color(rgb(if is_sel {
                        0x38bdf8
                    } else if is_bot {
                        0x93c5fd
                    } else {
                        0xf8fafc
                    }))
                    .child(txt)
            }))
            .child(
                div()
                    .absolute()
                    .left_3()
                    .bottom_3()
                    .px_2()
                    .py_1()
                    .rounded(px(t::R_SM))
                    .bg(rgb(0x111827))
                    .border_1()
                    .border_color(rgb(0x334155))
                    .text_size(px(t::fs(t::FS_XS)))
                    .text_color(rgb(0xe2e8f0))
                    .child(stats_txt),
            )
    }

    /// 360° 无死角双面 3D 板卡渲染视图（`Cmd+4`：预烘焙单模型聚合 + LOD + 严格三阶段分层 + 精确背面剔除，200+ 器件依旧丝滑 60FPS）。
    pub(crate) fn view_3d_canvas(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let board = self.pcb.board.clone();
        let mesh_cache = self.pcb.mesh_cache.clone();
        let baked_3d = self.pcb.baked_3d.clone();
        let yaw = self.pcb.yaw;
        let pitch = self.pcb.pitch;
        let zoom_3d = self.pcb.zoom_3d;
        let mask_col = self.pcb.solder_mask;
        let xray_3d = self.pcb.xray_3d;
        let slice_3d = self.pcb.slice_3d;
        let looking_top = pitch.cos() >= 0.0;
        let side_name = if looking_top { self.t("正面") } else { self.t("背面") };
        let hint_txt = format!(
            "3D ({side_name}) · {}L · {:.0}×{:.0}×{:.1}mm · {} {} · {}",
            board.layer_count,
            board.width_mm,
            board.height_mm,
            board.thickness_mm,
            board.footprints.len(),
            self.t("器件"),
            self.t("左键拖拽旋转 · 滚轮缩放")
        );

        div()
            .id("view-3d-canvas-root")
            .relative()
            .flex_1()
            .h_full()
            .overflow_hidden()
            .bg(rgb(0x0d1422))
            .on_scroll(cx.listener(|this, ev: &ScrollEvent, _w, cx| {
                let dy = match ev.delta {
                    ScrollDelta::Pixels(p) => f32::from(p.y),
                    ScrollDelta::Lines(p) => p.y * 24.0,
                };
                this.pcb.zoom_3d = (this.pcb.zoom_3d * (dy * 0.0025).exp()).clamp(1.2, 24.0);
                cx.notify();
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, ev: &MouseDownEvent, w, cx| {
                    w.focus(&this.ui.focus, cx);
                    this.pcb.orbit_drag = Some((f32::from(ev.position.x), f32::from(ev.position.y)));
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _w, cx| {
                if let Some((px, py)) = this.pcb.orbit_drag {
                    let nx = f32::from(ev.position.x);
                    let ny = f32::from(ev.position.y);
                    // 完整 360° 自由球面旋转：可无缝翻过板边查看背面！
                    this.pcb.yaw += (nx - px) * 0.009;
                    this.pcb.pitch = (this.pcb.pitch + (ny - py) * 0.009).rem_euclid(std::f32::consts::TAU);
                    this.pcb.orbit_drag = Some((nx, ny));
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _ev: &MouseUpEvent, _w, cx| {
                    this.pcb.orbit_drag = None;
                    cx.notify();
                }),
            )
            .child(
                canvas(
                    |_, _, _| {},
                    move |b: Bounds<Pixels>, _, w: &mut Window, _| {
                        let cx_s = f32::from(b.origin.x) + f32::from(b.size.width) * 0.5;
                        let cy_s = f32::from(b.origin.y) + f32::from(b.size.height) * 0.5;
                        let bw = board.width_mm;
                        let bh = board.height_mm;
                        let th = board.thickness_mm;
                        let cam_dist = bw.max(bh) * 2.8 + 120.0;
                        let pad_metal = board.finish.pad_rgb();
                        let core_edge = board.material.core_edge_rgb();

                        // 稳定右手系球面轨道投影：
                        // pitch = 0 → 正面俯视 (+Z 朝向相机), pitch = π/2 → 侧视, pitch = π → 背面仰视 (-Z 朝向相机)
                        let (sy, cy) = yaw.sin_cos();
                        let (sp, cp) = pitch.sin_cos();
                        let proj = |x: f32, y: f32, z: f32| -> ((f32, f32), f32) {
                            let dx = x - bw * 0.5;
                            let dy = y - bh * 0.5;
                            // 绕 Z 轴旋转 yaw
                            let rx = dx * cy - dy * sy;
                            let ry = dx * sy + dy * cy;
                            // 绕 X 轴旋转 pitch
                            let sy2 = ry * cp - z * sp;
                            let cz = ry * sp + z * cp; // 相机轴深度（越大越靠近相机）
                            let persp = cam_dist / (cam_dist - cz).max(60.0);
                            ((cx_s + rx * zoom_3d * persp, cy_s + sy2 * zoom_3d * persp), cz)
                        };

                        // 绘制任意轮廓多边形拉伸的 3D PCB 基板（支持矩形/圆角/圆形/跑道形/八角/L 形，按深度排序侧壁无穿模）
                        let draw_extruded_board_3d = |w: &mut Window,
                                                      poly: &[(f32, f32)],
                                                      z0: f32,
                                                      z1: f32,
                                                      top_col: u32,
                                                      side_col: u32,
                                                      edge_col: u32| {
                            let n = poly.len();
                            if n < 3 {
                                return;
                            }
                            let bot_proj: Vec<((f32, f32), f32)> = poly.iter().map(|&(x, y)| proj(x, y, z0)).collect();
                            let top_proj: Vec<((f32, f32), f32)> = poly.iter().map(|&(x, y)| proj(x, y, z1)).collect();
                            let bot_pts: Vec<(f32, f32)> = bot_proj.iter().map(|p| p.0).collect();
                            let top_pts: Vec<(f32, f32)> = top_proj.iter().map(|p| p.0).collect();

                            // 1. 远端板面
                            let board_alpha = if xray_3d { 0.34 } else { 1.0 };
                            if looking_top {
                                fill_poly(w, &bot_pts, shade_rgb(top_col, 0.92), board_alpha);
                            } else {
                                fill_poly(w, &top_pts, shade_rgb(top_col, 1.00), board_alpha);
                            }

                            // 2. 沿轮廓每条边生成朝外的 FR-4 基材侧壁（按相机深度从远到近绘制，完美支持凹多边形 L 形）
                            let mut side_walls: Vec<(f32, [(f32, f32); 4], u32)> = Vec::with_capacity(n);
                            for i in 0..n {
                                let j = (i + 1) % n;
                                let q = [bot_pts[i], bot_pts[j], top_pts[j], top_pts[i]];
                                if signed_area_2d(q) > 0.15 {
                                    let ex = poly[j].0 - poly[i].0;
                                    let ey = poly[j].1 - poly[i].1;
                                    let elen = ex.hypot(ey).max(1e-4);
                                    // PCB 轮廓为 Y 向下顺时针，外法线为 (ey, -ex) / elen
                                    let nx = ey / elen;
                                    let ny = -ex / elen;
                                    let ndl = (nx * 0.34 - ny * 0.44).clamp(-1.0, 1.0);
                                    let shade = (0.76 + 0.16 * ndl).clamp(0.58, 0.94);
                                    let cz = (bot_proj[i].1 + bot_proj[j].1 + top_proj[j].1 + top_proj[i].1) * 0.25;
                                    side_walls.push((cz, q, shade_rgb(side_col, shade)));
                                }
                            }
                            side_walls.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
                            for (_, q, col) in side_walls {
                                fill_quad(w, q, col, board_alpha);
                            }

                            // 3. 近端板面 + 精致边缘描边 + 板内镂空槽
                            if looking_top {
                                fill_poly(w, &top_pts, shade_rgb(top_col, 1.00), board_alpha);
                                stroke_poly(w, &top_pts, 0.9, edge_col, 0.55);
                            } else {
                                fill_poly(w, &bot_pts, shade_rgb(top_col, 0.92), board_alpha);
                                stroke_poly(w, &bot_pts, 0.9, edge_col, 0.55);
                            }
                            let z_cut = if looking_top { z1 } else { z0 };
                            for hole in &board.cutouts {
                                let hpts: Vec<(f32, f32)> = hole.iter().map(|&(x, y)| proj(x, y, z_cut).0).collect();
                                fill_poly(w, &hpts, 0x0d1422, 1.0);
                                stroke_poly(w, &hpts, 1.0, side_col, 0.85);
                            }
                        };

                        let draw_side_traces_and_pads = |w: &mut Window, side: PcbLayer| {
                            let z_surf = if side == PcbLayer::Top { 0.04 } else { -th - 0.04 };
                            let tr_col = if side == PcbLayer::Top {
                                shade_rgb(mask_col, 1.85)
                            } else {
                                0x60a5fa
                            };
                            let mut pts_3d: Vec<(f32, f32)> = Vec::new();
                            for tr in &board.tracks {
                                if tr.layer != side { continue; }
                                pts_3d.clear();
                                pts_3d.extend(tr.points.iter().map(|&(x, y)| proj(x, y, z_surf).0));
                                stroke_copper_polyline(w, &pts_3d, (tr.width_mm * zoom_3d * 0.65).max(1.2), tr_col, 1.0);
                            }
                            for fp in &board.footprints {
                                for pad in &fp.pads {
                                    let on_side = match (side, pad.layer) {
                                        (PcbLayer::Top, PadLayer::Top | PadLayer::Through) => true,
                                        (PcbLayer::Bottom, PadLayer::Bottom | PadLayer::Through) => true,
                                        _ => false,
                                    };
                                    if !on_side { continue; }
                                    let (wx, wy) = fp.pad_world_pos(pad);
                                    let p0 = proj(wx - pad.w * 0.5, wy - pad.h * 0.5, z_surf).0;
                                    let p1 = proj(wx + pad.w * 0.5, wy - pad.h * 0.5, z_surf).0;
                                    let p2 = proj(wx + pad.w * 0.5, wy + pad.h * 0.5, z_surf).0;
                                    let p3 = proj(wx - pad.w * 0.5, wy + pad.h * 0.5, z_surf).0;
                                    fill_quad(w, [p0, p1, p2, p3], pad_metal, 0.95);
                                }
                            }
                            // 过孔：严格 3D 透视投影贴合板面（密集板使用 4 顶点贴片加速，常规板使用 10 边 3D 扁平圆盘）
                            let fast_vias = board.vias.len() > 80;
                            for v in &board.vias {
                                let r = v.outer_mm * 0.5;
                                if fast_vias {
                                    let p0 = proj(v.x - r, v.y - r, z_surf).0;
                                    let p1 = proj(v.x + r, v.y - r, z_surf).0;
                                    let p2 = proj(v.x + r, v.y + r, z_surf).0;
                                    let p3 = proj(v.x - r, v.y + r, z_surf).0;
                                    fill_quad(w, [p0, p1, p2, p3], pad_metal, 0.92);
                                } else {
                                    fill_3d_disk(w, &proj, v.x, v.y, z_surf, r, 10, pad_metal, 0.96);
                                    fill_3d_disk(w, &proj, v.x, v.y, z_surf, v.drill_mm * 0.5, 10, 0x0b111b, 1.0);
                                }
                            }

                            // 工业安装定位孔（严格 3D 投影贴合板面，随视角自然压扁为椭圆，绝不竖起）
                            let mh_drill_r = board.mounting_hole_drill_mm * 0.5;
                            let mh_outer_r = mh_drill_r + 1.0;
                            for (mx, my) in board.mounting_hole_positions() {
                                fill_3d_disk(w, &proj, mx, my, z_surf, mh_outer_r, 18, pad_metal, 0.95);
                                fill_3d_disk(w, &proj, mx, my, z_surf, mh_drill_r, 16, 0x0b111b, 1.0);
                            }

                            // 器件接地投影（柔和接触阴影，增强贴装立体真实感）
                            let z_shadow = if side == PcbLayer::Top { 0.03 } else { -th - 0.03 };
                            for fp in &board.footprints {
                                if fp.side != side {
                                    continue;
                                }
                                let (sr, cr) = fp.rotation_deg.to_radians().sin_cos();
                                let (x0, x1, y0, y1) = mesh_cache
                                    .get(&fp.footprint)
                                    .or_else(|| mesh_cache.get(&fp.component))
                                    .filter(|m| m.aligned)
                                    .map(|m| (m.bounds_xy[0], m.bounds_xy[1], m.bounds_xy[2], m.bounds_xy[3]))
                                    .unwrap_or((-fp.body_w * 0.5, fp.body_w * 0.5, -fp.body_h * 0.5, fp.body_h * 0.5));
                                let sh_ox = 0.55f32;
                                let sh_oy = 0.65f32;
                                let sq = [
                                    proj(fp.x + sh_ox + x0 * cr - y0 * sr, fp.y + sh_oy + x0 * sr + y0 * cr, z_shadow).0,
                                    proj(fp.x + sh_ox + x1 * cr - y0 * sr, fp.y + sh_oy + x1 * sr + y0 * cr, z_shadow).0,
                                    proj(fp.x + sh_ox + x1 * cr - y1 * sr, fp.y + sh_oy + x1 * sr + y1 * cr, z_shadow).0,
                                    proj(fp.x + sh_ox + x0 * cr - y1 * sr, fp.y + sh_oy + x0 * sr + y1 * cr, z_shadow).0,
                                ];
                                fill_quad(w, sq, 0x030c07, 0.34);
                            }

                            // 3D 板面白色丝印钢印（密集板自动隐藏微小 0402 丝印，避免长位号互相重叠穿插）
                            let z_silk = if side == PcbLayer::Top { 0.06 } else { -th - 0.06 };
                            let mirror_x = side == PcbLayer::Bottom;
                            let silk_w = (zoom_3d * 0.16).clamp(0.85, 1.8);
                            let dense_silk = board.footprints.len() > 48 && zoom_3d < 16.0;
                            for fp in &board.footprints {
                                if fp.side != side {
                                    continue;
                                }
                                let is_tiny_smd = fp.body_w.max(fp.body_h) <= 2.2;
                                if dense_silk && is_tiny_smd {
                                    continue;
                                }
                                let (sr, cr) = fp.rotation_deg.to_radians().sin_cos();
                                let (x0, x1, y0, y1) = mesh_cache
                                    .get(&fp.footprint)
                                    .or_else(|| mesh_cache.get(&fp.component))
                                    .filter(|m| m.aligned)
                                    .map(|m| (m.bounds_xy[0] - 0.35, m.bounds_xy[1] + 0.35, m.bounds_xy[2] - 0.35, m.bounds_xy[3] + 0.35))
                                    .unwrap_or((-fp.body_w * 0.5 - 0.35, fp.body_w * 0.5 + 0.35, -fp.body_h * 0.5 - 0.35, fp.body_h * 0.5 + 0.35));
                                let q = [
                                    proj(fp.x + x0 * cr - y0 * sr, fp.y + x0 * sr + y0 * cr, z_silk).0,
                                    proj(fp.x + x1 * cr - y0 * sr, fp.y + x1 * sr + y0 * cr, z_silk).0,
                                    proj(fp.x + x1 * cr - y1 * sr, fp.y + x1 * sr + y1 * cr, z_silk).0,
                                    proj(fp.x + x0 * cr - y1 * sr, fp.y + x0 * sr + y1 * cr, z_silk).0,
                                ];
                                stroke_quad(w, q, silk_w, 0xf1f5f9, 0.78);
                                // Pin-1 白色极性圆点（仅芯片/多脚器件显示）
                                if fp.pads.len() >= 4 {
                                    let p1x = fp.x + (x0 - 0.65) * cr - (y0 + 0.6) * sr;
                                    let p1y = fp.y + (x0 - 0.65) * sr + (y0 + 0.6) * cr;
                                    fill_3d_disk(w, &proj, p1x, p1y, z_silk, 0.32, 8, 0xf8fafc, 0.9);
                                }
                                // 位号白色丝印（按器件物理尺寸自适应字高，杜绝小阻容长位号压到相邻芯片上）
                                let lbl_h = if is_tiny_smd {
                                    0.70
                                } else {
                                    (fp.body_w.min(fp.body_h) * 0.24).clamp(1.0, 1.9)
                                };
                                let off_y = y0 - lbl_h * 0.72 - 0.45;
                                let lx_c = fp.x - off_y * sr;
                                let ly_c = fp.y + off_y * cr;
                                draw_3d_vector_text(
                                    w,
                                    &proj,
                                    (lx_c, ly_c),
                                    z_silk,
                                    fp.rotation_deg,
                                    &fp.refdes,
                                    lbl_h,
                                    silk_w,
                                    0xf8fafc,
                                    0.88,
                                    mirror_x,
                                );
                            }
                            // 用户自定义板面丝印文字（3D 同步投影）
                            for st in &board.silk_texts {
                                if st.layer == side {
                                    draw_3d_vector_text(
                                        w,
                                        &proj,
                                        (st.x, st.y),
                                        z_silk,
                                        0.0,
                                        &st.text,
                                        st.size_mm,
                                        silk_w,
                                        0xf8fafc,
                                        0.92,
                                        mirror_x,
                                    );
                                }
                            }
                            // 板卡顶部安全留白区工业丝印钢印（居中放置，彻底避开四角圆角、安装孔与底边接口/排针）
                            let stamp_top = format!(
                                "{}  {}L  {:.0}X{:.0}MM  REV1.0  ZHUL-EDA",
                                board.name.to_ascii_uppercase(),
                                board.layer_count,
                                bw,
                                bh
                            );
                            let stamp_h = (bw.min(bh) * 0.018).clamp(1.2, 2.2);
                            draw_3d_vector_text(
                                w,
                                &proj,
                                (bw * 0.50, stamp_h * 1.45 + 0.6),
                                z_silk,
                                0.0,
                                &stamp_top,
                                stamp_h,
                                (silk_w * 1.05).clamp(0.9, 1.9),
                                0xf8fafc,
                                0.82,
                                mirror_x,
                            );
                        };

                        let draw_side_components = |w: &mut Window, side: PcbLayer| {
                            // 预烘焙单模型极速渲染：整面器件已聚合为一个世界坐标顶点/三角面缓冲，旋转拖拽零 per-part 变换与哈希查找！
                            let side_mesh = if side == PcbLayer::Top { &baked_3d.top } else { &baked_3d.bottom };
                            let lx = 0.34f32;
                            let ly = -0.44f32;
                            let lz = 0.83f32;
                            let hx = 0.18f32;
                            let hy = -0.23f32;
                            let hz = 0.95f32;
                            // 保持恒定极小背面剔除阈值，拖拽旋转时绝不丢弃微小阻容/LED/引脚/细分外壳三角面
                            let min_area = 0.12f32;

                            if !side_mesh.verts.is_empty() {
                                let proj_verts: Vec<((f32, f32), f32)> = side_mesh
                                    .verts
                                    .iter()
                                    .map(|&[wx, wy, wz]| proj(wx, wy, wz))
                                    .collect();
                                // 1. 先按器件整体相机深度由远及近排序，杜绝远器件高 tier 穿模遮挡近器件（支持 3D 剖切截面裁切）
                                let slice_x_max = bw * slice_3d;
                                let mut part_order: Vec<(f32, usize, usize)> = side_mesh
                                    .parts
                                    .iter()
                                    .filter(|p| slice_3d >= 0.99 || p.center[0] <= slice_x_max)
                                    .map(|p| (proj(p.center[0], p.center[1], p.center[2]).1, p.tri_start, p.tri_end))
                                    .collect();
                                part_order.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
                                // 2. 每个器件内部独立按 (tier, avg_z) 排序并绘制（配合大三角面细分彻底消除自穿模）
                                let mut vis_tris: Vec<(u8, f32, [(f32, f32); 3], u32)> = Vec::new();
                                for (_, t_start, t_end) in part_order {
                                    vis_tris.clear();
                                    for &([i0, i1, i2], base_col, [rnx, rny, rnz], tier) in &side_mesh.tris[t_start..t_end] {
                                        let (pa, za) = proj_verts[i0 as usize];
                                        let (pb, zb) = proj_verts[i1 as usize];
                                        let (pc, zc) = proj_verts[i2 as usize];
                                        if signed_area_tri(pa, pb, pc) <= min_area {
                                            continue;
                                        }
                                        let ndl = (rnx * lx + rny * ly + rnz * lz).clamp(-0.3, 1.0);
                                        let diffuse = (0.52 + 0.52 * ndl.max(0.0)).clamp(0.42, 1.08);
                                        let spec = if is_metallic_rgb(base_col) {
                                            let ndh = (rnx * hx + rny * hy + rnz * hz).max(0.0);
                                            ndh.powi(18) * 0.34
                                        } else {
                                            let ndh = (rnx * hx + rny * hy + rnz * hz).max(0.0);
                                            ndh.powi(24) * 0.08
                                        };
                                        let lit = shade_rgb_pbr(base_col, diffuse, spec);
                                        let avg_z = (za + zb + zc) * (1.0 / 3.0);
                                        vis_tris.push((tier, avg_z, [pa, pb, pc], lit));
                                    }
                                    vis_tris.sort_by(|a, b| {
                                        a.0.cmp(&b.0)
                                            .then_with(|| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal))
                                    });
                                    for (_, _, tri_pts, lit) in &vis_tris {
                                        fill_tri(w, *tri_pts, *lit, 1.0);
                                    }
                                }
                            }

                            // 芯片 / 模组 / 继电器顶面激光镭雕型号文字（拖拽旋转时同样保持稳定显示，不闪烁不消失）
                            let show_top_mark =
                                (side == PcbLayer::Top && looking_top) || (side == PcbLayer::Bottom && !looking_top);
                            if show_top_mark {
                                for fp in &board.footprints {
                                    if fp.side != side {
                                        continue;
                                    }
                                    let is_connector = ConnectorKind::detect_from_name(&fp.footprint).is_some();
                                    let c_low = fp.component.to_ascii_lowercase();
                                    let skip_mark = is_connector
                                        || c_low.contains("button")
                                        || c_low.contains("switch")
                                        || c_low.contains("led")
                                        || c_low.contains("ws2812")
                                        || c_low.contains("fuse")
                                        || c_low.contains("resistor")
                                        || c_low.contains("capacitor")
                                        || c_low.contains("diode");
                                    if skip_mark || fp.body_w.min(fp.body_h) < 3.6 || fp.pads.len() < 4 {
                                        continue;
                                    }
                                    let top_h = mesh_cache
                                        .get(&fp.footprint)
                                        .or_else(|| mesh_cache.get(&fp.component))
                                        .map(|m| m.size_mm[2])
                                        .unwrap_or(fp.model_3d.size_mm[2])
                                        .max(0.5);
                                    let z_mark = if side == PcbLayer::Top {
                                        0.08 + top_h + 0.04
                                    } else {
                                        -th - 0.08 - top_h - 0.04
                                    };
                                    let raw_label = if fp.component.contains("esp32s3") {
                                        "ESP32-S3".to_string()
                                    } else if fp.component.contains("esp32") {
                                        "ESP32-WROOM".to_string()
                                    } else if fp.component.starts_with("mcu.") {
                                        fp.component.trim_start_matches("mcu.").to_ascii_uppercase()
                                    } else {
                                        fp.component.to_ascii_uppercase()
                                    };
                                    let mark_txt: String = raw_label.chars().take(12).collect();
                                    let max_w = fp.body_w * 0.72;
                                    let char_h = (max_w / (mark_txt.len().max(2) as f32 * 0.82))
                                        .min(fp.body_h * 0.24)
                                        .clamp(0.75, 2.2);
                                    let is_metal_can = fp.component.contains("esp32");
                                    let mark_col = if is_metal_can { 0x1e293b } else { 0xe2e8f0 };
                                    draw_3d_vector_text(
                                        w,
                                        &proj,
                                        (fp.x, fp.y - char_h * 0.55),
                                        z_mark,
                                        fp.rotation_deg,
                                        &mark_txt,
                                        char_h,
                                        (zoom_3d * 0.16).clamp(0.85, 1.8),
                                        mark_col,
                                        0.86,
                                        side == PcbLayer::Bottom,
                                    );
                                    let sub_txt: String = fp.refdes.to_ascii_uppercase().chars().take(8).collect();
                                    draw_3d_vector_text(
                                        w,
                                        &proj,
                                        (fp.x, fp.y + char_h * 0.85),
                                        z_mark,
                                        fp.rotation_deg,
                                        &sub_txt,
                                        char_h * 0.72,
                                        (zoom_3d * 0.13).clamp(0.75, 1.5),
                                        mark_col,
                                        0.68,
                                        side == PcbLayer::Bottom,
                                    );
                                }
                            }
                        };

                        // 严格三阶段分层绘制：远侧 → 板卡本体 → 近侧（彻底消灭闪烁与 Z-fighting！）
                        let (far_side, near_side) = if looking_top {
                            (PcbLayer::Bottom, PcbLayer::Top)
                        } else {
                            (PcbLayer::Top, PcbLayer::Bottom)
                        };
                        draw_side_components(w, far_side);
                        let mut board_outline = board.outline_polygon();
                        if slice_3d < 0.99 {
                            let sx_max = bw * slice_3d;
                            for p in &mut board_outline {
                                if p.0 > sx_max {
                                    p.0 = sx_max;
                                }
                            }
                        }
                        draw_extruded_board_3d(w, &board_outline, -th, 0.0, mask_col, core_edge, 0x0b111b);
                        // 3D X 光透视模式：直接透视内层（In1/In2/背面）铜箔走线与贯穿式沉金过孔铜柱！
                        if xray_3d {
                            let mut xpts: Vec<(f32, f32)> = Vec::new();
                            for (layer, z_l, col) in [
                                (PcbLayer::Bottom, -th - 0.03, 0x60a5fa),
                                (PcbLayer::Inner2, -th * 0.66, 0xc084fc),
                                (PcbLayer::Inner1, -th * 0.33, 0x34d399),
                            ] {
                                for tr in &board.tracks {
                                    if tr.layer != layer { continue; }
                                    xpts.clear();
                                    xpts.extend(tr.points.iter().map(|&(x, y)| proj(x, y, z_l).0));
                                    stroke_copper_polyline(w, &xpts, (tr.width_mm * zoom_3d * 0.65).max(1.2), col, 0.88);
                                }
                            }
                            for v in &board.vias {
                                let pa = proj(v.x, v.y, 0.02).0;
                                let pb = proj(v.x, v.y, -th - 0.02).0;
                                stroke_line(w, pa, pb, (v.outer_mm * zoom_3d * 0.55).clamp(1.2, 4.0), pad_metal, 0.88);
                            }
                        }
                        draw_side_traces_and_pads(w, near_side);
                        draw_side_components(w, near_side);
                    },
                )
                .size_full(),
            )
            .child(
                div()
                    .absolute()
                    .left_3()
                    .bottom_3()
                    .px_2()
                    .py_1()
                    .rounded(px(t::R_SM))
                    .bg(rgb(0x111827))
                    .border_1()
                    .border_color(rgb(0x334155))
                    .text_size(px(t::fs(t::FS_XS)))
                    .text_color(rgb(0xe2e8f0))
                    .child(hint_txt),
            )
    }

    /// PCB / 3D 视图专属右侧属性面板（板卡尺寸、2/4/6 层叠层、FR-4/铝基板/罗杰斯/柔性板材质、沉金/喷锡/OSP、设计规则、图层显隐、选中封装旋转/翻面/变体切换、DRC 列表）。
    pub(crate) fn pcb_inspector(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut body = div().flex().flex_col().gap_2();

        // 1. 选中封装编辑区
        if let Some(fi) = self.pcb.selected_fp {
            if let Some(fp) = self.pcb.board.footprints.get(fi).cloned() {
                let side_lbl = if fp.side == PcbLayer::Bottom { self.t("背面") } else { self.t("正面") };
                let variants: Vec<String> = self
                    .lib
                    .get(&fp.component)
                    .and_then(|p| p.pcb.as_ref())
                    .filter(|pcb| pcb.variants.len() > 1)
                    .map(|pcb| pcb.variants.iter().map(|v| v.footprint.clone()).collect())
                    .unwrap_or_default();
                let var_pills: Vec<gpui_kit::Div> = variants
                    .into_iter()
                    .map(|vname| {
                        let active = fp.footprint.eq_ignore_ascii_case(&vname);
                        let vname_c = vname.clone();
                        div()
                            .px(px(5.0))
                            .py(px(1.5))
                            .rounded(px(t::R_SM))
                            .bg(rgb(if active { t::ACCENT_SOFT() } else { t::BG0() }))
                            .border_1()
                            .border_color(rgb(if active { t::ACCENT() } else { t::LINE() }))
                            .text_size(px(t::fs(t::FS_XS)))
                            .text_color(rgb(if active { t::TEXT() } else { t::TEXT2() }))
                            .cursor_pointer()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _ev: &MouseDownEvent, _w, cx| {
                                    cx.stop_propagation();
                                    this.pcb_apply_footprint_variant(fi, &vname_c, cx);
                                }),
                            )
                            .child(vname)
                    })
                    .collect();

                body = body
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(div().text_size(px(t::fs(t::FS_MD))).text_color(rgb(t::TEXT())).child(format!("{} · {}", fp.refdes, fp.footprint)))
                            .child(div().px_1().rounded(px(t::R_SM)).bg(rgb(t::ACCENT_SOFT())).text_size(px(t::fs(t::FS_XS))).text_color(rgb(t::ACCENT())).child(side_lbl)),
                    )
                    .child(self.stepper("X (mm)", format!("{:.1}", fp.x), cx, move |this, d| {
                        if let Some(f) = this.pcb.board.footprints.get_mut(fi) {
                            f.x = (f.x + d * 0.5).clamp(2.0, this.pcb.board.width_mm - 2.0);
                            this.pcb.board.rebuild_ratsnest();
                            this.rebake_pcb_3d();
                        }
                    }))
                    .child(self.stepper("Y (mm)", format!("{:.1}", fp.y), cx, move |this, d| {
                        if let Some(f) = this.pcb.board.footprints.get_mut(fi) {
                            f.y = (f.y + d * 0.5).clamp(2.0, this.pcb.board.height_mm - 2.0);
                            this.pcb.board.rebuild_ratsnest();
                            this.rebake_pcb_3d();
                        }
                    }))
                    .child(
                        div()
                            .flex()
                            .gap_1()
                            .child(self.action_button(format!("{} 90° (R)", self.t("旋转")), None, cx, |this, cx| this.pcb_rotate_selected(cx)))
                            .child(self.action_button(format!("{} (F)", self.t("翻面")), None, cx, |this, cx| this.pcb_flip_selected(cx))),
                    )
                    // 轻量图形化封装编辑器 + 自定义 3D OBJ 导入
                    .child(self.stepper(&self.t("封装宽 W"), format!("{:.1}", fp.body_w), cx, |this, d| {
                        this.pcb_resize_selected_body(d * 0.5, 0.0);
                    }))
                    .child(self.stepper(&self.t("封装高 H"), format!("{:.1}", fp.body_h), cx, |this, d| {
                        this.pcb_resize_selected_body(0.0, d * 0.5);
                    }))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_1()
                            .child(self.action_button(self.t("+ 追加焊盘"), None, cx, |this, cx| this.pcb_add_pad_to_selected(cx)))
                            .child(self.action_button(self.t("导入 3D (.obj)"), None, cx, |this, cx| {
                                if let Some(sel_i) = this.pcb.selected_fp {
                                    this.pcb_import_custom_obj(sel_i, cx);
                                }
                            })),
                    )
                    .when(!var_pills.is_empty(), |d| {
                        d.child(div().text_size(px(t::fs(t::FS_XS))).text_color(rgb(t::TEXT3())).child(self.t("封装变体")))
                            .child(div().flex().flex_wrap().gap_1().children(var_pills))
                    })
                    .child(div().text_size(px(t::fs(t::FS_XS))).text_color(rgb(t::TEXT3())).child(self.t("指派板载接插件")))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_1()
                            .child(pill(self.t("单排针"), ConnectorKind::detect_from_name(&fp.footprint) == Some(ConnectorKind::PinHeader1x), cx, |this, cx| {
                                this.assign_connector_to_selected(ConnectorKind::PinHeader1x, cx);
                            }))
                            .child(pill(self.t("单排母"), ConnectorKind::detect_from_name(&fp.footprint) == Some(ConnectorKind::PinSocket1x), cx, |this, cx| {
                                this.assign_connector_to_selected(ConnectorKind::PinSocket1x, cx);
                            }))
                            .child(pill(self.t("双排针"), ConnectorKind::detect_from_name(&fp.footprint) == Some(ConnectorKind::PinHeader2x), cx, |this, cx| {
                                this.assign_connector_to_selected(ConnectorKind::PinHeader2x, cx);
                            }))
                            .child(pill(self.t("FPC 软排线"), ConnectorKind::detect_from_name(&fp.footprint) == Some(ConnectorKind::FpcZif), cx, |this, cx| {
                                this.assign_connector_to_selected(ConnectorKind::FpcZif, cx);
                            }))
                            .child(pill("JST-PH".into(), ConnectorKind::detect_from_name(&fp.footprint) == Some(ConnectorKind::JstPh), cx, |this, cx| {
                                this.assign_connector_to_selected(ConnectorKind::JstPh, cx);
                            }))
                            .child(pill(self.t("接线端子"), ConnectorKind::detect_from_name(&fp.footprint) == Some(ConnectorKind::ScrewTerminal), cx, |this, cx| {
                                this.assign_connector_to_selected(ConnectorKind::ScrewTerminal, cx);
                            })),
                    )
                    .child(div().h(px(1.0)).bg(rgb(t::LINE())).my_1());
            }
        }

        // 2. 板卡尺寸、板框外形、定位孔与板厚
        let bw = self.pcb.board.width_mm;
        let bh = self.pcb.board.height_mm;
        let bth = self.pcb.board.thickness_mm;
        let cur_shape = self.pcb.board.shape;
        let corner_r = self.pcb.board.corner_radius_mm;
        let has_mh = self.pcb.board.mounting_holes;
        let mh_drill = self.pcb.board.mounting_hole_drill_mm;
        let cur_layers = self.pcb.board.layer_count;
        let cur_mat = self.pcb.board.material;
        let cur_fin = self.pcb.board.finish;
        let tw = self.pcb.board.rules.track_width_mm;
        let pw = self.pcb.board.rules.power_track_width_mm;
        let clr = self.pcb.board.rules.clearance_mm;

        fn pill(
            lbl: String,
            active: bool,
            cx: &mut Context<Editor>,
            act: fn(&mut Editor, &mut Context<Editor>),
        ) -> gpui_kit::Div {
            div()
                .px(px(6.0))
                .py(px(2.0))
                .rounded(px(t::R_SM))
                .bg(rgb(if active { t::ACCENT_SOFT() } else { t::BG0() }))
                .border_1()
                .border_color(rgb(if active { t::ACCENT() } else { t::LINE() }))
                .text_size(px(t::fs(t::FS_XS)))
                .text_color(rgb(if active { t::TEXT() } else { t::TEXT2() }))
                .cursor_pointer()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _ev: &MouseDownEvent, _w, cx| {
                        cx.stop_propagation();
                        act(this, cx);
                    }),
                )
                .child(lbl)
        }

        let active_l = self.pcb.active_layer;
        let is_solo = self.pcb.solo_layer;
        let is_flip = self.pcb.flip_view;
        let area_cm2 = {
            let poly = self.pcb.board.outline_polygon();
            let mut sum = 0.0f32;
            for i in 0..poly.len() {
                let (x0, y0) = poly[i];
                let (x1, y1) = poly[(i + 1) % poly.len()];
                sum += x0 * y1 - x1 * y0;
            }
            (sum.abs() * 0.5) / 100.0
        };

        body = body
            // 0. 独立多层视角管理器（点击切激活层 + 单层独显 Shift+S + 背面镜像翻转 Shift+F）
            .child(div().text_size(px(t::fs(t::FS_XS))).text_color(rgb(t::TEXT2())).child(self.t("层视角与单层独显")))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    .child(pill("F.Cu".into(), active_l == PcbLayer::Top, cx, |this, cx| {
                        this.pcb.active_layer = PcbLayer::Top;
                        this.pcb.show_top = true;
                        cx.notify();
                    }))
                    .when(cur_layers >= 4, |d| {
                        d.child(pill("In1.Cu".into(), active_l == PcbLayer::Inner1, cx, |this, cx| {
                            this.pcb.active_layer = PcbLayer::Inner1;
                            this.pcb.show_inner1 = true;
                            cx.notify();
                        }))
                        .child(pill("In2.Cu".into(), active_l == PcbLayer::Inner2, cx, |this, cx| {
                            this.pcb.active_layer = PcbLayer::Inner2;
                            this.pcb.show_inner2 = true;
                            cx.notify();
                        }))
                    })
                    .child(pill("B.Cu".into(), active_l == PcbLayer::Bottom, cx, |this, cx| {
                        this.pcb.active_layer = PcbLayer::Bottom;
                        this.pcb.show_bottom = true;
                        cx.notify();
                    }))
                    .child(pill(self.t("单层独显"), is_solo, cx, |this, cx| this.pcb_toggle_solo_layer(cx)))
                    .child(pill(self.t("翻转背面"), is_flip, cx, |this, cx| this.pcb_toggle_flip_view(cx))),
            )
            .child(div().h(px(1.0)).bg(rgb(t::LINE())).my_1())
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().text_size(px(t::fs(t::FS_XS))).text_color(rgb(t::TEXT2())).child(self.t("板卡与叠层")))
                    .child(div().text_size(px(t::fs(t::FS_XS))).text_color(rgb(t::TEXT3())).child(format!("{area_cm2:.1} cm²"))),
            )
            .child(self.stepper("W (mm)", format!("{bw:.0}"), cx, |this, d| {
                this.pcb.board.width_mm = (this.pcb.board.width_mm + d * 5.0).clamp(25.0, 400.0);
            }))
            .child(self.stepper("H (mm)", format!("{bh:.0}"), cx, |this, d| {
                this.pcb.board.height_mm = (this.pcb.board.height_mm + d * 5.0).clamp(25.0, 400.0);
            }))
            .child(self.stepper(&self.t("板厚 (mm)"), format!("{bth:.1}"), cx, |this, d| {
                this.pcb.board.thickness_mm = (this.pcb.board.thickness_mm + d * 0.2).clamp(0.4, 3.2);
                this.rebake_pcb_3d();
            }))
            // 板框外形（支持异形板：矩形 / 圆角 / 圆形 / 跑道形 / 八角 / L 形）
            .child(div().text_size(px(t::fs(t::FS_XS))).text_color(rgb(t::TEXT3())).child(self.t("板框外形")))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    .child(pill(self.t("矩形"), cur_shape == BoardShape::Rectangle, cx, |this, cx| {
                        this.pcb.board.shape = BoardShape::Rectangle;
                        cx.notify();
                    }))
                    .child(pill(self.t("圆角"), cur_shape == BoardShape::RoundedRect, cx, |this, cx| {
                        this.pcb.board.shape = BoardShape::RoundedRect;
                        cx.notify();
                    }))
                    .child(pill(self.t("圆形"), cur_shape == BoardShape::Circle, cx, |this, cx| {
                        this.pcb.board.shape = BoardShape::Circle;
                        cx.notify();
                    }))
                    .child(pill(self.t("跑道形"), cur_shape == BoardShape::Stadium, cx, |this, cx| {
                        this.pcb.board.shape = BoardShape::Stadium;
                        cx.notify();
                    }))
                    .child(pill(self.t("八角"), cur_shape == BoardShape::Octagon, cx, |this, cx| {
                        this.pcb.board.shape = BoardShape::Octagon;
                        cx.notify();
                    }))
                    .child(pill(self.t("L 形"), cur_shape == BoardShape::LShape, cx, |this, cx| {
                        this.pcb.board.shape = BoardShape::LShape;
                        cx.notify();
                    })),
            )
            .when(matches!(cur_shape, BoardShape::RoundedRect | BoardShape::Octagon), |d| {
                d.child(self.stepper(&self.t("圆角 R (mm)"), format!("{corner_r:.1}"), cx, |this, d| {
                    this.pcb.board.corner_radius_mm = (this.pcb.board.corner_radius_mm + d * 0.5).clamp(0.0, 30.0);
                }))
            })
            // 自定义板框顶点编辑、倒角与板内镂空槽（矩形/圆形）+ 顶/底层 GND 动态覆铜
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    .child(pill(
                        if self.pcb.board.custom_outline.is_empty() {
                            self.t("编辑顶点")
                        } else {
                            self.t("恢复预设")
                        },
                        !self.pcb.board.custom_outline.is_empty(),
                        cx,
                        |this, cx| this.pcb_toggle_custom_outline(cx),
                    ))
                    .child(pill(self.t("倒角 2mm"), false, cx, |this, cx| {
                        this.pcb_chamfer_outline(cx);
                    }))
                    .child(pill(self.t("画镂空槽"), self.pcb.cutout_draw_mode, cx, |this, cx| {
                        this.pcb_toggle_cutout_draw(cx);
                    }))
                    .child(pill(self.t("+ 圆孔槽"), false, cx, |this, cx| {
                        this.pcb_add_circle_cutout(cx);
                    }))
                    .when(!self.pcb.board.cutouts.is_empty(), |d| {
                        d.child(pill(self.t("清除槽"), false, cx, |this, cx| {
                            this.pcb_push_undo();
                            this.pcb.board.cutouts.clear();
                            cx.notify();
                        }))
                    }),
            )
            .child(div().text_size(px(t::fs(t::FS_XS))).text_color(rgb(t::TEXT3())).child(self.t("顶/底层覆铜")))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    .child(pill("F.Cu: GND".into(), self.pcb.board.top_pour_net.is_some(), cx, |this, cx| {
                        this.pcb_push_undo();
                        this.pcb.board.top_pour_net = if this.pcb.board.top_pour_net.is_some() { None } else { Some("GND".into()) };
                        cx.notify();
                    }))
                    .child(pill("B.Cu: GND".into(), self.pcb.board.bottom_pour_net.is_some(), cx, |this, cx| {
                        this.pcb_push_undo();
                        this.pcb.board.bottom_pour_net = if this.pcb.board.bottom_pour_net.is_some() { None } else { Some("GND".into()) };
                        cx.notify();
                    }))
                    .child(pill(self.t("GND 缝合过孔"), false, cx, |this, cx| {
                        this.pcb_run_via_stitching(cx);
                    }))
                    .child(pill(self.t("+ 丝印文字"), false, cx, |this, cx| {
                        this.pcb_add_silk_text(cx);
                    }))
                    .when(self.pcb.selected_fps.len() >= 2, |d| {
                        d.child(pill(self.t("左对齐"), false, cx, |this, cx| this.pcb_align_selected(true, cx)))
                            .child(pill(self.t("顶对齐"), false, cx, |this, cx| this.pcb_align_selected(false, cx)))
                    }),
            )
            // 安装定位孔开关与孔径规格（无 / M2 / M2.5 / M3）
            .child(div().text_size(px(t::fs(t::FS_XS))).text_color(rgb(t::TEXT3())).child(self.t("安装孔")))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    .child(pill(self.t("无"), !has_mh, cx, |this, cx| {
                        this.pcb.board.mounting_holes = false;
                        cx.notify();
                    }))
                    .child(pill("M2".into(), has_mh && (mh_drill - 2.2).abs() < 0.2, cx, |this, cx| {
                        this.pcb.board.mounting_holes = true;
                        this.pcb.board.mounting_hole_drill_mm = 2.2;
                        cx.notify();
                    }))
                    .child(pill("M2.5".into(), has_mh && (mh_drill - 2.7).abs() < 0.2, cx, |this, cx| {
                        this.pcb.board.mounting_holes = true;
                        this.pcb.board.mounting_hole_drill_mm = 2.7;
                        cx.notify();
                    }))
                    .child(pill("M3".into(), has_mh && (mh_drill - 3.2).abs() < 0.2, cx, |this, cx| {
                        this.pcb.board.mounting_holes = true;
                        this.pcb.board.mounting_hole_drill_mm = 3.2;
                        cx.notify();
                    })),
            )
            // 多层叠层（2 / 4 / 6 层）
            .child(div().text_size(px(t::fs(t::FS_XS))).text_color(rgb(t::TEXT3())).child(self.t("铜层叠层")))
            .child(
                div()
                    .flex()
                    .gap_1()
                    .child(pill(self.t("2 层板"), cur_layers == 2, cx, |this, cx| { this.pcb.board.layer_count = 2; cx.notify(); }))
                    .child(pill(self.t("4 层板"), cur_layers == 4, cx, |this, cx| { this.pcb.board.layer_count = 4; cx.notify(); }))
                    .child(pill(self.t("6 层板"), cur_layers == 6, cx, |this, cx| { this.pcb.board.layer_count = 6; cx.notify(); })),
            )
            // 4/6 层内电层整面铺铜配置（如 In1=GND / In2=5V）
            .when(cur_layers >= 4, |d| {
                let in1_gnd = self.pcb.board.inner1_plane_net.as_deref() == Some("GND");
                let in2 = self.pcb.board.inner2_plane_net.as_deref().unwrap_or("");
                d.child(div().text_size(px(t::fs(t::FS_XS))).text_color(rgb(t::TEXT3())).child(self.t("内电层铺铜")))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_1()
                            .child(pill("In1: GND".into(), in1_gnd, cx, |this, cx| {
                                this.pcb.board.inner1_plane_net = Some("GND".into());
                                cx.notify();
                            }))
                            .child(pill(format!("In1: {}", self.t("信号层")), !in1_gnd, cx, |this, cx| {
                                this.pcb.board.inner1_plane_net = None;
                                cx.notify();
                            }))
                            .child(pill("In2: 5V".into(), in2 == "V5" || in2 == "5V", cx, |this, cx| {
                                this.pcb.board.inner2_plane_net = Some("V5".into());
                                cx.notify();
                            }))
                            .child(pill("In2: 3V3".into(), in2 == "V33" || in2 == "3V3", cx, |this, cx| {
                                this.pcb.board.inner2_plane_net = Some("V33".into());
                                cx.notify();
                            }))
                            .child(pill(format!("In2: {}", self.t("信号层")), in2.is_empty(), cx, |this, cx| {
                                this.pcb.board.inner2_plane_net = None;
                                cx.notify();
                            })),
                    )
            })
            // 基板材质（FR-4 / 铝基板 / 罗杰斯 / 柔性板）
            .child(div().text_size(px(t::fs(t::FS_XS))).text_color(rgb(t::TEXT3())).child(format!("{} (Er={:.2})", self.t("基板材质"), cur_mat.er())))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    .child(pill("FR-4".into(), cur_mat == BoardMaterial::Fr4, cx, |this, cx| { this.pcb.board.material = BoardMaterial::Fr4; cx.notify(); }))
                    .child(pill(self.t("铝基板"), cur_mat == BoardMaterial::Aluminum, cx, |this, cx| { this.pcb.board.material = BoardMaterial::Aluminum; cx.notify(); }))
                    .child(pill(self.t("罗杰斯"), cur_mat == BoardMaterial::Rogers, cx, |this, cx| { this.pcb.board.material = BoardMaterial::Rogers; cx.notify(); }))
                    .child(pill(self.t("柔性板"), cur_mat == BoardMaterial::FlexPolyimide, cx, |this, cx| { this.pcb.board.material = BoardMaterial::FlexPolyimide; cx.notify(); })),
            )
            // 表面处理工艺（沉金 / 喷锡 / OSP）
            .child(div().text_size(px(t::fs(t::FS_XS))).text_color(rgb(t::TEXT3())).child(self.t("表面处理")))
            .child(
                div()
                    .flex()
                    .gap_1()
                    .child(pill(self.t("沉金 ENIG"), cur_fin == SurfaceFinish::EnigGold, cx, |this, cx| { this.pcb.board.finish = SurfaceFinish::EnigGold; cx.notify(); }))
                    .child(pill(self.t("喷锡 HASL"), cur_fin == SurfaceFinish::HaslSilver, cx, |this, cx| { this.pcb.board.finish = SurfaceFinish::HaslSilver; cx.notify(); }))
                    .child(pill("OSP".into(), cur_fin == SurfaceFinish::OspCopper, cx, |this, cx| { this.pcb.board.finish = SurfaceFinish::OspCopper; cx.notify(); })),
            )
            .child(div().h(px(1.0)).bg(rgb(t::LINE())).my_1())
            // 设计规则
            .child(div().text_size(px(t::fs(t::FS_XS))).text_color(rgb(t::TEXT2())).child(self.t("设计规则")))
            .child(self.stepper(&self.t("线宽 (mm)"), format!("{tw:.2}"), cx, |this, d| {
                this.pcb.board.rules.track_width_mm = (this.pcb.board.rules.track_width_mm + d * 0.05).clamp(0.10, 2.0);
            }))
            .child(self.stepper(&self.t("电源线宽"), format!("{pw:.2}"), cx, |this, d| {
                this.pcb.board.rules.power_track_width_mm = (this.pcb.board.rules.power_track_width_mm + d * 0.10).clamp(0.20, 4.0);
            }))
            .child(self.stepper(&self.t("安全间距"), format!("{clr:.2}"), cx, |this, d| {
                this.pcb.board.rules.clearance_mm = (this.pcb.board.rules.clearance_mm + d * 0.05).clamp(0.10, 1.5);
            }))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    .child(pill(
                        self.t("跳过 GND (铺铜)"),
                        self.pcb.board.skip_gnd_pour,
                        cx,
                        |this, cx| {
                            this.pcb.board.skip_gnd_pour = !this.pcb.board.skip_gnd_pour;
                            cx.notify();
                        },
                    ))
                    .child(pill(self.t("自动排版"), false, cx, |this, cx| {
                        this.run_pcb_autoplace(true, cx);
                    }))
                    .child(pill(self.t("自动布线"), false, cx, |this, cx| {
                        this.run_pcb_autoroute(cx);
                    })),
            )
            .child(div().h(px(1.0)).bg(rgb(t::LINE())).my_1())
            // 高速布线、工艺与版本对比（泪滴 / 推挤布线 / 差分对等长 / 3D 剖切 / Git Diff）
            .child(div().text_size(px(t::fs(t::FS_XS))).text_color(rgb(t::TEXT2())).child(self.t("高速与工艺")))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    .child(pill(self.t("泪滴"), self.pcb.board.teardrops, cx, |this, cx| {
                        this.pcb_push_undo();
                        this.pcb.board.teardrops = !this.pcb.board.teardrops;
                        this.save_pcb_file();
                        cx.notify();
                    }))
                    .child(pill(self.t("推挤布线"), self.pcb.push_shove, cx, |this, cx| {
                        this.pcb.push_shove = !this.pcb.push_shove;
                        cx.notify();
                    }))
                    .child(pill(self.t("差分对等长"), false, cx, |this, cx| {
                        this.pcb_tune_diff_pairs(cx);
                    }))
                    .child(pill(self.t("Git 变更对比"), false, cx, |this, cx| {
                        this.run_git_diff_check(cx);
                    })),
            )
            .child(self.stepper(&self.t("3D 剖切 (%)"), format!("{:.0}%", self.pcb.slice_3d * 100.0), cx, |this, d| {
                this.pcb.slice_3d = (this.pcb.slice_3d + d * 0.1).clamp(0.15, 1.0);
            }))
            .when_some(self.pcb.git_diff_summary.clone(), |d, summary| {
                d.child(
                    div()
                        .text_size(px(t::fs(t::FS_XS)))
                        .text_color(rgb(t::ACCENT()))
                        .child(summary),
                )
            })
            .child(div().h(px(1.0)).bg(rgb(t::LINE())).my_1())
            // 图层显隐
            .child(div().text_size(px(t::fs(t::FS_XS))).text_color(rgb(t::TEXT2())).child(self.t("图层显隐")))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    .child(pill("F.Cu".into(), self.pcb.show_top, cx, |this, cx| { this.pcb.show_top = !this.pcb.show_top; cx.notify(); }))
                    .when(cur_layers >= 4, |d| {
                        d.child(pill("In1.Cu".into(), self.pcb.show_inner1, cx, |this, cx| { this.pcb.show_inner1 = !this.pcb.show_inner1; cx.notify(); }))
                            .child(pill("In2.Cu".into(), self.pcb.show_inner2, cx, |this, cx| { this.pcb.show_inner2 = !this.pcb.show_inner2; cx.notify(); }))
                    })
                    .child(pill("B.Cu".into(), self.pcb.show_bottom, cx, |this, cx| { this.pcb.show_bottom = !this.pcb.show_bottom; cx.notify(); }))
                    .child(pill(self.t("丝印"), self.pcb.show_silk, cx, |this, cx| { this.pcb.show_silk = !this.pcb.show_silk; cx.notify(); }))
                    .child(pill(self.t("飞线"), self.pcb.show_ratsnest, cx, |this, cx| { this.pcb.show_ratsnest = !this.pcb.show_ratsnest; cx.notify(); })),
            );

        // 3. 实时 PCB DRC 列表
        if !self.pcb.drc_issues.is_empty() {
            let mut drc_col = div()
                .flex()
                .flex_col()
                .gap_1()
                .child(div().h(px(1.0)).bg(rgb(t::LINE())).my_1())
                .child(div().text_size(px(t::fs(t::FS_XS))).text_color(rgb(t::WARN())).child(format!("DRC ({})", self.pcb.drc_issues.len())));
            for issue in self.pcb.drc_issues.iter().take(8) {
                let col = if issue.severity == "error" { t::POWER() } else { t::WARN() };
                drc_col = drc_col.child(
                    div()
                        .text_size(px(t::fs(t::FS_XS)))
                        .text_color(rgb(col))
                        .child(format!("• {}", issue.msg)),
                );
            }
            body = body.child(drc_col);
        }

        div()
            .id("pcb-inspector")
            .w(px(self.right_w))
            .h_full()
            .p_3()
            .overflow_y_scroll()
            .bg(rgb(t::BG1()))
            .border_l_1()
            .border_color(rgb(t::LINE()))
            .child(body)
    }
}
