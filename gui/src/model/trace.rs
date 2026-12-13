//! 电路求解快照（`zs test --circuit-trace` JSONL）。

use std::collections::BTreeMap;

/// 解耦的元器件可视化表面协议（对应 docs/07 设备能力抽象层）。
/// 第三方元器件包只需在仿真轨迹 `surfaces.<elem_id>` 中按能力类型输出状态，GUI 自动渲染。
#[derive(Debug, Clone)]
#[allow(dead_code)]
pub enum SurfaceState {
    /// `display.framebuffer`：单色/彩色像素帧缓冲（OLED / LCD / 点阵屏）。
    Framebuffer {
        width: u32,
        height: u32,
        power_on: bool,
        text: Option<String>,
        rows: Vec<String>,
    },
    /// `display.segments`：7 段数码管（bit0..bit6 = a..g，dp = 小数点）。
    Segments { mask: u8, dp: bool },
    /// `instrument.scope`：虚拟示波器表面（每条通道为归一化 [-1, 1] 采样点）。
    Scope { channels: Vec<Vec<f32>> },
    /// `audio.output` / `audio.input`：扬声器/麦克风实时电平与频率。
    Audio { active: bool, freq_hz: f32, level: f32 },
    /// 协议终端/总线分析仪动态滚动表面（UART / RS-485 / CAN / I²C / SPI）。
    Terminal { title: String, lines: Vec<String> },
}

// ── 电路求解快照（`zs test --circuit-trace` JSONL）──────────────────
#[derive(Debug, Clone, Default)]
pub struct Sample {
    pub t_us: u64,
    pub pins: BTreeMap<String, (f64, String)>,
    pub elems: BTreeMap<String, (f64, f64, Option<f64>)>,
    pub nodes: BTreeMap<String, f64>,
    /// 元器件动态表面状态（元件 id → SurfaceState），与核心求解器解耦。
    pub surfaces: BTreeMap<String, SurfaceState>,
}

#[derive(Debug, Clone, Default)]
pub struct CircuitTrace {
    pub samples: Vec<Sample>,
    pub path: String,
    /// 数字网的真实电平跳变（网名 → [(t_ns, 高?)]，按时间升序）：来自固件仿真的
    /// `i2c_line`（SCL/SDA 位级时序）与 `gpio` 事件，波形面板据此画逻辑波形，不受采样步长限制。
    pub digital: BTreeMap<String, Vec<(u64, bool)>>,
    /// 模拟网的事件级电压时间线（网名 → [(t_ns, 电压)]，阶梯保持）：每次引脚驱动变化即重新求解，
    /// 不受仿真步长混叠（例如 200 ms 流水灯用 1 s 步长采样会假装成 4 s 周期的三角波）。
    pub analog: BTreeMap<String, Vec<(u64, f64)>>,
    /// 仿真窗口结束时刻（ns）。
    pub end_ns: u64,
}

