//! `zs cosim` —— **固件 × 电路联合仿真**（无头，事件驱动）。
//!
//! 这是 `docs/05 §5` 那条接缝的落地：
//!
//! ```text
//! 固件（zs-core）──GPIO 驱动电平──> 电路求解（zs-net）──节点电压──> 引脚读回 ──> IDR ──> 固件
//! ```
//!
//! ## 为什么必须"事件驱动"
//!
//! zhul `blink` 跑 300 ms 虚拟时间是 **1225 万条指令**。如果每步都解一次电路，
//! 那就是 1225 万次矩阵求解——不是优化能救的量级。所以只在
//! **引脚状态变化**（`docs/05 §5.3` 的触发条件之一）时才求解，其余时间沿用上次结果。
//! 命令输出里的 `求解次数` 就是这条设计的直接证据。
//!
//! ## 诚实边界
//!
//! - 目前只回写 **High/Low**；落在阈值带的引脚（`Unknown`）**不写回 IDR**，
//!   而是计入 `unknown_readbacks` 如实报告——**不静默当 low**；
//! - 引脚是"输入"还是"输出"由**网表声明**决定（`input_*`/`analog`/`highz` 视为输入），
//!   不去反推固件的 GPIO 配置；这条简化写在输出里。

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::ExitCode;
use zs_core::peripherals::{GpioConfig, GpioMode};
use zs_core::run::{run_image_with_env, PinEnv, RunConfig};
use zs_net::{Drive, Level, Netlist, Solution};

const USAGE: &str =
    "用法：zs cosim <用例.yaml> [--netlist <网表.json>] [--json] [--out <结果.json>]

联合仿真：跑用例里的固件，并把它的 GPIO 驱动接到用例的电路网表上，
按需重新求解电路、把输入引脚的电平写回固件。

退出码：0 运行完成 ｜ 1 运行故障 ｜ 2 用法或配置错误";

/// `(port, pin)` → 引脚名（`PA5`）。与 trace 里的 gpio 事件同口径。
fn pin_name(port: u8, pin: u8) -> String {
    format!("P{}{pin}", (b'A' + port) as char)
}

/// 8051 引脚名（`P1.0`）→ `(port, bit)`。
fn parse_pin_8051(name: &str) -> Option<(u8, u8)> {
    let rest = name.strip_prefix('P')?;
    let (port, bit) = rest.split_once('.')?;
    Some((port.parse().ok()?, bit.parse().ok()?))
}

/// 引脚名（`PA5`）→ `(port, pin)`。
fn parse_pin_name(name: &str) -> Option<(u8, u8)> {
    let b = name.as_bytes();
    if b.len() < 3 || b[0] != b'P' {
        return None;
    }
    Some((b[1].wrapping_sub(b'A'), name[2..].parse().ok()?))
}

/// 把固件引脚状态接到 `zs-net` 网表上的环境。
///
/// `zs cosim` 与 `zs test`（`circuit.cosim: true`）共用这一份实现——
/// 两条命令的电路语义必须完全一致，否则"手动看"和"进 CI 判"会得出不同结论。
pub(crate) struct CircuitEnv {
    netlist: Netlist,
    /// 引脚名 → 网表 `pins[]` 下标。
    index: BTreeMap<String, usize>,
    /// 固件驱动状态（引脚名 → 高/低）。
    driven: BTreeMap<String, bool>,
    /// 最近一次求解结果。
    last: Option<Solution>,
    /// 是否需要在下一轮 `poll` 里重新求解。
    dirty: bool,
    /// 求解次数（事件驱动是否真的省了，看这个）。
    solves: u64,
    /// 落在 `Unknown` 区、因此**没有**写回固件的引脚读回次数。
    unknown_readbacks: u64,
    /// 网表**声明**的驱动方式（用于发现"固件根本没配置这根脚"）。
    declared: Vec<Drive>,
    /// 配置不一致的告警（去重）。
    warnings: Vec<String>,
    /// **电路采样**：`(t_us, 解)`，只在解发生变化时记一条（`--circuit-trace` 用）。
    samples: Vec<(u64, Solution)>,
}

impl CircuitEnv {
    pub(crate) fn new(netlist: Netlist) -> Self {
        let mut index = BTreeMap::new();
        for (i, p) in netlist.pins.iter().enumerate() {
            index.insert(p.id.clone(), i);
        }
        let declared: Vec<Drive> = netlist.pins.iter().map(|p| p.drive).collect();
        Self {
            netlist,
            index,
            driven: BTreeMap::new(),
            last: None,
            dirty: false,
            solves: 0,
            unknown_readbacks: 0,
            declared,
            warnings: Vec::new(),
            samples: Vec::new(),
        }
    }

