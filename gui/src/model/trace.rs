//! 电路求解快照（`zs test --circuit-trace` JSONL）。

use std::collections::BTreeMap;
// ── 电路求解快照（`zs test --circuit-trace` JSONL）──────────────────
#[derive(Debug, Clone, Default)]
pub struct Sample {
    pub t_us: u64,
    pub pins: BTreeMap<String, (f64, String)>,
    pub elems: BTreeMap<String, (f64, f64, Option<f64>)>,
    pub nodes: BTreeMap<String, f64>,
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

