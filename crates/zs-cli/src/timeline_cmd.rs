//! `zs timeline` —— **时间轴回拖**（无头）。
//!
//! 给定一次运行（用例或已有 trace），回答"**在时刻 T，世界是什么样**"，
//! 并且可以 `--from/--to/--step` 连续扫过去。
//!
//! ## 它恢复的是什么（诚实边界）
//!
//! **恢复的是"可观测状态"，不是 CPU 内部状态。**
//!
//! 依据是 trace 里的**事件重放**：把 `t_us ≤ T` 的事件按序应用，得到
//! 引脚电平、PWM 占空比、ADC 采样，以及镜像/停止信息。
//! 这正是"回拖"在调试时最常要的那几件事（"这一刻 PC13 是高还是低"）。
//!
//! **不恢复**：寄存器、RAM、外设内部计数器。要做到"从 T 继续跑"，需要
//! **CPU 快照**（`zsnap/1` 目前只覆盖电路求解器的动态状态，见
//! [`docs/22`](../../docs/22-轻量原理图标准（草案）.md)§3.6）。
//! 这条边界必须显式说明——否则"能回拖"会被误读成"能倒带重跑"。
//!
//! ## 为什么基于 trace 而不是重跑
//!
//! 重跑到 T 的代价是 O(指令数)：300ms 的zhul固件是 1000 万条指令，
//! 每拖一次就重跑一遍不现实。trace 重放是 O(事件数)（这份 trace 只有 13 条），
//! 毫秒级响应，且**不引入新的不确定性**。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str = "用法：zs timeline <用例路径|trace.jsonl> [--at <时长>] [--from <时长>] [--to <时长>] [--step <时长>] [--json]

按时间查询可观测状态（时间轴回拖）：引脚电平 / PWM 占空比 / ADC 采样 / 运行信息。
  --at <t>              查询单个时刻（如 150ms）
  --from/--to/--step    连续扫描（如 --from 0 --to 300ms --step 50ms）
  --json                JSON 输出（逐时刻一条）

恢复依据是 **trace 事件重放**：恢复的是可观测状态，不是 CPU 内部状态。
「从 T 继续跑」需要 CPU 快照，当前未实现（电路求解器已有 zsnap/1）。";

/// trace 里一条事件。
#[derive(Debug, Clone)]
struct Event {
    t_us: u64,
    kind: String,
    /// 解析后的字段（字符串/数值都存成字符串，渲染时按需转换）。
    fields: BTreeMap<String, String>,
}

/// 某个时刻的可观测状态。
#[derive(Debug, Clone, Default, PartialEq)]
struct World {
    /// `(端口字母, 引脚号)` → 电平（`high` / `low`）。
    pins: BTreeMap<(String, u8), String>,
    /// `(定时器, 通道)` → `(compare, period)`。
    pwm: BTreeMap<(String, u8), (u32, u32)>,
    /// ADC 通道 → 最近一次采样值。
    adc: BTreeMap<u8, u16>,
    /// 镜像入口（来自 `image_loaded`）。
    entry: Option<String>,
    /// 初始栈顶（来自 `mcu_reset`）。
    sp: Option<String>,
    /// 停止信息（来自 `run_stop`）。
    stop: Option<(String, u64, u64)>,
    /// 已经应用了多少条事件。
    applied: usize,
}

/// 解析 trace（JSONL）。坏行**报错**，不静默跳过。
fn parse_trace(text: &str, source: &str) -> Result<Vec<Event>, String> {
    let mut out = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let j = zs_net::json::parse(line)
            .map_err(|e| format!("{source} 第 {} 行不是合法 JSON：{e}", i + 1))?;
        let t_us = j
            .get("t_us")
            .and_then(|v| v.as_f64())
            .ok_or_else(|| format!("{source} 第 {} 行缺少 t_us", i + 1))?;
        let kind = j
            .get("kind")
            .and_then(|v| v.as_str())
            .ok_or_else(|| format!("{source} 第 {} 行缺少 kind", i + 1))?
            .to_string();
        let mut fields = BTreeMap::new();
        if let Some(obj) = j.as_obj() {
            for (k, v) in obj {
                let s = match v {
                    zs_net::json::Json::Str(s) => s.clone(),
                    zs_net::json::Json::Num(n) => zs_net::json::num_to_json(*n),
                    zs_net::json::Json::Bool(b) => b.to_string(),
                    _ => continue,
                };
                fields.insert(k.clone(), s);
            }
        }
        out.push(Event {
            t_us: t_us as u64,
            kind,
            fields,
        });
    }
    Ok(out)
}