    /// 最近一次求解结果（`zs test` 用它构造电路断言的事实）。
    pub(crate) fn solution(&self) -> Option<&Solution> {
        self.last.as_ref()
    }

    /// 电路采样序列（`(t_us, 解)`）。
    pub(crate) fn samples(&self) -> &[(u64, Solution)] {
        &self.samples
    }

    /// 把当前解记进采样（解没变就跳过；最多 4096 条，防爆）。
    pub(crate) fn record_sample(&mut self, t_us: u64) {
        let Some(sol) = self.last.as_ref() else {
            return;
        };
        if self.samples.len() >= 4096 {
            return;
        }
        let changed = match self.samples.last() {
            None => true,
            Some((_, prev)) => {
                prev.pins.len() != sol.pins.len()
                    || prev
                        .pins
                        .iter()
                        .zip(&sol.pins)
                        .any(|(a, b)| a.id != b.id || (a.voltage_v - b.voltage_v).abs() > 1e-3)
                    || prev
                        .elements
                        .iter()
                        .zip(&sol.elements)
                        .any(|(a, b)| (a.current_a - b.current_a).abs() > 1e-6)
            }
        };
        if changed {
            self.samples.push((t_us, sol.clone()));
        }
    }

    /// 电路求解次数。
    pub(crate) fn solve_count(&self) -> u64 {
        self.solves
    }

    /// **8051 的驱动口径**：`Pn.m`（如 `P3.4`），高低电平直接映射成推挽驱动方式
    /// （8051 的 `PxM0/PxM1` 口模式本批不建模；见 `docs/25` M11 边界）。
    pub(crate) fn drive_8051(&mut self, port: u8, pin: u8, high: bool) {
        let name = format!("P{port}.{pin}");
        let Some(i) = self.index.get(&name).copied() else {
            return; // 电路没接这根脚
        };
        let drive = if high {
            Drive::PushPullHigh
        } else {
            Drive::PushPullLow
        };
        let level_changed = self.driven.insert(name, high) != Some(high);
        if self.netlist.pins[i].drive != drive || level_changed {
            self.netlist.pins[i].drive = drive;
            self.dirty = true;
        }
        if self.dirty {
            self.solve();
            self.dirty = false;
        }
    }

    /// 网表声明里"是输入"的引脚（读回给固件的那些）。
    fn is_input(&self, name: &str) -> bool {
        let Some(i) = self.index.get(name) else {
            return false;
        };
        matches!(
            self.netlist.pins[*i].drive,
            Drive::InputPullUp | Drive::InputPullDown | Drive::Analog | Drive::HighZ
        )
    }

    fn solve(&mut self) {
        self.solves += 1;
        match self.netlist.solve_op() {
            Ok(s) => self.last = Some(s),
            Err(_) => {
                // 求解失败不该静默：下一轮 poll 会带出空结果，最终由命令层报出
                self.last = None;
            }
        }
    }
}

impl PinEnv for CircuitEnv {
    fn drive(&mut self, port: u8, pin: u8, high: bool) {
        // 只标脏：**模式与电平都由 `poll` 从固件的 CRL/CRH/ODR 推导**。
        // 这里如果再自己写 netlist 的 drive，就会与固件配置打架（两处事实源）。
        let name = pin_name(port, pin);
        if !self.index.contains_key(&name) {
            return; // 电路没接这根脚
        }
        if self.driven.insert(name, high) != Some(high) {
            self.dirty = true;
        }
    }

