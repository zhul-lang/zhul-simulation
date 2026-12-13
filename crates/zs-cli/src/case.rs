//! E2E 用例的装载、断言求值与判定。
//!
//! 设计依据：[`docs/15-元器件与仿真测试规范.md`](../../../docs/15-元器件与仿真测试规范.md)、
//! [`docs/19-固件E2E测试分类.md`](../../../docs/19-固件E2E测试分类.md)。
//!
//! # 这里做的事
//!
//! ```text
//! case.yaml ──▶ Case ──▶ run_image ──▶ RunFacts ──▶ 逐条断言 ──▶ Verdict
//!                          ▲                          ▲
//!                          └── run.virtual_time_limit ─┘
//!                                     assert.zs.yaml ───┘
//! ```
//!
//! # 三条刻意的设计约定
//!
//! 1. **未实现的断言类型算失败，不算跳过**。用例写了 `voltage_range` 而引擎不支持，
//!    结论必须是"没通过"，而不是"通过（未检查）"——否则用例会变成一张空头支票。
//! 2. **求值时机必须写在用例里**。`pin_state` 的"高阻"在复位后与运行结束时**含义完全不同**，
//!    所以用例要用 `through: "<事件>"` 明确说清；没写就按"运行结束"求值，
//!    并在报告里把求值时机显式打出来，让读报告的人能看出差别。
//! 3. **负向用例是一等公民**。镜像在装载阶段被拒时没有一次运行，
//!    但"非法向量表必须报错且不得继续执行"同样要被断言，所以事实层与 `RunReport` 解耦。

use std::fmt;
use std::path::{Path, PathBuf};

use zs_core::run::{RunReport, TraceEvent};

use crate::yaml::{self, Yaml};

/// zhul-simulation会产生的事件种类。用例引用了表外的名字**必须报错**，
/// 否则断言会变成"永远失败却看不出原因"。
const KNOWN_EVENT_KINDS: &[&str] = &[
    "image_loaded",
    "diagnostic",
    "mcu_reset",
    "gpio",
    "pin",
    "pwm_duty",
    "adc_sample",
    "uart_line",
    "spi",
    "i2c",
    "injection",
    "run_stop",
    "summary",
];

// ── 用例模型 ───────────────────────────────────────────────────────────────

/// 一条 E2E 用例。
#[derive(Debug, Clone)]
pub struct Case {
    pub id: String,
    pub intent: String,
    /// 固件镜像的绝对路径。
    pub image: PathBuf,
    pub sha256: Option<String>,
    /// 显式镜像格式（裸 BIN 必须给，否则装载器无从判定）。
    pub format: Option<zs_core::image::ImageFormat>,
    /// 裸 BIN 的加载地址。
    pub load_address: Option<u32>,
    /// 虚拟时间上限（µs）。
    pub virtual_time_limit_us: u64,
    pub seed: u64,
    /// 断言文件（绝对路径）。
    pub assert_file: PathBuf,
    /// 固化期望 trace（存在则比对）。
    pub expect_trace: Option<PathBuf>,
    /// 环境注入（`inject[]`）：决定"这次跑在什么环境下"。
    pub injections: Vec<zs_core::run::Injection>,
    /// 电路网表绝对路径（`circuit.netlist`）。可视化画版图要用它。
    pub netlist: Option<PathBuf>,
    /// **入口覆盖**（`run.entry`，可选）：HEX 没有入口字段的核（Xtensa）用它；
    /// 形如 `"0x40100010"` 或十进制。
    pub entry: Option<u32>,
    /// **UART1 接收数据**（`run.uart_rx`，可选）：MCS-51 路径把它作为"外部世界发来的字节"。
    pub uart_rx: Option<String>,
    /// 目标 MCU 型号（`circuit.config.mcu.model`）：**决定用哪个执行核**
    /// （`st.stm32f103c8t6` ⇒ ARMv7-M；`stc/stc8h8k64u` ⇒ MCS-51）。
    pub mcu_model: String,
    /// 系统时钟（`circuit.config.mcu.clock_hz`）。
    pub clock_hz: u32,
    /// 是否做**固件 × 电路联合仿真**（`circuit.cosim: true`）。
    ///
    /// 显式开关而不是"看网表后缀自动判断"：跑不跑电路求解会改变用例的语义
    /// （例如引脚电平从"固件写的值"变成"解出来的值"），不该靠猜测。
    pub cosim: bool,
}

