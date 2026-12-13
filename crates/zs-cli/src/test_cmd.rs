//! `zs test` / `zs report`：执行 E2E 用例并给出结论。
//!
//! 设计依据：[`docs/13-CLI与GUI客户端契约.md`](../../../docs/13-CLI与GUI客户端契约.md)
//! （客户端层负责"工程清单解析、运行、trace、报告"）、
//! [`docs/19-固件E2E测试分类.md`](../../../docs/19-固件E2E测试分类.md)。
//!
//! 退出码与 `docs/13§4` 一致：`0` 全部通过、`1` 断言失败、`2` 用法或配置错误、
//! `3` 挂死保护（撞上指令预算，对应 `E-Y3603`）。

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use zs_core::image::{self, LoadOptions};
use zs_core::memory;
use zs_core::run::{run_image_snap, RunConfig};

use crate::case::{self, Case, Status, Verdict};
use crate::cosim_cmd::CircuitEnv;

/// 一条用例的执行结果（含实际 trace 文本，供 `--trace-dir` 落盘）。
pub(crate) struct Outcome {
    pub(crate) case: Case,
    verdict: Verdict,
    trace_text: String,
    /// 真正跑出来的报告（装载被拒时为 `None`）。可视化要用它取 trace。
    pub(crate) report: Option<zs_core::run::RunReport>,
    /// 电路求解次数（联合仿真时才有意义）。
    pub(crate) circuit_solves: Option<u64>,
    /// 末态机器快照。
    ///
    /// 保留在结果里是**为取证**：`zs run --snapshot-out` 与内部调试都能直接看
    /// RAM/寄存器（本轮的 USART RX 问题就是靠它把范围缩到"固件没写 RAM"）。
    #[allow(dead_code)]
    pub(crate) snapshot: Option<zs_core::snapshot::MachineSnapshot>,
}

impl Outcome {
    pub(crate) fn case_id(&self) -> &str {
        &self.case.id
    }

    pub(crate) fn trace(&self) -> &str {
        &self.trace_text
    }

    /// 联合仿真时在摘要行尾追加"电路求解 N 次"——这是事件驱动省了多少的直接证据。
    fn circuit_note(&self) -> String {
        match self.circuit_solves {
            Some(n) => format!(" / 电路求解 {n} 次"),
            None => String::new(),
        }
    }
}

fn usage_error(msg: &str) -> ExitCode {
    eprintln!("error: {msg}");
    ExitCode::from(2)
}

/// 默认用例集合：`tests/e2e/*/case.yaml`。
fn default_cases() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(rd) = std::fs::read_dir("tests/e2e") {
        let mut dirs: Vec<_> = rd.flatten().map(|e| e.path()).collect();
        dirs.sort();
        for d in dirs {
            let f = d.join("case.yaml");
            if f.exists() {
                out.push(f);
            }
        }
    }
    out
}

/// 把命令行参数展开成 `case.yaml` 列表。
/// 把电路采样写成 JSONL（`--circuit-trace`；每行一次求解快照）。
fn write_circuit_trace(
    env: Option<&CircuitEnv>,
    path: Option<&Path>,
    case_id: &str,
) -> Result<(), String> {
    let (Some(env), Some(path)) = (env, path) else {
        return Ok(());
    };
    let samples = env.samples();
    if samples.is_empty() {
        return Ok(());
    }
    let mut out = String::new();
    for (t_us, sol) in samples {
        out.push_str(&format!("{{\"case\":\"{}\",\"t_us\":{t_us},\"pins\":[", json_escape(case_id)));
        for (i, p) in sol.pins.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str(&format!(
                "{{\"id\":\"{}\",\"node\":\"{}\",\"voltage_v\":{:.6},\"level\":\"{}\"}}",
                json_escape(&p.id),
                json_escape(&p.node),
                p.voltage_v,
                p.level.as_str()
            ));
        }
        out.push_str("],\"elements\":[");
        for (i, e) in sol.elements.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str(&format!(
                "{{\"id\":\"{}\",\"voltage_v\":{:.6},\"current_a\":{:.9},\"brightness\":{}}}",
                json_escape(&e.id),
                e.voltage_v,
                e.current_a,
                e.brightness
                    .map(|b| format!("{b:.6}"))
                    .unwrap_or_else(|| "null".to_string())
            ));
        }
        // 节点电压（给编辑器做连线高亮/节点探针用）
        out.push_str("],\"nodes\":{");
        for (i, (name, v)) in sol.nodes.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str(&format!("\"{}\":{:.6}", json_escape(name), v));
        }
        out.push_str("}}\n");
    }
    std::fs::write(path, out).map_err(|e| format!("写 {} 失败：{e}", path.display()))
}

