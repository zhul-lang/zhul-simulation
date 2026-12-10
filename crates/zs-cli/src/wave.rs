//! **`zs wave`：把 trace（JSONL）画成示波器风格的时序图**（SVG / GIF）。
//!
//! 为什么另起一个渲染器：`zs viz` 是"版图 + 波形"的混合视图，依赖网表/符号/场景布局，
//! 适合 ARM 用例；而 8051/AVR/Xtensa 的产物验证最需要的是**数字时序图**——
//! 一根线一个信号、横轴是虚拟时间、旁边标着 UART 文本与 PWM 占空比。
//! 那个视图在 `viz` 里画出来又空又小（48 帧动图只有一根 PC13），所以这里单独做：
//!
//! ```text
//! zs wave <trace.jsonl> --gif out.gif [--svg out.svg] [--from 0ms] [--to 5ms]
//!                        [--title "..."] [--width 1400] [--height 760]
//! ```
//!
//! 输入只有 trace 事件（`pin`/`gpio`/`uart_line`/`pwm_duty`/`run_stop`），**不做推断**。
//! 输出是**单帧**静态图（SVG 矢量；GIF 单帧索引色，便于贴到文档/GUI 里预览）。

use crate::gif::{GifWriter, Palette};
use crate::viz::{Anchor, Canvas, RasterCanvas};
use std::collections::BTreeMap;

// ── 配色（深色示波器风）──────────────────────────────────────────────
type Rgb = (u8, u8, u8);
const BG: Rgb = (0x0B, 0x10, 0x20);
const BG_LANE: Rgb = (0x10, 0x17, 0x2B);
const GRID: Rgb = (0x1D, 0x27, 0x40);
const TEXT: Rgb = (0xE6, 0xED, 0xF7);
const DIM: Rgb = (0x8B, 0x9B, 0xB4);
const ACCENT: Rgb = (0x22, 0xD3, 0xEE);
const HIGH: Rgb = (0x34, 0xD3, 0x99);
const LOW: Rgb = (0x64, 0x74, 0x8B);
const UART_TX: Rgb = (0xFA, 0xCC, 0x15);
const PWM: Rgb = (0xF4, 0x72, 0xB6);
const PIN_COLORS: [Rgb; 6] = [
    (0x22, 0xD3, 0xEE),
    (0x34, 0xD3, 0x99),
    (0xFA, 0xCC, 0x15),
    (0xF4, 0x72, 0xB6),
    (0xA7, 0x8B, 0xFA),
    (0xFB, 0x92, 0x3C),
];

fn palette() -> Palette {
    Palette::new(vec![
        BG, BG_LANE, GRID, TEXT, DIM, ACCENT, HIGH, LOW, UART_TX, PWM, (0x1B, 0x24, 0x3B),
        (0x27, 0x33, 0x51), (0xFF, 0xFF, 0xFF), (0x0F, 0x14, 0x26), (0x2D, 0x3B, 0x5E),
        PIN_COLORS[0], PIN_COLORS[1], PIN_COLORS[2], PIN_COLORS[3], PIN_COLORS[4],
        PIN_COLORS[5],
        (0x12, 0x33, 0x3A), // 高电平填充（青系）
        (0x33, 0x24, 0x3C), // PWM 填充（紫系）
        (0x2A, 0x22, 0x12), // UART 文本框底色
    ])
}

// ── trace 解析（只认本仓 trace JSONL 的字段；不引 JSON 依赖）──────────────
#[derive(Debug, Default, Clone)]
struct Trace {
    /// 引脚事件：名字 → [(t_us, high)]
    pins: BTreeMap<String, Vec<(u64, bool)>>,
    uart: Vec<(u64, String, String, bool)>, // (t, port, text, partial)
    pwm: BTreeMap<String, Vec<(u64, u64, u64)>>, // 名字 → [(t, compare, period)]
    total_us: u64,
    events: usize,
}

/// 把窗口末端取整到"好看"的刻度（1/2/5 × 10^k µs），避免 x 轴出现 6.148 这种数。
pub(crate) fn nice_ceil(us: u64) -> u64 {
    if us == 0 {
        return 1;
    }
    let mag = 10u64.pow((us as f64).log10().floor().max(0.0) as u32);
    for m in [1u64, 2, 5, 10] {
        if us <= m * mag {
            return m * mag;
        }
    }
    10 * mag
}

impl Trace {
    /// 最后一个**可画事件**的时刻（µs）；没有事件时退回 `total_us`。
    fn last_event_us(&self) -> u64 {
        let mut last = 0u64;
        for ev in self.pins.values() {
            if let Some((t, _)) = ev.last() {
                last = last.max(*t);
            }
        }
        for (t, _, _, _) in &self.uart {
            last = last.max(*t);
        }
        for ev in self.pwm.values() {
            if let Some((t, _, _)) = ev.last() {
                last = last.max(*t);
            }
        }
        last.max(1)
    }
}

fn field<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let pat = format!("\"{key}\":");
    let i = line.find(&pat)? + pat.len();
    let rest = line[i..].trim_start();
    if let Some(stripped) = rest.strip_prefix('"') {
        let end = stripped.find('"')?;
        Some(&stripped[..end])
    } else {
        let end = rest
            .find([',', '}'])
            .unwrap_or(rest.len());
        Some(rest[..end].trim())
    }
}

fn num(line: &str, key: &str) -> Option<u64> {
    field(line, key)?.parse().ok()
}

fn unescape(s: &str) -> String {
    s.replace("\\r", "\r")
        .replace("\\n", "\n")
        .replace("\\\"", "\"")
        .replace("\\\\", "\\")
}

fn parse_trace(text: &str) -> Trace {
    let mut tr = Trace::default();
    for line in text.lines() {
        let line = line.trim();
        if !line.starts_with('{') {
            continue;
        }
        tr.events += 1;
        let kind = field(line, "kind").unwrap_or("");
        let t = num(line, "t_us").unwrap_or(0);
        tr.total_us = tr.total_us.max(t);
        match kind {
            "pin" => {
                let port = num(line, "port").unwrap_or(0);
                let pin = num(line, "pin").unwrap_or(0);
                let high = field(line, "level") == Some("high");
                tr.pins
                    .entry(format!("P{port}.{pin}"))
                    .or_default()
                    .push((t, high));
            }
            "gpio" => {
                let port = field(line, "port").unwrap_or("?");
                let pin = num(line, "pin").unwrap_or(0);
                let high = field(line, "level") == Some("high");
                tr.pins
                    .entry(format!("P{port}{pin}"))
                    .or_default()
                    .push((t, high));
            }
            "uart_line" => {
                tr.uart.push((
                    t,
                    field(line, "port").unwrap_or("UART").to_string(),
                    unescape(field(line, "text").unwrap_or("")),
                    field(line, "partial") == Some("true"),
                ));
            }
            "pwm_duty" => {
                let timer = field(line, "timer").unwrap_or("PWM");
                let ch = num(line, "channel").unwrap_or(0);
                let compare = num(line, "compare").unwrap_or(0);
                let period = num(line, "period").unwrap_or(0).max(1);
                tr.pwm
                    .entry(format!("{timer} ch{ch}"))
                    .or_default()
                    .push((t, compare, period));
            }
            _ => {}
        }
    }
    tr
}

