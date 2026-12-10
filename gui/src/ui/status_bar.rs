//! 底部状态栏（坐标/缩放/网格/选中/ERC/保存态）。

use crate::prelude::*;

impl Editor {
    pub(crate) fn status_bar(&mut self) -> impl IntoElement {
        let hover = self.hover.map(|(x, y)| format!("x {x:.0}  y {y:.0}")).unwrap_or_else(|| "x —  y —".into());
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
                    .gap_4()
                    .child(hover)
                    .child(format!("{} {:.0}%", self.t("缩放"), self.zoom * 100.0))
                    .child(format!("{} {}", self.t("网格"), self.grid()))
                    .child(selected)
                    .child({
                        let issues = self.erc_issues();
                        let errors = issues.iter().filter(|i| i.severity == "error").count();
                        let color = if errors > 0 { t::POWER() } else if issues.is_empty() { t::OK() } else { t::WARN() };
                        div().text_color(rgb(color)).child(format!("ERC {} {}", issues.len(), self.t("项")))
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
                    .child(
                        self.ui
                            .events
                            .last()
                            .map(|e| format!("{} {}", self.t("事件:"), e.label_lang(self.settings.lang())))
                            .unwrap_or_else(|| format!("{} —", self.t("事件:"))),
                    )
                    .child(crate::i18n::localize(self.settings.lang(), &self.status))
                    .child(if self.dirty { self.t("未保存") } else { self.t("已保存") }),
            )
    }
}
