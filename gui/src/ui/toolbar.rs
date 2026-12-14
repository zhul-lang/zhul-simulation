//! 工具栏（工具选择 / 撤销重做 / 保存 / 导出 / 缩放）。

use crate::app::types::Tool;
use crate::prelude::*;

impl Editor {
    pub(crate) fn toolbar(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let zoom = self.zoom;
        div()
            .id("main-toolbar")
            .role(Role::Toolbar)
            .aria_label(self.t("主工具栏"))
            .h(px(t::TOOLBAR_H))
            .w_full()
            .px_2()
            .overflow_x_scroll()
            .flex()
            .items_center()
            .justify_between()
            .gap_1()
            .bg(rgb(t::BG0()))
            .border_b_1()
            .border_color(rgb(t::LINE()))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .p(px(2.0))
                            .rounded(px(t::R_SM))
                            .bg(rgb(t::BG2()))
                            .border_1()
                            .border_color(rgb(t::LINE()))
                            .child(self.panel_toggle_btn(
                                "mode-sch",
                                self.t("原理图"),
                                self.view_mode == crate::app::editor::WorkspaceMode::Schematic,
                                cx,
                                |this, cx| this.set_view_mode(crate::app::editor::WorkspaceMode::Schematic, cx),
                            ))
                            .child(self.panel_toggle_btn(
                                "mode-sim",
                                self.t("仿真"),
                                self.view_mode == crate::app::editor::WorkspaceMode::Simulation,
                                cx,
                                |this, cx| this.set_view_mode(crate::app::editor::WorkspaceMode::Simulation, cx),
                            ))
                            .child(self.panel_toggle_btn(
                                "mode-pcb",
                                self.t("PCB"),
                                self.view_mode == crate::app::editor::WorkspaceMode::Pcb,
                                cx,
                                |this, cx| this.set_view_mode(crate::app::editor::WorkspaceMode::Pcb, cx),
                            ))
                            .child(self.panel_toggle_btn(
                                "mode-3d",
                                self.t("3D"),
                                self.view_mode == crate::app::editor::WorkspaceMode::View3D,
                                cx,
                                |this, cx| this.set_view_mode(crate::app::editor::WorkspaceMode::View3D, cx),
                            )),
                    )
                    .when(self.view_mode == crate::app::editor::WorkspaceMode::Pcb, |d| {
                        d.child(self.action_button(self.t("同步原理图"), None, cx, |this, cx| this.sync_pcb_from_schematic(cx)))
                            .child(self.action_button(self.t("自动布线"), None, cx, |this, cx| this.run_pcb_autoroute(cx)))
                            .child(self.action_button(self.t("清除走线"), None, cx, |this, cx| this.clear_pcb_tracks(cx)))
                            .child(self.action_button(self.t("PCB DRC"), None, cx, |this, cx| this.run_pcb_drc(cx)))
                            .child(self.action_button(self.t("导出 Gerber/CPL"), None, cx, |this, cx| this.export_pcb_manufacturing(cx)))
                    })
                    .when(self.view_mode == crate::app::editor::WorkspaceMode::View3D, |d| {
                        d.child(self.action_button(self.t("同步原理图"), None, cx, |this, cx| this.sync_pcb_from_schematic(cx)))
                            .child(self.action_button(self.t("绿油"), None, cx, |this, cx| { this.pcb.solder_mask = 0x14532d; cx.notify(); }))
                            .child(self.action_button(self.t("黑油"), None, cx, |this, cx| { this.pcb.solder_mask = 0x111827; cx.notify(); }))
                            .child(self.action_button(self.t("蓝油"), None, cx, |this, cx| { this.pcb.solder_mask = 0x1e3a8a; cx.notify(); }))
                            .child(self.action_button(self.t("红油"), None, cx, |this, cx| { this.pcb.solder_mask = 0x7f1d1d; cx.notify(); }))
                            .child(self.action_button(self.t("等轴测"), None, cx, |this, cx| { this.pcb.yaw = -0.58; this.pcb.pitch = 0.72; cx.notify(); }))
                            .child(self.action_button(self.t("俯视"), None, cx, |this, cx| { this.pcb.yaw = 0.0; this.pcb.pitch = 1.50; cx.notify(); }))
                            .child(self.action_button(self.t("导出 Gerber/CPL"), None, cx, |this, cx| this.export_pcb_manufacturing(cx)))
                    })
                    .when(self.view_mode == crate::app::editor::WorkspaceMode::Simulation, |d| {
                        let rec_lbl = if self.scenario.recording {
                            format!("● {}", self.t("停止录制"))
                        } else {
                            self.t("录制剧本")
                        };
                        d.child(self.action_button(rec_lbl, None, cx, |this, cx| this.toggle_scenario_record(cx)))
                            .child(self.action_button(
                                format!("{} ({})", self.t("回放剧本"), self.scenario.steps.len()),
                                None,
                                cx,
                                |this, cx| this.replay_scenario(cx),
                            ))
                            .child(self.action_button(self.t("加载剧本"), None, cx, |this, cx| this.pick_scenario_json(cx)))
                            .when(!self.scenario.steps.is_empty(), |d2| {
                                d2.child(self.action_button(self.t("保存剧本"), None, cx, |this, cx| this.save_scenario_json(cx)))
                            })
                    })
                    .when_some(self.fw_updated.clone(), |d, (idx, name)| {
                        d.child(self.action_button(
                            format!("↻ {} {}", self.t("重跑新固件"), name),
                            None,
                            cx,
                            move |this, cx| {
                                this.fw_updated = None;
                                this.run_mcu_firmware(idx, cx);
                            },
                        ))
                    })
                    .child(div().w(px(1.0)).h(px(18.0)).bg(rgb(t::LINE2())).mx_1())
                    .child(self.tool_button(self.t("选择"), gpui_kit::assets::IconName::MousePointer2, Tool::Select, cx))
                    .child(self.tool_button(self.t("放置"), gpui_kit::assets::IconName::Plus, Tool::Place, cx))
                    .child(self.tool_button(self.t("连线"), gpui_kit::assets::IconName::Cable, Tool::Wire, cx))
                    .child(self.tool_button(self.t("平移"), gpui_kit::assets::IconName::Move, Tool::Pan, cx))
                    .child(self.action_button(self.t("文本"), Some(gpui_kit::assets::IconName::FileText), cx, |this, cx| {
                        let at = this.hover.unwrap_or_else(|| {
                            this.s2w((Self::content_x() + t::canvas_w() * 0.5, Self::content_y() + t::canvas_h() * 0.5))
                        });
                        this.add_text_item(at, cx);
                    }))
                    .child(div().w(px(1.0)).h(px(18.0)).bg(rgb(t::LINE2())).mx_1())
                    .child(self.action_button(self.t("撤销"), Some(gpui_kit::assets::IconName::Undo2), cx, |this, cx| this.undo(cx)))
                    .child(self.action_button(self.t("重做"), Some(gpui_kit::assets::IconName::Redo2), cx, |this, cx| this.redo(cx)))
                    .child(self.action_button(self.t("旋转"), Some(gpui_kit::assets::IconName::RotateCw), cx, |this, cx| this.rotate_selected(cx)))
                    .child(self.action_button(self.t("删除"), Some(gpui_kit::assets::IconName::Trash), cx, |this, cx| this.delete_selected(cx)))
                    .child(div().w(px(1.0)).h(px(18.0)).bg(rgb(t::LINE2())).mx_1())
                    .child(self.action_button(self.t("保存"), Some(gpui_kit::assets::IconName::Save), cx, |this, cx| this.save(cx)))
                    .child(self.action_button(self.t("导出"), Some(gpui_kit::assets::IconName::FileText), cx, |this, cx| {
                        this.export_open = !this.export_open;
                        this.examples_open = false;
                        cx.notify();
                    }))
                    .child(div().w(px(1.0)).h(px(18.0)).bg(rgb(t::LINE2())).mx_1())
                    .child(self.action_button(self.t("项目"), Some(gpui_kit::assets::IconName::FolderOpen), cx, |this, cx| {
                        this.examples_open = !this.examples_open;
                        this.export_open = false;
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_1()
                    .child(self.panel_toggle_btn("lib", self.t("器件库"), self.show_library, cx, |this, cx| this.toggle_library(cx)))
                    .child(self.panel_toggle_btn("insp", self.t("属性"), self.show_inspector, cx, |this, cx| this.toggle_inspector(cx)))
                    .child(self.panel_toggle_btn("waves", self.t("波形"), self.wave_panel, cx, |this, cx| this.toggle_waves(cx)))
                    .child(self.panel_toggle_btn("tl", self.t("时间轴"), self.show_timeline, cx, |this, cx| this.toggle_timeline(cx)))
                    .child(self.panel_toggle_btn("zen", self.t("专注"), self.zen_saved.is_some(), cx, |this, cx| this.toggle_zen(cx)))
                    .child(div().w(px(1.0)).h(px(18.0)).bg(rgb(t::LINE2())).mx_1())
                    .child(self.action_button(self.t("−"), Some(gpui_kit::assets::IconName::ZoomOut), cx, |this, cx| {
                        let tz = (this.zoom / 1.25).max(0.2);
                        this.animate_view_to(this.cam, tz, cx);
                    }))
                    .child(div().px_1().flex_shrink_0().whitespace_nowrap().text_size(px(t::fs(t::FS_SM))).text_color(rgb(t::TEXT2())).child(format!("{:.0}%", zoom * 100.0)))
                    .child(self.action_button(self.t("+"), Some(gpui_kit::assets::IconName::ZoomIn), cx, |this, cx| {
                        let tz = (this.zoom * 1.25).min(6.0);
                        this.animate_view_to(this.cam, tz, cx);
                    }))
                    .child(self.action_button(self.t("适合"), Some(gpui_kit::assets::IconName::Ruler), cx, |this, cx| this.fit_view(cx))),
            )
    }

    fn panel_toggle_btn(
        &self,
        id: &str,
        label: String,
        active: bool,
        cx: &mut Context<Self>,
        action: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> impl IntoElement {
        div()
            .id(ElementId::Name(SharedString::from(format!("panel-toggle-{id}"))))
            .role(Role::Button)
            .aria_label(label.clone())
            .px(px(6.0))
            .h(px(24.0))
            .flex_shrink_0()
            .whitespace_nowrap()
            .rounded(px(t::R_SM))
            .flex()
            .items_center()
            .text_size(px(t::fs(t::FS_XS)))
            .text_color(rgb(if active { t::TEXT() } else { t::TEXT3() }))
            .bg(rgb(if active { t::BG3() } else { t::BG1() }))
            .border_1()
            .border_color(rgb(if active { t::ACCENT() } else { t::LINE() }))
            .cursor_pointer()
            .hover(|s| s.bg(rgb(t::BG3())).text_color(rgb(t::TEXT())))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _ev: &MouseDownEvent, _w, cx| {
                    this.ui.menu = None;
                    action(this, cx);
                }),
            )
            .child(label)
    }

