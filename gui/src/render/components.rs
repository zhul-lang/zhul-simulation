//! 现代化元器件矢量渲染器：电阻 4 环色码、LED 发光透镜与多层光晕、轻触开关、电源模块、电容与 QFP MCU。
//!
//! 全部输出框架无关的 `Prim`，同时自动服务于 GPUI 实时画布、SVG 与 PDF 导出。

use gpui_kit::rgb;

use crate::model::{rotate, Element, Layer, Library, Symbol};
use crate::render::prim::{circle_pts, net_color, Prim};
use crate::theme as t;

/// IEC 60062 标准电阻色环颜色表（0..9，单位：0xRRGGBB）。
const RESISTOR_DIGIT_COLOR: [u32; 10] = [
    0x1f2937, // 0 黑
    0x92400e, // 1 棕
    0xef4444, // 2 红
    0xf97316, // 3 橙
    0xeab308, // 4 黄
    0x22c55e, // 5 绿
    0x3b82f6, // 6 蓝
    0xa855f7, // 7 紫
    0x64748b, // 8 灰
    0xf8fafc, // 9 白
];

/// 按标称阻值计算 4 环电阻色码（前两位有效数字、倍乘环、误差金环）。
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
        -2 => 0x94a3b8, // 银 ×0.01
        -1 => 0xeab308, // 金 ×0.1
        0..=9 => RESISTOR_DIGIT_COLOR[exp as usize],
        _ => RESISTOR_DIGIT_COLOR[0],
    };
    [RESISTOR_DIGIT_COLOR[d1], RESISTOR_DIGIT_COLOR[d2], mult_col, 0xeab308]
}

fn elem_param(el: &Element, lib: &Library, keys: &[&str]) -> Option<f64> {
    let pkg = lib.get(&el.component);
    for &k in keys {
        if let Some(&v) = el.params.get(k) {
            return Some(v);
        }
        if let Some(v) = pkg.and_then(|p| p.defaults.get(k)).copied() {
            return Some(v);
        }
    }
    None
}

/// 渲染单个元器件的全部现代化图层：发光/运行态 → 主体造型 → 符号细节 → 引脚与实时焊盘。
#[allow(clippy::too_many_arguments)]
pub fn emit_component_prims(
    out: &mut Vec<Prim>,
    el: &Element,
    sym: &Symbol,
    lib: &Library,
    scale: f32,
    zoom: f32,
    w2s: &dyn Fn((f32, f32)) -> (f32, f32),
    reading: Option<(f64, f64, Option<f64>)>,
    pins_state: &std::collections::BTreeMap<String, (f64, String)>,
    pin_net: &std::collections::HashMap<(&str, &str), &str>,
) {
    let is_active = reading.map(|(v, i, b)| i.abs() > 1e-5 || b.unwrap_or(0.0) > 0.01 || v.abs() > 0.1).unwrap_or(false);

    match el.component.as_str() {
        "resistor" => emit_resistor(out, el, sym, lib, scale, zoom, w2s, is_active),
        "led" => emit_led(out, el, sym, scale, zoom, w2s, reading),
        "dc-source" => emit_dc_source(out, el, sym, scale, zoom, w2s, is_active),
        "push-button" => emit_push_button(out, el, sym, scale, zoom, w2s),
        "capacitor" => emit_capacitor(out, el, sym, scale, zoom, w2s),
        c if crate::model::mcu_catalog::is_mcu_component(c) => emit_mcu(out, el, sym, scale, zoom, w2s),
        _ => emit_generic(out, el, sym, scale, w2s),
    }

    // 引脚线、焊盘与 MCU 实时电平状态灯
    for pin in &sym.pins {
        if pin.hidden {
            continue;
        }
        let len = if pin.length > 0.0 { pin.length } else { 12.0 };
        let dir = rotate((len, 0.0), pin.rotation);
        let a = w2s(el.to_world(pin.at, scale));
        let b = w2s(el.to_world((pin.at.0 + dir.0, pin.at.1 + dir.1), scale));
        let attached_net = pin_net.get(&(el.id.as_str(), pin.id.as_str())).copied();
        let pin_col = attached_net.map(net_color).unwrap_or_else(|| rgb(t::PIN_PAD()));
        out.push(Prim::Stroke { pts: vec![a, b], w: 2.0, color: pin_col, dashed: false, closed: false });
        if let Some(net) = attached_net {
            out.push(Prim::Fill { pts: circle_pts(a, 2.8 * zoom, 12), color: net_color(net) });
        } else {
            let r = 3.2 * zoom;
            out.push(Prim::Fill { pts: circle_pts(a, r, 12), color: rgb(t::BG2()) });
            out.push(Prim::Stroke { pts: circle_pts(a, r, 12), w: 1.5, color: rgb(t::PIN_PAD()), dashed: false, closed: true });
        }
        if crate::model::mcu_catalog::is_mcu_component(&el.component) {
            // MCU 引脚电平微灯（高=翠绿 / 低=珊瑚红 / 悬空=灰蓝）
            let state_col = match pins_state.get(&pin.id).map(|(_, l)| l.as_str()) {
                Some("high") => rgb(t::OK()),
                Some("low") => rgb(t::POWER()),
                _ => rgb(t::TEXT3()),
            };
            let dot = (b.0, b.1 + 10.0 * zoom);
            let mut halo = state_col;
            halo.a = 0.25;
            out.push(Prim::Fill { pts: circle_pts(dot, 5.2 * zoom, 12), color: halo });
            out.push(Prim::Fill { pts: circle_pts(dot, 2.6 * zoom, 12), color: state_col });
            out.push(Prim::Text { x: a.0 + 4.0, y: a.1 - 4.0, size: t::FS_XS, color: rgb(t::TEXT2()), text: pin.id.clone() });
        }
    }
}