pub(crate) fn resolve_cases(args: &[String]) -> Result<Vec<PathBuf>, String> {
    // 取值型选项（如 `--trace-dir out`）的**值**不能被当成路径参数。
    let mut paths: Vec<&String> = Vec::new();
    let mut skip_next = false;
    for a in args {
        if skip_next {
            skip_next = false;
            continue;
        }
        if a == "--trace-dir" || a == "--html-report" || a == "--circuit-trace" {
            skip_next = true;
            continue;
        }
        if !a.starts_with("--") {
            paths.push(a);
        }
    }
    if paths.is_empty() {
        let d = default_cases();
        if d.is_empty() {
            return Err("没有找到任何用例（默认在 tests/e2e/*/case.yaml）".into());
        }
        return Ok(d);
    }
    let mut out = Vec::new();
    for p in paths {
        let path = Path::new(p);
        if path.is_dir() {
            let f = path.join("case.yaml");
            if f.exists() {
                out.push(f);
            } else {
                // 目录下是**子用例**（`tests/e2e/<name>/case.yaml`）：全部收进来，
                // 这样 `zs test tests/e2e` 这种自然写法也能用。
                let mut subs: Vec<PathBuf> = Vec::new();
                if let Ok(rd) = std::fs::read_dir(path) {
                    for e in rd.flatten() {
                        let sub = e.path().join("case.yaml");
                        if sub.exists() {
                            subs.push(sub);
                        }
                    }
                }
                subs.sort();
                if subs.is_empty() {
                    return Err(format!(
                        "{} 下既没有 case.yaml，也没有含 case.yaml 的子目录",
                        path.display()
                    ));
                }
                out.extend(subs);
            }
        } else if path.exists() {
            out.push(path.to_path_buf());
        } else {
            return Err(format!("路径不存在：{}", path.display()));
        }
    }
    Ok(out)
}