// ── 时间轴 ──────────────────────────────────────────────────────────
pub(crate) fn parse_time(s: &str) -> Option<u64> {
    let t = s.trim().to_ascii_lowercase();
    let (num, mul) = if let Some(v) = t.strip_suffix("ms") {
        (v, 1000.0)
    } else if let Some(v) = t.strip_suffix("us") {
        (v, 1.0)
    } else if let Some(v) = t.strip_suffix('s') {
        (v, 1_000_000.0)
    } else {
        (t.as_str(), 1.0)
    };
    num.parse::<f64>().ok().map(|v| (v * mul) as u64)
}

fn fmt_tick(us: u64) -> String {
    if us == 0 {
        return "0".to_string();
    }
    if us % 1_000_000 == 0 {
        format!("{}s", us / 1_000_000)
    } else if us % 1_000 == 0 {
        let ms = us as f64 / 1e3;
        if (ms.fract() * 10.0).round() / 10.0 == 0.0 {
            format!("{}ms", ms.round() as u64)
        } else {
            format!("{ms:.1}ms")
        }
    } else {
        format!("{us}us")
    }
}

fn fmt_time(us: u64) -> String {
    if us >= 1_000_000 {
        format!("{:.3}s", us as f64 / 1e6)
    } else if us >= 1000 {
        format!("{:.3}ms", us as f64 / 1e3)
    } else {
        format!("{us}us")
    }
}

/// 选一个"好看"的刻度步长（µs）。
fn tick_step(span_us: u64) -> u64 {
    let candidates = [
        10u64, 20, 50, 100, 200, 500, 1000, 2000, 5000, 10_000, 20_000, 50_000, 100_000,
        200_000, 500_000, 1_000_000,
    ];
    let want = span_us / 8;
    candidates
        .iter()
        .copied()
        .find(|c| *c >= want)
        .unwrap_or(1_000_000)
}

// ── 绘制 ────────────────────────────────────────────────────────────
struct Layout {
    x0: f32,
    x1: f32,
    y_top: f32,
    y_bottom: f32,
}

fn color_of_table(i: usize, hsv: &[Rgb]) -> Rgb {
    hsv[i % hsv.len()]
}

type PinLane = (String, Vec<(u64, bool)>, Rgb);
struct View<'a> {
    title: &'a str,
    from: u64,
    to: u64,
    ascii_only: bool,
}

