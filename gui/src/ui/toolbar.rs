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
                    .child(self.action_button(self.t("导出网表"), Some(gpui_kit::assets::IconName::FileText), cx, |this, cx| this.export(cx)))
                    .child(div().w(px(1.0)).h(px(18.0)).bg(rgb(t::LINE2())).mx_1())
                    .child(self.action_button(self.t("示例"), Some(gpui_kit::assets::IconName::FolderOpen), cx, |this, cx| {
                        this.examples_open = !this.examples_open;
                        cx.notify();
                    })),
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

    pub(crate) fn examples_dropdown(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        const EXAMPLES: &[(&str, &str, &str)] = &[
            ("STM32 流水灯", "examples/stm32-chaser/circuit.zsch.json", "STM32F103C8T6 · 4×LED · main.zl + app.hex"),
            ("STM32 + SSD1306 OLED", "examples/stm32-ssd1306/circuit.zsch.json", "STM32F103C8T6 · I²C · main.zl + app.hex"),
            ("ESP32-S3 GPIO45 闪烁", "examples/esp32s3-blink/circuit.zsch.json", "ESP32-S3 · Xtensa · main.zl + app.hex"),
            ("AVR ADC 采样", "examples/avr-adc/circuit.zsch.json", "ATmega328P · RC + ADC0 · main.zl + adc.hex"),
            ("8051 基础 LED", "gui/scenes/led.zsch.json", "STC8H8K64U · GPIO · led.zsch.json"),
        ];
        let mut col = div().flex().flex_col().py_1();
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
            .left(px(540.0))
            .top(px(t::CANVAS_Y))
            .w(px(290.0))
            .rounded(px(t::R_MD))
            .bg(rgb(t::BG2()))
            .border_1()
            .border_color(rgb(t::LINE2()))
            .shadow_lg()
            .child(col)
    }
}
