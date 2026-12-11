#![allow(dead_code)]
#![allow(non_snake_case)]

//! 设计 token：颜色是**运行时主题调色板**（深色/浅色/高对比），字号/间距/圆角是常量。
//!
//! 调色板通过 `theme::set_kind` 切换并持久化到用户设置；UI 里统一 `t::BG0()` 取值。

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::RwLock;

/// 颜色令牌（3 套主题共用同一组语义）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Palette {
    pub bg0: u32,
    pub bg1: u32,
    pub bg2: u32,
    pub bg3: u32,
    pub line: u32,
    pub line2: u32,
    pub text: u32,
    pub text2: u32,
    pub text3: u32,
    pub accent: u32,
    pub accent_soft: u32,
    pub signal: u32,
    pub power: u32,
    pub ground: u32,
    pub led: u32,
    pub ok: u32,
    pub warn: u32,
    pub body: u32,
}

pub const DARK: Palette = Palette {
    bg0: 0x0b0f16,
    bg1: 0x101622,
    bg2: 0x0e131c,
    bg3: 0x172030,
    line: 0x1f2937,
    line2: 0x334155,
    text: 0xe5ecf6,
    text2: 0xa6b4c8,
    text3: 0x6b7c93,
    accent: 0x3b82f6,
    accent_soft: 0x1a2c4a,
    signal: 0x22c55e,
    power: 0xef4444,
    ground: 0x94a3b8,
    led: 0xf59e0b,
    ok: 0x22c55e,
    warn: 0xeab308,
    body: 0xdbe4f0,
};

pub const LIGHT: Palette = Palette {
    bg0: 0xf4f5f7,
    bg1: 0xeceff3,
    bg2: 0xfdfdfb,
    bg3: 0xe3e8ef,
    line: 0xd5dce6,
    line2: 0x94a3b8,
    text: 0x18202c,
    text2: 0x3f4e63,
    text3: 0x64748b,
    accent: 0x1d4ed8,
    accent_soft: 0xdbeafe,
    signal: 0x008400,
    power: 0xc81e1e,
    ground: 0x475569,
    led: 0xd97706,
    ok: 0x15803d,
    warn: 0xb45309,
    body: 0x840000,
};

pub const HIGH_CONTRAST: Palette = Palette {
    bg0: 0x000000,
    bg1: 0x0a0a0a,
    bg2: 0x141414,
    bg3: 0x222222,
    line: 0x555555,
    line2: 0x888888,
    text: 0xffffff,
    text2: 0xd8d8d8,
    text3: 0xb0b0b0,
    accent: 0x6fb3ff,
    accent_soft: 0x14345c,
    signal: 0x5ee7f7,
    power: 0xff6b6b,
    ground: 0xc0c0c0,
    led: 0xffd54f,
    ok: 0x4ade80,
    warn: 0xffc107,
    body: 0xf0f0f0,
};

/// 主题种类（持久化到设置）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemeKind {
    #[default]
    Dark,
    Light,
    HighContrast,
}

impl ThemeKind {
    pub fn palette(self) -> Palette {
        match self {
            ThemeKind::Dark => DARK,
            ThemeKind::Light => LIGHT,
            ThemeKind::HighContrast => HIGH_CONTRAST,
        }
    }
    pub fn label_zh(self) -> &'static str {
        match self {
            ThemeKind::Dark => "深色（Zed）",
            ThemeKind::Light => "浅色",
            ThemeKind::HighContrast => "高对比",
        }
    }
    pub fn label_en(self) -> &'static str {
        match self {
            ThemeKind::Dark => "Dark (Zed)",
            ThemeKind::Light => "Light",
            ThemeKind::HighContrast => "High contrast",
        }
    }
}

static PALETTE: RwLock<Palette> = RwLock::new(DARK);
/// 字号缩放（f32 位）；1.0 = 标准。
static FONT_SCALE_BITS: AtomicU32 = AtomicU32::new(0x3F800000);

pub fn set_kind(kind: ThemeKind) {
    if let Ok(mut p) = PALETTE.write() {
        *p = kind.palette();
    }
}

pub fn palette() -> Palette {
    PALETTE.read().map(|p| *p).unwrap_or(DARK)
}

pub fn is_dark() -> bool {
    palette().bg0 < 0x808080
}

/// 字号缩放（0.85~1.30）：个性化"字号"设置。
pub fn set_font_scale(scale: f32) {
    let s = scale.clamp(0.8, 1.4);
    FONT_SCALE_BITS.store(s.to_bits(), Ordering::Relaxed);
}

pub fn font_scale() -> f32 {
    f32::from_bits(FONT_SCALE_BITS.load(Ordering::Relaxed))
}

pub fn fs(base: f32) -> f32 {
    base * font_scale()
}

// 颜色以函数暴露（保留大写名，UI 侧统一写法）
pub fn BG0() -> u32 { palette().bg0 }
pub fn BG1() -> u32 { palette().bg1 }
pub fn BG2() -> u32 { palette().bg2 }
pub fn BG3() -> u32 { palette().bg3 }
pub fn LINE() -> u32 { palette().line }
pub fn LINE2() -> u32 { palette().line2 }
pub fn TEXT() -> u32 { palette().text }
pub fn TEXT2() -> u32 { palette().text2 }
pub fn TEXT3() -> u32 { palette().text3 }
pub fn ACCENT() -> u32 { palette().accent }
pub fn ACCENT_SOFT() -> u32 { palette().accent_soft }
pub fn SIGNAL() -> u32 { palette().signal }
pub fn POWER() -> u32 { palette().power }
pub fn GROUND() -> u32 { palette().ground }
pub fn LED() -> u32 { palette().led }
pub fn OK() -> u32 { palette().ok }
pub fn WARN() -> u32 { palette().warn }
pub fn BODY() -> u32 { palette().body }

