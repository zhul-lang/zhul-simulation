//! 设置面板：主题 / 语言 / 字号 / 波形 / 网格显示，集中个性化入口。

use crate::prelude::*;

impl Editor {
    pub(crate) fn settings_panel(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.settings.theme();
        let lang = self.settings.lang();
        let scale = self.settings.font_scale;
        let row = |label: String, value: String| {
            div()
                .flex()
                .items_center()
                .justify_between()
                .px_2()
                .py_1()
                .child(div().text_size(px(t::fs(t::FS_SM))).text_color(rgb(t::TEXT())) .child(label))
                .child(div().text_size(px(t::fs(t::FS_SM))).text_color(rgb(t::ACCENT())).child(value))
        };
        let mut col = div().flex().flex_col().gap_1();
        col = col
            .child(row(
                self.t("主题"),
                match lang {
                    crate::app::settings::Lang::Zh | crate::app::settings::Lang::ZhTw => theme.label_zh().to_string(),
                    _ => theme.label_en().to_string(),
                },
            ))
            .child(
                div()
                    .flex()
                    .gap_1()
                    .px_2()
                    .child(self.action_button(self.t("深色"), None, cx, |this, cx| this.set_theme(crate::theme::ThemeKind::Dark, cx)))
                    .child(self.action_button(self.t("浅色"), None, cx, |this, cx| this.set_theme(crate::theme::ThemeKind::Light, cx)))
                    .child(self.action_button(self.t("高对比"), None, cx, |this, cx| this.set_theme(crate::theme::ThemeKind::HighContrast, cx))),
            )
            .child(row(self.t("语言"), lang.label().to_string()))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    .px_2()
                    .children(crate::app::settings::Lang::ALL.iter().copied().map(|l| {
                        self.action_button(l.label(), None, cx, move |this, cx| this.set_lang(l, cx))
                    })),
            )
            .child(row(self.t("字号"), format!("{:.2}×", scale)))
            .child(
                div()
                    .flex()
                    .gap_1()
                    .px_2()
                    .child(self.action_button(self.t("小"), None, cx, |this, cx| this.set_font_scale(0.9, cx)))
                    .child(self.action_button(self.t("标准"), None, cx, |this, cx| this.set_font_scale(1.0, cx)))
                    .child(self.action_button(self.t("大"), None, cx, |this, cx| this.set_font_scale(1.15, cx))),
            )
            .child(row(
                self.t("无障碍"),
                if self.settings.reduced_motion { self.t("减少动态") } else { self.t("标准动画") },
            ))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    .px_2()
                    .child(self.action_button(
                        if self.settings.reduced_motion { self.t("减少动态效果 ✓") } else { self.t("减少动态效果") },
                        None,
                        cx,
                        |this, cx| this.toggle_reduced_motion(cx),
                    ))
                    .child(self.action_button(
                        if self.settings.focus_ring { self.t("增强焦点高亮 ✓") } else { self.t("增强焦点高亮") },
                        None,
                        cx,
                        |this, cx| this.toggle_focus_ring(cx),
                    ))
                    .child(self.action_button(
                        if self.wave_panel { self.t("波形面板 ✓") } else { self.t("波形面板") },
                        None,
                        cx,
                        |this, cx| { this.wave_panel = !this.wave_panel; cx.notify(); },
                    )),
            )
            .child(
                div()
                    .px_2()
                    .pt_2()
                    .text_size(px(t::fs(t::FS_XS)))
                    .text_color(rgb(t::TEXT3()))
                    .child(self.t("设置自动保存到用户配置目录")),
            );
        div()
            .absolute()
            .left(px(t::canvas_x() + 140.0))
            .top(px(t::CANVAS_Y + 50.0))
            .w(px(420.0))
            .rounded(px(t::R_MD))
            .bg(rgb(t::BG2()))
            .border_1()
            .border_color(rgb(t::LINE2()))
            .shadow_lg()
            .p_3()
            .when(!self.settings_open, |d| d.hidden())
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .mb_2()
                    .child(div().text_size(px(t::fs(t::FS_MD))).text_color(rgb(t::TEXT())).child(self.t("设置")))
                    .child(
                        div()
                            .text_size(px(t::fs(t::FS_XS)))
                            .text_color(rgb(t::TEXT3()))
                            .cursor(gpui_kit::CursorStyle::PointingHand)
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _ev: &MouseDownEvent, _w, cx| {
                                    this.settings_open = false;
                                    cx.notify();
                                }),
                            )
                            .child(self.t("Esc / 点击关闭")),
                    ),
            )
            .child(col)
    }
}