/// 跑一条用例并求值。
pub(crate) fn run_case(case_yaml: &Path, circuit_trace: Option<&Path>) -> Result<Outcome, String> {
    let case = Case::load(case_yaml)?;
    let bytes = std::fs::read(&case.image).map_err(|e| format!("读取固件失败：{e}"))?;

    // 固件指纹：用例声明了就必须一致——产物换了而用例没更新是要被拦住的。
    if let Some(want) = &case.sha256 {
        let got = sha256_hex(&bytes);
        if !got.eq_ignore_ascii_case(want) {
            return Err(format!(
                "固件指纹不一致：用例声明 {want}，实际 {got}\n  镜像：{}",
                case.image.display()
            ));
        }
    }

    let opts = LoadOptions {
        format: case.format,
        load_address: case.load_address,
        entry: None,
    };
    let _mcu = memory::stm32f103c8t6();

    let clock_hz = 72_000_000u32;
    let cfg = RunConfig {
        mcu: "stm32f103c8t6".to_string(),
        budget: case.instruction_budget(clock_hz),
        max_virtual_us: Some(case.virtual_time_limit_us),
        seed: case.seed,
        load: opts,
        injections: case.injections.clone(),
    };

    let (_, assertions) = case::load_assertions(&case.assert_file)?;

    // ── 联合仿真：算电路并把观测量塞进事实（`circuit.cosim: true`）──
    let mut circuit_env: Option<crate::cosim_cmd::CircuitEnv> = None;
    if case.cosim {
        let Some(netlist_path) = case.netlist.clone() else {
            return Err(format!(
                "用例 {} 声明了 `circuit.cosim: true` 但没有 `circuit.netlist`",
                case.id
            ));
        };
        let src = std::fs::read_to_string(&netlist_path)
            .map_err(|e| format!("读取网表 {} 失败：{e}", netlist_path.display()))?;
        let netlist = zs_net::Netlist::parse(&src).map_err(|d| d.render_text())?;
        circuit_env = Some(crate::cosim_cmd::CircuitEnv::new(netlist));
    }


    // ── **按 MCU 型号选执行核**（2026-11-16）：`stc/stc8h8k64u` ⇒ MCS-51 核 ──
    let is_mcs51 = case.mcu_model.starts_with("stc/")
        || case.mcu_model.starts_with("stc8h")
        || case.mcu_model.contains("mcs51");
    if is_mcs51 {
        if !case.injections.is_empty() {
            return Err(format!(
                "用例 {} 对 MCS-51 核声明了 `inject[]`：8051 侧还没有注入通道（不静默忽略）",
                case.id
            ));
        }
        let clock = case.clock_hz;
        let cfg = zs_mcs51::Config {
            max_steps: case.instruction_budget(clock),
            // 虚拟时间上限 → 机器周期（1 机器周期 = 12 个 SYSclk 时钟）。
            // 取**下整**（不 +1）：这样 run_stop 的虚拟时间正好落在 `virtual_time_limit` 上，
            // 与 `tools/check-spec.py` 的"期望 trace 必须跑满上限"门禁自洽。
            max_cycles: Some(
                (case.virtual_time_limit_us * u64::from(clock) / 1_000_000 / 12).max(1),
            ),
            clock_hz: clock,
            uart_rx: case
                .uart_rx
                .as_ref()
                .map(|s| s.as_bytes().to_vec())
                .unwrap_or_default(),
            // 8051 固件的 `fn main() { loop {} }` 就是一条 `SJMP $`（空转等中断）。
            stop_on_self_jump: false,
            ..zs_mcs51::Config::default()
        };
        // 8051 的输入读回还没建模，但"固件驱动引脚 → 电路求解"这条已通：
        // 用例声明了 `circuit.cosim: true` 时把网表环境接进运行循环。
        let mcs51_opts = LoadOptions {
            format: case.format,
            load_address: case.load_address,
            entry: None,
        };
        let run = match circuit_env.as_mut() {
            Some(env) => image::load_bytes(&case.image.to_string_lossy(), &bytes, &mcs51_opts)
                .map_err(|e| e.render_text())
                .and_then(|img| {
                    zs_mcs51::run_image_with_env(&img, &cfg, Some(env))
                        .map_err(|e| e.render_text())
                }),
            None => zs_mcs51::run_hex(&case.image.to_string_lossy(), &bytes, &cfg)
                .map_err(|e| e.render_text()),
        };
        match run {
            Err(msg) => {
                // 装载/运行故障：尽量保留错误码（`E-Y10xx: …` 的首段）。
                let code = msg.split(':').next().unwrap_or("E-Y1001").trim();
                let facts = case::RunFacts::load_rejected(code, &msg);
                let verdict = case::evaluate(&case.id, &facts, &assertions);
                let trace_text = format!(
                    "{{\"t_us\":0,\"kind\":\"diagnostic\",\"code\":\"{}\"}}\n\
                     {{\"t_us\":0,\"kind\":\"run_stop\",\"reason\":\"fault\",\"instructions\":0,\"cycles\":0,\"detail\":\"{}\"}}\n",
                    code,
                    msg.replace('"', "'")
                );
                return Ok(Outcome {
                    case,
                    verdict,
                    trace_text,
                    report: None,
                    circuit_solves: None,
                    snapshot: None,
                });
            }
            Ok(report) => {
                write_circuit_trace(circuit_env.as_ref(), circuit_trace, &case.id)?;
                let trace = report.trace_events(clock);
                let trace_text: String = trace
                    .iter()
                    .map(|ev| format!("{}\n", ev.to_json()))
                    .collect();
                let mut facts = case::RunFacts::from_trace(
                    &trace,
                    report.steps,
                    report.virtual_us(clock),
                );
                if let Some(env) = &circuit_env {
                    if let Some(sol) = env.solution() {
                        let mut cf = case::CircuitFacts::default();
                        for p in &sol.pins {
                            cf.pins
                                .insert(p.id.clone(), (p.voltage_v, p.level.as_str().to_string()));
                        }
                        for (n, v) in &sol.nodes {
                            cf.nodes.insert(n.clone(), *v);
                        }
                        for e in &sol.elements {
                            cf.elements
                                .insert(e.id.clone(), (e.voltage_v, e.current_a, e.brightness));
                        }
                        facts.circuit = Some(cf);
                    }
                }
                let verdict = case::evaluate(&case.id, &facts, &assertions);
                return Ok(Outcome {
                    case,
                    verdict,
                    trace_text,
                    report: None,
                    circuit_solves: circuit_env.as_ref().map(|e| e.solve_count()),
                    snapshot: None,
                });
            }
        }
    }


    // ── **AVR（ATmega328P）核**（2026-11-16）：按型号选核的第二颗非 ARM 核 ──
    let is_avr = case.mcu_model.contains("atmega")
        || case.mcu_model.starts_with("arduino/")
        || case.mcu_model.starts_with("microchip/");
    if is_avr {
        let mut adc_raw = [768u16; 8];
        for inj in &case.injections {
            match inj {
                zs_core::run::Injection::Analog { series } if !series.is_empty() => {
                    if series.len() == 1 {
                        adc_raw = [series[0] & 0x03FF; 8];
                    } else {
                        for (ch, &v) in series.iter().take(8).enumerate() {
                            adc_raw[ch] = v & 0x03FF;
                        }
                    }
                }
                _ => {
                    return Err(format!(
                        "用例 {} 对 AVR 核声明了不支持的 `inject[]`：AVR 目前仅支持 `adc.value` 注入（不静默忽略）",
                        case.id
                    ));
                }
            }
        }
        let clock = case.clock_hz;
        let cfg = zs_avr::Config {
            max_steps: case.instruction_budget(clock),
            // AVR 固件的 `loop {}` 空转是常态（`every`/PWM 靠它继续推进），不当停机。
            stop_on_self_jump: false,
            // 虚拟时间上限 → CPU 周期（AVR 的一个周期就是 SYSclk 一拍，不除 12）。
            max_cycles: Some(
                (case.virtual_time_limit_us * u64::from(clock) / 1_000_000).max(1),
            ),
            clock_hz: clock,
            adc_raw,
            uart_rx: case
                .uart_rx
                .as_ref()
                .map(|s| s.as_bytes().to_vec())
                .unwrap_or_default(),
            ..zs_avr::Config::default()
        };
        let avr_opts = LoadOptions {
            format: case.format,
            load_address: case.load_address,
            entry: None,
        };
        let run = match circuit_env.as_mut() {
            Some(env) => image::load_bytes(&case.image.to_string_lossy(), &bytes, &avr_opts)
                .map_err(|e| e.render_text())
                .and_then(|img| {
                    zs_avr::run_image_with_env(&img, &cfg, Some(env)).map_err(|e| e.render_text())
                }),
            None => zs_avr::run_hex(&case.image.to_string_lossy(), &bytes, &cfg)
                .map_err(|e| e.render_text()),
        };
        return match run {
            Err(msg) => {
                let code = msg.split(':').next().unwrap_or("E-Y1001").trim();
                let facts = case::RunFacts::load_rejected(code, &msg);
                let verdict = case::evaluate(&case.id, &facts, &assertions);
                let trace_text = format!(
                    "{{\"t_us\":0,\"kind\":\"diagnostic\",\"code\":\"{}\"}}\n\
                     {{\"t_us\":0,\"kind\":\"run_stop\",\"reason\":\"fault\",\"instructions\":0,\"cycles\":0,\"detail\":\"{}\"}}\n",
                    code,
                    msg.replace('"', "'")
                );
                Ok(Outcome {
                    case,
                    verdict,
                    trace_text,
                    report: None,
                    circuit_solves: None,
                    snapshot: None,
                })
            }
            Ok(report) => {
                write_circuit_trace(circuit_env.as_ref(), circuit_trace, &case.id)?;
                let trace = report.trace_events(clock);
                let trace_text: String =
                    trace.iter().map(|ev| format!("{}\n", ev.to_json())).collect();
                let mut facts = case::RunFacts::from_trace(
                    &trace,
                    report.steps,
                    report.virtual_us(clock),
                );
                if let Some(env) = &circuit_env {
                    if let Some(sol) = env.solution() {
                        let mut cf = case::CircuitFacts::default();
                        for p in &sol.pins {
                            cf.pins
                                .insert(p.id.clone(), (p.voltage_v, p.level.as_str().to_string()));
                        }
                        for (n, v) in &sol.nodes {
                            cf.nodes.insert(n.clone(), *v);
                        }
                        for e in &sol.elements {
                            cf.elements
                                .insert(e.id.clone(), (e.voltage_v, e.current_a, e.brightness));
                        }
                        facts.circuit = Some(cf);
                    }
                }
                let verdict = case::evaluate(&case.id, &facts, &assertions);
                Ok(Outcome {
                    case,
                    verdict,
                    trace_text,
                    report: None,
                    circuit_solves: circuit_env.as_ref().map(|e| e.solve_count()),
                    snapshot: None,
                })
            }
        };
    }

    // ── **Xtensa（ESP8266 / LX106）核**（2026-11-16）：第三块 ISA ──
    let is_xtensa = case.mcu_model.contains("xtensa")
        || case.mcu_model.contains("esp8266")
        || case.mcu_model.contains("esp32s3");
    if is_xtensa {
        if !case.injections.is_empty() {
            return Err(format!(
                "用例 {} 对 Xtensa 核声明了 `inject[]`：Xtensa 侧还没有注入通道（不静默忽略）",
                case.id
            ));
        }
        let clock = case.clock_hz;
        let cfg = zs_xtensa::Config {
            max_steps: case.instruction_budget(clock),
            // 虚拟时间上限 → CPU 周期（Xtensa：1 条指令 ≈ 1 周期，近似表）。
            max_cycles: Some(
                (case.virtual_time_limit_us * u64::from(clock) / 1_000_000).max(1),
            ),
            clock_hz: clock,
            entry: case.entry.or_else(|| case.mcu_model.contains("esp32s3").then_some(0x4200_0000)),
            uart_rx: case
                .uart_rx
                .as_ref()
                .map(|s| s.as_bytes().to_vec())
                .unwrap_or_default(),
            ..zs_xtensa::Config::default()
        };
        let xt_opts = LoadOptions {
            format: case.format,
            load_address: case.load_address,
            entry: None,
        };
        let run = match circuit_env.as_mut() {
            Some(env) => image::load_bytes(&case.image.to_string_lossy(), &bytes, &xt_opts)
                .map_err(|e| e.render_text())
                .and_then(|img| {
                    zs_xtensa::run_image_with_env(&img, &cfg, Some(env))
                        .map_err(|e| e.render_text())
                }),
            None => zs_xtensa::run_hex(&case.image.to_string_lossy(), &bytes, &cfg)
                .map_err(|e| e.render_text()),
        };
        return match run {
            Err(msg) => {
                let code = msg.split(':').next().unwrap_or("E-Y1001").trim();
                let facts = case::RunFacts::load_rejected(code, &msg);
                let verdict = case::evaluate(&case.id, &facts, &assertions);
                let trace_text = format!(
                    "{{\"t_us\":0,\"kind\":\"diagnostic\",\"code\":\"{}\"}}\n\
                     {{\"t_us\":0,\"kind\":\"run_stop\",\"reason\":\"fault\",\"instructions\":0,\"cycles\":0,\"detail\":\"{}\"}}\n",
                    code,
                    msg.replace('"', "'")
                );
                Ok(Outcome {
                    case,
                    verdict,
                    trace_text,
                    report: None,
                    circuit_solves: None,
                    snapshot: None,
                })
            }
            Ok(report) => {
                write_circuit_trace(circuit_env.as_ref(), circuit_trace, &case.id)?;
                let trace = report.trace_events(clock);
                let trace_text: String =
                    trace.iter().map(|ev| format!("{}\n", ev.to_json())).collect();
                let mut facts = case::RunFacts::from_trace(
                    &trace,
                    report.steps,
                    report.virtual_us(clock),
                );
                if let Some(env) = &circuit_env {
                    if let Some(sol) = env.solution() {
                        let mut cf = case::CircuitFacts::default();
                        for p in &sol.pins {
                            cf.pins
                                .insert(p.id.clone(), (p.voltage_v, p.level.as_str().to_string()));
                        }
                        for (n, v) in &sol.nodes {
                            cf.nodes.insert(n.clone(), *v);
                        }
                        for e in &sol.elements {
                            cf.elements
                                .insert(e.id.clone(), (e.voltage_v, e.current_a, e.brightness));
                        }
                        facts.circuit = Some(cf);
                    }
                }
                let verdict = case::evaluate(&case.id, &facts, &assertions);
                Ok(Outcome {
                    case,
                    verdict,
                    trace_text,
                    report: None,
                    circuit_solves: circuit_env.as_ref().map(|e| e.solve_count()),
                    snapshot: None,
                })
            }
        };
    }

    // ── **RISC-V（ESP32-C3 / CH32V307）核** ──
    let mcu_lower = case.mcu_model.to_ascii_lowercase();
    let is_riscv = mcu_lower.contains("esp32c3")
        || mcu_lower.contains("ch32v307")
        || mcu_lower.contains("riscv");
    if is_riscv {
        let mut uart_rx = case
            .uart_rx
            .as_ref()
            .map(|s| s.as_bytes().to_vec())
            .unwrap_or_default();
        for inj in &case.injections {
            match inj {
                zs_core::run::Injection::UartRx { text, .. } => {
                    uart_rx.extend_from_slice(text.as_bytes());
                }
                _ => {
                    return Err(format!(
                        "用例 {} 对 RISC-V 核声明了不支持的 `inject[]`（目前仅支持 `uart.rx`）",
                        case.id
                    ));
                }
            }
        }
        let profile = if mcu_lower.contains("ch32v307") {
            zs_riscv::ChipProfile::Ch32V307
        } else {
            zs_riscv::ChipProfile::Esp32C3
        };
        let clock = case.clock_hz;
        let cfg = zs_riscv::Config {
            profile,
            max_steps: case.instruction_budget(clock),
            max_cycles: Some(
                (case.virtual_time_limit_us * u64::from(clock) / 1_000_000).max(1),
            ),
            clock_hz: clock,
            entry: case.entry,
            uart_rx,
            ..zs_riscv::Config::default()
        };
        let rv_opts = LoadOptions {
            format: case.format,
            load_address: case.load_address,
            entry: None,
        };
        let run = match circuit_env.as_mut() {
            Some(env) => image::load_bytes(&case.image.to_string_lossy(), &bytes, &rv_opts)
                .map_err(|e| e.render_text())
                .and_then(|img| {
                    zs_riscv::run_image_with_env(&img, &cfg, Some(env))
                        .map_err(|e| e.render_text())
                }),
            None => zs_riscv::run_hex(&case.image.to_string_lossy(), &bytes, &cfg)
                .map_err(|e| e.render_text()),
        };
        return match run {
            Err(msg) => {
                let code = msg.split(':').next().unwrap_or("E-Y1001").trim();
                let facts = case::RunFacts::load_rejected(code, &msg);
                let verdict = case::evaluate(&case.id, &facts, &assertions);
                let trace_text = format!(
                    "{{\"t_us\":0,\"kind\":\"diagnostic\",\"code\":\"{}\"}}\n\
                     {{\"t_us\":0,\"kind\":\"run_stop\",\"reason\":\"fault\",\"instructions\":0,\"cycles\":0,\"detail\":\"{}\"}}\n",
                    code,
                    msg.replace('"', "'")
                );
                Ok(Outcome {
                    case,
                    verdict,
                    trace_text,
                    report: None,
                    circuit_solves: None,
                    snapshot: None,
                })
            }
            Ok(report) => {
                write_circuit_trace(circuit_env.as_ref(), circuit_trace, &case.id)?;
                let trace = report.trace_events(clock);
                let trace_text: String =
                    trace.iter().map(|ev| format!("{}\n", ev.to_json())).collect();
                let mut facts = case::RunFacts::from_trace(
                    &trace,
                    report.steps,
                    report.virtual_us(clock),
                );
                if let Some(env) = &circuit_env {
                    if let Some(sol) = env.solution() {
                        let mut cf = case::CircuitFacts::default();
                        for p in &sol.pins {
                            cf.pins
                                .insert(p.id.clone(), (p.voltage_v, p.level.as_str().to_string()));
                        }
                        for (n, v) in &sol.nodes {
                            cf.nodes.insert(n.clone(), *v);
                        }
                        for e in &sol.elements {
                            cf.elements
                                .insert(e.id.clone(), (e.voltage_v, e.current_a, e.brightness));
                        }
                        facts.circuit = Some(cf);
                    }
                }
                let mut verdict = case::evaluate(&case.id, &facts, &assertions);
                if let Some(expected) = &case.expect_trace {
                    verdict.trace_match = Some(case::compare_trace(&trace_text, expected));
                }
                Ok(Outcome {
                    case,
                    verdict,
                    trace_text,
                    report: None,
                    circuit_solves: circuit_env.as_ref().map(|e| e.solve_count()),
                    snapshot: None,
                })
            }
        };
    }

    // **装载被拒是一等结局**：负向用例（非法向量表等）本来就没有一次运行，
    // 但"必须报错且不得继续执行"同样要被断言。所以这里不直接返回配置错误，
    // 而是构造 `load_rejected` 事实交给同一套断言求值。
    if let Err(e) = image::load_bytes(&case.image.to_string_lossy(), &bytes, &cfg.load) {
        let facts = case::RunFacts::load_rejected(e.kind.code(), &e.message);
        let verdict = case::evaluate(&case.id, &facts, &assertions);
        let trace_text = format!(
            "{{\"kind\":\"diagnostic\",\"code\":\"{}\",\"message\":\"{}\"}}\n",
            e.kind.code(),
            e.message.replace('"', "'")
        );
        return Ok(Outcome {
            case,
            verdict,
            trace_text,
            report: None,
            circuit_solves: None,
            snapshot: None,
        });
    }

    // 装载期与运行期的故障走同一条"被拒"路径：负向用例的契约是
    // "必须带错误码地停下，且不得继续执行"。
    // 统一走带快照的入口：既能拿 trace，也能把末态快照留下来取证
    // （`--snapshot-out`；调试"注入到底有没有改变固件状态"时非常有用）。
    let run_out = match match circuit_env.as_mut() {
        Some(env) => run_image_snap(&case.image.to_string_lossy(), &bytes, &cfg, Some(env), None),
        None => run_image_snap(&case.image.to_string_lossy(), &bytes, &cfg, None, None),
    } {
        Ok(r) => r,
        Err(e) => {
            let facts = case::RunFacts::load_rejected(e.kind.code(), &e.message);
            let verdict = case::evaluate(&case.id, &facts, &assertions);
            // 装载被拒时的 trace 也要是**格式合法的 trace**：每条事件都带 `t_us`
            // （哪怕只有 0）。以前这里少写 `t_us`，`tools/check-spec.py` 的
            // "trace 必须能解析"门禁会直接崩——那不是门禁太严，是输出不合规。
            let trace_text = format!(
                "{{\"t_us\":0,\"kind\":\"diagnostic\",\"code\":\"{}\"}}\n\
                 {{\"t_us\":0,\"kind\":\"run_stop\",\"reason\":\"fault\",\"instructions\":0,\"cycles\":0,\"detail\":\"{}\"}}\n",
                e.kind.code(),
                e.message.replace('"', "'")
            );
            return Ok(Outcome {
                case,
                verdict,
                trace_text,
                report: None,
                circuit_solves: None,
                snapshot: None,
            });
        }
    };

    let snapshot = run_out.snapshot;
    let report = run_out.report;
    let mut facts = case::RunFacts::from_report(&report);
    if let Some(env) = &circuit_env {
        if let Some(sol) = env.solution() {
            let mut cf = case::CircuitFacts::default();
            for p in &sol.pins {
                cf.pins
                    .insert(p.id.clone(), (p.voltage_v, p.level.as_str().to_string()));
            }
            for (n, v) in &sol.nodes {
                cf.nodes.insert(n.clone(), *v);
            }
            for e in &sol.elements {
                cf.elements
                    .insert(e.id.clone(), (e.voltage_v, e.current_a, e.brightness));
            }
            facts.circuit = Some(cf);
        }
    }
    let mut verdict = case::evaluate(&case.id, &facts, &assertions);

    let actual = case::trace_text(&report);
    if let Some(expected) = &case.expect_trace {
        verdict.trace_match = Some(case::compare_trace(&actual, expected));
    }

    Ok(Outcome {
        case,
        verdict,
        trace_text: actual,
        report: Some(report),
        circuit_solves: circuit_env.as_ref().map(|e| e.solve_count()),
        snapshot: Some(snapshot),
    })
}