    pub(crate) fn examples_dropdown(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        const EXAMPLES: &[(&str, &str, &str)] = &[
            ("WiFi 门铃 · 门口终端 DOOR-01", "examples/wifi-video-doorbell/door.zsch.json", "ESP32-S3 · OV2640 · I²S · RC522 · PCF8574 · 12V 锁"),
            ("WiFi 门铃 · 室内终端 IN-01", "examples/wifi-video-doorbell/indoor.zsch.json", "ESP32-S3 · ILI9341 2.8\" · I²S · 3键 · 蜂鸣器"),
            ("STM32 流水灯", "examples/stm32-chaser/circuit.zsch.json", "STM32F103C8T6 · 4×LED · main.zl + app.hex"),
            ("STM32 + SSD1306 OLED", "examples/stm32-ssd1306/circuit.zsch.json", "STM32F103C8T6 · I²C · main.zl + app.hex"),
            ("ESP32-S3 GPIO45 闪烁", "examples/esp32s3-blink/circuit.zsch.json", "ESP32-S3 · Xtensa · main.zl + app.hex"),
            ("AVR ADC 采样", "examples/avr-adc/circuit.zsch.json", "ATmega328P · RC + ADC0 · main.zl + adc.hex"),
            ("8051 基础 LED", "gui/scenes/led.zsch.json", "STC8H8K64U · GPIO · led.zsch.json"),
        ];
        let mut col = div().flex().flex_col().py_1();
        // 1. 打开本地项目（系统文件选择器）
        col = col.child(
            div()
                .px_3()
                .py_1()
                .flex()
                .items_center()
                .justify_between()
                .cursor(gpui_kit::CursorStyle::PointingHand)
                .hover(|s| s.bg(rgb(t::BG3())))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _ev: &MouseDownEvent, _w, cx| {
                        this.pick_scene_file(cx);
                    }),
                )
                .child(div().text_size(px(t::fs(t::FS_SM))).text_color(rgb(t::ACCENT())).child(self.t("打开项目…")))
                .child(div().text_size(px(t::fs(t::FS_XS))).text_color(rgb(t::TEXT3())).child("Cmd+O")),
        );
        // 2. 最近项目
        let recents: Vec<String> = self.settings.recent_projects.clone();
        if !recents.is_empty() {
            col = col
                .child(div().h(px(1.0)).bg(rgb(t::LINE())).my_1())
                .child(div().px_3().py(px(2.0)).text_size(px(t::fs(t::FS_XS))).text_color(rgb(t::TEXT3())).child(self.t("最近项目")));
            for raw in recents.into_iter().take(5) {
                let p = std::path::PathBuf::from(&raw);
                let name = p
                    .parent()
                    .and_then(|d| d.file_name())
                    .and_then(|s| s.to_str())
                    .map(|dir| {
                        let f = p.file_name().and_then(|s| s.to_str()).unwrap_or(&raw);
                        format!("{dir}/{f}")
                    })
                    .unwrap_or_else(|| raw.clone());
                col = col.child(
                    div()
                        .px_3()
                        .py_1()
                        .cursor(gpui_kit::CursorStyle::PointingHand)
                        .hover(|s| s.bg(rgb(t::BG3())))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev: &MouseDownEvent, _w, cx| {
                                this.open_scene_file(p.clone(), None, cx);
                            }),
                        )
                        .child(div().text_size(px(t::fs(t::FS_SM))).text_color(rgb(t::TEXT())).child(name)),
                );
            }
        }
        // 3. 内置示例
        col = col
            .child(div().h(px(1.0)).bg(rgb(t::LINE())).my_1())
            .child(div().px_3().py(px(2.0)).text_size(px(t::fs(t::FS_XS))).text_color(rgb(t::TEXT3())).child(self.t("内置示例")));
        for &(title, path, sub) in EXAMPLES {
            let disp = self.t(title);
            let disp2 = disp.clone();
            col = col.child(
                div()
                    .px_3()
                    .py_1()
                    .flex()
                    .flex_col()
                    .cursor(gpui_kit::CursorStyle::PointingHand)
                    .hover(|s| s.bg(rgb(t::BG3())))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev: &MouseDownEvent, _w, cx| {
                            this.open_example(path, &disp2, cx);
                        }),
                    )
                    .child(div().text_size(px(t::fs(t::FS_SM))).text_color(rgb(t::TEXT())).child(disp))
                    .child(div().text_size(px(t::fs(t::FS_XS))).text_color(rgb(t::TEXT3())).child(sub)),
            );
        }
        div()
            .absolute()
            .left(px(t::canvas_x().max(12.0)))
            .top(px(t::canvas_y()))
            .w(px(300.0))
            .rounded(px(t::R_MD))
            .bg(rgb(t::BG2()))
            .border_1()
            .border_color(rgb(t::LINE2()))
            .shadow_lg()
            .child(col)
    }

    pub(crate) fn export_dropdown(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        type Act = fn(&mut Editor, &mut Context<Editor>);
        let items: Vec<(String, &'static str, Act)> = vec![
            (self.t("导出 PDF"), ".pdf · 矢量打印原理图", |ed, cx| ed.export_pdf(cx)),
            (self.t("导出 KiCad"), ".kicad_sch · KiCad 7/8/9", |ed, cx| ed.export_kicad(cx)),
            (self.t("导出立创EDA"), ".easyeda.json · EasyEDA", |ed, cx| ed.export_easyeda(cx)),
            (self.t("导出 SVG"), ".svg · 矢量图形", |ed, cx| ed.export_svg(cx)),
            (self.t("导出 SPICE"), ".cir · LTspice / ngspice", |ed, cx| ed.export_spice(cx)),
            (self.t("导出 BOM"), ".bom.csv · 物料清单", |ed, cx| ed.export_bom(cx)),
            (self.t("导出网表"), ".znet.json · zhul 仿真网表", |ed, cx| ed.export(cx)),
            (self.t("导出波形 HTML"), ".waves.html · ECharts", |ed, cx| ed.export_waves_html(cx)),
        ];
        let mut col = div().flex().flex_col().py_1();
        for (title, sub, act) in items {
            let sub = self.t(sub);
            col = col.child(
                div()
                    .px_3()
                    .py_1()
                    .flex()
                    .flex_col()
                    .cursor(gpui_kit::CursorStyle::PointingHand)
                    .hover(|s| s.bg(rgb(t::BG3())))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev: &MouseDownEvent, _w, cx| {
                            this.export_open = false;
                            act(this, cx);
                        }),
                    )
                    .child(div().text_size(px(t::fs(t::FS_SM))).text_color(rgb(t::TEXT())).child(title))
                    .child(div().text_size(px(t::fs(t::FS_XS))).text_color(rgb(t::TEXT3())).child(sub)),
            );
        }
        div()
            .absolute()
            .left(px(t::canvas_x().max(12.0)))
            .top(px(t::canvas_y()))
            .w(px(260.0))
            .rounded(px(t::R_MD))
            .bg(rgb(t::BG2()))
            .border_1()
            .border_color(rgb(t::LINE2()))
            .shadow_lg()
            .child(col)
    }
}
