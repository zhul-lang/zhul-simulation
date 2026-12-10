//! 工具栏（工具选择 / 撤销重做 / 保存 / 导出 / 缩放）。

use crate::app::types::Tool;
use crate::prelude::*;

impl Editor {
    pub(crate) fn toolbar(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let zoom = self.zoom;
        div()
            .h(px(t::TOOLBAR_H))
            .w_full()
            .px_3()
            .flex()
            .items_center()
            .justify_between()
            .bg(rgb(t::BG0()))
            .border_b_1()
            .border_color(rgb(t::LINE()))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(self.tool_button(self.t("选择"), gpui_kit::assets::IconName::MousePointer2, Tool::Select, cx))
                    .child(self.tool_button(self.t("放置"), gpui_kit::assets::IconName::Plus, Tool::Place, cx))
                    .child(self.tool_button(self.t("连线"), gpui_kit::assets::IconName::Cable, Tool::Wire, cx))
                    .child(self.tool_button(self.t("平移"), gpui_kit::assets::IconName::Move, Tool::Pan, cx))
                    .child(div().w(px(1.0)).h(px(18.0)).bg(rgb(t::LINE2())).mx_1())
                    .child(self.action_button(self.t("撤销"), Some(gpui_kit::assets::IconName::Undo2), cx, |this, cx| this.undo(cx)))
                    .child(self.action_button(self.t("重做"), Some(gpui_kit::assets::IconName::Redo2), cx, |this, cx| this.redo(cx)))
                    .child(self.action_button(self.t("旋转"), Some(gpui_kit::assets::IconName::RotateCw), cx, |this, cx| this.rotate_selected(cx)))
                    .child(self.action_button(self.t("删除"), Some(gpui_kit::assets::IconName::Trash), cx, |this, cx| this.delete_selected(cx)))
                    .child(div().w(px(1.0)).h(px(18.0)).bg(rgb(t::LINE2())).mx_1())
                    .child(self.action_button(self.t("保存"), Some(gpui_kit::assets::IconName::Save), cx, |this, cx| this.save(cx)))
                    .child(self.action_button(self.t("导出网表"), Some(gpui_kit::assets::IconName::FileText), cx, |this, cx| this.export(cx))),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(self.action_button(self.t("−"), Some(gpui_kit::assets::IconName::ZoomOut), cx, |this, cx| {
                        this.zoom = (this.zoom / 1.25).max(0.2);
                        cx.notify();
                    }))
                    .child(div().px_2().text_size(px(t::fs(t::FS_SM))).text_color(rgb(t::TEXT2())).child(format!("{:.0}%", zoom * 100.0)))
                    .child(self.action_button(self.t("+"), Some(gpui_kit::assets::IconName::ZoomIn), cx, |this, cx| {
                        this.zoom = (this.zoom * 1.25).min(6.0);
                        cx.notify();
                    }))
                    .child(self.action_button(self.t("适合"), Some(gpui_kit::assets::IconName::Ruler), cx, |this, cx| this.fit_view(cx))),
            )
    }


}