impl Case {
    /// 从 `case.yaml` 装载。缺字段就报错——**不猜默认值**。
    pub fn load(case_yaml: &Path) -> Result<Case, String> {
        let dir = case_yaml
            .parent()
            .ok_or_else(|| format!("{} 没有父目录", case_yaml.display()))?
            .to_path_buf();
        let src = std::fs::read_to_string(case_yaml)
            .map_err(|e| format!("读取 {} 失败：{e}", case_yaml.display()))?;
        let doc = yaml::parse(&src).map_err(|e| format!("{}：{e}", case_yaml.display()))?;

        let need = |path: &str| -> Result<String, String> {
            doc.path(path)
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .ok_or_else(|| {
                    format!(
                        "{}：缺少必填字段 `{path}`（不猜默认值）",
                        case_yaml.display()
                    )
                })
        };

        let id = need("case.id")?;
        let intent = doc
            .path("case.intent")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let mcu_model = need("circuit.config.mcu.model")?;
        let clock_hz = doc
            .path("circuit.config.mcu.clock_hz")
            .and_then(|v| v.as_i64())
            .ok_or_else(|| format!("{}：缺少必填字段 `circuit.config.mcu.clock_hz`（整数，不猜默认值）", case_yaml.display()))?
            as u32;
        let image_rel = need("firmware.image")?;
        let assert_rel = need("expect.assert")?;
        let limit = need("run.virtual_time_limit")?;
        let virtual_time_limit_us =
            parse_duration_us(&limit).ok_or_else(|| format!("无法解析时间上限 {limit:?}"))?;
        let seed = doc.path("run.seed").and_then(|v| v.as_i64()).unwrap_or(0) as u64;
        let uart_rx = doc
            .path("run.uart_rx")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        let entry = doc
            .path("run.entry")
            .and_then(|v| v.as_str())
            .map(|s| {
                let t = s.trim();
                let hex = t.trim_start_matches("0x").trim_start_matches("0X");
                u32::from_str_radix(hex, 16).or_else(|_| t.parse::<u32>())
            })
            .transpose()
            .map_err(|_| format!("{}: run.entry 无法解析", case_yaml.display()))?;

        // 裸二进制必须显式声明格式与加载地址：装载器不接受"猜"。
        let format = match doc.path("firmware.format").and_then(|v| v.as_str()) {
            None => None,
            Some("intel_hex") => Some(zs_core::image::ImageFormat::IntelHex),
            Some("srec") => Some(zs_core::image::ImageFormat::Srec),
            Some("raw_bin") => Some(zs_core::image::ImageFormat::RawBin),
            Some("elf") => Some(zs_core::image::ImageFormat::Elf),
            Some(other) => {
                return Err(format!(
                    "firmware.format 非法：{other:?}（应为 intel_hex / srec / raw_bin / elf）"
                ))
            }
        };
        let load_address = match doc.path("firmware.load_address").and_then(|v| v.as_str()) {
            None => None,
            Some(s) => {
                Some(parse_u32(s).ok_or_else(|| format!("firmware.load_address 无法解析：{s:?}"))?)
            }
        };
        if format == Some(zs_core::image::ImageFormat::RawBin) && load_address.is_none() {
            return Err(format!(
                "{}：裸二进制（raw_bin）必须同时给出 `firmware.load_address`",
                case_yaml.display()
            ));
        }

        let image = dir.join(&image_rel);
        if !image.exists() {
            return Err(format!("固件镜像不存在：{}", image.display()));
        }
        let assert_file = dir.join(&assert_rel);
        if !assert_file.exists() {
            return Err(format!("断言文件不存在：{}", assert_file.display()));
        }
        let expect_trace = doc
            .path("expect.trace")
            .and_then(|v| v.as_str())
            .map(|s| dir.join(s))
            .filter(|p| p.exists());

        let injections = parse_injections(&doc, case_yaml)?;
        let case_dir = case_yaml.parent().unwrap_or(Path::new("."));
        let netlist = doc
            .path("circuit.netlist")
            .and_then(|v| v.as_str())
            .map(|s| case_dir.join(s));
        let cosim = doc
            .path("circuit.cosim")
            .and_then(|v| match v {
                crate::yaml::Yaml::Bool(b) => Some(*b),
                crate::yaml::Yaml::Str(s) => Some(s == "true"),
                _ => None,
            })
            .unwrap_or(false);

        Ok(Case {
            id,
            intent,
            image,
            sha256: doc
                .path("firmware.sha256")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
            format,
            load_address,
            virtual_time_limit_us,
            seed,
            assert_file,
            expect_trace,
            injections,
            netlist,
            entry,
            uart_rx,
            mcu_model,
            clock_hz,
            cosim,
        })
    }

    /// 指令预算：由时间上限推出来，作为"挂死"的第二道闸。
    ///
    /// **直接用周期数当上限**：`exec::cycle_cost` 对任何指令都 ≥ 1 周期，
    /// 所以"指令数 ≤ 周期数"恒成立——用它作闸门永远不会比时间上限先触发，
    /// 也就不会把"时间到了"误报成"预算用尽"。
    ///
    /// 曾经按"2 周期/指令"估算（`cycles/2`），而真实固件实测约 1.76 周期/指令，
    /// 于是 300ms 的用例在 288ms 处就撞上预算，`run_stop.reason` 从
    /// `virtual_time_limit` 变成 `instruction_budget`，断言随之误判。
    pub fn instruction_budget(&self, clock_hz: u32) -> u64 {
        let cycles = (clock_hz as u64 / 1_000_000) * self.virtual_time_limit_us;
        cycles + 1_000_000
    }
}

/// 芯片中断名 → IRQ 号（STM32F103 的 NVIC 编号）。
///
/// **只列zhul-simulation建模/验证过的**；名字不在表里就报错——不猜。
/// 依据：RM0008 的中断向量表。
fn irq_number(name: &str) -> Option<u32> {
    Some(match name.trim().to_ascii_uppercase().as_str() {
        "EXTI0" => 6,
        "EXTI1" => 7,
        "EXTI2" => 8,
        "EXTI3" => 9,
        "EXTI4" => 10,
        "ADC1_2" => 18,
        "EXTI9_5" => 23,
        "TIM2" => 28,
        "TIM3" => 29,
        "TIM4" => 30,
        "I2C1_EV" => 31,
        "I2C2_EV" => 33,
        "SPI1" => 35,
        "SPI2" => 36,
        "USART1" => 37,
        "USART2" => 38,
        "USART3" => 39,
        "EXTI15_10" => 40,
        _ => return None,
    })
}