fn draw<C: Canvas>(c: &mut C, w: f32, h: f32, tr: &Trace, view: &View<'_>) {
    let (from, to, title, ascii_only) = (view.from, view.to, view.title, view.ascii_only);
    let t_time_axis = if ascii_only { "virtual time (from CPU cycles)" } else { "虚拟时间（由 CPU 周期换算）" };
    let t_level = if ascii_only { "level" } else { "电平" };
    let t_uart_text = if ascii_only { "text out" } else { "文本输出" };
    let t_uart_bytes = if ascii_only { "UART bytes" } else { "UART 字节" };
    let t_duty = if ascii_only { "duty %" } else { "占空比" };
    let t_nosig = if ascii_only { "NO SIGNALS IN TRACE (pin/uart/pwm empty)" } else { "TRACE 里没有可画的信号（PIN/UART/PWM 全空）" };
    let span = (to.saturating_sub(from)).max(1);
    let l = Layout {
        x0: 150.0,
        x1: w - 170.0,
        y_top: 104.0,
        y_bottom: h - 84.0,
    };
    let tx = |t: u64| -> f32 {
        let f = (t.saturating_sub(from)) as f32 / span as f32;
        l.x0 + (l.x1 - l.x0) * f.clamp(0.0, 1.0)
    };

    // 标题区
    c.text((28.0, 40.0), title, TEXT, 20.0, Anchor::Start);
    c.text(
        (28.0, 66.0),
        &format!(
            "WINDOW {} .. {}   EVENTS {}",
            fmt_time(from),
            fmt_time(to),
            tr.events
        ),
        DIM,
        11.0,
        Anchor::Start,
    );
    c.text(
        (w - 28.0, 40.0),
        if ascii_only { "ZS WAVE / TIMING" } else { "ZS WAVE / 时序图" },
        ACCENT,
        13.0,
        Anchor::End,
    );
    c.text(
        (w - 28.0, 66.0),
        &format!(
            "{}{} / UART {} / PWM {}",
            tr.pins.len(),
            if ascii_only { " signals" } else { " 信号" },
            tr.uart.len(),
            tr.pwm.len()
        ),
        DIM,
        11.0,
        Anchor::End,
    );

    // 竖直网格 + 时间刻度
    let step = tick_step(span);
    let mut t = from - from % step;
    while t <= to {
        if t >= from {
            let x = tx(t);
            c.line((x, l.y_top - 6.0), (x, l.y_bottom + 6.0), GRID, 1.0);
            c.text(
                (x, l.y_bottom + 20.0),
                &fmt_tick(t),
                DIM,
                10.0,
                Anchor::Middle,
            );
        }
        t += step;
    }
    c.text(
        ((l.x0 + l.x1) / 2.0, l.y_bottom + 42.0),
        t_time_axis,
        DIM,
        11.0,
        Anchor::Middle,
    );
    c.line((l.x0, l.y_bottom + 6.0), (l.x1, l.y_bottom + 6.0), GRID, 1.0);

    // 车道分配
    #[allow(clippy::type_complexity)]
    let mut lanes: Vec<PinLane> = Vec::new();
    for (i, (name, ev)) in tr.pins.iter().enumerate() {
        lanes.push((name.clone(), ev.clone(), color_of_table(i, &PIN_COLORS)));
    }
    #[allow(clippy::type_complexity)]
    let uart_lanes: Vec<&(u64, String, String, bool)> = tr.uart.iter().collect();
    #[allow(clippy::type_complexity)]
    let pwm_lanes: Vec<(&String, &Vec<(u64, u64, u64)>)> = tr.pwm.iter().collect();
    let n_lanes = lanes.len() + usize::from(!uart_lanes.is_empty()) * 2 + pwm_lanes.len();
    if n_lanes == 0 {
        c.text(
            ((l.x0 + l.x1) / 2.0, (l.y_top + l.y_bottom) / 2.0),
            t_nosig,
            DIM,
            14.0,
            Anchor::Middle,
        );
        return;
    }
    // 车道高度上限：信号少时不要拉满整块画布（留白会让图显得空，但拉太长更丑）
    let avail = l.y_bottom - l.y_top;
    let lane_h = (avail / n_lanes as f32).min(200.0);
    let total_h = lane_h * n_lanes as f32;
    let mut y = l.y_top + (avail - total_h) / 2.0;

    // 数字信号车道
    for (name, ev, color) in &lanes {
        let color = *color;
        let y_hi = y + lane_h * 0.22;
        let y_lo = y + lane_h * 0.78;
        c.rect(
            (l.x0, y + 2.0),
            (l.x1 - l.x0, lane_h - 4.0),
            None,
            Some(BG_LANE),
            0.0,
        );
        c.line((l.x0, y_hi), (l.x1, y_hi), GRID, 1.0);
        c.line((l.x0, y_lo), (l.x1, y_lo), GRID, 1.0);
        // 波形：高电平区间先填一层淡色，再叠阶梯线（更像示波器）
        let mut segments: Vec<(f32, f32)> = Vec::new(); // 高电平的 (x_from, x_to)
        let mut level_high = !ev.first().map(|e| e.1).unwrap_or(false);
        let mut seg_start = l.x0;
        for (t, high) in ev.iter() {
            if *high != level_high {
                let x = tx(*t);
                if level_high {
                    segments.push((seg_start, x));
                }
                level_high = *high;
                seg_start = x;
            }
        }
        if level_high {
            segments.push((seg_start, l.x1));
        }
        for (a, b) in &segments {
            c.rect(
                (*a, y_hi),
                (b - a, y_lo - y_hi),
                None,
                Some((0x12, 0x33, 0x3A)),
                0.0,
            );
        }
        let mut prev: Option<(f32, f32)> = None;
        let mut level_y = y_lo;
        for (i, (t, high)) in ev.iter().enumerate() {
            let x = tx(*t);
            let target = if *high { y_hi } else { y_lo };
            if i == 0 {
                // 事件之前：反相电平
                let first = if *high { y_lo } else { y_hi };
                c.line((l.x0, first), (x, first), color, 2.0);
                c.line((x, first), (x, target), color, 2.0);
            } else if let Some((px, py)) = prev {
                c.line((px, py), (x, py), color, 2.0);
                c.line((x, py), (x, target), color, 2.0);
            }
            prev = Some((x, target));
            level_y = target;
        }
        if let Some((px, py)) = prev {
            c.line((px, py), (l.x1, py), color, 2.0);
        }
        // 左侧：信号名（彩色）+ 电平轨标注
        c.text((l.x0 - 18.0, y + lane_h * 0.5 + 4.0), name, color, 13.0, Anchor::End);
        c.text((l.x0 - 18.0, y + lane_h * 0.5 + 20.0), t_level, DIM, 9.0, Anchor::End);
        c.text((l.x1 + 10.0, y_hi + 4.0), "H", HIGH, 9.0, Anchor::Start);
        c.text((l.x1 + 10.0, y_lo + 4.0), "L", LOW, 9.0, Anchor::Start);
        // 右侧：当前电平 + 窗口内占空比
        let last_high = ev.last().map(|e| e.1).unwrap_or(false);
        c.text(
            (l.x1 + 10.0, level_y + 4.0),
            if last_high { "HIGH" } else { "LOW" },
            if last_high { HIGH } else { DIM },
            11.0,
            Anchor::Start,
        );
        let high_frac = segments
            .iter()
            .map(|(a, b)| (b - a).max(0.0))
            .sum::<f32>()
            / (l.x1 - l.x0).max(1.0);
        c.text(
            (l.x1 + 10.0, level_y + 22.0),
            &format!("{:.1}%", high_frac * 100.0),
            color,
            10.0,
            Anchor::Start,
        );
        y += lane_h;
    }

    // UART 车道
    if !uart_lanes.is_empty() {
        // 文本车道
        c.rect(
            (l.x0, y + 2.0),
            (l.x1 - l.x0, lane_h - 4.0),
            None,
            Some(BG_LANE),
            0.0,
        );
        c.line((l.x0, y + lane_h / 2.0), (l.x1, y + lane_h / 2.0), GRID, 1.0);
        let ports: Vec<&str> = {
            let mut v: Vec<&str> = uart_lanes.iter().map(|e| e.1.as_str()).collect();
            v.sort_unstable();
            v.dedup();
            v
        };
        c.text(
            (l.x0 - 18.0, y + lane_h * 0.5 + 4.0),
            &ports.join("/"),
            UART_TX,
            13.0,
            Anchor::End,
        );
        c.text((l.x0 - 18.0, y + lane_h * 0.5 + 20.0), t_uart_text, DIM, 9.0, Anchor::End);
        for (t, _p, text, partial) in &uart_lanes {
            let x = tx(*t);
            let shown = text.replace('\r', "\\r").replace('\n', "\\n");
            let shown = if shown.len() > 22 {
                format!("{}…", &shown[..22])
            } else {
                shown
            };
            let label = if *partial {
                format!("{shown}*")
            } else {
                shown
            };
            // 竖直事件线 + 圆点 + 带边框的文本块（比裸文字清楚）
            c.line((x, y + 6.0), (x, y + lane_h - 6.0), UART_TX, 1.0);
            c.circle((x, y + lane_h * 0.5), 3.0, UART_TX);
            let box_w = label.chars().count() as f32 * 12.0 + 14.0;
            c.rect(
                (x + 5.0, y + lane_h * 0.5 - 20.0),
                (box_w, 28.0),
                Some(UART_TX),
                Some((0x2A, 0x22, 0x12)),
                1.0,
            );
            c.text(
                (x + 11.0, y + lane_h * 0.5 - 12.0),
                &label,
                UART_TX,
                11.0,
                Anchor::Start,
            );
            c.text(
                (x - 6.0, y + lane_h * 0.5 - 24.0),
                &fmt_time(*t),
                DIM,
                9.0,
                Anchor::End,
            );
        }
        y += lane_h;
        // 字节序列车道（每个 uart_line 的字节数）
        c.rect(
            (l.x0, y + 2.0),
            (l.x1 - l.x0, lane_h - 4.0),
            None,
            Some(BG_LANE),
            0.0,
        );
        c.text(
            (l.x0 - 18.0, y + lane_h * 0.5 + 4.0),
            t_uart_bytes,
            UART_TX,
            12.0,
            Anchor::End,
        );
        let mut total = 0usize;
        for (t, _p, text, _partial) in &uart_lanes {
            let bytes: Vec<u8> = text
                .replace("\\r", "\r")
                .replace("\\n", "\n")
                .bytes()
                .collect();
            total += bytes.len();
            let x_end = tx(*t);
            let cell = 18.0f32;
            let w = (bytes.len() as f32) * cell;
            let x_start = (x_end - w).max(l.x0);
            for (i, b) in bytes.iter().enumerate() {
                let cx = x_start + i as f32 * cell;
                if cx + cell > x_end + 1.0 {
                    break;
                }
                c.rect(
                    (cx, y + lane_h * 0.30),
                    (cell - 2.0, lane_h * 0.40),
                    Some(GRID),
                    Some((0x14, 0x18, 0x24)),
                    1.0,
                );
                c.text(
                    (cx + cell / 2.0 - 1.0, y + lane_h * 0.30 + lane_h * 0.20 + 3.0),
                    &format!("{b:02X}"),
                    TEXT,
                    9.0,
                    Anchor::Middle,
                );
            }
        }
        c.text(
            (l.x1 + 10.0, y + lane_h * 0.5 + 4.0),
            &format!("{total} B"),
            UART_TX,
            11.0,
            Anchor::Start,
        );
        y += lane_h;
    }

    // PWM 车道（占空比阶梯 + 0/50/100 刻度）
    for (name, ev) in &pwm_lanes {
        let y0 = y + 8.0;
        let y1 = y + lane_h - 8.0;
        c.rect(
            (l.x0, y + 2.0),
            (l.x1 - l.x0, lane_h - 4.0),
            None,
            Some(BG_LANE),
            0.0,
        );
        for (pct, lab) in [(0.0f32, "0%"), (50.0, "50%"), (100.0, "100%")] {
            let yy = y1 - (y1 - y0) * pct / 100.0;
            c.line((l.x0, yy), (l.x1, yy), GRID, 1.0);
            c.text((l.x0 - 12.0, yy + 4.0), lab, DIM, 9.0, Anchor::End);
        }
        c.text((l.x0 - 100.0, y + lane_h * 0.5 + 4.0), name, PWM, 12.0, Anchor::Start);
        c.text((l.x0 - 100.0, y + lane_h * 0.5 + 20.0), t_duty, DIM, 9.0, Anchor::Start);
        let mut prev: Option<(f32, f32)> = None;
        for (t, compare, period) in ev.iter() {
            let pct = (*compare as f32 / *period as f32 * 100.0).clamp(0.0, 100.0);
            let x = tx(*t);
            let yy = y1 - (y1 - y0) * pct / 100.0;
            if let Some((px, py)) = prev {
                c.line((px, py), (x, py), PWM, 2.0);
                c.line((x, py), (x, yy), PWM, 2.0);
            } else {
                c.line((l.x0, yy), (x, yy), PWM, 2.0);
            }
            prev = Some((x, yy));
        }
        if let Some((px, py)) = prev {
            c.line((px, py), (l.x1, py), PWM, 2.0);
        }
        if let Some((_t, c0, p0)) = ev.last() {
            let pct = *c0 as f32 / *p0 as f32 * 100.0;
            c.text(
                (l.x1 + 10.0, y + lane_h * 0.5 + 4.0),
                &format!("{pct:.1}%"),
                PWM,
                12.0,
                Anchor::Start,
            );
        }
        y += lane_h;
    }
}

