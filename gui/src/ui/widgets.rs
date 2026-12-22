//! 共用小部件：工具按钮 / 操作按钮 / 图标 / KV 行 / 数值步进器。

use crate::app::types::{Menu, Tool};
use crate::prelude::*;

impl Editor {
    pub(crate) fn menu_button(&self, label: impl Into<String>, menu: Menu, cx: &mut Context<Self>) -> impl IntoElement {
        let active = self.ui.menu == Some(menu);
        let label: String = label.into();
        div()
            .px_2()
            .py_1()
            .rounded(px(t::R_SM))
            .text_size(px(t::fs(t::FS_BASE)))
            .text_color(rgb(if active { t::TEXT() } else { t::TEXT2() }))
            .bg(rgb(if active { t::BG3() } else { t::BG1() }))
            .cursor_pointer()
            .hover(|s| s.bg(rgb(t::BG3())).text_color(rgb(t::TEXT())))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _ev: &MouseDownEvent, _w, cx| {
                    this.ui.menu = if this.ui.menu == Some(menu) { None } else { Some(menu) };
                    cx.notify();
                }),
            )
            .child(label)
    }

    pub(crate) fn menu_item(&mut self, label: impl Into<String>, hint: impl Into<String>, cx: &mut Context<Self>, action: impl Fn(&mut Self, &mut Context<Self>) + 'static) -> impl IntoElement {
        let label: String = label.into();
        let hint: String = hint.into();
        div()
            .id(ElementId::Name(SharedString::from(format!("menuitem-{label}"))))
            .role(Role::Button)
            .aria_label(label.clone())
            .flex()
            .items_center()
            .justify_between()
            .px_2()
            .py_1()
            .rounded(px(t::R_SM))
            .cursor_pointer()
            .hover(|s| s.bg(rgb(t::BG3())))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _ev: &MouseDownEvent, _w, cx| {
                    this.ui.menu = None;
                    action(this, cx);
                }),
            )
            .child(div().text_size(px(t::fs(t::FS_BASE))).text_color(rgb(t::TEXT())).child(label))
            .child(div().text_size(px(t::fs(t::FS_XS))).text_color(rgb(t::TEXT3())).child(hint))
    }

    #[allow(dead_code)]
    pub(crate) fn tool_button(
        &self,
        label: impl Into<String>,
        icon: gpui_kit::assets::IconName,
        tool: Tool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let active = self.tool == tool;
        let label: String = label.into();
        div()
            .id(ElementId::Name(SharedString::from(format!("tool-{label}"))))
            .role(Role::Button)
            .aria_label(label.clone())
            .px(px(7.0))
            .h(px(26.0))
            .flex_shrink_0()
            .whitespace_nowrap()
            .rounded(px(t::R_SM))
            .flex()
            .items_center()
            .gap_1()
            .text_size(px(t::fs(t::FS_BASE)))
            .text_color(rgb(if active { t::TEXT() } else { t::TEXT2() }))
            .bg(rgb(if active { t::ACCENT_SOFT() } else { t::BG1() }))
            .border_1()
            .border_color(rgb(if active { t::ACCENT() } else { t::LINE() }))
            .cursor_pointer()
            .hover(|s| s.bg(rgb(t::BG3())))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _ev: &MouseDownEvent, _w, cx| {
                    this.tool = tool;
                    this.ui.menu = None;
                    cx.notify();
                }),
            )
            .child(self.icon(icon, 14.0))
            .child(label)
    }

    pub(crate) fn action_button(
        &self,
        label: impl Into<String>,
        icon: Option<gpui_kit::assets::IconName>,
        cx: &mut Context<Self>,
        action: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> impl IntoElement {
        let label: String = label.into();
        let mut btn = div()
            .id(ElementId::Name(SharedString::from(format!("action-{label}"))))
            .role(Role::Button)
            .aria_label(label.clone())
            .px(px(7.0))
            .h(px(26.0))
            .flex_shrink_0()
            .whitespace_nowrap()
            .rounded(px(t::R_SM))
            .flex()
            .items_center()
            .gap_1()
            .text_size(px(t::fs(t::FS_BASE)))
            .text_color(rgb(t::TEXT2()))
            .bg(rgb(t::BG1()))
            .border_1()
            .border_color(rgb(t::LINE()))
            .cursor_pointer()
            .hover(|s| s.bg(rgb(t::BG3())).text_color(rgb(t::TEXT())))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _ev: &MouseDownEvent, _w, cx| {
                    this.ui.menu = None;
                    action(this, cx)
                }),
            );
        if let Some(i) = icon {
            btn = btn.child(self.icon(i, 14.0));
        }
        btn.child(label)
    }

    pub(crate) fn icon(&self, icon: gpui_kit::assets::IconName, size: f32) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .justify_center()
            .text_color(rgb(t::TEXT2()))
            .child(gpui_kit::component::Icon::new(icon).size(px(size)))
    }

    pub(crate) fn kv(&self, k: &str, v: &str) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .justify_between()
            .child(div().text_size(px(t::fs(t::FS_SM))).text_color(rgb(t::TEXT3())).child(k.to_string()))
            .child(div().text_size(px(t::fs(t::FS_SM))).text_color(rgb(t::TEXT())).child(v.to_string()))
    }

    pub(crate) fn stepper(
        &self,
        label: &str,
        value: String,
        cx: &mut Context<Self>,
        on_delta: impl Fn(&mut Self, f32) + 'static,
    ) -> impl IntoElement {
        let f = std::rc::Rc::new(on_delta);
        let f_minus = f.clone();
        let minus = self
            .action_button("−", None, cx, move |this, cx| {
                f_minus(this, -1.0);
                cx.notify();
            })
            .into_any_element();
        let plus = self
            .action_button("+", None, cx, move |this, cx| {
                f(this, 1.0);
                cx.notify();
            })
            .into_any_element();
        div()
            .w_full()
            .min_w_0()
            .flex()
            .items_center()
            .justify_between()
            .gap_1()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .text_size(px(t::fs(t::FS_SM)))
                    .text_color(rgb(t::TEXT3()))
                    .child(label.to_string()),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(minus)
                    .child(
                        div()
                            .w(px(42.0))
                            .text_center()
                            .text_size(px(t::fs(t::FS_SM)))
                            .text_color(rgb(t::TEXT()))
                            .child(value),
                    )
                    .child(plus),
            )
    }

    /// 支持直接点击键盘输入数值的步进器（保留 `−` / `+` 微调，同时点中间输入框直接键入，Enter 提交、Esc 取消）。
    pub(crate) fn editable_stepper(
        &self,
        label: &str,
        value: String,
        field: crate::app::editor::EditField,
        cx: &mut Context<Self>,
        on_delta: impl Fn(&mut Self, f32) + 'static,
    ) -> impl IntoElement {
        let f = std::rc::Rc::new(on_delta);
        let f_minus = f.clone();
        let is_editing = self.editing_field.as_ref() == Some(&field);
        let display_txt = if is_editing {
            self.edit_display()
        } else {
            value.clone()
        };
        let minus = self
            .action_button("−", None, cx, move |this, cx| {
                this.commit_field_edit(cx);
                f_minus(this, -1.0);
                cx.notify();
            })
            .into_any_element();
        let plus = self
            .action_button("+", None, cx, move |this, cx| {
                this.commit_field_edit(cx);
                f(this, 1.0);
                cx.notify();
            })
            .into_any_element();
        div()
            .flex()
            .items_center()
            .justify_between()
            .child(div().text_size(px(t::fs(t::FS_SM))).text_color(rgb(t::TEXT3())).child(label.to_string()))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(minus)
                    .child(
                        div()
                            .w(px(64.0))
                            .h(px(24.0))
                            .px_1()
                            .flex()
                            .items_center()
                            .rounded(px(t::R_SM))
                            .bg(rgb(t::BG0()))
                            .border_1()
                            .border_color(rgb(if is_editing { t::ACCENT() } else { t::LINE() }))
                            .text_size(px(t::fs(t::FS_SM)))
                            .text_color(rgb(if is_editing { t::ACCENT() } else { t::TEXT() }))
                            .cursor(gpui_kit::CursorStyle::IBeam)
                            .hover(|s| s.border_color(rgb(t::ACCENT())))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _ev: &MouseDownEvent, window, cx| {
                                    cx.stop_propagation();
                                    this.begin_field_edit(field.clone(), value.clone(), window, cx);
                                }),
                            )
                            .child(display_txt),
                    )
                    .child(plus),
            )
    }
}
