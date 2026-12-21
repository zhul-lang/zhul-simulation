//! 顶部工具栏（Header）：
//! - 四视图图标分段切换器（原理图 `Cmd+1` / 仿真 `Cmd+2` / PCB `Cmd+3` / 3D `Cmd+4`）
//! - 上下文感知工具区（按视图模式仅展示当前相关操作，彻底避免窄屏溢出）
//! - 全部图标按钮均配备无障碍 `aria_label` 与原生悬停 Tooltip（含快捷键提示）

use gpui_kit::assets::IconName;

use crate::app::editor::WorkspaceMode;
use crate::app::types::Tool;
use crate::prelude::*;

/// 顶部 Header 悬停提示（无障碍 Tooltip）。
struct HeaderTooltip {
    text: String,
}

impl gpui_kit::Render for HeaderTooltip {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .px_2()
            .py(px(3.0))
            .rounded(px(t::R_SM))
            .bg(rgb(t::BG2()))
            .border_1()
            .border_color(rgb(t::LINE2()))
            .shadow_md()
            .text_size(px(t::fs(t::FS_XS)))
            .text_color(rgb(t::TEXT()))
            .child(self.text.clone())
    }
}

impl Editor {
    pub(crate) fn toolbar(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let mode = self.view_mode;
        let zoom = self.zoom;
        let is_sch_or_sim = matches!(mode, WorkspaceMode::Schematic | WorkspaceMode::Simulation);

        let sep = || div().w(px(1.0)).h(px(16.0)).bg(rgb(t::LINE2())).mx(px(3.0)).flex_shrink_0();

        let mut left = div()
            .flex()
            .items_center()
            .gap(px(3.0))
            .flex_shrink_0()
            // 1. 四视图图标分段切换器（极简紧凑，悬停显示完整名称与快捷键）
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(2.0))
                    .p(px(2.0))
                    .rounded(px(t::R_MD))
                    .bg(rgb(t::BG2()))
                    .border_1()
                    .border_color(rgb(t::LINE()))
                    .child(self.hdr_mode_btn(
                        "mode-sch",
                        IconName::Workflow,
                        format!("{} (Cmd+1)", self.t("原理图")),
                        mode == WorkspaceMode::Schematic,
                        cx,
                        |this, cx| this.set_view_mode(WorkspaceMode::Schematic, cx),
                    ))
                    .child(self.hdr_mode_btn(
                        "mode-sim",
                        IconName::Activity,
                        format!("{} (Cmd+2)", self.t("仿真")),
                        mode == WorkspaceMode::Simulation,
                        cx,
                        |this, cx| this.set_view_mode(WorkspaceMode::Simulation, cx),
                    ))
                    .child(self.hdr_mode_btn(
                        "mode-pcb",
                        IconName::CircuitBoard,
                        format!("{} (Cmd+3)", self.t("PCB")),
                        mode == WorkspaceMode::Pcb,
                        cx,
                        |this, cx| this.set_view_mode(WorkspaceMode::Pcb, cx),
                    ))
                    .child(self.hdr_mode_btn(
                        "mode-3d",
                        IconName::Box,
                        format!("{} (Cmd+4)", self.t("3D")),
                        mode == WorkspaceMode::View3D,
                        cx,
                        |this, cx| this.set_view_mode(WorkspaceMode::View3D, cx),
                    )),
            );

        // 2. 按当前视图模式展示对应上下文工具组（绝不堆砌无关按钮）
        match mode {
            WorkspaceMode::Schematic | WorkspaceMode::Simulation => {
                left = left
                    .child(sep())
                    .child(self.hdr_icon_btn(
                        "tool-select",
                        IconName::MousePointer2,
                        format!("{} (V)", self.t("选择")),
                        self.tool == Tool::Select,
                        false,
                        cx,
                        |this, cx| {
                            this.tool = Tool::Select;
                            cx.notify();
                        },
                    ))
                    .child(self.hdr_icon_btn(
                        "tool-place",
                        IconName::Plus,
                        self.t("放置"),
                        self.tool == Tool::Place,
                        false,
                        cx,
                        |this, cx| {
                            this.tool = Tool::Place;
                            cx.notify();
                        },
                    ))
                    .child(self.hdr_icon_btn(
                        "tool-wire",
                        IconName::Cable,
                        format!("{} (W)", self.t("连线")),
                        self.tool == Tool::Wire,
                        false,
                        cx,
                        |this, cx| {
                            this.tool = Tool::Wire;
                            cx.notify();
                        },
                    ))
                    .child(self.hdr_icon_btn(
                        "tool-net-label",
                        IconName::Tag,
                        format!("{} (L)", self.t("无线标签")),
                        self.tool == Tool::NetLabel,
                        false,
                        cx,
                        |this, cx| {
                            this.tool = if this.tool == Tool::NetLabel { Tool::Select } else { Tool::NetLabel };
                            if this.tool == Tool::NetLabel {
                                this.show_toast(this.t("无线标签：点击引脚定义网名，同名自动无线连通（Esc 退出）"), t::ACCENT(), cx);
                            }
                            cx.notify();
                        },
                    ))
                    .child(self.hdr_icon_btn(
                        "tool-pan",
                        IconName::Move,
                        self.t("平移"),
                        self.tool == Tool::Pan,
                        false,
                        cx,
                        |this, cx| {
                            this.tool = Tool::Pan;
                            cx.notify();
                        },
                    ))
                    .child(self.hdr_icon_btn(
                        "act-text",
                        IconName::FileText,
                        format!("{} (T)", self.t("文本")),
                        false,
                        false,
                        cx,
                        |this, cx| {
                            let at = this.hover.unwrap_or_else(|| {
                                this.s2w((Self::content_x() + t::canvas_w() * 0.5, Self::content_y() + t::canvas_h() * 0.5))
                            });
                            this.add_text_item(at, cx);
                        },
                    ))
                    .child(self.hdr_icon_btn(
                        "act-module",
                        IconName::Square,
                        format!("{} (B)", self.t("手绘模块框")),
                        self.tool == Tool::ModuleBox,
                        false,
                        cx,
                        |this, cx| {
                            this.tool = if this.tool == Tool::ModuleBox { Tool::Select } else { Tool::ModuleBox };
                            if this.tool == Tool::ModuleBox {
                                this.show_toast(this.t("手绘模块框：左键在画布拖拽拉框（Esc 退出）"), t::ACCENT(), cx);
                            }
                            cx.notify();
                        },
                    ))
                    .child(sep())
                    .child(self.hdr_icon_btn(
                        "act-undo",
                        IconName::Undo2,
                        format!("{} (Cmd+Z)", self.t("撤销")),
                        false,
                        false,
                        cx,
                        |this, cx| this.undo(cx),
                    ))
                    .child(self.hdr_icon_btn(
                        "act-redo",
                        IconName::Redo2,
                        format!("{} (Cmd+Shift+Z)", self.t("重做")),
                        false,
                        false,
                        cx,
                        |this, cx| this.redo(cx),
                    ))
                    .child(self.hdr_icon_btn(
                        "act-rotate",
                        IconName::RotateCw,
                        format!("{} (R)", self.t("旋转")),
                        false,
                        false,
                        cx,
                        |this, cx| this.rotate_selected(cx),
                    ))
                    .child(self.hdr_icon_btn(
                        "act-del",
                        IconName::Trash,
                        format!("{} (Del)", self.t("删除")),
                        false,
                        false,
                        cx,
                        |this, cx| this.delete_selected(cx),
                    ))
                    .child(sep())
                    .child(self.hdr_icon_btn(
                        "act-save",
                        IconName::Save,
                        format!("{} (Cmd+S)", self.t("保存")),
                        false,
                        false,
                        cx,
                        |this, cx| this.save(cx),
                    ))
                    .child(self.hdr_icon_btn(
                        "act-export",
                        IconName::Download,
                        self.t("导出"),
                        self.export_open,
                        false,
                        cx,
                        |this, cx| {
                            this.export_open = !this.export_open;
                            this.examples_open = false;
                            cx.notify();
                        },
                    ))
                    .child(self.hdr_icon_btn(
                        "act-proj",
                        IconName::FolderOpen,
                        self.t("项目"),
                        self.examples_open,
                        false,
                        cx,
                        |this, cx| {
                            this.examples_open = !this.examples_open;
                            this.export_open = false;
                            cx.notify();
                        },
                    ));

                if mode == WorkspaceMode::Simulation {
                    let rec_tip = if self.scenario.recording {
                        self.t("停止录制")
                    } else {
                        self.t("录制剧本")
                    };
                    let rec_icon = if self.scenario.recording { IconName::Square } else { IconName::CircleDot };
                    let replay_tip = format!("{} ({})", self.t("回放剧本"), self.scenario.steps.len());
                    left = left
                        .child(sep())
                        .child(self.hdr_icon_btn(
                            "sim-rec",
                            rec_icon,
                            rec_tip,
                            self.scenario.recording,
                            self.scenario.recording,
                            cx,
                            |this, cx| this.toggle_scenario_record(cx),
                        ))
                        .child(self.hdr_icon_btn(
                            "sim-replay",
                            IconName::Play,
                            replay_tip,
                            false,
                            !self.scenario.steps.is_empty(),
                            cx,
                            |this, cx| this.replay_scenario(cx),
                        ))
                        .child(self.hdr_icon_btn(
                            "sim-load-scen",
                            IconName::Upload,
                            self.t("加载剧本"),
                            false,
                            false,
                            cx,
                            |this, cx| this.pick_scenario_json(cx),
                        ))
                        .when(!self.scenario.steps.is_empty(), |d| {
                            d.child(self.hdr_icon_btn(
                                "sim-save-scen",
                                IconName::Save,
                                self.t("保存剧本"),
                                false,
                                false,
                                cx,
                                |this, cx| this.save_scenario_json(cx),
                            ))
                        });
                }
            }
            WorkspaceMode::Pcb => {
                left = left
                    .child(sep())
                    .child(self.hdr_icon_btn(
                        "pcb-sync",
                        IconName::RefreshCw,
                        self.t("同步原理图"),
                        false,
                        false,
                        cx,
                        |this, cx| this.sync_pcb_from_schematic(cx),
                    ))
                    .child(self.hdr_pill_btn(
                        "pcb-route-manual",
                        IconName::GitCommitHorizontal,
                        self.t("手动走线"),
                        self.pcb.routing_mode,
                        cx,
                        |this, cx| this.pcb_toggle_route_mode(cx),
                    ))
                    .child(self.hdr_icon_btn(
                        "pcb-measure",
                        IconName::Ruler,
                        format!("{} (M)", self.t("测距尺")),
                        self.pcb.measure_mode,
                        false,
                        cx,
                        |this, cx| this.pcb_toggle_measure(cx),
                    ))
                    .child(self.hdr_icon_btn(
                        "pcb-outline-edit",
                        IconName::Pentagon,
                        format!("{} (E)", self.t("编辑板框")),
                        self.pcb.outline_edit_mode,
                        false,
                        cx,
                        |this, cx| this.pcb_toggle_outline_edit(cx),
                    ))
                    .child(self.hdr_icon_btn(
                        "pcb-cutout-draw",
                        IconName::Scissors,
                        format!("{} (K)", self.t("画镂空槽")),
                        self.pcb.cutout_draw_mode,
                        false,
                        cx,
                        |this, cx| this.pcb_toggle_cutout_draw(cx),
                    ))
                    .child(self.hdr_icon_btn(
                        "pcb-solo-layer",
                        IconName::Layers,
                        format!("{} (Shift+S)", self.t("单层独显")),
                        self.pcb.solo_layer,
                        false,
                        cx,
                        |this, cx| this.pcb_toggle_solo_layer(cx),
                    ))
                    .child(self.hdr_icon_btn(
                        "pcb-flip-view",
                        IconName::FlipHorizontal2,
                        format!("{} (Shift+F)", self.t("翻转背面")),
                        self.pcb.flip_view,
                        false,
                        cx,
                        |this, cx| this.pcb_toggle_flip_view(cx),
                    ))
                    .child(self.hdr_pill_btn(
                        "pcb-autoplace",
                        IconName::LayoutGrid,
                        self.t("自动排版"),
                        false,
                        cx,
                        |this, cx| this.run_pcb_autoplace(true, cx),
                    ))
                    .child(self.hdr_pill_btn(
                        "pcb-autoroute",
                        IconName::WandSparkles,
                        self.t("自动布线"),
                        true,
                        cx,
                        |this, cx| this.run_pcb_autoroute(cx),
                    ))
                    .child(self.hdr_icon_btn(
                        "pcb-clear",
                        IconName::Eraser,
                        self.t("清除走线"),
                        false,
                        false,
                        cx,
                        |this, cx| this.clear_pcb_tracks(cx),
                    ))
                    .child(self.hdr_icon_btn(
                        "pcb-drc",
                        IconName::ShieldCheck,
                        self.t("PCB DRC"),
                        false,
                        false,
                        cx,
                        |this, cx| this.run_pcb_drc(cx),
                    ))
                    .child(sep())
                    .child(self.hdr_icon_btn(
                        "pcb-export",
                        IconName::Download,
                        self.t("导出 / 下载"),
                        self.export_open,
                        false,
                        cx,
                        |this, cx| {
                            this.export_open = !this.export_open;
                            cx.notify();
                        },
                    ));
            }
            WorkspaceMode::View3D => {
                let cur_mask = self.pcb.solder_mask;
                left = left
                    .child(sep())
                    .child(self.hdr_icon_btn(
                        "v3d-sync",
                        IconName::RefreshCw,
                        self.t("同步原理图"),
                        false,
                        false,
                        cx,
                        |this, cx| this.sync_pcb_from_schematic(cx),
                    ))
                    .child(sep())
                    .child(self.hdr_swatch_btn("mask-green", 0x16a34a, self.t("绿油"), cur_mask == 0x14532d, cx, |this, cx| {
                        this.pcb.solder_mask = 0x14532d;
                        cx.notify();
                    }))
                    .child(self.hdr_swatch_btn("mask-black", 0x1f2937, self.t("黑油"), cur_mask == 0x111827, cx, |this, cx| {
                        this.pcb.solder_mask = 0x111827;
                        cx.notify();
                    }))
                    .child(self.hdr_swatch_btn("mask-blue", 0x2563eb, self.t("蓝油"), cur_mask == 0x1e3a8a, cx, |this, cx| {
                        this.pcb.solder_mask = 0x1e3a8a;
                        cx.notify();
                    }))
                    .child(self.hdr_swatch_btn("mask-red", 0xdc2626, self.t("红油"), cur_mask == 0x7f1d1d, cx, |this, cx| {
                        this.pcb.solder_mask = 0x7f1d1d;
                        cx.notify();
                    }))
                    .child(sep())
                    .child(self.hdr_icon_btn(
                        "v3d-iso",
                        IconName::Box,
                        self.t("等轴测"),
                        false,
                        false,
                        cx,
                        |this, cx| {
                            this.pcb.yaw = -0.55;
                            this.pcb.pitch = 0.72;
                            cx.notify();
                        },
                    ))
                    .child(self.hdr_icon_btn(
                        "v3d-top",
                        IconName::Compass,
                        self.t("正面"),
                        false,
                        false,
                        cx,
                        |this, cx| {
                            this.pcb.yaw = 0.0;
                            this.pcb.pitch = 0.02;
                            cx.notify();
                        },
                    ))
                    .child(self.hdr_icon_btn(
                        "v3d-bottom",
                        IconName::Layers,
                        self.t("背面"),
                        false,
                        false,
                        cx,
                        |this, cx| {
                            this.pcb.yaw = 0.0;
                            this.pcb.pitch = std::f32::consts::PI - 0.02;
                            cx.notify();
                        },
                    ))
                    .child(self.hdr_icon_btn(
                        "v3d-side",
                        IconName::Eye,
                        self.t("侧面"),
                        false,
                        false,
                        cx,
                        |this, cx| {
                            this.pcb.yaw = 0.0;
                            this.pcb.pitch = std::f32::consts::FRAC_PI_2;
                            cx.notify();
                        },
                    ))
                    .child(sep())
                    .child(self.hdr_icon_btn(
                        "v3d-xray",
                        IconName::Layers,
                        format!("{} (X)", self.t("X 光透视")),
                        self.pcb.xray_3d,
                        false,
                        cx,
                        |this, cx| this.pcb_toggle_xray_3d(cx),
                    ))
                    .child(self.hdr_icon_btn(
                        "v3d-export",
                        IconName::Download,
                        self.t("导出 3D / 制造包"),
                        self.export_open,
                        false,
                        cx,
                        |this, cx| {
                            this.export_open = !this.export_open;
                            cx.notify();
                        },
                    ));
            }
        }

        if let Some((idx, name)) = self.fw_updated.clone() {
            left = left.child(self.hdr_pill_btn(
                "fw-reload",
                IconName::RefreshCw,
                format!("{} {name}", self.t("重跑新固件")),
                true,
                cx,
                move |this, cx| {
                    this.fw_updated = None;
                    this.run_mcu_firmware(idx, cx);
                },
            ));
        }

        // 3. 右侧面板开关与缩放控制（全部图标化 + 无障碍 Tooltip，绝不溢出）
        let mut right = div().flex().items_center().gap(px(3.0)).flex_shrink_0();
        if is_sch_or_sim {
            right = right
                .child(self.hdr_icon_btn(
                    "panel-lib",
                    IconName::PanelLeft,
                    format!("{} (Cmd+B)", self.t("器件库")),
                    self.show_library,
                    false,
                    cx,
                    |this, cx| this.toggle_library(cx),
                ))
                .child(self.hdr_icon_btn(
                    "panel-insp",
                    IconName::PanelRight,
                    format!("{} (Cmd+I)", self.t("属性")),
                    self.show_inspector,
                    false,
                    cx,
                    |this, cx| this.toggle_inspector(cx),
                ))
                .when(mode == WorkspaceMode::Simulation, |d| {
                    d.child(self.hdr_icon_btn(
                        "panel-waves",
                        IconName::AudioWaveform,
                        format!("{} (Cmd+J)", self.t("波形")),
                        self.wave_panel,
                        false,
                        cx,
                        |this, cx| this.toggle_waves(cx),
                    ))
                    .child(self.hdr_icon_btn(
                        "panel-tl",
                        IconName::Clock,
                        self.t("时间轴"),
                        self.show_timeline,
                        false,
                        cx,
                        |this, cx| this.toggle_timeline(cx),
                    ))
                })
                .child(self.hdr_icon_btn(
                    "panel-zen",
                    IconName::Maximize2,
                    self.t("专注"),
                    self.zen_saved.is_some(),
                    false,
                    cx,
                    |this, cx| this.toggle_zen(cx),
                ))
                .child(sep())
                .child(self.hdr_icon_btn(
                    "zoom-out",
                    IconName::ZoomOut,
                    format!("{} (Cmd+-)", self.t("缩小")),
                    false,
                    false,
                    cx,
                    |this, cx| {
                        let tz = (this.zoom / 1.25).max(0.2);
                        this.animate_view_to(this.cam, tz, cx);
                    },
                ))
                .child(
                    div()
                        .w(px(38.0))
                        .flex()
                        .justify_center()
                        .flex_shrink_0()
                        .text_size(px(t::fs(t::FS_XS)))
                        .text_color(rgb(t::TEXT2()))
                        .child(format!("{:.0}%", zoom * 100.0)),
                )
                .child(self.hdr_icon_btn(
                    "zoom-in",
                    IconName::ZoomIn,
                    format!("{} (Cmd++)", self.t("放大")),
                    false,
                    false,
                    cx,
                    |this, cx| {
                        let tz = (this.zoom * 1.25).min(6.0);
                        this.animate_view_to(this.cam, tz, cx);
                    },
                ))
                .child(self.hdr_icon_btn(
                    "zoom-fit",
                    IconName::Ruler,
                    format!("{} (Cmd+0)", self.t("适合")),
                    false,
                    false,
                    cx,
                    |this, cx| this.fit_view(cx),
                ));
        }

        if !is_sch_or_sim {
            right = right.child(self.hdr_icon_btn(
                "panel-insp-pcb",
                IconName::PanelRight,
                format!("{} (Cmd+I)", self.t("属性")),
                self.show_inspector,
                false,
                cx,
                |this, cx| this.toggle_inspector(cx),
            ));
        }

        div()
            .id("main-toolbar")
            .role(Role::Toolbar)
            .aria_label(self.t("主工具栏"))
            .h(px(t::TOOLBAR_H))
            .w_full()
            .px_2()
            .overflow_hidden()
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .bg(rgb(t::BG0()))
            .border_b_1()
            .border_color(rgb(t::LINE()))
            .child(left)
            .child(right)
    }

    fn hdr_mode_btn(
        &self,
        id: &str,
        icon: IconName,
        tip: String,
        active: bool,
        cx: &mut Context<Self>,
        action: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> impl IntoElement {
        let tip_c = tip.clone();
        div()
            .id(ElementId::Name(SharedString::from(format!("hdr-{id}"))))
            .role(Role::Button)
            .aria_label(tip.clone())
            .tooltip(move |_, cx| cx.new(|_| HeaderTooltip { text: tip_c.clone() }).into())
            .w(px(28.0))
            .h(px(22.0))
            .rounded(px(t::R_SM))
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(14.0))
            .text_color(rgb(if active { t::ACCENT() } else { t::TEXT2() }))
            .bg(rgb(if active { t::BG0() } else { t::BG2() }))
            .border_1()
            .border_color(rgb(if active { t::ACCENT() } else { t::BG2() }))
            .cursor_pointer()
            .hover(|s| s.bg(rgb(t::BG3())).text_color(rgb(t::TEXT())))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _ev: &MouseDownEvent, _w, cx| {
                    this.ui.menu = None;
                    action(this, cx);
                }),
            )
            .child(icon)
    }

    fn hdr_icon_btn(
        &self,
        id: &str,
        icon: IconName,
        tip: String,
        active: bool,
        accent: bool,
        cx: &mut Context<Self>,
        action: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> impl IntoElement {
        let tip_c = tip.clone();
        let fg = if accent {
            t::ACCENT()
        } else if active {
            t::TEXT()
        } else {
            t::TEXT2()
        };
        let bg = if active { t::ACCENT_SOFT() } else { t::BG0() };
        let bd = if active { t::ACCENT() } else { t::BG0() };
        div()
            .id(ElementId::Name(SharedString::from(format!("hdr-{id}"))))
            .role(Role::Button)
            .aria_label(tip.clone())
            .tooltip(move |_, cx| cx.new(|_| HeaderTooltip { text: tip_c.clone() }).into())
            .w(px(26.0))
            .h(px(26.0))
            .flex_shrink_0()
            .rounded(px(t::R_SM))
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(14.0))
            .text_color(rgb(fg))
            .bg(rgb(bg))
            .border_1()
            .border_color(rgb(bd))
            .cursor_pointer()
            .hover(|s| s.bg(rgb(t::BG2())).border_color(rgb(t::LINE())).text_color(rgb(t::TEXT())))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _ev: &MouseDownEvent, _w, cx| {
                    this.ui.menu = None;
                    action(this, cx);
                }),
            )
            .child(icon)
    }

    fn hdr_pill_btn(
        &self,
        id: &str,
        icon: IconName,
        label: String,
        accent: bool,
        cx: &mut Context<Self>,
        action: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> impl IntoElement {
        let tip_c = label.clone();
        div()
            .id(ElementId::Name(SharedString::from(format!("hdr-{id}"))))
            .role(Role::Button)
            .aria_label(label.clone())
            .tooltip(move |_, cx| cx.new(|_| HeaderTooltip { text: tip_c.clone() }).into())
            .h(px(26.0))
            .px_2()
            .flex_shrink_0()
            .whitespace_nowrap()
            .rounded(px(t::R_SM))
            .flex()
            .items_center()
            .gap_1()
            .text_size(px(t::fs(t::FS_XS)))
            .text_color(rgb(if accent { t::ACCENT() } else { t::TEXT() }))
            .bg(rgb(if accent { t::ACCENT_SOFT() } else { t::BG2() }))
            .border_1()
            .border_color(rgb(if accent { t::ACCENT() } else { t::LINE() }))
            .cursor_pointer()
            .hover(|s| s.bg(rgb(t::BG3())))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _ev: &MouseDownEvent, _w, cx| {
                    this.ui.menu = None;
                    action(this, cx);
                }),
            )
            .child(div().text_size(px(13.0)).child(icon))
            .child(label)
    }

    fn hdr_swatch_btn(
        &self,
        id: &str,
        swatch_rgb: u32,
        tip: String,
        active: bool,
        cx: &mut Context<Self>,
        action: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> impl IntoElement {
        let tip_c = tip.clone();
        div()
            .id(ElementId::Name(SharedString::from(format!("hdr-{id}"))))
            .role(Role::Button)
            .aria_label(tip.clone())
            .tooltip(move |_, cx| cx.new(|_| HeaderTooltip { text: tip_c.clone() }).into())
            .w(px(24.0))
            .h(px(24.0))
            .rounded(px(t::R_SM))
            .flex()
            .items_center()
            .justify_center()
            .bg(rgb(if active { t::BG3() } else { t::BG0() }))
            .border_1()
            .border_color(rgb(if active { t::ACCENT() } else { t::LINE() }))
            .cursor_pointer()
            .hover(|s| s.bg(rgb(t::BG2())))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _ev: &MouseDownEvent, _w, cx| {
                    this.ui.menu = None;
                    action(this, cx);
                }),
            )
            .child(div().w(px(12.0)).h(px(12.0)).rounded_full().bg(rgb(swatch_rgb)))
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
        let items: Vec<(String, &'static str, Act)> = if matches!(
            self.view_mode,
            crate::app::editor::WorkspaceMode::Pcb | crate::app::editor::WorkspaceMode::View3D
        ) {
            vec![
                (self.t("导出制造包 (Gerber/BOM/CPL)"), ".zip · 嘉立创打样生产包", |ed, cx| ed.export_pcb_manufacturing_prompt(cx)),
                (self.t("导出 3D 模型 (glTF 2.0)"), ".gltf · 带材质单文件 (Blender/Web)", |ed, cx| ed.export_pcb_3d_gltf(cx)),
                (self.t("导出 3D 模型 (STL)"), ".stl · 3D 打印 / 结构件", |ed, cx| ed.export_pcb_3d_stl(cx)),
                (self.t("导出 3D 模型 (OBJ + MTL)"), ".obj · 含材质库 (Maya/Rhino)", |ed, cx| ed.export_pcb_3d_obj(cx)),
                (self.t("导出 3D 模型 (STEP)"), ".step · SolidWorks / Fusion 360", |ed, cx| ed.export_pcb_3d_step(cx)),
                (self.t("导出 3D 模型 (PLY)"), ".ply · 彩色三角网格", |ed, cx| ed.export_pcb_3d_ply(cx)),
                (self.t("另存 PCB 工程"), ".zpcb.json · 完整 PCB 工程", |ed, cx| ed.export_pcb_zpcb_as(cx)),
            ]
        } else {
            vec![
                (self.t("导出 PDF"), ".pdf · 矢量打印原理图", |ed, cx| ed.export_pdf(cx)),
                (self.t("导出 KiCad"), ".kicad_sch · KiCad 7/8/9", |ed, cx| ed.export_kicad(cx)),
                (self.t("导出立创EDA"), ".easyeda.json · EasyEDA", |ed, cx| ed.export_easyeda(cx)),
                (self.t("导出 SVG"), ".svg · 矢量图形", |ed, cx| ed.export_svg(cx)),
                (self.t("导出 SPICE"), ".cir · LTspice / ngspice", |ed, cx| ed.export_spice(cx)),
                (self.t("导出 BOM"), ".bom.csv · 物料清单", |ed, cx| ed.export_bom(cx)),
                (self.t("导出网表"), ".znet.json · zhul 仿真网表", |ed, cx| ed.export(cx)),
                (self.t("导出波形 HTML"), ".waves.html · ECharts", |ed, cx| ed.export_waves_html(cx)),
            ]
        };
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