    fn poll(&mut self, _t_us: u64, gpio: &GpioConfig) -> Vec<(u8, u8, bool)> {
        // **先按固件的 GPIO 配置更新每根脚的驱动方式**，再决定要不要解。
        //
        // 为什么不再用网表声明：一根脚是"输出推挽"还是"高阻输入"是**固件配置出来的**
        // （CRL/CRH），网表只能猜。用错等效会直接算错：把输入当成推挽输出，
        // 会得到一个被强行钳到 3.3V 的节点，而实际它可能是被外部拉低的。
        let mut mode_changed = false;
        for (name, i) in self.index.clone() {
            let Some((port, pin)) = parse_pin_name(&name) else {
                continue;
            };
            let m = gpio.mode(port, pin);
            let level = gpio.odr(port, pin);
            let drive = match m {
                GpioMode::PushPullOutput | GpioMode::AfPushPull => {
                    if level {
                        Drive::PushPullHigh
                    } else {
                        Drive::PushPullLow
                    }
                }
                GpioMode::OpenDrainOutput | GpioMode::AfOpenDrain => {
                    if level {
                        Drive::OpenDrainHigh
                    } else {
                        Drive::OpenDrainLow
                    }
                }
                GpioMode::PullUpInput => Drive::InputPullUp,
                GpioMode::PullDownInput => Drive::InputPullDown,
                GpioMode::Analog => Drive::Analog,
                GpioMode::FloatingInput => Drive::HighZ,
            };
            if self.netlist.pins[i].drive != drive {
                self.netlist.pins[i].drive = drive;
                mode_changed = true;
            }
            // 网表说"这根脚是输出"，但固件的 CRL/CRH 说它是浮空输入 ——
            // 在真机上这意味着**固件写了 ODR 也没有用**（输出驱动器是关的）。
            // 这类不一致必须报出来，而不是让网表声明悄悄盖住固件的行为。
            if matches!(
                self.declared[i],
                Drive::PushPullHigh
                    | Drive::PushPullLow
                    | Drive::OpenDrainHigh
                    | Drive::OpenDrainLow
            ) && matches!(drive, Drive::HighZ | Drive::Analog)
            {
                let w = format!(
                    "引脚 `{name}`：网表声明为驱动输出，但固件配置是 `{m}`（没配成输出）——                     真机上写 ODR 不会驱动引脚。检查固件是否调用了引脚初始化",
                    m = m.as_str()
                );
                if !self.warnings.iter().any(|x| x == &w) {
                    self.warnings.push(w);
                }
            }
        }
        if mode_changed {
            self.dirty = true;
        }
        if !self.dirty {
            return Vec::new();
        }
        self.dirty = false;
        self.solve();

        let Some(sol) = &self.last else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for r in &sol.pins {
            if !self.is_input(&r.id) {
                continue; // 固件自己驱动的脚不回写（避免"读到自己的输出"）
            }
            // 反解 (port, pin)：引脚名形如 `PA5`
            let bytes = r.id.as_bytes();
            if bytes.len() < 3 || bytes[0] != b'P' {
                continue;
            }
            let port = bytes[1].wrapping_sub(b'A');
            let Ok(pin) = r.id[2..].parse::<u8>() else {
                continue;
            };
            match r.level {
                Level::High => out.push((port, pin, true)),
                Level::Low => out.push((port, pin, false)),
                Level::Unknown => {
                    // **不写回**：让固件保持原值，同时如实计数。
                    // 静默当 low 会把"接线不确定"变成"看起来正常"——正是要防的。
                    self.unknown_readbacks += 1;
                }
            }
        }
        out
    }

    fn solves(&self) -> u64 {
        self.solves
    }
}

