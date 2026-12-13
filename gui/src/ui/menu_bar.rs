//! 菜单栏 + 下拉菜单。

use crate::app::types::Menu;
use crate::prelude::*;

impl Editor {
    pub(crate) fn menu_dropdown(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let menu = self.ui.menu.unwrap_or(Menu::File);
        let lang = self.settings.lang();
        let t = move |zh: &'static str| crate::i18n::t(lang, zh);
        let mut col = div().flex().flex_col().gap_1().p_1();
        match menu {
            Menu::File => {
                col = col
                    .child(self.menu_item(t("保存"), "Cmd+S", cx, |this, cx| this.save(cx)))
                    .child(self.menu_item(t("导入 KiCad…"), "", cx, |this, cx| this.pick_and_import_kicad(cx)))
                    .child(self.menu_item(t("导入立创EDA…"), "", cx, |this, cx| this.pick_and_import_easyeda(cx)))
                    .child(self.menu_item(t("导入元器件包…"), "", cx, |this, cx| this.pick_and_import_component_package(cx)))
                    .child(self.menu_item(t("重新加载器件库"), "", cx, |this, cx| this.reload_component_library(cx)))
                    .child(self.menu_item(t("导出网表"), "znet/1", cx, |this, cx| this.export(cx)))
                    .child(self.menu_item(t("适合窗口"), "F", cx, |this, cx| this.fit_view(cx)))
                    .child(self.menu_item(t("恢复自动保存"), "", cx, |this, cx| this.restore_autosave(cx)))
                    .child(self.menu_item(t("导出 SVG"), "", cx, |this, cx| this.export_svg(cx)))
                    .child(self.menu_item(t("导出 PDF"), "", cx, |this, cx| this.export_pdf(cx)))
                    .child(self.menu_item(t("导出 KiCad"), "", cx, |this, cx| this.export_kicad(cx)))
                    .child(self.menu_item(t("导出立创EDA"), "", cx, |this, cx| this.export_easyeda(cx)))
                    .child(self.menu_item(t("导出 SPICE"), "", cx, |this, cx| this.export_spice(cx)))
                    .child(self.menu_item(t("导出 BOM"), "", cx, |this, cx| this.export_bom(cx)))
                    .child(self.menu_item(t("导出波形 HTML"), "ECharts", cx, |this, cx| this.export_waves_html(cx)))
                    .when(!self.sheet_stack.is_empty(), |d| {
                        d.child(self.menu_item(t("返回上级图纸"), "Esc×2", cx, |this, cx| this.back_to_parent(cx)))
                    })
                    .child(self.menu_item(t("重新加载场景"), "", cx, |this, cx| {
                        this.status = this.t("重新加载：P2 接文件对话框");
                        cx.notify();
                    }));
            }
            Menu::Edit => {
                col = col
                    .child(self.menu_item(t("撤销"), "Cmd+Z", cx, |this, cx| this.undo(cx)))
                    .child(self.menu_item(t("重做"), "Cmd+Shift+Z", cx, |this, cx| this.redo(cx)))
                    .child(self.menu_item(t("复制 (JSON)"), "Cmd+C", cx, |this, cx| { this.copy_selected_json(cx); }))
                    .child(self.menu_item(t("粘贴"), "Cmd+V", cx, |this, cx| this.paste_clipboard(cx)))
                    .child(self.menu_item(t("全选"), "Cmd+A", cx, |this, cx| this.select_all(cx)))
                    .child(self.menu_item(t("删除"), "Del", cx, |this, cx| this.delete_selected(cx)))
                    .child(self.menu_item(t("旋转 90°"), "R", cx, |this, cx| this.rotate_selected(cx)))
                    .child(div().h(px(1.0)).bg(rgb(t::LINE())).my_1())
                    .child(self.menu_item(t("自动布线（A*）"), "Cmd+Alt+R", cx, |this, cx| this.auto_route_all(cx)))
                    .child(div().h(px(1.0)).bg(rgb(t::LINE())).my_1())
                    .child(self.menu_item(t("左对齐"), "Alt+1", cx, |this, cx| this.align_selected(crate::app::align::Align::Left, cx)))
                    .child(self.menu_item(t("水平居中"), "Alt+2", cx, |this, cx| this.align_selected(crate::app::align::Align::CenterX, cx)))
                    .child(self.menu_item(t("右对齐"), "Alt+3", cx, |this, cx| this.align_selected(crate::app::align::Align::Right, cx)))
                    .child(self.menu_item(t("顶对齐"), "", cx, |this, cx| this.align_selected(crate::app::align::Align::Top, cx)))
                    .child(self.menu_item(t("垂直居中"), "", cx, |this, cx| this.align_selected(crate::app::align::Align::CenterY, cx)))
                    .child(self.menu_item(t("底对齐"), "", cx, |this, cx| this.align_selected(crate::app::align::Align::Bottom, cx)))
                    .child(self.menu_item(t("水平等距"), "", cx, |this, cx| this.distribute_selected(crate::app::align::Distribute::Horizontal, cx)))
                    .child(self.menu_item(t("垂直等距"), "", cx, |this, cx| this.distribute_selected(crate::app::align::Distribute::Vertical, cx)))
                    .child(div().h(px(1.0)).bg(rgb(t::LINE())).my_1())
                    .child(self.menu_item(t("水平镜像"), "X", cx, |this, cx| this.mirror_selected(cx)))
                    .child(self.menu_item(t("自动重编号"), "", cx, |this, cx| this.annotate_schematic(cx)))
                    .child(self.menu_item(t("不连接标记 ×"), "Q", cx, |this, cx| this.toggle_no_connect_at_cursor(cx)))
                    .child(div().h(px(1.0)).bg(rgb(t::LINE())).my_1())
                    .child(self.menu_item(
                        if self.wire_style == crate::app::types::WireStyle::Orthogonal { t("布线模式：正交 ✓") } else { t("布线模式：正交") },
                        "Shift+W",
                        cx,
                        |this, cx| { this.wire_style = crate::app::types::WireStyle::Orthogonal; cx.notify(); },
                    ))
                    .child(self.menu_item(
                        if self.wire_style == crate::app::types::WireStyle::FortyFive { t("布线模式：45° ✓") } else { t("布线模式：45°") },
                        "Shift+W",
                        cx,
                        |this, cx| { this.wire_style = crate::app::types::WireStyle::FortyFive; cx.notify(); },
                    ));
            }
            Menu::View => {
                col = col
                    .child(self.menu_item(t("放大"), "+", cx, |this, cx| {
                        this.zoom = (this.zoom * 1.25).min(6.0);
                        cx.notify();
                    }))
                    .child(self.menu_item(t("缩小"), "−", cx, |this, cx| {
                        this.zoom = (this.zoom / 1.25).max(0.2);
                        cx.notify();
                    }))
                    .child(self.menu_item("100%", "", cx, |this, cx| {
                        this.zoom = 1.0;
                        this.cam = (0.0, 0.0);
                        cx.notify();
                    }))
                    .child(div().h(px(1.0)).bg(rgb(t::LINE())).my_1())
                    .child(self.menu_item(
                        if self.show_grid { t("显示网格 ✓") } else { t("显示网格") },
                        "G",
                        cx,
                        |this, cx| { this.show_grid = !this.show_grid; cx.notify(); },
                    ))
                    .child(self.menu_item(
                        if self.scene.title_block.is_some() { t("工程图框 ✓") } else { t("工程图框") },
                        "",
                        cx,
                        |this, cx| this.toggle_title_block(cx),
                    ))
                    .child(self.menu_item(
                        if self.net_focus_mode { t("整网高亮查线 ✓") } else { t("整网高亮查线") },
                        "`",
                        cx,
                        |this, cx| this.toggle_net_focus(cx),
                    ))
                    .child(self.menu_item(
                        if self.show_library { t("器件库 ✓") } else { t("器件库") },
                        "Cmd+B",
                        cx,
                        |this, cx| this.toggle_library(cx),
                    ))
                    .child(self.menu_item(
                        if self.show_inspector { t("属性栏 ✓") } else { t("属性栏") },
                        "Cmd+I",
                        cx,
                        |this, cx| this.toggle_inspector(cx),
                    ))
                    .child(self.menu_item(
                        if self.wave_panel { t("波形面板 ✓") } else { t("波形面板") },
                        "Cmd+J",
                        cx,
                        |this, cx| this.toggle_waves(cx),
                    ))
                    .child(self.menu_item(
                        if self.show_timeline { t("时间轴 ✓") } else { t("时间轴") },
                        "",
                        cx,
                        |this, cx| this.toggle_timeline(cx),
                    ))
                    .child(self.menu_item(t("专注模式"), "Cmd+\\", cx, |this, cx| this.toggle_zen(cx)))
                    .child(self.menu_item(t("重置窗口布局"), "", cx, |this, cx| this.reset_layout(cx)))
                    .child(self.menu_item(t("主题"), "", cx, |_, cx| cx.notify()))
                    .child(self.menu_item(theme_label(this_settings(), crate::theme::ThemeKind::Dark, lang), "", cx, |this, cx| this.set_theme(crate::theme::ThemeKind::Dark, cx)))
                    .child(self.menu_item(theme_label(this_settings(), crate::theme::ThemeKind::Light, lang), "", cx, |this, cx| this.set_theme(crate::theme::ThemeKind::Light, cx)))
                    .child(self.menu_item(theme_label(this_settings(), crate::theme::ThemeKind::HighContrast, lang), "", cx, |this, cx| this.set_theme(crate::theme::ThemeKind::HighContrast, cx)))
                    .child(div().h(px(1.0)).bg(rgb(t::LINE())).my_1())
                    .child(self.menu_item(t("语言"), "", cx, |_, cx| cx.notify()))
                    .children(crate::app::settings::Lang::ALL.iter().copied().map(|l| {
                        self.menu_item(lang_label(this_settings(), l), "", cx, move |this, cx| this.set_lang(l, cx))
                    }))
                    .child(div().h(px(1.0)).bg(rgb(t::LINE())).my_1())
                    .child(self.menu_item(t("字号"), "", cx, |_, cx| cx.notify()))
                    .child(self.menu_item(size_label(this_settings(), 0.9, t("小")), "", cx, |this, cx| this.set_font_scale(0.9, cx)))
                    .child(self.menu_item(size_label(this_settings(), 1.0, t("标准")), "", cx, |this, cx| this.set_font_scale(1.0, cx)))
                    .child(self.menu_item(size_label(this_settings(), 1.15, t("大")), "", cx, |this, cx| this.set_font_scale(1.15, cx)))
                    .child(div().h(px(1.0)).bg(rgb(t::LINE())).my_1())
                    .child(self.menu_item(t("设置…"), "Cmd+,", cx, |this, cx| {
                        this.settings_open = !this.settings_open;
                        cx.notify();
                    }))
                    .child(self.menu_item(t("无障碍"), "A11y", cx, |this, cx| {
                        this.status = this.t("无障碍：高对比主题 + 全键盘操作；屏幕阅读器语义待组件层迁移");
                        cx.notify();
                    }));
            }
            Menu::Help => {
                col = col.child(self.menu_item(t("关于 zhul-simulation"), "P0/P1", cx, |this, cx| {
                    this.status = this.t("原理图编辑器 · GPUI Kit 0.11 · ZSCH/1 · 组件包驱动");
                    cx.notify();
                }));
            }
        }
        div()
            .absolute()
            .left(px(match menu {
                Menu::File => 246.0,
                Menu::Edit => 290.0,
                Menu::View => 334.0,
                Menu::Help => 378.0,
            }))
            .top(px(t::MENU_H))
            .w(px(210.0))
            .rounded(px(t::R_MD))
            .bg(rgb(t::BG2()))
            .border_1()
            .border_color(rgb(t::LINE2()))
            .shadow_lg()
            .child(col)
    }

