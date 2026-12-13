//! macOS 系统菜单栏（NSMenu）：菜单放到屏幕顶部全局菜单栏，而不是窗口内自绘。
//!
//! Windows/Linux 没有系统菜单栏，继续用窗口内菜单（ui/menu_bar.rs）。
//! 动作通过 GPUI `actions!` + `App::on_action` 转发到当前 Editor（全局 WeakEntity 引用）。

use std::cell::RefCell;

use gpui_kit::{actions, App, Context, Global, KeyBinding, Menu, MenuItem, WeakEntity};

use crate::app::editor::Editor;

actions!(schematic, [
    SaveScene,
    ImportKiCad,
    ImportEasyEda,
    ImportComponentPackage,
    ReloadComponentLibrary,
    ExportNetlist,
    ExportSvg,
    ExportPdf,
    ExportKiCad,
    ExportEasyEda,
    ExportSpice,
    ExportBom,
    ExportWavesHtml,
    RestoreAutosave,
    UndoSchematic,
    RedoSchematic,
    CopySelection,
    PasteSelection,
    SelectAllItems,
    DeleteSelection,
    RotateSelection,
    AutoRouteAll,
    FitView,
    ZoomIn,
    ZoomOut,
    ToggleGrid,
    ToggleLibrary,
    ToggleInspector,
    ToggleWaves,
    ToggleTimeline,
    ToggleZen,
    ResetLayout,
    ToggleShortcuts,
    ToggleSettings,
    ThemeDark,
    ThemeLight,
    ThemeHighContrast,
    LangZh,
    LangZhTw,
    LangEn,
    LangJa,
    LangKo,
    LangDe,
    LangFr,
    LangEs,
    ParentSheet,
    ModeSchematic,
    ModeSimulation,
    AnnotateSchematic,
    ToggleNoConnect,
    ToggleTitleBlock,
    ToggleNetFocus,
    QuitApp,
    About,
]);

struct EditorRef(RefCell<Option<WeakEntity<Editor>>>);
impl Global for EditorRef {}

/// 窗口创建后登记当前 Editor（系统菜单动作要找到它）。
pub fn set_editor(cx: &mut App, editor: WeakEntity<Editor>) {
    if cx.has_global::<EditorRef>() {
        *cx.global::<EditorRef>().0.borrow_mut() = Some(editor);
    } else {
        cx.set_global(EditorRef(RefCell::new(Some(editor))));
    }
}

fn with_editor(cx: &mut App, f: impl FnOnce(&mut Editor, &mut Context<Editor>)) {
    let weak = {
        let Some(g) = cx.try_global::<EditorRef>() else { return };
        let bound = g.0.borrow();
        bound.clone()
    };
    if let Some(weak) = weak {
        let _ = weak.update(cx, |editor, cx| f(editor, cx));
    }
}

fn t(zh: &'static str) -> String {
    crate::i18n::t(crate::app::settings::load().lang(), zh)
}

