//! KiCad / 学术风格原理图元器件矢量渲染器（IEC / IEEE 标准符号，深色与浅色主题自适应）。
//!
//! 全部输出框架无关的 `Prim`，同时自动服务于 GPUI 实时画布、SVG 与 PDF 导出。
//! 核心纪律：每个元器件本体严格布满自身符号外框，引脚线段从本体边缘直连到网格对齐的引脚端点，绝不出现悬空或外窜视觉错觉。

use gpui_kit::rgb;

use crate::model::{rotate, Element, Layer, Library, Symbol};
use crate::render::prim::{circle_pts, net_color, Prim};
use crate::theme as t;

/// IEC 60062 标准电阻色环颜色表（供测试与外部插件复用，KiCad 原理图模式使用清晰 IEC 矩形框）。
#[allow(dead_code)]
const RESISTOR_DIGIT_COLOR: [u32; 10] = [
    0x1f2937, 0x92400e, 0xef4444, 0xf97316, 0xeab308,
    0x22c55e, 0x3b82f6, 0xa855f7, 0x64748b, 0xf8fafc,
];

#[allow(dead_code)]
pub fn resistor_color_bands(ohms: f64) -> [u32; 4] {
    if !ohms.is_finite() || ohms <= 0.0 {
        return [RESISTOR_DIGIT_COLOR[0], RESISTOR_DIGIT_COLOR[0], RESISTOR_DIGIT_COLOR[0], 0xeab308];
    }
    let mut val = ohms;
    let mut exp: i32 = 0;
    while val >= 100.0 {
        val /= 10.0;
        exp += 1;
    }
    while val < 10.0 && exp > -2 {
        val *= 10.0;
        exp -= 1;
    }
    let digits = val.round().clamp(10.0, 99.0) as usize;
    let d1 = (digits / 10).min(9);
    let d2 = (digits % 10).min(9);
    let mult_col = match exp {
        -2 => 0x94a3b8,
        -1 => 0xeab308,
        0..=9 => RESISTOR_DIGIT_COLOR[exp as usize],
        _ => RESISTOR_DIGIT_COLOR[0],
    };
    [RESISTOR_DIGIT_COLOR[d1], RESISTOR_DIGIT_COLOR[d2], mult_col, 0xeab308]
}

/// 渲染单个元器件的 KiCad / 学术风格矢量图元：本体 → 符号细节 → 贴边引脚与端头。
#[allow(clippy::too_many_arguments)]
pub fn emit_component_prims(
    out: &mut Vec<Prim>,
    el: &Element,
    sym: &Symbol,
    _lib: &Library,
    scale: f32,
    zoom: f32,
    w2s: &dyn Fn((f32, f32)) -> (f32, f32),
    reading: Option<(f64, f64, Option<f64>)>,
    pins_state: &std::collections::BTreeMap<String, (f64, String)>,
    pin_net: &std::collections::HashMap<(&str, &str), &str>,
) {
    let is_active = reading
        .map(|(v, i, b)| i.abs() > 1e-5 || b.unwrap_or(0.0) > 0.01 || v.abs() > 0.1)
        .unwrap_or(false);

    match el.component.as_str() {
        "resistor" => emit_resistor(out, el, sym, scale, zoom, w2s),
        "led" => emit_led(out, el, sym, scale, zoom, w2s, reading),
        "dc-source" => emit_dc_source(out, el, sym, scale, zoom, w2s, is_active),
        "push-button" => emit_push_button(out, el, sym, scale, w2s),
        "capacitor" => emit_capacitor(out, el, sym, scale, w2s),
        c if crate::model::mcu_catalog::is_mcu_component(c) => emit_mcu(out, el, sym, scale, zoom, w2s),
        _ => emit_generic(out, el, sym, scale, w2s),
    }

    // KiCad 风格引脚线与端点：引脚线直连本体边界到引脚端点
    let stroke_w = (1.8 * zoom.clamp(0.75, 1.25)).max(1.2);
    for pin in &sym.pins {
        if pin.hidden {
            continue;
        }
        let len = if pin.length > 0.0 { pin.length } else { 5.0 };
        let dir = rotate((len, 0.0), pin.rotation);
        let a = w2s(el.to_world(pin.at, scale));
        let b = w2s(el.to_world((pin.at.0 + dir.0, pin.at.1 + dir.1), scale));
        let attached_net = pin_net.get(&(el.id.as_str(), pin.id.as_str())).copied();
        let pin_col = attached_net.map(net_color).unwrap_or_else(|| rgb(t::BODY()));
        out.push(Prim::Stroke { pts: vec![a, b], w: stroke_w, color: pin_col, dashed: false, closed: false });
        if let Some(net) = attached_net {
            out.push(Prim::Fill { pts: circle_pts(a, 2.2 * zoom, 10), color: net_color(net) });
        } else {
            // 未连接引脚：KiCad 风格空心小圆点
            let r = 2.4 * zoom;
            out.push(Prim::Fill { pts: circle_pts(a, r, 10), color: rgb(t::BG2()) });
            out.push(Prim::Stroke { pts: circle_pts(a, r, 10), w: 1.2, color: rgb(t::BODY()), dashed: false, closed: true });
        }
        // MCU 引脚在仿真有电平时，于本体内侧接点画一颗克制的 2.2px 状态指示点（不悬空在外）
        if crate::model::mcu_catalog::is_mcu_component(&el.component) {
            if let Some((_, lvl)) = pins_state.get(&pin.id) {
                let state_col = match lvl.as_str() {
                    "high" => Some(rgb(t::OK())),
                    "low" => Some(rgb(t::POWER())),
                    _ => None,
                };
                if let Some(col) = state_col {
                    out.push(Prim::Fill { pts: circle_pts(b, 2.5 * zoom, 10), color: col });
                }
            }
            out.push(Prim::Text { x: a.0 + 4.0, y: a.1 - 4.0, size: t::FS_XS, color: rgb(t::TEXT2()), text: pin.id.clone() });
        }
    }
}

