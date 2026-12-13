//! 用户个性化设置：主题 / 语言 / 字号缩放，持久化到用户配置目录。

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::theme::ThemeKind;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Lang {
    #[default]
    Zh,
    ZhTw,
    En,
    Ja,
    Ko,
    De,
    Fr,
    Es,
}

#[allow(dead_code)]
impl Lang {
    pub const ALL: &'static [Lang] = &[
        Lang::Zh,
        Lang::ZhTw,
        Lang::En,
        Lang::Ja,
        Lang::Ko,
        Lang::De,
        Lang::Fr,
        Lang::Es,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Lang::Zh => "简体中文",
            Lang::ZhTw => "繁體中文",
            Lang::En => "English",
            Lang::Ja => "日本語",
            Lang::Ko => "한국어",
            Lang::De => "Deutsch",
            Lang::Fr => "Français",
            Lang::Es => "Español",
        }
    }
    pub fn code(self) -> &'static str {
        match self {
            Lang::Zh => "zh",
            Lang::ZhTw => "zh-TW",
            Lang::En => "en",
            Lang::Ja => "ja",
            Lang::Ko => "ko",
            Lang::De => "de",
            Lang::Fr => "fr",
            Lang::Es => "es",
        }
    }
    pub fn from_code(s: &str) -> Self {
        match s.to_ascii_lowercase().as_str() {
            "zh-tw" | "zh_tw" | "tw" | "hant" => Lang::ZhTw,
            "en" | "en-us" | "en-gb" => Lang::En,
            "ja" | "jp" => Lang::Ja,
            "ko" | "kr" => Lang::Ko,
            "de" => Lang::De,
            "fr" => Lang::Fr,
            "es" => Lang::Es,
            _ => Lang::Zh,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: ThemeSerde,
    pub lang: LangSerde,
    pub font_scale: f32,
    /// 最近打开的项目场景路径（最新在前，最多保留 8 条）。
    #[serde(default)]
    pub recent_projects: Vec<String>,
    /// 上次使用的仿真时长（毫秒）与步长（微秒）。
    #[serde(default = "default_sim_duration_ms")]
    pub sim_duration_ms: u64,
    #[serde(default = "default_sim_step_us")]
    pub sim_step_us: u64,
    /// 窗口面板显隐与尺寸（自动持久化）。
    #[serde(default = "default_true")]
    pub show_library: bool,
    #[serde(default = "default_true")]
    pub show_inspector: bool,
    #[serde(default = "default_true")]
    pub show_waves: bool,
    #[serde(default = "default_true")]
    pub show_timeline: bool,
    #[serde(default = "default_left_w")]
    pub left_w: f32,
    #[serde(default = "default_right_w")]
    pub right_w: f32,
    /// 波形面板自定义高度（0 = 按探针数自动适应）。
    #[serde(default)]
    pub wave_h: f32,
    /// 无障碍：减少动态效果（关闭平滑相机过渡与动画，立即定位）。
    #[serde(default)]
    pub reduced_motion: bool,
    /// 无障碍：增强焦点轮廓与高可见性提示。
    #[serde(default)]
    pub focus_ring: bool,
}

fn default_true() -> bool {
    true
}
fn default_left_w() -> f32 {
    crate::theme::LEFT_W
}
fn default_right_w() -> f32 {
    crate::theme::RIGHT_W
}
fn default_sim_duration_ms() -> u64 {
    5000
}
fn default_sim_step_us() -> u64 {
    500_000
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: ThemeSerde(ThemeKind::Dark),
            lang: LangSerde(Lang::Zh),
            font_scale: 1.0,
            recent_projects: Vec::new(),
            sim_duration_ms: default_sim_duration_ms(),
            sim_step_us: default_sim_step_us(),
            show_library: true,
            show_inspector: true,
            show_waves: true,
            show_timeline: true,
            left_w: default_left_w(),
            right_w: default_right_w(),
            wave_h: 0.0,
            reduced_motion: false,
            focus_ring: false,
        }
    }
}

impl Settings {
    pub fn push_recent(&mut self, path: &std::path::Path) {
        let s = path.to_string_lossy().to_string();
        if s.is_empty() {
            return;
        }
        self.recent_projects.retain(|x| x != &s);
        self.recent_projects.insert(0, s);
        self.recent_projects.truncate(8);
    }
}

/// serde 包装（主题/语言在 UI 层用 enum，序列化成字符串）。
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ThemeSerde(pub ThemeKind);
impl Default for ThemeSerde {
    fn default() -> Self {
        ThemeSerde(ThemeKind::Dark)
    }
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(transparent)]
pub struct LangSerde(pub Lang);
impl Default for LangSerde {
    fn default() -> Self {
        LangSerde(Lang::Zh)
    }
}

impl Serialize for ThemeKind {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(match self {
            ThemeKind::Dark => "dark",
            ThemeKind::Light => "light",
            ThemeKind::HighContrast => "high_contrast",
        })
    }
}
impl<'de> Deserialize<'de> for ThemeKind {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        Ok(match s.as_str() {
            "light" => ThemeKind::Light,
            "high_contrast" => ThemeKind::HighContrast,
            _ => ThemeKind::Dark,
        })
    }
}
impl Serialize for Lang {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.code())
    }
}
impl<'de> Deserialize<'de> for Lang {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        Ok(Lang::from_code(&s))
    }
}

pub fn config_path() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("ZS_GUI_CONFIG") {
        return Some(PathBuf::from(p));
    }
    let home = std::env::var_os("HOME").map(PathBuf::from)?;
    #[cfg(target_os = "macos")]
    let base = home.join("Library/Application Support/zhul-simulation");
    #[cfg(not(target_os = "macos"))]
    let base = match std::env::var_os("XDG_CONFIG_HOME") {
        Some(x) => PathBuf::from(x),
        None => home.join(".config"),
    }
    .join("zhul-simulation");
    Some(base.join("settings.json"))
}

pub fn load() -> Settings {
    let Some(path) = config_path() else { return Settings::default() };
    let Ok(text) = std::fs::read_to_string(&path) else { return Settings::default() };
    serde_json::from_str(&text).unwrap_or_default()
}

#[allow(dead_code)]
pub fn save(s: &Settings) {
    let Some(path) = config_path() else { return };
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(text) = serde_json::to_string_pretty(s) {
        let _ = std::fs::write(path, text);
    }
}

/// 应用设置到运行时（主题/字号）。
pub fn apply(s: &Settings) {
    crate::theme::set_kind(s.theme.0);
    crate::theme::set_font_scale(s.font_scale);
}

#[allow(dead_code)]
impl Settings {
    pub fn theme(&self) -> ThemeKind { self.theme.0 }
    pub fn lang(&self) -> Lang { self.lang.0 }
    pub fn set_theme(&mut self, k: ThemeKind) { self.theme.0 = k; }
    pub fn set_lang(&mut self, l: Lang) { self.lang.0 = l; }
}
