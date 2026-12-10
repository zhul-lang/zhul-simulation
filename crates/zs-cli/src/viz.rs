//! 仿真可视化：**静态 SVG**（仿真版图 + 波形）与**动图 GIF**（时间轴动画）。
//!
//! 设计要点（详见 `docs/21-仿真可视化.md`）：
//!
//! 1. **几何来自事实，不来自硬编码**：元件画法取 `components/*/symbols/*.yaml`
//!    的图形与引脚坐标，摆放位置取网表 `elements[].position`，连线取 `nets[].nodes`。
//!    所以改网表/符号，图就跟着变——本模块不自己发明版图。
//! 2. **状态来自 trace**：电平、PWM 占空比、ADC 采样都从运行结果读，
//!    不做任何"看起来应该亮"的推断。
//! 3. **一份场景、两个后端**：SVG 后端出矢量（文字用系统字体，可含中文），
//!    栅格后端出 GIF（文字用内置 5×7 点阵，仅 ASCII）。两者画的是同一棵树。
//! 4. **确定性**：同样的用例 + 同样的 trace → 逐字节相同的 SVG/GIF。
//!
//! **诚实边界**：这是**信号层观察视图**，不是电气求解结果。
//! LED 的亮度按"引脚驱动占空比"估算并明确标注，不代表真实光通量；
//! 元器件 `views/*.yaml` 里的 `component.current → light.intensity` 那条链
//! 需要电气求解器，本章不冒充它（见 `docs/10`§6 的红线）。

use crate::gif::{GifWriter, Palette};
use crate::yaml::{self, Yaml};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

// ══════════════════════════ 场景 ══════════════════════════

/// 符号里的一个图形基元。
#[derive(Debug, Clone)]
pub enum Shape {
    Rect { at: (f32, f32), size: (f32, f32) },
    Polyline { points: Vec<(f32, f32)> },
}

/// 符号引脚：`at` 是**连接端点**，线从 `at` 沿 `rotation` 方向画 `length` 长。
#[derive(Debug, Clone)]
pub struct SymPin {
    pub id: String,
    pub at: (f32, f32),
    pub rotation: f32,
    pub length: f32,
}

#[derive(Debug, Clone)]
pub struct Symbol {
    pub graphics: Vec<Shape>,
    pub pins: Vec<SymPin>,
}