/// `zs test` 与 `zs report` 共用主体；`report` 额外渲染汇总与失败证据。
fn cmd_test(args: &[String], as_report: bool) -> ExitCode {
    let json = args.iter().any(|a| a == "--json");
    let trace_dir = args
        .iter()
        .position(|a| a == "--trace-dir")
        .and_then(|i| args.get(i + 1))
        .map(PathBuf::from);
    let circuit_trace = args
        .iter()
        .position(|a| a == "--circuit-trace")
        .and_then(|i| args.get(i + 1))
        .map(PathBuf::from);
    let html_report_dir = args
        .iter()
        .position(|a| a == "--html-report")
        .and_then(|i| args.get(i + 1))
        .map(PathBuf::from);

    let cases = match resolve_cases(args) {
        Ok(c) => c,
        Err(e) => return usage_error(&e),
    };

    let mut outcomes = Vec::new();
    let mut config_errors = Vec::new();
    for c in &cases {
        match run_case(c, circuit_trace.as_deref()) {
            Ok(o) => outcomes.push(o),
            Err(e) => config_errors.push(format!("{}：{e}", c.display())),
        }
    }

    if let Some(dir) = &trace_dir {
        if let Err(e) = std::fs::create_dir_all(dir) {
            return usage_error(&format!("无法创建 {}：{e}", dir.display()));
        }
        for o in &outcomes {
            let f = dir.join(format!("{}.trace.jsonl", sanitize(&o.case.id)));
            if let Err(e) = std::fs::write(&f, &o.trace_text) {
                return usage_error(&format!("写 {} 失败：{e}", f.display()));
            }
        }
    }

    if let Some(dir) = &html_report_dir {
        if let Err(e) = std::fs::create_dir_all(dir) {
            return usage_error(&format!("无法创建 {}：{e}", dir.display()));
        }
        // ECharts 资产：优先环境变量，其次当前目录下的 assets/viz；找不到就把相对路径写进 HTML 并提示一次。
        let assets_env = std::env::var("ZS_WAVE_ASSETS").ok();
        let assets_raw = assets_env
            .clone()
            .unwrap_or_else(|| "assets/viz".to_string());
        let assets = match std::fs::canonicalize(&assets_raw) {
            Ok(abs) => format!("file://{}", abs.display()),
            Err(_) => assets_raw.clone(),
        };
        if !std::path::Path::new(&format!("{assets_raw}/echarts.min.js")).exists() {
            eprintln!(
                "提示：{assets_raw} 下没有 echarts.min.js；失败报告页需要它才能渲染（可用 ZS_WAVE_ASSETS 指定目录，本仓 assets/viz）。"
            );
        }
        let failed = outcomes.iter().filter(|o| !o.verdict.passed()).count();
        for o in outcomes.iter().filter(|o| !o.verdict.passed()) {
            let f = dir.join(format!("{}.html", sanitize(&o.case.id)));
            let html = crate::wave::report_html_for_trace(
                &o.trace_text,
                &format!("失败证据 · {}", o.case.id),
                &assets,
            );
            if let Err(e) = std::fs::write(&f, html) {
                return usage_error(&format!("写 {} 失败：{e}", f.display()));
            }
        }
        if failed > 0 {
            eprintln!("失败报告：{failed} 个用例 → {}", dir.display());
        }
    }

    if json {
        print_json(&outcomes, &config_errors);
    } else if as_report {
        print_report(&outcomes, &config_errors, trace_dir.as_deref());
    } else {
        print_test(&outcomes, &config_errors);
    }

    if !config_errors.is_empty() {
        return ExitCode::from(2);
    }
    // 撞上指令预算 = 挂死保护（docs/13§4 的 E-Y3603），退出码必须是 **3** 而不是 1：
    // 返回 1 会让人以为"断言不成立/电路错了"，而实际是预算太小或固件死循环。
    if outcomes
        .iter()
        .any(|o| o.verdict.stop_reason == "instruction_budget")
    {
        return ExitCode::from(3);
    }
    if outcomes.iter().any(|o| !o.verdict.passed()) {
        return ExitCode::from(1);
    }
    ExitCode::SUCCESS
}