/// 解析用例的 `inject[]`（格式见 [docs/19§5.1](docs/19-固件E2E测试分类.md)）。
fn parse_injections(doc: &Yaml, case_yaml: &Path) -> Result<Vec<zs_core::run::Injection>, String> {
    use zs_core::run::Injection;
    let mut out = Vec::new();
    let Some(list) = doc.get("inject").and_then(|v| v.as_seq()) else {
        return Ok(out);
    };
    for (i, item) in list.iter().enumerate() {
        let kind = item
            .get("kind")
            .and_then(|v| v.as_str())
            .ok_or_else(|| format!("{}：inject[{i}] 缺少 `kind`", case_yaml.display()))?;
        match kind {
            "irq" => {
                let name = item
                    .get("name")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| format!("inject[{i}]（irq）缺少 `name`"))?;
                let irq = irq_number(name).ok_or_else(|| {
                    format!("inject[{i}]：未知中断名 `{name}`——zhul-simulation只认已验证过的那些（不猜编号）")
                })?;
                let period = item
                    .get("period")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| format!("inject[{i}]（irq）缺少 `period`"))?;
                let period_us = parse_duration_us(period)
                    .ok_or_else(|| format!("inject[{i}]：无法解析 period {period:?}"))?;
                let phase_us = item
                    .get("phase")
                    .and_then(|v| v.as_str())
                    .and_then(parse_duration_us)
                    .unwrap_or(period_us);
                let count = item.get("count").and_then(|v| v.as_i64()).map(|c| c as u32);
                out.push(Injection::Irq {
                    name: name.to_string(),
                    irq,
                    phase_us,
                    period_us,
                    count,
                });
            }
            "adc.value" => {
                let series: Vec<u16> = item
                    .get("series")
                    .and_then(|v| v.as_seq())
                    .ok_or_else(|| format!("inject[{i}]（adc.value）缺少 `series`"))?
                    .iter()
                    .map(|v| v.as_i64().unwrap_or(0) as u16)
                    .collect();
                if series.is_empty() {
                    return Err(format!("inject[{i}]（adc.value）：`series` 不能为空"));
                }
                out.push(Injection::Analog { series });
            }
            "uart.rx" => {
                let port = item.get("port").and_then(|v| v.as_i64()).unwrap_or(1) as u8;
                let text = item
                    .get("text")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| format!("inject[{i}]（uart.rx）缺少 `text`（设备要回的字节）"))?
                    .to_string();
                // `at` 可选：设备"从什么时候开始应答"。默认 0（立即）。
                // **有外设初始化的固件通常要设**（初始化会清外设状态、可能吃掉字节）。
                let at_us = item
                    .get("at")
                    .and_then(|v| v.as_str())
                    .and_then(parse_duration_us)
                    .unwrap_or(0);
                out.push(Injection::UartRx {
                    port,
                    text: unescape_text(&text),
                    at_us,
                });
            }
            "i2c.slave" => {
                let port = item.get("port").and_then(|v| v.as_i64()).unwrap_or(1) as u8;
                // `addr` 允许写成整数（`0x68` 会被 YAML 解析成 104）或字符串（`"0x68"`）
                let addr = item
                    .get("addr")
                    .and_then(|v| match v {
                        crate::yaml::Yaml::Int(n) => u32::try_from(*n).ok(),
                        _ => parse_u32(v.as_str().unwrap_or("")),
                    })
                    .ok_or_else(|| format!("inject[{i}]（i2c.slave）缺少 `addr`（如 0x68）"))?;
                let reads = item
                    .get("reads")
                    .and_then(|v| v.as_seq())
                    .map(|s| {
                        s.iter()
                            .map(|x| yaml_byte(x).unwrap_or(0))
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default();
                let at_us = item
                    .get("at")
                    .and_then(|v| v.as_str())
                    .and_then(parse_duration_us)
                    .unwrap_or(0);
                out.push(Injection::I2cSlave {
                    port,
                    addr: addr as u8,
                    reads,
                    at_us,
                });
            }
            "spi.slave" => {
                let port = item.get("port").and_then(|v| v.as_i64()).unwrap_or(1) as u8;
                let reads = item
                    .get("reads")
                    .and_then(|v| v.as_seq())
                    .map(|s| {
                        s.iter()
                            .map(|x| yaml_byte(x).unwrap_or(0))
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default();
                let at_us = item
                    .get("at")
                    .and_then(|v| v.as_str())
                    .and_then(parse_duration_us)
                    .unwrap_or(0);
                out.push(Injection::SpiSlave { port, reads, at_us });
            }
            other => {
                // 注入点是闭集（docs/19§5.1）。表外的必须报错，不能静默忽略——
                // 静默忽略会让"我以为注入了环境"变成一条假绿的用例。
                return Err(format!(
                    "inject[{i}]：注入种类 `{other}` 尚未实现（闭集见 docs/19§5.1）"
                ));
            }
        }
    }
    Ok(out)
}

/// 还原双引号字符串里的转义（`\r` `\n` `\t` `\\`）。
///
/// 为什么注入文本要单独处理：YAML 的**双引号**字符串按规范应当处理转义，
/// 而本仓库的 YAML 解析器只做了"引号配平"，值仍是原文——
/// 于是 `text: "hello\r\n"` 会变成 11 个字面字符（反斜杠都算上），
/// 固件等不到 CRLF，注入就"看起来没生效"。
/// 这里只在注入文本上还原（其它字段的原文语义不受影响）。
fn unescape_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('r') => out.push('\r'),
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('\\') => out.push('\\'),
            Some('0') => out.push('\0'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

/// 把 YAML 标量当成一个字节：接受整数（`104`）或字符串（`"0x68"` / `"104"`）。
///
/// 为什么不改全局 YAML 解析：`load_address`/`size` 等字段是按**字符串**读的，
/// 把 `0x…` 全局解析成整数会让它们静默取不到值（实测弄挂过两条既有用例）。
fn yaml_byte(v: &crate::yaml::Yaml) -> Option<u8> {
    match v {
        crate::yaml::Yaml::Int(n) => u8::try_from(*n).ok(),
        _ => {
            let s = v.as_str()?.trim();
            let r = if let Some(h) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
                u8::from_str_radix(h, 16)
            } else {
                s.parse::<u8>()
            };
            r.ok()
        }
    }
}

/// 解析 `0x…` 或十进制的 32 位地址。
pub fn parse_u32(s: &str) -> Option<u32> {
    let s = s.trim();
    match s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        Some(hex) => u32::from_str_radix(hex, 16).ok(),
        None => s.parse().ok(),
    }
}

/// 解析 `10ms` / `100us` / `1s` / `500ns` 这类时长。
pub fn parse_duration_us(s: &str) -> Option<u64> {
    let s = s.trim();
    // 纯数字当微秒（`--from 0` 这种边界值很常见；要求写 `0us` 只会让人踩坑）
    if !s.is_empty() && s.chars().all(|c| c.is_ascii_digit() || c == '.') {
        return s.parse::<f64>().ok().map(|v| v.round() as u64);
    }
    let split = s.find(|c: char| !c.is_ascii_digit() && c != '.')?;
    let (num, unit) = s.split_at(split);
    let v: f64 = num.parse().ok()?;
    let mult = match unit.trim() {
        "ns" => 1e-3,
        "us" | "µs" => 1.0,
        "ms" => 1e3,
        "s" => 1e6,
        _ => return None,
    };
    Some((v * mult).round() as u64)
}

// ── 断言模型 ───────────────────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub enum Assertion {
    EventSequence {
        sequence: Vec<String>,
        note: Option<String>,
    },
    TimeInterval {
        expected: String,
        min: f64,
        max: f64,
        tolerance: f64,
        note: Option<String>,
        required_on_device: bool,
    },
    PinState {
        pin: String,
        expected: String,
        through: Option<String>,
        within: Option<String>,
        note: Option<String>,
    },
    Note {
        #[allow(dead_code)] // 保留原文：报告里可展开，断言求值不依赖它
        text: String,
    },
    /// **电路引脚**的电学状态（联合仿真）：电平与/或电压范围。
    ///
    /// 与 `pin_state` 的区别：`pin_state` 断言的是**固件写出的电平序列**（GPIO 事件），
    /// 这里断言的是**电路解出来的引脚电平**（可能因外部负载而不等于固件的意图，
    /// 也可能是 `unknown`）。
    PinElectrical {
        pin: String,
        level: Option<String>,
        min_v: Option<f64>,
        max_v: Option<f64>,
        note: Option<String>,
    },
    /// **电路节点电压**范围。
    NodeVoltage {
        node: String,
        min: f64,
        max: f64,
        tolerance: f64,
        note: Option<String>,
    },
    /// **元件的观测量**（电流 / 电压 / LED 亮度）。
    ///
    /// 这是"从引脚电平升级到电气行为"的落点：可以写 `led.brightness > 0.3`，
    /// 而不必退回去看 GPIO 是高还是低。
    Observable {
        id: String,
        field: String,
        min: Option<f64>,
        max: Option<f64>,
        note: Option<String>,
    },
    /// 用例写了、引擎还不支持的类型。**求值时算失败**（见模块头约定 1）。
    Unsupported { atype: String, note: Option<String> },
}

