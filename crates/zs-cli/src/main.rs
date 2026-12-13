//! `zs` —— zhul-simulation命令行入口。
//!
//! 设计依据：[`docs/13-CLI与GUI客户端契约.md`](../../../docs/13-CLI与GUI客户端契约.md)。
//!
//! Y1 先实现与「装载与检查」有关的部分：
//! - `zs image <file>`：装载并回显镜像事实（格式、段、向量表、入口）——**只装载，不执行**。
//! - `zs check <file>`：与 `image` 同样的校验，但只报告结论。
//! - `zs run <file>`：**尚未实现**（缺取指循环），显式说明而不是假装成功。
//!
//! 装载阶段就做向量表校验，是有意的：**"装了但跑不起来"是装载事实，不该等到 run 才发现**。
//!
//! 退出码（与 docs/13§4 一致）：`0` 通过、`1` 诊断失败、`2` 用法或配置错误。

mod case;
mod cosim_cmd;
mod gif;
mod net_cmd;
mod test_cmd;
mod schematic;
mod timeline_cmd;
mod wave;
mod viz;
mod yaml;

use std::process::ExitCode;

use zs_core::image::{self, ImageFormat, LoadOptions};
use zs_core::memory::{self, Memory};
use zs_core::run::{run_image_snap, RunConfig, RunOutcome};
use zs_spec::Diagnostic;

const VERSION: &str = env!("CARGO_PKG_VERSION");

const USAGE: &str = "\
zs —— zhul-simulation MCUTest 仿真运行时

