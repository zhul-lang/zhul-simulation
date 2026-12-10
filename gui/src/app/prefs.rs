//! 个性化：界面文案翻译、主题、语言、字号。
//!
//! 从 `state.rs` 按职责拆出（行为不变，测试守护）。

use crate::app::events::EditorEvent;
use crate::prelude::*;

impl Editor {
    /// 界面文案（跟随语言设置；中文原文即 key）。
    pub(crate) fn t(&self, zh: &'static str) -> String {
        crate::i18n::t(self.settings.lang(), zh)
    }

    /// 动态状态文案：先按中文原文拼好整句，再整句过 `localize`（精确命中优先，
    /// 否则走 `MESSAGE_PHRASES` 短语替换）。用于形如 "选中连线 {net}" 这类
    /// 静态文案 + 动态参数拼接的场景。
    #[allow(dead_code)]
    pub(crate) fn t_fmt(&self, zh_template: &str, args: &[&str]) -> String {
        let mut zh = zh_template.to_string();
        for a in args {
            zh = zh.replacen("{}", a, 1);
        }
        crate::i18n::localize(self.settings.lang(), &zh)
    }

    #[allow(dead_code)]
    pub(crate) fn set_theme(&mut self, kind: crate::theme::ThemeKind, cx: &mut Context<Self>) {
        self.settings.set_theme(kind);
        crate::theme::set_kind(kind);
        crate::app::settings::save(&self.settings);
        self.status = self.t("主题已切换");
        cx.emit(EditorEvent::Status(self.status.clone()));
        #[cfg(target_os = "macos")]
        crate::app::native_menu::install(cx);
        cx.notify();
    }

    #[allow(dead_code)]
    pub(crate) fn set_lang(&mut self, lang: crate::app::settings::Lang, cx: &mut Context<Self>) {
        self.settings.set_lang(lang);
        crate::app::settings::save(&self.settings);
        self.status = self.t("语言已切换");
        cx.emit(EditorEvent::Status(self.status.clone()));
        #[cfg(target_os = "macos")]
        crate::app::native_menu::install(cx);
        cx.notify();
    }

    #[allow(dead_code)]
    pub(crate) fn set_font_scale(&mut self, scale: f32, cx: &mut Context<Self>) {
        self.settings.font_scale = scale;
        crate::theme::set_font_scale(scale);
        crate::app::settings::save(&self.settings);
        cx.notify();
    }
}