/// IEC 标准矩形电阻符号（清晰无遮挡，阻值居中易读）。
fn emit_resistor(
    out: &mut Vec<Prim>,
    el: &Element,
    sym: &Symbol,
    scale: f32,
    zoom: f32,
    w2s: &dyn Fn((f32, f32)) -> (f32, f32),
) {
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY);
    for g in &sym.graphic {
        if g.layer == Layer::Body {
            for &(x, y) in &g.points {
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
        }
    }
    if !min_x.is_finite() {
        (min_x, min_y, max_x, max_y) = (-15.0, -5.0, 15.0, 5.0);
    }
    let pts = vec![
        w2s(el.to_world((min_x, min_y), scale)),
        w2s(el.to_world((max_x, min_y), scale)),
        w2s(el.to_world((max_x, max_y), scale)),
        w2s(el.to_world((min_x, max_y), scale)),
    ];
    let mut fill = rgb(t::COMP_FILL());
    fill.a = 0.96;
    out.push(Prim::Fill { pts: pts.clone(), color: fill });
    out.push(Prim::Stroke { pts, w: 1.8 * zoom.clamp(0.8, 1.25), color: rgb(t::BODY()), dashed: false, closed: true });
}

/// IEEE / KiCad 标准 LED 符号（清晰二极管三角 + 阴极竖线 + 发射箭头；导通时克制柔和点亮）。
fn emit_led(
    out: &mut Vec<Prim>,
    el: &Element,
    sym: &Symbol,
    scale: f32,
    zoom: f32,
    w2s: &dyn Fn((f32, f32)) -> (f32, f32),
    reading: Option<(f64, f64, Option<f64>)>,
) {
    let bf = reading.and_then(|(_, _, b)| b).unwrap_or(0.0).clamp(0.0, 1.0) as f32;
    let is_on = bf > 0.02;
    if is_on {
        let center = w2s(el.to_world((0.0, 0.0), scale));
        let r = 10.0 * scale * zoom;
        let mut glow = rgb(t::LED());
        glow.a = 0.14 + 0.22 * bf;
        out.push(Prim::Fill { pts: circle_pts(center, r * 1.25, 24), color: glow });
    }
    let stroke_col = if is_on { rgb(t::LED()) } else { rgb(t::BODY()) };
    for g in &sym.graphic {
        if g.points.len() < 2 {
            continue;
        }
        let pts: Vec<(f32, f32)> = g.points.iter().map(|p| w2s(el.to_world(*p, scale))).collect();
        if g.closed && g.points.len() >= 3 && g.layer == Layer::Body {
            let mut tri = if is_on { rgb(t::LED()) } else { rgb(t::COMP_FILL()) };
            tri.a = if is_on { 0.38 + 0.45 * bf } else { 0.95 };
            out.push(Prim::Fill { pts: pts.clone(), color: tri });
        }
        let color = if g.layer == Layer::Foreground {
            if is_on { rgb(t::LED()) } else { rgb(t::TEXT2()) }
        } else {
            stroke_col
        };
        out.push(Prim::Stroke { pts, w: 1.8, color, dashed: false, closed: g.closed });
    }
}

/// KiCad 标准直流电压源符号（清晰圆形 + 正负号）。
fn emit_dc_source(
    out: &mut Vec<Prim>,
    el: &Element,
    sym: &Symbol,
    scale: f32,
    zoom: f32,
    w2s: &dyn Fn((f32, f32)) -> (f32, f32),
    is_active: bool,
) {
    let center = w2s(el.to_world((0.0, 0.0), scale));
    let r = 10.0 * scale * zoom;
    let mut fill = rgb(t::COMP_FILL());
    fill.a = 0.96;
    out.push(Prim::Fill { pts: circle_pts(center, r, 32), color: fill });
    for g in &sym.graphic {
        if g.points.len() < 2 {
            continue;
        }
        let pts: Vec<(f32, f32)> = g.points.iter().map(|p| w2s(el.to_world(*p, scale))).collect();
        let color = match g.layer {
            Layer::Foreground => rgb(t::POWER()),
            Layer::Body => if is_active { rgb(t::POWER()) } else { rgb(t::BODY()) },
            Layer::Background => rgb(t::LINE2()),
        };
        out.push(Prim::Stroke { pts, w: 1.8, color, dashed: false, closed: g.closed });
    }
}