fn emit_resistor(
    out: &mut Vec<Prim>,
    el: &Element,
    sym: &Symbol,
    lib: &Library,
    scale: f32,
    zoom: f32,
    w2s: &dyn Fn((f32, f32)) -> (f32, f32),
    is_active: bool,
) {
    let ohms = elem_param(el, lib, &["resistance_ohm", "resistance", "r"]).unwrap_or(330.0);
    let bands = resistor_color_bands(ohms);

    // 主体矩形（取符号 Body 框或默认 (-36,-14)..(36,14)）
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
        (min_x, min_y, max_x, max_y) = (-36.0, -14.0, 36.0, 14.0);
    }
    let poly = |x0: f32, y0: f32, x1: f32, y1: f32| -> Vec<(f32, f32)> {
        vec![
            w2s(el.to_world((x0, y0), scale)),
            w2s(el.to_world((x1, y0), scale)),
            w2s(el.to_world((x1, y1), scale)),
            w2s(el.to_world((x0, y1), scale)),
        ]
    };

    // 1. 现代陶瓷主体深色底
    let mut body_fill = rgb(t::COMP_FILL());
    body_fill.a = 0.96;
    out.push(Prim::Fill { pts: poly(min_x, min_y, max_x, max_y), color: body_fill });

    // 2. 金属端帽（左右两侧电极）
    let cap_w = (max_x - min_x) * 0.11;
    let mut cap_col = rgb(t::LINE2());
    cap_col.a = 0.92;
    out.push(Prim::Fill { pts: poly(min_x, min_y, min_x + cap_w, max_y), color: cap_col });
    out.push(Prim::Fill { pts: poly(max_x - cap_w, min_y, max_x, max_y), color: cap_col });

    // 3. 动态 4 环 IEC 色码（避开中间阻值文字区域：前 3 环在左半、金环在右端）
    let w = max_x - min_x;
    let bw = (w * 0.048).max(2.5);
    let band_x = [min_x + w * 0.16, min_x + w * 0.24, min_x + w * 0.32, max_x - w * 0.20];
    for (bx, col_hex) in band_x.into_iter().zip(bands) {
        let mut c = rgb(col_hex);
        c.a = 0.92;
        out.push(Prim::Fill { pts: poly(bx, min_y + 1.0, bx + bw, max_y - 1.0), color: c });
    }

    // 4. 顶部高光条（微立体质感）
    let mut gloss = rgb(0xffffff);
    gloss.a = if t::is_dark() { 0.08 } else { 0.35 };
    out.push(Prim::Fill { pts: poly(min_x + cap_w, min_y + 1.0, max_x - cap_w, min_y + (max_y - min_y) * 0.28), color: gloss });

    // 5. 外框描边（通电时微亮边框）
    let border = if is_active { rgb(t::BODY()) } else { rgb(t::LINE2()) };
    out.push(Prim::Stroke { pts: poly(min_x, min_y, max_x, max_y), w: (1.9 * zoom.clamp(0.8, 1.3)), color: border, dashed: false, closed: true });
}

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
    let center = w2s(el.to_world((0.0, 0.0), scale));
    let lens_r = 9.5 * scale * zoom;

    // 1. 现代发光态：紧凑柔和的 5 层指数径向光晕（围绕透镜优雅散开，不抢占邻近器件空间）
    if is_on {
        for (mul, alpha) in [
            (2.10, 0.035 + 0.06 * bf),
            (1.72, 0.06 + 0.10 * bf),
            (1.42, 0.10 + 0.16 * bf),
            (1.18, 0.16 + 0.24 * bf),
            (0.85, 0.26 + 0.36 * bf),
        ] {
            let mut glow = rgb(t::LED());
            glow.a = alpha;
            out.push(Prim::Fill { pts: circle_pts(center, lens_r * mul, 32), color: glow });
        }
    }

    // 2. 现代圆形半导体透镜外壳（熄灭=熏黑玻璃态；点亮=高饱和发光透镜）
    let mut lens_fill = if is_on {
        let mut c = rgb(t::LED());
        c.a = 0.28 + 0.52 * bf;
        c
    } else {
        let mut c = rgb(t::COMP_FILL());
        c.a = 0.94;
        c
    };
    if !is_on && !t::is_dark() {
        lens_fill.a = 0.85;
    }
    out.push(Prim::Fill { pts: circle_pts(center, lens_r, 32), color: lens_fill });
    let mut ring_col = if is_on { rgb(t::LED()) } else { rgb(t::LINE2()) };
    ring_col.a = if is_on { 0.95 } else { 0.85 };
    out.push(Prim::Stroke { pts: circle_pts(center, lens_r, 32), w: 1.8, color: ring_col, dashed: false, closed: true });

    // 3. 透镜玻璃高光点（左上角微光反射，提升现代立体质感）
    let spec_c = (center.0 - lens_r * 0.34, center.1 - lens_r * 0.34);
    let mut spec = rgb(0xffffff);
    spec.a = if is_on { 0.55 } else { 0.14 };
    out.push(Prim::Fill { pts: circle_pts(spec_c, lens_r * 0.22, 16), color: spec });

    // 4. 内部标准二极管符号（保持电路原理图专业可读性，发光时亮白金，熄灭时清晰银灰）
    let diode_col = if is_on { rgb(0xfef9c3) } else { rgb(t::BODY()) };
    let ray_col = if is_on { rgb(t::LED()) } else { rgb(t::TEXT3()) };
    for g in &sym.graphic {
        if g.points.len() < 2 {
            continue;
        }
        let pts: Vec<(f32, f32)> = g.points.iter().map(|p| w2s(el.to_world(*p, scale))).collect();
        if g.closed && g.points.len() >= 3 && g.layer == Layer::Body {
            let mut tri = if is_on { rgb(0xfef08a) } else { rgb(t::BG3()) };
            tri.a = if is_on { 0.45 + 0.40 * bf } else { 0.70 };
            out.push(Prim::Fill { pts: pts.clone(), color: tri });
        }
        let color = if g.layer == Layer::Foreground { ray_col } else { diode_col };
        let w = if g.layer == Layer::Foreground && is_on { 2.4 } else { 1.9 };
        out.push(Prim::Stroke { pts, w, color, dashed: false, closed: g.closed });
    }
}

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
    if is_active {
        let mut halo = rgb(t::POWER());
        halo.a = 0.14;
        out.push(Prim::Fill { pts: circle_pts(center, r * 1.24, 32), color: halo });
    }
    let mut fill = rgb(t::COMP_FILL());
    fill.a = 0.96;
    out.push(Prim::Fill { pts: circle_pts(center, r, 32), color: fill });
    let mut tint = rgb(t::POWER());
    tint.a = 0.14;
    out.push(Prim::Fill { pts: circle_pts(center, r, 32), color: tint });

    for g in &sym.graphic {
        if g.points.len() < 2 {
            continue;
        }
        let pts: Vec<(f32, f32)> = g.points.iter().map(|p| w2s(el.to_world(*p, scale))).collect();
        let color = match g.layer {
            Layer::Body => if is_active { rgb(t::POWER()) } else { rgb(t::BODY()) },
            Layer::Foreground => rgb(t::POWER()),
            Layer::Background => rgb(t::LINE2()),
        };
        out.push(Prim::Stroke { pts, w: 2.0, color, dashed: false, closed: g.closed });
    }
}

