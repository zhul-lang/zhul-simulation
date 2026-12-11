//! 查找面板（Cmd+F）：输入过滤位号/元件/网名，回车跳转，Esc 关闭。

use crate::prelude::*;

impl Editor {
    pub(crate) fn find_panel(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let matches = self.find_matches();
        let mut list = div().flex().flex_col().gap_1();
        for (i, m) in matches.iter().enumerate().take(8) {
            let kind = m.kind.clone();
            let label = m.label.clone();
            list = list.child(
                div()
                    .px_2()
                    .py_1()
                    .rounded(px(t::R_SM))
                    .flex()
                    .items_center()
                    .justify_between()
                    .cursor(gpui_kit::CursorStyle::PointingHand)
                    .hover(|s| s.bg(rgb(t::BG3())))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev: &MouseDownEvent, _w, cx| {
                            this.goto_match(kind.clone(), cx);
                            cx.notify();
                        }),
                    )
                    .child(div().text_size(px(t::fs(t::FS_SM))).text_color(rgb(t::TEXT())).child(label))
                    .child(div().text_size(px(t::fs(t::FS_XS))).text_color(rgb(t::TEXT3())).child(format!("{}", i + 1))),
            );
        }
        div()
            .absolute()
            .left(px(t::canvas_x() + 120.0))
            .top(px(t::CANVAS_Y + 40.0))
            .w(px(480.0))
            .rounded(px(t::R_MD))
            .bg(rgb(t::BG2()))
            .border_1()
            .border_color(rgb(t::LINE2()))
            .shadow_lg()
            .p_3()
            .when(!self.find_open, |d| d.hidden())
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .mb_2()
                    .child(div().text_size(px(t::fs(t::FS_SM))).text_color(rgb(t::TEXT2())).child(self.t("查找位号 / 网名")))
                    .child(div().text_size(px(t::fs(t::FS_XS))).text_color(rgb(t::TEXT3())).child(self.t("Enter 跳转 · Esc 关闭"))),
            )
            .child(
                div()
                    .px_2()
                    .py_1()
                    .rounded(px(t::R_SM))
                    .bg(rgb(t::BG0()))
                    .border_1()
                    .border_color(rgb(t::LINE()))
                    .text_size(px(t::fs(t::FS_MD)))
                    .text_color(rgb(t::TEXT()))
                    .child(format!("{}▏", self.find_buffer)),
            )
            .child(div().mt_2().child(list))
    }
}
