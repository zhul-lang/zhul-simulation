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
    CircuitTrace { samples, path: String::new() }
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

