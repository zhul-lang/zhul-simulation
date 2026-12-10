//! 与 UI 框架无关的绘制指令（Prim）+ 场景编译器。
//!
//! `build_prims` 只产出数据；GPUI 用 `paint_prims` 执行，`--svg` 用 `svg::prims_to_svg` 序列化。
//! 以后换渲染后端只需重写执行器。

use gpui_kit::{point, px, rgb, PathBuilder, Rgba, Window};

use crate::model::routing::{crossing_hops, Seg};
use crate::model::library::builtin_mcu_symbol;
use crate::model::{rotate, Layer, Library, Scene, Symbol};
use crate::theme as t;

#[derive(Clone, Debug)]
pub enum Prim {
    Stroke { pts: Vec<(f32, f32)>, w: f32, color: Rgba, dashed: bool, closed: bool },
    Fill { pts: Vec<(f32, f32)>, color: Rgba },
    Rect { x: f32, y: f32, w: f32, h: f32, color: Rgba },
    Text { x: f32, y: f32, size: f32, color: Rgba, text: String },
}

// ── 场景编译成绘制指令 ──────────────────────────────────────────────
pub struct PrimsInput<'a> {
    pub lib: &'a Library,
    pub scene: &'a Scene,
    pub cam: (f32, f32),
    pub zoom: f32,
    pub selected: &'a [usize],
    pub rubber: Option<(f32, f32, f32, f32)>,
    pub ghost: &'a [(usize, (f32, f32))],
    /// 布线预览（世界坐标折线；正交或 45° 由调用方算好）
    pub wire_preview: Option<&'a [(f32, f32)]>,
    pub values: Option<&'a ElemValues>,
    #[allow(dead_code)] // 引脚电压标签由画布 overlay 层渲染
    pub pins: &'a std::collections::BTreeMap<String, (f64, String)>,
    pub nodes: &'a std::collections::BTreeMap<String, f64>,
    /// 当前选中的网（高亮）
    pub selected_nets: &'a [String],
    /// 光标悬停的网（预高亮）
    pub hover_net: Option<&'a str>,
    /// 光标悬停的引脚世界坐标（画吸附环）
    pub hover_pin: Option<(f32, f32)>,
    /// ERC 标注：(世界坐标, 是否 error)
    pub erc_marks: &'a [((f32, f32), bool)],
    /// 仿真探针（网名）
    pub probes: &'a [String],
    /// 是否绘制网格
    pub show_grid: bool,
    /// 视口裁剪（ZS_CULL）：只为画布可见区域（含边距）生成底图 Prim。GUI 画布 = true；SVG 导出/预览 = false（全量）。
    pub cull: bool,
    /// 预先算好的全场景走线（GUI 传缓存；None = 现算，供 SVG 导出/基准）
    pub segs: Option<&'a [Seg]>,
    /// `segs` 的空间索引（GUI 传缓存；None = 叠加层线性扫描）。必须与 `segs` 同源。
    pub seg_index: Option<&'a crate::engine::SegIndex>,
}