pub fn cmd_test_run(args: &[String]) -> ExitCode {
    cmd_test(args, false)
}

pub fn cmd_report(args: &[String]) -> ExitCode {
    cmd_test(args, true)
}

fn sanitize(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

fn status_mark(s: Status) -> &'static str {
    match s {
        Status::Pass => "✓ 通过",
        Status::Fail => "✗ 失败",
        Status::Info => "· 说明",
    }
}

fn print_test(outcomes: &[Outcome], config_errors: &[String]) {
    for e in config_errors {
        println!("✗ 配置错误 ： {e}");
    }
    for o in outcomes {
        println!(
            "{} {:>10} 条指令 / {:>7} µs / 停止 {}{}",
            if o.verdict.passed() { "✓" } else { "✗" },
            o.verdict.instructions,
            o.verdict.virtual_us,
            o.verdict.stop_reason,
            o.circuit_note()
        );
        println!("  用例 {}", o.verdict.case_id);
        for c in &o.verdict.checks {
            println!(
                "    {:>2}. {:<16} {}  {}",
                c.index,
                c.kind,
                status_mark(c.status),
                c.detail
            );
            if let Some(n) = &c.note {
                let flat = n.split_whitespace().collect::<Vec<_>>().join(" ");
                println!("        └ {flat}");
            }
        }
        match &o.verdict.trace_match {
            Some(Ok(())) => println!("     -- 固化 trace 逐字节一致 ✓"),
            Some(Err(e)) => println!("     -- 固化 trace 不一致 ✗\n{e}"),
            None => {}
        }
        println!();
    }
    let total = outcomes.len();
    let failed = outcomes.iter().filter(|o| !o.verdict.passed()).count();
    println!(
        "结论：{total} 条用例，{} 通过，{failed} 失败{}",
        total - failed,
        if config_errors.is_empty() {
            String::new()
        } else {
            format!("，{} 条配置错误", config_errors.len())
        }
    );
}