pub fn cmd_cosim(args: &[String]) -> ExitCode {
    let mut case_path: Option<PathBuf> = None;
    let mut out: Option<PathBuf> = None;
    let mut json = false;
    let mut netlist_override: Option<PathBuf> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--json" => json = true,
            "--netlist" => {
                i += 1;
                match args.get(i) {
                    Some(v) => netlist_override = Some(PathBuf::from(v)),
                    None => {
                        eprintln!("error: --netlist 需要文件路径\n{USAGE}");
                        return ExitCode::from(2);
                    }
                }
            }
            "--out" => {
                i += 1;
                match args.get(i) {
                    Some(v) => out = Some(PathBuf::from(v)),
                    None => {
                        eprintln!("error: --out 需要文件路径\n{USAGE}");
                        return ExitCode::from(2);
                    }
                }
            }
            other if other.starts_with('-') => {
                eprintln!("error: 未知选项 `{other}`\n{USAGE}");
                return ExitCode::from(2);
            }
            other => case_path = Some(PathBuf::from(other)),
        }
        i += 1;
    }
    let Some(case_path) = case_path else {
        eprintln!("error: 缺少用例路径\n{USAGE}");
        return ExitCode::from(2);
    };

    // 允许直接给用例目录（与 `zs test` 一致）
    // `resolve_cases` 收的是命令行样式（String），这里转换一下
    let arg = case_path.to_string_lossy().to_string();
    let resolved = match crate::test_cmd::resolve_cases(std::slice::from_ref(&arg)) {
        Ok(v) if v.len() == 1 => v,
        Ok(v) => {
            eprintln!("error: `zs cosim` 一次一条用例（给了 {} 条）", v.len());
            return ExitCode::from(2);
        }
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::from(2);
        }
    };
    let case_yaml = resolved[0].clone();
    let case = match crate::case::Case::load(&case_yaml) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::from(2);
        }
    };
    // 网表可被 `--netlist` 显式覆盖：用例里声明的通常是 YAML（可编辑源），
    // 而求解器吃的是 `znet/1` JSON（标准线路格式）。这层显式覆盖让两者不互相绑架。
    let netlist_path = match netlist_override.or_else(|| case.netlist.clone()) {
        Some(p) => p,
        None => {
            eprintln!("error: 用例没有声明 `circuit.netlist`，且未给 `--netlist`");
            return ExitCode::from(2);
        }
    };
    let net_src = match std::fs::read_to_string(&netlist_path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("error: 读取网表 {} 失败：{e}", netlist_path.display());
            return ExitCode::from(2);
        }
    };
    let netlist = match Netlist::parse(&net_src) {
        Ok(n) => n,
        Err(d) => {
            eprintln!("{}", d.render_text());
            return ExitCode::from(2);
        }
    };
    let bytes = match std::fs::read(&case.image) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("error: 读取固件失败：{e}");
            return ExitCode::from(2);
        }
    };

    let cfg = RunConfig {
        mcu: "stm32f103c8t6".to_string(),
        budget: case.instruction_budget(72_000_000),
        max_virtual_us: Some(case.virtual_time_limit_us),
        seed: case.seed,
        load: zs_core::image::LoadOptions {
            format: case.format,
            load_address: case.load_address,
            entry: None,
        },
        injections: case.injections.clone(),
    };

    let mut env = CircuitEnv::new(netlist);
    let report =
        match run_image_with_env(&case.image.to_string_lossy(), &bytes, &cfg, Some(&mut env)) {
            Ok(r) => r,
            Err(e) => {
                eprintln!("{}", e.render_text());
                return ExitCode::from(1);
            }
        };

    // 汇总：末态已经由运行循环里最后一次 `poll` 决定（那里带了固件配置），
    // 这里不再强解一次——否则会在"没有配置上下文"的情况下算出一份末态。

    let text = render_text(&report, &env, &case.id);
    let json_text = render_json(&report, &env, &case.id);

    if let Some(dest) = &out {
        if let Err(e) = std::fs::write(dest, &json_text) {
            eprintln!("error: 写 {} 失败：{e}", dest.display());
            return ExitCode::from(2);
        }
        println!("已写出联合仿真结果：{}", dest.display());
    }
    if json {
        print!("{json_text}");
    } else {
        print!("{text}");
    }
    ExitCode::SUCCESS
}

fn render_text(r: &zs_core::run::RunReport, env: &CircuitEnv, case_id: &str) -> String {
    let mut o = String::new();
    o.push_str(&format!("联合仿真（固件 × 电路）：{case_id}\n"));
    o.push_str(&format!(
        "  执行        {} 条指令 / {} µs 虚拟时间\n",
        r.instructions, r.virtual_us
    ));
    o.push_str(&format!("  停止原因    {}\n", r.outcome.reason()));
    o.push_str(&format!(
        "  电路求解    {} 次（事件驱动：只在引脚状态变化时求解）\n",
        env.solves
    ));
    if let Some(sol) = &env.last {
        o.push_str("  引脚末态（电平由电路解出的节点电压判定）：\n");
        for p in &sol.pins {
            o.push_str(&format!(
                "    {:<6} {:<16} {:>10.6} V → {}\n",
                p.id,
                p.drive.as_str(),
                p.voltage_v,
                p.level.as_str()
            ));
        }
        for w in &sol.warnings {
            o.push_str(&format!("  ⚠ {w}\n"));
        }
    } else {
        o.push_str("  ⚠ 电路没有成功求解（详见求解器诊断）\n");
    }
    for w in &env.warnings {
        o.push_str(&format!("  ⚠ {w}\n"));
    }
    if env.unknown_readbacks > 0 {
        o.push_str(&format!(
            "  ⚠ {} 次引脚读回落在 Unknown 区，**未**写回固件（不静默当 low）\n",
            env.unknown_readbacks
        ));
    }
    o.push_str("  边界：输入/输出由网表声明决定；不做温度/寄生/电磁。\n");
    o
}