pub fn build_base_prims(inp: &PrimsInput<'_>) -> Vec<Prim> {
    let PrimsInput { lib, scene, cam, zoom, values, pins: _, nodes, .. } = *inp;

    // 借用组件包符号；MCU 没有组件包时用内置方块符号兜底（极少）
    let sym_of = |el: &crate::model::Element| -> std::borrow::Cow<'_, Symbol> {
        match lib.symbol_ref(el) {
            Some(s) => std::borrow::Cow::Borrowed(s),
            None => std::borrow::Cow::Owned(builtin_mcu_symbol(&el.id)),
        }
    };
    let mut out = Vec::new();
    let scale = scene.sheet.scale();
    let ox = t::CANVAS_X + t::RULER;
    let oy = t::CANVAS_Y + t::RULER;
    let w2s = |w: (f32, f32)| (ox + (w.0 - cam.0) * zoom, oy + (w.1 - cam.1) * zoom);
    let s2w = |s: (f32, f32)| ((s.0 - ox) / zoom + cam.0, (s.1 - oy) / zoom + cam.1);
    // 视口裁剪：可见世界矩形 + 边距（容纳 LED 光晕/引脚名等外溢绘制）
    let view = inp.cull.then(|| {
        let a = s2w((t::CANVAS_X, t::CANVAS_Y));
        let b = s2w((t::CANVAS_X + t::CANVAS_W, t::CANVAS_Y + t::CANVAS_H));
        let m = (40.0 / zoom).max(60.0);
        (a.0 - m, a.1 - m, b.0 + m, b.1 + m)
    });
    let visible = |r: (f32, f32, f32, f32)| view.map(|v| r.2 >= v.0 && r.0 <= v.2 && r.3 >= v.1 && r.1 <= v.3).unwrap_or(true);
    // 画布底
    out.push(Prim::Rect { x: t::CANVAS_X, y: t::CANVAS_Y, w: t::CANVAS_W, h: t::CANVAS_H, color: rgb(t::BG2()) });

    // 网格：20 主网格 + 100 粗网格（可关闭）
    if !inp.show_grid {
        // 直接跳过网格绘制
    } else {
    let mut minor = scene.sheet.grid.max(1.0);
    while minor * zoom < 8.0 {
        minor *= 5.0;
    }
    let major = minor * 5.0;
    let w0 = s2w((t::CANVAS_X, t::CANVAS_Y));
    let w1 = s2w((t::CANVAS_X + t::CANVAS_W, t::CANVAS_Y + t::CANVAS_H));
    let mut x = (w0.0 / minor).floor() * minor;
    while x < w1.0 {
        let sx = w2s((x, 0.0)).0;
        let is_major = ((x / major).round() * major - x).abs() < 0.01;
        out.push(Prim::Stroke {
            pts: vec![(sx, t::CANVAS_Y + t::RULER), (sx, t::CANVAS_Y + t::CANVAS_H)],
            w: 1.0,
            color: rgb(if is_major { t::GRID_MAJOR() } else { t::GRID_MINOR() }),
            dashed: false,
            closed: false,
        });
        x += minor;
    }
    let mut y = (w0.1 / minor).floor() * minor;
    while y < w1.1 {
        let sy = w2s((0.0, y)).1;
        let is_major = ((y / major).round() * major - y).abs() < 0.01;
        out.push(Prim::Stroke {
            pts: vec![(t::CANVAS_X + t::RULER, sy), (t::CANVAS_X + t::CANVAS_W, sy)],
            w: 1.0,
            color: rgb(if is_major { t::GRID_MAJOR() } else { t::GRID_MINOR() }),
            dashed: false,
            closed: false,
        });
        y += minor;
    }
    }

    // ── 连线（正交路由 + 交叉跳线 + 选中/悬停高亮）────────────────────
    let scale_now = scene.sheet.scale();
    // ZS_LAZY_PINS：画布传入缓存走线时不再为全部元件建障碍/引脚表；导出/基准（segs=None）现算同一份 scene_segments
    let t_seg = std::time::Instant::now();
    let segs: Vec<Seg> = match inp.segs {
        Some(s) => s.to_vec(),
        None => crate::model::routing::scene_segments(scene, lib),
    };
    let seg_ms = t_seg.elapsed().as_secs_f64() * 1000.0;
    // 结点用的引脚坐标按需查（语义同旧表：符号里没有的引脚 = None；有引脚无坐标 = (0,0)；重复 id 后者覆盖前者）
    let elem_index: std::collections::HashMap<&str, usize> =
        scene.elements.iter().enumerate().map(|(i, e)| (e.id.as_str(), i)).collect();
    let pin_pos = |r: &str| -> Option<(f32, f32)> {
        let (id, pin) = r.split_once('.')?;
        let el = &scene.elements[*elem_index.get(id)?];
        let sym = sym_of(el);
        if !sym.pins.iter().any(|p| p.id == pin) {
            return None;
        }
        Some(el.pin_world(&sym, pin, scale_now).unwrap_or((0.0, 0.0)))
    };
    // 路由对全部网执行（连通性不受影响）；只绘制/求跳线于可见线段——屏幕上的交叉点两条线段必然都可见
    let segs: Vec<Seg> = if view.is_some() {
        segs.into_iter()
            .filter(|s| visible((s.a.0.min(s.b.0), s.a.1.min(s.b.1), s.a.0.max(s.b.0), s.a.1.max(s.b.1))))
            .collect()
    } else {
        segs
    };
    for seg in &segs {
        let a = w2s(seg.a);
        let b = w2s(seg.b);
        let mut color = net_color(&seg.net);
        if let Some(v) = nodes.get(&seg.net) {
            let io = scene.io_v.unwrap_or(3.3).max(0.1);
            color.a = (0.30 + 0.70 * (v / io).clamp(0.0, 1.0)) as f32;
        }
        out.push(Prim::Stroke { pts: vec![a, b], w: 2.0, color, dashed: false, closed: false });
    }
    // 交叉跳线：不同网正交相交处，用背景色"打断"水平线再画半圆
    let t_hop = std::time::Instant::now();
    let hops = crossing_hops(&segs);
    let hop_ms = t_hop.elapsed().as_secs_f64() * 1000.0;
    if std::env::var("ZS_GUI_PERF_SPLIT").is_ok() {
        eprintln!("perf-split: segs {} ({:.2} ms，含建表) · hops {} ({:.2} ms)", segs.len(), seg_ms, hops.len(), hop_ms);
    }
    for (hx, hy) in hops {
        let c = w2s((hx, hy));
        let r = 5.0 * zoom;
        out.push(Prim::Stroke { pts: vec![(c.0 - r, c.1), (c.0 + r, c.1)], w: 5.0, color: rgb(t::BG2()), dashed: false, closed: false });
        let arc: Vec<(f32, f32)> = (0..=8)
            .map(|k| {
                let th = std::f32::consts::PI * (1.0 - k as f32 / 8.0);
                (c.0 + r * th.cos(), c.1 - r * th.sin())
            })
            .collect();
        out.push(Prim::Stroke { pts: arc, w: 2.0, color: rgb(t::SIGNAL()), dashed: false, closed: false });
    }
    // junction：实心节点。判定规则在 model/junctions.rs（主干网画 T 形接点，其它网沿用引脚处画点）
    for (net, pt) in crate::model::junctions::net_junctions(scene, |r| pin_pos(r)) {
        if !visible((pt.0, pt.1, pt.0, pt.1)) {
            continue;
        }
        let c = w2s(pt);
        out.push(Prim::Fill { pts: circle_pts(c, 3.0 * zoom, 10), color: net_color(&net) });
    }
    // 引脚连接查询表：(元件 id, 引脚 id) → 所属网名，用于在引脚端绘制焊盘/连接点
    let mut pin_net: std::collections::HashMap<(&str, &str), &str> = std::collections::HashMap::new();
    for (net, refs) in &scene.nets {
        for r in refs {
            if let Some((eid, pid)) = r.split_once('.') {
                pin_net.insert((eid, pid), net.as_str());
            }
        }
    }
    // 元件（分层渲染：主体填充 → 发光光晕 → 符号描边 → IC 细节 → 引脚线与端头焊盘）
    for (i, el) in scene.elements.iter().enumerate() {
        let sym = sym_of(el);
        if !visible(el.bbox(&sym, scale)) {
            continue;
        }
        // 1. 封闭主体填充：让元器件从网格背景中清晰浮起，不再是空心线框
        for g in &sym.graphic {
            if g.points.len() >= 3 && g.closed && g.layer == Layer::Body {
                let pts: Vec<(f32, f32)> = g.points.iter().map(|p| w2s(el.to_world(*p, scale))).collect();
                let mut fill_col = match el.component.as_str() {
                    "mcu" => rgb(t::MCU_FILL()),
                    "dc-source" => {
                        let mut c = rgb(t::POWER());
                        c.a = 0.10;
                        c
                    }
                    "led" => {
                        let mut c = rgb(t::LED());
                        c.a = 0.12;
                        c
                    }
                    _ => rgb(t::COMP_FILL()),
                };
                if el.component != "dc-source" && el.component != "led" {
                    fill_col.a = 0.88;
                }
                out.push(Prim::Fill { pts, color: fill_col });
            }
        }
        // 2. LED 仿真亮度：三层径向柔光晕（外晕 + 中光 + 亮核）
        let reading = values
            .and_then(|m| m.get(&el.id).copied())
            .or_else(|| scene.values.get(&el.id).map(|v| (v.voltage_v as f64, v.current_a as f64, v.brightness.map(|b| b as f64))));
        if let Some((_, _, Some(b))) = reading {
            let bf = (b as f32).clamp(0.0, 1.0);
            let c = w2s(el.to_world((0.0, 0.0), scale));
            for (r_mul, alpha) in [
                (16.0 + 34.0 * bf, 0.06 + 0.14 * bf),
                (10.0 + 22.0 * bf, 0.12 + 0.24 * bf),
                (5.0 + 10.0 * bf, 0.24 + 0.44 * bf),
            ] {
                let mut col = rgb(t::LED());
                col.a = alpha;
                out.push(Prim::Fill { pts: circle_pts(c, r_mul * zoom, 28), color: col });
            }
        }
        // 3. 符号图形描边与内部文字
        for g in &sym.graphic {
            if g.points.len() < 2 {
                continue;
            }
            let color = match g.layer {
                Layer::Body => rgb(t::BODY()),
                Layer::Background => rgb(t::LINE2()),
                Layer::Foreground => rgb(t::SIGNAL()),
            };
            let stroke_w = if g.layer == Layer::Body { 2.1 } else { 1.8 };
            let pts: Vec<(f32, f32)> = g.points.iter().map(|p| w2s(el.to_world(*p, scale))).collect();
            out.push(Prim::Stroke { pts, w: stroke_w, color, dashed: false, closed: g.closed });
            if let Some(txt) = &g.text {
                let p = w2s(el.to_world(g.text_at, scale));
                out.push(Prim::Text { x: p.0, y: p.1, size: t::FS_BASE, color: rgb(t::TEXT()), text: txt.clone() });
            }
        }
        // 4. MCU 封装细节：芯片内框线 + 左上角 Pin-1 方向圆点
        if el.component == "mcu" {
            let (x0, y0, x1, y1) = el.bbox(&sym, scale);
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
                let notch = w2s((x0 + 16.0, y0 + 16.0));
                out.push(Prim::Fill { pts: circle_pts(notch, 3.5 * zoom, 12), color: rgb(t::ACCENT()) });
            }
        }
        // 5. 引脚短线与端头焊盘（已连网 = 实心网色焊点；未连网 = 空心端子圈）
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
                let r = 3.0 * zoom;
                out.push(Prim::Fill { pts: circle_pts(a, r, 12), color: rgb(t::BG2()) });
                out.push(Prim::Stroke { pts: circle_pts(a, r, 12), w: 1.4, color: rgb(t::PIN_PAD()), dashed: false, closed: true });
            }
            if el.component == "mcu" {
                out.push(Prim::Text { x: a.0 + 4.0, y: a.1 - 4.0, size: t::FS_XS, color: rgb(t::TEXT2()), text: pin.id.clone() });
            }
        }
        let _ = i;
    }
    // 子图（层级图纸）：矩形 + 标题条 + 端口
    for sh in &scene.subsheets {
        let (x0, y0, x1, y1) = sh.rect();
        let a = w2s((x0, y0));
        let b = w2s((x1, y1));
        out.push(Prim::Rect { x: a.0, y: a.1, w: b.0 - a.0, h: b.1 - a.1, color: rgb(t::BG2()) });
        out.push(Prim::Stroke { pts: vec![a, (b.0, a.1), (b.0, b.1), (a.0, b.1)], w: 1.4, color: rgb(t::LINE2()), dashed: false, closed: true });
        let head = w2s((x0, y0 + 22.0));
        out.push(Prim::Stroke { pts: vec![(a.0, head.1), (b.0, head.1)], w: 1.0, color: rgb(t::LINE()), dashed: false, closed: false });
        out.push(Prim::Text { x: a.0 + 8.0, y: a.1 + 6.0, size: t::FS_SM, color: rgb(t::TEXT()), text: format!("▣ {}", sh.name) });
        for p in &sh.ports {
            let pos = sh.port_pos(p);
            let s0 = w2s(pos);
            let dir = if p.side == crate::model::PortSide::Left { 1.0 } else { -1.0 };
            out.push(Prim::Stroke { pts: vec![s0, (s0.0 + dir * 18.0, s0.1)], w: 2.0, color: rgb(t::SIGNAL()), dashed: false, closed: false });
            out.push(Prim::Text { x: s0.0 + dir * 22.0, y: s0.1 - 8.0, size: t::FS_XS, color: rgb(t::TEXT2()), text: p.name.clone() });
        }
    }
    // 总线：粗线 + 名字
    for bus in &scene.buses {
        let pts: Vec<(f32, f32)> = bus.points.iter().map(|p| w2s(*p)).collect();
        if pts.len() >= 2 {
            out.push(Prim::Stroke { pts, w: 6.0, color: rgb(t::ACCENT()), dashed: false, closed: false });
        }
        if let (Some(a), Some(b)) = (bus.points.first(), bus.points.last()) {
            let mid = w2s(((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0));
            out.push(Prim::Text { x: mid.0, y: mid.1 - 12.0, size: t::FS_XS, color: rgb(t::ACCENT()), text: format!("⧉ {}", bus.name) });
        }
    }
    // 网络标签（文字；GPUI 由 overlay 显示，SVG 走 Prim::Text）
    for l in &scene.net_labels {
        let p = w2s((l.x, l.y));
        let prefix = if l.kind.is_global() { "◈ " } else { "" };
        out.push(Prim::Text {
            x: p.0,
            y: p.1 - 10.0,
            size: t::FS_XS,
            color: if l.kind.is_global() { rgb(t::ACCENT()) } else { rgb(t::SIGNAL()) },
            text: format!("{prefix}{}", l.text),
        });
    }
    out
}