// ── SVG 后端 ────────────────────────────────────────────────────────
struct SvgCanvasC {
    out: String,
}

impl SvgCanvasC {
    fn new(w: f32, h: f32, bg: Rgb) -> Self {
        let mut out = String::new();
        out.push_str(&format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}"
     font-family="'PingFang SC','Noto Sans CJK SC','Helvetica Neue',Arial,sans-serif">
<rect width="{w}" height="{h}" fill="rgb({},{},{})"/>"#,
            bg.0, bg.1, bg.2
        ));
        Self { out }
    }
    fn rgb(c: Rgb) -> String {
        format!("rgb({},{},{})", c.0, c.1, c.2)
    }
}

impl Canvas for SvgCanvasC {
    fn line(&mut self, a: (f32, f32), b: (f32, f32), color: Rgb, width: f32) {
        self.out.push_str(&format!(
            r#"<line x1="{:.2}" y1="{:.2}" x2="{:.2}" y2="{:.2}" stroke="{}" stroke-width="{width:.2}" stroke-linecap="round"/>"#,
            a.0, a.1, b.0, b.1, SvgCanvasC::rgb(color)
        ));
    }
    fn rect(&mut self, at: (f32, f32), size: (f32, f32), stroke: Option<Rgb>, fill: Option<Rgb>, width: f32) {
        let s = stroke.map(|c| format!("stroke=\"{}\" stroke-width=\"{width:.2}\"", SvgCanvasC::rgb(c))).unwrap_or_default();
        let f = fill.map(|c| format!("fill=\"{}\"", SvgCanvasC::rgb(c))).unwrap_or_else(|| "fill=\"none\"".to_string());
        self.out.push_str(&format!(
            r#"<rect x="{:.2}" y="{:.2}" width="{:.2}" height="{:.2}" {f} {s}/>"#,
            at.0, at.1, size.0, size.1
        ));
    }
    fn poly(&mut self, pts: &[(f32, f32)], stroke: Rgb, width: f32) {
        if pts.len() < 2 {
            return;
        }
        let d: Vec<String> = pts.iter().map(|p| format!("{:.2},{:.2}", p.0, p.1)).collect();
        self.out.push_str(&format!(
            r#"<polyline points="{}" fill="none" stroke="{}" stroke-width="{width:.2}"/>"#,
            d.join(" "),
            SvgCanvasC::rgb(stroke)
        ));
    }
    fn circle(&mut self, c: (f32, f32), r: f32, fill: Rgb) {
        self.out.push_str(&format!(
            r#"<circle cx="{:.2}" cy="{:.2}" r="{r:.2}" fill="{}"/>"#,
            c.0, c.1, SvgCanvasC::rgb(fill)
        ));
    }
    fn text(&mut self, at: (f32, f32), s: &str, color: Rgb, size_px: f32, anchor: Anchor) {
        let a = match anchor {
            Anchor::Start => "start",
            Anchor::Middle => "middle",
            Anchor::End => "end",
        };
        let esc = s
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;");
        self.out.push_str(&format!(
            r#"<text x="{:.2}" y="{:.2}" fill="{}" font-size="{size_px:.1}" text-anchor="{a}">{esc}</text>"#,
            at.0, at.1, SvgCanvasC::rgb(color)
        ));
    }
}

impl SvgCanvasC {
    fn finish(mut self) -> String {
        self.out.push_str("</svg>\n");
        self.out
    }
}


// ── Web 报告（HTML + ECharts）───────────────────────────────────────
/// 转义成 JSON 字符串（本文件只处理 `"`、`\`、换行与控制字符）。
fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

/// 一路 trace 的数据（HTML 报告里一个 section = 一个 trace）。
struct Section<'a> {
    title: &'a str,
    tr: &'a Trace,
    from: u64,
    to: u64,
}

