//! 画布组件：Prim 编译 + 文本叠加层 + 指针事件绑定。

use crate::app::types::{DragKind, DragSession};
use crate::prelude::*;
use crate::render::{net_color, paint_prims, rgba_u32};

impl Editor {
    /// 网名标签在画布容器内的位置（内联重命名定位用）。
    pub(crate) fn overlay_label_position(&self, net: &str) -> Option<(f32, f32)> {
        self.overlay_labels_with_net()
            .into_iter()
            .find(|(_, _, _, _, _, _, n)| n.as_deref() == Some(net))
            .map(|(x, y, ..)| (x, y))
    }

    /// 带"所属网"的叠加文本（网名标签可点击重命名）。画布用：只生成视口（含边距）内的标签。
    pub(crate) fn overlay_labels_with_net(&self) -> Vec<OverlayLabel> {
        self.overlay_labels_impl(true)
    }

    /// 不做视口裁剪的全量叠加文本（测试参照 / 将来导出用）。
    #[allow(dead_code)]
    pub(crate) fn overlay_labels_unculled(&self) -> Vec<OverlayLabel> {
        self.overlay_labels_impl(false)
    }

    fn overlay_labels_impl(&self, cull: bool) -> Vec<OverlayLabel> {
        let mut out: Vec<OverlayLabel> = Vec::new();
        // 与 `out` 同步：true 表示几何强锚定（元件位号/值、引脚丝印、网名、标尺刻度），绝不被避让算法挤飞或跳动；
        // false 仅用于浮动电气读数徽章（避免压住元件或网名）。
        let mut pinned: Vec<bool> = Vec::new();
        let mut push_lbl = |item: OverlayLabel, is_pinned: bool| {
            out.push(item);
            pinned.push(is_pinned);
        };
        let scale = self.scene.sheet.scale();
        let (cx0, cy0, cw, ch) = (t::canvas_x(), t::canvas_y(), t::canvas_w(), t::canvas_h());
        let rel = |p: (f32, f32)| (p.0 - cx0, p.1 - cy0);
        // 视口裁剪（P2 脏区）：可见世界矩形外扩半个 OVERLAY_CULL_MARGIN 屏幕像素；cull=false 时全部可见
        let view = cull.then(|| {
            let a = self.s2w((cx0, cy0));
            let b = self.s2w((cx0 + cw, cy0 + ch));
            let m = OVERLAY_CULL_MARGIN * 0.5 / self.zoom;
            (a.0 - m, a.1 - m, b.0 + m, b.1 + m)
        });
        let vis = |r: (f32, f32, f32, f32)| view.map(|v| r.2 >= v.0 && r.0 <= v.2 && r.3 >= v.1 && r.1 <= v.3).unwrap_or(true);
        // 元件包围盒只算一次：元件标签裁剪与网名锚点避让共用
        let elem_boxes: Vec<(f32, f32, f32, f32)> =
            self.scene.elements.iter().map(|el| el.bbox(&self.lib.symbol_for(el), scale)).collect();
        // 元件 id + 电气量（优先当前求解快照）
        let values = self.elem_values();
        for (ei, el) in self.scene.elements.iter().enumerate() {
            if !vis(elem_boxes[ei]) {
                continue;
            }
            let sym = self.lib.symbol_for(el);
            let (x0, y0, x1, y1) = elem_boxes[ei];
            let z = self.zoom;
            let fz = z.clamp(0.15, 4.0);
            let p = rel(self.w2s(((x0 + x1) / 2.0, y0)));
            let id_half = el.id.chars().count() as f32 * 3.5 * fz;
            push_lbl((p.0 - id_half, p.1 - 22.0 * fz, el.id.clone(), t::TEXT(), t::FS_SM * fz, true, None), true);
            if let Some(val_txt) = format_elem_value(el, &self.lib) {
                let is_mcu = crate::model::mcu_catalog::is_mcu_component(&el.component);
                let is_cap = el.component == "capacitor";
                let cy = if is_mcu {
                    y1 - 14.0
                } else if is_cap {
                    y1 + 10.0
                } else {
                    (y0 + y1) / 2.0
                };
                let pc = rel(self.w2s(((x0 + x1) / 2.0, cy)));
                let v_half = val_txt.chars().count() as f32 * 3.1 * fz;
                let dy = if is_cap { 2.0 * fz } else { -7.0 * fz };
                push_lbl((pc.0 - v_half, pc.1 + dy, val_txt, t::TEXT2(), t::FS_XS * fz, false, None), true);
            }
            if self.view_mode == crate::app::editor::WorkspaceMode::Simulation {
            if let Some(v) = values.get(&el.id) {
                let active = v.1.abs() > 1e-5 || v.2.unwrap_or(0.0) > 0.01;
                let dot = if active { "● " } else { "○ " };
                let txt = match v.2 {
                    Some(b) => format!("{dot}{:.2} V · {:.2} mA · {:.0}%", v.0, v.1 * 1000.0, b * 1000.0 / 10.0),
                    None => format!("{dot}{:.2} V · {:.2} mA", v.0, v.1 * 1000.0),
                };
                let color = if active {
                    if v.2.is_some() { t::LED() } else { t::OK() }
                } else {
                    t::TEXT3()
                };
                let pb = rel(self.w2s((el.x, y1)));
                let v_half = txt.chars().count() as f32 * 3.1 * fz;
                push_lbl((pb.0 - v_half, pb.1 + 10.0 * fz, txt, color, t::FS_XS * fz, true, None), false);
            }
            }
            // MCU 引脚名称与实时电平（缩放 ≥ 55% 时按左右两侧精准对齐在芯片内侧，缩放过小时自动隐藏防堆叠）
            if crate::model::mcu_catalog::is_mcu_component(&el.component) && z >= 0.55 {
                let lang = self.settings.lang();
                let body_l = rel(self.w2s(el.to_world((-30.0, 0.0), scale))).0;
                let body_r = rel(self.w2s(el.to_world((30.0, 0.0), scale))).0;
                for pin in &sym.pins {
                    let p = rel(self.w2s(el.to_world(pin.at, scale)));
                    let reading = if self.view_mode == crate::app::editor::WorkspaceMode::Simulation {
                        self.sample().and_then(|s| s.pins.get(&pin.id))
                    } else {
                        None
                    };
                    let connected = el.pins.contains_key(&pin.id) || reading.is_some();
                    let label = match reading {
                        Some((v, level)) => {
                            let lv = crate::i18n::level_label(lang, level);
                            format!("{} {:.2}V {lv}", pin.id, v)
                        }
                        None => pin.id.clone(),
                    };
                    let color = match reading {
                        Some((_, l)) if l == "high" => t::OK(),
                        Some((_, l)) if l == "low" => t::POWER(),
                        Some(_) => t::WARN(),
                        None if connected => t::TEXT2(),
                        None => t::TEXT3(),
                    };
                    let font_sz = (t::FS_XS - 1.0).max(8.5) * fz;
                    let est_w = label.chars().count() as f32 * font_sz * 0.56 + if reading.is_some() { 10.0 * fz } else { 0.0 };
                    let ox = if pin.at.0 < 0.0 {
                        body_l + 6.0 * fz
                    } else {
                        (body_r - est_w - 6.0 * fz).max(body_l + 6.0 * fz)
                    };
                    let oy = p.1 - font_sz * 0.65;
                    push_lbl((ox, oy, label, color, font_sz, reading.is_some(), None), true);
                }
            } else if (el.component.starts_with("ssd1306")
                || el.component.starts_with("st7789")
                || el.component.starts_with("ili9341")
                || sym.pins.len() >= 4)
                && z >= 0.55
            {
                // 通用多引脚模块/芯片/显示屏引脚丝印：按引脚朝向贴本体内侧精准对齐，优先显示 PinDecl::name
                let (bx0, by0, bx1, by1) = el.body_bbox(&sym, scale);
                let bl_s = rel(self.w2s((bx0, by0)));
                let br_s = rel(self.w2s((bx1, by1)));
                let pkg = self.lib.get(&el.component);
                let font_sz = (t::FS_XS - 1.5).max(8.0) * fz;
                for pin in &sym.pins {
                    let p = rel(self.w2s(el.to_world(pin.at, scale)));
                    let label = pkg
                        .and_then(|pk| pk.pins.iter().find(|d| d.id == pin.id))
                        .map(|d| d.name.clone())
                        .unwrap_or_else(|| pin.id.to_ascii_uppercase());
                    let eff_rot = (pin.rotation + el.rotation).rem_euclid(360);
                    let est_w = label.chars().count() as f32 * font_sz * 0.54;
                    let (ox, oy) = match eff_rot {
                        0 => (bl_s.0 + 4.0 * fz, p.1 - font_sz * 0.65),
                        180 => ((br_s.0 - est_w - 4.0 * fz).max(bl_s.0 + 4.0 * fz), p.1 - font_sz * 0.65),
                        90 => (p.0 - est_w * 0.5, bl_s.1 + 3.0 * fz),
                        _ => (p.0 - est_w * 0.5, br_s.1 - font_sz * 1.45),
                    };
                    let color = if el.pins.contains_key(&pin.id) { t::TEXT2() } else { t::TEXT3() };
                    push_lbl((ox, oy, label, color, font_sz, false, None), true);
                }
            }
        }
        // 网名（两个端点之间）：全场景走线只算一次，供每个网名找锚点
        let segs_all = self.segs_shared();
        // 元件 id → 下标（原先每个引脚线性查找，大场景 O(网 × 元件)）
        let elem_index: std::collections::HashMap<&str, usize> =
            self.scene.elements.iter().enumerate().map(|(i, e)| (e.id.as_str(), i)).collect();
        for (net, refs) in &self.scene.nets {
            if self.scene.label_nets.contains(net) {
                continue;
            }
            // 只取前两个引脚（锚点默认值只用 pts[0]/pts[1]），裁剪用它们的包围矩形
            let pts: Vec<(f32, f32)> = refs
                .iter()
                .filter_map(|r| {
                    let (id, pin) = r.split_once('.')?;
                    let el = &self.scene.elements[*elem_index.get(id)?];
                    let sym = self.lib.symbol_for(el);
                    el.pin_world(&sym, pin, scale)
                })
                .take(2)
                .collect();
            if pts.len() >= 2 {
                let span = (pts[0].0.min(pts[1].0), pts[0].1.min(pts[1].1), pts[0].0.max(pts[1].0), pts[0].1.max(pts[1].1));
                if !vis(span) {
                    continue;
                }
                // 锚点：若用户沿线拖动过该标签，则吸附回所属网最近线段上；否则自动长在该网最长清晰导线上。
                // 命中测试（net_label_at）复用本函数输出的同一标签列表，所以点击/拖拽/重命名位置完全一致。
                let default = ((pts[0].0 + pts[1].0) / 2.0, (pts[0].1 + pts[1].1) / 2.0);
                let net_segs: Vec<crate::render::label_layout::WSeg> =
                    segs_all.iter().filter(|s| &s.net == net).map(|s| (s.a, s.b)).collect();
                let anchor = if let Some(&saved) = self.scene.net_label_pos.get(net) {
                    crate::render::label_layout::project_onto_segs(saved, &net_segs).unwrap_or(saved)
                } else {
                    crate::render::label_layout::net_label_anchor(default, &net_segs, &elem_boxes, 4.0)
                };
                let m = rel(self.w2s(anchor));
                let fz = self.zoom.clamp(0.15, 4.0);
                let half_w = (net.chars().count() as f32 * 3.5 + 4.0) * fz;
                push_lbl((m.0 - half_w, m.1 - 8.5 * fz, net.clone(), rgba_u32(net_color(net)), t::FS_XS * fz, true, Some(net.clone())), true);
            }
        }
        // 子图标签（标题 + 端口名）
        for sh in &self.scene.subsheets {
            if !vis(sh.rect()) {
                continue;
            }
            let (x0, y0, _x1, _y1) = sh.rect();
            let p = rel(self.w2s((x0, y0)));
            push_lbl((p.0 + 8.0, p.1 + 12.0, format!("▣ {}", sh.name), t::TEXT(), t::FS_SM, false, None), true);
            for port in &sh.ports {
                let pos = sh.port_pos(port);
                let s0 = rel(self.w2s(pos));
                let dir = if port.side == crate::model::PortSide::Left { 1.0 } else { -1.0 };
                push_lbl((s0.0 + dir * 22.0, s0.1 - 20.0, port.name.clone(), t::TEXT2(), t::FS_XS, false, None), true);
            }
        }
        // 总线标签
        for bus in &self.scene.buses {
            if let (Some(a), Some(b)) = (bus.points.first(), bus.points.last()) {
                let c = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
                if !vis((c.0, c.1, c.0, c.1)) {
                    continue;
                }
                let mid = rel(self.w2s(c));
                push_lbl((mid.0, mid.1 - 24.0, format!("⧉ {}", bus.name), t::ACCENT(), t::FS_XS, true, None), true);
            }
        }
        // 网络标签（local / global）
        for l in &self.scene.net_labels {
            if !vis((l.x, l.y, l.x, l.y)) {
                continue;
            }
            if let Some(p) = Some(rel(self.w2s((l.x, l.y)))) {
                let is_gnd = l.kind.is_global() && l.text.eq_ignore_ascii_case("GND");
                let is_pwr = l.kind.is_global()
                    && matches!(l.text.to_ascii_uppercase().as_str(), "VCC" | "3V3" | "5V" | "+3V3" | "+5V");
                let txt = if is_gnd {
                    format!("⏚ {}", l.text)
                } else if is_pwr {
                    format!("⊤ {}", l.text)
                } else if l.kind.is_global() {
                    format!("◈ {}", l.text)
                } else {
                    l.text.clone()
                };
                // 联动高亮：标签所属网被选中 → 强调色 + 加粗（与波形行共用 net_highlighted 判定）
                let hl = self.net_highlighted(&l.net);
                let color = if hl {
                    t::ACCENT()
                } else if is_gnd {
                    t::GROUND()
                } else if is_pwr {
                    t::POWER()
                } else if l.kind.is_global() {
                    t::ACCENT()
                } else {
                    t::SIGNAL()
                };
                push_lbl((p.0, p.1 - 10.0, txt, color, t::FS_XS, hl || l.kind.is_global(), None), true);
            }
        }
        // 标尺刻度：顶部（x）与左侧（y）——强固定在标尺上，绝不参与碰撞推挤
        let mut step = 10.0f32;
        while step * self.zoom < 60.0 {
            step *= 2.0;
        }
        let ox = cx0 + t::RULER;
        let oy = cy0 + t::RULER;
        let w0 = (cx0 - ox) / self.zoom + self.cam.0;
        let w1 = (cx0 + cw - ox) / self.zoom + self.cam.0;
        let mut v = (w0 / step).floor() * step;
        while v < w1 {
            let sx = ox + (v - self.cam.0) * self.zoom;
            push_lbl((sx + 3.0 - cx0, t::RULER - 5.0, format!("{v:.0}"), t::TEXT3(), t::FS_XS, false, None), true);
            v += step;
        }
        let h0 = (cy0 - oy) / self.zoom + self.cam.1;
        let h1 = (cy0 + ch - oy) / self.zoom + self.cam.1;
        let mut v = (h0 / step).floor() * step;
        while v < h1 {
            let sy = oy + (v - self.cam.1) * self.zoom;
            push_lbl((2.0, sy + 10.0 - cy0, format!("{v:.0}"), t::TEXT3(), t::FS_XS, false, None), true);
            v += step;
        }
        // 仅对浮动读数徽章做温和避让；元件位号/参数值/引脚名/网名/标尺刻度全部强锚定不跳动
        let boxes: Vec<_> = out.iter().map(|(x, y, txt, ..)| crate::render::label_layout::text_box(*x, *y, txt)).collect();
        for (l, d) in out.iter_mut().zip(crate::render::label_layout::resolve(&boxes, &pinned)) {
            l.0 += d.0;
            l.1 += d.1;
        }
        // 最终按标签自身锚点裁剪：宽元件/长网可能包围盒与视口相交、但标签锚点（取中心）落在画布外很远，
        // 画布容器 overflow_hidden 本来就看不见；避让已在上面完成，这里只丢弃不可见项。
        if cull {
            let m = OVERLAY_CULL_MARGIN;
            out.retain(|l| (-m..=cw + m).contains(&l.0) && (-m..=ch + m).contains(&l.1));
        }
        out
    }


