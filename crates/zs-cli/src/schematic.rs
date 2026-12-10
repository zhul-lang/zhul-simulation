//! **`zs schematic`：原理图模式的仿真视图**（2026-11-17）。
//!
//! 与 `zs wave`（时序图）互补：这里画的是**电路原理图**——电源/电阻/LED/MCU 引脚 + 网表连线，
//! 并把某一次电路求解的**电气量**叠在图上（节点电压、元件电流、LED 亮度）。
//!
//! 数据来源：
//! * 电路结构：`case.yaml` 的 `circuit.netlist`（`znet/1` JSON）；
//! * 电气量：`zs test --circuit-trace <file>` 产生的采样 JSONL（每行一次求解快照），
//!   `--at <t>` 取该时刻之前最近的一条；不给就用最后一条。
//!
//! 符号是**简化画法**（IEC/ANSI 风格的电源/电阻/LED/接地），不是 EDA 精度；目的是"看懂电路在干什么"。

use crate::cosim_cmd::CircuitEnv; // 只为文档指向：电气量口径与联合仿真一致
use crate::wave::parse_time;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

type Rgb = (u8, u8, u8);
const BG: Rgb = (0x0B, 0x10, 0x20);
const PANEL: Rgb = (0x10, 0x17, 0x2B);
const LINE: Rgb = (0x22, 0x30, 0x4F);
const TEXT: Rgb = (0xE6, 0xED, 0xF7);
const DIM: Rgb = (0x8B, 0x9B, 0xB4);
const POWER: Rgb = (0xF8, 0x71, 0x71);
const GROUND: Rgb = (0x94, 0xA3, 0xB8);
const SIGNAL: Rgb = (0x22, 0xD3, 0xEE);
const LED_ON: Rgb = (0xFA, 0xCC, 0x15);
const MCU: Rgb = (0x60, 0xA5, 0xFA);

// ── 电路采样（JSONL，手写解析；字段名本仓自产自用）──────────────────
#[derive(Default, Clone)]
struct CircuitSample {
    t_us: u64,
    pins: BTreeMap<String, (f64, String)>,
    elems: BTreeMap<String, (f64, f64, Option<f64>)>, // v, i, brightness
}

fn field<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let pat = format!("\"{key}\":");
    let i = line.find(&pat)? + pat.len();
    let rest = line[i..].trim_start();
    if let Some(stripped) = rest.strip_prefix('"') {
        Some(&stripped[..stripped.find('"')?])
    } else {
        Some(rest[..rest.find([',', '}']).unwrap_or(rest.len())].trim())
    }
}

fn parse_samples(text: &str) -> Vec<CircuitSample> {
    let mut out = Vec::new();
    for line in text.lines() {
        if !line.trim_start().starts_with('{') {
            continue;
        }
        let mut s = CircuitSample {
            t_us: field(line, "t_us").and_then(|v| v.parse().ok()).unwrap_or(0),
            ..Default::default()
        };
        // 用 `],"elements":[` 把一行切成"引脚段"和"元件段"，避免把元件误当引脚。
        let (pin_part, elem_part) = match line.split_once("],\"elements\":[") {
            Some((a, b)) => (a, b),
            None => (line, ""),
        };
        for chunk in pin_part.split("{\"id\":\"").skip(1) {
            let Some(id_end) = chunk.find('"') else { continue };
            let id = &chunk[..id_end];
            let v = field(chunk, "voltage_v")
                .and_then(|x| x.parse().ok())
                .unwrap_or(0.0);
            let level = field(chunk, "level").unwrap_or("unknown").to_string();
            s.pins.insert(id.to_string(), (v, level));
        }
        for chunk in elem_part.split("{\"id\":\"").skip(1) {
            let Some(id_end) = chunk.find('"') else { continue };
            let id = &chunk[..id_end];
            let v = field(chunk, "voltage_v")
                .and_then(|x| x.parse().ok())
                .unwrap_or(0.0);
            let i = field(chunk, "current_a")
                .and_then(|x| x.parse().ok())
                .unwrap_or(0.0);
            let b = field(chunk, "brightness").and_then(|x| x.parse().ok());
            s.elems.insert(id.to_string(), (v, i, b));
        }
        out.push(s);
    }
    out
}