/// 把一条事件应用进世界状态。
fn apply(world: &mut World, e: &Event) {
    world.applied += 1;
    match e.kind.as_str() {
        "gpio" => {
            let port = e.fields.get("port").cloned().unwrap_or_default();
            let pin = e
                .fields
                .get("pin")
                .and_then(|s| s.parse::<u8>().ok())
                .unwrap_or(0);
            let level = e.fields.get("level").cloned().unwrap_or_default();
            world.pins.insert((port, pin), level);
        }
        "pwm_duty" => {
            let timer = e.fields.get("timer").cloned().unwrap_or_default();
            let ch = e
                .fields
                .get("channel")
                .and_then(|s| s.parse::<u8>().ok())
                .unwrap_or(0);
            let compare = e
                .fields
                .get("compare")
                .and_then(|s| s.parse::<u32>().ok())
                .unwrap_or(0);
            let period = e
                .fields
                .get("period")
                .and_then(|s| s.parse::<u32>().ok())
                .unwrap_or(0);
            world.pwm.insert((timer, ch), (compare, period));
        }
        "adc_sample" => {
            let ch = e
                .fields
                .get("channel")
                .and_then(|s| s.parse::<u8>().ok())
                .unwrap_or(0);
            let v = e
                .fields
                .get("value")
                .and_then(|s| s.parse::<u16>().ok())
                .unwrap_or(0);
            world.adc.insert(ch, v);
        }
        "image_loaded" => world.entry = e.fields.get("entry").cloned(),
        "mcu_reset" => world.sp = e.fields.get("sp").cloned(),
        "run_stop" => {
            let reason = e.fields.get("reason").cloned().unwrap_or_default();
            let instr = e
                .fields
                .get("instructions")
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(0);
            let cycles = e
                .fields
                .get("cycles")
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(0);
            world.stop = Some((reason, instr, cycles));
        }
        _ => {}
    }
}

/// 重放到 `t_us`（含）为止。
fn world_at(events: &[Event], t_us: u64) -> World {
    let mut w = World::default();
    for e in events {
        if e.t_us > t_us {
            break;
        }
        apply(&mut w, e);
    }
    w
}

/// 时间轴长度（最后一条事件的时间）。
fn timeline_end(events: &[Event]) -> u64 {
    events.last().map(|e| e.t_us).unwrap_or(0)
}

fn render_world(case: &str, t: u64, events: &[Event], w: &World) -> String {
    let mut o = format!("时间轴：{case}\n");
    o.push_str(&format!(
        "  查询 t = {t} µs（已应用 {}/{} 条事件）\n",
        w.applied,
        events.len()
    ));
    if w.applied == 0 {
        o.push_str("  （这时还没有任何事件——固件尚未进入可观测阶段）\n");
    }
    if let (Some(entry), Some(sp)) = (&w.entry, &w.sp) {
        o.push_str(&format!("  镜像        entry={entry}  SP={sp}\n"));
    }
    if !w.pins.is_empty() {
        o.push_str("  引脚：\n");
        for ((port, pin), level) in &w.pins {
            o.push_str(&format!("    P{port}{pin}  {level}\n"));
        }
    }
    if !w.pwm.is_empty() {
        o.push_str("  PWM：\n");
        for ((timer, ch), (cmp, per)) in &w.pwm {
            let duty = if *per > 0 {
                *cmp as f64 / *per as f64 * 100.0
            } else {
                0.0
            };
            o.push_str(&format!(
                "    {timer} ch{ch}  compare={cmp} / period={per}（{duty:.1}%）\n"
            ));
        }
    }
    if !w.adc.is_empty() {
        o.push_str("  ADC：\n");
        for (ch, v) in &w.adc {
            o.push_str(&format!("    ch{ch} = {v}\n"));
        }
    }
    if let Some((reason, instr, cycles)) = &w.stop {
        o.push_str(&format!(
            "  运行        已停止：{reason}（{instr} 条指令 / {cycles} 周期）\n"
        ));
    }
    if let Some(next) = events.iter().find(|e| e.t_us > t) {
        o.push_str(&format!(
            "  下一条事件  t={} µs  {}（+{} µs）\n",
            next.t_us,
            next.kind,
            next.t_us - t
        ));
    } else {
        o.push_str("  （已是最后一条事件之后）\n");
    }
    o
}

fn world_json(case: &str, t: u64, events: &[Event], w: &World) -> String {
    let mut o = String::from("{\"case\":");
    o.push_str(&zs_net::json::str_to_json(case));
    o.push_str(&format!(
        ",\"t_us\":{t},\"applied\":{},\"total\":{},\"pins\":{{",
        w.applied,
        events.len()
    ));
    for (i, ((port, pin), level)) in w.pins.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        o.push_str(&format!(
            "\"P{port}{pin}\":{}",
            zs_net::json::str_to_json(level)
        ));
    }
    o.push_str("},\"pwm\":[");
    for (i, ((timer, ch), (cmp, per))) in w.pwm.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        o.push_str(&format!(
            "{{\"timer\":{},\"channel\":{ch},\"compare\":{cmp},\"period\":{per}}}",
            zs_net::json::str_to_json(timer)
        ));
    }
    o.push_str("],\"adc\":[");
    for (i, (ch, v)) in w.adc.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        o.push_str(&format!("{{\"channel\":{ch},\"value\":{v}}}"));
    }
    o.push_str("],\"stop\":");
    match &w.stop {
        Some((reason, instr, cycles)) => o.push_str(&format!(
            "{{\"reason\":{},\"instructions\":{instr},\"cycles\":{cycles}}}",
            zs_net::json::str_to_json(reason)
        )),
        None => o.push_str("null"),
    }
    o.push('}');
    o
}