    /// 画布区域：背景 Prim + 叠加文本 + 鼠标/滚轮绑定。
    pub fn canvas_area(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        // 画布内所有叠加文本/标签/动态表面：裁切到标尺内侧 (left/top >= RULER)，绝不盖住顶部或左侧标尺
        let mut labels = div()
            .absolute()
            .left(px(-t::RULER))
            .top(px(-t::RULER))
            .right(px(0.))
            .bottom(px(0.));
        let mut ruler_labels = div().absolute().left(px(0.)).top(px(0.)).size_full().overflow_hidden();
        let mut legend = div().absolute().right(px(12.0)).top(px(t::RULER + 6.0)).flex().items_center().gap_3();
        for (label, color) in [("电源", t::POWER()), ("地", t::GROUND()), ("信号", t::SIGNAL()), ("LED", t::LED())] {
            let label = self.t(label);
            legend = legend.child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(div().w(px(12.0)).h(px(2.0)).bg(rgb(color)))
                    .child(div().text_size(px(t::fs(t::FS_XS))).text_color(rgb(t::TEXT3())).child(label)),
            );
        }
        labels = labels.child(legend);
        // 选中线的拖拽手柄：小方块（拐点/段中点），按下即可拖
        for (net, grab, p) in self.wire_handles() {
            let rel = self.w2s(p);
            let (lx, ly) = (rel.0 - t::canvas_x(), rel.1 - t::canvas_y());
            let net2 = net.clone();
            let is_corner = matches!(grab, crate::app::types::WireGrab::Corner { .. });
            let is_endpoint = matches!(grab, crate::app::types::WireGrab::Endpoint { .. });
            labels = labels.child(
                div()
                    .absolute()
                    .left(px(lx - if is_endpoint { 5.0 } else { 4.0 }))
                    .top(px(ly - if is_endpoint { 5.0 } else { 4.0 }))
                    .w(px(if is_endpoint { 10.0 } else { 8.0 }))
                    .h(px(if is_endpoint { 10.0 } else { 8.0 }))
                    .rounded(px(if is_corner { 2.0 } else if is_endpoint { 0.0 } else { 4.0 }))
                    .bg(rgb(if is_endpoint { t::LED() } else if is_corner { t::ACCENT() } else { t::SIGNAL() }))
                    .border_1()
                    .border_color(rgb(t::BG0()))
                    .cursor(gpui_kit::CursorStyle::ClosedHand)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, ev: &MouseDownEvent, _w, cx| {
                            let s = (f32::from(ev.position.x), f32::from(ev.position.y));
                            let world = this.s2w(s);
                            this.begin_net_drag_grab(net2.clone(), grab, s, world, cx);
                        }),
                    ),
            );
        }
        let fz = self.zoom.clamp(0.15, 4.0);
        for (x, y, txt, color, size, chip, net) in self.overlay_labels_with_net() {
            let mut el = div()
                .absolute()
                .left(px(x))
                .top(px(y))
                .whitespace_nowrap()
                .text_size(px(size))
                .text_color(rgb(color))
                .child(txt);
            if chip {
                el = el
                    .px(px(5.0 * fz))
                    .py(px(1.0 * fz))
                    .rounded(px(4.0 * fz))
                    .bg(rgb(t::BG1()))
                    .border_1()
                    .border_color(rgb(t::LINE()));
            }
            let is_ruler_tick = net.is_none() && !chip && (y <= t::RULER - 4.0 || x <= 4.0);
            if let Some(net) = net {
                let net2 = net.clone();
                el = el
                    .cursor(gpui_kit::CursorStyle::PointingHand)
                    .hover(|st| st.bg(rgb(t::BG3())))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, ev: &MouseDownEvent, _w, cx| {
                            let s = (f32::from(ev.position.x), f32::from(ev.position.y));
                            let world = this.s2w(s);
                            // 双击永远用于重命名；单击时若压在器件上则让位给器件选择
                            if ev.click_count < 2 && this.hit(world).is_some() {
                                return;
                            }
                            if ev.click_count >= 2 {
                                this.renaming_net = Some(net2.clone());
                                this.rename_buffer = net2.clone();
                                this.selected_nets = vec![net2.clone()];
                                this.rename_anchor = this.overlay_label_position(&net2);
                                this.status = this.t("重命名连线：输入新网名，回车确认");
                            } else {
                                this.start_net_drag(net2.clone(), s, world, ev.modifiers.shift, cx);
                            }
                            cx.stop_propagation();
                            cx.notify();
                        }),
                    );
            }
            if is_ruler_tick {
                ruler_labels = ruler_labels.child(el);
            } else {
                labels = labels.child(el);
            }
        }
        // 远程标签接线端口旗标（支持直接拖拽移动、单击选中整网 + 右侧属性实时编辑、按 E 无痕就地编辑）
        if !self.scene.label_nets.is_empty() {
            let cx0_rp = t::canvas_x();
            let cy0_rp = t::canvas_y();
            let fz = self.zoom.clamp(0.15, 4.0);
            let font_sz = (t::FS_XS - 1.5).max(8.0) * fz;
            for (pin_ref, net, tip, dir) in crate::model::routing::remote_port_stubs(&self.scene, &self.lib) {
                let sp = self.w2s(tip);
                let sx = sp.0 - cx0_rp;
                let sy = sp.1 - cy0_rp;
                let editing = self.editing_field.as_ref() == Some(&crate::app::editor::EditField::NetName(net.clone()));
                let disp = if editing { self.edit_display() } else { net.clone() };
                let fw = (disp.chars().count() as f32 * 6.2 + 12.0).max(26.0) * fz;
                let fh = 13.0 * fz;
                let pt = 5.5 * fz;
                let tx = if dir.0 > 0.5 {
                    sx + pt + 4.0 * fz
                } else if dir.0 < -0.5 {
                    sx - pt - fw + 4.0 * fz
                } else {
                    sx - fw * 0.5 + 4.0 * fz
                };
                let ty = if dir.1 < -0.5 {
                    sy - pt - fh + 1.0 * fz
                } else if dir.1 > 0.5 {
                    sy + pt + 1.0 * fz
                } else {
                    sy - font_sz * 0.65
                };
                let hl = self.net_highlighted(&net) || editing;
                let dimmed = self.net_focus_mode && !self.selected_nets.is_empty() && !hl;
                let color = if hl {
                    t::ACCENT()
                } else if dimmed {
                    t::TEXT3()
                } else {
                    rgba_u32(net_color(&net))
                };
                let pin_ref2 = pin_ref.clone();
                let net2 = net.clone();
                let port_el = div()
                    .absolute()
                    .left(px(tx - 2.0))
                    .top(px(ty - 1.0))
                    .px(px(2.0))
                    .whitespace_nowrap()
                    .text_size(px(font_sz))
                    .text_color(rgb(color))
                    .when(editing, |d| d.bg(rgb(t::BG0())).border_1().border_color(rgb(t::ACCENT())).rounded(px(3.0)))
                    .cursor(gpui_kit::CursorStyle::PointingHand)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, ev: &MouseDownEvent, _window, cx| {
                            let s = (f32::from(ev.position.x), f32::from(ev.position.y));
                            this.selected.clear();
                            this.selected_text = None;
                            this.selected_bus = None;
                            this.selected_seg = None;
                            this.selected_nets = vec![net2.clone()];
                            this.drag_session = Some(DragSession::RemotePort(crate::app::types::RemotePortDrag {
                                pin_ref: pin_ref2.clone(),
                                net: net2.clone(),
                                press: s,
                                origin: tip,
                                before: this.scene.net_port_pos.get(&pin_ref2).copied(),
                                started: false,
                            }));
                            this.status = format!("{} {}（拖拽移动 · 按 E 编辑）", this.t("选中网络"), net2);
                            cx.stop_propagation();
                            cx.notify();
                        }),
                    )
                    .child(disp);
                labels = labels.child(port_el);
            }
        }
        // 独立文本标注元素（支持自定义字号 / 加粗 / 颜色 / 边框 / 拖拽移动 / 按 E 或右侧属性无痕编辑）
        let cx0_txt = t::canvas_x();
        let cy0_txt = t::canvas_y();
        for (ti, item) in self.scene.texts.iter().enumerate() {
            let sp = self.w2s((item.x, item.y));
            let lx = sp.0 - cx0_txt;
            let ly = sp.1 - cy0_txt;
            let selected = self.selected_text == Some(ti);
            let editing = self.editing_field == Some(crate::app::editor::EditField::TextContent(ti));
            let disp = if editing { self.edit_display() } else { item.text.clone() };
            let z_txt = self.zoom.clamp(0.15, 4.0);
            let fz = (item.style.font_size * z_txt).clamp(3.0, 96.0);
            let col = item.style.color.unwrap_or_else(t::TEXT);
            let mut node = div()
                .absolute()
                .left(px(lx))
                .top(px(ly))
                .px(px(if item.style.boxed || selected { 6.0 * z_txt } else { 2.0 * z_txt }))
                .py(px(if item.style.boxed || selected { 3.0 * z_txt } else { 1.0 * z_txt }))
                .rounded(px(t::R_SM * z_txt))
                .whitespace_nowrap()
                .text_size(px(fz))
                .text_color(rgb(col))
                .when(item.style.bold, |d| d.font_weight(gpui_kit::FontWeight::BOLD))
                .when(item.style.boxed, |d| {
                    d.bg(rgb(t::BG1())).border_1().border_color(rgb(t::LINE2()))
                })
                .when(selected, |d| {
                    d.bg(rgb(t::BG1())).border_1().border_color(rgb(t::ACCENT()))
                })
                .child(disp);
            if editing {
                node = node.border_color(rgb(t::ACCENT()));
            }
            labels = labels.child(node);
        }
        // 4×4 矩阵键盘画布交互按键（1-9 / * 0 # / A-D 清晰居中丝印，支持直接点击触发按键）
        {
            let scale = self.scene.sheet.scale();
            let fz = self.zoom.clamp(0.15, 4.0);
            let last_key = self.devices.keypad_last.as_ref().map(|(k, _)| k.as_str());
            let sim_mode = self.view_mode == crate::app::editor::WorkspaceMode::Simulation;
            for el in &self.scene.elements {
                if !sim_mode {
                    break;
                }
                if el.component == "keypad-4x4" && self.zoom >= 0.4 {
                    for r in 0..4usize {
                        for c in 0..4usize {
                            // 键盘格区：symbol x ∈ [-4, 20]（每格宽 6），y ∈ [-30, 30]（每格高 15）
                            let sx0 = -4.0 + c as f32 * 6.0;
                            let sy0 = -30.0 + r as f32 * 15.0;
                            let p0 = self.w2s(el.to_world((sx0, sy0), scale));
                            let p1 = self.w2s(el.to_world((sx0 + 6.0, sy0 + 15.0), scale));
                            let lx = p0.0.min(p1.0) - cx0_txt;
                            let ly = p0.1.min(p1.1) - cy0_txt;
                            let w = (p1.0 - p0.0).abs().max(10.0);
                            let h = (p1.1 - p0.1).abs().max(10.0);
                            let key_str = crate::app::devices::KEYPAD_LAYOUT[r][c];
                            let active = last_key == Some(key_str);
                            let btn = div()
                                .absolute()
                                .left(px(lx + 1.0))
                                .top(px(ly + 1.0))
                                .w(px((w - 2.0).max(8.0)))
                                .h(px((h - 2.0).max(8.0)))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded(px(2.0 * fz))
                                .bg(rgb(if active { t::ACCENT_SOFT() } else { t::BG0() }))
                                .border_1()
                                .border_color(rgb(if active { t::ACCENT() } else { t::LINE() }))
                                .text_size(px((10.5 * fz).clamp(7.5, 22.0)))
                                .text_color(rgb(if active { t::ACCENT() } else { t::TEXT() }))
                                .cursor(gpui_kit::CursorStyle::PointingHand)
                                .hover(|s| s.bg(rgb(t::BG3())))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _ev: &MouseDownEvent, _w, cx| {
                                        this.press_keypad_key(r, c, cx);
                                        cx.stop_propagation();
                                    }),
                                )
                                .child(key_str);
                            labels = labels.child(btn);
                        }
                    }
                } else if el.component == "ov2640" && self.devices.cam_active {
                    if let Some(frame_img) = self.devices.cam_image.lock().ok().and_then(|g| g.clone()) {
                        let sym = self.lib.symbol_for(el);
                        let (x0, y0, x1, y1) = el.body_bbox(&sym, scale);
                        // 居中 4:3 真彩取景框，避开左右两侧引脚丝印
                        let p0 = self.w2s((x0 + 52.0, (y0 + y1) * 0.5 - 52.0));
                        let p1 = self.w2s((x1 - 52.0, (y0 + y1) * 0.5 + 52.0));
                        let lx = p0.0.min(p1.0) - cx0_txt;
                        let ly = p0.1.min(p1.1) - cy0_txt;
                        let w = (p1.0 - p0.0).abs().max(24.0);
                        let h = (p1.1 - p0.1).abs().max(18.0);
                        let preview = div()
                            .absolute()
                            .left(px(lx))
                            .top(px(ly))
                            .w(px(w))
                            .h(px(h))
                            .rounded(px(4.0 * fz))
                            .overflow_hidden()
                            .bg(rgb(0x090d14))
                            .border_1()
                            .border_color(rgb(t::ACCENT()))
                            .child(
                                gpui_kit::gpui::img(frame_img)
                                    .w(px(w))
                                    .h(px(h))
                                    .object_fit(gpui_kit::gpui::ObjectFit::Cover),
                            );
                        labels = labels.child(preview);
                    }
                } else if el.component == "rc522" && self.zoom >= 0.45 && self.devices.rfid_active.is_some() {
                    if let Some((uid, _)) = &self.devices.rfid_active {
                        let p = self.w2s(el.to_world((6.0, 0.0), scale));
                        let badge = div()
                            .absolute()
                            .left(px(p.0 - cx0_txt - 36.0 * fz))
                            .top(px(p.1 - cy0_txt - 8.0 * fz))
                            .px(px(4.0 * fz))
                            .py(px(1.5 * fz))
                            .rounded(px(3.0 * fz))
                            .bg(rgb(t::ACCENT_SOFT()))
                            .border_1()
                            .border_color(rgb(t::ACCENT()))
                            .text_size(px((8.5 * fz).clamp(7.0, 18.0)))
                            .text_color(rgb(t::ACCENT()))
                            .child(format!("NFC {uid}"));
                        labels = labels.child(badge);
                    }
                } else if el.component == "uart-sim" && self.zoom >= 0.20 {
                    let p0 = self.w2s(el.to_world((-15.0, -20.0), scale));
                    let p1 = self.w2s(el.to_world((45.0, 20.0), scale));
                    let lx = p0.0.min(p1.0) - cx0_txt;
                    let ly = p0.1.min(p1.1) - cy0_txt;
                    let w = (p1.0 - p0.0).abs().max(24.0);
                    let h = (p1.1 - p0.1).abs().max(18.0);
                    let baud = el.params.get("baud").copied().unwrap_or(115200.0).round() as u32;
                    let mut term = div()
                        .absolute()
                        .left(px(lx))
                        .top(px(ly))
                        .w(px(w))
                        .h(px(h))
                        .rounded(px(3.0 * fz))
                        .overflow_hidden()
                        .bg(rgb(0x0b1017))
                        .border_1()
                        .border_color(rgb(0x2a3b4c))
                        .px(px(4.0 * fz))
                        .py(px(2.5 * fz))
                        .flex()
                        .flex_col()
                        .gap(px(1.0 * fz))
                        .child(
                            div()
                                .text_size(px((8.5 * fz).clamp(2.5, 28.0)))
                                .text_color(rgb(0x58a6ff))
                                .whitespace_nowrap()
                                .child(format!("UART {baud} 8N1")),
                        );
                    let lines = uart_terminal_display_lines(&self.devices);
                    if !lines.is_empty() {
                        let start = lines.len().saturating_sub(6);
                        for ln in &lines[start..] {
                            term = term.child(
                                div()
                                    .text_size(px((8.0 * fz).clamp(2.5, 26.0)))
                                    .text_color(rgb(0x3fb950))
                                    .whitespace_nowrap()
                                    .overflow_hidden()
                                    .child(ln.clone()),
                            );
                        }
                    } else {
                        term = term.child(
                            div()
                                .text_size(px((8.0 * fz).clamp(2.5, 26.0)))
                                .text_color(rgb(0x6e7681))
                                .whitespace_nowrap()
                                .child("READY > waiting TX..."),
                        );
                    }
                    labels = labels.child(term);
                } else if self.zoom >= 0.20 {
                    // 叠加优先级：若当前仿真快照已有 SurfaceState（如 MCU 写入 SSD1306 帧缓冲），则跳过 L1 behavior.yaml 静态覆盖层
                    let has_sample_surface = self
                        .sample()
                        .is_some_and(|s| s.surfaces.contains_key(&el.id));
                    // 通用元器件可执行模型动态表面（归一化 [0..1] 映射到元件 body_bbox）与画布交互控件
                    if should_render_behavior_surface(has_sample_surface) {
                        if let Some(inst) = self.runtime.instances.get(&el.id) {
                            let sym = self.lib.symbol_for(el);
                            let (bx0, by0, bx1, by1) = el.body_bbox(&sym, scale);
                            let p0 = self.w2s((bx0, by0));
                            let p1 = self.w2s((bx1, by1));
                            let sx0 = p0.0.min(p1.0) - cx0_txt;
                            let sy0 = p0.1.min(p1.1) - cy0_txt;
                            let sw = (p1.0 - p0.0).abs().max(12.0);
                            let sh = (p1.1 - p0.1).abs().max(12.0);
                            for sp in &inst.surface {
                                match sp {
                                    crate::runtime::SurfacePrim::Rect { rect, color, border } => {
                                        let mut r = div()
                                            .absolute()
                                            .left(px(sx0 + rect[0] * sw))
                                            .top(px(sy0 + rect[1] * sh))
                                            .w(px((rect[2] * sw).max(2.0)))
                                            .h(px((rect[3] * sh).max(2.0)))
                                            .rounded(px((2.5 * fz).clamp(1.0, 6.0)))
                                            .bg(rgb(*color));
                                        if let Some(bc) = border {
                                            r = r.border_1().border_color(rgb(*bc));
                                        }
                                        labels = labels.child(r);
                                    }
                                    crate::runtime::SurfacePrim::Led { cx: lcx, cy: lcy, r: lr, rgb: col, on } => {
                                        let d = (lr * 2.0 * sw.min(sh)).max(4.0);
                                        let led = div()
                                            .absolute()
                                            .left(px(sx0 + lcx * sw - d * 0.5))
                                            .top(px(sy0 + lcy * sh - d * 0.5))
                                            .w(px(d))
                                            .h(px(d))
                                            .rounded(px(d * 0.5))
                                            .bg(rgb(if *on { *col } else { 0x262c36 }))
                                            .border_1()
                                            .border_color(rgb(if *on { 0xffffff } else { 0x484f58 }));
                                        labels = labels.child(led);
                                    }
                                    crate::runtime::SurfacePrim::Bar { rect, ratio, color, bg } => {
                                        let bw = (rect[2] * sw).max(4.0);
                                        let bh = (rect[3] * sh).max(3.0);
                                        let ratio = clamp_bar_ratio(*ratio);
                                        let bar = div()
                                            .absolute()
                                            .left(px(sx0 + rect[0] * sw))
                                            .top(px(sy0 + rect[1] * sh))
                                            .w(px(bw))
                                            .h(px(bh))
                                            .rounded(px((2.0 * fz).clamp(1.0, 4.0)))
                                            .overflow_hidden()
                                            .bg(rgb(*bg))
                                            .child(div().h_full().w(px(bw * ratio)).bg(rgb(*color)));
                                        labels = labels.child(bar);
                                    }
                                    crate::runtime::SurfacePrim::Text { x, y, size, color, text } => {
                                        let avail_w = ((1.0 - x).max(0.22) * sw - 2.0).max(6.0);
                                        let char_cnt = text.chars().count().max(1) as f32;
                                        let max_by_w = avail_w / (char_cnt * 0.62);
                                        let tsz = (size * sh).min(max_by_w).clamp(3.0, 24.0);
                                        labels = labels.child(
                                            div()
                                                .absolute()
                                                .left(px(sx0 + x * sw))
                                                .top(px(sy0 + y * sh))
                                                .max_w(px(avail_w))
                                                .overflow_hidden()
                                                .whitespace_nowrap()
                                                .text_size(px(tsz))
                                                .text_color(rgb(*color))
                                                .child(text.clone()),
                                        );
                                    }
                                    crate::runtime::SurfacePrim::Seg7 { rect, mask, color } => {
                                        let rx = sx0 + rect[0] * sw;
                                        let ry = sy0 + rect[1] * sh;
                                        let rw = (rect[2] * sw).max(8.0);
                                        let rh = (rect[3] * sh).max(12.0);
                                        let th = (rw * 0.14).clamp(1.5, 5.0);
                                        let seg_rects: [(f32, f32, f32, f32); 7] = [
                                            (th, 0.0, rw - 2.0 * th, th),                           // a
                                            (rw - th, th, th, rh * 0.5 - 1.5 * th),                 // b
                                            (rw - th, rh * 0.5 + 0.5 * th, th, rh * 0.5 - 1.5 * th),// c
                                            (th, rh - th, rw - 2.0 * th, th),                       // d
                                            (0.0, rh * 0.5 + 0.5 * th, th, rh * 0.5 - 1.5 * th),    // e
                                            (0.0, th, th, rh * 0.5 - 1.5 * th),                     // f
                                            (th, rh * 0.5 - 0.5 * th, rw - 2.0 * th, th),           // g
                                        ];
                                        for (bit, (ox, oy, w, h)) in seg_rects.iter().enumerate() {
                                            let lit = (mask & (1 << bit)) != 0;
                                            labels = labels.child(
                                                div()
                                                    .absolute()
                                                    .left(px(rx + ox))
                                                    .top(px(ry + oy))
                                                    .w(px(w.max(1.5)))
                                                    .h(px(h.max(1.5)))
                                                    .rounded(px(1.0))
                                                    .bg(rgb(if lit { *color } else { 0x262c36 })),
                                            );
                                        }
                                    }
                                }
                            }
                            // 画布内可点击交互控件（如拨动开关 / 按键）
                            if let Some(model) = self.lib.get(&el.component).and_then(|p| p.behavior.as_ref()) {
                                for ctrl in &model.controls {
                                    let Some(rc) = ctrl.rect else { continue };
                                    if !matches!(ctrl.kind, crate::runtime::ControlKind::Toggle | crate::runtime::ControlKind::Button) {
                                        continue;
                                    }
                                    let cur = self.runtime.control_value(&el.id, &ctrl.id, ctrl.default);
                                    let on = cur > 0.5;
                                    let el_id = el.id.clone();
                                    let cid = ctrl.id.clone();
                                    let next_v = if on { 0.0 } else { 1.0 };
                                    let btn = div()
                                        .absolute()
                                        .left(px(sx0 + rc[0] * sw))
                                        .top(px(sy0 + rc[1] * sh))
                                        .w(px((rc[2] * sw).max(14.0)))
                                        .h(px((rc[3] * sh).max(10.0)))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .rounded(px((3.0 * fz).clamp(1.5, 6.0)))
                                        .bg(rgb(if on { t::ACCENT() } else { t::BG2() }))
                                        .border_1()
                                        .border_color(rgb(t::LINE2()))
                                        .text_size(px((7.5 * fz).clamp(3.0, 14.0)))
                                        .text_color(rgb(if on { 0xffffff } else { t::TEXT() }))
                                        .cursor(gpui_kit::CursorStyle::PointingHand)
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(move |this, _ev: &MouseDownEvent, _w, cx| {
                                                this.runtime.set_control(&el_id, &cid, next_v);
                                                this.record_scenario_action(crate::app::scenario::ScenarioAction::SetControl {
                                                    el_id: el_id.clone(),
                                                    ctrl_id: cid.clone(),
                                                    value: next_v,
                                                });
                                                cx.stop_propagation();
                                                cx.notify();
                                            }),
                                        )
                                        .child(if on { "ON" } else { "OFF" });
                                    labels = labels.child(btn);
                                }
                            }
                        }
                    }
                }
            }
        }
        // 学术风模块分区框左上角内嵌标题文本 + 选中高亮边框/右下角缩放手柄/就地无痕改名 + 手绘拉框实时预览
        let z_mod = self.zoom.clamp(0.15, 4.0);
        for (mi, m) in self.scene.modules.iter().enumerate() {
            let is_sel = self.selected_module == Some(mi);
            let editing_title = self.editing_field == Some(crate::app::editor::EditField::ModuleTitle(mi));
            let sp = self.w2s((m.x + 8.0, m.y + 5.0));
            if is_sel {
                let p0 = self.w2s((m.x, m.y));
                let p1 = self.w2s((m.x + m.w, m.y + m.h));
                let bw = (p1.0 - p0.0).max(8.0);
                let bh = (p1.1 - p0.1).max(8.0);
                labels = labels
                    .child(
                        div()
                            .absolute()
                            .left(px(p0.0 - cx0_txt))
                            .top(px(p0.1 - cy0_txt))
                            .w(px(bw))
                            .h(px(bh))
                            .border_2()
                            .border_color(rgb(t::ACCENT())),
                    )
                    // 右下角拖拽缩放手柄
                    .child(
                        div()
                            .absolute()
                            .left(px(p1.0 - cx0_txt - 5.0))
                            .top(px(p1.1 - cy0_txt - 5.0))
                            .w(px(10.0))
                            .h(px(10.0))
                            .rounded(px(2.0))
                            .bg(rgb(t::ACCENT()))
                            .border_1()
                            .border_color(rgb(0xffffff)),
                    );
            }
            if editing_title {
                let display = self.edit_display();
                labels = labels.child(
                    div()
                        .absolute()
                        .left(px(sp.0 - cx0_txt - 2.0))
                        .top(px(sp.1 - cy0_txt - 2.0))
                        .px_1()
                        .rounded(px(3.0))
                        .bg(rgb(t::BG0()))
                        .border_1()
                        .border_color(rgb(t::ACCENT()))
                        .whitespace_nowrap()
                        .text_size(px((11.0 * z_mod).clamp(8.0, 24.0)))
                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                        .text_color(rgb(t::TEXT()))
                        .child(display),
                );
            } else {
                let title_txt = if m.subtitle.is_empty() {
                    m.title.clone()
                } else {
                    format!("{}  —  {}", m.title, m.subtitle)
                };
                labels = labels.child(
                    div()
                        .absolute()
                        .left(px(sp.0 - cx0_txt))
                        .top(px(sp.1 - cy0_txt))
                        .whitespace_nowrap()
                        .text_size(px((11.0 * z_mod).clamp(4.0, 24.0)))
                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                        .text_color(rgb(if is_sel { t::ACCENT() } else { t::TEXT() }))
                        .child(title_txt),
                );
            }
        }
        // 手绘模块分区框拖拽中的实时预览框 + 尺寸提示
        if let Some(crate::app::types::DragSession::Module(crate::app::types::ModuleDrag::Draw {
            start_world,
            cur_world,
        })) = &self.drag_session
        {
            let x0 = start_world.0.min(cur_world.0);
            let y0 = start_world.1.min(cur_world.1);
            let x1 = start_world.0.max(cur_world.0);
            let y1 = start_world.1.max(cur_world.1);
            let p0 = self.w2s((x0, y0));
            let p1 = self.w2s((x1, y1));
            labels = labels.child(
                div()
                    .absolute()
                    .left(px(p0.0 - cx0_txt))
                    .top(px(p0.1 - cy0_txt))
                    .w(px((p1.0 - p0.0).max(4.0)))
                    .h(px((p1.1 - p0.1).max(4.0)))
                    .border_2()
                    .border_color(rgb(t::ACCENT()))
                    .bg(gpui_kit::Hsla { a: 0.08, ..rgb(t::ACCENT()).into() })
                    .child(
                        div()
                            .px_1()
                            .text_size(px(10.0))
                            .text_color(rgb(t::ACCENT()))
                            .child(format!("{:.0} × {:.0}", x1 - x0, y1 - y0)),
                    ),
            );
        }
        // 工程大框坐标分格（1..6 / A..D）与右下角项目描述标题栏（Title Block）
        if let Some(ref tb) = self.scene.title_block {
            let m = 28.0f32;
            let w = self.scene.sheet.w;
            let h = self.scene.sheet.h;
            let z_tb = self.zoom.clamp(0.15, 4.0);
            // 顶部/底部 1..6 坐标号
            for c in 0..6usize {
                let cx_w = m + (w - 2.0 * m) * ((c as f32 + 0.5) / 6.0);
                let top_p = self.w2s((cx_w - 4.0, 6.0));
                let bot_p = self.w2s((cx_w - 4.0, h - m + 6.0));
                let lbl = format!("{}", c + 1);
                for pt in [top_p, bot_p] {
                    labels = labels.child(
                        div()
                            .absolute()
                            .left(px(pt.0 - cx0_txt))
                            .top(px(pt.1 - cy0_txt))
                            .text_size(px((10.0 * z_tb).clamp(3.0, 20.0)))
                            .text_color(rgb(t::TEXT3()))
                            .child(lbl.clone()),
                    );
                }
            }
            // 左右 A..D 坐标字母
            for (r, ch) in ["A", "B", "C", "D"].iter().enumerate() {
                let cy_w = m + (h - 2.0 * m) * ((r as f32 + 0.5) / 4.0);
                let lp = self.w2s((8.0, cy_w - 6.0));
                let rp = self.w2s((w - m + 8.0, cy_w - 6.0));
                for pt in [lp, rp] {
                    labels = labels.child(
                        div()
                            .absolute()
                            .left(px(pt.0 - cx0_txt))
                            .top(px(pt.1 - cy0_txt))
                            .text_size(px((10.0 * z_tb).clamp(3.0, 20.0)))
                            .text_color(rgb(t::TEXT3()))
                            .child(*ch),
                    );
                }
            }
            let tb_w = 540.0f32.min((w - 2.0 * m).max(200.0));
            let tb_h = 148.0f32;
            let tx0 = w - m - tb_w;
            let ty0 = h - m - tb_h;
            let sp1 = self.w2s((tx0 + 14.0, ty0 + 10.0));
            let sp2 = self.w2s((tx0 + 14.0, ty0 + 54.0));
            let sp3 = self.w2s((tx0 + 14.0, ty0 + 92.0));
            let sp4 = self.w2s((tx0 + 14.0, ty0 + 124.0));
            let total_pages = 1 + self.scene.extra_pages.len();
            labels = labels
                .child(
                    div()
                        .absolute()
                        .left(px(sp1.0 - cx0_txt))
                        .top(px(sp1.1 - cy0_txt))
                        .whitespace_nowrap()
                        .text_size(px((15.0 * z_tb).clamp(4.0, 38.0)))
                        .font_weight(gpui_kit::FontWeight::BOLD)
                        .text_color(rgb(t::TEXT()))
                        .child(tb.title.clone()),
                )
                .when(!tb.comment.is_empty(), |d| {
                    d.child(
                        div()
                            .absolute()
                            .left(px(sp2.0 - cx0_txt))
                            .top(px(sp2.1 - cy0_txt))
                            .whitespace_nowrap()
                            .text_size(px((11.0 * z_tb).clamp(3.0, 26.0)))
                            .text_color(rgb(t::TEXT2()))
                            .child(tb.comment.clone()),
                    )
                })
                .child(
                    div()
                        .absolute()
                        .left(px(sp3.0 - cx0_txt))
                        .top(px(sp3.1 - cy0_txt))
                        .whitespace_nowrap()
                        .text_size(px((10.5 * z_tb).clamp(3.0, 24.0)))
                        .text_color(rgb(t::TEXT2()))
                        .child(format!(
                            "{}  |  {}  |  Rev: {}",
                            if tb.company.is_empty() { "Zhul EDA" } else { tb.company.as_str() },
                            if tb.author.is_empty() { "Engineer" } else { tb.author.as_str() },
                            tb.rev
                        )),
                )
                .child(
                    div()
                        .absolute()
                        .left(px(sp4.0 - cx0_txt))
                        .top(px(sp4.1 - cy0_txt))
                        .whitespace_nowrap()
                        .text_size(px((10.5 * z_tb).clamp(3.0, 24.0)))
                        .text_color(rgb(t::TEXT3()))
                        .child(format!(
                            "Size: {}  |  Date: {}  |  Sheet: {} (1/{total_pages})",
                            tb.paper, tb.date, self.scene.page_name
                        )),
                );
        }
        let (rubber, ghost) = self.drag_session.as_ref().and_then(DragSession::as_element).map_or((None, Vec::new()), |d| {
            let widest = self.hover.unwrap_or((0.0, 0.0));
            if d.kind == DragKind::Rubber {
                (Some((d.start_world.0, d.start_world.1, widest.0, widest.1)), Vec::new())
            } else if d.kind == DragKind::Move {
                // 元件是实时拖动的（标签也实时跟随），不再画原位 ghost，避免"快慢对不上"
                (None, Vec::new())
            } else {
                (None, Vec::new())
            }
        });
        // 拉线预览：正交模式走 A* 实时避让（与松手提交同一函数），45° 模式斜走（见 app/wire_route.rs）
        let wire_preview: Option<Vec<(f32, f32)>> = self.wire_preview_points();
        let values = self.elem_values();
        let (pins, nodes) = self.sample().map(|s| (s.pins.clone(), s.nodes.clone())).unwrap_or_default();
        let segs_cached = self.segs_shared();
        let seg_index = self.seg_index_shared();
        let sim_mode_prims = self.view_mode == crate::app::editor::WorkspaceMode::Simulation;
        let inp = crate::render::prim::PrimsInput {
            lib: &self.lib,
            scene: &self.scene,
            cam: self.cam,
            zoom: self.zoom,
            selected: &self.selected,
            rubber,
            ghost: &ghost,
            wire_preview: wire_preview.as_deref(),
            values: if sim_mode_prims { Some(&values) } else { None },
            pins: &pins,
            nodes: &nodes,
            selected_nets: &self.selected_nets,
            hover_net: self.hover_net.as_deref(),
            hover_pin: self.hover_pin,
            erc_marks: &self.erc_markers(),
            probes: &self.probes,
            show_grid: self.show_grid,
            cull: true,
            segs: Some(&segs_cached[..]),
            seg_index: Some(&seg_index),
        };
        // 底图按（场景签名 + 视图 + 动态画布尺寸）缓存；叠加层每帧重建
        let vp_hash = (t::canvas_x().to_bits() as u64)
            ^ ((t::canvas_w().to_bits() as u64).rotate_left(13))
            ^ ((t::canvas_h().to_bits() as u64).rotate_left(29));
        let key = crate::app::render_cache::view_key(
            crate::app::render_cache::scene_signature(&self.scene),
            self.cam,
            self.zoom,
            (u64::from(self.show_grid) | (u64::from(sim_mode_prims) << 62) | ((self.sample_idx as u64) << 1))
                ^ crate::app::render_cache::style_flags(self.settings.theme(), self.settings.font_scale).rotate_left(17)
                ^ vp_hash,
        );
        let cam = self.cam;
        let zoom = self.zoom;
        let base = self.prim_cache.base(key, || {
            let mut v = crate::render::prim::build_base_prims(&inp);
            v.extend(crate::render::ruler::ruler_prims(cam, zoom));
            v
        });
        let mut overlay = crate::render::prim::build_overlay_prims(&inp);
        // 解耦元器件动态表面渲染（OLED 像素帧缓冲 / 数码管 / 虚拟示波器 / 音频电平）
        if let Some(sample) = self.sample().cloned() {
            let scale = self.scene.sheet.scale();
            for el in &self.scene.elements {
                if let Some(surface) = sample.surfaces.get(&el.id) {
                    let (p0, p1) = match el.component.as_str() {
                        "ssd1306" | "ssd1306-spi" => {
                            (self.w2s(el.to_world((-26.0, -16.0), scale)), self.w2s(el.to_world((26.0, 10.0), scale)))
                        }
                        "st7789-spi" => {
                            (self.w2s(el.to_world((-21.0, -26.0), scale)), self.w2s(el.to_world((21.0, 16.0), scale)))
                        }
                        "ili9341-spi" => {
                            (self.w2s(el.to_world((-30.0, -21.0), scale)), self.w2s(el.to_world((30.0, 19.0), scale)))
                        }
                        _ => {
                            let sym = self.lib.symbol_for(el);
                            let (x0, y0, x1, y1) = el.bbox(&sym, scale);
                            (self.w2s((x0 + 8.0, y0 + 8.0)), self.w2s((x1 - 8.0, y1 - 8.0)))
                        }
                    };
                    let rect = (p0.0.min(p1.0), p0.1.min(p1.1), p0.0.max(p1.0), p0.1.max(p1.1));
                    crate::render::surface::emit_surface(&mut overlay, rect, surface);
                }
            }
        }
        // 实时系统麦克风 / 蜂鸣器动态音频表面（INMP441 采集电平 / BZ1 鸣响动画）
        {
            let scale = self.scene.sheet.scale();
            let mic_on = self.devices.mic_active;
            let mic_lv = self.devices.mic_level_f32();
            let buzz_on = self
                .sample()
                .and_then(|s| s.nodes.get("BUZZ_PWM").copied())
                .map(|v| v > 1.5)
                .unwrap_or(false);
            for el in &self.scene.elements {
                if el.component == "inmp441" && mic_on {
                    let sym = self.lib.symbol_for(el);
                    let (x0, y0, x1, y1) = el.body_bbox(&sym, scale);
                    let p0 = self.w2s((x0 + 6.0, y0 + 6.0));
                    let p1 = self.w2s((x1 - 6.0, y1 - 6.0));
                    let rect = (p0.0.min(p1.0), p0.1.min(p1.1), p0.0.max(p1.0), p0.1.max(p1.1));
                    crate::render::surface::emit_surface(
                        &mut overlay,
                        rect,
                        &crate::model::trace::SurfaceState::Audio { active: true, freq_hz: 16_000.0, level: mic_lv },
                    );
                } else if el.component == "buzzer" && buzz_on {
                    let sym = self.lib.symbol_for(el);
                    let (x0, y0, x1, y1) = el.body_bbox(&sym, scale);
                    let p0 = self.w2s((x0 + 4.0, y0 + 4.0));
                    let p1 = self.w2s((x1 - 4.0, y1 - 4.0));
                    let rect = (p0.0.min(p1.0), p0.1.min(p1.1), p0.0.max(p1.0), p0.1.max(p1.1));
                    crate::render::surface::emit_surface(
                        &mut overlay,
                        rect,
                        &crate::model::trace::SurfaceState::Audio { active: true, freq_hz: 2_700.0, level: 0.85 },
                    );
                }
            }
        }
        if let Some((net, sa, sb)) = &self.selected_seg {
            if self.selected_nets.contains(net) {
                let a = self.w2s(*sa);
                let b = self.w2s(*sb);
                let mut halo = rgb(t::LED());
                halo.a = 0.28;
                overlay.push(crate::render::Prim::Stroke { pts: vec![a, b], w: 8.0, color: halo, dashed: false, closed: false });
                overlay.push(crate::render::Prim::Stroke { pts: vec![a, b], w: 3.4, color: rgb(t::LED()), dashed: false, closed: false });
            }
        }
        if std::env::var("ZS_GUI_PERF_CACHE").is_ok() {
            eprintln!(
                "cache: base {} prims · hits {} · misses {}",
                base.len(),
                self.prim_cache.hits,
                self.prim_cache.misses
            );
        }
        let cursor = if self.space_held {
            gpui_kit::CursorStyle::OpenHand
        } else {
            match self.tool {
                crate::app::types::Tool::Wire => gpui_kit::CursorStyle::Crosshair,
                crate::app::types::Tool::Pan => gpui_kit::CursorStyle::OpenHand,
                _ if self.drag_session.as_ref().map(|s| s.as_net().is_some()).unwrap_or(false) => gpui_kit::CursorStyle::ClosedHand,
                _ if self.hover_net.is_some() || self.hover_pin.is_some() => gpui_kit::CursorStyle::PointingHand,
                _ => gpui_kit::CursorStyle::Arrow,
            }
        };
        div()
            .id("schematic-canvas")
            .role(Role::Canvas)
            .aria_label(self.t("原理图画布"))
            .flex_1()
            .relative()
            .overflow_hidden()
            .cursor(cursor)
            .child(
                canvas(|_, _, _| {}, move |bounds, _, window: &mut Window, _| {
                    let bw = f32::from(bounds.size.width);
                    let bh = f32::from(bounds.size.height);
                    if !cfg!(test) && bw >= 40.0 && bh >= 40.0 {
                        t::set_canvas_rect(
                            f32::from(bounds.origin.x),
                            f32::from(bounds.origin.y),
                            bw,
                            bh,
                        );
                    }
                    paint_prims(window, &base);
                    paint_prims(window, &overlay);
                })
                .size_full(),
            )
            .child(
                div()
                    .absolute()
                    .left(px(t::RULER))
                    .top(px(t::RULER))
                    .right(px(0.))
                    .bottom(px(0.))
                    .overflow_hidden()
                    .child(labels),
            )
            .child(ruler_labels)
            // 多页原理图底部页签栏（左下角悬浮，支持多页切换与一键新增图纸页）
            .child({
                let cur_page_name = if self.scene.page_name.is_empty() {
                    self.t("主图")
                } else {
                    self.scene.page_name.clone()
                };
                let extra_names: Vec<(usize, String)> = self
                    .scene
                    .extra_pages
                    .iter()
                    .enumerate()
                    .map(|(i, p)| (i + 1, p.name.clone()))
                    .collect();
                let mut bar = div()
                    .absolute()
                    .left(px(t::RULER + 8.0))
                    .bottom(px(8.0))
                    .flex()
                    .items_center()
                    .gap_1()
                    .px(px(4.0))
                    .py(px(3.0))
                    .rounded(px(t::R_SM))
                    .bg(rgb(t::BG1()))
                    .border_1()
                    .border_color(rgb(t::LINE()))
                    .shadow_sm()
                    .child(
                        div()
                            .px(px(8.0))
                            .py(px(2.0))
                            .rounded(px(t::R_SM))
                            .bg(rgb(t::ACCENT_SOFT()))
                            .border_1()
                            .border_color(rgb(t::ACCENT()))
                            .text_size(px(t::fs(t::FS_XS)))
                            .text_color(rgb(t::TEXT()))
                            .child(cur_page_name),
                    );
                for (pidx, pname) in extra_names {
                    bar = bar.child(
                        div()
                            .px(px(8.0))
                            .py(px(2.0))
                            .rounded(px(t::R_SM))
                            .bg(rgb(t::BG0()))
                            .border_1()
                            .border_color(rgb(t::LINE()))
                            .text_size(px(t::fs(t::FS_XS)))
                            .text_color(rgb(t::TEXT2()))
                            .cursor_pointer()
                            .hover(|s| s.bg(rgb(t::BG3())).text_color(rgb(t::TEXT())))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _ev: &MouseDownEvent, _w, cx| {
                                    cx.stop_propagation();
                                    this.switch_schematic_page(pidx, cx);
                                }),
                            )
                            .child(pname),
                    );
                }
                bar.child(
                    div()
                        .px(px(6.0))
                        .py(px(2.0))
                        .rounded(px(t::R_SM))
                        .text_size(px(t::fs(t::FS_XS)))
                        .text_color(rgb(t::ACCENT()))
                        .cursor_pointer()
                        .hover(|s| s.bg(rgb(t::BG3())))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _ev: &MouseDownEvent, _w, cx| {
                                cx.stop_propagation();
                                this.add_schematic_page(cx);
                            }),
                        )
                        .child(format!("+ {}", self.t("新增页"))),
                )
            })
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_down))
            .on_mouse_move(cx.listener(Self::on_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_up))
            .on_mouse_down(MouseButton::Middle, cx.listener(Self::on_middle_down))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::on_right_down))
            .on_mouse_move(cx.listener(Self::on_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_up))
            .on_mouse_up(MouseButton::Middle, cx.listener(Self::on_middle_up))
            .on_scroll(cx.listener(Self::on_wheel))
    }
}