pub fn paint_prims(window: &mut Window, prims: &[Prim]) {
    for prim in prims {
        match prim {
            Prim::Rect { x, y, w, h, color } => {
                if *w <= 0.0 || *h <= 0.0 {
                    continue;
                }
                window.paint_quad(gpui_kit::quad(
                    gpui_kit::Bounds { origin: point(px(*x), px(*y)), size: gpui_kit::size(px(*w), px(*h)) },
                    px(0.),
                    *color,
                    px(0.),
                    gpui_kit::transparent_black(),
                    Default::default(),
                ));
            }
            Prim::Stroke { pts, w, color, dashed, closed } => {
                if pts.len() < 2 {
                    continue;
                }
                let mut b = PathBuilder::stroke(px(*w));
                if *dashed {
                    b = b.dash_array(&[px(6.0), px(4.0)]);
                }
                b.move_to(point(px(pts[0].0), px(pts[0].1)));
                for p in &pts[1..] {
                    b.line_to(point(px(p.0), px(p.1)));
                }
                if *closed {
                    b.close();
                }
                if let Ok(path) = b.build() {
                    window.paint_path(path, *color);
                }
            }
            Prim::Fill { pts, color } => {
                if pts.len() < 3 {
                    continue;
                }
                let mut b = PathBuilder::fill();
                b.move_to(point(px(pts[0].0), px(pts[0].1)));
                for p in &pts[1..] {
                    b.line_to(point(px(p.0), px(p.1)));
                }
                b.close();
                if let Ok(path) = b.build() {
                    window.paint_path(path, *color);
                }
            }
            Prim::Text { .. } => {}
        }
    }
}