pub fn cmd_timeline(args: &[String]) -> ExitCode {
    let mut path: Option<PathBuf> = None;
    let mut at: Option<u64> = None;
    let mut from: Option<u64> = None;
    let mut to: Option<u64> = None;
    let mut step: Option<u64> = None;
    let mut json = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--json" => json = true,
            "--at" => match args
                .get(i + 1)
                .and_then(|s| crate::case::parse_duration_us(s))
            {
                Some(v) => {
                    at = Some(v);
                    i += 1;
                }
                None => return usage("--at 需要时长，如 150ms"),
            },
            "--from" => match args
                .get(i + 1)
                .and_then(|s| crate::case::parse_duration_us(s))
            {
                Some(v) => {
                    from = Some(v);
                    i += 1;
                }
                None => return usage("--from 需要时长"),
            },
            "--to" => match args
                .get(i + 1)
                .and_then(|s| crate::case::parse_duration_us(s))
            {
                Some(v) => {
                    to = Some(v);
                    i += 1;
                }
                None => return usage("--to 需要时长"),
            },
            "--step" => match args
                .get(i + 1)
                .and_then(|s| crate::case::parse_duration_us(s))
            {
                Some(v) => {
                    step = Some(v);
                    i += 1;
                }
                None => return usage("--step 需要时长"),
            },
            other if other.starts_with('-') => {
                return usage(&format!("未知选项 `{other}`"));
            }
            other => path = Some(PathBuf::from(other)),
        }
        i += 1;
    }
    let Some(path) = path else {
        return usage("缺少用例路径或 trace 文件");
    };

    // 输入可以是 trace.jsonl，也可以是用例目录（现场跑一次取 trace）
    let (case_name, text) = match load_trace_text(&path) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::from(2);
        }
    };
    let events = match parse_trace(&text, &case_name) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::from(2);
        }
    };
    if events.is_empty() {
        eprintln!("error: {case_name} 的 trace 是空的，没有可回拖的时间轴");
        return ExitCode::from(2);
    }

    // 三种用法：--at 单点 / --from..--to..--step 扫描 / 都不给 = 时间轴总览
    let queries: Vec<u64> = match (at, from, to, step) {
        (Some(t), _, _, _) => vec![t],
        (None, Some(f), Some(t), Some(s)) if s > 0 && t >= f => {
            let mut v = Vec::new();
            let mut cur = f;
            while cur <= t {
                v.push(cur);
                cur += s;
            }
            v
        }
        (None, None, None, None) => {
            // 总览：只列有事件的时刻
            let mut v: Vec<u64> = events.iter().map(|e| e.t_us).collect();
            v.dedup();
            v
        }
        _ => {
            return usage("扫描模式需要同时给 --from / --to / --step（step > 0）");
        }
    };

    if json {
        for t in &queries {
            let w = world_at(&events, *t);
            println!("{}", world_json(&case_name, *t, &events, &w));
        }
    } else {
        for (k, t) in queries.iter().enumerate() {
            if k > 0 {
                println!();
            }
            let w = world_at(&events, *t);
            print!("{}", render_world(&case_name, *t, &events, &w));
        }
        println!();
        println!(
            "边界：恢复的是**可观测状态**（引脚/PWM/ADC/运行信息），不是 CPU 内部状态。\
             「从 T 继续跑」需要 CPU 快照（当前未实现）；电路求解器的快照见 zsnap/1。"
        );
        println!("时间轴长度：{} µs", timeline_end(&events));
    }
    ExitCode::SUCCESS
}

fn usage(msg: &str) -> ExitCode {
    eprintln!("error: {msg}\n{USAGE}");
    ExitCode::from(2)
}

/// 拿到 trace 文本：`.jsonl` 直接读；其余当作用例现场跑一次。
fn load_trace_text(path: &Path) -> Result<(String, String), String> {
    if path.extension().map(|e| e == "jsonl").unwrap_or(false) {
        let text = std::fs::read_to_string(path)
            .map_err(|e| format!("读取 {} 失败：{e}", path.display()))?;
        let name = path
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| path.display().to_string());
        return Ok((name, text));
    }
    // 用例：跑一次拿 trace
    let arg = path.to_string_lossy().to_string();
    let cases = crate::test_cmd::resolve_cases(std::slice::from_ref(&arg))?;
    if cases.len() != 1 {
        return Err(format!(
            "`zs timeline` 一次一条用例（给了 {} 条）",
            cases.len()
        ));
    }
    let outcome = crate::test_cmd::run_case(&cases[0], None)?;
    Ok((outcome.case_id().to_string(), outcome.trace().to_string()))
}
