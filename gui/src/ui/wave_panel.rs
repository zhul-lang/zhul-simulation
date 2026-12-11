//! 仿真波形面板（探针联动）。
//!
//! * 数字网（固件仿真产出了真实电平跳变：I²C SCL/SDA 位级时序、GPIO）→ 逻辑分析仪式波形，
//!   横轴是**真实时间**，不受仿真步长限制；同一像素列内有多次跳变时画满高竖条（总线忙）。
//! * 其余网 → 按采样快照画电压折线。
//! * 滚轮：以鼠标位置为中心缩放时间轴；Shift+滚轮 / 横向滚动：平移。

use crate::prelude::*;

/// 把纳秒格式化成人类可读时间（ns / µs / ms / s）。
pub(crate) fn fmt_time_ns(ns: f64) -> String {
    let a = ns.abs();
    if a < 1_000.0 {
        format!("{ns:.0} ns")
    } else if a < 1_000_000.0 {
        format!("{:.2} µs", ns / 1_000.0)
    } else if a < 1_000_000_000.0 {
        format!("{:.3} ms", ns / 1_000_000.0)
    } else {
        format!("{:.3} s", ns / 1_000_000_000.0)
    }
}

/// 按鼠标锚点缩放 / 平移时间视窗（纯函数，便于单测）。
///
/// * `view`：(起点 ns, 跨度 ns)；`end`：仿真窗口总长 ns；
/// * `anchor_frac`：鼠标在画布内的水平比例 [0, 1]；`zoom`：>1 放大、<1 缩小；`pan_frac`：按跨度比例平移。
pub(crate) fn zoom_view(view: (f64, f64), end: f64, anchor_frac: f64, zoom: f64, pan_frac: f64) -> (f64, f64) {
    let end = end.max(1.0);
    let (v0, span) = view;
    let f = anchor_frac.clamp(0.0, 1.0);
    let anchor = v0 + f * span;
    let new_span = (span / zoom.max(1e-6)).clamp(50.0_f64.min(end), end);
    let mut new_v0 = anchor - f * new_span + pan_frac * new_span;
    new_v0 = new_v0.clamp(0.0, (end - new_span).max(0.0));
    (new_v0, new_span)
}

impl Editor {
    /// 波形时间轴总长（ns）。
    pub(crate) fn wave_end_ns(&self) -> f64 {
        let last = self.trace.samples.last().map(|s| s.t_us * 1000).unwrap_or(0);
        self.trace.end_ns.max(last).max(1) as f64
    }

    /// 当前时间视窗 (起点 ns, 跨度 ns)。
    pub(crate) fn wave_view_now(&self) -> (f64, f64) {
        let end = self.wave_end_ns();
        self.wave_view.unwrap_or((0.0, end))
    }

    fn on_wave_scroll(&mut self, ev: &ScrollEvent, _w: &mut Window, cx: &mut Context<Self>) {
        let (dx, dy) = match ev.delta {
            ScrollDelta::Pixels(p) => (f32::from(p.x), f32::from(p.y)),
            ScrollDelta::Lines(p) => (p.x * 24.0, p.y * 24.0),
        };
        let (ox, w) = self.wave_bounds.get();
        let end = self.wave_end_ns();
        let view = self.wave_view_now();
        let frac = ((f32::from(ev.position.x) - ox) / w.max(1.0)) as f64;
        let next = if ev.modifiers.shift || dx.abs() > dy.abs() {
            let d = if dx.abs() > dy.abs() { dx } else { dy };
            zoom_view(view, end, 0.5, 1.0, -(d as f64) / w.max(1.0) as f64)
        } else {
            zoom_view(view, end, frac, ((dy as f64) * 0.004).exp(), 0.0)
        };
        self.wave_view = if (next.1 - end).abs() < 1.0 && next.0 <= 0.5 { None } else { Some(next) };
        cx.notify();
    }