/// 叠加文字视口裁剪边距（屏幕像素）：锚点在画布外这一半距离内仍生成，容纳标签相对锚点的偏移与避让位移。
/// 与 overlay_cull_tests.rs 的 `M` 对应（测试断言所有标签都落在画布外扩 M 以内）。
const OVERLAY_CULL_MARGIN: f32 = 120.0;

/// 叠加文本：(x, y, 文本, 颜色, 字号, 是否带胶囊背景, 所属网)。
pub(crate) type OverlayLabel = (f32, f32, String, u32, f32, bool, Option<String>);

/// 返回元器件主参数标注文本（用于居中显示在器件体内部，如 `330 Ω`、`100 nF`、`MCU`）。
pub(crate) fn format_elem_value(el: &crate::model::Element, lib: &crate::model::Library) -> Option<String> {
    if crate::model::mcu_catalog::is_mcu_component(&el.component) {
        let model_name = crate::model::mcu_catalog::mcu_spec_for(&el.component)
            .map(|s| s.name)
            .unwrap_or("MCU");
        return Some(match el.firmware.as_deref() {
            Some(fw) if !fw.is_empty() => {
                let base = std::path::Path::new(fw)
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or(fw);
                format!("{model_name} · {base}")
            }
            _ => model_name.to_string(),
        });
    }
    let pkg = lib.get(&el.component);
    let get_val = |keys: &[&str]| -> Option<f64> {
        for &k in keys {
            if let Some(&v) = el.params.get(k) {
                return Some(v);
            }
            if let Some(v) = pkg.and_then(|p| p.defaults.get(k)).copied() {
                return Some(v);
            }
        }
        None
    };
    match el.component.as_str() {
        "resistor" => get_val(&["resistance_ohm", "resistance", "r"]).map(|v| format_si(v, "Ω")),
        "capacitor" => get_val(&["capacitance_f", "capacitance", "c"]).map(|v| format_si(v, "F")),
        _ => None,
    }
}