pub fn install(cx: &mut App) {
    // 只在 macOS 用系统菜单栏；其它平台保留窗口内菜单
    if !cfg!(target_os = "macos") {
        return;
    }
    cx.on_action(|_: &SaveScene, cx: &mut App| with_editor(cx, |ed, cx| ed.save(cx)));
    cx.on_action(|_: &ImportKiCad, cx: &mut App| with_editor(cx, |ed, cx| ed.pick_and_import_kicad(cx)));
    cx.on_action(|_: &ImportEasyEda, cx: &mut App| with_editor(cx, |ed, cx| ed.pick_and_import_easyeda(cx)));
    cx.on_action(|_: &ImportComponentPackage, cx: &mut App| with_editor(cx, |ed, cx| ed.pick_and_import_component_package(cx)));
    cx.on_action(|_: &ReloadComponentLibrary, cx: &mut App| with_editor(cx, |ed, cx| ed.reload_component_library(cx)));
    cx.on_action(|_: &ExportNetlist, cx: &mut App| with_editor(cx, |ed, cx| ed.export(cx)));
    cx.on_action(|_: &ExportSvg, cx: &mut App| with_editor(cx, |ed, cx| ed.export_svg(cx)));
    cx.on_action(|_: &ExportPdf, cx: &mut App| with_editor(cx, |ed, cx| ed.export_pdf(cx)));
    cx.on_action(|_: &ExportKiCad, cx: &mut App| with_editor(cx, |ed, cx| ed.export_kicad(cx)));
    cx.on_action(|_: &ExportEasyEda, cx: &mut App| with_editor(cx, |ed, cx| ed.export_easyeda(cx)));
    cx.on_action(|_: &ExportSpice, cx: &mut App| with_editor(cx, |ed, cx| ed.export_spice(cx)));
    cx.on_action(|_: &ExportBom, cx: &mut App| with_editor(cx, |ed, cx| ed.export_bom(cx)));
    cx.on_action(|_: &ExportWavesHtml, cx: &mut App| with_editor(cx, |ed, cx| ed.export_waves_html(cx)));
    cx.on_action(|_: &RestoreAutosave, cx: &mut App| with_editor(cx, |ed, cx| ed.restore_autosave(cx)));
    cx.on_action(|_: &UndoSchematic, cx: &mut App| {
        with_editor(cx, |ed, cx| {
            if ed.editing_field.is_some() || ed.uart_cmd_editing.is_some() {
                ed.edit_undo_text(cx);
            } else if !ed.find_open && ed.renaming_net.is_none() && ed.uart_cmd_editing.is_none() {
                ed.undo(cx);
            }
        })
    });
    cx.on_action(|_: &RedoSchematic, cx: &mut App| {
        with_editor(cx, |ed, cx| {
            if ed.editing_field.is_some() || ed.uart_cmd_editing.is_some() {
                ed.edit_redo_text(cx);
            } else if !ed.find_open && ed.renaming_net.is_none() && ed.uart_cmd_editing.is_none() {
                ed.redo(cx);
            }
        })
    });
    cx.on_action(|_: &SelectAllItems, cx: &mut App| {
        with_editor(cx, |ed, cx| {
            if ed.editing_field.is_some() || ed.uart_cmd_editing.is_some() {
                ed.edit_select_all_text(cx);
            } else if !ed.find_open && ed.renaming_net.is_none() && ed.uart_cmd_editing.is_none() {
                ed.select_all(cx);
            }
        })
    });
    cx.on_action(|_: &CopySelection, cx: &mut App| {
        with_editor(cx, |ed, cx| {
            if ed.editing_field.is_none() && !ed.find_open && ed.renaming_net.is_none() && ed.uart_cmd_editing.is_none() {
                ed.copy_selected_json(cx);
            }
        })
    });
    cx.on_action(|_: &PasteSelection, cx: &mut App| {
        with_editor(cx, |ed, cx| {
            if ed.editing_field.is_none() && !ed.find_open && ed.renaming_net.is_none() && ed.uart_cmd_editing.is_none() {
                ed.paste_clipboard(cx);
            }
        })
    });
    cx.on_action(|_: &DeleteSelection, cx: &mut App| with_editor(cx, |ed, cx| ed.delete_selected(cx)));
    cx.on_action(|_: &RotateSelection, cx: &mut App| with_editor(cx, |ed, cx| ed.rotate_selected(cx)));
    cx.on_action(|_: &AutoRouteAll, cx: &mut App| with_editor(cx, |ed, cx| ed.auto_route_all(cx)));
    cx.on_action(|_: &FitView, cx: &mut App| with_editor(cx, |ed, cx| ed.fit_view(cx)));
    cx.on_action(|_: &ZoomIn, cx: &mut App| with_editor(cx, |ed, cx| {
        ed.zoom = (ed.zoom * 1.25).min(6.0);
        cx.notify();
    }));
    cx.on_action(|_: &ZoomOut, cx: &mut App| with_editor(cx, |ed, cx| {
        ed.zoom = (ed.zoom / 1.25).max(0.2);
        cx.notify();
    }));
    cx.on_action(|_: &ToggleGrid, cx: &mut App| with_editor(cx, |ed, cx| {
        ed.show_grid = !ed.show_grid;
        cx.notify();
    }));
    cx.on_action(|_: &ToggleLibrary, cx: &mut App| with_editor(cx, |ed, cx| ed.toggle_library(cx)));
    cx.on_action(|_: &ToggleInspector, cx: &mut App| with_editor(cx, |ed, cx| ed.toggle_inspector(cx)));
    cx.on_action(|_: &ToggleWaves, cx: &mut App| with_editor(cx, |ed, cx| ed.toggle_waves(cx)));
    cx.on_action(|_: &ToggleTimeline, cx: &mut App| with_editor(cx, |ed, cx| ed.toggle_timeline(cx)));
    cx.on_action(|_: &ToggleZen, cx: &mut App| with_editor(cx, |ed, cx| ed.toggle_zen(cx)));
    cx.on_action(|_: &ResetLayout, cx: &mut App| with_editor(cx, |ed, cx| ed.reset_layout(cx)));
    cx.on_action(|_: &ToggleShortcuts, cx: &mut App| with_editor(cx, |ed, cx| {
        ed.help_open = !ed.help_open;
        cx.notify();
    }));
    cx.on_action(|_: &ToggleSettings, cx: &mut App| with_editor(cx, |ed, cx| {
        ed.settings_open = !ed.settings_open;
        cx.notify();
    }));
    cx.on_action(|_: &ThemeDark, cx: &mut App| {
        with_editor(cx, |ed, cx| ed.set_theme(crate::theme::ThemeKind::Dark, cx))
    });
    cx.on_action(|_: &ThemeLight, cx: &mut App| {
        with_editor(cx, |ed, cx| ed.set_theme(crate::theme::ThemeKind::Light, cx))
    });
    cx.on_action(|_: &ThemeHighContrast, cx: &mut App| {
        with_editor(cx, |ed, cx| ed.set_theme(crate::theme::ThemeKind::HighContrast, cx))
    });
    cx.on_action(|_: &LangZh, cx: &mut App| {
        with_editor(cx, |ed, cx| ed.set_lang(crate::app::settings::Lang::Zh, cx))
    });
    cx.on_action(|_: &LangZhTw, cx: &mut App| {
        with_editor(cx, |ed, cx| ed.set_lang(crate::app::settings::Lang::ZhTw, cx))
    });
    cx.on_action(|_: &LangEn, cx: &mut App| {
        with_editor(cx, |ed, cx| ed.set_lang(crate::app::settings::Lang::En, cx))
    });
    cx.on_action(|_: &LangJa, cx: &mut App| {
        with_editor(cx, |ed, cx| ed.set_lang(crate::app::settings::Lang::Ja, cx))
    });
    cx.on_action(|_: &LangKo, cx: &mut App| {
        with_editor(cx, |ed, cx| ed.set_lang(crate::app::settings::Lang::Ko, cx))
    });
    cx.on_action(|_: &LangDe, cx: &mut App| {
        with_editor(cx, |ed, cx| ed.set_lang(crate::app::settings::Lang::De, cx))
    });
    cx.on_action(|_: &LangFr, cx: &mut App| {
        with_editor(cx, |ed, cx| ed.set_lang(crate::app::settings::Lang::Fr, cx))
    });
    cx.on_action(|_: &LangEs, cx: &mut App| {
        with_editor(cx, |ed, cx| ed.set_lang(crate::app::settings::Lang::Es, cx))
    });
    cx.on_action(|_: &ParentSheet, cx: &mut App| with_editor(cx, |ed, cx| ed.back_to_parent(cx)));
    cx.on_action(|_: &ModeSchematic, cx: &mut App| {
        with_editor(cx, |ed, cx| ed.set_view_mode(crate::app::editor::WorkspaceMode::Schematic, cx))
    });
    cx.on_action(|_: &ModeSimulation, cx: &mut App| {
        with_editor(cx, |ed, cx| ed.set_view_mode(crate::app::editor::WorkspaceMode::Simulation, cx))
    });
    cx.on_action(|_: &AnnotateSchematic, cx: &mut App| with_editor(cx, |ed, cx| ed.annotate_schematic(cx)));
    cx.on_action(|_: &ToggleNoConnect, cx: &mut App| with_editor(cx, |ed, cx| ed.toggle_no_connect_at_cursor(cx)));
    cx.on_action(|_: &ToggleTitleBlock, cx: &mut App| with_editor(cx, |ed, cx| ed.toggle_title_block(cx)));
    cx.on_action(|_: &ToggleNetFocus, cx: &mut App| with_editor(cx, |ed, cx| ed.toggle_net_focus(cx)));
    cx.on_action(|_: &About, cx: &mut App| with_editor(cx, |ed, cx| {
        ed.status = "zhul-simulation · GPUI 原理图编辑器 · ZSCH/1".into();
        cx.notify();
    }));
    cx.on_action(|_: &QuitApp, cx: &mut App| cx.quit());

    // 常见 Cmd 组合的菜单快捷键：绑定到 SchematicEditor 上下文，输入框聚焦时绝不抢占 Cmd+Z/A/E 等快捷键
    cx.bind_keys([
        KeyBinding::new("cmd-s", SaveScene, Some("SchematicEditor")),
        KeyBinding::new("cmd-e", ExportNetlist, Some("SchematicEditor")),
        KeyBinding::new("cmd-z", UndoSchematic, Some("SchematicEditor")),
        KeyBinding::new("cmd-shift-z", RedoSchematic, Some("SchematicEditor")),
        KeyBinding::new("cmd-c", CopySelection, Some("SchematicEditor")),
        KeyBinding::new("cmd-v", PasteSelection, Some("SchematicEditor")),
        KeyBinding::new("cmd-a", SelectAllItems, Some("SchematicEditor")),
        KeyBinding::new("cmd-alt-r", AutoRouteAll, Some("SchematicEditor")),
        KeyBinding::new("cmd-,", ToggleSettings, Some("SchematicEditor")),
    ]);

    let theme_mark = |k: crate::theme::ThemeKind| {
        if crate::app::settings::load().theme() == k { "✓ " } else { "" }
    };
    let lang_mark = |l: crate::app::settings::Lang| {
        if crate::app::settings::load().lang() == l { "✓ " } else { "" }
    };
    cx.set_menus([
        // macOS 第一个菜单是"应用菜单"（显示为 App 名）：About / 服务 / 退出
        Menu::new("zhul-simulation").items([
            MenuItem::action(t("关于 zhul-simulation"), About),
            MenuItem::separator(),
            MenuItem::os_submenu(t("服务"), gpui_kit::SystemMenuType::Services),
            MenuItem::separator(),
            MenuItem::action(t("退出 zhul-simulation"), QuitApp),
        ]),
        Menu::new(t("文件")).items([
            MenuItem::action(t("保存"), SaveScene),
            MenuItem::action(t("导入 KiCad…"), ImportKiCad),
            MenuItem::action(t("导入立创EDA…"), ImportEasyEda),
            MenuItem::separator(),
            MenuItem::action(t("导入元器件包…"), ImportComponentPackage),
            MenuItem::action(t("重新加载器件库"), ReloadComponentLibrary),
            MenuItem::separator(),
            MenuItem::action(t("导出网表"), ExportNetlist),
            MenuItem::separator(),
            MenuItem::action(t("导出 SVG"), ExportSvg),
            MenuItem::action(t("导出 PDF"), ExportPdf),
            MenuItem::action(t("导出 KiCad"), ExportKiCad),
            MenuItem::action(t("导出立创EDA"), ExportEasyEda),
            MenuItem::action(t("导出 SPICE"), ExportSpice),
            MenuItem::action(t("导出 BOM"), ExportBom),
            MenuItem::action(t("导出波形 HTML"), ExportWavesHtml),
            MenuItem::separator(),
            MenuItem::action(t("恢复自动保存"), RestoreAutosave),
        ]),
        Menu::new(t("编辑")).items([
            MenuItem::action(t("撤销"), UndoSchematic),
            MenuItem::action(t("重做"), RedoSchematic),
            MenuItem::separator(),
            MenuItem::action(t("复制 (JSON)"), CopySelection),
            MenuItem::action(t("粘贴"), PasteSelection),
            MenuItem::action(t("全选"), SelectAllItems),
            MenuItem::action(t("删除"), DeleteSelection),
            MenuItem::action(t("旋转 90°"), RotateSelection),
            MenuItem::separator(),
            MenuItem::action(t("自动布线（A*）"), AutoRouteAll),
            MenuItem::action(t("自动重编号"), AnnotateSchematic),
            MenuItem::action(t("不连接标记 ×"), ToggleNoConnect),
            MenuItem::separator(),
            MenuItem::action(t("返回上级图纸"), ParentSheet),
        ]),
        Menu::new(t("视图")).items([
            MenuItem::action(t("原理图"), ModeSchematic),
            MenuItem::action(t("仿真"), ModeSimulation),
            MenuItem::separator(),
            MenuItem::action(t("适合窗口"), FitView),
            MenuItem::action(t("放大"), ZoomIn),
            MenuItem::action(t("缩小"), ZoomOut),
            MenuItem::separator(),
            MenuItem::action(t("显示网格"), ToggleGrid),
            MenuItem::action(t("工程图框"), ToggleTitleBlock),
            MenuItem::action(t("整网高亮查线"), ToggleNetFocus),
            MenuItem::action(t("器件库"), ToggleLibrary),
            MenuItem::action(t("属性栏"), ToggleInspector),
            MenuItem::action(t("波形面板"), ToggleWaves),
            MenuItem::action(t("时间轴"), ToggleTimeline),
            MenuItem::action(t("专注模式"), ToggleZen),
            MenuItem::action(t("重置窗口布局"), ResetLayout),
            MenuItem::separator(),
            MenuItem::submenu(Menu::new(t("主题")).items([
                MenuItem::action(format!("{}{}", theme_mark(crate::theme::ThemeKind::Dark), t("深色（Zed）")), ThemeDark),
                MenuItem::action(format!("{}{}", theme_mark(crate::theme::ThemeKind::Light), t("浅色")), ThemeLight),
                MenuItem::action(format!("{}{}", theme_mark(crate::theme::ThemeKind::HighContrast), t("高对比")), ThemeHighContrast),
            ])),
            MenuItem::submenu(Menu::new(t("语言")).items([
                MenuItem::action(format!("{}简体中文", lang_mark(crate::app::settings::Lang::Zh)), LangZh),
                MenuItem::action(format!("{}繁體中文", lang_mark(crate::app::settings::Lang::ZhTw)), LangZhTw),
                MenuItem::action(format!("{}English", lang_mark(crate::app::settings::Lang::En)), LangEn),
                MenuItem::action(format!("{}日本語", lang_mark(crate::app::settings::Lang::Ja)), LangJa),
                MenuItem::action(format!("{}한국어", lang_mark(crate::app::settings::Lang::Ko)), LangKo),
                MenuItem::action(format!("{}Deutsch", lang_mark(crate::app::settings::Lang::De)), LangDe),
                MenuItem::action(format!("{}Français", lang_mark(crate::app::settings::Lang::Fr)), LangFr),
                MenuItem::action(format!("{}Español", lang_mark(crate::app::settings::Lang::Es)), LangEs),
            ])),
            MenuItem::separator(),
            MenuItem::action(t("设置…"), ToggleSettings),
        ]),
        Menu::new(t("帮助")).items([
            MenuItem::action(t("快捷键帮助"), ToggleShortcuts),
            MenuItem::action(t("关于 zhul-simulation"), About),
        ]),
    ]);
}