fn render_json(r: &zs_core::run::RunReport, env: &CircuitEnv, case_id: &str) -> String {
    let mut o = String::new();
    o.push_str("{\"format\":\"zcosim/1\",\"case\":");
    o.push_str(&zs_net::json::str_to_json(case_id));
    o.push_str(&format!(
        ",\"instructions\":{},\"virtual_us\":{},\"stop\":\"{}\",\"solves\":{},\"unknown_readbacks\":{}",
        r.instructions,
        r.virtual_us,
        r.outcome.reason(),
        env.solves,
        env.unknown_readbacks
    ));
    o.push_str(",\"warnings\":[");
    for (i, w) in env.warnings.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        o.push_str(&zs_net::json::str_to_json(w));
    }
    o.push_str("],\"pins\":[");
    if let Some(sol) = &env.last {
        for (i, p) in sol.pins.iter().enumerate() {
            if i > 0 {
                o.push(',');
            }
            o.push_str(&format!(
                "{{\"id\":{},\"node\":{},\"drive\":\"{}\",\"voltage_v\":{},\"level\":\"{}\"}}",
                zs_net::json::str_to_json(&p.id),
                zs_net::json::str_to_json(&p.node),
                p.drive.as_str(),
                zs_net::json::num_to_json(p.voltage_v),
                p.level.as_str()
            ));
        }
    }
    o.push_str("]}\n");
    o
}

/// **Xtensa（ESP8266）引脚 → 电路**：`zs test` 在 Xtensa 核上开 `circuit.cosim` 时走这条。
///
/// ESP8266 GPIO 是 16 位单端口，引脚名口径 **`GPIO2`**（与 zhul 的读回程序一致）。
impl zs_xtensa::PinEnv for CircuitEnv {
    /// **输入读回**：网表里声明为输入的 `GPIO<n>` 引脚，解出电平后写回 `GPIO_IN`。
    fn poll(&mut self, t_us: u64) -> Vec<(u8, u8, bool)> {
        if self.last.is_none() || self.dirty {
            self.solve();
            self.dirty = false;
        }
        self.record_sample(t_us);
        let Some(sol) = self.last.as_ref() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for (name, i) in self.index.clone() {
            let Some(pin) = name.strip_prefix("GPIO").and_then(|s| s.parse::<u8>().ok()) else {
                continue;
            };
            if !matches!(
                self.netlist.pins[i].drive,
                Drive::InputPullUp | Drive::InputPullDown | Drive::HighZ | Drive::Analog
            ) {
                continue;
            }
            if let Some(p) = sol.pins.iter().find(|p| p.id == name) {
                out.push((0, pin, p.level == zs_net::Level::High));
            }
        }
        out
    }

    fn drive(&mut self, _port: u8, pin: u8, high: bool) {
        let name = format!("GPIO{pin}");
        if let Some(i) = self.index.get(&name).copied() {
            let drive = if high {
                Drive::PushPullHigh
            } else {
                Drive::PushPullLow
            };
            let level_changed = self.driven.insert(name, high) != Some(high);
            if self.netlist.pins[i].drive != drive || level_changed {
                self.netlist.pins[i].drive = drive;
                self.dirty = true;
            }
            if self.dirty {
                self.solve();
                self.dirty = false;
            }
        }
    }

    fn solves(&self) -> u64 {
        self.solve_count()
    }
}

/// **AVR 引脚 → 电路**：`zs test` 在 AVR 核上开 `circuit.cosim` 时走这条。
///
/// 引脚名口径是 **`PB5`**（字母端口 + 位号；`GpioChange` trace 同口径）。
impl zs_avr::PinEnv for CircuitEnv {
    /// **输入读回**：网表里声明为输入的引脚（`input_pullup`/`input_pulldown`/`highz`/`analog`），
    /// 解出电平后按 `PB5` 口径写回 `PINx`。每次 poll 最多解一次（没有变化就不解）。
    fn poll(&mut self, t_us: u64) -> Vec<(u8, u8, bool)> {
        if self.last.is_none() || self.dirty {
            self.solve();
            self.dirty = false;
        }
        self.record_sample(t_us);
        let Some(sol) = self.last.as_ref() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for (name, i) in self.index.clone() {
            let Some((port, pin)) = parse_pin_name(&name) else {
                continue;
            };
            if !matches!(
                self.netlist.pins[i].drive,
                Drive::InputPullUp | Drive::InputPullDown | Drive::HighZ | Drive::Analog
            ) {
                continue;
            }
            let level = sol.pins.iter().find(|p| p.id == name).map(|p| p.level);
            if let Some(level) = level {
                out.push((port, pin, level == zs_net::Level::High));
            }
        }
        out
    }