impl Assertion {
    pub fn kind(&self) -> &str {
        match self {
            Assertion::EventSequence { .. } => "event_sequence",
            Assertion::TimeInterval { .. } => "time_interval",
            Assertion::PinState { .. } => "pin_state",
            Assertion::PinElectrical { .. } => "pin_electrical",
            Assertion::NodeVoltage { .. } => "node_voltage",
            Assertion::Observable { .. } => "observable",
            Assertion::Note { .. } => "note",
            Assertion::Unsupported { atype, .. } => atype,
        }
    }

    fn note(&self) -> Option<&str> {
        match self {
            Assertion::EventSequence { note, .. }
            | Assertion::TimeInterval { note, .. }
            | Assertion::PinState { note, .. }
            | Assertion::PinElectrical { note, .. }
            | Assertion::NodeVoltage { note, .. }
            | Assertion::Observable { note, .. }
            | Assertion::Unsupported { note, .. } => note.as_deref(),
            Assertion::Note { .. } => None,
        }
    }

    fn required_on_device(&self) -> bool {
        matches!(
            self,
            Assertion::TimeInterval {
                required_on_device: true,
                ..
            }
        )
    }
}

/// 取 `min` / `max` / `tolerance`（都必填）。
fn range_of(a: &crate::yaml::Yaml, kind: &str) -> Result<(f64, f64, f64), String> {
    let min = a
        .get("min")
        .and_then(|v| v.as_f64())
        .ok_or_else(|| format!("{kind} 缺少数值 `min`"))?;
    let max = a
        .get("max")
        .and_then(|v| v.as_f64())
        .ok_or_else(|| format!("{kind} 缺少数值 `max`"))?;
    let tolerance = a.get("tolerance").and_then(|v| v.as_f64()).unwrap_or(0.0);
    Ok((min, max, tolerance))
}

/// 取可选的 `min` / `max`（至少给一个）。
fn optional_range_of(
    a: &crate::yaml::Yaml,
    kind: &str,
) -> Result<(Option<f64>, Option<f64>), String> {
    let lo = a.get("min").and_then(|v| v.as_f64());
    let hi = a.get("max").and_then(|v| v.as_f64());
    if lo.is_none() && hi.is_none() {
        return Err(format!("{kind} 至少要给 `min` 或 `max` 之一"));
    }
    Ok((lo, hi))
}

/// 装载断言文件。
///
/// E2E 用例的断言是**顶层键**（`assertions:`）；组件级 circuit-test 才放在 `test.` 下。
/// 两种都接受，与 `tools/check-spec.py` 的实际校验口径保持一致。
pub fn load_assertions(path: &Path) -> Result<(String, Vec<Assertion>), String> {
    let src =
        std::fs::read_to_string(path).map_err(|e| format!("读取 {} 失败：{e}", path.display()))?;
    let doc = yaml::parse(&src).map_err(|e| format!("{}：{e}", path.display()))?;
    let id = doc
        .path("test.id")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let list = doc
        .get("assertions")
        .or_else(|| doc.path("test.assertions"))
        .and_then(|v| v.as_seq())
        .ok_or_else(|| format!("{}：缺少顶层 `assertions`", path.display()))?;

    let mut out = Vec::new();
    for (i, a) in list.iter().enumerate() {
        let atype = a
            .get("type")
            .and_then(|v| v.as_str())
            .ok_or_else(|| format!("{}：第 {} 条断言缺少 `type`", path.display(), i + 1))?;
        let note = a
            .get("note")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        let item = match atype {
            "event_sequence" => {
                let seq = a
                    .get("sequence")
                    .and_then(|v| v.as_str_seq())
                    .ok_or_else(|| "event_sequence 缺少 `sequence`".to_string())?
                    .into_iter()
                    .map(|s| s.to_string())
                    .collect();
                Assertion::EventSequence {
                    sequence: seq,
                    note,
                }
            }
            "time_interval" => {
                let expected = a
                    .get("expected")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| "time_interval 缺少 `expected`".to_string())?
                    .to_string();
                Assertion::TimeInterval {
                    expected,
                    min: a.get("min").and_then(|v| v.as_f64()).unwrap_or(0.0),
                    max: a.get("max").and_then(|v| v.as_f64()).unwrap_or(f64::MAX),
                    tolerance: a.get("tolerance").and_then(|v| v.as_f64()).unwrap_or(0.0),
                    note,
                    required_on_device: a
                        .get("required_on_device")
                        .map(|v| matches!(v, Yaml::Bool(true)))
                        .unwrap_or(false),
                }
            }
            "pin_state" => Assertion::PinState {
                pin: a
                    .get("pin")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| "pin_state 缺少 `pin`".to_string())?
                    .to_string(),
                expected: a
                    .get("expected")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| "pin_state 缺少 `expected`".to_string())?
                    .to_string(),
                through: a.get("through").and_then(|v| v.as_str()).map(String::from),
                within: a.get("within").and_then(|v| v.as_str()).map(String::from),
                note,
            },
            "pin_electrical" => Assertion::PinElectrical {
                pin: a
                    .get("pin")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| "pin_electrical 缺少 `pin`".to_string())?
                    .to_string(),
                level: a.get("level").and_then(|v| v.as_str()).map(String::from),
                min_v: a.get("min_v").and_then(|v| v.as_f64()),
                max_v: a.get("max_v").and_then(|v| v.as_f64()),
                note,
            },
            "node_voltage" => {
                let (min, max, tolerance) = range_of(a, "node_voltage")?;
                Assertion::NodeVoltage {
                    node: a
                        .get("node")
                        .and_then(|v| v.as_str())
                        .ok_or_else(|| "node_voltage 缺少 `node`".to_string())?
                        .to_string(),
                    min,
                    max,
                    tolerance,
                    note,
                }
            }
            "observable" => {
                let (lo, hi) = optional_range_of(a, "observable")?;
                Assertion::Observable {
                    id: a
                        .get("id")
                        .and_then(|v| v.as_str())
                        .ok_or_else(|| "observable 缺少 `id`（元件 id）".to_string())?
                        .to_string(),
                    field: a
                        .get("field")
                        .and_then(|v| v.as_str())
                        .ok_or_else(|| {
                            "observable 缺少 `field`（voltage_v / current_a / brightness）"
                                .to_string()
                        })?
                        .to_string(),
                    min: lo,
                    max: hi,
                    note,
                }
            }
            "note" => Assertion::Note {
                text: a
                    .get("text")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
            },
            other => Assertion::Unsupported {
                atype: other.to_string(),
                note,
            },
        };
        out.push(item);
    }
    Ok((id, out))
}