fn emit_push_button(
    out: &mut Vec<Prim>,
    el: &Element,
    sym: &Symbol,
    scale: f32,
    zoom: f32,
    w2s: &dyn Fn((f32, f32)) -> (f32, f32),
) {
    // 现代轻触开关外壳底座 + 四角固定铆钉 + 中央按键帽（符号坐标单位，自动随 scale 缩放）
    let poly = |x0: f32, y0: f32, x1: f32, y1: f32| -> Vec<(f32, f32)> {
        vec![
            w2s(el.to_world((x0, y0), scale)),
            w2s(el.to_world((x1, y0), scale)),
            w2s(el.to_world((x1, y1), scale)),
            w2s(el.to_world((x0, y1), scale)),
        ]
    };
    let mut base = rgb(t::COMP_FILL());
    base.a = 0.94;
    out.push(Prim::Fill { pts: poly(-11.0, -11.0, 11.0, 11.0), color: base });
    out.push(Prim::Stroke { pts: poly(-11.0, -11.0, 11.0, 11.0), w: 1.6, color: rgb(t::LINE2()), dashed: false, closed: true });

    // 四角小铆钉
    for (rx, ry) in [(-8.0, -8.0), (8.0, -8.0), (8.0, 8.0), (-8.0, 8.0)] {
        let rc = w2s(el.to_world((rx, ry), scale));
        out.push(Prim::Fill { pts: circle_pts(rc, 2.0 * zoom, 10), color: rgb(t::TEXT3()) });
    }

    // 中央圆形轻触键帽
    let center = w2s(el.to_world((0.0, 0.0), scale));
    let cap_r = 5.5 * scale * zoom;
    let mut cap = rgb(t::ACCENT_SOFT());
    cap.a = 0.92;
    out.push(Prim::Fill { pts: circle_pts(center, cap_r, 24), color: cap });
    out.push(Prim::Stroke { pts: circle_pts(center, cap_r, 24), w: 1.6, color: rgb(t::ACCENT()), dashed: false, closed: true });

    // 保留原符号触点与连杆线条（淡化融入现代外壳）
    for g in &sym.graphic {
        if g.points.len() < 2 {
            continue;
        }
        let pts: Vec<(f32, f32)> = g.points.iter().map(|p| w2s(el.to_world(*p, scale))).collect();
        let mut color = if g.layer == Layer::Foreground { rgb(t::SIGNAL()) } else { rgb(t::BODY()) };
        color.a = 0.85;
        out.push(Prim::Stroke { pts, w: 1.6, color, dashed: false, closed: g.closed });
    }
}