#[derive(Debug, Clone)]
pub struct Element {
    pub id: String,
    pub component: String,
    pub position: (f32, f32),
    pub symbol: Option<Symbol>,
    /// `(k, v)` 参数，用于标注（如 `150Ω`、`green`）。
    pub params: Vec<(String, String)>,
    /// 网表里声明的引脚 → net 名（符号缺失时用于画引脚）。
    pub pin_nets: Vec<(String, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NetKind {
    Power,
    Ground,
    Signal,
}

#[derive(Debug, Clone)]
pub struct Net {
    pub name: String,
    pub kind: NetKind,
    /// `(element 下标, 引脚名)`。
    pub nodes: Vec<(usize, String)>,
}

#[derive(Debug, Clone)]
pub struct Scene {
    pub elements: Vec<Element>,
    pub nets: Vec<Net>,
    /// 装载期的降级说明（**必须显示出来**，不能静默画个替代品）。
    pub warnings: Vec<String>,
}

impl Scene {
    /// 元件在**自身局部坐标**里的范围（符号图形 + 引脚端点的并集）。
    ///
    /// 为什么需要它：网表里的 `position` 是"原理图网格位置"（往往只隔 40mm），
    /// 而符号本身可能有 60mm 宽（LED 的两脚就在 ±30）。直接按网表坐标摆会**叠在一起**。
    /// 所以版式按符号实际尺寸重排，网表坐标只用来决定**顺序**（保持作者意图且确定）。
    pub fn extent(&self, i: usize) -> (f32, f32, f32, f32) {
        let e = &self.elements[i];
        let mut min = (f32::MAX, f32::MAX);
        let mut max = (f32::MIN, f32::MIN);
        let mut take = |p: (f32, f32)| {
            min.0 = min.0.min(p.0);
            min.1 = min.1.min(p.1);
            max.0 = max.0.max(p.0);
            max.1 = max.1.max(p.1);
        };
        if let Some(sym) = &e.symbol {
            for g in &sym.graphics {
                match g {
                    Shape::Rect { at, size } => {
                        take(*at);
                        take((at.0 + size.0, at.1 + size.1));
                    }
                    Shape::Polyline { points } => {
                        for p in points {
                            take(*p);
                        }
                    }
                }
            }
            for p in &sym.pins {
                take(p.at);
            }
        }
        if min.0 > max.0 {
            // 无符号（板级/MCU）或空符号：给一个固定框
            let h = (e.pin_nets.len() as f32 * 12.0 + 24.0).max(50.0);
            return (-50.0, -h / 2.0, 50.0, h / 2.0);
        }
        (min.0, min.1, max.0, max.1)
    }

    /// **自动排版**：按符号尺寸分格摆放，返回每个元件中心点（场景坐标）。
    ///
    /// 顺序取自网表 `position`（先按 y、再按 x），所以同一份网表每次排版一致。
    pub fn layout(&self) -> Vec<(f32, f32)> {
        let mut order: Vec<usize> = (0..self.elements.len()).collect();
        order.sort_by(|a, b| {
            let pa = self.elements[*a].position;
            let pb = self.elements[*b].position;
            pa.1.partial_cmp(&pb.1)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(pa.0.partial_cmp(&pb.0).unwrap_or(std::cmp::Ordering::Equal))
                .then(a.cmp(b))
        });
        let mut centers = vec![(0.0f32, 0.0f32); self.elements.len()];
        let n = self.elements.len().max(1);
        let cols = if n <= 4 {
            n
        } else {
            (n as f32).sqrt().ceil() as usize
        };
        // 每列宽 = 该列最宽符号 + 间隔；每行高 = 该行最高符号 + 间隔
        let gap = 46.0f32;
        let mut widths = vec![0.0f32; cols];
        let mut heights: Vec<f32> = Vec::new();
        for (slot, idx) in order.iter().enumerate() {
            let (x0, y0, x1, y1) = self.extent(*idx);
            let (w, h) = (x1 - x0, y1 - y0);
            let c = slot % cols;
            let r = slot / cols;
            widths[c] = widths[c].max(w);
            if heights.len() <= r {
                heights.push(0.0);
            }
            heights[r] = heights[r].max(h);
        }
        let mut col_x = vec![0.0f32; cols];
        let mut acc = 0.0;
        for c in 0..cols {
            col_x[c] = acc + widths[c] / 2.0;
            acc += widths[c] + gap;
        }
        let mut row_y = vec![0.0f32; heights.len().max(1)];
        let mut accy = 0.0;
        for r in 0..heights.len() {
            row_y[r] = accy + heights[r] / 2.0;
            accy += heights[r] + gap;
        }
        for (slot, idx) in order.iter().enumerate() {
            let (x0, y0, x1, y1) = self.extent(*idx);
            let c = slot % cols;
            let r = slot / cols;
            // 扣掉符号自身局部偏移，让符号几何中心落在格心
            let cx = (x0 + x1) / 2.0;
            let cy = (y0 + y1) / 2.0;
            centers[*idx] = (col_x[c] - cx, row_y[r] - cy);
        }
        centers
    }

    /// 版式范围（自动排版后）。
    pub fn bounds(&self) -> (f32, f32, f32, f32) {
        let lay = self.layout();
        let mut min = (f32::MAX, f32::MAX);
        let mut max = (f32::MIN, f32::MIN);
        for (i, c) in lay.iter().enumerate() {
            let (x0, y0, x1, y1) = self.extent(i);
            let c = *c;
            min.0 = min.0.min(c.0 + x0);
            min.1 = min.1.min(c.1 + y0);
            max.0 = max.0.max(c.0 + x1);
            max.1 = max.1.max(c.1 + y1);
        }
        if min.0 > max.0 {
            return (0.0, 0.0, 100.0, 100.0);
        }
        (min.0, min.1, max.0, max.1)
    }

    /// 引脚连接点的绝对坐标（场景毫米坐标）。
    pub fn pin_point(&self, lay: &[(f32, f32)], elem: usize, pin: &str) -> Option<(f32, f32)> {
        let e = self.elements.get(elem)?;
        let c = *lay.get(elem)?;
        if let Some(sym) = &e.symbol {
            if let Some(p) = sym.pins.iter().find(|p| p.id == pin) {
                return Some((c.0 + p.at.0, c.1 + p.at.1));
            }
        }
        // 无符号时的降级布局：引脚沿元件框左/右两侧均分
        let n = e.pin_nets.len().max(1);
        let idx = e.pin_nets.iter().position(|(k, _)| k == pin)? as f32;
        let side = if idx < (n as f32 / 2.0) { -1.0 } else { 1.0 };
        let slot = f32::from(idx as u16) % (n as f32 / 2.0).ceil();
        let y = c.1 - 20.0 + slot * 12.0;
        let x = c.0 + side * 50.0;
        Some((x, y))
    }
}

// ══════════════════════════ 装载 ══════════════════════════

/// 在 `root` 下把元件 id 映射到它的目录（`components/*/component.yaml`
/// 与 `models/mcu/*/component.yaml`）。
fn index_components(root: &Path) -> BTreeMap<String, PathBuf> {
    let mut map = BTreeMap::new();
    for sub in ["components", "models/mcu"] {
        let dir = root.join(sub);
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut entries: Vec<_> = rd.flatten().map(|e| e.path()).collect();
        entries.sort();
        for p in entries {
            let comp = p.join("component.yaml");
            if !comp.is_file() {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&comp) else {
                continue;
            };
            let Ok(doc) = yaml::parse(&text) else {
                continue;
            };
            if let Some(id) = doc.path("component.id").and_then(|v| v.as_str()) {
                map.insert(id.to_string(), p.clone());
            }
        }
    }
    map
}

/// 读符号文件：优先 `symbols/<*.yaml>`，取第一个可解析的。
fn load_symbol(dir: &Path) -> Option<Symbol> {
    let sdir = dir.join("symbols");
    let mut files: Vec<PathBuf> = std::fs::read_dir(&sdir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().map(|x| x == "yaml").unwrap_or(false))
        .collect();
    files.sort();
    for f in files {
        // **逐个尝试**：某个符号文件坏了不该让整个元件"没符号"。
        let Ok(text) = std::fs::read_to_string(&f) else {
            continue;
        };
        let Ok(doc) = yaml::parse(&text) else {
            continue;
        };
        let Some(root) = doc.get("symbol") else {
            continue;
        };
        let mut graphics = Vec::new();
        if let Some(gs) = root.get("graphics").and_then(|v| v.as_seq()) {
            for g in gs {
                let shape = g.get("shape").and_then(|v| v.as_str()).unwrap_or("");
                match shape {
                    "rect" => {
                        let at = pair(g.get("at"))?;
                        let size = pair(g.get("size"))?;
                        graphics.push(Shape::Rect { at, size });
                    }
                    "polyline" | "polygon" | "line" => {
                        let pts = points(g.get("points"))?;
                        graphics.push(Shape::Polyline { points: pts });
                    }
                    // 未支持的基元：跳过但整体仍可用（图形少一点比加载失败好），
                    // 具体少了什么由调用方在 warnings 里体现。
                    _ => {}
                }
            }
        }
        let mut pins = Vec::new();
        if let Some(ps) = root.get("pins").and_then(|v| v.as_seq()) {
            for p in ps {
                pins.push(SymPin {
                    id: p
                        .get("id")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string(),
                    at: pair(p.get("at")).unwrap_or((0.0, 0.0)),
                    rotation: p.get("rotation").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32,
                    length: p.get("length").and_then(|v| v.as_f64()).unwrap_or(10.0) as f32,
                });
            }
        }
        return Some(Symbol { graphics, pins });
    }
    None
}

fn pair(v: Option<&Yaml>) -> Option<(f32, f32)> {
    let s = v?.as_seq()?;
    if s.len() < 2 {
        return None;
    }
    Some((
        s[0].as_f64().unwrap_or(0.0) as f32,
        s[1].as_f64().unwrap_or(0.0) as f32,
    ))
}

fn points(v: Option<&Yaml>) -> Option<Vec<(f32, f32)>> {
    let s = v?.as_seq()?;
    let mut out = Vec::new();
    for p in s {
        out.push(pair(Some(p))?);
    }
    Some(out)
}

/// 从网表装载场景。`root` 是仓库根（找元件符号用）。
pub fn load_scene(root: &Path, netlist: &Path) -> Result<Scene, String> {
    let text = std::fs::read_to_string(netlist)
        .map_err(|e| format!("读网表 {} 失败：{e}", netlist.display()))?;
    let doc = yaml::parse(&text).map_err(|e| format!("网表 YAML 解析失败：{e}"))?;
    let comps = index_components(root);

    let mut warnings = Vec::new();
    let mut elements = Vec::new();
    let elems = doc
        .get("elements")
        .and_then(|v| v.as_seq())
        .ok_or_else(|| "网表缺少 `elements`".to_string())?;
    for e in elems {
        let id = e
            .get("id")
            .and_then(|v| v.as_str())
            .unwrap_or("?")
            .to_string();
        let component = e
            .get("component")
            .and_then(|v| v.as_str())
            .unwrap_or("?")
            .to_string();
        let position = pair(e.get("position")).unwrap_or((0.0, 0.0));
        let mut params = Vec::new();
        if let Some(Yaml::Map(m)) = e.get("parameters") {
            for (k, v) in m {
                let s = match v {
                    Yaml::Str(s) => s.clone(),
                    Yaml::Int(i) => i.to_string(),
                    Yaml::Bool(b) => b.to_string(),
                    _ => continue,
                };
                params.push((k.clone(), s));
            }
        }
        let mut pin_nets = Vec::new();
        if let Some(Yaml::Map(m)) = e.get("pins") {
            for (k, v) in m {
                if let Some(net) = v.as_str() {
                    pin_nets.push((k.clone(), net.to_string()));
                }
            }
        }
        let symbol = match comps.get(&component) {
            Some(dir) => load_symbol(dir),
            None => None,
        };
        if symbol.is_none() {
            warnings.push(format!(
                "元件 `{id}` 的型号 `{component}` 没有符号（注册表里找不到，或该元件无 symbols/）——\
                 已按『带引脚标注的方框』降级绘制，几何位置取自网表"
            ));
        }
        elements.push(Element {
            id,
            component,
            position,
            symbol,
            params,
            pin_nets,
        });
    }

    let mut nets = Vec::new();
    if let Some(ns) = doc.get("nets").and_then(|v| v.as_seq()) {
        for n in ns {
            let name = n
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("?")
                .to_string();
            let kind = match n.get("kind").and_then(|v| v.as_str()).unwrap_or("signal") {
                "power" => NetKind::Power,
                "ground" => NetKind::Ground,
                _ => NetKind::Signal,
            };
            let mut nodes = Vec::new();
            if let Some(rs) = n.get("nodes").and_then(|v| v.as_seq()) {
                for r in rs {
                    let s = r.as_str().unwrap_or("");
                    if let Some((eid, pin)) = s.split_once('.') {
                        if let Some(idx) = elements.iter().position(|e| e.id == eid) {
                            nodes.push((idx, pin.to_string()));
                        } else {
                            warnings.push(format!("网 `{name}` 引用了不存在的元件 `{eid}`"));
                        }
                    }
                }
            }
            nets.push(Net { name, kind, nodes });
        }
    }

    Ok(Scene {
        elements,
        nets,
        warnings,
    })
}

// ══════════════════════════ 观测状态 ══════════════════════════

/// 从运行结果里抽取"画图要用的事实"。全部来自 trace，不做推断。
#[derive(Debug, Default, Clone)]
pub struct Observations {
    /// 引脚名（`PA5`）→ `(虚拟时间 µs, 电平)`，按时间递增。
    pub pin_events: BTreeMap<String, Vec<(u64, bool)>>,
    /// PWM 占空比事件 `(t_us, timer, channel, compare, period)`。
    pub pwm: Vec<(u64, String, u8, u32, u32)>,
    /// ADC 采样 `(t_us, channel, value)`。
    pub adc: Vec<(u64, u8, u16)>,
    pub instructions: u64,
    pub virtual_us: u64,
    pub stop_reason: String,
    pub stop_detail: String,
}

impl Observations {
    pub fn level_at(&self, pin: &str, t_us: u64) -> Option<bool> {
        let evs = self.pin_events.get(pin)?;
        let mut cur = None;
        for (t, v) in evs {
            if *t <= t_us {
                cur = Some(*v);
            } else {
                break;
            }
        }
        cur
    }

    /// 引脚在 `[0, t]` 内的驱动占空比（0..1）。用于 LED 亮度估算。
    pub fn duty_at(&self, pin: &str, t_us: u64) -> Option<f32> {
        let evs = self.pin_events.get(pin)?;
        if evs.is_empty() || t_us == 0 {
            return Some(0.0);
        }
        let mut last_t = 0u64;
        let mut cur = false;
        let mut high = 0u64;
        for (t, v) in evs {
            if *t > t_us {
                break;
            }
            if cur {
                high += t - last_t;
            }
            last_t = *t;
            cur = *v;
        }
        if cur {
            high += t_us - last_t;
        }
        Some((high as f32 / t_us as f32).clamp(0.0, 1.0))
    }

    pub fn pwm_at(&self, t_us: u64) -> Option<(String, u8, u32, u32)> {
        let mut cur = None;
        for (t, timer, ch, cmp, per) in &self.pwm {
            if *t <= t_us {
                cur = Some((timer.clone(), *ch, *cmp, *per));
            } else {
                break;
            }
        }
        cur
    }

    pub fn adc_at(&self, t_us: u64) -> Option<(u8, u16)> {
        let mut cur = None;
        for (t, ch, v) in &self.adc {
            if *t <= t_us {
                cur = Some((*ch, *v));
            } else {
                break;
            }
        }
        cur
    }
}

// ══════════════════════════ 画布 ══════════════════════════

/// 画布抽象：SVG 与栅格共用同一套绘制调用。
pub trait Canvas {
    fn line(&mut self, a: (f32, f32), b: (f32, f32), color: Rgb, width: f32);
    fn rect(
        &mut self,
        at: (f32, f32),
        size: (f32, f32),
        stroke: Option<Rgb>,
        fill: Option<Rgb>,
        width: f32,
    );
    fn poly(&mut self, pts: &[(f32, f32)], stroke: Rgb, width: f32);
    fn circle(&mut self, c: (f32, f32), r: f32, fill: Rgb);
    fn text(&mut self, at: (f32, f32), s: &str, color: Rgb, size_px: f32, anchor: Anchor);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Anchor {
    Start,
    Middle,
    End,
}

pub type Rgb = (u8, u8, u8);

/// SVG 后端：直接产矢量文本。文字交给浏览器/看图器排（可显示中文）。
pub struct SvgCanvas {
    pub out: String,
}

impl SvgCanvas {
    pub fn new(w: u32, h: u32, bg: Rgb) -> Self {
        let mut out = String::new();
        let _ = writeln!(
            out,
            r#"<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}" font-family="'PingFang SC','Noto Sans CJK SC','Helvetica Neue',Arial,sans-serif">"#
        );
        let _ = writeln!(
            out,
            r#"<rect width="{w}" height="{h}" fill="rgb({},{},{})"/>"#,
            bg.0, bg.1, bg.2
        );
        Self { out }
    }
    pub fn finish(mut self) -> String {
        self.out.push_str("</svg>\n");
        self.out
    }
    fn esc(s: &str) -> String {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
    }
}

impl Canvas for SvgCanvas {
    fn line(&mut self, a: (f32, f32), b: (f32, f32), color: Rgb, width: f32) {
        let _ = writeln!(
            self.out,
            r#"<line x1="{:.2}" y1="{:.2}" x2="{:.2}" y2="{:.2}" stroke="rgb({},{},{})" stroke-width="{width:.2}" stroke-linecap="round"/>"#,
            a.0, a.1, b.0, b.1, color.0, color.1, color.2
        );
    }
    fn rect(
        &mut self,
        at: (f32, f32),
        size: (f32, f32),
        stroke: Option<Rgb>,
        fill: Option<Rgb>,
        width: f32,
    ) {
        let mut s = String::new();
        let _ = write!(
            s,
            r#"<rect x="{:.2}" y="{:.2}" width="{:.2}" height="{:.2}""#,
            at.0, at.1, size.0, size.1
        );
        if let Some(f) = fill {
            let _ = write!(s, r#" fill="rgb({},{},{})""#, f.0, f.1, f.2);
        } else {
            s.push_str(r#" fill="none""#);
        }
        if let Some(c) = stroke {
            let _ = write!(
                s,
                r#" stroke="rgb({},{},{})" stroke-width="{width:.2}""#,
                c.0, c.1, c.2
            );
        }
        s.push_str("/>");
        self.out.push_str(&s);
        self.out.push('\n');
    }
    fn poly(&mut self, pts: &[(f32, f32)], stroke: Rgb, width: f32) {
        if pts.len() < 2 {
            return;
        }
        let mut s = String::new();
        s.push_str(r#"<polyline fill="none" points=""#);
        for (i, p) in pts.iter().enumerate() {
            if i > 0 {
                s.push(' ');
            }
            let _ = write!(s, "{:.2},{:.2}", p.0, p.1);
        }
        let _ = write!(
            s,
            r#"" stroke="rgb({},{},{})" stroke-width="{width:.2}" stroke-linecap="round" stroke-linejoin="round"/>"#,
            stroke.0, stroke.1, stroke.2
        );
        self.out.push_str(&s);
        self.out.push('\n');
    }
    fn circle(&mut self, c: (f32, f32), r: f32, fill: Rgb) {
        let _ = writeln!(
            self.out,
            r#"<circle cx="{:.2}" cy="{:.2}" r="{r:.2}" fill="rgb({},{},{})"/>"#,
            c.0, c.1, fill.0, fill.1, fill.2
        );
    }
    fn text(&mut self, at: (f32, f32), s: &str, color: Rgb, size_px: f32, anchor: Anchor) {
        let a = match anchor {
            Anchor::Start => "start",
            Anchor::Middle => "middle",
            Anchor::End => "end",
        };
        let _ = writeln!(
            self.out,
            r#"<text x="{:.2}" y="{:.2}" fill="rgb({},{},{})" font-size="{size_px:.2}" text-anchor="{a}">{}</text>"#,
            at.0,
            at.1,
            color.0,
            color.1,
            color.2,
            SvgCanvas::esc(s)
        );
    }
}

// ══════════════════════════ 栅格后端（GIF 用）══════════════════════════

/// 内置 5×7 点阵（每行只用低 5 位）。**只覆盖 ASCII**：
/// GIF 里没有中文字体可用，中文字符统一替换成 `?` 并在文档里说明。
const FONT: &[(char, [u8; 7])] = &[
    (' ', [0, 0, 0, 0, 0, 0, 0]),
    (
        '0',
        [
            0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110,
        ],
    ),
    (
        '1',
        [
            0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110,
        ],
    ),
    (
        '2',
        [
            0b01110, 0b10001, 0b00001, 0b00010, 0b00100, 0b01000, 0b11111,
        ],
    ),
    (
        '3',
        [
            0b11111, 0b00010, 0b00100, 0b00010, 0b00001, 0b10001, 0b01110,
        ],
    ),
    (
        '4',
        [
            0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010,
        ],
    ),
    (
        '5',
        [
            0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110,
        ],
    ),
    (
        '6',
        [
            0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110,
        ],
    ),
    (
        '7',
        [
            0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000,
        ],
    ),
    (
        '8',
        [
            0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110,
        ],
    ),
    (
        '9',
        [
            0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100,
        ],
    ),
    (
        'A',
        [
            0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001,
        ],
    ),
    (
        'B',
        [
            0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110,
        ],
    ),
    (
        'C',
        [
            0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110,
        ],
    ),
    (
        'D',
        [
            0b11100, 0b10010, 0b10001, 0b10001, 0b10001, 0b10010, 0b11100,
        ],
    ),
    (
        'E',
        [
            0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111,
        ],
    ),
    (
        'F',
        [
            0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000,
        ],
    ),
    (
        'G',
        [
            0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01111,
        ],
    ),
    (
        'H',
        [
            0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001,
        ],
    ),
    (
        'I',
        [
            0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110,
        ],
    ),
    (
        'J',
        [
            0b00111, 0b00010, 0b00010, 0b00010, 0b00010, 0b10010, 0b01100,
        ],
    ),
    (
        'K',
        [
            0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001,
        ],
    ),
    (
        'L',
        [
            0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111,
        ],
    ),
    (
        'M',
        [
            0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001,
        ],
    ),
    (
        'N',
        [
            0b10001, 0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001,
        ],
    ),
    (
        'O',
        [
            0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110,
        ],
    ),
    (
        'P',
        [
            0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000,
        ],
    ),
    (
        'Q',
        [
            0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101,
        ],
    ),
    (
        'R',
        [
            0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001,
        ],
    ),
    (
        'S',
        [
            0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110,
        ],
    ),
    (
        'T',
        [
            0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100,
        ],
    ),
    (
        'U',
        [
            0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110,
        ],
    ),
    (
        'V',
        [
            0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100,
        ],
    ),
    (
        'W',
        [
            0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b10101, 0b01010,
        ],
    ),
    (
        'X',
        [
            0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001,
        ],
    ),
    (
        'Y',
        [
            0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100,
        ],
    ),
    (
        'Z',
        [
            0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111,
        ],
    ),
    (
        ':',
        [
            0b00000, 0b00100, 0b00100, 0b00000, 0b00100, 0b00100, 0b00000,
        ],
    ),
    (
        '.',
        [
            0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b01100, 0b01100,
        ],
    ),
    (
        '-',
        [
            0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000,
        ],
    ),
    (
        '+',
        [
            0b00000, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0b00000,
        ],
    ),
    (
        '/',
        [
            0b00001, 0b00010, 0b00010, 0b00100, 0b01000, 0b01000, 0b10000,
        ],
    ),
    (
        '=',
        [
            0b00000, 0b00000, 0b11111, 0b00000, 0b11111, 0b00000, 0b00000,
        ],
    ),
    (
        '(',
        [
            0b00010, 0b00100, 0b01000, 0b01000, 0b01000, 0b00100, 0b00010,
        ],
    ),
    (
        ')',
        [
            0b01000, 0b00100, 0b00010, 0b00010, 0b00010, 0b00100, 0b01000,
        ],
    ),
    (
        '%',
        [
            0b11001, 0b11010, 0b00010, 0b00100, 0b01000, 0b01011, 0b10011,
        ],
    ),
    (
        '_',
        [
            0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b11111,
        ],
    ),
    (
        '?',
        [
            0b01110, 0b10001, 0b00001, 0b00010, 0b00100, 0b00000, 0b00100,
        ],
    ),
    (
        '>',
        [
            0b01000, 0b00100, 0b00010, 0b00001, 0b00010, 0b00100, 0b01000,
        ],
    ),
    (
        '<',
        [
            0b00010, 0b00100, 0b01000, 0b10000, 0b01000, 0b00100, 0b00010,
        ],
    ),
    (
        '*',
        [
            0b00000, 0b10101, 0b01110, 0b11111, 0b01110, 0b10101, 0b00000,
        ],
    ),
];

/// 栅格画布：索引色位图，供 GIF 编码。
pub struct RasterCanvas {
    pub w: u32,
    pub h: u32,
    pub px: Vec<u8>,
    pub palette: Palette,
}

impl RasterCanvas {
    pub fn new(w: u32, h: u32, palette: Palette, bg: Rgb) -> Self {
        let idx = palette.index_of(bg);
        Self {
            w,
            h,
            px: vec![idx; (w * h) as usize],
            palette,
        }
    }
    fn put(&mut self, x: i32, y: i32, c: u8) {
        if x < 0 || y < 0 || x >= self.w as i32 || y >= self.h as i32 {
            return;
        }
        let i = (y as u32 * self.w + x as u32) as usize;
        self.px[i] = c;
    }
    fn fill_rect(&mut self, x0: f32, y0: f32, w: f32, h: f32, c: u8) {
        let (x0, y0) = (x0.round() as i32, y0.round() as i32);
        let (x1, y1) = (
            (x0 as f32 + w).round() as i32,
            (y0 as f32 + h).round() as i32,
        );
        for y in y0..y1 {
            for x in x0..x1 {
                self.put(x, y, c);
            }
        }
    }
}

impl Canvas for RasterCanvas {
    fn line(&mut self, a: (f32, f32), b: (f32, f32), color: Rgb, width: f32) {
        let c = self.palette.index_of(color);
        let (x0, y0) = (a.0.round() as i32, a.1.round() as i32);
        let (x1, y1) = (b.0.round() as i32, b.1.round() as i32);
        let r = ((width / 2.0).round() as i32).max(0);
        let (dx, dy) = ((x1 - x0).abs(), -(y1 - y0).abs());
        let (sx, sy) = (if x0 < x1 { 1 } else { -1 }, if y0 < y1 { 1 } else { -1 });
        let (mut x, mut y, mut err) = (x0, y0, dx + dy);
        loop {
            // 粗线：以半径铺方点
            for oy in -r..=r {
                for ox in -r..=r {
                    self.put(x + ox, y + oy, c);
                }
            }
            if x == x1 && y == y1 {
                break;
            }
            let e2 = 2 * err;
            if e2 >= dy {
                err += dy;
                x += sx;
            }
            if e2 <= dx {
                err += dx;
                y += sy;
            }
        }
    }
    fn rect(
        &mut self,
        at: (f32, f32),
        size: (f32, f32),
        stroke: Option<Rgb>,
        fill: Option<Rgb>,
        width: f32,
    ) {
        if let Some(f) = fill {
            let c = self.palette.index_of(f);
            self.fill_rect(at.0, at.1, size.0, size.1, c);
        }
        if let Some(s) = stroke {
            let (x0, y0) = (at.0, at.1);
            let (x1, y1) = (at.0 + size.0, at.1 + size.1);
            self.line((x0, y0), (x1, y0), s, width);
            self.line((x1, y0), (x1, y1), s, width);
            self.line((x1, y1), (x0, y1), s, width);
            self.line((x0, y1), (x0, y0), s, width);
        }
    }
    fn poly(&mut self, pts: &[(f32, f32)], stroke: Rgb, width: f32) {
        for w in pts.windows(2) {
            self.line(w[0], w[1], stroke, width);
        }
    }
    fn circle(&mut self, c: (f32, f32), r: f32, fill: Rgb) {
        let idx = self.palette.index_of(fill);
        let (cx, cy, r2) = (c.0.round() as i32, c.1.round() as i32, (r * r) as i32);
        let ri = r.round() as i32;
        for y in -ri..=ri {
            for x in -ri..=ri {
                if x * x + y * y <= r2 {
                    self.put(cx + x, cy + y, idx);
                }
            }
        }
    }
    fn text(&mut self, at: (f32, f32), s: &str, color: Rgb, size_px: f32, anchor: Anchor) {
        let c = self.palette.index_of(color);
        let scale = (size_px / 7.0).round().max(1.0) as i32;
        let up: String = s
            .chars()
            .map(|ch| {
                if ch.is_ascii() {
                    ch.to_ascii_uppercase()
                } else {
                    '?'
                }
            })
            .collect();
        let gw = 6 * scale;
        let total = gw * up.chars().count() as i32;
        let mut x = match anchor {
            Anchor::Start => at.0.round() as i32,
            Anchor::Middle => at.0.round() as i32 - total / 2,
            Anchor::End => at.0.round() as i32 - total,
        };
        let y = at.1.round() as i32;
        for ch in up.chars() {
            let rows = FONT
                .iter()
                .find(|(k, _)| *k == ch)
                .map(|(_, r)| *r)
                .unwrap_or([
                    0b11111, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11111,
                ]);
            for (ry, row) in rows.iter().enumerate() {
                for rx in 0..5 {
                    if row & (1 << (4 - rx)) != 0 {
                        for dy in 0..scale {
                            for dx in 0..scale {
                                self.put(x + rx * scale + dx, y + ry as i32 * scale + dy, c);
                            }
                        }
                    }
                }
            }
            x += gw;
        }
    }
}

/// 从一次真实运行的结果里抽取观测事实。**全部来自 trace**，不做推断。
pub fn observations_from_report(report: &zs_core::run::RunReport) -> Observations {
    use zs_core::run::TraceEvent;
    let mut o = Observations {
        instructions: report.instructions,
        virtual_us: report.virtual_us,
        stop_reason: report.outcome.reason().to_string(),
        stop_detail: format!("{:?}", report.outcome),
        ..Observations::default()
    };
    for e in &report.trace {
        match e {
            TraceEvent::Pin {
                t_us,
                port,
                pin,
                high,
            } => {
                // 8051 的 `Pn.m`：可视化只按数字端口记录（与 GpioChange 的字母口径分开）。
                let _ = (t_us, port, pin, high);
            }
            TraceEvent::GpioChange {
                t_us,
                port,
                pin,
                high,
            } => {
                let name = format!("P{}{pin}", (b'A' + *port) as char);
                o.pin_events.entry(name).or_default().push((*t_us, *high));
            }
            TraceEvent::PwmDuty {
                t_us,
                timer,
                channel,
                compare,
                period,
            } => o
                .pwm
                .push((*t_us, timer.to_string(), *channel, *compare, *period)),
            TraceEvent::AdcSample {
                t_us,
                channel,
                value,
            } => o.adc.push((*t_us, *channel, *value)),
            _ => {}
        }
    }
    o
}

// ══════════════════════════ 渲染 ══════════════════════════

const C_BG_STATIC: Rgb = (18, 20, 26);
const C_GRID: Rgb = (30, 34, 44);
const C_BODY: Rgb = (150, 210, 255);
const C_PIN: Rgb = (110, 130, 160);
const C_WIRE: Rgb = (90, 200, 140);
const C_POWER: Rgb = (230, 120, 120);
const C_GROUND: Rgb = (120, 140, 220);
const C_TEXT: Rgb = (225, 232, 245);
const C_DIM: Rgb = (140, 152, 175);
const C_HIGH: Rgb = (80, 230, 130);
const C_LOW: Rgb = (85, 95, 115);
const C_LED_ON: Rgb = (255, 180, 60);
const C_LED_DIM: Rgb = (90, 70, 40);
const C_CURSOR: Rgb = (255, 210, 90);

/// 可视化的可调参数。
#[derive(Debug, Clone)]
pub struct VizOptions {
    pub width: u32,
    pub height: u32,
    /// 静态图取哪个时刻（µs）。`None` = 运行结束时刻。
    pub at_us: Option<u64>,
    /// 动图帧数。
    pub frames: u32,
    /// 动图时长（µs）。`None` = 取运行结束时刻。
    pub span_us: Option<u64>,
}

impl Default for VizOptions {
    fn default() -> Self {
        Self {
            width: 960,
            height: 720,
            at_us: None,
            frames: 48,
            span_us: None,
        }
    }
}

struct Map {
    sx: f32,
    sy: f32,
    ox: f32,
    oy: f32,
}

impl Map {
    fn new(scene_bounds: (f32, f32, f32, f32), view: (f32, f32, f32, f32)) -> Self {
        let (bx0, by0, bx1, by1) = scene_bounds;
        let (vx, vy, vw, vh) = view;
        let sw = (bx1 - bx0).max(1.0);
        let sh = (by1 - by0).max(1.0);
        let s = (vw / sw).min(vh / sh);
        let ox = vx + (vw - sw * s) / 2.0 - bx0 * s;
        let oy = vy + (vh - sh * s) / 2.0 - by0 * s;
        Self {
            sx: s,
            sy: s,
            ox,
            oy,
        }
    }
    fn p(&self, p: (f32, f32)) -> (f32, f32) {
        (p.0 * self.sx + self.ox, p.1 * self.sy + self.oy)
    }
}

fn pin_dir(rotation: f32) -> (f32, f32) {
    let r = rotation.rem_euclid(360.0);
    if (r - 90.0).abs() < 1.0 {
        (0.0, 1.0)
    } else if (r - 180.0).abs() < 1.0 {
        (-1.0, 0.0)
    } else if (r - 270.0).abs() < 1.0 {
        (0.0, -1.0)
    } else {
        (1.0, 0.0)
    }
}

/// 画场景骨架（元件 + 引脚 + 连线）。`state` 为各 net 的当前状态（高/低/未知）。
fn draw_scene<C: Canvas>(
    c: &mut C,
    scene: &Scene,
    m: &Map,
    lay: &[(f32, f32)],
    net_state: &BTreeMap<String, Option<bool>>,
) {
    // 网格
    let (x0, y0, x1, y1) = (0.0, 0.0, 2000.0, 2000.0);
    let mut gx = x0;
    while gx < x1 {
        c.line((gx, y0), (gx, y1), C_GRID, 1.0);
        gx += 40.0;
    }
    let mut gy = y0;
    while gy < y1 {
        c.line((x0, gy), (x1, gy), C_GRID, 1.0);
        gy += 40.0;
    }

    // 连线（先画线，元件压在上面）
    for net in &scene.nets {
        let pts: Vec<(f32, f32)> = net
            .nodes
            .iter()
            .filter_map(|(e, p)| scene.pin_point(lay, *e, p))
            .map(|p| m.p(p))
            .collect();
        let color = match (&net.kind, net_state.get(&net.name).copied().flatten()) {
            (NetKind::Power, _) => C_POWER,
            (NetKind::Ground, _) => C_GROUND,
            (_, Some(true)) => C_HIGH,
            (_, Some(false)) => C_LOW,
            _ => C_WIRE,
        };
        // 星形布线：从第一个端点连到其余端点，中间走直角
        if let Some(first) = pts.first() {
            for p in pts.iter().skip(1) {
                let mid = ((first.0 + p.0) / 2.0, first.1);
                c.line(*first, mid, color, 2.0);
                c.line(mid, *p, color, 2.0);
            }
        }
        // 网名标在**连线中点**上方：端点处已经挤着引脚名了
        if pts.len() >= 2 {
            let a = pts[0];
            let b = pts[1];
            c.text(
                ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0 - 5.0),
                &net.name,
                match net.kind {
                    NetKind::Power => C_POWER,
                    NetKind::Ground => C_GROUND,
                    NetKind::Signal => C_DIM,
                },
                10.0,
                Anchor::Middle,
            );
        }
    }

    // 元件
    for (i, e) in scene.elements.iter().enumerate() {
        let origin = m.p(lay[i]);
        match &e.symbol {
            Some(sym) => {
                for g in &sym.graphics {
                    match g {
                        Shape::Rect { at, size } => {
                            let a = m.p((lay[i].0 + at.0, lay[i].1 + at.1));
                            c.rect(a, (size.0 * m.sx, size.1 * m.sy), Some(C_BODY), None, 2.0);
                        }
                        Shape::Polyline { points } => {
                            let pts: Vec<(f32, f32)> = points
                                .iter()
                                .map(|p| m.p((lay[i].0 + p.0, lay[i].1 + p.1)))
                                .collect();
                            c.poly(&pts, C_BODY, 2.0);
                        }
                    }
                }
                for p in &sym.pins {
                    let a = m.p((lay[i].0 + p.at.0, lay[i].1 + p.at.1));
                    let d = pin_dir(p.rotation);
                    let b = m.p((
                        lay[i].0 + p.at.0 + d.0 * p.length,
                        lay[i].1 + p.at.1 + d.1 * p.length,
                    ));
                    c.line(a, b, C_PIN, 2.0);
                    // 引脚名朝符号内侧写，避免与外层网名重叠
                    let inward = if d.0 > 0.5 {
                        Anchor::End
                    } else if d.0 < -0.5 {
                        Anchor::Start
                    } else {
                        Anchor::Middle
                    };
                    let tx = a.0 + d.0 * 4.0;
                    let ty = a.1 + if d.1.abs() > 0.5 { d.1 * 10.0 } else { -3.0 };
                    c.text((tx, ty), &p.id, C_DIM, 9.0, inward);
                }
            }
            None => {
                // 降级：方框 + 引脚标注
                let w = 80.0 * m.sx;
                let h = (e.pin_nets.len() as f32 * 12.0 + 20.0).max(40.0) * m.sy;
                c.rect(
                    (origin.0 - w / 2.0, origin.1 - h / 2.0),
                    (w, h),
                    Some(C_BODY),
                    None,
                    2.0,
                );
                for (k, (pin, _)) in e.pin_nets.iter().enumerate() {
                    let p = scene
                        .pin_point(lay, i, pin)
                        .map(|q| m.p(q))
                        .unwrap_or(origin);
                    // 引脚名写在框**内侧**
                    let left = p.0 < origin.0;
                    c.line(p, (p.0 + if left { 8.0 } else { -8.0 }, p.1), C_PIN, 2.0);
                    c.text(
                        (p.0 + if left { 12.0 } else { -12.0 }, p.1 + 4.0),
                        pin,
                        C_DIM,
                        10.0,
                        if left { Anchor::Start } else { Anchor::End },
                    );
                    let _ = k;
                }
            }
        }
        // 位号 + 参数
        // 标签只放位号 + 最多两个参数，并限长：否则长参数串会横向溢出版面
        let mut label = e.id.clone();
        for (k, v) in e.params.iter().take(2) {
            label.push(' ');
            label.push_str(k);
            label.push('=');
            label.push_str(v);
            if label.len() > 30 {
                break;
            }
        }
        if label.chars().count() > 30 {
            label = label.chars().take(29).collect::<String>() + "…";
        }
        let (_, _, _, ly1) = scene.extent(i);
        let below = m.p((lay[i].0, lay[i].1 + ly1)).1;
        c.text(
            (origin.0, below + 14.0),
            &label,
            C_TEXT,
            12.0,
            Anchor::Middle,
        );
    }

    // LED 亮度提示（按驱动占空比估算，明确标注）
    for e in &scene.elements {
        if !e.component.ends_with("led") {
            continue;
        }
        let Some(anode_net) = e
            .pin_nets
            .iter()
            .find(|(p, _)| p == "anode")
            .map(|(_, n)| n)
        else {
            continue;
        };
        let lvl = net_state.get(anode_net).copied().flatten().unwrap_or(false);
        let i = scene
            .elements
            .iter()
            .position(|x| x.id == e.id)
            .unwrap_or(0);
        let p = m.p(lay[i]);
        let r = 9.0f32 * m.sx.min(m.sy);
        c.circle(p, r, if lvl { C_LED_ON } else { C_LED_DIM });
        c.text(
            (p.0, p.1 + 4.0),
            if lvl { "ON" } else { "OFF" },
            C_BG_STATIC,
            10.0,
            Anchor::Middle,
        );
    }
}

/// 画引脚波形面板。返回面板高度。
/// 波形面板的绘制区域。
struct WaveArea {
    x: f32,
    y: f32,
    w: f32,
    t_us: u64,
    span_us: u64,
}

fn draw_waveforms<C: Canvas>(c: &mut C, obs: &Observations, a: &WaveArea) -> f32 {
    let (x, y, w, t_us, span_us) = (a.x, a.y, a.w, a.t_us, a.span_us);
    let pins: Vec<&String> = obs.pin_events.keys().collect();
    c.text(
        (x, y),
        "SIGNAL WAVEFORMS (from trace)",
        C_TEXT,
        12.0,
        Anchor::Start,
    );
    if pins.is_empty() {
        c.text(
            (x, y + 22.0),
            "no gpio events in this run",
            C_DIM,
            12.0,
            Anchor::Start,
        );
        return 40.0;
    }
    let row_h = 22.0f32;
    let top = y + 14.0;
    let plot_w = w - 90.0;
    let x0 = x + 84.0;
    let span = span_us.max(1) as f32;
    for (i, pin) in pins.iter().enumerate() {
        let ry = top + i as f32 * row_h;
        c.text((x, ry + 10.0), pin, C_TEXT, 11.0, Anchor::Start);
        c.line((x0, ry + 12.0), (x0 + plot_w, ry + 12.0), C_GRID, 1.0);
        let evs = &obs.pin_events[*pin];
        // 折线：低 = +12，高 = 0
        let mut level = false;
        let mut tx = x0;
        let mut ty = ry + 12.0;
        let mut prev: Option<(f32, f32)> = Some((tx, ty));
        for (t, v) in evs {
            if *t > span_us {
                break;
            }
            let nx = x0 + (*t as f32 / span) * plot_w;
            let ny = ry + if level { 0.0 } else { 12.0 };
            if let Some(p) = prev {
                c.line(p, (nx, ny), C_PIN, 1.5);
            }
            // 跳变竖线
            let ny2 = ry + if *v { 0.0 } else { 12.0 };
            c.line((nx, ny), (nx, ny2), C_HIGH, 1.5);
            prev = Some((nx, ny2));
            level = *v;
            tx = nx;
            ty = ny2;
        }
        let end_x = x0 + ((t_us.min(span_us)) as f32 / span) * plot_w;
        if let Some(p) = prev {
            c.line(p, (end_x, ty), C_PIN, 1.5);
        }
        let _ = tx;
    }
    // 时间游标
    let cx = x0 + (t_us.min(span_us) as f32 / span) * plot_w;
    c.line(
        (cx, top),
        (cx, top + pins.len() as f32 * row_h),
        C_CURSOR,
        2.0,
    );
    c.text(
        (cx + 4.0, y + 12.0),
        &format!("{:.3} ms", t_us as f64 / 1000.0),
        C_CURSOR,
        11.0,
        Anchor::Start,
    );
    top + pins.len() as f32 * row_h + 10.0 - y + 14.0
}

fn state_at(scene: &Scene, obs: &Observations, t_us: u64) -> BTreeMap<String, Option<bool>> {
    let mut m = BTreeMap::new();
    for net in &scene.nets {
        // 网的电平 = 它连接的 MCU 引脚的电平（找得到才算，找不到就是 None）
        let mut lvl = None;
        for (e, pin) in &net.nodes {
            let el = &scene.elements[*e];
            if el.symbol.is_none() {
                // 无符号的元件（MCU/板级）——它的引脚才是驱动源
                if let Some(v) = obs.level_at(pin, t_us) {
                    lvl = Some(v);
                }
            }
        }
        m.insert(net.name.clone(), lvl);
    }
    m
}

/// 生成静态 SVG（版图 + 波形 + 运行事实）。
pub fn render_svg(scene: &Scene, obs: &Observations, opts: &VizOptions) -> String {
    let w = opts.width;
    let h = opts.height;
    let at = opts.at_us.unwrap_or(obs.virtual_us);
    let span = obs.virtual_us.max(1);
    let mut c = SvgCanvas::new(w, h, C_BG_STATIC);

    // 标题
    c.text(
        (24.0, 30.0),
        "zhul-simulation · 仿真版图（信号层观察视图）",
        C_TEXT,
        18.0,
        Anchor::Start,
    );
    c.text(
        (24.0, 50.0),
        &format!(
            "t = {:.3} ms / {:.3} ms    {} 条指令    停止：{}",
            at as f64 / 1000.0,
            span as f64 / 1000.0,
            obs.instructions,
            obs.stop_reason
        ),
        C_DIM,
        13.0,
        Anchor::Start,
    );

    // 版图区域
    let scene_view = (24.0, 66.0, (w - 48) as f32, (h as f32) * 0.46);
    let lay = scene.layout();
    let m = Map::new(scene.bounds(), scene_view);
    let st = state_at(scene, obs, at);
    draw_scene(&mut c, scene, &m, &lay, &st);

    // 波形面板
    let wy = 66.0 + (h as f32) * 0.46 + 10.0;
    draw_waveforms(
        &mut c,
        obs,
        &WaveArea {
            x: 24.0,
            y: wy,
            w: (w - 48) as f32,
            t_us: at,
            span_us: span,
        },
    );

    // 底部事实与边界说明
    let by = h as f32 - 92.0;
    c.line((24.0, by - 8.0), ((w - 24) as f32, by - 8.0), C_GRID, 1.0);
    c.text(
        (24.0, by + 10.0),
        &format!(
            "PWM: {}    ADC: {}    GPIO events: {}",
            match obs.pwm_at(at) {
                Some((timer, ch, cmp, per)) => format!(
                    "{timer} ch{ch} {}%",
                    cmp.saturating_mul(100).checked_div(per).unwrap_or(0)
                ),
                None => "—".into(),
            },
            match obs.adc_at(at) {
                Some((ch, v)) => format!("ch{ch}={v}"),
                None => "—".into(),
            },
            obs.pin_events.values().map(|v| v.len()).sum::<usize>()
        ),
        C_DIM,
        12.0,
        Anchor::Start,
    );
    c.text(
        (24.0, by + 30.0),
        "边界：本图是「信号层观察视图」——几何来自元器件符号与网表，状态来自 trace；",
        C_DIM,
        11.0,
        Anchor::Start,
    );
    c.text(
        (24.0, by + 46.0),
        "LED 亮度按引脚驱动占空比估算，不是电气求解结果（那个需要求解器，见 docs/10 §6 的红线）。",
        C_DIM,
        11.0,
        Anchor::Start,
    );
    c.text(
        (24.0, by + 62.0),
        &format!("停止详情：{}", obs.stop_detail),
        C_DIM,
        11.0,
        Anchor::Start,
    );
    for (i, wmsg) in scene.warnings.iter().enumerate() {
        c.text(
            (24.0, by + 78.0 + i as f32 * 12.0),
            &format!("降级提示：{wmsg}"),
            (240, 180, 110),
            10.0,
            Anchor::Start,
        );
    }
    c.finish()
}

/// 调色板：深色底 + 线条/状态色 + LED 亮度渐变。
fn palette() -> Palette {
    let mut colors = vec![
        C_BG_STATIC,
        C_GRID,
        C_BODY,
        C_PIN,
        C_WIRE,
        C_POWER,
        C_GROUND,
        C_TEXT,
        C_DIM,
        C_HIGH,
        C_LOW,
        C_CURSOR,
        (240, 180, 110),
        (12, 14, 18),
        (255, 255, 255),
    ];
    // LED 亮度：从暗到亮 12 级
    for k in 0..12u32 {
        let f = k as f32 / 11.0;
        colors.push((
            (60.0 + 195.0 * f) as u8,
            (40.0 + 150.0 * f) as u8,
            (20.0 + 40.0 * f) as u8,
        ));
    }
    Palette::new(colors)
}

/// 生成动图 GIF：在 `[0, span]` 上等距取 `frames` 帧。
pub fn render_gif(scene: &Scene, obs: &Observations, opts: &VizOptions) -> Vec<u8> {
    let w = opts.width.clamp(320, 800);
    let h = (w as f32 * 0.62) as u32;
    let span = opts.span_us.unwrap_or(obs.virtual_us).max(1);
    let n = opts.frames.max(2);
    let pal = palette();
    let mut gif = GifWriter::new(w as u16, h as u16, pal.clone());
    let total_us = span as f64;
    // 每帧延时（1/100 秒）：让整段动图约 6 秒，但不小于 2cs
    let delay = ((600u32 / n).max(2)) as u16;

    let scene_view = (16.0, 54.0, (w - 32) as f32, (h as f32) * 0.56);
    let lay = scene.layout();
    let m = Map::new(scene.bounds(), scene_view);

    for k in 0..n {
        let t_us = (total_us * k as f64 / (n - 1) as f64).round() as u64;
        let mut c = RasterCanvas::new(w, h, pal.clone(), C_BG_STATIC);
        c.text((16.0, 8.0), "YOUZHU SIM VIEW", C_TEXT, 14.0, Anchor::Start);
        c.text(
            (16.0, 26.0),
            &format!(
                "T={:.2}MS  INSTR={}",
                t_us as f64 / 1000.0,
                obs.instructions
            ),
            C_DIM,
            10.0,
            Anchor::Start,
        );
        c.text(
            ((w - 16) as f32, 26.0),
            &format!("STOP={}", obs.stop_reason),
            C_DIM,
            10.0,
            Anchor::End,
        );

        let st = state_at(scene, obs, t_us);
        // 只在动图里画一个简化场景：元件框 + 连线 + LED 亮度
        for net in &scene.nets {
            let pts: Vec<(f32, f32)> = net
                .nodes
                .iter()
                .filter_map(|(e, p)| scene.pin_point(&lay, *e, p))
                .map(|p| m.p(p))
                .collect();
            let color = match (&net.kind, st.get(&net.name).copied().flatten()) {
                (NetKind::Power, _) => C_POWER,
                (NetKind::Ground, _) => C_GROUND,
                (_, Some(true)) => C_HIGH,
                (_, Some(false)) => C_LOW,
                _ => C_WIRE,
            };
            if let Some(first) = pts.first() {
                for p in pts.iter().skip(1) {
                    let mid = ((first.0 + p.0) / 2.0, first.1);
                    c.line(*first, mid, color, 1.0);
                    c.line(mid, *p, color, 1.0);
                }
            }
        }
        for (ei, e) in scene.elements.iter().enumerate() {
            let o = m.p(lay[ei]);
            let is_led = e.component.ends_with("led");
            if is_led {
                let anode = e
                    .pin_nets
                    .iter()
                    .find(|(p, _)| p == "anode")
                    .map(|(_, n)| n);
                let lvl = anode
                    .and_then(|n| st.get(n).copied().flatten())
                    .unwrap_or(false);
                let duty = obs
                    .pin_events
                    .keys()
                    .next()
                    .and_then(|p| obs.duty_at(p, t_us))
                    .unwrap_or(if lvl { 1.0 } else { 0.0 });
                let step = ((duty * 11.0).round() as usize).min(11);
                let color = pal.colors[15 + step];
                c.circle(o, 10.0, color);
                c.text(
                    (o.0 - 14.0, o.1 + 4.0),
                    if lvl { "ON" } else { "OFF" },
                    C_TEXT,
                    8.0,
                    Anchor::End,
                );
                c.text((o.0, o.1 + 22.0), &e.id, C_DIM, 8.0, Anchor::Middle);
            } else {
                c.rect(
                    (o.0 - 26.0, o.1 - 12.0),
                    (52.0, 24.0),
                    Some(C_BODY),
                    None,
                    1.0,
                );
                c.text((o.0, o.1 + 4.0), &e.id, C_TEXT, 9.0, Anchor::Middle);
            }
        }
        // 波形条 + 游标
        let wy = 44.0 + (h as f32) * 0.40 + 6.0;
        let pins: Vec<&String> = obs.pin_events.keys().collect();
        for (i, pin) in pins.iter().enumerate() {
            let ry = wy + i as f32 * 24.0;
            if ry > h as f32 - 14.0 {
                break;
            }
            c.text((16.0, ry + 4.0), pin, C_TEXT, 8.0, Anchor::Start);
            let x0 = 74.0;
            let pw = (w - 90) as f32;
            c.line((x0, ry + 6.0), (x0 + pw, ry + 6.0), C_GRID, 1.0);
            let mut prev = (x0, ry + 6.0);
            let mut lvl = false;
            for (t, v) in &obs.pin_events[*pin] {
                if *t > span {
                    break;
                }
                let nx = x0 + (*t as f32 / span as f32) * pw;
                let ny = ry + if lvl { 0.0 } else { 6.0 };
                c.line(prev, (nx, ny), C_PIN, 1.0);
                let ny2 = ry + if *v { 0.0 } else { 6.0 };
                c.line((nx, ny), (nx, ny2), C_HIGH, 1.0);
                prev = (nx, ny2);
                lvl = *v;
            }
            let end_x = x0 + (t_us.min(span) as f32 / span as f32) * pw;
            c.line(prev, (end_x, prev.1), C_PIN, 1.0);
        }
        let cx = 74.0 + (t_us.min(span) as f32 / span as f32) * (w - 90) as f32;
        c.line((cx, wy), (cx, h as f32 - 8.0), C_CURSOR, 1.0);
        gif.add_frame(c.px, delay);
    }
    gif.finish()
}

// ══════════════════════════ CLI ══════════════════════════

/// 从 `start` 往上找仓库根（含 `components/` 与 `spec/` 的那一层）。
pub fn find_repo_root(start: &Path) -> Option<PathBuf> {
    let mut cur = Some(start);
    while let Some(p) = cur {
        if p.join("components").is_dir() && p.join("spec").is_dir() {
            return Some(p.to_path_buf());
        }
        cur = p.parent();
    }
    None
}

/// 解析 `"10ms"` / `"2.5s"` / `"300us"` 这类时长，返回 µs。
fn parse_us(s: &str) -> Option<u64> {
    let s = s.trim();
    let (num, mul) = if let Some(v) = s.strip_suffix("us") {
        (v, 1.0)
    } else if let Some(v) = s.strip_suffix("ms") {
        (v, 1000.0)
    } else if let Some(v) = s.strip_suffix('s') {
        (v, 1_000_000.0)
    } else {
        (s, 1.0)
    };
    num.trim().parse::<f64>().ok().map(|v| (v * mul) as u64)
}

/// `zs viz <用例路径> [--svg <文件>] [--gif <文件>] [--at <时长>] [--frames N] [--width N] [--height N]`
///
/// 跑一次用例 → 用它的 trace 画静态 SVG（版图 + 波形）与动图 GIF（时间轴动画）。
pub fn cmd_viz(args: &[String]) -> std::process::ExitCode {
    use std::process::ExitCode;
    const USAGE: &str = "用法：zs viz <用例路径> [--svg <文件|->] [--gif <文件>] [--at <时长>] [--frames N] [--width N] [--height N]";

    let mut path: Option<String> = None;
    let mut svg_out: Option<String> = None;
    let mut gif_out: Option<String> = None;
    let mut opts = VizOptions::default();
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        match a.as_str() {
            "--svg" => {
                i += 1;
                svg_out = args.get(i).cloned();
            }
            "--gif" => {
                i += 1;
                gif_out = args.get(i).cloned();
            }
            "--at" => {
                i += 1;
                match args.get(i).and_then(|s| parse_us(s)) {
                    Some(v) => opts.at_us = Some(v),
                    None => {
                        eprintln!("error: --at 需要时长，如 10ms");
                        return ExitCode::from(2);
                    }
                }
            }
            "--frames" => {
                i += 1;
                match args.get(i).and_then(|s| s.parse::<u32>().ok()) {
                    Some(v) if v >= 2 => opts.frames = v,
                    _ => {
                        eprintln!("error: --frames 需要 ≥2 的整数");
                        return ExitCode::from(2);
                    }
                }
            }
            "--width" => {
                i += 1;
                match args.get(i).and_then(|s| s.parse::<u32>().ok()) {
                    Some(v) if v >= 200 => opts.width = v,
                    _ => {
                        eprintln!("error: --width 需要 ≥200 的整数");
                        return ExitCode::from(2);
                    }
                }
            }
            "--height" => {
                i += 1;
                match args.get(i).and_then(|s| s.parse::<u32>().ok()) {
                    Some(v) if v >= 150 => opts.height = v,
                    _ => {
                        eprintln!("error: --height 需要 ≥150 的整数");
                        return ExitCode::from(2);
                    }
                }
            }
            other if other.starts_with('-') => {
                eprintln!("error: 未知选项 `{other}`\n{USAGE}");
                return ExitCode::from(2);
            }
            other => path = Some(other.to_string()),
        }
        i += 1;
    }
    let Some(case_path) = path else {
        eprintln!("error: 缺少用例路径\n{USAGE}");
        return ExitCode::from(2);
    };
    // 默认只出 SVG 到标准输出——不想让一条命令悄悄写两个文件。
    if svg_out.is_none() && gif_out.is_none() {
        svg_out = Some("-".into());
    }

    // 允许直接给用例目录（与 `zs test` 一致）
    let resolved = match crate::test_cmd::resolve_cases(std::slice::from_ref(&case_path)) {
        Ok(v) if !v.is_empty() => v,
        Ok(_) => {
            eprintln!("error: 没找到用例（{case_path}）");
            return ExitCode::from(2);
        }
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::from(2);
        }
    };
    if resolved.len() > 1 {
        eprintln!(
            "error: `zs viz` 一次只画一条用例（给了 {} 条）——多图请分别调用",
            resolved.len()
        );
        return ExitCode::from(2);
    }
    let case_yaml = resolved[0].clone();
    let outcome = match crate::test_cmd::run_case(&case_yaml, None) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::from(2);
        }
    };
    let Some(report) = outcome.report.as_ref() else {
        eprintln!(
            "error: 这次运行在装载阶段就被拒了，没有可画的 trace（用例 {}）",
            outcome.case.id
        );
        return ExitCode::from(1);
    };
    let Some(netlist) = outcome.case.netlist.as_ref() else {
        eprintln!(
            "error: 用例 {} 没有声明 `circuit.netlist`，没有版图可画",
            outcome.case.id
        );
        return ExitCode::from(2);
    };
    let Some(root) = find_repo_root(netlist).or_else(|| find_repo_root(&case_yaml)) else {
        eprintln!("error: 找不到仓库根（需要含 components/ 与 spec/ 的目录）");
        return ExitCode::from(2);
    };
    let scene = match load_scene(&root, netlist) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("error: 装载场景失败：{e}");
            return ExitCode::from(2);
        }
    };
    let obs = observations_from_report(report);

    if let Some(dest) = &svg_out {
        let svg = render_svg(&scene, &obs, &opts);
        if dest == "-" {
            print!("{svg}");
        } else if let Err(e) = std::fs::write(dest, svg.as_bytes()) {
            eprintln!("error: 写 {dest} 失败：{e}");
            return ExitCode::from(1);
        } else {
            println!("已写出 SVG：{dest}（{} 字节）", svg.len());
        }
    }
    if let Some(dest) = &gif_out {
        let gif = render_gif(&scene, &obs, &opts);
        if let Err(e) = std::fs::write(dest, &gif) {
            eprintln!("error: 写 {dest} 失败：{e}");
            return ExitCode::from(1);
        }
        println!(
            "已写出 GIF：{dest}（{} 字节 / {} 帧）",
            gif.len(),
            opts.frames
        );
    }
    for w in &scene.warnings {
        eprintln!("提示：{w}");
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo_root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .to_path_buf()
    }

    fn real_netlists() -> Vec<PathBuf> {
        let mut v: Vec<PathBuf> = glob_yaml(&repo_root().join("tests"));
        v.sort();
        v
    }

    fn glob_yaml(dir: &Path) -> Vec<PathBuf> {
        let mut out = Vec::new();
        let Ok(rd) = std::fs::read_dir(dir) else {
            return out;
        };
        let mut es: Vec<_> = rd.flatten().map(|e| e.path()).collect();
        es.sort();
        for p in es {
            if p.is_dir() {
                out.extend(glob_yaml(&p));
            } else if p
                .file_name()
                .map(|n| n == "circuit.net.yaml")
                .unwrap_or(false)
            {
                out.push(p);
            }
        }
        out
    }

    /// 真实网表必须都能装载成场景（含符号查找与降级提示）。
    #[test]
    fn loads_all_real_netlists() {
        let root = repo_root();
        let nets = real_netlists();
        assert!(!nets.is_empty(), "至少要找到一条真实网表");
        for n in nets {
            let scene = load_scene(&root, &n).unwrap_or_else(|e| panic!("{}: {e}", n.display()));
            assert!(!scene.elements.is_empty(), "{}: 元件不该为空", n.display());
            assert!(!scene.nets.is_empty(), "{}: 网不该为空", n.display());
            // MCU/板级元件没有符号 → 必须有降级提示（不能静默画错）
            let no_sym: Vec<_> = scene
                .elements
                .iter()
                .filter(|e| e.symbol.is_none())
                .collect();
            if !no_sym.is_empty() {
                assert!(
                    !scene.warnings.is_empty(),
                    "{}: 有元件缺符号就必须有降级提示",
                    n.display()
                );
            }
            // 每个网里的每个节点都要能算出连接点
            for net in &scene.nets {
                for (e, p) in &net.nodes {
                    assert!(
                        scene.pin_point(&scene.layout(), *e, p).is_some(),
                        "{}: 网 {} 的节点 {}.{p} 算不出连接点",
                        n.display(),
                        net.name,
                        scene.elements[*e].id
                    );
                }
            }
        }
    }

    /// 符号几何必须真的读进来了（LED 有 4 段图形：三角+横杠+2 支发光箭头；2 个引脚）。
    #[test]
    fn loads_symbol_geometry() {
        let root = repo_root();
        let scene = load_scene(
            &root,
            &root.join("tests/e2e/t1-boot-zhul-firmware/circuit.net.yaml"),
        )
        .unwrap();
        let d1 = scene
            .elements
            .iter()
            .find(|e| e.id == "D1")
            .expect("要有 D1");
        let sym = d1.symbol.as_ref().expect("LED 必须有符号");
        assert_eq!(sym.graphics.len(), 4, "LED 符号有 4 段图形（三角/横杠/2 箭头）");
        assert_eq!(sym.pins.len(), 2, "LED 有阳极/阴极两个引脚");
        let r1 = scene
            .elements
            .iter()
            .find(|e| e.id == "R1")
            .expect("要有 R1");
        let rsym = r1.symbol.as_ref().expect("电阻必须有符号");
        assert!(
            matches!(rsym.graphics[0], Shape::Rect { .. }),
            "电阻本体是矩形"
        );
    }

    /// 渲染必须**确定**：同输入同字节（可复现性红线）。
    #[test]
    fn svg_and_gif_are_deterministic() {
        let root = repo_root();
        let scene = load_scene(
            &root,
            &root.join("tests/e2e/t1-boot-zhul-firmware/circuit.net.yaml"),
        )
        .unwrap();
        let mut obs = Observations::default();
        obs.pin_events
            .insert("PA5".into(), vec![(0, false), (1000, true), (2000, false)]);
        obs.virtual_us = 3000;
        obs.instructions = 123;
        obs.stop_reason = "virtual_time_limit".into();
        let opts = VizOptions::default();
        let a = render_svg(&scene, &obs, &opts);
        let b = render_svg(&scene, &obs, &opts);
        assert_eq!(a, b, "SVG 必须确定性");
        let g1 = render_gif(
            &scene,
            &obs,
            &VizOptions {
                frames: 4,
                ..opts.clone()
            },
        );
        let g2 = render_gif(&scene, &obs, &VizOptions { frames: 4, ..opts });
        assert_eq!(g1, g2, "GIF 必须确定性");
        assert_eq!(&g1[0..6], b"GIF89a");
    }

    /// SVG 必须是合法 XML 骨架（有根元素、闭合）。
    #[test]
    fn svg_is_well_formed() {
        let root = repo_root();
        let scene = load_scene(
            &root,
            &root.join("tests/e2e/t1-boot-real-firmware/circuit.net.yaml"),
        )
        .unwrap();
        let mut obs = Observations::default();
        obs.pin_events.insert("PA5".into(), vec![(0, true)]);
        obs.virtual_us = 1000;
        obs.stop_reason = "virtual_time_limit".into();
        let s = render_svg(&scene, &obs, &VizOptions::default());
        assert!(s.starts_with("<?xml"), "要有 XML 声明");
        assert!(s.contains("<svg "), "要有 svg 根元素");
        assert!(s.trim_end().ends_with("</svg>"), "必须闭合");
        // 尖括号数量应配对（粗略但有效）
        let open = s.matches('<').count();
        let close = s.matches('>').count();
        assert_eq!(open, close, "标签未配对");
    }
}