// ── 断言事实 ───────────────────────────────────────────────────────────────

/// 引脚电平。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PinLevel {
    High,
    Low,
    HighZ,
}

impl fmt::Display for PinLevel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            PinLevel::High => "high",
            PinLevel::Low => "low",
            PinLevel::HighZ => "high_z",
        })
    }
}

/// 电路求解结果（联合仿真时可用）。
///
/// 这是"断言电路观测量"的数据来源：引脚电平、节点电压、元件电流与**LED 亮度**。
/// 全部来自 `zs-net` 的求解结果，不是从固件的写入意图推断的。
#[derive(Debug, Clone, Default)]
pub struct CircuitFacts {
    /// 引脚名 → `(电压, 电平字符串)`；电平可能是 `unknown`。
    pub pins: std::collections::BTreeMap<String, (f64, String)>,
    /// 节点名 → 电压。
    pub nodes: std::collections::BTreeMap<String, f64>,
    /// 元件 id → `(电压, 电流, 亮度)`。
    pub elements: std::collections::BTreeMap<String, (f64, f64, Option<f64>)>,
}

/// 断言要看的事实。
///
/// **刻意不直接依赖 `RunReport`**：负向用例（镜像在装载阶段就被拒）根本没有一次运行，
/// 但它同样需要被断言。所以事实被抽成这一个结构，两个来源都能构造它。
#[derive(Debug, Clone, Default)]
pub struct RunFacts {
    /// 事件：`(种类, 时间µs, 可匹配载荷)`。
    ///
    /// 载荷是为了支持 `event_sequence` 里的**限定名**：
    /// `"diagnostic:E-Y1006"` 表示"必须出现一条诊断，且码是 E-Y1006"。
    /// 这样"必须报某个错误码"就不需要新增断言类型——断言类型是闭集（docs/15§2）。
    pub events: Vec<(&'static str, u64, String)>,
    /// GPIO 电平变化：`(t_us, port, pin, high)`。
    pub gpio: Vec<(u64, u8, u8, bool)>,
    /// 诊断码（装载被拒时由 `load_rejected` 填入；报告与 JSON 输出会用到）。
    #[allow(dead_code)]
    pub diagnostics: Vec<String>,
    pub instructions: u64,
    pub virtual_us: u64,
    pub stop_reason: String,
    /// 电路观测量（只在 `circuit.cosim: true` 的用例里有）。
    pub circuit: Option<CircuitFacts>,
}

impl RunFacts {
    pub fn from_report(report: &RunReport) -> Self {
        Self::from_trace(&report.trace, report.instructions, report.virtual_us)
    }

    /// **从统一 trace 事件构造事实**（8051 等其它核共用同一套断言）：
    /// 事件种类/标签口径与 [`Self::from_report`] 完全一致（`pin`/`gpio`/`uart_line`/…）。
    pub fn from_trace(trace: &[zs_core::run::TraceEvent], instructions: u64, virtual_us: u64) -> Self {
        let mut f = RunFacts {
            instructions,
            virtual_us,
            ..RunFacts::default()
        };
        for e in trace {
            match e {
                TraceEvent::ImageLoaded { t_us, .. } => {
                    f.events.push(("image_loaded", *t_us, String::new()))
                }
                TraceEvent::McuReset { t_us, .. } => {
                    f.events.push(("mcu_reset", *t_us, String::new()))
                }
                TraceEvent::UartLine {
                    t_us, port, text, ..
                } => {
                    // 载荷 = "端口:行内容"，于是断言可以写
                    //   sequence: ["uart_line:USART1:板级就绪"]
                    // 或者只按内容匹配 "uart_line:板级就绪"（限定名按子串匹配）。
                    f.events
                        .push(("uart_line", *t_us, format!("{port}:{text}")));
                }
                TraceEvent::Pin {
                    t_us,
                    port,
                    pin,
                    high,
                } => {
                    // 8051：`pin:P3.4=high`（数字端口，避免与 STM32 的 `PA5` 混）。
                    let label = format!(
                        "P{port}.{pin}={}",
                        if *high { "high" } else { "low" }
                    );
                    f.events.push(("pin", *t_us, label));
                }
                TraceEvent::GpioChange {
                    t_us,
                    port,
                    pin,
                    high,
                } => {
                    // 标签必须**带引脚号**：`PA5=high`。
                    // 写成 `PA=high`（漏掉号）会让限定名 `gpio:PA5=high` 永远匹配不上——
                    // 而断言只会报"缺少该事件"，看起来像仿真没产生事件。
                    let label = format!(
                        "P{}{}={}",
                        (b'A' + *port) as char,
                        pin,
                        if *high { "high" } else { "low" }
                    );
                    f.events.push(("gpio", *t_us, label));
                    f.gpio.push((*t_us, *port, *pin, *high));
                }
                TraceEvent::RunStop {
                    t_us,
                    reason,
                    detail,
                    ..
                } => {
                    f.events
                        .push(("run_stop", *t_us, format!("{reason} {detail}")));
                    f.stop_reason = reason.clone();
                }
                TraceEvent::PwmDuty {
                    t_us,
                    timer,
                    channel,
                    compare,
                    period,
                } => {
                    let pct = if *period > 0 {
                        (*compare as u64 * 100 / *period as u64) as u32
                    } else {
                        0
                    };
                    f.events
                        .push(("pwm_duty", *t_us, format!("{timer}:ch{channel}={pct}%")));
                }
                TraceEvent::AdcSample {
                    t_us,
                    channel,
                    value,
                } => {
                    f.events
                        .push(("adc_sample", *t_us, format!("ch{channel}={value}")));
                }
                TraceEvent::SpiXfer {
                    t_us,
                    port,
                    mosi,
                    miso,
                } => {
                    // 载荷 = "端口:MOSI→MISO"，断言写 `spi:1:9F->FF` 或只匹配片段
                    f.events
                        .push(("spi", *t_us, format!("{port}:{mosi:02X}->{miso:02X}")));
                }
                TraceEvent::I2cXfer {
                    t_us,
                    port,
                    addr,
                    reading,
                    byte,
                    ack,
                } => {
                    f.events.push((
                        "i2c",
                        *t_us,
                        format!(
                            "{port}:{addr:02X}:{}:{byte:02X}{}",
                            if *reading { "r" } else { "w" },
                            if *ack { "" } else { ":nack" }
                        ),
                    ));
                }
                TraceEvent::Injection { t_us, what } => {
                    f.events.push(("injection", *t_us, what.clone()))
                }
                // 位级 SCL/SDA 跳变只供波形查看；用例断言以字节级 `i2c` 事件为准
                TraceEvent::I2cLine { .. } | TraceEvent::PinMode { .. } => {}
                TraceEvent::Summary { t_us, .. } => {
                    f.events.push(("summary", *t_us, String::new()))
                }
            }
        }
        if f.stop_reason.is_empty() {
            f.stop_reason = "unknown".to_string();
        }
        f
    }

