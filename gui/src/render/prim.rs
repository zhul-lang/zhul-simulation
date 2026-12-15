//! 与 UI 框架无关的绘制指令（Prim）+ 场景编译器。
//!
//! `build_prims` 只产出数据；GPUI 用 `paint_prims` 执行，`--svg` 用 `svg::prims_to_svg` 序列化。
//! 以后换渲染后端只需重写执行器。

use gpui_kit::{point, px, rgb, PathBuilder, Rgba, Window};

use crate::model::routing::{crossing_hops, Seg};
use crate::model::library::builtin_mcu_symbol;
use crate::model::{Library, Scene, Symbol};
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
    let PrimsInput { lib, scene, cam, zoom, values, pins, nodes, .. } = *inp;

    // 借用组件包符号；MCU 没有组件包时用内置方块符号兜底（极少）
    let sym_of = |el: &crate::model::Element| -> std::borrow::Cow<'_, Symbol> {
        match lib.symbol_ref(el) {
            Some(s) => std::borrow::Cow::Borrowed(s),
            None => std::borrow::Cow::Owned(builtin_mcu_symbol(el)),
        }
    };
    let mut out = Vec::new();
    let scale = scene.sheet.scale();
    let (cx0, cy0, cw, ch) = (t::canvas_x(), t::canvas_y(), t::canvas_w(), t::canvas_h());
    let ox = cx0 + t::RULER;
    let oy = cy0 + t::RULER;
    let w2s = |w: (f32, f32)| (ox + (w.0 - cam.0) * zoom, oy + (w.1 - cam.1) * zoom);
    let s2w = |s: (f32, f32)| ((s.0 - ox) / zoom + cam.0, (s.1 - oy) / zoom + cam.1);
    // 视口裁剪：可见世界矩形 + 边距（容纳 LED 光晕/引脚名等外溢绘制）
    let view = inp.cull.then(|| {
        let a = s2w((cx0, cy0));
        let b = s2w((cx0 + cw, cy0 + ch));
        let m = (40.0 / zoom).max(60.0);
        (a.0 - m, a.1 - m, b.0 + m, b.1 + m)
    });
    let visible = |r: (f32, f32, f32, f32)| view.map(|v| r.2 >= v.0 && r.0 <= v.2 && r.3 >= v.1 && r.1 <= v.3).unwrap_or(true);
    // 画布底
    out.push(Prim::Rect { x: cx0, y: cy0, w: cw, h: ch, color: rgb(t::BG2()) });

    // 现代点阵画布网格（Figma / Flux.ai 风格）：细腻点阵 + 极轻主参考线
    if !inp.show_grid {
        // 直接跳过网格绘制
    } else {
        let mut minor = scene.sheet.grid.max(1.0);
        while minor * zoom < 14.0 {
            minor *= 2.0;
        }
        let major = minor * 5.0;
        let w0 = s2w((cx0, cy0));
        let w1 = s2w((cx0 + cw, cy0 + ch));
        // 极轻主网格线
        let mut major_col = rgb(t::GRID_MAJOR());
        major_col.a = 0.45;
        let mut gx = (w0.0 / major).floor() * major;
        while gx < w1.0 {
            let sx = w2s((gx, 0.0)).0;
            out.push(Prim::Stroke {
                pts: vec![(sx, cy0 + t::RULER), (sx, cy0 + ch)],
                w: 1.0,
                color: major_col,
                dashed: false,
                closed: false,
            });
            gx += major;
        }
        let mut gy = (w0.1 / major).floor() * major;
        while gy < w1.1 {
            let sy = w2s((0.0, gy)).1;
            out.push(Prim::Stroke {
                pts: vec![(cx0 + t::RULER, sy), (cx0 + cw, sy)],
                w: 1.0,
                color: major_col,
                dashed: false,
                closed: false,
            });
            gy += major;
        }
        // 细腻交点点阵
        let mut dot_col = rgb(t::LINE2());
        dot_col.a = 0.45;
        let mut x = (w0.0 / minor).floor() * minor;
        while x < w1.0 {
            let sx = w2s((x, 0.0)).0;
            let mut y = (w0.1 / minor).floor() * minor;
            while y < w1.1 {
                let sy = w2s((0.0, y)).1;
                if sx >= cx0 + t::RULER && sy >= cy0 + t::RULER {
                    out.push(Prim::Rect { x: sx - 0.8, y: sy - 0.8, w: 1.6, h: 1.6, color: dot_col });
                }
                y += minor;
            }
            x += minor;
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
        if let Some(&v) = nodes.get(&seg.net) {
            let io = scene.io_v.unwrap_or(3.3).max(0.1);
            let ratio = (v / io).clamp(0.0, 1.0) as f32;
            color.a = 0.58 + 0.42 * ratio;
        }
        out.push(Prim::Stroke { pts: vec![a, b], w: 1.9, color, dashed: false, closed: false });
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
    // 元件（委托给 render::components 现代化分层渲染器）
    for el in &scene.elements {
        let sym = sym_of(el);
        if !visible(el.bbox(&sym, scale)) {
            continue;
        }
        let reading = values
            .and_then(|m| m.get(&el.id).copied())
            .or_else(|| scene.values.get(&el.id).map(|v| (v.voltage_v as f64, v.current_a as f64, v.brightness.map(|b| b as f64))));
        crate::render::components::emit_component_prims(
            &mut out,
            el,
            &sym,
            lib,
            scale,
            zoom,
            &w2s,
            reading,
            pins,
            &pin_net,
        );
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
    // 远程标签接线旗标（KiCad / 嘉立创风格尖头网络端口标记）
    if !scene.label_nets.is_empty() {
        let fz = zoom.clamp(0.15, 4.0);
        for (_pin_ref, net, tip, dir) in crate::model::routing::remote_port_stubs(scene, lib) {
            let sp = w2s(tip);
            let col = net_color(&net);
            let mut fill = rgb(t::BG0());
            fill.a = 0.94;
            let fw = (net.chars().count() as f32 * 6.2 + 12.0).max(26.0) * fz;
            let fh = 13.0 * fz;
            let hh = fh * 0.5;
            let pt = 5.5 * fz;
            let pts = if dir.0 > 0.5 {
                // 向右伸出：左尖右平
                vec![(sp.0, sp.1), (sp.0 + pt, sp.1 - hh), (sp.0 + pt + fw, sp.1 - hh), (sp.0 + pt + fw, sp.1 + hh), (sp.0 + pt, sp.1 + hh)]
            } else if dir.0 < -0.5 {
                // 向左伸出：右尖左平
                vec![(sp.0, sp.1), (sp.0 - pt, sp.1 - hh), (sp.0 - pt - fw, sp.1 - hh), (sp.0 - pt - fw, sp.1 + hh), (sp.0 - pt, sp.1 + hh)]
            } else if dir.1 < -0.5 {
                // 向上伸出：下尖上平
                vec![(sp.0, sp.1), (sp.0 - fw * 0.5, sp.1 - pt), (sp.0 - fw * 0.5, sp.1 - pt - fh), (sp.0 + fw * 0.5, sp.1 - pt - fh), (sp.0 + fw * 0.5, sp.1 - pt)]
            } else {
                // 向下伸出：上尖下平
                vec![(sp.0, sp.1), (sp.0 - fw * 0.5, sp.1 + pt), (sp.0 - fw * 0.5, sp.1 + pt + fh), (sp.0 + fw * 0.5, sp.1 + pt + fh), (sp.0 + fw * 0.5, sp.1 + pt)]
            };
            out.push(Prim::Fill { pts: pts.clone(), color: fill });
            out.push(Prim::Stroke { pts, w: (1.2 * fz).max(0.8), color: col, dashed: false, closed: true });
            let tx = if dir.0 > 0.5 {
                sp.0 + pt + 4.0 * fz
            } else if dir.0 < -0.5 {
                sp.0 - pt - fw + 4.0 * fz
            } else {
                sp.0 - fw * 0.5 + 4.0 * fz
            };
            let ty = if dir.1 < -0.5 {
                sp.1 - pt - fh * 0.25
            } else if dir.1 > 0.5 {
                sp.1 + pt + fh * 0.78
            } else {
                sp.1 + 3.5 * fz
            };
            out.push(Prim::Text { x: tx, y: ty, size: (t::FS_XS - 1.0).max(8.5) * fz, color: col, text: net });
        }
    }
    // 不连接标记（No-Connect `×`）：标准蓝色 × 符号画在引脚端点上
    if !scene.no_connects.is_empty() {
        let nc_col = rgb(t::ACCENT());
        let r = (5.0 * zoom).clamp(3.0, 12.0);
        for nc_ref in &scene.no_connects {
            let Some((eid, pid)) = nc_ref.split_once('.') else { continue };
            let Some(el) = scene.elements.iter().find(|e| e.id == eid) else { continue };
            let sym = lib.symbol_for(el);
            let Some(pin) = sym.pins.iter().find(|p| p.id == pid) else { continue };
            let sp = w2s(el.to_world(pin.at, scale));
            out.push(Prim::Stroke {
                pts: vec![(sp.0 - r, sp.1 - r), (sp.0 + r, sp.1 + r)],
                w: (1.8 * zoom).clamp(1.2, 3.0),
                color: nc_col,
                dashed: false,
                closed: false,
            });
            out.push(Prim::Stroke {
                pts: vec![(sp.0 - r, sp.1 + r), (sp.0 + r, sp.1 - r)],
                w: (1.8 * zoom).clamp(1.2, 3.0),
                color: nc_col,
                dashed: false,
                closed: false,
            });
        }
    }
    // ── 学术工程风模块分区框（单色细实线、支持紧贴外框连续共边拼接 + 左上角直角内嵌标题格）──
    for m in &scene.modules {
        let p0 = w2s((m.x, m.y));
        let p1 = w2s((m.x + m.w, m.y + m.h));
        let frame_col = rgb(t::LINE2());
        let box_pts = vec![p0, (p1.0, p0.1), p1, (p0.0, p1.1)];
        out.push(Prim::Stroke {
            pts: box_pts,
            w: (1.15 * zoom).clamp(0.9, 1.8),
            color: frame_col,
            dashed: m.dashed,
            closed: true,
        });
        // 左上角内嵌直角标题栏底线（学术图纸规范：无圆角、无彩色底块）
        let hdr_h = 26.0f32.min(m.h * 0.25);
        let hdr_w = (m.w).min(360.0);
        let hp0 = w2s((m.x, m.y));
        let hp1 = w2s((m.x + hdr_w, m.y + hdr_h));
        let mut hdr_bg = rgb(t::BG1());
        hdr_bg.a = 0.85;
        out.push(Prim::Rect {
            x: hp0.0,
            y: hp0.1,
            w: (hp1.0 - hp0.0).max(0.0),
            h: (hp1.1 - hp0.1).max(0.0),
            color: hdr_bg,
        });
        out.push(Prim::Stroke {
            pts: vec![w2s((m.x, m.y + hdr_h)), w2s((m.x + hdr_w, m.y + hdr_h)), w2s((m.x + hdr_w, m.y))],
            w: (0.9 * zoom).clamp(0.75, 1.4),
            color: frame_col,
            dashed: false,
            closed: false,
        });
        // 模块标题文本（供 SVG/PDF 导出；画布上由 canvas.rs 渲染高清文本）
        let z_m = zoom.clamp(0.15, 4.0);
        let tp = w2s((m.x + 8.0, m.y + 17.0));
        out.push(Prim::Text {
            x: tp.0,
            y: tp.1,
            size: (11.5 * z_m).clamp(4.0, 24.0),
            color: rgb(t::TEXT()),
            text: if m.subtitle.is_empty() {
                m.title.clone()
            } else {
                format!("{}  —  {}", m.title, m.subtitle)
            },
        });
    }

    // ── 标准工程大框（带 A-D / 1-6 坐标分格）+ 右下角项目描述标题栏（Title Block）─────
    if let Some(ref tb) = scene.title_block {
        let m = 28.0f32;
        let w = scene.sheet.w;
        let h = scene.sheet.h;
        let border_col = rgb(t::LINE2());
        let outer = [w2s((0.0, 0.0)), w2s((w, 0.0)), w2s((w, h)), w2s((0.0, h))];
        let inner = [w2s((m, m)), w2s((w - m, m)), w2s((w - m, h - m)), w2s((m, h - m))];
        out.push(Prim::Stroke { pts: outer.to_vec(), w: 1.8, color: border_col, dashed: false, closed: true });
        out.push(Prim::Stroke { pts: inner.to_vec(), w: 1.1, color: border_col, dashed: false, closed: true });
        // 顶部与底部 6 等分坐标分格线（1..6）
        let cols = 6usize;
        for c in 1..cols {
            let x = m + (w - 2.0 * m) * (c as f32 / cols as f32);
            out.push(Prim::Stroke { pts: vec![w2s((x, 0.0)), w2s((x, m))], w: 0.9, color: border_col, dashed: false, closed: false });
            out.push(Prim::Stroke { pts: vec![w2s((x, h - m)), w2s((x, h))], w: 0.9, color: border_col, dashed: false, closed: false });
        }
        // 左右 4 等分坐标分格线（A..D）
        let rows = 4usize;
        for r in 1..rows {
            let y = m + (h - 2.0 * m) * (r as f32 / rows as f32);
            out.push(Prim::Stroke { pts: vec![w2s((0.0, y)), w2s((m, y))], w: 0.9, color: border_col, dashed: false, closed: false });
            out.push(Prim::Stroke { pts: vec![w2s((w - m, y)), w2s((w, y))], w: 0.9, color: border_col, dashed: false, closed: false });
        }
        // 右下角项目描述标题栏（4 行标准工程表格）
        let tb_w = 540.0f32.min((w - 2.0 * m).max(200.0));
        let tb_h = 148.0f32;
        let tx0 = w - m - tb_w;
        let ty0 = h - m - tb_h;
        let p_tl = w2s((tx0, ty0));
        let p_br = w2s((w - m, h - m));
        out.push(Prim::Rect {
            x: p_tl.0,
            y: p_tl.1,
            w: (p_br.0 - p_tl.0).max(0.0),
            h: (p_br.1 - p_tl.1).max(0.0),
            color: rgb(t::BG0()),
        });
        let tb_box = [p_tl, w2s((w - m, ty0)), p_br, w2s((tx0, h - m))];
        out.push(Prim::Stroke { pts: tb_box.to_vec(), w: 1.6, color: border_col, dashed: false, closed: true });
        for dy in [44.0f32, 84.0, 116.0] {
            out.push(Prim::Stroke {
                pts: vec![w2s((tx0, ty0 + dy)), w2s((w - m, ty0 + dy))],
                w: 1.0,
                color: border_col,
                dashed: false,
                closed: false,
            });
        }
        // 第 3/4 行竖向分隔线
        let mx1 = tx0 + tb_w * 0.50;
        let mx2 = tx0 + tb_w * 0.76;
        out.push(Prim::Stroke { pts: vec![w2s((mx1, ty0 + 84.0)), w2s((mx1, h - m))], w: 1.0, color: border_col, dashed: false, closed: false });
        out.push(Prim::Stroke { pts: vec![w2s((mx2, ty0 + 84.0)), w2s((mx2, h - m))], w: 1.0, color: border_col, dashed: false, closed: false });

        let z_tb = zoom.clamp(0.15, 4.0);
        let tp1 = w2s((tx0 + 14.0, ty0 + 28.0));
        let tp2 = w2s((tx0 + 14.0, ty0 + 68.0));
        let tp3 = w2s((tx0 + 14.0, ty0 + 104.0));
        let tp4 = w2s((tx0 + 14.0, ty0 + 136.0));
        let total_pages = 1 + scene.extra_pages.len();
        out.push(Prim::Text {
            x: tp1.0,
            y: tp1.1,
            size: (15.0 * z_tb).clamp(4.0, 40.0),
            color: rgb(t::TEXT()),
            text: tb.title.clone(),
        });
        if !tb.comment.is_empty() {
            out.push(Prim::Text {
                x: tp2.0,
                y: tp2.1,
                size: (11.0 * z_tb).clamp(3.0, 26.0),
                color: rgb(t::TEXT2()),
                text: tb.comment.clone(),
            });
        }
        let meta1 = format!(
            "{}  |  {}  |  Rev: {}",
            if tb.company.is_empty() { "Zhul EDA" } else { tb.company.as_str() },
            if tb.author.is_empty() { "Engineer" } else { tb.author.as_str() },
            tb.rev
        );
        out.push(Prim::Text {
            x: tp3.0,
            y: tp3.1,
            size: (10.5 * z_tb).clamp(3.0, 24.0),
            color: rgb(t::TEXT2()),
            text: meta1,
        });
        out.push(Prim::Text {
            x: tp4.0,
            y: tp4.1,
            size: (10.5 * z_tb).clamp(3.0, 24.0),
            color: rgb(t::TEXT2()),
            text: format!("Size: {}  |  Date: {}  |  Sheet: {} (1/{total_pages})", tb.paper, tb.date, scene.page_name),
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
            None => std::borrow::Cow::Owned(builtin_mcu_symbol(el)),
        }
    };
    let scale = scene.sheet.scale();
    let (cx0, cy0, cw, ch) = (t::canvas_x(), t::canvas_y(), t::canvas_w(), t::canvas_h());
    let ox = cx0 + t::RULER;
    let oy = cy0 + t::RULER;
    let w2s = |w: (f32, f32)| (ox + (w.0 - cam.0) * zoom, oy + (w.1 - cam.1) * zoom);
    let s2w = |s: (f32, f32)| ((s.0 - ox) / zoom + cam.0, (s.1 - oy) / zoom + cam.1);
    // 视口裁剪（P2 脏区）：与底图同一可见世界矩形 + 边距；cull=false（SVG/PDF 导出）时全部可见
    let view = inp.cull.then(|| {
        let a = s2w((cx0, cy0));
        let b = s2w((cx0 + cw, cy0 + ch));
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

    #[test]
    fn resistor_color_bands_match_iec_code() {
        use crate::render::components::resistor_color_bands;
        // 330 Ω = 橙(3) 橙(3) 棕(×10^1) 金
        assert_eq!(resistor_color_bands(330.0), [0xf97316, 0xf97316, 0x92400e, 0xeab308]);
        // 10 kΩ = 棕(1) 黑(0) 橙(×10^3) 金
        assert_eq!(resistor_color_bands(10_000.0), [0x92400e, 0x1f2937, 0xf97316, 0xeab308]);
        // 4.7 kΩ = 黄(4) 紫(7) 红(×10^2) 金
        assert_eq!(resistor_color_bands(4_700.0), [0xeab308, 0xa855f7, 0xef4444, 0xeab308]);
    }
}
