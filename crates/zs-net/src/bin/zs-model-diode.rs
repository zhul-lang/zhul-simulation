//! 参考元件包：**指数律二极管 / LED**（`zmodel/1`）。
//!
//! 它存在的意义是证明"元件是任意语言的可执行包"这条路能走通：
//! 引擎里只有分段线性的二极管内核；想要更真实的指数特性，
//! **不需要改引擎、不需要加依赖**，写一个包即可。
//!
//! 用法：引擎以 `--model <这个二进制>` 启动它，然后按协议读写 stdin/stdout。
//!
//! 模型（Shockley，带串联电阻的隐式形式这里简化为单参数）：
//!
//! ```text
//! i = Is · (exp(v / (n·Vt)) − 1)
//! ```
//!
//! 伴随模型（诺顿）：`gd = di/dv`、`ieq = i(v0) − gd·v0`，于是 `i ≈ gd·v + ieq`。
//! 指数容易溢出，所以对 `v/(n·Vt)` 做上限截断（物理上等价于"导通后由外部限流"）。

use std::io::{self, BufRead, Write};

const PROTOCOL: &str = "zmodel/1";

struct Inst {
    id: String,
    is_a: f64,
    n: f64,
    vt_v: f64,
    rated_a: f64,
    gamma: f64,
    is_led: bool,
}

fn main() {
    let stdin = io::stdin();
    let mut out = io::stdout();
    let mut instances: Vec<Inst> = Vec::new();

    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        // 手写极简解析：这个包只有固定几种请求，字段名固定，
        // 用一个完整的 JSON 库反而是额外依赖（参考包要尽量小）。
        let reply = if line.contains("\"op\":\"hello\"") {
            format!("{{\"ok\":true,\"protocol\":\"{PROTOCOL}\",\"requires\":\"zs-net/1\"}}")
        } else if line.contains("\"op\":\"init\"") {
            instances = parse_init(line);
            "{\"ok\":true}".to_string()
        } else if line.contains("\"op\":\"eval\"") {
            let items = parse_items(line);
            let mut s = String::from("{\"ok\":true,\"items\":[");
            for (k, (id, v)) in items.iter().enumerate() {
                let Some(inst) = instances.iter().find(|i| &i.id == id) else {
                    let _ = writeln!(
                        out,
                        "{{\"ok\":false,\"error\":\"未知实例 {}\"}}",
                        id.replace('"', "'")
                    );
                    let _ = out.flush();
                    return;
                };
                let (gd, ieq, i, brightness) = companion(inst, *v);
                if k > 0 {
                    s.push(',');
                }
                s.push_str(&format!(
                    "{{\"id\":\"{}\",\"i\":{},\"gd\":{},\"ieq\":{},\"brightness\":{}}}",
                    inst.id,
                    num(i),
                    num(gd),
                    num(ieq),
                    num(brightness)
                ));
            }
            s.push_str("]}");
            s
        } else if line.contains("\"op\":\"snapshot\"") {
            // 本模型的电流是端电压的纯函数，没有内部状态 → 空快照
            "{\"ok\":true,\"blob\":{\"stateful\":false}}".to_string()
        } else if line.contains("\"op\":\"restore\"") {
            "{\"ok\":true}".to_string()
        } else if line.contains("\"op\":\"bye\"") {
            break;
        } else {
            "{\"ok\":false,\"error\":\"不认识的 op\"}".to_string()
        };
        let _ = writeln!(out, "{reply}");
        let _ = out.flush();
    }
}

/// 返回 `(gd, ieq, i, brightness)`。
fn companion(x: &Inst, v: f64) -> (f64, f64, f64, f64) {
    let vt = x.n * x.vt_v;
    // 指数参数截断：超过 40 时 exp 已经 2e17，物理上早就进入"由外部限流"的区间
    let e = (v / vt).clamp(-40.0, 40.0);
    let ex = e.exp();
    let i0 = x.is_a * (ex - 1.0);
    let gd = x.is_a / vt * ex;
    let ieq = i0 - gd * v;
    // 亮度：与引擎内置 LED 同一口径 `(i/rated)^gamma`，截断到 0..1
    let brightness = if x.is_led {
        if i0 > 0.0 {
            (i0 / x.rated_a).clamp(0.0, 1.0).powf(x.gamma)
        } else {
            0.0
        }
    } else {
        0.0
    };
    (gd, ieq, i0, brightness)
}

fn num(v: f64) -> String {
    if !v.is_finite() {
        return "null".into();
    }
    let v = if v == 0.0 { 0.0 } else { v };
    format!("{v}")
}

fn parse_init(line: &str) -> Vec<Inst> {
    let mut out = Vec::new();
    for seg in line.split("\"id\":\"").skip(1) {
        let Some(end) = seg.find('"') else { continue };
        let id = seg[..end].to_string();
        // 该实例的 params 段
        let rest = &seg[end..];
        let getp = |key: &str, def: f64| -> f64 {
            rest.split(&format!("\"{key}\":"))
                .nth(1)
                .and_then(|s| {
                    let end = s.find([',', '}']).unwrap_or(s.len());
                    s[..end].trim().parse::<f64>().ok()
                })
                .unwrap_or(def)
        };
        out.push(Inst {
            id,
            is_a: getp("is_a", 1e-12),
            n: getp("emission_n", 1.8),
            vt_v: getp("thermal_v", 0.025852),
            rated_a: getp("rated_current_a", 0.02),
            gamma: getp("brightness_gamma", 0.7),
            is_led: getp("is_led", 0.0) > 0.5,
        });
    }
    out
}

fn parse_items(line: &str) -> Vec<(String, f64)> {
    let mut out = Vec::new();
    for seg in line.split("\"id\":\"").skip(1) {
        let Some(end) = seg.find('"') else { continue };
        let id = seg[..end].to_string();
        let v = seg[end..]
            .split("\"v\":")
            .nth(1)
            .and_then(|s| {
                let end = s.find([',', '}']).unwrap_or(s.len());
                s[..end].trim().parse::<f64>().ok()
            })
            .unwrap_or(0.0);
        out.push((id, v));
    }
    out
}