/// 画布网格：主线/次线（浅色主题下不能是黑线）。
pub fn GRID_MAJOR() -> u32 {
    let p = palette();
    blend(p.line, p.bg2, 0.7)
}
pub fn GRID_MINOR() -> u32 {
    let p = palette();
    blend(p.line, p.bg2, 0.35)
}
/// 元器件封闭体内部浅填充色（KiCad 学术风格：浅色主题经典淡米黄 `#FEFCE8`，深色主题克制深灰蓝）。
pub fn COMP_FILL() -> u32 {
    if is_dark() {
        0x151d2b
    } else {
        0xfefce8
    }
}
/// MCU / IC 芯片主体填充（与元器件本体视觉统一，高可读性）。
pub fn MCU_FILL() -> u32 {
    if is_dark() {
        0x162030
    } else {
        0xfef9c3
    }
}
/// 引脚焊盘/未连端点描边色。
pub fn PIN_PAD() -> u32 {
    let p = palette();
    blend(p.body, p.text3, 0.55)
}
fn blend(a: u32, b: u32, t: f32) -> u32 {
    let ch = |x: u32, sh: u32| ((x >> sh) & 0xff) as f32;
    let mix = |x: u32, y: u32, sh: u32| {
        (ch(x, sh) * t + ch(y, sh) * (1.0 - t)).round() as u32
    };
    (mix(a, b, 16) << 16) | (mix(a, b, 8) << 8) | mix(a, b, 0)
}

// ── 字号（逻辑 px）─────────────────────────────────────────────────
pub const FS_XS: f32 = 10.5;
pub const FS_SM: f32 = 11.5;
pub const FS_BASE: f32 = 12.5;
pub const FS_MD: f32 = 14.0;
pub const FS_LG: f32 = 17.0;
pub const FS_XL: f32 = 21.0;

// ── 间距（4 的倍数）────────────────────────────────────────────────
pub const SP1: f32 = 4.0;
pub const SP2: f32 = 8.0;
pub const SP3: f32 = 12.0;
pub const SP4: f32 = 16.0;
pub const SP5: f32 = 20.0;
pub const SP6: f32 = 24.0;

// ── 圆角 ───────────────────────────────────────────────────────────
pub const R_SM: f32 = 4.0;
pub const R_MD: f32 = 6.0;
pub const R_LG: f32 = 10.0;

// ── 布局尺寸 ───────────────────────────────────────────────────────
/// macOS 使用系统原生菜单栏，窗口内不保留空菜单栏占位；Windows/Linux 窗口内自绘菜单栏。
pub const MENU_H: f32 = if cfg!(target_os = "macos") { 0.0 } else { 34.0 };
pub const TOOLBAR_H: f32 = 40.0;
pub const STATUS_H: f32 = 26.0;
pub const LEFT_W: f32 = 232.0;
pub const RIGHT_W: f32 = 268.0;
pub const RULER: f32 = 18.0;

pub const CANVAS_X: f32 = LEFT_W;
pub const CANVAS_Y: f32 = MENU_H + TOOLBAR_H;
pub const CANVAS_W: f32 = 1320.0 - LEFT_W - RIGHT_W;
pub const CANVAS_H: f32 = 860.0 - CANVAS_Y - STATUS_H;

// ── 动态画布视口（随窗口缩放 / 左右面板显隐与拖拽宽度实时更新；测试默认等于上方常量）──
static DYN_CX: AtomicU32 = AtomicU32::new(CANVAS_X.to_bits());
static DYN_CY: AtomicU32 = AtomicU32::new(CANVAS_Y.to_bits());
static DYN_CW: AtomicU32 = AtomicU32::new(CANVAS_W.to_bits());
static DYN_CH: AtomicU32 = AtomicU32::new(CANVAS_H.to_bits());

pub fn set_canvas_x(x: f32) {
    DYN_CX.store(x.max(0.0).to_bits(), Ordering::Relaxed);
}

pub fn set_canvas_rect(x: f32, y: f32, w: f32, h: f32) {
    DYN_CX.store(x.max(0.0).to_bits(), Ordering::Relaxed);
    DYN_CY.store(y.max(0.0).to_bits(), Ordering::Relaxed);
    DYN_CW.store(w.max(120.0).to_bits(), Ordering::Relaxed);
    DYN_CH.store(h.max(120.0).to_bits(), Ordering::Relaxed);
}

pub fn canvas_x() -> f32 {
    f32::from_bits(DYN_CX.load(Ordering::Relaxed))
}
pub fn canvas_y() -> f32 {
    f32::from_bits(DYN_CY.load(Ordering::Relaxed))
}
pub fn canvas_w() -> f32 {
    f32::from_bits(DYN_CW.load(Ordering::Relaxed))
}
pub fn canvas_h() -> f32 {
    f32::from_bits(DYN_CH.load(Ordering::Relaxed))
}
