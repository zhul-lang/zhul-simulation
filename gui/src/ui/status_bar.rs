//! 底部状态栏（坐标/缩放/网格/选中/ERC/保存态）。

use crate::prelude::*;

impl Editor {
    pub(crate) fn status_bar(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let hover = self.hover.map(|(x, y)| format!("x {x:.0}  y {y:.0}")).unwrap_or_else(|| "x —  y —".into());
        let is_sim = self.view_mode == crate::app::editor::WorkspaceMode::Simulation;
        let mode_label = if is_sim { self.t("仿真") } else { self.t("原理图") };
        let selected = if !self.selected_nets.is_empty() {
            if self.selected_nets.len() == 1 {
                self.t_fmt("选中连线 {}", &[&self.selected_nets[0].to_string()])
            } else {
                format!("{} {} {}", self.t("选中"), self.selected_nets.len(), self.t("条连线"))
            }
        } else if self.selected.is_empty() {
            self.t("未选中")
        } else if self.selected.len() == 1 {
            self.scene
                .elements
                .get(self.selected[0])
                .map(|e| format!("{} {} · {}", self.t("选中"), e.id, e.component))
                .unwrap_or_else(|| self.t("未选中"))
        } else {
            format!("{} {}", self.t("选中"), self.selected.len())
        };
        div()
            .id("status-bar")
            .role(Role::Status)
            .h(px(t::STATUS_H))
            .w_full()
            .px_3()
            .flex()
            .items_center()
            .justify_between()
            .bg(rgb(t::BG1()))
            .border_t_1()
            .border_color(rgb(t::LINE()))
            .text_size(px(t::fs(t::FS_XS)))
            .text_color(rgb(t::TEXT3()))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .id("status-mode-pill")
                            .role(Role::Button)
                            .aria_label(mode_label.clone())
                            .px_2()
                            .py(px(1.0))
                            .rounded(px(999.0))
                            .bg(rgb(if is_sim { t::ACCENT_SOFT() } else { t::BG2() }))
                            .border_1()
                            .border_color(rgb(if is_sim { t::ACCENT() } else { t::LINE2() }))
                            .text_color(rgb(if is_sim { t::ACCENT() } else { t::TEXT2() }))
                            .cursor(gpui_kit::CursorStyle::PointingHand)
                            .hover(|s| s.bg(rgb(t::BG3())))
                            .on_mouse_down(MouseButton::Left, cx.listener(|this, _ev: &MouseDownEvent, _w, cx| {
                                let next = if this.view_mode == crate::app::editor::WorkspaceMode::Schematic {
                                    crate::app::editor::WorkspaceMode::Simulation
                                } else {
                                    crate::app::editor::WorkspaceMode::Schematic
                                };
                                this.set_view_mode(next, cx);
                            }))
                            .child(mode_label),
                    )
                    .child(hover)
                    .child(
                        div()
                            .id("status-zoom-fit")
                            .role(Role::Button)
                            .aria_label(self.t("适合"))
                            .px_1()
                            .rounded(px(t::R_SM))
                            .cursor(gpui_kit::CursorStyle::PointingHand)
                            .hover(|s| s.bg(rgb(t::BG3())).text_color(rgb(t::TEXT())))
                            .on_mouse_down(MouseButton::Left, cx.listener(|this, _ev: &MouseDownEvent, _w, cx| {
                                this.fit_view(cx);
                            }))
                            .child(format!("{} {:.0}%", self.t("缩放"), self.zoom * 100.0)),
                    )
                    .child(format!("{} {}", self.t("网格"), self.grid()))
                    .child(selected)
                    .child({
                        let issues = self.erc_issues();
                        let errors = issues.iter().filter(|i| i.severity == "error").count();
                        let color = if errors > 0 { t::POWER() } else if issues.is_empty() { t::OK() } else { t::WARN() };
                        let first_at = issues.iter().find_map(|i| i.at.clone());
                        div()
                            .id("status-erc-pill")
                            .role(Role::Button)
                            .px_1()
                            .rounded(px(t::R_SM))
                            .text_color(rgb(color))
                            .cursor(gpui_kit::CursorStyle::PointingHand)
                            .hover(|s| s.bg(rgb(t::BG3())))
                            .on_mouse_down(MouseButton::Left, cx.listener(move |this, _ev: &MouseDownEvent, _w, cx| {
                                this.show_inspector = true;
                                if let Some(ref at) = first_at {
                                    this.goto_erc(at, cx);
                                } else {
                                    cx.notify();
                                }
                            }))
                            .child(format!("ERC {} {}", issues.len(), self.t("项")))
                    })
                    .child({
                        let name = self
                            .scene_path
                            .file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_else(|| self.scene_path.display().to_string());
                        div().text_color(rgb(t::TEXT2())).child(name)
                    }),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_4()
                    .child(if self.trace.samples.is_empty() {
                        self.t("无快照")
                    } else {
                        format!(
                            "{} {}/{} @ {} µs",
                            self.t("样本"),
                            self.sample_idx + 1,
                            self.trace.samples.len(),
                            self.trace.samples.get(self.sample_idx).map(|s| s.t_us).unwrap_or(0)
                        )
                    })
                    .child(crate::i18n::localize(self.settings.lang(), &self.status))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .text_color(rgb(if self.dirty { t::WARN() } else { t::OK() }))
                            .child(div().w(px(6.0)).h(px(6.0)).rounded(px(3.0)).bg(rgb(if self.dirty { t::WARN() } else { t::OK() })))
                            .child(if self.dirty { self.t("未保存") } else { self.t("已保存") }),
                    ),
            )
    }
}
