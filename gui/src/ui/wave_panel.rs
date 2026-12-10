//! 仿真波形面板（探针联动）：每个探针一条电压折线，随样本索引高亮当前点。

use crate::prelude::*;

impl Editor {
    pub(crate) fn wave_panel(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let series = self.probe_series();
        let idx = self.sample_idx;
        let mut col = div().flex().flex_col().gap_1().px_3().py_2();
        for (net, values) in &series {
            let values = values.clone();
            let net_label = net.clone();
            let cur = values.get(idx).copied().unwrap_or(0.0);
            let net_click = net.clone();
            // 联动高亮：该探针网被选中 → 行背景高亮（与标签共用 net_highlighted 判定）
            let hl = self.net_highlighted(net);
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
                        div()
                            .flex_1()
                            .h(px(38.0))
                            .rounded(px(t::R_SM))
                            .bg(rgb(t::BG0()))
                            .child(
                                canvas(
                                    |_, _, _| {},
                                    move |bounds, _, window, _| {
                                        let w = f32::from(bounds.size.width);
                                        let h = f32::from(bounds.size.height);
                                        let ox = f32::from(bounds.origin.x);
                                        let oy = f32::from(bounds.origin.y);
                                        if values.len() < 2 || w < 4.0 {
                                            return;
                                        }
                                        let max = values.iter().cloned().fold(f64::MIN, f64::max).max(0.001);
                                        let min = values.iter().cloned().fold(f64::MAX, f64::min).min(0.0);
                                        let span = (max - min).max(0.001) as f32;
                                        let pts: Vec<(f32, f32)> = values
                                            .iter()
                                            .enumerate()
                                            .map(|(k, v)| {
                                                let x = ox + k as f32 / (values.len() - 1) as f32 * w;
                                                let y = oy + h - (((*v - min) as f32) / span) * (h - 8.0) - 4.0;
                                                (x, y)
                                            })
                                            .collect();
                                        let mut pb = gpui_kit::PathBuilder::stroke(px(1.5));
                                        pb.move_to(point(px(pts[0].0), px(pts[0].1)));
                                        for p in pts.iter().skip(1) {
                                            pb.line_to(point(px(p.0), px(p.1)));
                                        }
                                        if let Ok(path) = pb.build() {
                                            window.paint_path(path, rgb(t::SIGNAL()));
                                        }
                                        if let Some(p) = pts.get(idx.min(pts.len() - 1)) {
                                            let dot: Vec<(f32, f32)> = (0..=10)
                                                .map(|k| {
                                                    let a = std::f32::consts::TAU * k as f32 / 10.0;
                                                    (p.0 + 3.0 * a.cos(), p.1 + 3.0 * a.sin())
                                                })
                                                .collect();
                                            let mut pb = gpui_kit::PathBuilder::fill();
                                            pb.move_to(point(px(dot[0].0), px(dot[0].1)));
                                            for q in dot.iter().skip(1) {
                                                pb.line_to(point(px(q.0), px(q.1)));
                                            }
                                            if let Ok(path) = pb.build() {
                                                window.paint_path(path, rgb(t::ACCENT()));
                                            }
                                        }
                                    },
                                )
                                .size_full(),
                            ),
                    )
                    .child(
                        div()
                            .w(px(72.0))
                            .text_size(px(t::fs(t::FS_XS)))
                            .text_color(rgb(t::TEXT2()))
                            .child(format!("{cur:.3} V")),
                    ),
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
        div()
            .w_full()
            .h(px(if series.is_empty() { 34.0 } else { 30.0 + series.len() as f32 * 48.0 }))
            .bg(rgb(t::BG1()))
            .border_t_1()
            .border_color(rgb(t::LINE()))
            .when(!self.wave_panel, |d| d.hidden())
            .child(col)
    }
}