pub(crate) fn format_si(v: f64, unit: &str) -> String {
    let a = v.abs();
    let (scaled, prefix) = if a >= 1e6 {
        (v / 1e6, "M")
    } else if a >= 1e3 {
        (v / 1e3, "k")
    } else if a >= 1.0 || a == 0.0 {
        (v, "")
    } else if a >= 1e-3 {
        (v * 1e3, "m")
    } else if a >= 1e-6 {
        (v * 1e6, "µ")
    } else if a >= 1e-9 {
        (v * 1e9, "n")
    } else {
        (v * 1e12, "p")
    };
    if (scaled - scaled.round()).abs() < 1e-3 {
        format!("{:.0} {prefix}{unit}", scaled)
    } else {
        format!("{:.1} {prefix}{unit}", scaled)
    }
}

#[inline]
pub(crate) fn clamp_bar_ratio(ratio: f32) -> f32 {
    if ratio.is_finite() {
        ratio.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

#[inline]
pub(crate) fn should_render_behavior_surface(has_sample_surface: bool) -> bool {
    !has_sample_surface
}

#[inline]
pub(crate) fn uart_terminal_display_lines(devices: &crate::app::devices::DeviceState) -> &[String] {
    if !devices.uart_terminal_lines.is_empty() {
        &devices.uart_terminal_lines
    } else {
        &devices.proto_log
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_surface_takes_precedence_over_behavior_surface() {
        assert!(!should_render_behavior_surface(true));
        assert!(should_render_behavior_surface(false));
    }

    #[test]
    fn uart_terminal_prefers_uart_terminal_lines_over_proto_log() {
        let mut dev = crate::app::devices::DeviceState::default();
        dev.proto_log.push("legacy".into());
        assert_eq!(uart_terminal_display_lines(&dev), &["legacy".to_string()]);
        dev.uart_terminal_lines.push("[0.0ms] [UART0] BOOT OK".into());
        assert_eq!(
            uart_terminal_display_lines(&dev),
            &["[0.0ms] [UART0] BOOT OK".to_string()]
        );
    }

    #[test]
    fn bar_ratio_guards_non_finite_values() {
        assert_eq!(clamp_bar_ratio(f32::NAN), 0.0);
        assert_eq!(clamp_bar_ratio(f32::INFINITY), 0.0);
        assert_eq!(clamp_bar_ratio(-0.5), 0.0);
        assert_eq!(clamp_bar_ratio(1.5), 1.0);
        assert!((clamp_bar_ratio(0.42) - 0.42).abs() < 1e-6);
    }
}