用法：
  zs image <文件> [选项]     装载镜像并回显事实（不执行）
  zs check <文件> [选项]     装载 + 落位校验，报告结论（不执行）
  zs run   <文件> [选项]     运行镜像并输出 trace（Y1：无外设模型）
  zs riscv <文件> [--chip esp32c3|ch32v307] [选项]
                             运行 RISC-V（ESP32-C3 / CH32V307）镜像并输出 trace
  zs test [用例…] [--json] [--trace-dir <目录>]
                             执行 tests/e2e/*/case.yaml 并给出通过/失败
  zs report [用例…] [--json] 渲染仿真测试报告（含失败证据）
  zs viz <用例路径> [--svg <文件|->] [--gif <文件>] [--at <时长>] [--frames N]
                             跑一次用例并出可视化：静态 SVG（版图+波形）/ 动图 GIF
  zs net <网表.json> [--out <文件>] [--json]
                             无头电气网络求解（直流/瞬态/参数误差，znet/1 网表）
  zs cosim <用例.yaml> [--json] [--out <文件>]
                             固件 × 电路联合仿真（事件驱动，引脚电平回写 IDR）
  zs timeline <用例|trace.jsonl> [--at <t>] [--from <t> --to <t> --step <t>]
                             时间轴回拖：按时刻查询可观测状态（trace 重放，无头）
  zs wave <trace.jsonl> [--html <文件>] [--vcd <文件>] [--data <文件>] [--expect <文件>]
                             时序图：HTML（ECharts）/ VCD（GTKWave）/ SVG·GIF（离线兜底）
  zs schematic <case.yaml> [--circuit-trace <file>] [--at <t>] [--svg <文件>]
                             原理图模式：电路结构 + 某次求解的电压/电流/LED 亮度
  zs snap show <文件>        查看机器快照（zmach/1）的摘要
  zs trace <文件.jsonl>      查看 trace（逐行摘要）
  zs trace diff <a> <b>      比对两次运行的 trace（回归用）
  zs explain <码>            解释一个诊断码
  zs --version               版本

选项：
  --format <intel_hex|srec|raw_bin|elf>   显式格式（默认按内容自动判定）
  --load-address <0x…>                    裸 BIN 的加载地址
  --entry <0x…>                           覆盖入口
  --mcu <型号>                            存储器布局（目前内置 stm32f103c8t6）
  --budget <N>                            指令数上限（默认 200000）
  --ticks-us <N>                          虚拟时间上限，µs（默认 10000）
  --trace <路径>                          把 trace 写成 JSONL 文件
  --json                                  机器可读输出（给 CI 与 agent）

退出码：0 通过 ｜ 1 诊断失败 ｜ 2 用法或配置错误
";

/// 解析逗号分隔的字节列表：支持十进制与 `0x` 十六进制。
fn parse_byte_list(s: &str) -> Result<Vec<u8>, String> {
    s.split(',')
        .map(|x| x.trim())
        .filter(|x| !x.is_empty())
        .map(|x| {
            let v = if let Some(h) = x.strip_prefix("0x").or_else(|| x.strip_prefix("0X")) {
                u16::from_str_radix(h, 16)
            } else {
                x.parse::<u16>()
            };
            v.ok()
                .filter(|v| *v <= 255)
                .map(|v| v as u8)
                .ok_or_else(|| format!("无效字节：{x}"))
        })
        .collect()
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first() else {
        eprint!("{USAGE}");
        return ExitCode::from(2);
    };
    match cmd.as_str() {
        "--version" | "-V" => {
            println!("zs {VERSION}");
            ExitCode::SUCCESS
        }
        "--help" | "-h" | "help" => {
            print!("{USAGE}");
            ExitCode::SUCCESS
        }
        "trace" => cmd_trace(&args[1..]),
        "explain" => cmd_explain(&args[1..]),
        "image" => cmd_load(&args[1..], Mode::Facts),
        "run" => cmd_run(&args[1..]),
        "mcs51" => cmd_mcs51(&args[1..]),
        "avr" => cmd_avr(&args[1..]),
        "xtensa" => cmd_xtensa(&args[1..]),
        "riscv" => cmd_riscv(&args[1..]),
        "check" => cmd_load(&args[1..], Mode::Check),
        "test" => test_cmd::cmd_test_run(&args[1..]),
        "report" => test_cmd::cmd_report(&args[1..]),
        "viz" => viz::cmd_viz(&args[1..]),
        "net" => net_cmd::cmd_net(&args[1..]),
        "cosim" => cosim_cmd::cmd_cosim(&args[1..]),
        "timeline" => timeline_cmd::cmd_timeline(&args[1..]),
        "schematic" => schematic::cmd_schematic(&args[1..]),
        "wave" => wave::cmd_wave(&args[1..]),
        "snap" => cmd_snap(&args[1..]),
        other => {
            eprintln!("error: 未知子命令 `{other}`\n");
            eprint!("{USAGE}");
            ExitCode::from(2)
        }
    }
}

#[derive(PartialEq)]
enum Mode {
    /// 回显镜像事实。
    Facts,
    /// 只报告校验结论。
    Check,
}

struct Cli {
    file: String,
    opts: LoadOptions,
    json: bool,
    mcu: String,
}

fn parse_args(args: &[String]) -> Result<Cli, String> {
    let file = args
        .iter()
        .find(|a| !a.starts_with("--"))
        .cloned()
        .ok_or_else(|| "缺少镜像文件参数".to_string())?;

    let mut opts = LoadOptions::default();
    let mut json = false;
    let mut mcu = "stm32f103c8t6".to_string();

    let mut i = 0;
    while i < args.len() {
        let a = args[i].clone();
        let take = |i: &mut usize, what: &str| -> Result<String, String> {
            *i += 1;
            args.get(*i)
                .cloned()
                .ok_or_else(|| format!("{what} 需要一个值"))
        };
        match a.as_str() {
            "--json" => json = true,
            "--format" => {
                let v = take(&mut i, "--format")?;
                opts.format = Some(match v.as_str() {
                    "intel_hex" | "hex" => ImageFormat::IntelHex,
                    "srec" | "s19" => ImageFormat::Srec,
                    "raw_bin" | "bin" => ImageFormat::RawBin,
                    "elf" => ImageFormat::Elf,
                    other => {
                        return Err(format!(
                            "--format 取值非法：{other}（可用 intel_hex / srec / raw_bin / elf）"
                        ))
                    }
                });
            }
            "--load-address" => {
                opts.load_address = Some(parse_addr(&take(&mut i, "--load-address")?)?)
            }
            "--entry" => opts.entry = Some(parse_addr(&take(&mut i, "--entry")?)?),
            "--mcu" => mcu = take(&mut i, "--mcu")?,
            _ if a.starts_with("--") => return Err(format!("未知选项：{a}")),
            _ => {}
        }
        i += 1;
    }

    Ok(Cli {
        file,
        opts,
        json,
        mcu,
    })
}

fn parse_addr(s: &str) -> Result<u32, String> {
    let t = s.trim_start_matches("0x").trim_start_matches("0X");
    u32::from_str_radix(t, 16).map_err(|_| format!("不是合法地址：{s}（应形如 0x08000000）"))
}

/// 型号 → 存储器布局。找不到返回 `None`：诊断在调用点构造，
/// 目的是不让体积较大的 `Diagnostic` 出现在 `Result::Err` 里（clippy::result_large_err）。
fn regions_for(mcu: &str) -> Option<Vec<memory::Region>> {
    match mcu {
        "stm32f103c8t6" | "stm32f103" => Some(memory::stm32f103c8t6()),
        _ => None,
    }
}

fn cmd_load(args: &[String], mode: Mode) -> ExitCode {
    let cli = match parse_args(args) {
        Ok(c) => c,
        Err(m) => {
            eprintln!("error: {m}\n");
            eprint!("{USAGE}");
            return ExitCode::from(2);
        }
    };

    let Some(regions) = regions_for(&cli.mcu) else {
        emit(
            &Diagnostic::new("E-Y2001", format!("未知 MCU 型号 `{}`", cli.mcu))
                .with_hint("Y1 内置 stm32f103c8t6；型号包解析（models/mcu/）在 Y2 接上"),
            cli.json,
        );
        return ExitCode::from(2);
    };

    // ① 读文件。找不到文件是最常见的失败，所以报文里同时给相对路径与绝对路径：
    //    "相对路径不是相对工程根目录"是这类失败的头号原因。
    let bytes = match std::fs::read(&cli.file) {
        Ok(b) => b,
        Err(e) => {
            let abs = std::path::Path::new(&cli.file)
                .canonicalize()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|_| "(该路径无法解析为绝对路径)".to_string());
            emit(
                &Diagnostic::new("E-Y1001", format!("无法读取镜像 `{}`：{e}", cli.file))
                    .field("相对路径", cli.file.clone())
                    .field("绝对路径", abs),
                cli.json,
            );
            return ExitCode::from(1);
        }
    };

    // ② 解析
    let image = match image::load_bytes(&cli.file, &bytes, &cli.opts) {
        Ok(img) => img,
        Err(f) => {
            emit(&f.to_diagnostic(), cli.json);
            return ExitCode::from(1);
        }
    };

    // ③ 落位 + 向量表 + 入口校验
    let mut mem = Memory::new(regions);
    let loaded = match image::load_into_memory(&cli.file, image, &mut mem, &cli.opts) {
        Ok(l) => l,
        Err(f) => {
            emit(&f.to_diagnostic(), cli.json);
            return ExitCode::from(1);
        }
    };

    if mode == Mode::Check {
        if cli.json {
            println!(
                "{{\"ok\":true,\"file\":\"{}\",\"format\":\"{}\",\"bytes\":{},\"segments\":{},\"initial_sp\":\"0x{:08X}\",\"reset\":\"0x{:08X}\",\"entry\":\"0x{:08X}\"}}",
                escape(&cli.file),
                loaded.image.format.name(),
                loaded.image.total_bytes,
                loaded.image.segments.len(),
                loaded.initial_sp,
                loaded.reset_vector,
                loaded.entry
            );
        } else {
            println!("检查通过：{}", cli.file);
        }
        return ExitCode::SUCCESS;
    }

    let img = &loaded.image;
    if cli.json {
        let segs: Vec<String> = img
            .segments
            .iter()
            .map(|s| format!("{{\"addr\":\"0x{:08X}\",\"len\":{}}}", s.addr, s.data.len()))
            .collect();
        println!(
            "{{\"file\":\"{}\",\"format\":\"{}\",\"bytes\":{},\"segments\":[{}],\"initial_sp\":\"0x{:08X}\",\"reset\":\"0x{:08X}\",\"entry\":\"0x{:08X}\",\"ram_pages_used\":{},\"mcu\":\"{}\"}}",
            escape(&cli.file),
            img.format.name(),
            img.total_bytes,
            segs.join(","),
            loaded.initial_sp,
            loaded.reset_vector,
            loaded.entry,
            mem.allocated_pages(),
            cli.mcu
        );
        return ExitCode::SUCCESS;
    }

    println!("镜像：{}", cli.file);
    println!("  格式        {}", img.format.name());
    println!("  数据字节    {}", img.total_bytes);
    println!("  段          {} 段", img.segments.len());
    for (i, s) in img.segments.iter().enumerate() {
        println!(
            "    [{i}] 0x{:08X}–0x{:08X}（{} 字节）",
            s.addr,
            s.addr as usize + s.data.len() - 1,
            s.data.len()
        );
    }
    println!(
        "  MCU         {}（RAM 页占用 {}）",
        cli.mcu,
        mem.allocated_pages()
    );
    println!("  初始栈顶    SP    = 0x{:08X}", loaded.initial_sp);
    println!("  复位向量    Reset = 0x{:08X}", loaded.reset_vector);
    println!(
        "  执行入口    Entry = 0x{:08X}{}",
        loaded.entry,
        if img.entry.is_some() {
            "（来自镜像记录）"
        } else {
            "（由向量表推断）"
        }
    );
    ExitCode::SUCCESS
}

fn cmd_explain(args: &[String]) -> ExitCode {
    let Some(code) = args.first() else {
        eprintln!("用法：zs explain <码>    例如 zs explain E-Y1006");
        return ExitCode::from(2);
    };
    match zs_spec::lookup(code) {
        Some(def) => {
            println!("{}  {}", def.code, def.summary);
            println!("  严重度：{}", def.severity.name());
            if !def.hint.is_empty() {
                println!("  建议：{}", def.hint);
            }
            ExitCode::SUCCESS
        }
        None => {
            eprintln!("未知诊断码：{code}");
            eprintln!("  = 码表见 docs/00-术语与错误码表.md§6；新码必须先登记再使用");
            ExitCode::from(1)
        }
    }
}

fn emit(d: &Diagnostic, json: bool) {
    if json {
        println!("{}", d.render_json());
    } else {
        eprintln!("{}", d.render_text());
    }
}

fn escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

/// `zs run <文件>`：装载并运行，输出 trace。
///
/// Y1 的运行只有两类停顿：指令预算用尽、撞到外设访问（尚无外设模型）。
/// 后者**不是失败**——它是"这条固件已经跑到需要硬件行为的地方了"。
/// **`zs xtensa <hex>`**：Xtensa（ESP8266 / LX106）核的运行入口（2026-11-16）。
///
/// stdout 是 trace JSONL（`uart_line` / `gpio` / `run_stop` / `summary`）。
fn cmd_xtensa(args: &[String]) -> ExitCode {
    let Some(file) = args.iter().find(|a| !a.starts_with("--")).cloned() else {
        eprintln!("error: `zs xtensa` 需要镜像文件参数（.hex/.bin/.elf）");
        return ExitCode::from(2);
    };
    let mut json = false;
    let mut steps: u64 = 5_000_000;
    let mut cycles: Option<u64> = None;
    let mut clock_hz: u32 = 80_000_000;
    let mut trace_out: Option<String> = None;
    let mut entry: Option<u32> = None;
    let mut uart_rx: Vec<u8> = Vec::new();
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
            "--json" => json = true,
            "--steps" => match take("--steps").and_then(|v| v.parse().ok()) {
                Some(n) => steps = n,
                None => return ExitCode::from(2),
            },
            "--cycles" => match take("--cycles").and_then(|v| v.parse().ok()) {
                Some(n) => cycles = Some(n),
                None => return ExitCode::from(2),
            },
            "--clock-hz" => match take("--clock-hz").and_then(|v| v.parse().ok()) {
                Some(n) => clock_hz = n,
                None => return ExitCode::from(2),
            },
            "--entry" => match take("--entry").and_then(|v| parse_addr(&v).ok()) {
                Some(n) => entry = Some(n),
                None => return ExitCode::from(2),
            },
            "--uart-rx" => match take("--uart-rx") {
                Some(s) => uart_rx = s.into_bytes(),
                None => return ExitCode::from(2),
            },
            "--trace-out" => match take("--trace-out") {
                Some(p) => trace_out = Some(p),
                None => return ExitCode::from(2),
            },
            _ if a.starts_with("--") => {
                eprintln!("error: 未知选项：{a}");
                return ExitCode::from(2);
            }
            _ => {}
        }
        i += 1;
    }
    let bytes = match std::fs::read(&file) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("error: 读不到镜像 {file}: {e}");
            return ExitCode::from(1);
        }
    };
    let cfg = zs_xtensa::Config {
        max_steps: steps,
        max_cycles: cycles,
        clock_hz,
        entry,
        uart_rx,
        ..zs_xtensa::Config::default()
    };
    let report = match zs_xtensa::run_hex(&file, &bytes, &cfg) {
        Ok(r) => r,
        Err(fault) => {
            eprintln!("{}", fault.render_text());
            return ExitCode::from(1);
        }
    };
    let trace = report.trace_events(clock_hz);
    let lines: Vec<String> = trace.iter().map(|e| e.to_json()).collect();
    let text = lines.join("\n");
    if let Some(path) = trace_out {
        if let Err(e) = std::fs::write(&path, format!("{text}\n")) {
            eprintln!("error: 写 trace 失败 {path}: {e}");
            return ExitCode::from(1);
        }
    }
    let stop = match report.stop {
        zs_xtensa::StopReason::Halted => "halted",
        zs_xtensa::StopReason::StepBudget => "step_budget",
        zs_xtensa::StopReason::CycleBudget => "cycle_budget",
    };
    if json {
        println!(
            "{{\"ok\":true,\"core\":\"xtensa\",\"file\":\"{}\",\"instructions\":{},\"cycles\":{},\"virtual_us\":{},\"stop\":\"{}\",\"faults\":0,\"trace\":[{}]}}",
            file,
            report.steps,
            report.clock_cycles,
            report.virtual_us(clock_hz),
            stop,
            lines.join(",")
        );
    } else {
        println!("{text}");
        eprintln!(
            "xtensa: {} 步 / {} 周期 / {} µs / stop={}",
            report.steps,
            report.clock_cycles,
            report.virtual_us(clock_hz),
            stop
        );
    }
    ExitCode::SUCCESS
}

/// **`zs riscv <file>`**：RISC-V（RV32IMC：ESP32-C3 / CH32V307）核的运行入口。
///
/// stdout 是 trace JSONL（`uart_line` / `gpio` / `pin` / `run_stop` / `summary`）。
fn cmd_riscv(args: &[String]) -> ExitCode {
    let mut file: Option<String> = None;
    let mut chip = zs_riscv::ChipProfile::Esp32C3;
    let mut json = false;
    let mut steps: u64 = 5_000_000;
    let mut cycles: Option<u64> = None;
    let mut clock_hz: Option<u32> = None;
    let mut trace_out: Option<String> = None;
    let mut entry: Option<u32> = None;
    let mut uart_rx: Vec<u8> = Vec::new();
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
            "--json" => json = true,
            "--chip" => match take("--chip") {
                Some(v) => match v.to_ascii_lowercase().as_str() {
                    "esp32c3" | "esp32-c3" => chip = zs_riscv::ChipProfile::Esp32C3,
                    "ch32v307" | "ch32v307vct6" => chip = zs_riscv::ChipProfile::Ch32V307,
                    other => {
                        eprintln!("error: 未知 RISC-V 芯片型号 `{other}`（支持 esp32c3 / ch32v307）");
                        return ExitCode::from(2);
                    }
                },
                None => return ExitCode::from(2),
            },
            "--steps" => match take("--steps").and_then(|v| v.parse().ok()) {
                Some(n) => steps = n,
                None => return ExitCode::from(2),
            },
            "--cycles" => match take("--cycles").and_then(|v| v.parse().ok()) {
                Some(n) => cycles = Some(n),
                None => return ExitCode::from(2),
            },
            "--clock-hz" => match take("--clock-hz").and_then(|v| v.parse().ok()) {
                Some(n) => clock_hz = Some(n),
                None => return ExitCode::from(2),
            },
            "--entry" => match take("--entry").and_then(|v| parse_addr(&v).ok()) {
                Some(n) => entry = Some(n),
                None => return ExitCode::from(2),
            },
            "--uart-rx" => match take("--uart-rx") {
                Some(s) => uart_rx = s.into_bytes(),
                None => return ExitCode::from(2),
            },
            "--trace-out" => match take("--trace-out") {
                Some(p) => trace_out = Some(p),
                None => return ExitCode::from(2),
            },
            _ if a.starts_with("--") => {
                eprintln!("error: 未知选项：{a}");
                return ExitCode::from(2);
            }
            _ => {
                if file.is_none() {
                    file = Some(a.to_string());
                } else {
                    eprintln!("error: 多余的位置参数：{a}");
                    return ExitCode::from(2);
                }
            }
        }
        i += 1;
    }
    let Some(file) = file else {
        eprintln!("error: `zs riscv` 需要镜像文件参数（.hex/.bin/.elf）");
        return ExitCode::from(2);
    };
    let bytes = match std::fs::read(&file) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("error: 读不到镜像 {file}: {e}");
            return ExitCode::from(1);
        }
    };
    let hz = clock_hz.unwrap_or_else(|| chip.default_clock_hz());
    let cfg = zs_riscv::Config {
        profile: chip,
        max_steps: steps,
        max_cycles: cycles,
        clock_hz: hz,
        entry,
        uart_rx,
        ..zs_riscv::Config::default()
    };
    let report = match zs_riscv::run_hex(&file, &bytes, &cfg) {
        Ok(r) => r,
        Err(fault) => {
            eprintln!("{}", fault.render_text());
            return ExitCode::from(1);
        }
    };
    let trace = report.trace_events(hz);
    let lines: Vec<String> = trace.iter().map(|e| e.to_json()).collect();
    let text = lines.join("\n");
    if let Some(path) = trace_out {
        if let Err(e) = std::fs::write(&path, format!("{text}\n")) {
            eprintln!("error: 写 trace 失败 {path}: {e}");
            return ExitCode::from(1);
        }
    }
    let stop = match report.stop {
        zs_riscv::StopReason::Halted => "halted",
        zs_riscv::StopReason::StepBudget => "step_budget",
        zs_riscv::StopReason::CycleBudget => "cycle_budget",
    };
    if json {
        println!(
            "{{\"ok\":true,\"core\":\"riscv\",\"file\":\"{}\",\"instructions\":{},\"cycles\":{},\"virtual_us\":{},\"stop\":\"{}\",\"faults\":0,\"trace\":[{}]}}",
            escape(&file),
            report.steps,
            report.clock_cycles,
            report.virtual_us(hz),
            stop,
            lines.join(",")
        );
    } else {
        println!("{text}");
        eprintln!(
            "riscv: {} 步 / {} 周期 / {} µs / stop={}",
            report.steps,
            report.clock_cycles,
            report.virtual_us(hz),
            stop
        );
    }
    ExitCode::SUCCESS
}

/// **`zs avr <hex>`**：AVR（ATmega328P）核的运行入口（2026-11-16）。
///
/// stdout 是 trace JSONL（`gpio` / `uart_line` / `run_stop` / `summary`）；`--json` 输出单对象。
fn cmd_avr(args: &[String]) -> ExitCode {
    let Some(file) = args.iter().find(|a| !a.starts_with("--")).cloned() else {
        eprintln!("error: `zs avr` 需要镜像文件参数（.hex/.bin/.elf）");
        return ExitCode::from(2);
    };
    let mut json = false;
    let mut steps: u64 = 5_000_000;
    let mut cycles: Option<u64> = None;
    let mut clock_hz: u32 = 16_000_000;
    let mut trace_out: Option<String> = None;
    let mut idle_loop = false;
    let mut uart_rx: Vec<u8> = Vec::new();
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
            "--json" => json = true,
            "--steps" => match take("--steps").and_then(|v| v.parse().ok()) {
                Some(n) => steps = n,
                None => return ExitCode::from(2),
            },
            "--cycles" => match take("--cycles").and_then(|v| v.parse().ok()) {
                Some(n) => cycles = Some(n),
                None => return ExitCode::from(2),
            },
            "--clock-hz" => match take("--clock-hz").and_then(|v| v.parse().ok()) {
                Some(n) => clock_hz = n,
                None => return ExitCode::from(2),
            },
            "--trace-out" => match take("--trace-out") {
                Some(p) => trace_out = Some(p),
                None => return ExitCode::from(2),
            },
            "--uart-rx" => match take("--uart-rx") {
                Some(v) => uart_rx = v.into_bytes(),
                None => return ExitCode::from(2),
            },
            "--idle-loop" => idle_loop = true,
            _ if a.starts_with("--") => {
                eprintln!("error: 未知选项：{a}");
                return ExitCode::from(2);
            }
            _ => {}
        }
        i += 1;
    }
    let bytes = match std::fs::read(&file) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("error: 读不到镜像 {file}: {e}");
            return ExitCode::from(1);
        }
    };
    let cfg = zs_avr::Config {
        max_steps: steps,
        max_cycles: cycles,
        clock_hz,
        uart_rx: uart_rx.clone(),
        stop_on_self_jump: !idle_loop,
        ..zs_avr::Config::default()
    };
    let report = match zs_avr::run_hex(&file, &bytes, &cfg) {
        Ok(r) => r,
        Err(fault) => {
            eprintln!("{}", fault.render_text());
            return ExitCode::from(1);
        }
    };
    let trace = report.trace_events(clock_hz);
    let lines: Vec<String> = trace.iter().map(|e| e.to_json()).collect();
    let text = lines.join("\n");
    if let Some(path) = trace_out {
        if let Err(e) = std::fs::write(&path, format!("{text}\n")) {
            eprintln!("error: 写 trace 失败 {path}: {e}");
            return ExitCode::from(1);
        }
    }
    let stop = match report.stop {
        zs_avr::StopReason::Halted => "halted",
        zs_avr::StopReason::StepBudget => "step_budget",
        zs_avr::StopReason::CycleBudget => "cycle_budget",
    };
    if json {
        println!(
            "{{\"ok\":true,\"core\":\"avr\",\"file\":\"{}\",\"instructions\":{},\"cycles\":{},\"virtual_us\":{},\"stop\":\"{}\",\"faults\":0,\"trace\":[{}]}}",
            file,
            report.steps,
            report.clock_cycles,
            report.virtual_us(clock_hz),
            stop,
            lines.join(",")
        );
    } else {
        println!("{text}");
        eprintln!(
            "avr: {} 步 / {} 周期 / {} µs / stop={}",
            report.steps,
            report.clock_cycles,
            report.virtual_us(clock_hz),
            stop
        );
    }
    ExitCode::SUCCESS
}

/// **`zs mcs51 <hex>`**：MCS-51（8051 / STC8H）核的运行入口（2026-11-16）。
///
/// 输出与其它核一致：**stdout 是 trace JSONL**（每行一个 `zs-core::run::TraceEvent`，
/// 含 `gpio` / `pwm_duty` / `uart_line` / `run_stop` / `summary`）；`--json` 时改成
/// 一个 JSON 对象（summary + trace 数组）。退出码：0 = 正常停止；1 = 故障（stderr 打诊断）。
fn cmd_mcs51(args: &[String]) -> ExitCode {
    let Some(file) = args.iter().find(|a| !a.starts_with("--")).cloned() else {
        eprintln!("error: `zs mcs51` 需要镜像文件参数（.hex/.bin/.elf）");
        return ExitCode::from(2);
    };
    let mut json = false;
    let mut steps: u64 = 2_000_000;
    let mut cycles: Option<u64> = None;
    let mut clock_hz: u32 = 24_000_000;
    let mut trace_out: Option<String> = None;
    let mut idle_loop = false;
    let mut uart_rx: Vec<u8> = Vec::new();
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
            "--json" => json = true,
            "--steps" => match take("--steps").and_then(|v| v.parse().ok()) {
                Some(n) => steps = n,
                None => return ExitCode::from(2),
            },
            "--cycles" => match take("--cycles").and_then(|v| v.parse().ok()) {
                Some(n) => cycles = Some(n),
                None => return ExitCode::from(2),
            },
            "--clock-hz" => match take("--clock-hz").and_then(|v| v.parse().ok()) {
                Some(n) => clock_hz = n,
                None => return ExitCode::from(2),
            },
            "--trace-out" => match take("--trace-out") {
                Some(p) => trace_out = Some(p),
                None => return ExitCode::from(2),
            },
            // 中断驱动固件的 `loop {}` 是一条 `SJMP $`：不把它当停机，继续烧周期。
            "--idle-loop" => idle_loop = true,
            // 外部世界往 UART1 发字节（按 FIFO 装进 SBUF 并置 RI；固件轮询 console.read）。
            "--uart-rx" => match take("--uart-rx") {
                Some(v) => uart_rx = v.into_bytes(),
                None => return ExitCode::from(2),
            },
            _ if a.starts_with("--") => {
                eprintln!("error: 未知选项：{a}");
                return ExitCode::from(2);
            }
            _ => {}
        }
        i += 1;
    }

    let bytes = match std::fs::read(&file) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("error: 读不到镜像 {file}: {e}");
            return ExitCode::from(1);
        }
    };
    let cfg = zs_mcs51::Config {
        max_steps: steps,
        max_cycles: cycles,
        clock_hz,
        uart_rx: uart_rx.clone(),
        stop_on_self_jump: !idle_loop,
        ..zs_mcs51::Config::default()
    };
    let report = match zs_mcs51::run_hex(&file, &bytes, &cfg) {
        Ok(r) => r,
        Err(fault) => {
            eprintln!("{}", fault.render_text());
            return ExitCode::from(1);
        }
    };
    let trace = report.trace_events(clock_hz);
    let lines: Vec<String> = trace.iter().map(|e| e.to_json()).collect();
    let text = lines.join("\n");
    if let Some(path) = trace_out {
        if let Err(e) = std::fs::write(&path, format!("{text}\n")) {
            eprintln!("error: 写 trace 失败 {path}: {e}");
            return ExitCode::from(1);
        }
    }
    let stop = match report.stop {
        zs_mcs51::StopReason::Halted => "halted",
        zs_mcs51::StopReason::StepBudget => "step_budget",
        zs_mcs51::StopReason::CycleBudget => "cycle_budget",
    };
    if json {
        println!(
            "{{\"ok\":true,\"core\":\"mcs51\",\"file\":\"{}\",\"instructions\":{},\"cycles\":{},\"virtual_us\":{},\"stop\":\"{}\",\"faults\":0,\"trace\":[{}]}}",
            file,
            report.steps,
            report.clock_cycles,
            report.virtual_us(clock_hz),
            stop,
            lines.join(",")
        );
    } else {
        println!("{text}");
        eprintln!(
            "mcs51: {} 步 / {} 周期 / {} µs / stop={}",
            report.steps,
            report.clock_cycles,
            report.virtual_us(clock_hz),
            stop
        );
    }
    ExitCode::SUCCESS
}

fn cmd_run(args: &[String]) -> ExitCode {
    let file = match args.iter().find(|a| !a.starts_with("--")) {
        Some(f) => f.clone(),
        None => {
            eprintln!("error: 缺少镜像文件参数\n");
            eprint!("{USAGE}");
            return ExitCode::from(2);
        }
    };

    let mut cfg = RunConfig::default();
    let mut json = false;
    let mut trace_path: Option<String> = None;
    let mut snap_out: Option<String> = None;
    let mut snap_in: Option<String> = None;
    let mut uart_rx: Option<String> = None;
    let mut inject_at: Option<String> = None;
    let mut spi_slave: Option<Vec<u8>> = None;
    let mut i2c_slave: Option<(u8, Vec<u8>)> = None;

    let mut i = 0;
    while i < args.len() {
        let a = args[i].clone();
        // 每个分支统一返回 Result<(), String>，错误路径在循环外统一处理。
        let r: Result<(), String> = (|| {
            let val = |i: usize, what: &str| -> Result<String, String> {
                args.get(i + 1)
                    .cloned()
                    .ok_or_else(|| format!("{what} 需要一个值"))
            };
            match a.as_str() {
                "--json" => json = true,
                "--mcu" => cfg.mcu = val(i, "--mcu")?,
                "--budget" => {
                    cfg.budget = val(i, "--budget")?
                        .parse()
                        .map_err(|_| "--budget 需要整数".to_string())?
                }
                "--ticks-us" => {
                    cfg.max_virtual_us = Some(
                        val(i, "--ticks-us")?
                            .parse()
                            .map_err(|_| "--ticks-us 需要整数".to_string())?,
                    )
                }
                "--seed" => {
                    cfg.seed = val(i, "--seed")?
                        .parse()
                        .map_err(|_| "--seed 需要整数".to_string())?
                }
                "--trace" => trace_path = Some(val(i, "--trace")?),
                "--snapshot-out" => snap_out = Some(val(i, "--snapshot-out")?),
                "--snapshot-in" => snap_in = Some(val(i, "--snapshot-in")?),
                "--inject-uart-rx" => uart_rx = Some(val(i, "--inject-uart-rx")?),
                "--inject-at" => inject_at = Some(val(i, "--inject-at")?),
                "--inject-spi-slave" => {
                    spi_slave = Some(parse_byte_list(&val(i, "--inject-spi-slave")?)?)
                }
                "--inject-i2c-slave" => {
                    let spec = val(i, "--inject-i2c-slave")?;
                    let (addr_s, list) = spec.split_once(':').ok_or_else(|| {
                        "--inject-i2c-slave 需要 `地址:字节列表`（如 118:0x60,0xD0）".to_string()
                    })?;
                    let addr: u8 = addr_s
                        .trim()
                        .parse()
                        .map_err(|_| format!("--inject-i2c-slave 的地址无效：{addr_s}"))?;
                    i2c_slave = Some((addr, parse_byte_list(list)?));
                }
                "--format" => {
                    let v = val(i, "--format")?;
                    cfg.load.format = Some(match v.as_str() {
                        "intel_hex" | "hex" => ImageFormat::IntelHex,
                        "srec" | "s19" => ImageFormat::Srec,
                        "raw_bin" | "bin" => ImageFormat::RawBin,
                        "elf" => ImageFormat::Elf,
                        other => {
                            return Err(format!(
                            "--format 取值非法：{other}（可用 intel_hex / srec / raw_bin / elf）"
                        ))
                        }
                    });
                    i += 1;
                }
                "--load-address" => {
                    cfg.load.load_address = Some(parse_addr(&val(i, "--load-address")?)?);
                    i += 1;
                }
                "--entry" => {
                    cfg.load.entry = Some(parse_addr(&val(i, "--entry")?)?);
                    i += 1;
                }
                _ if a.starts_with("--") => return Err(format!("未知选项：{a}")),
                _ => {}
            }
            Ok(())
        })();
        if let Err(m) = r {
            return usage_error(&m);
        }
        i += 1;
    }

    let bytes = match std::fs::read(&file) {
        Ok(b) => b,
        Err(e) => {
            emit(
                &Diagnostic::new("E-Y1001", format!("无法读取镜像 `{file}`：{e}"))
                    .field("相对路径", file.clone()),
                json,
            );
            return ExitCode::from(1);
        }
    };

    // 单条 UART RX 注入（调试用）：`--inject-uart-rx "hello\r\n" [--inject-at 1ms]`
    if let Some(text) = &uart_rx {
        let at_us = inject_at
            .as_deref()
            .and_then(crate::case::parse_duration_us)
            .unwrap_or(0);
        cfg.injections.push(zs_core::run::Injection::UartRx {
            port: 1,
            text: text.clone(),
            at_us,
        });
    }

    // 从机脚本（调试用）：`--inject-spi-slave "239,64,23"` / `--inject-i2c-slave "118:0x60,0xD0"`
    let at_us = inject_at
        .as_deref()
        .and_then(crate::case::parse_duration_us)
        .unwrap_or(0);
    if let Some(reads) = &spi_slave {
        cfg.injections.push(zs_core::run::Injection::SpiSlave {
            port: 1,
            reads: reads.clone(),
            at_us,
        });
    }
    if let Some((addr, reads)) = &i2c_slave {
        cfg.injections.push(zs_core::run::Injection::I2cSlave {
            port: 1,
            addr: *addr,
            reads: reads.clone(),
            at_us,
        });
    }

    // 断点续跑：读入快照（校验在 zs-core 里做，不匹配就显式失败）
    let snap = match &snap_in {
        None => None,
        Some(path) => match std::fs::read(path) {
            Ok(raw) => match zs_core::snapshot::MachineSnapshot::from_bytes(&raw) {
                Ok(s) => Some(s),
                Err(e) => {
                    eprintln!("error: 快照 {} 无法读取：{e}", path);
                    return ExitCode::from(2);
                }
            },
            Err(e) => {
                eprintln!("error: 读取快照 {} 失败：{e}", path);
                return ExitCode::from(2);
            }
        },
    };

    let out = match run_image_snap(&file, &bytes, &cfg, None, snap.as_ref()) {
        Ok(o) => o,
        Err(f) => {
            emit(&f.to_diagnostic(), json);
            return ExitCode::from(1);
        }
    };
    let report = out.report;

    if let Some(path) = &snap_out {
        match std::fs::write(path, out.snapshot.to_bytes()) {
            Ok(()) => println!(
                "已写出机器快照：{path}（t={} µs，{} 条指令）",
                out.snapshot.time.now_us, out.snapshot.cpu.instructions
            ),
            Err(e) => {
                eprintln!("error: 写快照 {path} 失败：{e}");
                return ExitCode::from(2);
            }
        }
    }

    if let Some(path) = &trace_path {
        if let Some(dir) = std::path::Path::new(path).parent() {
            if !dir.as_os_str().is_empty() {
                let _ = std::fs::create_dir_all(dir);
            }
        }
        if let Err(e) = std::fs::write(path, report.trace_text()) {
            eprintln!("error: 写入 trace 失败（{path}）：{e}");
            return ExitCode::from(2);
        }
    }

    if json {
        println!(
            "{{\"ok\":{},\"file\":\"{}\",\"reason\":\"{}\",\"instructions\":{},\"cycles\":{},\"virtual_us\":{},\"entry\":\"0x{:08X}\",\"trace_lines\":{}}}",
            !report.outcome.is_error(),
            escape(&file),
            report.outcome.reason(),
            report.instructions,
            report.cycles,
            report.virtual_us,
            report.entry,
            report.trace.len()
        );
    } else {
        println!("运行：{file}");
        println!(
            "  镜像        {}（{} 字节）",
            report.image_format, report.image_bytes
        );
        println!("  入口        Entry = 0x{:08X}", report.entry);
        println!("  初始栈顶    SP    = 0x{:08X}", report.initial_sp);
        println!("  时钟        {} Hz", report.clock_hz);
        println!(
            "  执行        {} 条指令 / {} 周期 / {} µs 虚拟时间",
            report.instructions, report.cycles, report.virtual_us
        );
        println!("  停止原因    {}", report.outcome.reason());
        match &report.outcome {
            RunOutcome::Fault(f) => eprintln!("{}", f.render_text()),
            RunOutcome::Peripheral { addr, write } => match write {
                Some(v) => {
                    println!("              外设写 0x{addr:08X} = 0x{v:08X}（该地址尚未建模）")
                }
                None => println!("              外设读 0x{addr:08X}（该地址尚未建模）"),
            },
            _ => {}
        }
        if let Some(p) = &trace_path {
            println!("  trace       {p}（{} 行）", report.trace.len());
        }
        if report.outcome.is_error() {
            return ExitCode::from(1);
        }
    }
    ExitCode::SUCCESS
}

fn usage_error(msg: &str) -> ExitCode {
    eprintln!("error: {msg}\n");
    eprint!("{USAGE}");
    ExitCode::from(2)
}

/// `zs trace <文件>` / `zs trace diff <a> <b>`。
///
/// 为什么 trace 要有专门的子命令：回归的本质是**两次运行的 trace 相同**。
/// 因此"看 trace"和"比 trace"必须是一等操作，而不是让人用 `diff` 拼。
/// `zs snap show <文件>`：把机器快照的内容打出来。
///
/// 快照本体是**版本化二进制**（20 KiB RAM 用文本存会膨胀一倍，且要手写 ~40 个字段
/// 的 JSON 序列化，漏一个就是静默不一致）。可审计性由这个命令兑现：
/// 人可以直接看到 mcu / 时间 / PC / SP / 标志 / RAM 非零字节数 / 外设计数。
fn cmd_snap(args: &[String]) -> ExitCode {
    let Some(sub) = args.first().map(String::as_str) else {
        eprintln!("用法：zs snap show <快照文件>");
        return ExitCode::from(2);
    };
    if sub != "show" {
        eprintln!("error: 未知子命令 `{sub}`（只有 `show`）");
        return ExitCode::from(2);
    }
    let Some(path) = args.get(1) else {
        eprintln!("用法：zs snap show <快照文件>");
        return ExitCode::from(2);
    };
    let raw = match std::fs::read(path) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("error: 读取 {path} 失败：{e}");
            return ExitCode::from(2);
        }
    };
    match zs_core::snapshot::MachineSnapshot::from_bytes(&raw) {
        Ok(s) => {
            print!("{}", s.describe());
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("error: {path} 不是可用的机器快照：{e}");
            ExitCode::from(2)
        }
    }
}

fn cmd_trace(args: &[String]) -> ExitCode {
    match args.first().map(String::as_str) {
        Some("diff") => {
            let (Some(a), Some(b)) = (args.get(1), args.get(2)) else {
                eprintln!("用法：zs trace diff <a.jsonl> <b.jsonl>");
                return ExitCode::from(2);
            };
            let (ta, tb) = match (std::fs::read_to_string(a), std::fs::read_to_string(b)) {
                (Ok(x), Ok(y)) => (x, y),
                (Err(e), _) => {
                    eprintln!("error: 无法读取 {a}：{e}");
                    return ExitCode::from(2);
                }
                (_, Err(e)) => {
                    eprintln!("error: 无法读取 {b}：{e}");
                    return ExitCode::from(2);
                }
            };
            if ta == tb {
                println!("trace 一致：{a} == {b}（逐字节）");
                return ExitCode::SUCCESS;
            }
            // 报"第几条开始不同"——只说"不一致"等于没报（docs/13§3.4）
            let la: Vec<&str> = ta.lines().collect();
            let lb: Vec<&str> = tb.lines().collect();
            let mut first = None;
            for i in 0..la.len().max(lb.len()) {
                let x = la.get(i).copied().unwrap_or("<缺行>");
                let y = lb.get(i).copied().unwrap_or("<缺行>");
                if x != y {
                    first = Some((i, x.to_string(), y.to_string()));
                    break;
                }
            }
            match first {
                Some((i, x, y)) => {
                    eprintln!("trace 不一致：第 {} 条事件开始不同", i + 1);
                    eprintln!("  {a}: {x}");
                    eprintln!("  {b}: {y}");
                }
                None => eprintln!("trace 行数不同：{} vs {}", la.len(), lb.len()),
            }
            ExitCode::from(1)
        }
        Some(path) if !path.starts_with("--") => {
            let text = match std::fs::read_to_string(path) {
                Ok(t) => t,
                Err(e) => {
                    eprintln!("error: 无法读取 {path}：{e}");
                    return ExitCode::from(2);
                }
            };
            let mut n = 0usize;
            for (i, line) in text.lines().enumerate() {
                if line.trim().is_empty() {
                    continue;
                }
                n += 1;
                // 只做轻量摘要：不做完整 JSON 解析（trace 是契约，形状稳定）
                let kind = line
                    .split("\"kind\":\"")
                    .nth(1)
                    .and_then(|s| s.split('"').next())
                    .unwrap_or("?");
                let t_us = line
                    .split("\"t_us\":")
                    .nth(1)
                    .and_then(|s| s.split(&[',', '}'][..]).next())
                    .unwrap_or("?");
                println!("{:>4}  t_us={:<8} {}", i + 1, t_us, kind);
            }
            println!("共 {n} 条事件：{path}");
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!("用法：zs trace <文件.jsonl> ｜ zs trace diff <a> <b>");
            ExitCode::from(2)
        }
    }
}