/// 生成 ECharts 页面的数据 JSON：`{meta, sections:[{title, digital, pwm, uart}]}`。
fn web_data_json(sections: &[Section<'_>], title: &str) -> String {
    let mut s = String::new();
    s.push_str("{\"meta\":{");
    s.push_str(&format!("\"title\":\"{}\",", json_escape(title)));
    s.push_str(&format!("\"sections\":{}", sections.len()));
    s.push_str("},\"sections\":[");
    for (si, sec) in sections.iter().enumerate() {
        if si > 0 {
            s.push(',');
        }
        let tr = sec.tr;
        s.push_str(&format!(
            "{{\"title\":\"{}\",\"from_us\":{},\"to_us\":{},\"events\":{},",
            json_escape(sec.title),
            sec.from,
            sec.to,
            tr.events
        ));
        // 数字信号：每个名字一条 lane
        s.push_str("\"digital\":[");
        for (i, (name, ev)) in tr.pins.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            let color = PIN_COLORS[i % PIN_COLORS.len()];
            s.push_str(&format!(
                "{{\"name\":\"{}\",\"color\":\"#{:02x}{:02x}{:02x}\",\"points\":[",
                json_escape(name),
                color.0,
                color.1,
                color.2
            ));
            let initial_low = ev.first().map(|e| !e.1).unwrap_or(true);
            s.push_str(&format!("[{},{}]", sec.from, u8::from(initial_low)));
            for (t, high) in ev {
                if *t >= sec.from && *t <= sec.to {
                    s.push_str(&format!(",[{},{}]", t, u8::from(*high)));
                }
            }
            s.push_str("]}");
        }
        s.push_str("],");
        // PWM：每个 timer/ch 一条曲线
        s.push_str("\"pwm\":[");
        for (i, (name, ev)) in tr.pwm.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            s.push_str(&format!("{{\"name\":\"{}\",\"points\":[", json_escape(name)));
            let mut first = true;
            for (t, compare, period) in ev {
                if *t >= sec.from && *t <= sec.to {
                    if !first {
                        s.push(',');
                    }
                    first = false;
                    let pct = *compare as f64 / (*period).max(1) as f64 * 100.0;
                    s.push_str(&format!("[{},{:.2}]", t, pct));
                }
            }
            s.push_str("]}");
        }
        s.push_str("],");
        // UART：按端口分组；每行一个点（整行完成时刻），标签是整行文本
        s.push_str("\"uart\":[");
        let mut by_port: BTreeMap<String, Vec<(u64, String, bool)>> = BTreeMap::new();
        for (t, port, text, partial) in &tr.uart {
            if *t >= sec.from && *t <= sec.to {
                by_port
                    .entry(port.clone())
                    .or_default()
                    .push((*t, text.clone(), *partial));
            }
        }
        for (i, (port, lines)) in by_port.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            s.push_str(&format!(
                "{{\"port\":\"{}\",\"end_us\":{},\"points\":[",
                json_escape(port),
                lines.last().map(|l| l.0).unwrap_or(0)
            ));
            for (k, (t, text, partial)) in lines.iter().enumerate() {
                if k > 0 {
                    s.push(',');
                }
                let shown = if *partial {
                    format!("{text}…")
                } else {
                    text.clone()
                };
                s.push_str(&format!(
                    "[{},\"{}\",\"{}\"]",
                    t,
                    json_escape(&shown),
                    json_escape(&format!("{}", shown.chars().count()))
                ));
            }
            s.push_str("]}");
        }
        s.push_str("]}");
    }
    s.push_str("]}");
    s
}

/// **给 `zs test --html-report` 用**：把一段 trace 文本渲染成单页 HTML 报告。
///
/// 窗口自动取 `0 ..= nice_ceil(最后事件时刻)`（避免把长时间空转的尾巴画进来）。
pub fn report_html_for_trace(trace_text: &str, title: &str, assets: &str) -> String {
    let tr = parse_trace(trace_text);
    // 失败证据图：事件可能全在 t=0（比如"该出现的电平没出现"），此时用整段窗口（含 run_stop）。
    let last = tr.last_event_us();
    let end = if last <= 1 { tr.total_us.max(1) } else { last };
    let to = nice_ceil(end);
    let sec = Section {
        title,
        tr: &tr,
        from: 0,
        to,
    };
    html_report(&[sec], title, assets)
}