/// 从 `zs` 的运行事件流（run.trace.jsonl）提取数字网的电平跳变。
///
/// * `pin_net`：MCU 引脚名（如 `PB6`）→ 所接网名；
/// * `i2c_line`：I2C1 = PB6(SCL)/PB7(SDA)，I2C2 = PB10(SCL)/PB11(SDA)（STM32F103 默认映射），
///   空闲由上拉维持高电平，故 t=0 补一个高电平起点；
/// * `gpio`：推挽输出跳变（µs 精度）。
pub fn digital_edges_from_run_trace(
    text: &str,
    pin_net: &BTreeMap<String, String>,
) -> BTreeMap<String, Vec<(u64, bool)>> {
    let mut out: BTreeMap<String, Vec<(u64, bool)>> = BTreeMap::new();
    for line in text.lines() {
        if !line.contains("\"i2c_line\"")
            && !line.contains("\"gpio\"")
            && !line.contains("\"gpio_mode\"")
            && !line.contains("\"pin\"")
        {
            continue;
        }
        let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else { continue };
        let high = v.get("level").and_then(|x| x.as_str()) == Some("high");
        let (pin, t_ns, idle_high) = match v.get("kind").and_then(|x| x.as_str()) {
            Some("i2c_line") => {
                let port = v.get("port").and_then(|x| x.as_u64()).unwrap_or(1);
                let scl = v.get("line").and_then(|x| x.as_str()) == Some("scl");
                let pin = match (port, scl) {
                    (2, true) => "PB10",
                    (2, false) => "PB11",
                    (_, true) => "PB6",
                    (_, false) => "PB7",
                };
                let t_ns = v
                    .get("t_ns")
                    .and_then(|x| x.as_u64())
                    .unwrap_or_else(|| v.get("t_us").and_then(|x| x.as_u64()).unwrap_or(0) * 1000);
                (pin.to_string(), t_ns, true)
            }
            Some("gpio") => {
                let port = v.get("port").and_then(|x| x.as_str()).unwrap_or("");
                let pin = match (port, v.get("pin").and_then(|x| x.as_u64())) {
                    (p, Some(n)) if !p.is_empty() => format!("P{p}{n}"),
                    _ => match v.get("pin").and_then(|x| x.as_str()) {
                        Some(s) if !s.is_empty() => s.to_string(),
                        _ => continue,
                    },
                };
                let t_ns = v.get("t_us").and_then(|x| x.as_u64()).unwrap_or(0) * 1000;
                (pin, t_ns, false)
            }
            Some("pin") => {
                let port = v.get("port").and_then(|x| x.as_u64()).unwrap_or(0);
                let Some(n) = v.get("pin").and_then(|x| x.as_u64()) else { continue };
                let gpio_name = format!("GPIO{n}");
                let p_name = format!("P{port}.{n}");
                let pin = if pin_net.contains_key(&gpio_name) { gpio_name } else { p_name };
                let t_ns = v.get("t_us").and_then(|x| x.as_u64()).unwrap_or(0) * 1000;
                (pin, t_ns, false)
            }
            // 配置成输出的瞬间开始驱动 ODR 电平（切回输入不再是确定的数字电平，忽略）
            Some("gpio_mode") if v.get("mode").and_then(|x| x.as_str()) != Some("input") => {
                let port = v.get("port").and_then(|x| x.as_str()).unwrap_or("");
                let Some(n) = v.get("pin").and_then(|x| x.as_u64()) else { continue };
                let t_ns = v.get("t_us").and_then(|x| x.as_u64()).unwrap_or(0) * 1000;
                (format!("P{port}{n}"), t_ns, false)
            }
            _ => continue,
        };
        let Some(net) = pin_net.get(&pin) else { continue };
        let edges = out.entry(net.clone()).or_insert_with(|| if idle_high { vec![(0, true)] } else { Vec::new() });
        edges.push((t_ns, high));
    }
    for edges in out.values_mut() {
        edges.sort_by_key(|e| e.0);
        edges.dedup_by(|b, a| a.1 == b.1);
    }
    out
}

/// 数字波形在 `t_ns` 时刻的电平（第一个跳变之前按低电平）。
pub fn level_at(edges: &[(u64, bool)], t_ns: u64) -> bool {
    let i = edges.partition_point(|e| e.0 <= t_ns);
    if i == 0 { false } else { edges[i - 1].1 }
}