fn print_report(outcomes: &[Outcome], config_errors: &[String], trace_dir: Option<&Path>) {
    println!("zhul-simulation仿真测试报告");
    println!("════════════════════════════════════════════════════════════════");
    println!(
        "{:<40} {:>12} {:>10} {:>8}  结论",
        "用例", "指令数", "虚拟时间", "断言"
    );
    for o in outcomes {
        let pass = o
            .verdict
            .checks
            .iter()
            .filter(|c| c.status == Status::Pass)
            .count();
        let fail = o.verdict.failures();
        let info = o
            .verdict
            .checks
            .iter()
            .filter(|c| c.status == Status::Info)
            .count();
        println!(
            "{:<40} {:>12} {:>9}µs {:>8}  {}",
            truncate(&o.verdict.case_id, 40),
            o.verdict.instructions,
            o.verdict.virtual_us,
            format!(
                "{pass}✓{fail}✗{}",
                if info > 0 {
                    format!("{info}·")
                } else {
                    String::new()
                }
            ),
            if o.verdict.passed() {
                "通过"
            } else {
                "未通过"
            }
        );
    }
    println!("════════════════════════════════════════════════════════════════");

    // 失败项逐条列证据——报告的价值就在这里，不能只给一个"失败"。
    let mut printed_header = false;
    for o in outcomes {
        if o.verdict.passed() {
            continue;
        }
        if !printed_header {
            println!("\n未通过详情：");
            printed_header = true;
        }
        println!(
            "\n【{}】停止原因 {}",
            o.verdict.case_id, o.verdict.stop_reason
        );
        if !o.case.intent.is_empty() {
            let first = o
                .case
                .intent
                .lines()
                .find(|l| !l.trim().is_empty())
                .unwrap_or("")
                .trim();
            println!("  用例意图：{first}");
        }
        for c in o.verdict.checks.iter().filter(|c| c.status == Status::Fail) {
            println!("  ✗ 断言 {}（{}）", c.index, c.kind);
            println!("    {}", c.detail);
            if let Some(n) = &c.note {
                println!(
                    "    用例说明：{}",
                    n.split_whitespace().collect::<Vec<_>>().join(" ")
                );
            }
        }
        if let Some(Err(e)) = &o.verdict.trace_match {
            println!("  ✗ 固化 trace 比对");
            for line in e.lines() {
                println!("    {line}");
            }
        }
    }
    for e in config_errors {
        println!("\n✗ 配置错误： {e}");
    }

    // 只有真机能算数的断言：显式列出来，避免"仿真通过了"被误读成硬件验收。
    let mut dev = Vec::new();
    for o in outcomes {
        for c in o.verdict.checks.iter().filter(|c| c.required_on_device) {
            dev.push(format!("{} 断言 {}", o.verdict.case_id, c.index));
        }
    }
    if !dev.is_empty() {
        println!("\n仅真机可验收（仿真里只作回归护栏）：");
        for d in &dev {
            println!("  · {d}");
        }
    }

    if let Some(dir) = trace_dir {
        println!("\n实际 trace 已写入：{}", dir.display());
    }

    let total = outcomes.len();
    let failed = outcomes.iter().filter(|o| !o.verdict.passed()).count();
    println!(
        "\n结论：{total} 条用例，{} 通过，{failed} 未通过{}",
        total - failed,
        if config_errors.is_empty() {
            String::new()
        } else {
            format!("，{} 条配置错误", config_errors.len())
        }
    );
}