pub fn circle_pts(c: (f32, f32), r: f32, n: usize) -> Vec<(f32, f32)> {
    (0..n)
        .map(|i| {
            let a = i as f32 / n as f32 * std::f32::consts::TAU;
            (c.0 + r * a.cos(), c.1 + r * a.sin())
        })
        .collect()
}

pub fn rgba_u32(c: Rgba) -> u32 {
    let r = (c.r * 255.0).round() as u32;
    let g = (c.g * 255.0).round() as u32;
    let b = (c.b * 255.0).round() as u32;
    (r << 16) | (g << 8) | b
}

pub fn net_color(net: &str) -> Rgba {
    let up = net.to_ascii_uppercase();
    if up.contains("GND") {
        rgb(t::GROUND())
    } else if up.contains("VCC") || up.contains("V33") || up.starts_with('V') {
        rgb(t::POWER())
    } else {
        rgb(t::SIGNAL())
    }
}


/// 叠加层（每帧重建）：选中框、网络高亮、连线预览、ERC 标注、吸附环、ghost、框选。
pub fn build_overlay_prims(inp: &PrimsInput<'_>) -> Vec<Prim> {
    let PrimsInput { lib, scene, cam, zoom, selected, rubber, ghost, wire_preview, values: _, pins: _, nodes, selected_nets, hover_net, hover_pin, erc_marks, probes, show_grid: _, cull: _, segs: _, seg_index: _ } = *inp;
    let sym_of = |el: &crate::model::Element| -> std::borrow::Cow<'_, Symbol> {
        match lib.symbol_ref(el) {
            Some(s) => std::borrow::Cow::Borrowed(s),
            None => std::borrow::Cow::Owned(builtin_mcu_symbol(&el.id)),
        }
    };
    let scale = scene.sheet.scale();
    let ox = t::CANVAS_X + t::RULER;
    let oy = t::CANVAS_Y + t::RULER;
    let w2s = |w: (f32, f32)| (ox + (w.0 - cam.0) * zoom, oy + (w.1 - cam.1) * zoom);
    let s2w = |s: (f32, f32)| ((s.0 - ox) / zoom + cam.0, (s.1 - oy) / zoom + cam.1);
    // 视口裁剪（P2 脏区）：与底图同一可见世界矩形 + 边距；cull=false（SVG/PDF 导出）时全部可见
    let view = inp.cull.then(|| {
        let a = s2w((t::CANVAS_X, t::CANVAS_Y));
        let b = s2w((t::CANVAS_X + t::CANVAS_W, t::CANVAS_Y + t::CANVAS_H));
        let m = (40.0 / zoom).max(60.0);
        (a.0 - m, a.1 - m, b.0 + m, b.1 + m)
    });
    let visible = |r: (f32, f32, f32, f32)| view.map(|v| r.2 >= v.0 && r.0 <= v.2 && r.3 >= v.1 && r.1 <= v.3).unwrap_or(true);
    let seg_visible = |s: &Seg| visible((s.a.0.min(s.b.0), s.a.1.min(s.b.1), s.a.0.max(s.b.0), s.a.1.max(s.b.1)));
    let mut out = Vec::new();
    // 选中元件：柔和强调色底罩 + 虚线选框 + 四角控制手柄
    for (i, el) in scene.elements.iter().enumerate() {
        if !selected.contains(&i) {
            continue;
        }
        let sym = sym_of(el);
        let (x0, y0, x1, y1) = el.bbox(&sym, scale);
        let a = w2s((x0 - 8.0, y0 - 8.0));
        let b = w2s((x1 + 8.0, y1 + 8.0));
        let mut wash = rgb(t::ACCENT());
        wash.a = 0.07;
        out.push(Prim::Rect { x: a.0, y: a.1, w: b.0 - a.0, h: b.1 - a.1, color: wash });
        out.push(Prim::Stroke { pts: vec![(a.0, a.1), (b.0, a.1), (b.0, b.1), (a.0, b.1)], w: 1.2, color: rgb(t::ACCENT()), dashed: true, closed: true });
        let hs = 5.0;
        for (cx, cy) in [(a.0, a.1), (b.0, a.1), (b.0, b.1), (a.0, b.1)] {
            out.push(Prim::Rect { x: cx - hs * 0.5, y: cy - hs * 0.5, w: hs, h: hs, color: rgb(t::ACCENT()) });
        }
    }
    // 选中/悬停网：加粗高亮；探针网：光晕 + 三角标记（几何来自同一 all_segments）
    if !selected_nets.is_empty() || hover_net.is_some() || !probes.is_empty() {
        let owned;
        let segs: &[Seg] = match inp.segs {
            Some(s) => s,
            None => {
                owned = crate::model::routing::scene_segments(scene, lib);
                &owned
            }
        };
        let sel_set: std::collections::HashSet<&str> = selected_nets.iter().map(String::as_str).collect();
        let probe_set: std::collections::HashSet<&str> = probes.iter().map(String::as_str).collect();
        // 视口候选：有索引且裁剪时只遍历可见格子里的线段（升序 = 原顺序），否则线性扫描
        let cand: Option<Vec<usize>> = match (view, inp.seg_index) {
            (Some(v), Some(ix)) if ix.len() == segs.len() => ix.candidates(crate::engine::Rect::new(v.0, v.1, v.2, v.3)),
            _ => None,
        };
        let iter: Box<dyn Iterator<Item = &Seg>> = match &cand {
            Some(c) => Box::new(c.iter().map(|&i| &segs[i])),
            None => Box::new(segs.iter()),
        };
        for seg in iter {
            let selected_hit = sel_set.contains(seg.net.as_str());
            let hovered = hover_net == Some(seg.net.as_str());
            let probed = probe_set.contains(seg.net.as_str());
            if (!selected_hit && !hovered && !probed) || !seg_visible(seg) {
                continue;
            }
            let a = w2s(seg.a);
            let b = w2s(seg.b);
            if probed && !selected_hit && !hovered {
                let mut glow = rgb(t::SIGNAL());
                glow.a = 0.25;
                out.push(Prim::Stroke { pts: vec![a, b], w: 6.0, color: glow, dashed: false, closed: false });
            }
            let color = if selected_hit { rgb(t::ACCENT()) } else { net_color(&seg.net) };
            out.push(Prim::Stroke { pts: vec![a, b], w: if selected_hit { 3.6 } else { 3.0 }, color, dashed: false, closed: false });
        }
        // 探针标记：每条探针网取（全场景）第一段中点画三角；中点不在视口内则不画
        let mut first_seg: std::collections::HashMap<&str, &Seg> = std::collections::HashMap::new();
        if !probes.is_empty() {
            for s in segs.iter().filter(|s| probe_set.contains(s.net.as_str())) {
                first_seg.entry(s.net.as_str()).or_insert(s);
            }
        }
        for net in probes {
            if let Some(seg) = first_seg.get(net.as_str()) {
                let mw = ((seg.a.0 + seg.b.0) / 2.0, (seg.a.1 + seg.b.1) / 2.0);
                if !visible((mw.0, mw.1, mw.0, mw.1)) {
                    continue;
                }
                let m = w2s(mw);
                let r = 5.0;
                out.push(Prim::Fill { pts: vec![(m.0, m.1 - r), (m.0 - r, m.1 + r), (m.0 + r, m.1 + r)], color: rgb(t::SIGNAL()) });
            }
        }
    }
    // 网络高亮联动：选中网的每个引脚画强调色圆环（几何推导在 model/net_highlight.rs）
    if !selected_nets.is_empty() {
        for (_, _, p) in crate::model::net_highlight::net_pin_points(scene, lib, selected_nets) {
            if !visible((p.0, p.1, p.0, p.1)) {
                continue;
            }
            let c = w2s(p);
            out.push(Prim::Stroke { pts: circle_pts(c, 6.0 * zoom, 16), w: 2.0, color: rgb(t::ACCENT()), dashed: false, closed: true });
        }
    }
    // 连线预览（起点 → 光标）
    if let Some(pts) = wire_preview {
        let screen: Vec<(f32, f32)> = pts.iter().map(|p| w2s(*p)).collect();
        if screen.len() >= 2 {
            out.push(Prim::Stroke { pts: screen, w: 1.5, color: rgb(t::ACCENT()), dashed: true, closed: false });
        }
    }
    // ERC 标注：错误红圈 / 警告橙圈
    for (p, is_error) in erc_marks {
        let c = w2s(*p);
        let color = if *is_error { rgb(t::POWER()) } else { rgb(t::WARN()) };
        let r = 7.0 * zoom;
        out.push(Prim::Stroke { pts: circle_pts(c, r, 18), w: 1.6, color, dashed: true, closed: true });
        out.push(Prim::Stroke { pts: vec![(c.0 - r, c.1 - r), (c.0 + r, c.1 + r)], w: 1.4, color, dashed: false, closed: false });
    }
    // 悬停引脚：吸附环
    if let Some(hp) = hover_pin {
        let c = w2s(hp);
        let ring = circle_pts(c, 9.0 * zoom, 20);
        out.push(Prim::Stroke { pts: ring, w: 1.5, color: rgb(t::ACCENT()), dashed: false, closed: true });
    }
    // 拖拽 ghost：拖动开始时每个选中元件的虚线原位框
    for (i, (ox, oy)) in ghost {
        if let Some(el) = scene.elements.get(*i) {
            let sym = sym_of(el);
            let (x0, y0, x1, y1) = el.bbox(&sym, scale);
            let dx = ox - el.x;
            let dy = oy - el.y;
            let a = w2s((x0 + dx, y0 + dy));
            let b = w2s((x1 + dx, y1 + dy));
            out.push(Prim::Stroke {
                pts: vec![(a.0, a.1), (b.0, a.1), (b.0, b.1), (a.0, b.1)],
                w: 1.0,
                color: rgb(t::TEXT3()),
                dashed: true,
                closed: true,
            });
        }
    }
    // 框选橡皮筋
    if let Some((sx, sy, ex, ey)) = rubber {
        let a = w2s((sx.min(ex), sy.min(ey)));
        let b = w2s((sx.max(ex), sy.max(ey)));
        out.push(Prim::Fill {
            pts: vec![(a.0, a.1), (b.0, a.1), (b.0, b.1), (a.0, b.1)],
            color: {
                let mut c = rgb(t::ACCENT());
                c.a = 0.12;
                c
            },
        });
        out.push(Prim::Stroke {
            pts: vec![(a.0, a.1), (b.0, a.1), (b.0, b.1), (a.0, b.1)],
            w: 1.0,
            color: rgb(t::ACCENT()),
            dashed: true,
            closed: true,
        });
    }

    let _ = nodes;
    out
}

