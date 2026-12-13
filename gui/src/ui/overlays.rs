//! 浮层：右键上下文菜单 + 快捷键帮助面板（渲染在根视图最上层）。

use crate::prelude::*;
use crate::model::shortcuts::SHORTCUTS;

impl Editor {
    /// 右键菜单（屏幕坐标 → 绝对定位）。返回空 div 表示关闭。
    pub(crate) fn context_menu(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let pos = self.context_menu.unwrap_or((-9999.0, -9999.0));
        let has_elem = !self.selected.is_empty();
        let has_net = !self.selected_nets.is_empty();
        let mut col = div().flex().flex_col().gap_1().p_1();
        if has_elem {
            col = col
                .child(self.menu_item(self.t("旋转 90°"), "R", cx, |this, cx| {
                    this.rotate_selected(cx);
                    this.context_menu = None;
                }))
                .child(self.menu_item(self.t("复制"), "Cmd+D", cx, |this, cx| {
                    this.duplicate_selected(cx);
                    this.context_menu = None;
                }))
                .child(self.menu_item(self.t("复制 (JSON)"), "Cmd+C", cx, |this, cx| {
                    this.copy_selected_json(cx);
                    this.context_menu = None;
                }))
                .child(self.menu_item(self.t("删除元件"), "Del", cx, |this, cx| {
                    this.delete_selected(cx);
                    this.context_menu = None;
                }));
        }
        col = col.child(self.menu_item(self.t("粘贴"), "Cmd+V", cx, |this, cx| {
            this.paste_clipboard(cx);
            this.context_menu = None;
        }));
        if has_net {
            let net_now = self.selected_nets.first().cloned().unwrap_or_default();
            let has_probe = self.probes.iter().any(|p| p == &net_now);
            let label = if has_probe { self.t("移除探针") } else { self.t("添加仿真探针") };
            let net_for_probe = net_now.clone();
            col = col
                .child(self.menu_item(label, "P", cx, move |this, cx| {
                    this.toggle_probe(&net_for_probe, cx);
                    this.context_menu = None;
                }))
                .child(self.menu_item(self.t("放置网络标签（本地）"), "", cx, |this, cx| {
                    let at = this.context_menu.map(|s| this.s2w(s)).unwrap_or((0.0, 0.0));
                    this.add_net_label(crate::model::LabelKind::Local, at, cx);
                    this.context_menu = None;
                }))
                .child(self.menu_item(self.t("放置网络标签（全局）"), "", cx, |this, cx| {
                    let at = this.context_menu.map(|s| this.s2w(s)).unwrap_or((0.0, 0.0));
                    this.add_net_label(crate::model::LabelKind::Global, at, cx);
                    this.context_menu = None;
                }))
                .child(self.menu_item(self.t("切换远程标签接线"), "", cx, |this, cx| {
                    if let Some(net) = this.selected_nets.first().cloned() {
                        this.toggle_net_label_mode(&net, cx);
                    }
                    this.context_menu = None;
                }))
                .child(self.menu_item(self.t("重命名连线"), self.t("双击").as_str(), cx, |this, cx| {
                    if let Some(net) = this.selected_nets.first().cloned() {
                        this.renaming_net = Some(net.clone());
                        this.rename_buffer = net;
                        cx.notify();
                    }
                    this.context_menu = None;
                }))
                .child(self.menu_item(self.t("删除此段连线"), "Del", cx, |this, cx| {
                    this.delete_selected_segment(cx);
                    this.context_menu = None;
                }))
                .child(self.menu_item(self.t("删除整条连线"), "Shift+Del", cx, |this, cx| {
                    this.delete_selected_nets(cx);
                    this.context_menu = None;
                }));
        }
        col = col
            .child(div().h(px(1.0)).bg(rgb(t::LINE())).my_1())
            .child(
                div()
                    .px_2()
                    .py(px(2.0))
                    .text_size(px(t::fs(t::FS_XS)))
                    .text_color(rgb(t::TEXT3()))
                    .child(self.t("放置电源/地")),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .px_1()
                    .children(["VCC", "3V3", "5V", "GND"].into_iter().map(|rail| {
                        let rail_owned = rail.to_string();
                        div()
                            .flex_1()
                            .px_1()
                            .py(px(3.0))
                            .rounded(px(t::R_SM))
                            .bg(rgb(t::BG0()))
                            .border_1()
                            .border_color(rgb(t::LINE()))
                            .text_size(px(t::fs(t::FS_XS)))
                            .text_color(rgb(if rail == "GND" { t::GROUND() } else { t::POWER() }))
                            .text_center()
                            .cursor_pointer()
                            .hover(|s| s.bg(rgb(t::BG3())))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _ev: &MouseDownEvent, _w, cx| {
                                    let at = this.context_menu.map(|s| this.s2w(s)).unwrap_or((200.0, 200.0));
                                    this.place_power_symbol(&rail_owned, at, cx);
                                    this.context_menu = None;
                                }),
                            )
                            .child(rail)
                    })),
            )
            .child(div().h(px(1.0)).bg(rgb(t::LINE())).my_1())
            .child(self.menu_item(self.t("放置总线"), "", cx, |this, cx| {
                let at = this.context_menu.map(|s| this.s2w(s)).unwrap_or((0.0, 0.0));
                this.add_bus(at, cx);
                this.context_menu = None;
            }))
            .when(self.selected_bus.is_some(), |d| {
                d.child(self.menu_item(self.t("删除总线"), "Del", cx, |this, cx| {
                    this.delete_selected_bus(cx);
                    this.context_menu = None;
                }))
            })
            .child(self.menu_item(self.t("全选"), "Cmd+A", cx, |this, cx| {
                this.select_all(cx);
                this.context_menu = None;
            }))
            .child(self.menu_item(self.t("快捷键帮助"), "?", cx, |this, cx| {
                this.help_open = true;
                this.context_menu = None;
                cx.notify();
            }));
        div()
            .absolute()
            .left(px(pos.0))
            .top(px(pos.1))
            .w(px(200.0))
            .rounded(px(t::R_MD))
            .bg(rgb(t::BG2()))
            .border_1()
            .border_color(rgb(t::LINE2()))
            .shadow_lg()
            .when(!self.context_menu.is_some(), |d| d.hidden())
            .child(col)
    }

    /// 网名重命名：双击网名标签 → 标签处内联编辑框；双击线/右键 → 居中面板。
    pub(crate) fn rename_panel(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let old = self.renaming_net.clone().unwrap_or_default();
        let anchor = self.rename_anchor;
        let (left, top, w) = match anchor {
            Some((x, y)) => (t::canvas_x() + x - 8.0, t::canvas_y() + y - 6.0, 220.0),
            None => (t::canvas_x() + 160.0, t::canvas_y() + 40.0, 420.0),
        };
        div()
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(w))
            .rounded(px(t::R_MD))
            .bg(rgb(t::BG2()))
            .border_1()
            .border_color(rgb(t::LINE2()))
            .shadow_lg()
            .p_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .mb_2()
                    .child(div().text_size(px(t::fs(t::FS_SM))).text_color(rgb(t::TEXT2())).child(if anchor.is_some() {
                        self.t_fmt("重命名 {}", &[old.as_str()])
                    } else {
                        self.t_fmt("重命名连线 · 当前 {}", &[old.as_str()])
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .px_2()
                                    .py_1()
                                    .rounded(px(t::R_SM))
                                    .border_1()
                                    .border_color(rgb(t::LINE()))
                                    .cursor_pointer()
                                    .text_size(px(t::fs(t::FS_SM)))
                                    .text_color(rgb(t::TEXT2()))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _ev: &MouseDownEvent, window: &mut Window, cx| this.cancel_rename(window, cx)),
                                    )
                                    .child(self.t("取消")),
                            )
                            .child(
                                div()
                                    .px_2()
                                    .py_1()
                                    .rounded(px(t::R_SM))
                                    .bg(rgb(t::ACCENT_SOFT()))
                                    .border_1()
                                    .border_color(rgb(t::ACCENT()))
                                    .cursor_pointer()
                                    .text_size(px(t::fs(t::FS_SM)))
                                    .text_color(rgb(t::TEXT()))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _ev: &MouseDownEvent, window: &mut Window, cx| this.apply_rename(window, cx)),
                                    )
                                    .child(self.t("确定")),
                            ),
                    ),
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
                    .child(format!("{}▏", self.rename_buffer)),
            )
            .child(
                div()
                    .mt_2()
                    .text_size(px(t::fs(t::FS_XS)))
                    .text_color(rgb(t::TEXT3()))
                    .child(self.t("回车确认 · Esc 取消 · 重名会被拒绝")),
            )
    }

    /// 快捷键帮助面板（? / F1 开关）。
    pub(crate) fn help_panel(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut groups: std::collections::BTreeMap<&'static str, Vec<&'static crate::model::shortcuts::Shortcut>> =
            std::collections::BTreeMap::new();
        for s in SHORTCUTS {
            groups.entry(s.group).or_default().push(s);
        }
        let order = ["工具", "视图", "文件", "编辑", "帮助"];
        let mut column_a = div().flex().flex_col().gap_2().flex_1();
        let mut column_b = div().flex().flex_col().gap_2().flex_1();
        for (gi, g) in order.iter().enumerate() {
            let _ = gi;
            if let Some(items) = groups.get(g) {
                let block = build_block(g, items, self.settings.lang());
                if gi < 3 {
                    column_a = column_a.child(block);
                } else {
                    column_b = column_b.child(block);
                }
            }
        }
        let cols = div().flex().flex_row().gap_6().child(column_a).child(column_b);
        div()
            .absolute()
            .left(px(t::canvas_x() + 120.0))
            .top(px(t::CANVAS_Y + 60.0))
            .w(px(760.0))
            .rounded(px(t::R_LG))
            .bg(rgb(t::BG2()))
            .border_1()
            .border_color(rgb(t::LINE2()))
            .shadow_lg()
            .p_4()
            .when(!self.help_open, |d| d.hidden())
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .mb_2()
                    .child(div().text_size(px(t::fs(t::FS_MD))).text_color(rgb(t::TEXT())).child(self.t("快捷键")))
                    .child(
                        div()
                            .text_size(px(t::fs(t::FS_XS)))
                            .text_color(rgb(t::TEXT3()))
                            .cursor_pointer()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _ev: &MouseDownEvent, _w, cx| {
                                    this.help_open = false;
                                    cx.notify();
                                }),
                            )
                            .child(self.t("Esc / 点击关闭")),
                    ),
            )
            .child(cols)
    }
}

fn build_block<'a>(group: &'a str, items: &[&'a crate::model::shortcuts::Shortcut], lang: crate::app::settings::Lang) -> impl IntoElement + 'a {
    let mut block = div().flex().flex_col().gap_1();
    block = block.child(div().text_size(px(t::fs(t::FS_SM))).text_color(rgb(t::TEXT2())).child(crate::i18n::t(lang, group)));
    for s in items {
        block = block.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_4()
                .child(div().text_size(px(t::fs(t::FS_SM))).text_color(rgb(t::ACCENT())).child(crate::i18n::t(lang, s.keys)))
                .child(div().text_size(px(t::fs(t::FS_SM))).text_color(rgb(t::TEXT())).child(crate::i18n::t(lang, s.action))),
        );
    }
    block
}
