//! PCB 2D 交互画布（`Cmd+3`）与 3D 实时装配视图（`Cmd+4`）。

use gpui_kit::{Bounds, PathBuilder, Pixels, canvas, fill, point};
use zs_pcb::{PadLayer, PcbLayer};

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

fn shade_rgb(rgb_hex: u32, factor: f32) -> u32 {
    let r = (((rgb_hex >> 16) & 0xFF) as f32 * factor).clamp(0.0, 255.0) as u32;
    let g = (((rgb_hex >> 8) & 0xFF) as f32 * factor).clamp(0.0, 255.0) as u32;
    let b = ((rgb_hex & 0xFF) as f32 * factor).clamp(0.0, 255.0) as u32;
    (r << 16) | (g << 8) | b
}

impl Editor {
    /// 交互式 PCB 2D 布局与布线画布（`Cmd+3`）。
    pub(crate) fn pcb_canvas(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let board = self.pcb.board.clone();
        let zoom = self.pcb.zoom;
        let pan = self.pcb.pan;
        let show_top = self.pcb.show_top;
        let show_bot = self.pcb.show_bottom;
        let show_rat = self.pcb.show_ratsnest;
        let sel_fp = self.pcb.selected_fp;
        let bounds_cell = self.pcb.bounds.clone();
        let stats_txt = if let Some(st) = &board.last_route_stats {
            format!(
                "{:.0}×{:.0}mm · {} {} · {}/{} {} · {} {}",
                board.width_mm,
                board.height_mm,
                board.footprints.len(),
                self.t("封装"),
                st.routed_links,
                st.total_links,
                self.t("已布通"),
                st.via_count,
                self.t("过孔")
            )
        } else {
            format!(
                "{:.0}×{:.0}mm · {} {} · {} {}",
                board.width_mm,
                board.height_mm,
                board.footprints.len(),
                self.t("封装"),
                board.ratsnest.len(),
                self.t("飞线")
            )
        };

        let fp_labels: Vec<(f32, f32, String)> = board
            .footprints
            .iter()
            .map(|fp| {
                let sx = pan.0 + fp.x * zoom;
                let sy = pan.1 + (fp.y - fp.body_h * 0.5) * zoom - 12.0;
                (sx - 18.0, sy, format!("{} {}", fp.refdes, fp.footprint))
            })
            .collect();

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
                cx.listener(|this, ev: &MouseDownEvent, _w, cx| {
                    let (ox, oy, _, _) = this.pcb.bounds.get();
                    let wx = (f32::from(ev.position.x) - ox - this.pcb.pan.0) / this.pcb.zoom;
                    let wy = (f32::from(ev.position.y) - oy - this.pcb.pan.1) / this.pcb.zoom;
                    let hit = this.pcb.board.footprints.iter().enumerate().rev().find(|(_, fp)| {
                        (wx - fp.x).abs() <= (fp.body_w * 0.5).max(2.5)
                            && (wy - fp.y).abs() <= (fp.body_h * 0.5).max(2.5)
                    });
                    if let Some((idx, fp)) = hit {
                        this.pcb.selected_fp = Some(idx);
                        this.pcb.dragging_fp = Some((idx, (wx - fp.x, wy - fp.y)));
                    } else {
                        this.pcb.selected_fp = None;
                        this.pcb.panning = Some((f32::from(ev.position.x), f32::from(ev.position.y)));
                    }
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _w, cx| {
                if let Some((idx, (dx, dy))) = this.pcb.dragging_fp {
                    let (ox, oy, _, _) = this.pcb.bounds.get();
                    let wx = (f32::from(ev.position.x) - ox - this.pcb.pan.0) / this.pcb.zoom;
                    let wy = (f32::from(ev.position.y) - oy - this.pcb.pan.1) / this.pcb.zoom;
                    if let Some(fp) = this.pcb.board.footprints.get_mut(idx) {
                        fp.x = ((wx - dx) * 2.0).round() * 0.5;
                        fp.y = ((wy - dy) * 2.0).round() * 0.5;
                    }
                    this.pcb.board.rebuild_ratsnest();
                    cx.notify();
                } else if let Some((px, py)) = this.pcb.panning {
                    let nx = f32::from(ev.position.x);
                    let ny = f32::from(ev.position.y);
                    this.pcb.pan.0 += nx - px;
                    this.pcb.pan.1 += ny - py;
                    this.pcb.panning = Some((nx, ny));
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _ev: &MouseUpEvent, _w, cx| {
                    this.pcb.dragging_fp = None;
                    this.pcb.panning = None;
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
                        let pt = |x: f32, y: f32| (ox + x * zoom, oy + y * zoom);

                        // 1. FR4 板体底色 + 板框（Edge.Cuts 亮黄）
                        let bw_px = board.width_mm * zoom;
                        let bh_px = board.height_mm * zoom;
                        w.paint_quad(fill(
                            Bounds { origin: point(px(ox), px(oy)), size: gpui_kit::size(px(bw_px), px(bh_px)) },
                            rgb(0x10281c),
                        ));
                        // 2mm 网格点
                        let grid_step = if zoom >= 6.0 { 2.0 } else { 5.0 };
                        let mut gx = grid_step;
                        while gx < board.width_mm {
                            let mut gy = grid_step;
                            while gy < board.height_mm {
                                let (sx, sy) = pt(gx, gy);
                                w.paint_quad(fill(
                                    Bounds { origin: point(px(sx), px(sy)), size: gpui_kit::size(px(1.5), px(1.5)) },
                                    rgb(0x214432),
                                ));
                                gy += grid_step;
                            }
                            gx += grid_step;
                        }
                        // Edge.Cuts 边框
                        let (x0, y0) = pt(0.0, 0.0);
                        let (x1, y1) = pt(board.width_mm, board.height_mm);
                        stroke_line(w, (x0, y0), (x1, y0), 2.0, 0xeab308, 0.95);
                        stroke_line(w, (x1, y0), (x1, y1), 2.0, 0xeab308, 0.95);
                        stroke_line(w, (x1, y1), (x0, y1), 2.0, 0xeab308, 0.95);
                        stroke_line(w, (x0, y1), (x0, y0), 2.0, 0xeab308, 0.95);

                        // 2. 底层铜箔走线（B.Cu 蓝色）
                        if show_bot {
                            for tr in &board.tracks {
                                if tr.layer != PcbLayer::Bottom { continue; }
                                let lw = (tr.width_mm * zoom).max(1.5);
                                for seg in tr.points.windows(2) {
                                    stroke_line(w, pt(seg[0].0, seg[0].1), pt(seg[1].0, seg[1].1), lw, 0x3b82f6, 0.9);
                                }
                            }
                        }

                        // 3. 顶层铜箔走线（F.Cu 红色）
                        if show_top {
                            for tr in &board.tracks {
                                if tr.layer != PcbLayer::Top { continue; }
                                let lw = (tr.width_mm * zoom).max(1.5);
                                for seg in tr.points.windows(2) {
                                    stroke_line(w, pt(seg[0].0, seg[0].1), pt(seg[1].0, seg[1].1), lw, 0xef4444, 0.95);
                                }
                            }
                        }

                        // 4. 过孔（Via：铜环 + 黑色钻孔）
                        for v in &board.vias {
                            let (vx, vy) = pt(v.x, v.y);
                            let r = (v.outer_mm * 0.5 * zoom).max(2.5);
                            let dr = (v.drill_mm * 0.5 * zoom).max(1.2);
                            w.paint_quad(fill(
                                Bounds { origin: point(px(vx - r), px(vy - r)), size: gpui_kit::size(px(r * 2.0), px(r * 2.0)) },
                                rgb(0xfbbf24),
                            ));
                            w.paint_quad(fill(
                                Bounds { origin: point(px(vx - dr), px(vy - dr)), size: gpui_kit::size(px(dr * 2.0), px(dr * 2.0)) },
                                rgb(0x0b111b),
                            ));
                        }

                        // 5. 封装丝印 + 焊盘（SMD 镀金 / THT 通孔焊盘）
                        for (fi, fp) in board.footprints.iter().enumerate() {
                            let (fx, fy) = pt(fp.x, fp.y);
                            let fw = fp.body_w * zoom;
                            let fh = fp.body_h * zoom;
                            let silk = if sel_fp == Some(fi) { 0x38bdf8 } else { 0xe2e8f0 };
                            let x0 = fx - fw * 0.5;
                            let y0 = fy - fh * 0.5;
                            let x1 = fx + fw * 0.5;
                            let y1 = fy + fh * 0.5;
                            stroke_line(w, (x0, y0), (x1, y0), 1.2, silk, 0.85);
                            stroke_line(w, (x1, y0), (x1, y1), 1.2, silk, 0.85);
                            stroke_line(w, (x1, y1), (x0, y1), 1.2, silk, 0.85);
                            stroke_line(w, (x0, y1), (x0, y0), 1.2, silk, 0.85);

                            for pad in &fp.pads {
                                let (wx, wy) = fp.pad_world_pos(pad);
                                let (sx, sy) = pt(wx, wy);
                                let pw = (pad.w * zoom).max(3.0);
                                let ph = (pad.h * zoom).max(3.0);
                                let col = match pad.layer {
                                    PadLayer::Top => 0xeab308,
                                    PadLayer::Bottom => 0x60a5fa,
                                    PadLayer::Through => 0xf59e0b,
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

                        // 6. 飞线（Ratsnest 淡金色虚线提示）
                        if show_rat {
                            for l in &board.ratsnest {
                                stroke_line(w, pt(l.a.0, l.a.1), pt(l.b.0, l.b.1), 1.0, 0xfde047, 0.42);
                            }
                        }
                    },
                )
                .size_full(),
            )
            // 丝印位号 DOM 叠层
            .children(fp_labels.into_iter().map(|(sx, sy, txt)| {
                div()
                    .absolute()
                    .left(px(sx))
                    .top(px(sy))
                    .text_size(px(10.0))
                    .text_color(rgb(0xf8fafc))
                    .child(txt)
            }))
            // 左下角 PCB 信息角标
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

    /// 交互式 3D 板卡与三维封装渲染视图（`Cmd+4`：左键 360° 轨道旋转，滚轮缩放）。
    pub(crate) fn view_3d_canvas(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let board = self.pcb.board.clone();
        let yaw = self.pcb.yaw;
        let pitch = self.pcb.pitch;
        let zoom_3d = self.pcb.zoom_3d;
        let mask_col = self.pcb.solder_mask;
        let hint_txt = format!(
            "3D · {:.0}×{:.0}×{:.1}mm · {} {} · {}",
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
            .bg(rgb(0x0f172a))
            .on_scroll(cx.listener(|this, ev: &ScrollEvent, _w, cx| {
                let dy = match ev.delta {
                    ScrollDelta::Pixels(p) => f32::from(p.y),
                    ScrollDelta::Lines(p) => p.y * 24.0,
                };
                this.pcb.zoom_3d = (this.pcb.zoom_3d * (dy * 0.0025).exp()).clamp(1.2, 22.0);
                cx.notify();
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, ev: &MouseDownEvent, _w, cx| {
                    this.pcb.orbit_drag = Some((f32::from(ev.position.x), f32::from(ev.position.y)));
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _w, cx| {
                if let Some((px, py)) = this.pcb.orbit_drag {
                    let nx = f32::from(ev.position.x);
                    let ny = f32::from(ev.position.y);
                    this.pcb.yaw += (nx - px) * 0.008;
                    this.pcb.pitch = (this.pcb.pitch + (ny - py) * 0.008).clamp(0.08, 1.52);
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
                        let cy_s = f32::from(b.origin.y) + f32::from(b.size.height) * 0.52;
                        let bw = board.width_mm;
                        let bh = board.height_mm;
                        let th = board.thickness_mm;

                        let (sy, cy) = yaw.sin_cos();
                        let (sp, cp) = pitch.sin_cos();
                        let proj = |x: f32, y: f32, z: f32| -> ((f32, f32), f32) {
                            let dx = x - bw * 0.5;
                            let dy = y - bh * 0.5;
                            let rx = dx * cy - dy * sy;
                            let ry = dx * sy + dy * cy;
                            let rz = z;
                            let py2 = ry * sp - rz * cp;
                            let pz2 = ry * cp + rz * sp;
                            let persp = 420.0 / (420.0 + pz2 * 0.9).max(80.0);
                            ((cx_s + rx * zoom_3d * persp, cy_s + py2 * zoom_3d * persp), pz2)
                        };

                        // 收集所有 3D 四边形面片，按深度 painter's algorithm 排序绘制
                        let mut quads: Vec<(f32, [(f32, f32); 4], u32, f32)> = Vec::new();
                        let push_box = |quads: &mut Vec<(f32, [(f32, f32); 4], u32, f32)>, x0: f32, y0: f32, z0: f32, x1: f32, y1: f32, z1: f32, col: u32| {
                            let corners = [
                                proj(x0, y0, z0), proj(x1, y0, z0), proj(x1, y1, z0), proj(x0, y1, z0),
                                proj(x0, y0, z1), proj(x1, y0, z1), proj(x1, y1, z1), proj(x0, y1, z1),
                            ];
                            let faces = [
                                ([4, 5, 6, 7], 1.00f32), // 顶面
                                ([0, 3, 2, 1], 0.55f32), // 底面
                                ([0, 1, 5, 4], 0.78f32), // 前面
                                ([1, 2, 6, 5], 0.68f32), // 右面
                                ([2, 3, 7, 6], 0.84f32), // 后面
                                ([3, 0, 4, 7], 0.72f32), // 左面
                            ];
                            for (fi, shade) in faces {
                                let depth = (corners[fi[0]].1 + corners[fi[1]].1 + corners[fi[2]].1 + corners[fi[3]].1) * 0.25;
                                quads.push((
                                    depth,
                                    [corners[fi[0]].0, corners[fi[1]].0, corners[fi[2]].0, corners[fi[3]].0],
                                    shade_rgb(col, shade),
                                    1.0,
                                ));
                            }
                        };

                        // 1. FR4 基板（Z: -th..0）
                        push_box(&mut quads, 0.0, 0.0, -th, bw, bh, 0.0, mask_col);

                        // 2. 所有 3D 器件实体（按各自选中的封装变体 3D 尺寸渲染！）
                        for fp in &board.footprints {
                            let [sw, sd, sh] = fp.model_3d.size_mm;
                            let h = sh.max(0.45);
                            push_box(
                                &mut quads,
                                fp.x - sw * 0.5,
                                fp.y - sd * 0.5,
                                0.08,
                                fp.x + sw * 0.5,
                                fp.y + sd * 0.5,
                                0.08 + h,
                                fp.model_3d.color_rgb,
                            );
                            // 镀金焊盘薄片
                            for pad in &fp.pads {
                                let (wx, wy) = fp.pad_world_pos(pad);
                                let pz = if pad.layer == PadLayer::Bottom { -th - 0.05 } else { 0.04 };
                                let p0 = proj(wx - pad.w * 0.5, wy - pad.h * 0.5, pz);
                                let p1 = proj(wx + pad.w * 0.5, wy - pad.h * 0.5, pz);
                                let p2 = proj(wx + pad.w * 0.5, wy + pad.h * 0.5, pz);
                                let p3 = proj(wx - pad.w * 0.5, wy + pad.h * 0.5, pz);
                                let d = (p0.1 + p1.1 + p2.1 + p3.1) * 0.25;
                                quads.push((d, [p0.0, p1.0, p2.0, p3.0], 0xeab308, 0.95));
                            }
                        }

                        // 从远到近排序（大深度先画）
                        quads.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
                        for (_, pts, col, alpha) in quads {
                            fill_quad(w, pts, col, alpha);
                        }

                        // 3. 顶层铜箔走线叠加在阻焊层上（亮铜色）
                        for tr in &board.tracks {
                            if tr.layer != PcbLayer::Top { continue; }
                            for seg in tr.points.windows(2) {
                                let (a, _) = proj(seg[0].0, seg[0].1, 0.06);
                                let (b, _) = proj(seg[1].0, seg[1].1, 0.06);
                                stroke_line(w, a, b, (tr.width_mm * zoom_3d * 0.6).max(1.2), 0x4ade80, 0.75);
                            }
                        }
                    },
                )
                .size_full(),
            )
            // 左下角 3D 提示条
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
}