    /// 装载阶段就被拒绝：没有执行任何指令，但事件序列与诊断码必须可断言。
    pub fn load_rejected(code: &str, message: &str) -> Self {
        RunFacts {
            events: vec![
                ("image_loaded", 0, String::new()),
                ("diagnostic", 0, code.to_string()),
                ("run_stop", 0, format!("fault {code}")),
            ],
            gpio: Vec::new(),
            diagnostics: vec![format!("{code}: {message}")],
            instructions: 0,
            virtual_us: 0,
            stop_reason: "fault".to_string(),
            circuit: None,
        }
    }

    fn kind_sequence(&self) -> Vec<&'static str> {
        self.events.iter().map(|(k, _, _)| *k).collect()
    }

    fn last_index_of(&self, kind: &str) -> Option<usize> {
        self.events.iter().rposition(|(k, _, _)| *k == kind)
    }

    fn time_of(&self, kind: &str) -> Option<u64> {
        self.events
            .iter()
            .rev()
            .find(|(k, _, _)| *k == kind)
            .map(|(_, t, _)| *t)
    }

    /// 从 `"PA5"` 解析出 `(port_index, pin)`。
    fn parse_pin(s: &str) -> Option<(u8, u8)> {
        let b = s.as_bytes();
        if b.len() < 3 || (b[0] != b'P' && b[0] != b'p') {
            return None;
        }
        let port = match b[1].to_ascii_uppercase() {
            b'A' => 0,
            b'B' => 1,
            b'C' => 2,
            b'D' => 3,
            b'E' => 4,
            _ => return None,
        };
        let pin: u8 = s[2..].parse().ok()?;
        Some((port, pin))
    }

    /// 求某个引脚在**截止下标之前**（不含该下标）的电平。
    ///
    /// 没有任何电平变化 → `HighZ`（固件没驱动它）。这是模型语义：
    /// 引脚电平 = ODR；没写过就是没驱动。
    fn pin_level(&self, pin: &str, cutoff: Option<usize>) -> Result<PinLevel, String> {
        let (port, num) = Self::parse_pin(pin).ok_or_else(|| format!("无法解析引脚名 {pin:?}"))?;
        let limit = cutoff.unwrap_or(self.events.len());
        let mut level = PinLevel::HighZ;
        let mut seen = 0usize;
        for e in self.events.iter().take(limit) {
            if e.0 != "gpio" {
                continue;
            }
            // gpio 事件与 `gpio` 表同序：按出现次序取第 n 个即可
            if let Some((_, p, n, high)) = self.gpio.get(seen) {
                if *p == port && *n == num {
                    level = if *high { PinLevel::High } else { PinLevel::Low };
                }
            }
            seen += 1;
        }
        Ok(level)
    }
}

// ── 判定结果 ───────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Pass,
    Fail,
    /// 信息性条目（`note`）：不参与判定。
    Info,
}

#[derive(Debug, Clone)]
pub struct Check {
    pub index: usize,
    pub kind: String,
    pub status: Status,
    pub detail: String,
    pub note: Option<String>,
    pub required_on_device: bool,
}

#[derive(Debug, Clone)]
pub struct Verdict {
    pub case_id: String,
    pub checks: Vec<Check>,
    /// 期望 trace 的比对结论（有用例固化 trace 时才存在）。
    pub trace_match: Option<Result<(), String>>,
    pub instructions: u64,
    pub virtual_us: u64,
    pub stop_reason: String,
}

impl Verdict {
    pub fn passed(&self) -> bool {
        let checks_ok = self.checks.iter().all(|c| c.status != Status::Fail);
        let trace_ok = self.trace_match.as_ref().map(|r| r.is_ok()).unwrap_or(true);
        checks_ok && trace_ok
    }

    pub fn failures(&self) -> usize {
        self.checks
            .iter()
            .filter(|c| c.status == Status::Fail)
            .count()
            + usize::from(self.trace_match.as_ref().is_some_and(|r| r.is_err()))
    }
}

// ── 求值 ───────────────────────────────────────────────────────────────────

/// 对事实逐条求值。
pub fn evaluate(case_id: &str, facts: &RunFacts, assertions: &[Assertion]) -> Verdict {
    let mut checks = Vec::new();
    for (i, a) in assertions.iter().enumerate() {
        let (status, detail) = eval_one(facts, a);
        checks.push(Check {
            index: i + 1,
            kind: a.kind().to_string(),
            status,
            detail,
            note: a.note().map(String::from),
            required_on_device: a.required_on_device(),
        });
    }
    Verdict {
        case_id: case_id.to_string(),
        checks,
        trace_match: None,
        instructions: facts.instructions,
        virtual_us: facts.virtual_us,
        stop_reason: facts.stop_reason.clone(),
    }
}