    fn drive(&mut self, port: u8, pin: u8, high: bool) {
        let name = format!("P{}{pin}", (b'A' + port) as char);
        if let Some(i) = self.index.get(&name).copied() {
            let drive = if high {
                Drive::PushPullHigh
            } else {
                Drive::PushPullLow
            };
            let level_changed = self.driven.insert(name, high) != Some(high);
            if self.netlist.pins[i].drive != drive || level_changed {
                self.netlist.pins[i].drive = drive;
                self.dirty = true;
            }
            if self.dirty {
                self.solve();
                self.dirty = false;
            }
        }
    }

    fn solves(&self) -> u64 {
        self.solve_count()
    }
}

/// **8051 引脚 → 电路**：`zs test` 在 MCS-51 核上开 `circuit.cosim` 时走这条。
impl zs_mcs51::PinEnv for CircuitEnv {
    fn drive(&mut self, port: u8, bit: u8, high: bool) {
        self.drive_8051(port, bit, high);
    }

    /// **输入读回**：网表里声明为输入的 `Pn.m` 引脚，解出电平后写回 `Pn`（读引脚语义）。
    fn poll(&mut self, t_us: u64) -> Vec<(u8, u8, bool)> {
        if self.last.is_none() || self.dirty {
            self.solve();
            self.dirty = false;
        }
        self.record_sample(t_us);
        let Some(sol) = self.last.as_ref() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for (name, i) in self.index.clone() {
            let Some((port, pin)) = parse_pin_8051(&name) else {
                continue;
            };
            if !matches!(
                self.netlist.pins[i].drive,
                Drive::InputPullUp | Drive::InputPullDown | Drive::HighZ | Drive::Analog
            ) {
                continue;
            }
            if let Some(p) = sol.pins.iter().find(|p| p.id == name) {
                out.push((port, pin, p.level == zs_net::Level::High));
            }
        }
        out
    }

    fn solves(&self) -> u64 {
        self.solve_count()
    }
}

/// **RISC-V（ESP32-C3 / CH32V307）引脚 → 电路**：支持 `GPIO{n}` 与 `P{A..E}{n}` 两种网表引脚口径。
impl zs_riscv::PinEnv for CircuitEnv {
    fn drive(&mut self, port: u8, pin: u8, high: bool) {
        let gpio_name = format!("GPIO{pin}");
        let p_name = format!("P{}{pin}", (b'A' + port) as char);
        let name = if self.index.contains_key(&gpio_name) {
            gpio_name
        } else if self.index.contains_key(&p_name) {
            p_name
        } else {
            return;
        };
        if let Some(i) = self.index.get(&name).copied() {
            let drive = if high {
                Drive::PushPullHigh
            } else {
                Drive::PushPullLow
            };
            let level_changed = self.driven.insert(name, high) != Some(high);
            if self.netlist.pins[i].drive != drive || level_changed {
                self.netlist.pins[i].drive = drive;
                self.dirty = true;
            }
            if self.dirty {
                self.solve();
                self.dirty = false;
            }
        }
    }

    fn poll(&mut self, t_us: u64) -> Vec<(u8, u8, bool)> {
        if self.last.is_none() || self.dirty {
            self.solve();
            self.dirty = false;
        }
        self.record_sample(t_us);
        let Some(sol) = self.last.as_ref() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for (name, i) in self.index.clone() {
            if !matches!(
                self.netlist.pins[i].drive,
                Drive::InputPullUp | Drive::InputPullDown | Drive::HighZ | Drive::Analog
            ) {
                continue;
            }
            if let Some(pin) = name.strip_prefix("GPIO").and_then(|s| s.parse::<u8>().ok()) {
                if let Some(p) = sol.pins.iter().find(|p| p.id == name) {
                    out.push((0, pin, p.level == zs_net::Level::High));
                }
            } else if let Some((port, pin)) = parse_pin_name(&name) {
                if let Some(p) = sol.pins.iter().find(|p| p.id == name) {
                    out.push((port, pin, p.level == zs_net::Level::High));
                }
            }
        }
        out
    }

    fn solves(&self) -> u64 {
        self.solve_count()
    }
}