fn truncate(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        return s.to_string();
    }
    s.chars().take(n - 1).collect::<String>() + "…"
}

fn print_json(outcomes: &[Outcome], config_errors: &[String]) {
    let mut s = String::from("{\"cases\":[");
    for (i, o) in outcomes.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        s.push_str("{\"id\":\"");
        s.push_str(&json_escape(&o.verdict.case_id));
        s.push_str("\",\"pass\":");
        s.push_str(if o.verdict.passed() { "true" } else { "false" });
        s.push_str(&format!(
            ",\"instructions\":{},\"virtual_us\":{},\"stop_reason\":\"{}\",\"assertions\":[",
            o.verdict.instructions,
            o.verdict.virtual_us,
            json_escape(&o.verdict.stop_reason)
        ));
        for (j, c) in o.verdict.checks.iter().enumerate() {
            if j > 0 {
                s.push(',');
            }
            s.push_str(&format!(
                "{{\"index\":{},\"type\":\"{}\",\"status\":\"{}\",\"detail\":\"{}\"}}",
                c.index,
                json_escape(&c.kind),
                match c.status {
                    Status::Pass => "pass",
                    Status::Fail => "fail",
                    Status::Info => "info",
                },
                json_escape(&c.detail)
            ));
        }
        s.push_str("],\"trace_match\":");
        match &o.verdict.trace_match {
            Some(Ok(())) => s.push_str("true"),
            Some(Err(_)) => s.push_str("false"),
            None => s.push_str("null"),
        }
        s.push('}');
    }
    s.push_str("],\"config_errors\":[");
    for (i, e) in config_errors.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        s.push('"');
        s.push_str(&json_escape(e));
        s.push('"');
    }
    s.push_str("]}");
    println!("{s}");
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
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

/// SHA-256。自己实现而不引依赖：用例指纹是**安全无关**的完整性校验，
/// 需要的是"实现正确且稳定"，而不是抗攻击强度。
///
/// 实现按 FIPS 180-4；`sha256_matches_known_vectors` 用标准测试向量钉住。
fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let mut msg = data.to_vec();
    let bitlen = (data.len() as u64) * 8;
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bitlen.to_be_bytes());

    for chunk in msg.chunks(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let (mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh) =
            (h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7]);
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (i, v) in [a, b, c, d, e, f, g, hh].iter().enumerate() {
            h[i] = h[i].wrapping_add(*v);
        }
    }
    h.iter().map(|x| format!("{x:08x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_matches_known_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
    }
}