    fn wave_btn(&self, id: &str, label: String, cx: &mut Context<Self>, act: impl Fn(&mut Self) + 'static) -> impl IntoElement {
        div()
            .id(ElementId::Name(SharedString::from(format!("wave-btn-{id}"))))
            .role(Role::Button)
            .aria_label(label.clone())
            .px_2()
            .h(px(20.0))
            .rounded(px(t::R_SM))
            .flex()
            .items_center()
            .text_size(px(t::fs(t::FS_XS)))
            .text_color(rgb(t::TEXT2()))
            .bg(rgb(t::BG2()))
            .border_1()
            .border_color(rgb(t::LINE()))
            .cursor_pointer()
            .hover(|s| s.bg(rgb(t::BG3())).text_color(rgb(t::TEXT())))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _ev: &MouseDownEvent, _w, cx| {
                    act(this);
                    cx.notify();
                }),
            )
            .child(label)
    }

    pub(crate) fn wave_panel(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let series = self.probe_series();
        let idx = self.sample_idx;
        let end = self.wave_end_ns();
        let (v0, span) = self.wave_view_now();
        let cursor_ns = self.trace.samples.get(idx).map(|s| (s.t_us * 1000) as f64);
        let sample_ts: Vec<f64> = self.trace.samples.iter().map(|s| (s.t_us * 1000) as f64).collect();
        let io_v = self.scene.io_v.unwrap_or(3.3);
        let lang = self.settings.lang();
        let mut col = div().flex().flex_col().gap_1().px_3().py_1();

        if !series.is_empty() {
            let range = format!("{} ~ {}", fmt_time_ns(v0), fmt_time_ns(v0 + span));
            let hint = self.t("滚轮缩放 · Shift+滚轮平移");
            col = col.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .h(px(22.0))
                    .child(div().w(px(96.0)).text_size(px(t::fs(t::FS_XS))).text_color(rgb(t::TEXT2())).child(self.t("时间轴")))
                    .child(div().flex_1().text_size(px(t::fs(t::FS_XS))).text_color(rgb(t::TEXT2())).child(range))
                    .child(div().text_size(px(t::fs(t::FS_XS))).text_color(rgb(t::TEXT3())).child(hint))
                    .child(self.wave_btn("in", self.t("放大"), cx, move |ed| {
                        let v = ed.wave_view_now();
                        ed.wave_view = Some(zoom_view(v, end, 0.5, 4.0, 0.0));
                    }))
                    .child(self.wave_btn("out", self.t("缩小"), cx, move |ed| {
                        let v = ed.wave_view_now();
                        let n = zoom_view(v, end, 0.5, 0.25, 0.0);
                        ed.wave_view = if (n.1 - end).abs() < 1.0 { None } else { Some(n) };
                    }))
                    .child(self.wave_btn("fit", self.t("适合"), cx, |ed| ed.wave_view = None))
                    .child(self.wave_btn("close", "×".into(), cx, |ed| {
                        ed.wave_panel = false;
                        ed.save_layout_settings();
                    })),
            );
        }

        let bounds_cell = self.wave_bounds.clone();
        for (net, values) in &series {
            let digital = self.trace.digital.get(net).cloned();
            let analog = if digital.is_none() { self.trace.analog.get(net).cloned().filter(|a| !a.is_empty()) } else { None };
            let values = values.clone();
            let sample_ts = sample_ts.clone();
            let net_label = net.clone();
            let cur_txt = match (&digital, cursor_ns) {
                (Some(e), Some(t)) => {
                    let hi = crate::model::trace::level_at(e, t as u64);
                    let lv = crate::i18n::level_label(lang, if hi { "high" } else { "low" });
                    format!("{:.3} V {lv}", if hi { io_v } else { 0.0 })
                }
                (None, Some(t)) if analog.is_some() => {
                    let a = analog.as_ref().unwrap();
                    let i = a.partition_point(|p| (p.0 as f64) <= t);
                    format!("{:.3} V", if i == 0 { a[0].1 } else { a[i - 1].1 })
                }
                _ => format!("{:.3} V", values.get(idx).copied().unwrap_or(0.0)),
            };
            let net_click = net.clone();
            let hl = self.net_highlighted(net);
            let bounds_cell = bounds_cell.clone();
            col = col.child(
                div()
                    .when(hl, |d| d.bg(rgb(t::BG3())).rounded(px(t::R_SM)))
                    .id(ElementId::Name(SharedString::from(format!("wave-{net}"))))
                    .role(Role::Button)
                    .aria_label(format!("{} {}", self.t("探针"), net))
                    .h(px(46.0))
                    .cursor(gpui_kit::CursorStyle::PointingHand)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev: &MouseDownEvent, _w, cx| {
                            this.select_net(&net_click, cx);
                        }),
                    )
                    .w_full()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .w(px(96.0))
                            .text_size(px(t::fs(t::FS_XS)))
                            .text_color(rgb(t::SIGNAL()))
                            .child(format!("● {net_label}")),
                    )
                    .child(
                        div().flex_1().h(px(38.0)).rounded(px(t::R_SM)).bg(rgb(t::BG0())).child(
                            canvas(
                                |_, _, _| {},
                                move |bounds, _, window, _| {
                                    let w = f32::from(bounds.size.width);
                                    let h = f32::from(bounds.size.height);
                                    let ox = f32::from(bounds.origin.x);
                                    let oy = f32::from(bounds.origin.y);
                                    bounds_cell.set((ox, w));
                                    if w < 4.0 || span <= 0.0 {
                                        return;
                                    }
                                    let xf = |t: f64| ox + (((t - v0) / span) as f32) * w;
                                    let (yh, yl) = (oy + 5.0, oy + h - 5.0);
                                    let mut pb = gpui_kit::PathBuilder::stroke(px(1.5));
                                    if let Some(edges) = &digital {
                                        let y = |hi: bool| if hi { yh } else { yl };
                                        let t_end = (v0 + span).min(end);
                                        let mut level = crate::model::trace::level_at(edges, v0.max(0.0) as u64);
                                        pb.move_to(point(px(ox), px(y(level))));
                                        let start = edges.partition_point(|e| (e.0 as f64) <= v0);
                                        let mut last_col = i32::MIN;
                                        let mut col_full = false;
                                        let mut col_x = ox;
                                        for &(te, hi) in &edges[start..] {
                                            let tf = te as f64;
                                            if tf > t_end {
                                                break;
                                            }
                                            if hi == level {
                                                continue;
                                            }
                                            let xe = xf(tf);
                                            let c = xe.floor() as i32;
                                            if c == last_col {
                                                if !col_full {
                                                    pb.line_to(point(px(col_x), px(yh)));
                                                    pb.line_to(point(px(col_x), px(yl)));
                                                    col_full = true;
                                                }
                                                level = hi;
                                                continue;
                                            }
                                            if col_full {
                                                pb.line_to(point(px(col_x), px(y(level))));
                                            }
                                            pb.line_to(point(px(xe), px(y(level))));
                                            pb.line_to(point(px(xe), px(y(hi))));
                                            level = hi;
                                            last_col = c;
                                            col_x = xe;
                                            col_full = false;
                                        }
                                        if col_full {
                                            pb.line_to(point(px(col_x), px(y(level))));
                                        }
                                        pb.line_to(point(px(xf(t_end).min(ox + w)), px(y(level))));
                                    } else {
                                        // 模拟网：事件级时间线优先，否则用采样快照；一律按阶梯（采样保持）画，
                                        // 线性连点会把两次采样之间的跳变伪装成斜坡
                                        let pts: Vec<(f64, f64)> = match &analog {
                                            Some(a) => a.iter().map(|p| (p.0 as f64, p.1)).collect(),
                                            None => sample_ts.iter().copied().zip(values.iter().copied()).collect(),
                                        };
                                        if pts.is_empty() {
                                            return;
                                        }
                                        let max = pts.iter().map(|p| p.1).fold(f64::MIN, f64::max).max(io_v.max(0.001));
                                        let min = pts.iter().map(|p| p.1).fold(f64::MAX, f64::min).min(0.0);
                                        let vspan = (max - min).max(0.001) as f32;
                                        let yv = |v: f64| oy + h - (((v - min) as f32) / vspan) * (h - 10.0) - 5.0;
                                        let t_end = (v0 + span).min(end);
                                        let start = pts.partition_point(|p| p.0 <= v0).saturating_sub(1);
                                        let mut cur = pts[start].1;
                                        pb.move_to(point(px(ox), px(yv(cur))));
                                        for &(t, v) in &pts[start + 1..] {
                                            if t > t_end {
                                                break;
                                            }
                                            let x = xf(t).clamp(ox, ox + w);
                                            pb.line_to(point(px(x), px(yv(cur))));
                                            pb.line_to(point(px(x), px(yv(v))));
                                            cur = v;
                                        }
                                        pb.line_to(point(px(xf(t_end).min(ox + w)), px(yv(cur))));
                                    }
                                    if let Ok(path) = pb.build() {
                                        window.paint_path(path, rgb(t::SIGNAL()));
                                    }
                                    // 当前回放时刻游标
                                    if let Some(tc) = cursor_ns {
                                        let x = xf(tc);
                                        if x >= ox && x <= ox + w {
                                            let mut pb = gpui_kit::PathBuilder::stroke(px(1.0));
                                            pb.move_to(point(px(x), px(oy + 1.0)));
                                            pb.line_to(point(px(x), px(oy + h - 1.0)));
                                            if let Ok(path) = pb.build() {
                                                window.paint_path(path, rgb(t::ACCENT()));
                                            }
                                        }
                                    }
                                },
                            )
                            .size_full(),
                        ),
                    )
                    .child(div().w(px(84.0)).text_size(px(t::fs(t::FS_XS))).text_color(rgb(t::TEXT2())).child(cur_txt)),
            );
        }
        if series.is_empty() {
            col = col.child(
                div()
                    .text_size(px(t::fs(t::FS_XS)))
                    .text_color(rgb(t::TEXT3()))
                    .child(self.t("右键网络 → 添加探针，波形显示在这里")),
            );
        }
        let auto_h = if series.is_empty() { 34.0 } else { 34.0 + series.len() as f32 * 48.0 };
        let panel_h = if self.wave_h > 0.0 { self.wave_h } else { auto_h };
        div()
            .id("wave-panel")
            .w_full()
            .h(px(panel_h))
            .overflow_y_scroll()
            .bg(rgb(t::BG1()))
            .border_t_1()
            .border_color(rgb(t::LINE()))
            .when(!self.wave_panel, |d| d.hidden())
            .on_scroll(cx.listener(Self::on_wave_scroll))
            .child(col)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_keeps_anchor_and_stays_in_bounds() {
        let end = 50_000_000.0; // 50 ms
        let v = zoom_view((0.0, end), end, 0.5, 10.0, 0.0);
        assert!((v.1 - 5_000_000.0).abs() < 1.0);
        assert!((v.0 + v.1 * 0.5 - 25_000_000.0).abs() < 1.0, "以鼠标点为锚：{v:?}");
        let v = zoom_view((0.0, end), end, 0.0, 1e9, 0.0);
        assert!((v.1 - 50.0).abs() < 1e-6 && v.0 == 0.0, "最小跨度 50 ns：{v:?}");
        let v = zoom_view((49_000_000.0, 1_000_000.0), end, 0.5, 1.0, 5.0);
        assert!((v.0 + v.1 - end).abs() < 1.0, "平移不越过末尾：{v:?}");
        let v = zoom_view((10.0, 100.0), end, 0.5, 1e-9, 0.0);
        assert_eq!(v, (0.0, end), "缩小不超过整窗");
    }

    #[test]
    fn time_format_units() {
        assert_eq!(fmt_time_ns(833.0), "833 ns");
        assert_eq!(fmt_time_ns(2_500.0), "2.50 µs");
        assert_eq!(fmt_time_ns(32_968_000.0), "32.968 ms");
        assert_eq!(fmt_time_ns(5e9), "5.000 s");
    }
}