/// 完整 Prim：底图（可缓存）+ 叠加层（每帧）。等价于旧 `build_prims` 的输出。
pub fn build_prims(inp: &PrimsInput<'_>) -> Vec<Prim> {
    let mut out = build_base_prims(inp);
    out.extend(build_overlay_prims(inp));
    out
}

/// 元件读数表：元件 id → (电压 V, 电流 A, 亮度 0..1)。
pub type ElemValues = std::collections::BTreeMap<String, (f64, f64, Option<f64>)>;

#[cfg(test)]
mod component_render_tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn component_body_fills_led_bloom_and_selection_handles_emitted() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf();
        let lib = Library::load(&root);
        let scene = Scene::load(&root.join("gui/scenes/led.zsch.json")).expect("load led scene");
        let empty_pins = BTreeMap::new();
        let empty_nodes = BTreeMap::new();
        let mut vals: ElemValues = BTreeMap::new();
        vals.insert("D1".into(), (2.04, 0.00356, Some(0.5)));
        let inp = PrimsInput {
            lib: &lib,
            scene: &scene,
            cam: (0.0, 0.0),
            zoom: 1.0,
            selected: &[1],
            rubber: None,
            ghost: &[],
            wire_preview: None,
            values: Some(&vals),
            pins: &empty_pins,
            nodes: &empty_nodes,
            selected_nets: &[],
            hover_net: None,
            hover_pin: None,
            erc_marks: &[],
            probes: &[],
            show_grid: false,
            cull: false,
            segs: None,
            seg_index: None,
        };
        let base = build_base_prims(&inp);
        let fills = base.iter().filter(|p| matches!(p, Prim::Fill { .. })).count();
        // 至少包含：器件主体填充 + 3 层 LED 光晕 + MCU Pin-1 圆点 + 引脚焊盘
        assert!(fills >= 10, "期望至少 10 个填充图元，实际 {fills}");

        let overlay = build_overlay_prims(&inp);
        let rects = overlay.iter().filter(|p| matches!(p, Prim::Rect { .. })).count();
        // 选中 1 个元件：1 个柔和底罩 + 4 个角点控制手柄 = 5 个 Rect
        assert_eq!(rects, 5, "选中单个元件应生成 1 底罩 + 4 角点手柄");
    }

    #[test]
    fn format_si_formats_engineering_units() {
        use crate::ui::canvas::format_si;
        assert_eq!(format_si(330.0, "Ω"), "330 Ω");
        assert_eq!(format_si(4_700.0, "Ω"), "4.7 kΩ");
        assert_eq!(format_si(10_000.0, "Ω"), "10 kΩ");
        assert_eq!(format_si(100e-9, "F"), "100 nF");
        assert_eq!(format_si(3.3, "V"), "3.3 V");
    }
}