// ── 极简 SVG 构建 ───────────────────────────────────────────────────
struct Svg {
    out: String,
    clip: bool,
}

impl Svg {
    fn new(w: u32, h: u32) -> Self {
        let mut s = Self {
            out: String::new(),
            clip: false,
        };
        s.out.push_str(&format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}" font-family="'PingFang SC','Noto Sans CJK SC','Helvetica Neue',Arial,sans-serif"><rect width="{w}" height="{h}" fill="{}"/>"#,
            rgb(BG)
        ));
        s
    }
    fn note_clip(&mut self) {
        if !self.clip {
            self.clip = true;
            self.out.push_str(&format!(
                r#"<defs><linearGradient id="glow" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="{}" stop-opacity="0.95"/><stop offset="1" stop-color="{}" stop-opacity="0.05"/></linearGradient></defs>"#,
                rgb(LED_ON),
                rgb(LED_ON)
            ));
        }
    }
    fn line(&mut self, a: (f32, f32), b: (f32, f32), c: Rgb, w: f32) {
        self.out.push_str(&format!(
            r#"<line x1="{:.1}" y1="{:.1}" x2="{:.1}" y2="{:.1}" stroke="{}" stroke-width="{w}" stroke-linecap="round"/>"#,
            a.0,
            a.1,
            b.0,
            b.1,
            rgb(c)
        ));
    }
    #[allow(clippy::too_many_arguments)]
    fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, stroke: Option<Rgb>, fill: Option<Rgb>, sw: f32, rx: f32) {
        let st = stroke
            .map(|c| format!(r#"stroke="{}" stroke-width="{sw}""#, rgb(c)))
            .unwrap_or_default();
        let fi = fill
            .map(|c| format!(r#"fill="{}""#, rgb(c)))
            .unwrap_or_else(|| r#"fill="none""#.to_string());
        self.out.push_str(&format!(
            r#"<rect x="{x:.1}" y="{y:.1}" width="{w:.1}" height="{h:.1}" rx="{rx}" {fi} {st}/>"#
        ));
    }
    fn poly(&mut self, pts: &[(f32, f32)], stroke: Rgb, w: f32, fill: Option<Rgb>) {
        let d: Vec<String> = pts.iter().map(|p| format!("{:.1},{:.1}", p.0, p.1)).collect();
        let f = fill.map(rgb).unwrap_or_else(|| "none".to_string());
        self.out.push_str(&format!(
            r#"<polyline points="{}" fill="{f}" stroke="{}" stroke-width="{w}" stroke-linejoin="round"/>"#,
            d.join(" "),
            rgb(stroke)
        ));
    }
    fn circle(&mut self, c: (f32, f32), r: f32, stroke: Option<Rgb>, fill: Option<Rgb>, sw: f32) {
        let st = stroke
            .map(|x| format!(r#"stroke="{}" stroke-width="{sw}""#, rgb(x)))
            .unwrap_or_default();
        let fi = fill
            .map(|x| format!(r#"fill="{}""#, rgb(x)))
            .unwrap_or_else(|| r#"fill="none""#.to_string());
        self.out.push_str(&format!(
            r#"<circle cx="{:.1}" cy="{:.1}" r="{r:.1}" {fi} {st}/>"#,
            c.0, c.1
        ));
    }
    fn text(&mut self, at: (f32, f32), s: &str, c: Rgb, size: f32, anchor: &str) {
        let esc = s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
        self.out.push_str(&format!(
            r#"<text x="{:.1}" y="{:.1}" fill="{}" font-size="{size}" text-anchor="{anchor}">{esc}</text>"#,
            at.0, at.1, rgb(c)
        ));
    }
    fn vtext(&mut self, at: (f32, f32), s: &str, c: Rgb, size: f32) {
        let esc = s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
        self.out.push_str(&format!(
            r#"<text x="{:.1}" y="{:.1}" fill="{}" font-size="{size}" text-anchor="middle" transform="rotate(-90 {:.1} {:.1})">{esc}</text>"#,
            at.0, at.1, rgb(c), at.0, at.1
        ));
    }
    fn finish(mut self) -> String {
        self.out.push_str("</svg>\n");
        self.out
    }
}

fn rgb(c: Rgb) -> String {
    format!("rgb({},{},{})", c.0, c.1, c.2)
}

// ── 原理图绘制 ──────────────────────────────────────────────────────
fn draw(
    svg: &mut Svg,
    netlist: &zs_net::Netlist,
    sample: Option<&CircuitSample>,
    case_id: &str,
    model: &str,
) {
    let w = 1200.0f32;
    let _ = w;
    // 标题
    svg.text((48.0, 56.0), "原理图模式 · 电路 + 电气量", TEXT, 26.0, "start");
    svg.text(
        (48.0, 84.0),
        &format!("{case_id} · {model} · 采样 t = {}", sample.map(|s| format!("{} µs", s.t_us)).unwrap_or_else(|| "—".into())),
        DIM,
        13.0,
        "start",
    );
    svg.text((1152.0, 56.0), "zs schematic", SIGNAL, 14.0, "end");
    svg.line((48.0, 104.0), (1152.0, 104.0), LINE, 1.0);

    // MCU 引脚（netlist.pins）
    let pin_x = 120.0f32;
    let pin_y0 = 160.0f32;
    let row_h = 46.0f32;
    let box_w = 200.0f32;
    let box_h = (netlist.pins.len().max(1) as f32) * row_h + 56.0;
    svg.rect(pin_x, pin_y0 - 28.0, box_w, box_h, Some(MCU), Some((0x14, 0x1E, 0x33)), 2.0, 12.0);
    svg.text(
        (pin_x + box_w / 2.0, pin_y0 - 6.0),
        "MCU",
        MCU,
        15.0,
        "middle",
    );
    let mut pin_points: Vec<(f32, f32, String, String)> = Vec::new();
    for (i, p) in netlist.pins.iter().enumerate() {
        let y = pin_y0 + 18.0 + i as f32 * row_h;
        svg.text((pin_x + 14.0, y + 4.0), &p.id, TEXT, 13.0, "start");
        svg.line((pin_x + box_w, y), (pin_x + box_w + 46.0, y), SIGNAL, 2.0);
        let (val, level) = sample
            .and_then(|s| s.pins.get(&p.id))
            .map(|(v, l)| (format!("{v:.3} V"), l.clone()))
            .unwrap_or_else(|| ("—".to_string(), "unknown".to_string()));
        let color = match level.as_str() {
            "high" => (0x34, 0xD3, 0x99),
            "low" => (0xF8, 0x71, 0x71),
            _ => DIM,
        };
        svg.text(
            (pin_x + box_w + 6.0, y - 7.0),
            &format!("{val} · {level}"),
            color,
            11.0,
            "start",
        );
        pin_points.push((pin_x + box_w + 46.0, y, p.node.clone(), p.id.clone()));
    }

    // 非引脚元件：右侧网格
    let elem_x = 640.0f32;
    let elem_y0 = 170.0f32;
    let elem_dx = 340.0f32;
    let elem_dy = 130.0f32;
    let mut terminals: Vec<(f32, f32, String)> = Vec::new();
    for (idx, e) in netlist.elements.iter().enumerate() {
        let row = idx % 4;
        let col = idx / 4;
        let cx = elem_x + col as f32 * elem_dx;
        let cy = elem_y0 + row as f32 * elem_dy;
        let x0 = cx;
        let x1 = cx + 190.0;
        let y = cy;
        let (v, i, b) = sample
            .and_then(|s| s.elems.get(&e.id))
            .copied()
            .unwrap_or((0.0, 0.0, None));
        // 两个端子
        svg.line((x0 - 34.0, y), (x0, y), LINE, 2.0);
        svg.line((x1, y), (x1 + 34.0, y), LINE, 2.0);
        terminals.push((x0 - 34.0, y, e.a.clone()));
        terminals.push((x1 + 34.0, y, e.b.clone()));
        svg.text((cx + 95.0, cy - 52.0), &e.id, TEXT, 14.0, "middle");
        svg.text((cx + 95.0, cy - 36.0), &e.a, DIM, 10.0, "middle");
        match e.kind {
            zs_net::ElemKind::Resistor => {
                // 锯齿电阻
                let mut pts = vec![(x0, y)];
                let n = 6;
                let step = (x1 - x0) / (n as f32 * 2.0);
                for k in 0..n {
                    pts.push((x0 + step * (2 * k + 1) as f32, y - 16.0));
                    pts.push((x0 + step * (2 * k + 2) as f32, y + 16.0));
                }
                pts.push((x1, y));
                svg.poly(&pts, (0xE2, 0xE8, 0xF0), 2.0, None);
                svg.text(
                    (cx + 95.0, cy + 36.0),
                    &format!("{} Ω", fmt_ohm(e.value)),
                    DIM,
                    11.0,
                    "middle",
                );
            }
            zs_net::ElemKind::VSource => {
                let mid = (x0 + x1) / 2.0;
                svg.line((x0, y), (mid - 26.0, y), LINE, 2.0);
                svg.line((mid + 26.0, y), (x1, y), LINE, 2.0);
                svg.circle((mid, y), 26.0, Some(POWER), Some((0x1A, 0x12, 0x12)), 2.0);
                svg.text((mid, y + 6.0), "+", POWER, 18.0, "middle");
                svg.text((mid - 16.0, y - 6.0), "−", POWER, 16.0, "middle");
                svg.text(
                    (cx + 95.0, cy + 36.0),
                    &format!("{} V", fmt_v(e.value)),
                    DIM,
                    11.0,
                    "middle",
                );
            }
            zs_net::ElemKind::Led | zs_net::ElemKind::Diode => {
                let mid = (x0 + x1) / 2.0;
                svg.line((x0, y), (mid - 22.0, y), LINE, 2.0);
                svg.line((mid + 14.0, y), (x1, y), LINE, 2.0);
                // 三角形（阳极在左）
                svg.poly(&[(mid - 22.0, y - 20.0), (mid - 22.0, y + 20.0), (mid + 14.0, y)], LED_ON, 2.0, Some((0x3A, 0x2E, 0x0A)));
                svg.line((mid + 14.0, y - 20.0), (mid + 14.0, y + 20.0), LED_ON, 3.0);
                // 发光箭头 + 亮度光晕
                let bright = b.unwrap_or(0.0).clamp(0.0, 1.0);
                if e.kind == zs_net::ElemKind::Led {
                    svg.note_clip();
                    let r = 16.0f32 + 30.0 * bright as f32;
                    svg.circle(
                        (mid + 30.0, y - 26.0),
                        r,
                        Some(LED_ON),
                        Some((0x3A, 0x2E, 0x0A)),
                        1.0,
                    );
                    svg.line((mid + 22.0, y - 34.0), (mid + 40.0, y - 50.0), LED_ON, 2.0);
                    svg.line((mid + 34.0, y - 30.0), (mid + 52.0, y - 46.0), LED_ON, 2.0);
                }
            }
            _ => {
                svg.rect(x0, y - 22.0, x1 - x0, 44.0, Some(LINE), Some(PANEL), 2.0, 8.0);
                svg.text((cx + 95.0, y + 5.0), e.kind.as_str(), DIM, 12.0, "middle");
            }
        }
        // 电气量
        svg.text(
            (cx + 95.0, cy + 56.0),
            &format!("{} V · {} mA", fmt_v(v), fmt_ma(i * 1000.0)),
            TEXT,
            12.0,
            "middle",
        );
        if let Some(bb) = b {
            svg.text(
                (cx + 95.0, cy + 74.0),
                &format!("亮度 {:.0}%", bb * 100.0),
                LED_ON,
                11.0,
                "middle",
            );
        }
    }

    // 连线：按网名归组；每个网一条竖直干线（在 MCU 与元件之间），端点水平接入
    let mut nets: BTreeMap<String, Vec<(f32, f32)>> = BTreeMap::new();
    for (x, y, net, _label) in &pin_points {
        nets.entry(net.clone()).or_default().push((*x, *y));
    }
    for (x, y, net) in &terminals {
        nets.entry(net.clone()).or_default().push((*x, *y));
    }
    let trunk_x0 = 460.0f32;
    for (k, (net, pts)) in nets.iter().enumerate() {
        if pts.is_empty() {
            continue;
        }
        // 地：即使只有一个端点也要画接地符号。
        if net == &netlist.ground {
            let (gx, gy) = pts[0];
            svg.line((gx, gy), (gx, gy + 14.0), GROUND, 2.0);
            for (i, wdt) in [18.0f32, 12.0, 6.0].iter().enumerate() {
                svg.line(
                    (gx - wdt, gy + 14.0 + i as f32 * 6.0),
                    (gx + wdt, gy + 14.0 + i as f32 * 6.0),
                    GROUND,
                    2.0,
                );
            }
            svg.text((gx + 24.0, gy + 20.0), net, GROUND, 11.0, "start");
        }
        if pts.len() < 2 {
            continue;
        }
        let color = if net == &netlist.ground {
            GROUND
        } else if net.to_ascii_lowercase().contains("vcc")
            || net.to_ascii_lowercase().contains("v33")
            || net == "V5"
        {
            POWER
        } else {
            SIGNAL
        };
        let tx = trunk_x0 + (k % 3) as f32 * 14.0;
        // 干线
        let y_min = pts.iter().map(|p| p.1).fold(f32::INFINITY, f32::min);
        let y_max = pts.iter().map(|p| p.1).fold(f32::NEG_INFINITY, f32::max);
        svg.line((tx, y_min), (tx, y_max), color, 2.0);
        for (x, y) in pts {
            svg.line((tx, *y), (*x, *y), color, 2.0);
        }
        svg.vtext((tx - 7.0, (y_min + y_max) / 2.0), net, color, 10.5);
        // 地符号
        if net == &netlist.ground {
            svg.line((tx, y_max), (tx, y_max + 14.0), GROUND, 2.0);
            for (i, wdt) in [18.0f32, 12.0, 6.0].iter().enumerate() {
                svg.line(
                    (tx - wdt, y_max + 14.0 + i as f32 * 6.0),
                    (tx + wdt, y_max + 14.0 + i as f32 * 6.0),
                    GROUND,
                    2.0,
                );
            }
        }
    }

    // 图例
    svg.text((48.0, 634.0), "图例", DIM, 12.0, "start");
    let items = [
        (POWER, "电源"),
        (GROUND, "地"),
        (SIGNAL, "信号"),
        (LED_ON, "LED/亮度"),
        (MCU, "MCU 引脚"),
    ];
    let mut lx = 100.0f32;
    for (c, t) in items {
        svg.line((lx, 630.0), (lx + 22.0, 630.0), c, 3.0);
        svg.text((lx + 30.0, 634.0), t, DIM, 12.0, "start");
        lx += 110.0;
    }
    svg.text(
        (1152.0, 634.0),
        "电气量来自 zs test --circuit-trace（事件驱动求解快照）",
        DIM,
        11.0,
        "end",
    );
}

fn fmt_v(v: f64) -> String {
    if v.abs() >= 1.0 {
        format!("{v:.2}")
    } else {
        format!("{v:.3}")
    }
}

fn fmt_ma(ma: f64) -> String {
    if ma.abs() >= 10.0 {
        format!("{ma:.1}")
    } else {
        format!("{ma:.2}")
    }
}

fn fmt_ohm(v: f64) -> String {
    if v >= 1000.0 {
        format!("{:.1}k", v / 1000.0)
    } else {
        format!("{v:.0}")
    }
}

// ── 命令入口 ────────────────────────────────────────────────────────
pub fn cmd_schematic(args: &[String]) -> std::process::ExitCode {
    use std::process::ExitCode;
    const USAGE: &str =
        "用法：zs schematic <case.yaml> [--circuit-trace <file>] [--at <0ms>] [--svg <文件>] [--title <标题>]";
    let mut case_path: Option<PathBuf> = None;
    let mut trace_path: Option<PathBuf> = None;
    let mut at: Option<u64> = None;
    let mut svg_out: Option<PathBuf> = None;
    let mut title: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        let mut take = |what: &str| {
            i += 1;
            args.get(i).cloned().or_else(|| {
                eprintln!("error: {what} 需要一个值");
                None
            })
        };
        match a {
            "--circuit-trace" => match take("--circuit-trace") {
                Some(v) => trace_path = Some(PathBuf::from(v)),
                None => return ExitCode::from(2),
            },
            "--at" => match take("--at").and_then(|v| parse_time(&v)) {
                Some(v) => at = Some(v),
                None => return ExitCode::from(2),
            },
            "--svg" => match take("--svg") {
                Some(v) => svg_out = Some(PathBuf::from(v)),
                None => return ExitCode::from(2),
            },
            "--title" => match take("--title") {
                Some(v) => title = Some(v),
                None => return ExitCode::from(2),
            },
            _ if a.starts_with("--") => {
                eprintln!("error: 未知选项：{a}\n{USAGE}");
                return ExitCode::from(2);
            }
            _ => {
                if case_path.is_none() {
                    case_path = Some(PathBuf::from(a));
                }
            }
        }
        i += 1;
    }
    let Some(case_path) = case_path else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    let case = match crate::case::Case::load(&case_path) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::from(2);
        }
    };
    let Some(netlist_path) = case.netlist.clone() else {
        eprintln!("error: 用例没有声明 circuit.netlist");
        return ExitCode::from(2);
    };
    let net_src = match std::fs::read_to_string(&netlist_path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("error: 读网表失败 {}: {e}", netlist_path.display());
            return ExitCode::from(2);
        }
    };
    let netlist = match zs_net::Netlist::parse(&net_src) {
        Ok(n) => n,
        Err(d) => {
            eprintln!("{}", d.render_text());
            return ExitCode::from(2);
        }
    };
    let samples = match trace_path
        .as_ref()
        .map(std::fs::read_to_string)
        .transpose()
    {
        Ok(Some(text)) => parse_samples(&text),
        Ok(None) => Vec::new(),
        Err(e) => {
            eprintln!("error: 读 circuit-trace 失败：{e}");
            return ExitCode::from(2);
        }
    };
    let sample = match at {
        Some(t) => samples
            .iter()
            .rev()
            .find(|s| s.t_us <= t)
            .or_else(|| samples.first()),
        None => samples.last(),
    };
    let out = svg_out.unwrap_or_else(|| PathBuf::from("schematic.svg"));
    let title = title.unwrap_or_else(|| case.id.clone());
    let mut svg = Svg::new(1200, 670);
    draw(&mut svg, &netlist, sample, &title, &case.mcu_model);
    if let Err(e) = std::fs::write(&out, svg.finish()) {
        eprintln!("error: 写 SVG 失败：{e}");
        return ExitCode::from(1);
    }
    println!("已写出原理图：{}", out.display());
    if samples.is_empty() {
        eprintln!("提示：没给 --circuit-trace，图上只有结构没有电气量（先跑 `zs test <case> --circuit-trace ct.jsonl`）");
    }
    ExitCode::SUCCESS
}

// 说明：`CircuitEnv` 只用于保证"电气量口径"与联合仿真同一份实现（见 cosim_cmd）。
#[allow(dead_code)]
fn _same_env(_: &CircuitEnv) {}

#[allow(dead_code)]
fn _same_path(_: &Path) {}