fn html_report(sections: &[Section<'_>], title: &str, assets: &str) -> String {
    let tpl = include_str!("wave_report.html");
    let data = web_data_json(sections, title);
    tpl.replace("__TITLE__", &json_escape(title))
        .replace("__ASSETS__", assets)
        .replace("__DATA__", &data)
}

// ── VCD（value change dump，GTKWave/Surfer 可开）─────────────────────
#[allow(clippy::type_complexity)]
fn vcd_text(tr: &Trace, from: u64, to: u64, title: &str) -> String {
    let mut out = String::new();
    out.push_str(&format!("$date {} $end\n", "2026-11-17"));
    out.push_str(&format!(
        "$version zhul-simulation zs wave $end\n$comment {} $end\n",
        title
    ));
    out.push_str("$timescale 1us $end\n$scope module top $end\n");

    // 信号：引脚（1 bit）先定义
    let mut ids: Vec<(String, char, u32)> = Vec::new(); // (名字, 标识符, 位宽)
    let mut next_id = 33u32; // '!'=33
    let mut pin_vars: Vec<(String, char, Vec<(u64, bool)>)> = Vec::new();
    for (name, ev) in &tr.pins {
        let c = char::from_u32(next_id).unwrap_or('!');
        next_id += 1;
        out.push_str(&format!("$var wire 1 {c} {name} $end\n"));
        pin_vars.push((name.clone(), c, ev.clone()));
        ids.push((name.clone(), c, 1));
    }
    // UART：8 位总线
    let mut uart_vars: Vec<(String, char, Vec<(u64, u8)>)> = Vec::new();
    for (port, lines) in {
        let mut by_port: BTreeMap<String, Vec<(u64, String)>> = BTreeMap::new();
        for (t, port, text, _partial) in &tr.uart {
            by_port
                .entry(port.clone())
                .or_default()
                .push((*t, text.clone()));
        }
        by_port
    } {
        let c = char::from_u32(next_id).unwrap_or('!');
        next_id += 1;
        out.push_str(&format!("$var wire 8 {c} {port} $end\n"));
        let mut pts = Vec::new();
        for (t, text) in lines {
            for b in text.bytes() {
                pts.push((t, b));
            }
        }
        uart_vars.push((port, c, pts));
    }
    // PWM：8 位总线（占空比 % 取整）
    let mut pwm_vars: Vec<(String, char, Vec<(u64, u8)>)> = Vec::new();
    for (name, ev) in &tr.pwm {
        let c = char::from_u32(next_id).unwrap_or('!');
        next_id += 1;
        out.push_str(&format!("$var wire 8 {c} {name} $end\n"));
        let mut pts = Vec::new();
        for (t, compare, period) in ev {
            let pct = (*compare as f64 / (*period).max(1) as f64 * 100.0).round() as u8;
            pts.push((*t, pct));
        }
        pwm_vars.push((name.clone(), c, pts));
    }
    out.push_str("$upscope $end\n$enddefinitions $end\n");

    // 事件按时间排序，生成 #time 段
    #[derive(Clone)]
    enum Chg {
        Bit(char, bool),
        Bus(char, u8),
    }
    let mut evs: Vec<(u64, Chg)> = Vec::new();
    for (_, c, pts) in &pin_vars {
        for (t, high) in pts {
            if *t >= from && *t <= to {
                evs.push((*t, Chg::Bit(*c, *high)));
            }
        }
    }
    for (_, c, pts) in &uart_vars {
        for (t, b) in pts {
            if *t >= from && *t <= to {
                evs.push((*t, Chg::Bus(*c, *b)));
            }
        }
    }
    for (_, c, pts) in &pwm_vars {
        for (t, pct) in pts {
            if *t >= from && *t <= to {
                evs.push((*t, Chg::Bus(*c, *pct)));
            }
        }
    }
    evs.sort_by_key(|e| e.0);
    out.push_str("#0\n$dumpvars\n");
    for (_, c, _) in &pin_vars {
        out.push_str(&format!("0{c}\n"));
    }
    for (_, c, pts) in &uart_vars {
        let first = pts.first().map(|p| p.1).unwrap_or(0);
        out.push_str(&format!("b{first:08b} {c}\n"));
    }
    for (_, c, pts) in &pwm_vars {
        let first = pts.first().map(|p| p.1).unwrap_or(0);
        out.push_str(&format!("b{first:08b} {c}\n"));
    }
    out.push_str("$end\n");
    let mut last_t = 0u64;
    for (t, chg) in evs {
        let tt = t.max(last_t);
        if tt != last_t || out.ends_with("$end\n") {
            out.push_str(&format!("#{tt}\n"));
            last_t = tt;
        }
        match chg {
            Chg::Bit(c, high) => out.push_str(&format!("{}{c}\n", u8::from(high))),
            Chg::Bus(c, v) => out.push_str(&format!("b{v:08b} {c}\n")),
        }
    }
    out
}


// ── 测量指标（数据文件 + 预期核对）──────────────────────────────────
#[derive(Debug, Default, Clone)]
struct PinMetrics {
    edges: u64,
    high_us: u64,
    duty_pct: f64,
    rising_period_us: Option<f64>,
}

#[derive(Debug, Default, Clone)]
struct PwmMetrics {
    samples: u64,
    min_pct: f64,
    max_pct: f64,
    last_pct: f64,
}

#[derive(Debug, Default, Clone)]
struct UartMetrics {
    lines: u64,
    bytes: u64,
    text: String,
}

impl Trace {
    /// 每个引脚在 `[from, to]` 窗口内的测量：边沿数、高电平占比、上升沿平均周期。
    fn pin_metrics(&self, from: u64, to: u64) -> BTreeMap<String, PinMetrics> {
        let mut out = BTreeMap::new();
        let span = (to.saturating_sub(from)).max(1) as f64;
        for (name, ev) in &self.pins {
            let mut edges = 0u64;
            let mut high_us = 0u64;
            let mut last_t = from;
            let mut last_high = !ev.first().map(|e| e.1).unwrap_or(false);
            let mut rise_times: Vec<u64> = Vec::new();
            for (t, high) in ev {
                if *t < from || *t > to {
                    continue;
                }
                if last_high {
                    high_us += t.saturating_sub(last_t);
                }
                if *high != last_high {
                    edges += 1;
                    if *high {
                        rise_times.push(*t);
                    }
                }
                last_high = *high;
                last_t = *t;
            }
            if last_high {
                high_us += to.saturating_sub(last_t);
            }
            let period = if rise_times.len() >= 2 {
                let d = rise_times.last().unwrap() - rise_times.first().unwrap();
                Some(d as f64 / (rise_times.len() - 1) as f64)
            } else {
                None
            };
            out.insert(
                name.clone(),
                PinMetrics {
                    edges,
                    high_us,
                    duty_pct: high_us as f64 / span * 100.0,
                    rising_period_us: period,
                },
            );
        }
        out
    }

    fn pwm_metrics(&self, from: u64, to: u64) -> BTreeMap<String, PwmMetrics> {
        let mut out = BTreeMap::new();
        for (name, ev) in &self.pwm {
            let pts: Vec<f64> = ev
                .iter()
                .filter(|(t, _, _)| *t >= from && *t <= to)
                .map(|(_, c, p)| *c as f64 / (*p).max(1) as f64 * 100.0)
                .collect();
            if pts.is_empty() {
                continue;
            }
            out.insert(
                name.clone(),
                PwmMetrics {
                    samples: pts.len() as u64,
                    min_pct: pts.iter().copied().fold(f64::INFINITY, f64::min),
                    max_pct: pts.iter().copied().fold(f64::NEG_INFINITY, f64::max),
                    last_pct: *pts.last().unwrap(),
                },
            );
        }
        out
    }

    fn uart_metrics(&self, from: u64, to: u64) -> BTreeMap<String, UartMetrics> {
        let mut out: BTreeMap<String, UartMetrics> = BTreeMap::new();
        for (t, port, text, _partial) in &self.uart {
            if *t < from || *t > to {
                continue;
            }
            let m = out.entry(port.clone()).or_default();
            m.lines += 1;
            m.bytes += text.chars().count() as u64;
            m.text.push_str(text);
        }
        out
    }
}

const DATA_SCHEMA: &str = "zs.wave/1";

/// `--data`：把测量指标写成 JSON（给外部工具/CI 用；轨迹本身仍是 trace JSONL）。
fn metrics_json(
    tr: &Trace,
    from: u64,
    to: u64,
    title: &str,
    pins: &BTreeMap<String, PinMetrics>,
    pwm: &BTreeMap<String, PwmMetrics>,
    uart: &BTreeMap<String, UartMetrics>,
) -> String {
    let mut s = String::new();
    s.push_str(&format!(
        "{{\"schema\":\"{DATA_SCHEMA}\",\"source\":\"{}\",\"window_us\":{{\"from\":{from},\"to\":{to}}},\"events\":{},\n",
        json_escape(title),
        tr.events
    ));
    s.push_str("\"pins\":[");
    for (i, (name, m)) in pins.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        s.push_str(&format!(
            "{{\"name\":\"{}\",\"edges\":{},\"high_us\":{},\"duty_pct\":{:.2},\"rising_period_us\":{}}}",
            json_escape(name),
            m.edges,
            m.high_us,
            m.duty_pct,
            m.rising_period_us
                .map(|v| format!("{v:.2}"))
                .unwrap_or_else(|| "null".to_string())
        ));
    }
    s.push_str("],\n\"pwm\":[");
    for (i, (name, m)) in pwm.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        s.push_str(&format!(
            "{{\"name\":\"{}\",\"samples\":{},\"min_pct\":{:.2},\"max_pct\":{:.2},\"last_pct\":{:.2}}}",
            json_escape(name),
            m.samples,
            m.min_pct,
            m.max_pct,
            m.last_pct
        ));
    }
    s.push_str("],\n\"uart\":[");
    for (i, (port, m)) in uart.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        s.push_str(&format!(
            "{{\"port\":\"{}\",\"lines\":{},\"bytes\":{},\"text\":\"{}\"}}",
            json_escape(port),
            m.lines,
            m.bytes,
            json_escape(&m.text)
        ));
    }
    s.push_str("]}");
    s
}

// ── 预期核对（`--expect`）───────────────────────────────────────────
#[derive(Default)]
struct CheckTally {
    total: u64,
    failed: u64,
}

impl CheckTally {
    fn check_bool(&mut self, ok: bool, what: &str, actual: &str) {
        self.total += 1;
        if ok {
            println!("  ✓ {what}（实际 {actual}）");
        } else {
            self.failed += 1;
            println!("  ✗ {what}（实际 {actual}）");
        }
    }
}

fn check_range(
    tally: &mut CheckTally,
    what: &str,
    actual: f64,
    range: Option<&crate::yaml::Yaml>,
    unit: &str,
) {
    let Some(r) = range else { return };
    let lo = r.path("min").and_then(|v| v.as_f64()).unwrap_or(f64::NEG_INFINITY);
    let hi = r.path("max").and_then(|v| v.as_f64()).unwrap_or(f64::INFINITY);
    let ok = actual >= lo && actual <= hi;
    tally.check_bool(
        ok,
        &format!("{what} ∈ [{lo}, {hi}]"),
        &format!("{actual:.2}{unit}"),
    );
}

