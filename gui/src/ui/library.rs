//! 左侧器件库（搜索 + 组件包列表 + 放置）。

use crate::prelude::*;

impl Editor {
    pub(crate) fn library(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let query = self.ui.search.read(cx).value().to_string().to_lowercase();
        let items: Vec<(String, String, String)> = self
            .lib
            .packages
            .iter()
            .filter(|p| query.is_empty() || p.name.to_lowercase().contains(&query) || p.id.to_lowercase().contains(&query))
            .map(|p| (p.dir.clone(), p.name.clone(), p.id.clone()))
            .collect();
        let mut list = div().flex().flex_col().gap_1();
        for (dir, name, id) in items {
            let d = dir.clone();
            list = list.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_2()
                    .py_1()
                    .rounded(px(t::R_SM))
                    .hover(|s| s.bg(rgb(t::BG3())))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener({
                            let d = d.clone();
                            move |this, _ev: &MouseDownEvent, _w, cx| {
                                this.lib_drag = Some(d.clone());
                                this.status = this.t_fmt("拖到画布放置 {}", &[&d]);
                                cx.notify();
                            }
                        }),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(self.icon(gpui_kit::assets::IconName::Cpu, 16.0))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .child(div().text_size(px(t::fs(t::FS_BASE))).text_color(rgb(t::TEXT())).child(name.clone()))
                                    .child(div().text_size(px(t::fs(t::FS_XS))).text_color(rgb(t::TEXT3())).child(id)),
                            ),
                    )
                    .child(
                        div()
                            .id(ElementId::Name(SharedString::from(format!("place-{name}"))))
                            .role(Role::Button)
                            .aria_label(format!("{} {}", self.t("放置"), name))
                            .px_1()
                            .rounded(px(t::R_SM))
                            .text_color(rgb(t::TEXT3()))
                            .cursor_pointer()
                            .hover(|s| s.text_color(rgb(t::ACCENT())).bg(rgb(t::ACCENT_SOFT())))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _ev: &MouseDownEvent, _w, cx| {
                                    // 优先放在光标处（画布内），否则放在可视画布中心
                                    let at = this.hover.unwrap_or_else(|| {
                                        this.s2w((
                                            Self::content_x() + t::CANVAS_W * 0.5,
                                            Self::content_y() + t::CANVAS_H * 0.5,
                                        ))
                                    });
                                    this.add_package(&d, at, cx);
                                    this.tool = crate::app::types::Tool::Select;
                                    cx.notify();
                                }),
                            )
                            .child("+"),
                    ),
            );
        }
        div()
            .w(px(t::LEFT_W))
            .h_full()
            .flex()
            .flex_col()
            .bg(rgb(t::BG1()))
            .border_r_1()
            .border_color(rgb(t::LINE()))
            .child(
                div()
                    .px_3()
                    .h(px(30.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .border_b_1()
                    .border_color(rgb(t::LINE()))
                    .child(div().text_size(px(t::fs(t::FS_SM))).text_color(rgb(t::TEXT2())).child(self.t("器件库")))
                    .child(div().text_size(px(t::fs(t::FS_XS))).text_color(rgb(t::TEXT3())).child(format!("{}", self.lib.packages.len()))),
            )
            .child(
                div().px_2().py_2().child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .px_2()
                        .h(px(26.0))
                        .rounded(px(t::R_SM))
                        .bg(rgb(t::BG0()))
                        .border_1()
                        .border_color(rgb(t::LINE()))
                        .child(self.icon(gpui_kit::assets::IconName::Search, 13.0))
                        .child(div().flex_1().child(gpui_kit::base::input::Input::new(&self.ui.search))),
                ),
            )
            .child(div().flex_1().px_2().overflow_hidden().child(list))
            .child(
                div()
                    .px_3()
                    .py_2()
                    .text_size(px(t::fs(t::FS_XS)))
                    .text_color(rgb(t::TEXT3()))
                    .border_t_1()
                    .border_color(rgb(t::LINE()))
                    .child(self.t("点 + 放置 · 拖拽元件 · 滚轮缩放")),
            )
    }


}