fn eval_one(facts: &RunFacts, a: &Assertion) -> (Status, String) {
    match a {
        Assertion::Note { .. } => (Status::Info, "信息性条目，不参与判定".to_string()),

        Assertion::Unsupported { atype, .. } => (
            Status::Fail,
            format!("断言类型 `{atype}` 尚未实现——**不静默跳过**，按未通过计"),
        ),

        // ── 电路级断言（仅在 `circuit.cosim: true` 的用例里可用）──
        Assertion::PinElectrical {
            pin,
            level,
            min_v,
            max_v,
            ..
        } => {
            let Some(cf) = &facts.circuit else {
                return (
                    Status::Fail,
                    format!(
                        "断言 `pin_electrical`({pin}) 需要电路求解，但本次没有算电路\
                         （用例要写 `circuit.cosim: true`）"
                    ),
                );
            };
            let Some((v, lv)) = cf.pins.get(pin) else {
                return (
                    Status::Fail,
                    format!(
                        "电路里没有引脚 `{pin}`；可用：{}",
                        cf.pins.keys().cloned().collect::<Vec<_>>().join("、")
                    ),
                );
            };
            let mut ok = true;
            let mut why = Vec::new();
            if let Some(want) = level {
                if want != lv {
                    ok = false;
                    why.push(format!("电平应为 `{want}`，实际 `{lv}`"));
                }
            }
            if let Some(lo) = min_v {
                if v < lo {
                    ok = false;
                    why.push(format!("电压 {v:.6} V < 下限 {lo}"));
                }
            }
            if let Some(hi) = max_v {
                if v > hi {
                    ok = false;
                    why.push(format!("电压 {v:.6} V > 上限 {hi}"));
                }
            }
            if ok {
                (
                    Status::Pass,
                    format!("引脚 {pin}：{v:.6} V / {lv}（解出来的，不是固件意图）"),
                )
            } else {
                (Status::Fail, why.join("；"))
            }
        }

        Assertion::NodeVoltage {
            node,
            min,
            max,
            tolerance,
            ..
        } => {
            let Some(cf) = &facts.circuit else {
                return (
                    Status::Fail,
                    format!("断言 `node_voltage`({node}) 需要电路求解（用例要写 `circuit.cosim: true`）"),
                );
            };
            let Some(v) = cf.nodes.get(node) else {
                return (
                    Status::Fail,
                    format!(
                        "电路里没有节点 `{node}`；可用：{}",
                        cf.nodes.keys().cloned().collect::<Vec<_>>().join("、")
                    ),
                );
            };
            let span = (max - min).abs() * tolerance;
            if *v >= min - span && *v <= max + span {
                (
                    Status::Pass,
                    format!("节点 {node} = {v:.6} V（允许 [{min}, {max}] ±{}）", span),
                )
            } else {
                (
                    Status::Fail,
                    format!("节点 {node} = {v:.6} V，超出 [{min}, {max}] ±{span}"),
                )
            }
        }

        Assertion::Observable {
            id,
            field,
            min,
            max,
            ..
        } => {
            let Some(cf) = &facts.circuit else {
                return (
                    Status::Fail,
                    format!("断言 `observable`({id}.{field}) 需要电路求解（用例要写 `circuit.cosim: true`）"),
                );
            };
            let Some((v, i, b)) = cf.elements.get(id) else {
                return (
                    Status::Fail,
                    format!(
                        "电路里没有元件 `{id}`；可用：{}",
                        cf.elements.keys().cloned().collect::<Vec<_>>().join("、")
                    ),
                );
            };
            let got = match field.as_str() {
                "voltage_v" => Some(*v),
                "current_a" => Some(*i),
                "brightness" => *b,
                other => {
                    return (
                        Status::Fail,
                        format!(
                            "`observable.field` 不支持 `{other}`（只有 voltage_v / current_a / brightness）"
                        ),
                    )
                }
            };
            let Some(got) = got else {
                return (
                    Status::Fail,
                    format!("元件 `{id}` 没有 `{field}` 这个观测量（亮度只有 LED/外部模型才有）"),
                );
            };
            let lo_ok = min.map(|m| got >= m).unwrap_or(true);
            let hi_ok = max.map(|m| got <= m).unwrap_or(true);
            if lo_ok && hi_ok {
                (
                    Status::Pass,
                    format!(
                        "{id}.{field} = {got:.6}（允许 [{}, {}]）",
                        min.map(|x| format!("{x}")).unwrap_or_else(|| "-∞".into()),
                        max.map(|x| format!("{x}")).unwrap_or_else(|| "+∞".into())
                    ),
                )
            } else {
                (
                    Status::Fail,
                    format!(
                        "{id}.{field} = {got:.6}，超出 [{}, {}]",
                        min.map(|x| format!("{x}")).unwrap_or_else(|| "-∞".into()),
                        max.map(|x| format!("{x}")).unwrap_or_else(|| "+∞".into())
                    ),
                )
            }
        }

        Assertion::EventSequence { sequence, .. } => {
            let mut at = 0usize;
            let mut matched: Vec<&String> = Vec::new();
            for want in sequence {
                // 限定名 `kind:载荷子串`：既要求该事件出现，也要求载荷匹配。
                let (kind, payload) = match want.split_once(':') {
                    Some((k, p)) => (k, Some(p)),
                    None => (want.as_str(), None),
                };
                if !KNOWN_EVENT_KINDS.contains(&kind) {
                    return (
                        Status::Fail,
                        format!(
                            "事件 `{kind}` 不是zhul-simulation会产生的事件种类（已知：{}）——用例引用了不存在的事件",
                            KNOWN_EVENT_KINDS.join(" / ")
                        ),
                    );
                }
                let found = facts.events[at..].iter().position(|(k, _, pl)| {
                    *k == kind && payload.map(|p| pl.contains(p)).unwrap_or(true)
                });
                match found {
                    Some(off) => {
                        at += off + 1;
                        matched.push(want);
                    }
                    None => {
                        return (
                            Status::Fail,
                            match payload {
                                Some(p) => format!(
                                    "缺少满足 `{kind}` 且载荷含 `{p}` 的事件（已按序匹配：{}）",
                                    if matched.is_empty() {
                                        "（无）".to_string()
                                    } else {
                                        matched
                                            .iter()
                                            .map(|s| s.as_str())
                                            .collect::<Vec<_>>()
                                            .join(" → ")
                                    }
                                ),
                                None => format!(
                                    "缺少事件 `{kind}`（期望序列 {}；实际 {}）",
                                    sequence.join(" → "),
                                    facts.kind_sequence().join(" → ")
                                ),
                            },
                        );
                    }
                }
            }
            (
                Status::Pass,
                format!("事件序列按序出现：{}", sequence.join(" → ")),
            )
        }

        Assertion::TimeInterval {
            expected,
            min,
            max,
            tolerance,
            ..
        } => match expected.split_once("_to_") {
            None => (
                Status::Fail,
                format!("`expected` 应为 `<起>_to_<止>`，实际 {expected:?}"),
            ),
            Some((from, to)) => match (facts.time_of(from), facts.time_of(to)) {
                (Some(a0), Some(b0)) => {
                    let v = b0.saturating_sub(a0) as f64;
                    if v >= min - tolerance && v <= max + tolerance {
                        (
                            Status::Pass,
                            format!("{from} → {to} = {v:.0}us（允许 [{min}, {max}] ±{tolerance}）"),
                        )
                    } else {
                        (
                            Status::Fail,
                            format!("{from} → {to} = {v:.0}us，超出 [{min}, {max}] ±{tolerance}"),
                        )
                    }
                }
                _ => (
                    Status::Fail,
                    format!(
                        "找不到事件 `{from}` 或 `{to}`（无法计算 {expected}；已知事件 {}）",
                        facts.kind_sequence().join(" → ")
                    ),
                ),
            },
        },

        Assertion::PinState {
            pin,
            expected,
            through,
            within,
            ..
        } => {
            // 求值时机：`through` 优先，其次 `within`，都没有就是"运行结束"。
            let (cutoff, when) = if let Some(t) = through {
                match facts.last_index_of(t) {
                    Some(i) => (Some(i), format!("事件 `{t}` 之前")),
                    None => (
                        None,
                        format!("事件 `{t}` 之前（**该事件未出现**，退化为运行结束）"),
                    ),
                }
            } else if let Some(w) = within {
                let us = parse_duration_us(w);
                let idx = us.map(|us| {
                    facts
                        .events
                        .iter()
                        .position(|(_, t, _)| *t > us)
                        .unwrap_or(facts.events.len())
                });
                (idx, format!("运行开始后 {w} 内"))
            } else {
                (None, "运行结束".to_string())
            };
            match facts.pin_level(pin, cutoff) {
                Err(e) => (Status::Fail, e),
                Ok(level) => {
                    let want = expected.trim();
                    let got = level.to_string();
                    if got == want {
                        (Status::Pass, format!("{pin} 在{when}为 {got}"))
                    } else {
                        (
                            Status::Fail,
                            format!(
                                "{pin} 在{when}为 {got}，期望 {want}（求值时机由用例的 through/within 决定）"
                            ),
                        )
                    }
                }
            }
        }
    }
}