/// 读 `--expect` 文件并核对；返回 (总数, 失败数)。
fn run_expectations(
    path: &str,
    from: u64,
    to: u64,
    pins: &BTreeMap<String, PinMetrics>,
    pwm: &BTreeMap<String, PwmMetrics>,
    uart: &BTreeMap<String, UartMetrics>,
) -> std::result::Result<CheckTally, String> {
    let src = std::fs::read_to_string(path).map_err(|e| format!("读不到期望文件 {path}: {e}"))?;
    let doc = crate::yaml::parse(&src).map_err(|e| format!("{path}：{e}"))?;
    let mut t = CheckTally::default();

    if let Some(items) = doc.path("pin").and_then(|v| v.as_seq()) {
        for item in items {
            let Some(name) = item.path("name").and_then(|v| v.as_str()) else {
                return Err(format!("{path}：pin 项缺少 name"));
            };
            let Some(m) = pins.get(name) else {
                t.total += 1;
                t.failed += 1;
                println!("  ✗ 引脚 {name}：trace 里没有这个信号");
                continue;
            };
            println!("引脚 {name}：");
            check_range(&mut t, "边沿数", m.edges as f64, item.path("edges"), "");
            check_range(&mut t, "占空比", m.duty_pct, item.path("duty_pct"), "%");
            if let Some(r) = item.path("rising_period_us") {
                match m.rising_period_us {
                    Some(p) => check_range(&mut t, "上升沿平均周期", p, Some(r), "µs"),
                    None => {
                        t.total += 1;
                        t.failed += 1;
                        println!("  ✗ 上升沿平均周期：不足两个上升沿，无法测量");
                    }
                }
            }
        }
    }
    if let Some(items) = doc.path("pwm").and_then(|v| v.as_seq()) {
        for item in items {
            let Some(name) = item.path("name").and_then(|v| v.as_str()) else {
                return Err(format!("{path}：pwm 项缺少 name"));
            };
            let Some(m) = pwm.get(name) else {
                t.total += 1;
                t.failed += 1;
                println!("  ✗ PWM {name}：trace 里没有这个通道");
                continue;
            };
            println!("PWM {name}：");
            check_range(&mut t, "采样点数", m.samples as f64, item.path("samples"), "");
            check_range(&mut t, "最小占空比", m.min_pct, item.path("min_pct"), "%");
            check_range(&mut t, "最大占空比", m.max_pct, item.path("max_pct"), "%");
            check_range(&mut t, "末次占空比", m.last_pct, item.path("last_pct"), "%");
        }
    }
    if let Some(items) = doc.path("uart").and_then(|v| v.as_seq()) {
        for item in items {
            let Some(port) = item.path("port").and_then(|v| v.as_str()) else {
                return Err(format!("{path}：uart 项缺少 port"));
            };
            let Some(m) = uart.get(port) else {
                t.total += 1;
                t.failed += 1;
                println!("  ✗ UART {port}：trace 里没有这个端口");
                continue;
            };
            println!("UART {port}：");
            if let Some(r) = item.path("min_bytes") {
                let need = r.as_f64().unwrap_or(0.0);
                t.check_bool(
                    m.bytes as f64 >= need,
                    &format!("字节数 ≥ {need}"),
                    &format!("{} B", m.bytes),
                );
            }
            if let Some(r) = item.path("lines") {
                let lo = r.path("min").and_then(|v| v.as_f64()).unwrap_or(f64::NEG_INFINITY);
                let hi = r.path("max").and_then(|v| v.as_f64()).unwrap_or(f64::INFINITY);
                t.check_bool(
                    m.lines as f64 >= lo && m.lines as f64 <= hi,
                    &format!("行数 ∈ [{lo}, {hi}]"),
                    &format!("{} 行", m.lines),
                );
            }
            let mut patterns: Vec<String> = Vec::new();
            match item.path("text_contains") {
                Some(crate::yaml::Yaml::Str(sv)) => patterns.push(sv.clone()),
                Some(crate::yaml::Yaml::Seq(seq)) => {
                    for v in seq {
                        if let Some(x) = v.as_str() {
                            patterns.push(x.to_string());
                        }
                    }
                }
                _ => {}
            }
            for pat in patterns {
                t.check_bool(
                    m.text.contains(&pat),
                    &format!("文本包含 {pat:?}"),
                    &m.text.replace('\r', "\\r").replace('\n', "\\n"),
                );
            }
        }
    }
    if t.total == 0 {
        return Err(format!("{path}：没有任何可核对的条目（pin/pwm/uart 段全空）"));
    }
    let _ = (from, to);
    Ok(t)
}