/// KiCad 标准轻触按键（SPST 瞬动开关）符号。
fn emit_push_button(
    out: &mut Vec<Prim>,
    el: &Element,
    sym: &Symbol,
    scale: f32,
    w2s: &dyn Fn((f32, f32)) -> (f32, f32),
) {
    for g in &sym.graphic {
        if g.points.len() < 2 {
            continue;
        }
        let pts: Vec<(f32, f32)> = g.points.iter().map(|p| w2s(el.to_world(*p, scale))).collect();
        let color = if g.layer == Layer::Foreground { rgb(t::ACCENT()) } else { rgb(t::BODY()) };
        out.push(Prim::Stroke { pts, w: 1.8, color, dashed: false, closed: g.closed });
    }
}

/// KiCad 标准双极板电容符号。
fn emit_capacitor(
    out: &mut Vec<Prim>,
    el: &Element,
    sym: &Symbol,
    scale: f32,
    w2s: &dyn Fn((f32, f32)) -> (f32, f32),
) {
    for g in &sym.graphic {
        if g.points.len() < 2 {
            continue;
        }
        let pts: Vec<(f32, f32)> = g.points.iter().map(|p| w2s(el.to_world(*p, scale))).collect();
        out.push(Prim::Stroke { pts, w: 2.2, color: rgb(t::BODY()), dashed: false, closed: g.closed });
    }
}

/// KiCad 标准 IC / MCU 矩形符号：严格只画芯片本体矩形 + 左上角 Pin-1 方向圆点，绝不画外扩虚框。
fn emit_mcu(
    out: &mut Vec<Prim>,
    el: &Element,
    sym: &Symbol,
    scale: f32,
    zoom: f32,
    w2s: &dyn Fn((f32, f32)) -> (f32, f32),
) {
    let mut body_min = (f32::INFINITY, f32::INFINITY);
    for g in &sym.graphic {
        if g.points.len() >= 3 && g.closed && g.layer == Layer::Body {
            for &(x, y) in &g.points {
                body_min.0 = body_min.0.min(x);
                body_min.1 = body_min.1.min(y);
            }
            let pts: Vec<(f32, f32)> = g.points.iter().map(|p| w2s(el.to_world(*p, scale))).collect();
            let mut fill = rgb(t::MCU_FILL());
            fill.a = 0.96;
            out.push(Prim::Fill { pts, color: fill });
        }
    }
    // Pin-1 标识圆点放在芯片本体左上角内侧
    if body_min.0.is_finite() {
        let notch = w2s(el.to_world((body_min.0 + 4.5, body_min.1 + 4.5), scale));
        out.push(Prim::Fill { pts: circle_pts(notch, 2.6 * zoom, 12), color: rgb(t::BODY()) });
    }
    for g in &sym.graphic {
        if g.points.len() < 2 {
            continue;
        }
        let pts: Vec<(f32, f32)> = g.points.iter().map(|p| w2s(el.to_world(*p, scale))).collect();
        out.push(Prim::Stroke { pts, w: 1.9, color: rgb(t::BODY()), dashed: false, closed: g.closed });
    }
}

/// 通用 IC / 显示屏模块符号（如 SSD1306 I²C / SPI、ST7789 SPI）：本体严格对齐单位网格框。
fn emit_generic(
    out: &mut Vec<Prim>,
    el: &Element,
    sym: &Symbol,
    scale: f32,
    w2s: &dyn Fn((f32, f32)) -> (f32, f32),
) {
    for g in &sym.graphic {
        if g.points.len() >= 3 && g.closed && g.layer == Layer::Body {
            let pts: Vec<(f32, f32)> = g.points.iter().map(|p| w2s(el.to_world(*p, scale))).collect();
            let mut fill = rgb(t::COMP_FILL());
            fill.a = 0.96;
            out.push(Prim::Fill { pts, color: fill });
        }
    }
    for g in &sym.graphic {
        if g.points.len() < 2 {
            continue;
        }
        let color = match g.layer {
            Layer::Body => rgb(t::BODY()),
            Layer::Background => rgb(t::LINE2()),
            Layer::Foreground => rgb(t::TEXT2()),
        };
        let pts: Vec<(f32, f32)> = g.points.iter().map(|p| w2s(el.to_world(*p, scale))).collect();
        out.push(Prim::Stroke { pts, w: 1.8, color, dashed: false, closed: g.closed });
        if let Some(txt) = &g.text {
            let p = w2s(el.to_world(g.text_at, scale));
            out.push(Prim::Text { x: p.0, y: p.1, size: t::FS_XS, color: rgb(t::TEXT2()), text: txt.clone() });
        }
    }
}