/// 把实际 trace 渲染成文本（与 `expect/trace.jsonl` 同口径）。
pub fn trace_text(report: &RunReport) -> String {
    report.trace_text()
}

/// 比对实际 trace 与固化期望。
pub fn compare_trace(actual: &str, expected_path: &Path) -> Result<(), String> {
    let want =
        std::fs::read_to_string(expected_path).map_err(|e| format!("读取期望 trace 失败：{e}"))?;
    if actual == want {
        return Ok(());
    }
    for (i, (a, b)) in actual.lines().zip(want.lines()).enumerate() {
        if a != b {
            return Err(format!("第 {} 行不一致：\n  实际 {a}\n  期望 {b}", i + 1));
        }
    }
    Err(format!(
        "行数不一致：实际 {} 行，期望 {} 行",
        actual.lines().count(),
        want.lines().count()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts_with(events: Vec<(&'static str, u64, &str)>) -> RunFacts {
        RunFacts {
            events: events
                .into_iter()
                .map(|(k, t, p)| (k, t, p.to_string()))
                .collect(),
            ..Default::default()
        }
    }

    #[test]
    fn parses_durations() {
        assert_eq!(parse_duration_us("10ms"), Some(10_000));
        assert_eq!(parse_duration_us("100us"), Some(100));
        assert_eq!(parse_duration_us("1s"), Some(1_000_000));
        assert_eq!(parse_duration_us("500ns"), Some(1));
        assert_eq!(parse_duration_us("abc"), None);
    }

    #[test]
    fn parses_pin_names() {
        assert_eq!(RunFacts::parse_pin("PA5"), Some((0, 5)));
        assert_eq!(RunFacts::parse_pin("PC13"), Some((2, 13)));
        assert_eq!(RunFacts::parse_pin("X9"), None);
    }

    /// 缺必填字段必须报错，**不猜默认值**。
    #[test]
    fn missing_required_field_is_an_error() {
        let dir = std::env::temp_dir().join("zs-case-missing-field");
        let _ = std::fs::create_dir_all(&dir);
        let f = dir.join("case.yaml");
        std::fs::write(
            &f,
            "case:\n  id: \"x\"\ncircuit:\n  config:\n    mcu:\n      model: \"st.stm32f103c8t6\"\n      clock_hz: 72000000\nrun:\n  virtual_time_limit: \"1ms\"\nexpect:\n  assert: \"a.yaml\"\n",
        )
        .unwrap();
        let e = Case::load(&f).unwrap_err();
        assert!(e.contains("firmware.image"), "应指出缺哪个字段，实际 {e}");
    }

    /// 引用不存在的事件种类必须**报错**，不能静默当作"没出现"。
    #[test]
    fn unknown_event_kind_is_reported() {
        let f = facts_with(vec![("image_loaded", 0, "")]);
        let a = Assertion::EventSequence {
            sequence: vec!["clock_init".into()],
            note: None,
        };
        let (s, d) = eval_one(&f, &a);
        assert_eq!(s, Status::Fail);
        assert!(d.contains("不是zhul-simulation会产生的事件种类"), "{d}");
    }

    /// 限定名 `kind:载荷` 必须同时约束种类与载荷。
    #[test]
    fn qualified_event_name_constrains_payload() {
        let f = facts_with(vec![("image_loaded", 0, ""), ("diagnostic", 0, "E-Y1006")]);
        let ok = Assertion::EventSequence {
            sequence: vec!["diagnostic:E-Y1006".into()],
            note: None,
        };
        assert_eq!(eval_one(&f, &ok).0, Status::Pass);

        let bad = Assertion::EventSequence {
            sequence: vec!["diagnostic:E-Y9999".into()],
            note: None,
        };
        let (s, d) = eval_one(&f, &bad);
        assert_eq!(s, Status::Fail);
        assert!(d.contains("载荷含"), "{d}");
    }

    /// 未实现的断言类型算**失败**，不算跳过。
    #[test]
    fn unsupported_assertion_type_fails() {
        let f = facts_with(vec![]);
        let a = Assertion::Unsupported {
            atype: "voltage_range".into(),
            note: None,
        };
        let (s, d) = eval_one(&f, &a);
        assert_eq!(s, Status::Fail);
        assert!(d.contains("不静默跳过"), "{d}");
    }

    /// `pin_state` 的 `through` 决定求值时机：复位前 high_z、结束后 high。
    #[test]
    fn pin_state_through_changes_the_evaluation_point() {
        let f = RunFacts {
            events: vec![
                ("image_loaded", 0, String::new()),
                ("mcu_reset", 0, String::new()),
                ("gpio", 100, "PA5=high".into()),
                ("run_stop", 200, String::new()),
            ],
            gpio: vec![(100, 0, 5, true)],
            ..Default::default()
        };
        let at_reset = Assertion::PinState {
            pin: "PA5".into(),
            expected: "high_z".into(),
            through: Some("mcu_reset".into()),
            within: None,
            note: None,
        };
        assert_eq!(eval_one(&f, &at_reset).0, Status::Pass, "复位前应是高阻");

        let at_end = Assertion::PinState {
            pin: "PA5".into(),
            expected: "high".into(),
            through: None,
            within: None,
            note: None,
        };
        assert_eq!(eval_one(&f, &at_end).0, Status::Pass, "运行结束应是 high");

        // 同一个引脚、同一个期望，只因为求值时机不同就结论相反 —— 这正是要求显式写 through 的理由
        let wrong_scope = Assertion::PinState {
            pin: "PA5".into(),
            expected: "high_z".into(),
            through: None,
            within: None,
            note: None,
        };
        assert_eq!(eval_one(&f, &wrong_scope).0, Status::Fail);
    }
}