    pub(crate) fn menu_bar(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let _dirty = self.dirty;
        let lang = self.settings.lang();
        // macOS：菜单在系统原生顶部菜单栏（app/native_menu.rs），窗口内不渲染空白占位条；
        // Windows/Linux 没有系统菜单栏，窗口内自绘 File/Edit/View/Help。
        if cfg!(target_os = "macos") {
            return div().h(px(0.0));
        }
        let menus = div()
            .flex()
            .items_center()
            .gap_2()
            .child(self.menu_button(crate::i18n::t(lang, "文件"), Menu::File, cx))
            .child(self.menu_button(crate::i18n::t(lang, "编辑"), Menu::Edit, cx))
            .child(self.menu_button(crate::i18n::t(lang, "视图"), Menu::View, cx))
            .child(self.menu_button(crate::i18n::t(lang, "帮助"), Menu::Help, cx));
        div()
            .h(px(t::MENU_H))
            .w_full()
            .px_3()
            .flex()
            .items_center()
            .justify_between()
            .bg(rgb(t::BG1()))
            .border_b_1()
            .border_color(rgb(t::LINE()))
            .child(div().flex().items_center().gap_2().child(menus))
            .child(div())
    }


}

fn this_settings() -> crate::app::settings::Settings {
    crate::app::settings::load()
}

fn theme_label(_s: crate::app::settings::Settings, k: crate::theme::ThemeKind, lang: crate::app::settings::Lang) -> String {
    let cur = crate::app::settings::load().theme();
    let name = match lang {
        crate::app::settings::Lang::Zh | crate::app::settings::Lang::ZhTw => k.label_zh(),
        _ => k.label_en(),
    };
    if cur == k { format!("✓ {name}") } else { format!("   {name}") }
}

fn lang_label(_s: crate::app::settings::Settings, l: crate::app::settings::Lang) -> String {
    let cur = crate::app::settings::load().lang();
    let name = l.label();
    if cur == l { format!("✓ {name}") } else { format!("   {name}") }
}

fn size_label(s: crate::app::settings::Settings, scale: f32, name: String) -> String {
    if (s.font_scale - scale).abs() < 0.01 { format!("✓ {name}") } else { format!("   {name}") }
}