// ── 命令入口 ────────────────────────────────────────────────────────
pub fn cmd_wave(args: &[String]) -> std::process::ExitCode {
    use std::process::ExitCode;
    const USAGE: &str = "用法：zs wave <trace.jsonl>… [--html <文件>] [--vcd <文件>] [--data <文件>] [--expect <文件>] \
[--gif <文件>] [--svg <文件>] [--assets <ECharts 目录>] [--titles \"A|B|C\"] \
[--from <0ms>] [--to <5ms>] [--title <标题>] [--width N] [--height N]";
    let mut paths: Vec<String> = Vec::new();
    let mut gif_out: Option<String> = None;
    let mut svg_out: Option<String> = None;
    let mut html_out: Option<String> = None;
    let mut vcd_out: Option<String> = None;
    let mut data_out: Option<String> = None;
    let mut expect_path: Option<String> = None;
    let mut assets: String = std::env::var("ZS_WAVE_ASSETS").unwrap_or_else(|_| "assets/viz".to_string());
    let mut from: Option<u64> = None;
    let mut to: Option<u64> = None;
    let mut title: Option<String> = None;
    let mut titles: Option<String> = None;
    let mut width: f32 = 1400.0;
    let mut height: f32 = 760.0;
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        let mut take = |what: &str| -> Option<String> {
            i += 1;
            args.get(i).cloned().or_else(|| {
                eprintln!("error: {what} 需要一个值");
                None
            })
        };
        match a {
            "--gif" => match take("--gif") {
                Some(v) => gif_out = Some(v),
                None => return ExitCode::from(2),
            },
            "--svg" => match take("--svg") {
                Some(v) => svg_out = Some(v),
                None => return ExitCode::from(2),
            },
            "--html" => match take("--html") {
                Some(v) => html_out = Some(v),
                None => return ExitCode::from(2),
            },
            "--vcd" => match take("--vcd") {
                Some(v) => vcd_out = Some(v),
                None => return ExitCode::from(2),
            },
            "--data" => match take("--data") {
                Some(v) => data_out = Some(v),
                None => return ExitCode::from(2),
            },
            "--expect" => match take("--expect") {
                Some(v) => expect_path = Some(v),
                None => return ExitCode::from(2),
            },
            "--assets" => match take("--assets") {
                Some(v) => assets = v,
                None => return ExitCode::from(2),
            },
            "--from" => match take("--from").and_then(|v| parse_time(&v)) {
                Some(v) => from = Some(v),
                None => return ExitCode::from(2),
            },
            "--to" => match take("--to").and_then(|v| parse_time(&v)) {
                Some(v) => to = Some(v),
                None => return ExitCode::from(2),
            },
            "--title" => match take("--title") {
                Some(v) => title = Some(v),
                None => return ExitCode::from(2),
            },
            "--titles" => match take("--titles") {
                Some(v) => titles = Some(v),
                None => return ExitCode::from(2),
            },
            "--width" => match take("--width").and_then(|v| v.parse().ok()) {
                Some(v) => width = v,
                None => return ExitCode::from(2),
            },
            "--height" => match take("--height").and_then(|v| v.parse().ok()) {
                Some(v) => height = v,
                None => return ExitCode::from(2),
            },
            _ if a.starts_with("--") => {
                eprintln!("error: 未知选项：{a}\n{USAGE}");
                return ExitCode::from(2);
            }
            _ => paths.push(a.to_string()),
        }
        i += 1;
    }
    if paths.is_empty() {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    }
    let mut traces: Vec<(String, Trace)> = Vec::new();
    for path in &paths {
        let text = match std::fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) => {
                eprintln!("error: 读不到 trace {path}: {e}");
                return ExitCode::from(1);
            }
        };
        traces.push((path.clone(), parse_trace(&text)));
    }
    if traces.len() > 1 && (svg_out.is_some() || gif_out.is_some() || vcd_out.is_some()) {
        eprintln!("error: 多路 trace 只支持 --html（SVG/GIF/VCD 请一幅一幅生成）");
        return ExitCode::from(2);
    }
    let tr = traces[0].1.clone();
    let span_end = tr.total_us.max(1);
    let from = from.unwrap_or(0).min(span_end);
    let to = to.unwrap_or(span_end).max(from + 1);
    let title = title.unwrap_or_else(|| {
        if traces.len() == 1 {
            std::path::Path::new(&traces[0].0)
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| traces[0].0.clone())
        } else {
            traces
                .iter()
                .map(|(p, _)| {
                    std::path::Path::new(p)
                        .file_stem()
                        .map(|s| s.to_string_lossy().to_string())
                        .unwrap_or_else(|| p.clone())
                })
                .collect::<Vec<_>>()
                .join(" · ")
        }
    });
    if svg_out.is_none()
        && gif_out.is_none()
        && html_out.is_none()
        && vcd_out.is_none()
        && data_out.is_none()
        && expect_path.is_none()
    {
        eprintln!("error: 至少给一个输出（--html / --vcd / --data / --expect / --svg / --gif）\n{USAGE}");
        return ExitCode::from(2);
    }
    let pins_m = tr.pin_metrics(from, to);
    let pwm_m = tr.pwm_metrics(from, to);
    let uart_m = tr.uart_metrics(from, to);
    if let Some(p) = &data_out {
        let json = metrics_json(&tr, from, to, &title, &pins_m, &pwm_m, &uart_m);
        if let Err(e) = std::fs::write(p, json) {
            eprintln!("error: 写数据文件失败 {p}: {e}");
            return ExitCode::from(1);
        }
        println!("已写出数据：{p}（zs.wave/1：引脚边沿/占空比/周期、PWM、UART 指标）");
    }
    let mut expect_failed = 0u64;
    if let Some(p) = &expect_path {
        match run_expectations(p, from, to, &pins_m, &pwm_m, &uart_m) {
            Ok(t) => {
                println!(
                    "预期核对：{} 项，{} 项失败（{}）",
                    t.total,
                    t.failed,
                    if t.failed == 0 { "全部通过" } else { "未通过" }
                );
                expect_failed = t.failed;
            }
            Err(e) => {
                eprintln!("error: {e}");
                return ExitCode::from(2);
            }
        }
    }

    if let Some(p) = &html_out {
        // 资产路径：URL/绝对路径原样用；相对路径按**当前目录**解析成 file:// 绝对 URL，
        // 这样 HTML 放在任意目录（含 target/ 下）都能加载到本地 vendor 的 ECharts。
        let assets_ref = if assets.starts_with("http://")
            || assets.starts_with("https://")
            || assets.starts_with("file://")
        {
            assets.trim_end_matches('/').to_string()
        } else {
            let dir = std::path::Path::new(assets.trim_end_matches('/'));
            match std::fs::canonicalize(dir) {
                Ok(abs) => format!("file://{}", abs.display()),
                Err(_) => dir.display().to_string(),
            }
        };
        let sections: Vec<Section<'_>> = traces
            .iter()
            .map(|(p, t)| {
                let have_own_title = traces.len() == 1;
                let sec_title: &str = if have_own_title {
                    &title
                } else {
                    // 多路：优先 `--titles "A|B|C"`（按参数顺序），否则用文件名（去掉 .jsonl）
                    let idx = traces
                        .iter()
                        .position(|(q, _)| std::ptr::eq(q, p))
                        .unwrap_or(0);
                    let picked = titles
                        .as_ref()
                        .and_then(|ts| ts.split('|').map(str::to_string).collect::<Vec<_>>().into_iter().nth(idx))
                        .unwrap_or_else(|| {
                            std::path::Path::new(p)
                                .file_stem()
                                .map(|s| s.to_string_lossy().to_string())
                                .unwrap_or_else(|| p.clone())
                        });
                    Box::leak(picked.into_boxed_str())
                };
                let (f, t_to) = if traces.len() == 1 {
                    (from, to)
                } else {
                    (0, nice_ceil(t.last_event_us()))
                };
                Section {
                    title: sec_title,
                    tr: t,
                    from: f,
                    to: t_to,
                }
            })
            .collect();
        let html = html_report(&sections, &title, &assets_ref);
        if let Err(e) = std::fs::write(p, html) {
            eprintln!("error: 写 HTML 失败 {p}: {e}");
            return ExitCode::from(1);
        }
        println!("已写出 HTML：{p}（ECharts：{assets_ref}/echarts.min.js）");
        if !std::path::Path::new(&format!("{}/echarts.min.js", assets.trim_end_matches('/')))
            .exists()
            && !assets.starts_with("http")
        {
            eprintln!(
                "提示：{} 下没有 echarts.min.js；HTML 需要它才能渲染。可用 --assets 指定目录（本仓 assets/viz），\n \
                 或设 ZS_WAVE_ASSETS。也可以把事情交给 tools/viz/render_web.py。",
                assets
            );
        }
    }
    if let Some(p) = &vcd_out {
        let vcd = vcd_text(&tr, from, to, &title);
        if let Err(e) = std::fs::write(p, vcd) {
            eprintln!("error: 写 VCD 失败 {p}: {e}");
            return ExitCode::from(1);
        }
        println!("已写出 VCD：{p}（GTKWave / Surfer / sigrok 可打开）");
    }
    if let Some(p) = &svg_out {
        let mut c = SvgCanvasC::new(width, height, BG);
        draw(&mut c, width, height, &tr, &View { title: &title, from, to, ascii_only: false });
        let svg = c.finish();
        if let Err(e) = std::fs::write(p, svg) {
            eprintln!("error: 写 SVG 失败 {p}: {e}");
            return ExitCode::from(1);
        }
        println!("已写出 SVG：{p}");
    }
    if let Some(p) = &gif_out {
        let (w, h) = (width as u32, height as u32);
        let pal = palette();
        let mut c = RasterCanvas::new(w, h, pal.clone(), BG);
        draw(&mut c, width, height, &tr, &View { title: &title, from, to, ascii_only: true });
        let mut gif = GifWriter::new(w as u16, h as u16, pal);
        gif.add_frame(c.px, 200);
        if let Err(e) = std::fs::write(p, gif.finish()) {
            eprintln!("error: 写 GIF 失败 {p}: {e}");
            return ExitCode::from(1);
        }
        println!("已写出 GIF：{p}");
    }
    if expect_failed > 0 {
        return ExitCode::from(1);
    }
    ExitCode::SUCCESS
}
