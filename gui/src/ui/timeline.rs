//! 仿真联动时间轴（播放/步进/样本跳转）。

use crate::prelude::*;

impl Editor {
    pub(crate) fn timeline(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let n = self.trace.samples.len();
        let idx = self.sample_idx.min(n.saturating_sub(1));
        let t_now = self.trace.samples.get(idx).map(|s| s.t_us).unwrap_or(0);
        let t_max = self.trace.samples.last().map(|s| s.t_us).unwrap_or(0);
        // 窗口始终以用户选中的仿真时长为下限，不被指令截断或稀疏事件压成几十 µs
        let t_window = (self.sim_duration_ms.max(1) * 1000).max(t_max);
        let playing = self.playing;
        // 采样点分段（事件驱动：每段一个样本）
        let mut segs = div().flex().items_center().gap_1().h(px(18.0)).flex_1().px_2();
        for k in 0..n.max(1) {
            let active = k == idx;
            let has = k < n;
            segs = segs.child(
                div()
                    .flex_1()
                    .h(px(if active { 10.0 } else { 6.0 }))
                    .rounded(px(2.0))
                    .bg(rgb(if !has {
                        t::BG1()
                    } else if active {
                        t::ACCENT()
                    } else {
                        t::LINE2()
                    }))
                    .cursor_pointer()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev: &MouseDownEvent, _w, cx| {
                            this.sample_idx = k;
                            this.playing = false;
                            this.status = this.t_fmt("时间轴跳到样本 {}", &[&(k + 1).to_string()]);
                            cx.emit(EditorEvent::TraceSample(k));
                            cx.notify();
                        }),
                    ),
            );
        }
        let mut row = div()
            .h(px(46.0))
            .w_full()
            .px_3()
            .flex()
            .items_center()
            .gap_2()
            .bg(rgb(t::BG1()))
            .border_t_1()
            .border_color(rgb(t::LINE()))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(self.action_button(self.t(if playing { "暂停" } else { "播放" }), Some(if playing { gpui_kit::assets::IconName::Pause } else { gpui_kit::assets::IconName::Play }), cx, |this, cx| {
                        this.toggle_play(cx);
                    }))
                    .child(self.action_button(self.t("上一步"), Some(gpui_kit::assets::IconName::ChevronLeft), cx, |this, cx| {
                        this.sample_idx = this.sample_idx.saturating_sub(1);
                        this.playing = false;
                        cx.notify();
                    }))
                    .child(self.action_button(self.t("下一步"), Some(gpui_kit::assets::IconName::ChevronRight), cx, |this, cx| {
                        if this.sample_idx + 1 < this.trace.samples.len() {
                            this.sample_idx += 1;
                        }
                        this.playing = false;
                        cx.notify();
                    })),
            )
            .child(segs)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .text_size(px(t::fs(t::FS_SM)))
                    .text_color(rgb(t::TEXT2()))
                    .child(format!("t = {}", fmt_sim_time(t_now)))
                    .child(div().text_size(px(t::fs(t::FS_XS))).text_color(rgb(t::TEXT3())).child(format!("{} {}/{}", self.t("样本"), idx + 1, n)))
                    .child(div().text_size(px(t::fs(t::FS_XS))).text_color(rgb(t::TEXT3())).child(format!("{} {}", self.t("步长"), fmt_sim_time(self.sim_step_us))))
                    .child(div().text_size(px(t::fs(t::FS_XS))).text_color(rgb(t::TEXT3())).child(format!("{} {}", self.t("窗口"), fmt_sim_time(t_window)))),
            );
        if n == 0 {
            row = row.child(
                div()
                    .text_size(px(t::fs(t::FS_XS)))
                    .text_color(rgb(t::WARN()))
                    .child(self.t("无 circuit-trace（zs test --circuit-trace）")),
            );
        }
        row
    }
}

fn fmt_sim_time(us: u64) -> String {
    if us >= 1_000_000 {
        format!("{:.2} s", us as f64 / 1_000_000.0)
    } else if us >= 1_000 {
        format!("{:.1} ms", us as f64 / 1_000.0)
    } else {
        format!("{us} µs")
    }
}
