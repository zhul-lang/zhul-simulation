//! 画布独立文本元素（可自由放置、拖拽、编辑内容与样式，持久化到 ZSCH/1）。

use serde::{Deserialize, Serialize};

fn default_font_size() -> f32 {
    13.0
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TextStyle {
    #[serde(default = "default_font_size")]
    pub font_size: f32,
    /// 自定义 RGB 颜色（如 `0x2563eb`）；`None` 表示跟随当前主题正文色。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<u32>,
    #[serde(default)]
    pub bold: bool,
    /// 是否显示卡片背景与边框。
    #[serde(default)]
    pub boxed: bool,
}

impl Default for TextStyle {
    fn default() -> Self {
        Self { font_size: default_font_size(), color: None, bold: false, boxed: false }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextItem {
    pub id: String,
    pub x: f32,
    pub y: f32,
    pub text: String,
    #[serde(default)]
    pub style: TextStyle,
}

impl TextItem {
    /// 世界坐标包围盒 `(x0, y0, x1, y1)`（用于命中测试与选中框绘制）。
    pub fn bbox(&self) -> (f32, f32, f32, f32) {
        let fs = self.style.font_size.clamp(8.0, 48.0);
        let lines: Vec<&str> = if self.text.is_empty() { vec![" "] } else { self.text.lines().collect() };
        let max_cols = lines
            .iter()
            .map(|l| {
                l.chars()
                    .map(|c| if c.is_ascii() { 0.62_f32 } else { 1.05_f32 })
                    .sum::<f32>()
            })
            .fold(2.0_f32, f32::max);
        let pad_x = if self.style.boxed { 8.0 } else { 4.0 };
        let pad_y = if self.style.boxed { 5.0 } else { 3.0 };
        let w = (max_cols * fs + pad_x * 2.0).max(28.0);
        let h = (lines.len() as f32 * fs * 1.35 + pad_y * 2.0).max(18.0);
        (self.x - pad_x, self.y - pad_y, self.x - pad_x + w, self.y - pad_y + h)
    }
}