fn emit_capacitor(
    out: &mut Vec<Prim>,
    el: &Element,
    sym: &Symbol,
    scale: f32,
    _zoom: f32,
    w2s: &dyn Fn((f32, f32)) -> (f32, f32),
) {
    // 极板间淡青色介质条
    let pts = vec![
        w2s(el.to_world((-4.0, -16.0), scale)),
        w2s(el.to_world((4.0, -16.0), scale)),
        w2s(el.to_world((4.0, 16.0), scale)),
        w2s(el.to_world((-4.0, 16.0), scale)),
    ];
    let mut diel = rgb(t::SIGNAL());
    diel.a = 0.16;
    out.push(Prim::Fill { pts, color: diel });

    for g in &sym.graphic {
        if g.points.len() < 2 {
            continue;
        }
        let pts: Vec<(f32, f32)> = g.points.iter().map(|p| w2s(el.to_world(*p, scale))).collect();
        out.push(Prim::Stroke { pts, w: 2.6, color: rgb(t::BODY()), dashed: false, closed: g.closed });
    }
}

fn emit_mcu(
    out: &mut Vec<Prim>,
    el: &Element,
    sym: &Symbol,
    scale: f32,
    zoom: f32,
    w2s: &dyn Fn((f32, f32)) -> (f32, f32),
) {
    for g in &sym.graphic {
        if g.points.len() >= 3 && g.closed && g.layer == Layer::Body {
            let pts: Vec<(f32, f32)> = g.points.iter().map(|p| w2s(el.to_world(*p, scale))).collect();
            let mut fill = rgb(t::MCU_FILL());
            fill.a = 0.94;
            out.push(Prim::Fill { pts, color: fill });
        }
    }
    let (x0, y0, x1, y1) = el.bbox(sym, scale);
    let pad = 6.0;
    if x1 - x0 > pad * 3.0 && y1 - y0 > pad * 3.0 {
        let ia = w2s((x0 + pad, y0 + pad));
        let ib = w2s((x1 - pad, y1 - pad));
        let mut inner = rgb(t::ACCENT());
        inner.a = 0.28;
        out.push(Prim::Stroke {
            pts: vec![(ia.0, ia.1), (ib.0, ia.1), (ib.0, ib.1), (ia.0, ib.1)],
            w: 1.0,
            color: inner,
            dashed: false,
            closed: true,
        });
        // Pin-1 方向圆点放在左下角，避开顶部引脚电平标注
        let notch = w2s((x0 + 16.0, y1 - 16.0));
        let mut halo = rgb(t::ACCENT());
        halo.a = 0.24;
        out.push(Prim::Fill { pts: circle_pts(notch, 6.0 * zoom, 14), color: halo });
        out.push(Prim::Fill { pts: circle_pts(notch, 3.2 * zoom, 14), color: rgb(t::ACCENT()) });
    }
    for g in &sym.graphic {
        if g.points.len() < 2 {
            continue;
        }
        let pts: Vec<(f32, f32)> = g.points.iter().map(|p| w2s(el.to_world(*p, scale))).collect();
        out.push(Prim::Stroke { pts, w: 2.0, color: rgb(t::BODY()), dashed: false, closed: g.closed });
    }
}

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
            fill.a = 0.90;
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
            Layer::Foreground => rgb(t::SIGNAL()),
        };
        let pts: Vec<(f32, f32)> = g.points.iter().map(|p| w2s(el.to_world(*p, scale))).collect();
        out.push(Prim::Stroke { pts, w: 2.0, color, dashed: false, closed: g.closed });
        if let Some(txt) = &g.text {
            let p = w2s(el.to_world(g.text_at, scale));
            out.push(Prim::Text { x: p.0, y: p.1, size: t::FS_BASE, color: rgb(t::TEXT()), text: txt.clone() });
        }
    }
}