/// 解析 `zs test --circuit-trace` 的 JSONL（每行一次求解快照）。
pub fn parse_circuit_trace(text: &str) -> CircuitTrace {
    let mut samples = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if !line.starts_with('{') {
            continue;
        }
        let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        let mut s = Sample {
            t_us: v.get("t_us").and_then(|x| x.as_u64()).unwrap_or(0),
            ..Default::default()
        };
        if let Some(pins) = v.get("pins").and_then(|x| x.as_array()) {
            for p in pins {
                let Some(id) = p.get("id").and_then(|x| x.as_str()) else { continue };
                let volt = p.get("voltage_v").and_then(|x| x.as_f64()).unwrap_or(0.0);
                let level = p.get("level").and_then(|x| x.as_str()).unwrap_or("unknown").to_string();
                s.pins.insert(id.to_string(), (volt, level));
            }
        }
        if let Some(elems) = v.get("elements").and_then(|x| x.as_array()) {
            for e in elems {
                let Some(id) = e.get("id").and_then(|x| x.as_str()) else { continue };
                let volt = e.get("voltage_v").and_then(|x| x.as_f64()).unwrap_or(0.0);
                let cur = e.get("current_a").and_then(|x| x.as_f64()).unwrap_or(0.0);
                let bright = e.get("brightness").and_then(|x| x.as_f64());
                s.elems.insert(id.to_string(), (volt, cur, bright));
            }
        }
        if let Some(nodes) = v.get("nodes").and_then(|x| x.as_object()) {
            for (k, val) in nodes {
                if let Some(f) = val.as_f64() {
                    s.nodes.insert(k.clone(), f);
                }
            }
        }
        if let Some(surfaces) = v.get("surfaces").and_then(|x| x.as_object()) {
            for (id, sv) in surfaces {
                let kind = sv.get("kind").and_then(|x| x.as_str()).unwrap_or("");
                let parsed = match kind {
                    "display.framebuffer" => Some(SurfaceState::Framebuffer {
                        width: sv.get("width").and_then(|x| x.as_u64()).unwrap_or(128) as u32,
                        height: sv.get("height").and_then(|x| x.as_u64()).unwrap_or(64) as u32,
                        power_on: sv.get("power_on").and_then(|x| x.as_bool()).unwrap_or(true),
                        text: sv.get("text").and_then(|x| x.as_str()).map(str::to_string),
                        rows: sv
                            .get("rows")
                            .and_then(|x| x.as_array())
                            .map(|a| a.iter().filter_map(|r| r.as_str().map(str::to_string)).collect())
                            .unwrap_or_default(),
                    }),
                    "display.segments" => Some(SurfaceState::Segments {
                        mask: sv.get("mask").and_then(|x| x.as_u64()).unwrap_or(0) as u8,
                        dp: sv.get("dp").and_then(|x| x.as_bool()).unwrap_or(false),
                    }),
                    "instrument.scope" => Some(SurfaceState::Scope {
                        channels: sv
                            .get("channels")
                            .and_then(|x| x.as_array())
                            .map(|chs| {
                                chs.iter()
                                    .map(|ch| {
                                        ch.as_array()
                                            .map(|a| a.iter().filter_map(|v| v.as_f64().map(|f| f as f32)).collect())
                                            .unwrap_or_default()
                                    })
                                    .collect()
                            })
                            .unwrap_or_default(),
                    }),
                    "audio.output" | "audio.input" => Some(SurfaceState::Audio {
                        active: sv.get("active").and_then(|x| x.as_bool()).unwrap_or(false),
                        freq_hz: sv.get("freq_hz").and_then(|x| x.as_f64()).unwrap_or(440.0) as f32,
                        level: sv.get("level").and_then(|x| x.as_f64()).unwrap_or(0.0) as f32,
                    }),
                    _ => None,
                };
                if let Some(st) = parsed {
                    s.surfaces.insert(id.clone(), st);
                }
            }
        }
        samples.push(s);
    }
    CircuitTrace { samples, path: String::new(), ..Default::default() }
}

impl CircuitTrace {
    pub fn load(path: &std::path::Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("读不到 {}: {e}", path.display()))?;
        let mut t = parse_circuit_trace(&text);
        t.path = path.display().to_string();
        Ok(t)
    }
    /// 取 `t_us` 时刻前最近的一条样本下标。
    pub fn index_for_t(&self, t_us: u64) -> usize {
        if self.samples.is_empty() {
            return 0;
        }
        let mut idx = 0;
        for (i, s) in self.samples.iter().enumerate() {
            if s.t_us <= t_us {
                idx = i;
            }
        }
        idx
    }
}

#[cfg(test)]
mod digital_tests {
    use super::*;

    #[test]
    fn i2c_lines_map_to_nets_and_start_idle_high() {
        let text = r#"{"t_us":0,"kind":"mcu_reset"}
{"t_us":163,"t_ns":163100,"kind":"i2c_line","port":1,"line":"sda","level":"low"}
{"t_us":164,"t_ns":163900,"kind":"i2c_line","port":1,"line":"scl","level":"low"}
{"t_us":165,"t_ns":165200,"kind":"i2c_line","port":1,"line":"scl","level":"high"}
{"t_us":200,"kind":"gpio","port":"C","pin":13,"level":"high"}"#;
        let mut pin_net = BTreeMap::new();
        pin_net.insert("PB6".to_string(), "I2C_SCL".to_string());
        pin_net.insert("PB7".to_string(), "I2C_SDA".to_string());
        pin_net.insert("PC13".to_string(), "LED".to_string());
        let d = digital_edges_from_run_trace(text, &pin_net);
        assert_eq!(d["I2C_SDA"], vec![(0, true), (163_100, false)]);
        assert_eq!(d["I2C_SCL"], vec![(0, true), (163_900, false), (165_200, true)]);
        assert_eq!(d["LED"], vec![(200_000, true)]);
        assert!(level_at(&d["I2C_SCL"], 100));
        assert!(!level_at(&d["I2C_SCL"], 164_000));
        assert!(level_at(&d["I2C_SCL"], 1_000_000));
    }
}

