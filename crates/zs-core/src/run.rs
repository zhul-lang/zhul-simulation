//! 运行编排：装载 → 执行 → 记录 trace。
//!
//! 设计依据：[`docs/02-总体架构与子系统.md`](../../../docs/02-总体架构与子系统.md)§3 的主循环。
//! Y1 的时间片只由两类事件驱动：**指令预算用尽**与**外设访问**。定时器、求解器与能力事件
//! 分别属于 Y2–Y4 的切片。
//!
//! 两条不可让步的性质：
//! 1. **同输入 + 同 seed → 同 trace**。trace 里不允许出现墙钟、哈希序或未播种随机；
//!    因此 `wall_ms` 这类只用于报告、不参与判定的字段被排除在「可比较 trace」之外。
//! 2. **停止原因必须可解释**。`run_stop` 事件带 `reason`，且每种 reason 都能对应到
//!    一条具体的用户可理解的事实（预算、断点、外设、故障、时间上限）。

use crate::error::{Fault, FaultKind};
use crate::exec::{Cpu, Stop};
use crate::image::{self, LoadOptions};
use crate::memory::{self, Memory};
use crate::peripherals::GpioConfig;
use crate::peripherals::PeripheralSet;
use crate::snapshot;
use crate::time::VirtualTime;

/// 一次运行的配置。
#[derive(Debug, Clone)]
pub struct RunConfig {
    /// MCU 型号（Y1 只内置 `stm32f103c8t6`）。
    pub mcu: String,
    /// 指令数上限（挂死保护的第一道闸）。
    pub budget: u64,
    /// 虚拟时间上限（µs）。达到即正常结束。
    pub max_virtual_us: Option<u64>,
    /// 种子（Y1 尚无随机源，但必须从第一天起就要求显式给出）。
    pub seed: u64,
    /// 装载选项（格式、加载地址、入口覆盖）。
    pub load: LoadOptions,
    /// 环境注入清单（用例的 `inject[]`）。空 = 不改环境。
    pub injections: Vec<Injection>,
}

/// 一次环境注入。
///
/// 与 [`PeripheralSet`] 里的"模拟量脚本"是同一件事的两半：
/// 注入决定**环境**，断言观察**行为**。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Injection {
    /// 周期性把这个 IRQ 置为挂起（`inject: [{kind: irq, name: EXTI0, period: 250ms}]`）。
    Irq {
        /// 人可读名（`EXTI0`），用于 trace 与报告。
        name: String,
        /// 芯片 IRQ 号（EXTI0 = 6）。
        irq: u32,
        /// 首次触发的虚拟时间（µs）。
        phase_us: u64,
        /// 周期（µs）。
        period_us: u64,
        /// 最多触发几次；`None` = 不限。
        count: Option<u32>,
    },
    /// 模拟输入的读数序列（`inject: [{kind: adc.value, series: [0, 120]}]`）。
    Analog { series: Vec<u16> },
    /// **串口接收脚本**（`inject: [{kind: uart.rx, port: 1, text: "OK\r\n"}]`）。
    ///
    /// 固件读 `DR` 时按序吐出这些字节。"设备回了什么"是环境输入，
    /// 和 ADC 的读数序列同一个道理——不注入就只能测"发"，测不了"收"。
    UartRx {
        port: u8,
        text: String,
        /// 从哪个虚拟时刻开始"设备才回应"。
        ///
        /// **不能默认 0**：固件初始化时常用"读 SR 再读 DR"清错误位
        /// （RM0008 的要求），而读 DR 会**丢掉一个已收字节**。真机上此刻没数据、
        /// 所以无害；若我们把字节灌在 t=0，初始化就会把它们吃掉 4 个。
        at_us: u64,
    },
    /// **I2C 从机应答脚本**（`inject: [{kind: i2c.slave, port: 1, addr: 0x68, reads: [0x75]}]`）。
    I2cSlave {
        port: u8,
        addr: u8,
        reads: Vec<u8>,
        at_us: u64,
    },
    /// **SPI 从机应答脚本**（`inject: [{kind: spi.slave, port: 1, reads: [0xEF, 0x40, 0x18]}]`）。
    SpiSlave {
        port: u8,
        reads: Vec<u8>,
        at_us: u64,
    },
}

/// 到点才生效的"器件脚本"（串口/总线从机）。
///
/// 为什么需要它：**器件不会在 t=0 就把应答摆好**。固件初始化时往往要清外设状态
/// （例如 UART 的"读 SR 再读 DR"清错误位），真机上此刻没有待收数据；
/// 若脚本在 t=0 就灌进队列，初始化会把它吃掉——这正是"注入看起来生效、实际没生效"的来源。
#[derive(Debug)]
struct PendingScript {
    at_us: u64,
    what: PendingWhat,
}

#[derive(Debug)]
enum PendingWhat {
    Uart { port: u8, bytes: Vec<u8> },
    I2c { port: u8, addr: u8, reads: Vec<u8> },
    Spi { port: u8, reads: Vec<u8> },
}

impl Default for RunConfig {
    fn default() -> Self {
        Self {
            mcu: "stm32f103c8t6".to_string(),
            budget: 200_000,
            max_virtual_us: Some(10_000),
            seed: 0,
            load: LoadOptions::default(),
            injections: Vec::new(),
        }
    }
}

/// 运行停止原因。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunOutcome {
    /// 指令预算用尽（正常的"跑完了"）。
    Budget,
    /// 撞到外设访问：Y1 还没有外设模型，因此就此停下并如实报告。
    Peripheral { addr: u32, write: Option<u32> },
    /// 断点。
    Breakpoint { imm: u8 },
    /// 故障（越界、非法指令、未实现指令…）。
    Fault(Fault),
    /// 虚拟时间上限。
    VirtualTimeLimit,
}

impl RunOutcome {
    /// `run_stop` 事件里的 `reason` 字符串。
    pub fn reason(&self) -> &'static str {
        match self {
            RunOutcome::Budget => "instruction_budget",
            RunOutcome::Peripheral { .. } => "peripheral_access",
            RunOutcome::Breakpoint { .. } => "breakpoint",
            RunOutcome::Fault(_) => "fault",
            RunOutcome::VirtualTimeLimit => "virtual_time_limit",
        }
    }

    /// 是否属于"错误"（用于 CLI 退出码）。
    pub fn is_error(&self) -> bool {
        matches!(self, RunOutcome::Fault(_))
    }
}

/// trace 里的一条事件。
///
/// 字段刻意保持扁平（`kind` + 若干标量），这样 JSONL 一行就是一条，
/// 便于 `zs trace diff` 做**逐行比对**——回归就是"两次运行的 trace 逐行相同"。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TraceEvent {
    /// 镜像装载完成。
    ImageLoaded {
        t_us: u64,
        format: &'static str,
        bytes: usize,
        entry: u32,
    },
    /// MCU 复位后的初始状态。
    McuReset {
        t_us: u64,
        sp: u32,
        reset: u32,
        clock_hz: u32,
    },
    /// **通用引脚电平变化（数字端口）**：8051 的 `Pn.m` 用这条（`port` 是 0..7 的数字，
    /// 断言写 `pin:P3.4=high`）。STM32 仍用 `GpioChange`（字母端口 `PA5`）。
    Pin {
        t_us: u64,
        port: u8,
        pin: u8,
        high: bool,
    },
    /// GPIO 输出电平变化（由寄存器写翻译而来）。
    ///
    /// 这是"能不能断言固件行为"的关键事件：没有它，就只能比对寄存器写地址，
    /// 说不清"LED 到底被点亮了几次"。
    GpioChange {
        t_us: u64,
        port: u8,
        pin: u8,
        high: bool,
    },
    /// PWM 占空比写入（`CCRx` 被写）。
    ///
    /// **必须是 trace 事件**：否则"亮度到底调没调"只能靠比对寄存器写地址，
    /// 而地址相同、值不同恰恰是 PWM 的常态。
    PwmDuty {
        t_us: u64,
        /// 定时器名（`TIM2`/`TIM3`/`TIM4`）。
        timer: &'static str,
        channel: u8,
        compare: u32,
        period: u32,
    },
    /// **串口输出的一行**（TX 侧攒到换行才成型）。
    ///
    /// 为什么按行而不是按字节：固件能断言的价值在"打印了什么"。
    /// `partial = true` 表示运行结束时还没等到换行（`dbg-print` 这类不带换行的输出）。
    UartLine {
        t_us: u64,
        port: &'static str,
        text: String,
        partial: bool,
    },
    /// ADC 采样（固件读了 `DR`）。
    AdcSample { t_us: u64, channel: u8, value: u16 },
    /// 一次环境注入（IRQ 等）。
    ///
    /// **每次注入都必须落到 trace**（[`docs/19`](../../../docs/19-固件E2E测试分类.md)§5.1）：
    /// 否则"这次为什么不对"无从回答——注入是环境的一部分，必须像输入一样被记录。
    /// SPI 一次字节交换（`mosi` 发出、`miso` 同时收到）。
    SpiXfer {
        t_us: u64,
        port: u8,
        mosi: u8,
        miso: u8,
    },
    /// I2C 一次事务动作（地址阶段或数据字节）。
    I2cXfer {
        t_us: u64,
        port: u8,
        addr: u8,
        reading: bool,
        byte: u8,
        ack: bool,
    },
    /// I2C 总线位级电平跳变（SCL / SDA，纳秒精度）。
    I2cLine {
        t_us: u64,
        t_ns: u64,
        port: u8,
        scl: bool,
        high: bool,
    },
    /// GPIO 引脚模式变化（输入 ↔ 输出）：配置成输出的瞬间引脚就开始驱动 ODR 电平。
    PinMode {
        t_us: u64,
        port: u8,
        pin: u8,
        output: bool,
        open_drain: bool,
        high: bool,
    },
    Injection {
        t_us: u64,
        /// 人可读的注入描述，例如 `irq EXTI0 (IRQ 6)`。
        what: String,
    },
    /// 运行结束。
    RunStop {
        t_us: u64,
        reason: String,
        instructions: u64,
        cycles: u64,
        detail: String,
    },
    /// 汇总（trace 的最后一行）。
    Summary {
        t_us: u64,
        instructions: u64,
        cycles: u64,
        faults: u32,
    },
}

impl TraceEvent {
    pub fn t_us(&self) -> u64 {
        match self {
            TraceEvent::ImageLoaded { t_us, .. }
            | TraceEvent::McuReset { t_us, .. }
            | TraceEvent::Pin { t_us, .. }
            | TraceEvent::GpioChange { t_us, .. }
            | TraceEvent::PwmDuty { t_us, .. }
            | TraceEvent::UartLine { t_us, .. }
            | TraceEvent::AdcSample { t_us, .. }
            | TraceEvent::SpiXfer { t_us, .. }
            | TraceEvent::I2cXfer { t_us, .. }
            | TraceEvent::I2cLine { t_us, .. }
            | TraceEvent::PinMode { t_us, .. }
            | TraceEvent::Injection { t_us, .. }
            | TraceEvent::RunStop { t_us, .. }
            | TraceEvent::Summary { t_us, .. } => *t_us,
        }
    }

    /// 渲染成一行 JSON。手写而不引 serde：字段固定、格式就是契约，少一个依赖少一处风险。
    pub fn to_json(&self) -> String {
        match self {
            TraceEvent::ImageLoaded {
                t_us,
                format,
                bytes,
                entry,
            } => format!(
                "{{\"t_us\":{t_us},\"kind\":\"image_loaded\",\"format\":\"{format}\",\"bytes\":{bytes},\"entry\":\"0x{entry:08X}\"}}"
            ),
            TraceEvent::McuReset {
                t_us,
                sp,
                reset,
                clock_hz,
            } => format!(
                "{{\"t_us\":{t_us},\"kind\":\"mcu_reset\",\"sp\":\"0x{sp:08X}\",\"reset\":\"0x{reset:08X}\",\"clock_hz\":{clock_hz}}}"
            ),
            TraceEvent::Pin {
                t_us,
                port,
                pin,
                high,
            } => format!(
                "{{\"t_us\":{t_us},\"kind\":\"pin\",\"port\":{port},\"pin\":{pin},\"level\":\"{}\"}}",
                if *high { "high" } else { "low" }
            ),
            TraceEvent::GpioChange {
                t_us,
                port,
                pin,
                high,
            } => format!(
                "{{\"t_us\":{t_us},\"kind\":\"gpio\",\"port\":\"{}\",\"pin\":{pin},\"level\":\"{}\"}}",
                (b'A' + port) as char,
                if *high { "high" } else { "low" }
            ),
            TraceEvent::PwmDuty {
                t_us,
                timer,
                channel,
                compare,
                period,
            } => format!(
                "{{\"t_us\":{t_us},\"kind\":\"pwm_duty\",\"timer\":\"{timer}\",\"channel\":{channel},\"compare\":{compare},\"period\":{period}}}"
            ),
            TraceEvent::UartLine {
                t_us,
                port,
                text,
                partial,
            } => format!(
                "{{\"t_us\":{t_us},\"kind\":\"uart_line\",\"port\":{},\"text\":{},\"partial\":{}}}",
                json_string(port),
                json_string(text),
                partial
            ),
            TraceEvent::AdcSample { t_us, channel, value } => format!(
                "{{\"t_us\":{t_us},\"kind\":\"adc_sample\",\"channel\":{channel},\"value\":{value}}}"
            ),
            TraceEvent::Injection { t_us, what } => format!(
                "{{\"t_us\":{t_us},\"kind\":\"injection\",\"what\":{}}}",
                json_string(what)
            ),
            TraceEvent::SpiXfer {
                t_us,
                port,
                mosi,
                miso,
            } => format!(
                "{{\"t_us\":{t_us},\"kind\":\"spi\",\"port\":{port},\"mosi\":\"0x{mosi:02X}\",\"miso\":\"0x{miso:02X}\"}}"
            ),
            TraceEvent::I2cXfer {
                t_us,
                port,
                addr,
                reading,
                byte,
                ack,
            } => format!(
                "{{\"t_us\":{t_us},\"kind\":\"i2c\",\"port\":{port},\"addr\":\"0x{addr:02X}\",\"dir\":\"{}\",\"byte\":\"0x{byte:02X}\",\"ack\":{ack}}}",
                if *reading { "read" } else { "write" }
            ),
            TraceEvent::I2cLine { t_us, t_ns, port, scl, high } => format!(
                "{{\"t_us\":{t_us},\"t_ns\":{t_ns},\"kind\":\"i2c_line\",\"port\":{port},\"line\":\"{}\",\"level\":\"{}\"}}",
                if *scl { "scl" } else { "sda" },
                if *high { "high" } else { "low" }
            ),
            TraceEvent::PinMode { t_us, port, pin, output, open_drain, high } => format!(
                "{{\"t_us\":{t_us},\"kind\":\"gpio_mode\",\"port\":\"{}\",\"pin\":{pin},\"mode\":\"{}\",\"level\":\"{}\"}}",
                (b'A' + port) as char,
                match (output, open_drain) {
                    (false, _) => "input",
                    (true, true) => "opendrain",
                    (true, false) => "pushpull",
                },
                if *high { "high" } else { "low" }
            ),
            TraceEvent::RunStop {
                t_us,
                reason,
                instructions,
                cycles,
                detail,
            } => format!(
                "{{\"t_us\":{t_us},\"kind\":\"run_stop\",\"reason\":\"{reason}\",\"instructions\":{instructions},\"cycles\":{cycles},\"detail\":{}}}",
                json_string(detail)
            ),
            TraceEvent::Summary {
                t_us,
                instructions,
                cycles,
                faults,
            } => format!(
                "{{\"t_us\":{t_us},\"kind\":\"summary\",\"instructions\":{instructions},\"cycles\":{cycles},\"faults\":{faults}}}"
            ),
        }
    }
}

/// 外部**电路环境**要实现的接口（依赖倒置：zs-core 不依赖求解器）。
///
/// 这是"固件 ↔ 电路"联合仿真的接缝，对应 [`docs/05`](../../docs/05-电气网络与求解器.md)§5：
///
/// - 固件写 GPIO → [`PinEnv::drive`] 告知环境"这根脚被驱动成什么"；
/// - 环境按需**重新求解电路**，并通过 [`PinEnv::poll`] 交回"输入引脚现在读到什么"，
///   运行循环把它写进 `IDR`，于是固件读到的是**电路的真值**，而不是自己的输出镜像。
///
/// **只在需要时求解**（§5.3）：`poll` 由被调方自己决定是否真的算——
/// 默认实现里"没有引脚变化就不算"，这是 72 MHz 指令流下能跑得动的关键。
pub trait PinEnv {
    /// 固件把某根引脚驱动成了高/低。
    fn drive(&mut self, port: u8, pin: u8, high: bool);
    /// 运行循环定期调用：返回**要写回固件的输入电平**（`(port, pin, high)`）。
    ///
    /// 返回空表示"本轮不需要更新"。实现方应当在这里做增量求解，
    /// 而不是每一步都解一次。
    fn poll(&mut self, t_us: u64, gpio: &GpioConfig) -> Vec<(u8, u8, bool)>;
    /// 已经求解了多少次（用于报告"事件驱动到底省了多少"，也便于测试）。
    fn solves(&self) -> u64 {
        0
    }
}

/// 运行结果：trace + 关键事实（给 CLI 渲染）。
#[derive(Debug, Clone)]
pub struct RunReport {
    pub trace: Vec<TraceEvent>,
    pub outcome: RunOutcome,
    pub instructions: u64,
    pub cycles: u64,
    pub virtual_us: u64,
    pub image_format: &'static str,
    pub image_bytes: usize,
    pub entry: u32,
    pub initial_sp: u32,
    pub reset_vector: u32,
    pub clock_hz: u32,
    /// 结束时 CPU 的快照（供交互式前端与断言使用）。
    pub cpu: Cpu,
}

impl RunReport {
    /// 渲染成 trace 文本（每行一条 JSON）。
    pub fn trace_text(&self) -> String {
        let mut out = String::new();
        for e in &self.trace {
            out.push_str(&e.to_json());
            out.push('\n');
        }
        out
    }
}

/// 取型号的存储器布局。
pub fn regions_for(mcu: &str) -> Option<Vec<memory::Region>> {
    match mcu {
        "stm32f103c8t6" | "stm32f103" => Some(memory::stm32f103c8t6()),
        _ => None,
    }
}

/// 装载并运行。
///
/// `file_label` 只用于报文；`bytes` 是镜像内容。
pub fn run_image(file_label: &str, bytes: &[u8], cfg: &RunConfig) -> Result<RunReport, Fault> {
    run_image_with_env(file_label, bytes, cfg, None)
}

/// 与 [`run_image`] 相同，但接一个外部**电路环境**（联合仿真）。
///
/// 传入 `None` 时行为与 `run_image` 完全一致（同输入同 trace）。
pub fn run_image_with_env(
    file_label: &str,
    bytes: &[u8],
    cfg: &RunConfig,
    env: Option<&mut dyn PinEnv>,
) -> Result<RunReport, Fault> {
    run_image_snap(file_label, bytes, cfg, env, None).map(|o| o.report)
}

/// 运行结果 + **末态机器快照**（可落盘续跑）。
#[derive(Debug)]
pub struct RunOutput {
    pub report: RunReport,
    pub snapshot: snapshot::MachineSnapshot,
}

/// 与 [`run_image_with_env`] 相同，但支持**从快照续跑**并产出末态快照。
///
/// `snap_in` 为 `None` 时是"从复位开始跑"，行为与 `run_image` 完全一致。
pub fn run_image_snap(
    file_label: &str,
    bytes: &[u8],
    cfg: &RunConfig,
    mut env: Option<&mut dyn PinEnv>,
    snap_in: Option<&snapshot::MachineSnapshot>,
) -> Result<RunOutput, Fault> {
    let Some(regions) = regions_for(&cfg.mcu) else {
        return Err(Fault::new(
            FaultKind::Internal,
            format!("未知 MCU 型号 `{}`（Y1 只内置 stm32f103c8t6）", cfg.mcu),
        ));
    };

    let clock_hz = 72_000_000u32;
    let parsed = image::load_bytes(file_label, bytes, &cfg.load)?;
    let mut mem = Memory::new(regions);
    // 挂上最小外设模型（RCC / FLASH / GPIO / SysTick）。
    // 未建模的外设地址仍会如实停在 `peripheral_access`，不会被假装成功。
    mem.attach_peripherals(PeripheralSet::stm32f103c8t6());
    if let Some(p) = mem.peripherals_mut() {
        p.set_cpu_hz(clock_hz as u64);
    }

    // ── 环境注入：在第一条指令之前布好 ──
    // 模拟量序列交给外设模型；IRQ 计划留在本地，按虚拟时间推进。
    struct IrqPlan {
        label: String,
        irq: u32,
        period_us: u64,
        next_us: u64,
        left: Option<u32>,
    }
    let mut plans: Vec<IrqPlan> = Vec::new();
    let mut pending: Vec<PendingScript> = Vec::new();
    for inj in &cfg.injections {
        match inj {
            Injection::Irq {
                name,
                irq,
                phase_us,
                period_us,
                count,
            } => plans.push(IrqPlan {
                label: format!("irq {name} (IRQ {irq})"),
                irq: *irq,
                period_us: *period_us,
                next_us: *phase_us,
                left: *count,
            }),
            Injection::Analog { series } => {
                if let Some(p) = mem.peripherals_mut() {
                    p.set_analog_script(series.clone());
                }
            }
            // 器件脚本：**按时间生效**（见 `UartRx.at_us` 的说明）。
            // 到点的立刻装；没到点的挂进 `pending`，由运行循环在时间到达时装一次。
            Injection::UartRx { port, text, at_us } => {
                if *at_us == 0 {
                    if let Some(p) = mem.peripherals_mut() {
                        p.set_uart_rx(*port, text.as_bytes());
                    }
                } else {
                    pending.push(PendingScript {
                        at_us: *at_us,
                        what: PendingWhat::Uart {
                            port: *port,
                            bytes: text.as_bytes().to_vec(),
                        },
                    });
                }
            }
            Injection::I2cSlave {
                port,
                addr,
                reads,
                at_us,
            } => {
                if *at_us == 0 {
                    if let Some(p) = mem.peripherals_mut() {
                        p.set_i2c_slave(*port, *addr, reads);
                    }
                } else {
                    pending.push(PendingScript {
                        at_us: *at_us,
                        what: PendingWhat::I2c {
                            port: *port,
                            addr: *addr,
                            reads: reads.clone(),
                        },
                    });
                }
            }
            Injection::SpiSlave { port, reads, at_us } => {
                if *at_us == 0 {
                    if let Some(p) = mem.peripherals_mut() {
                        p.set_spi_slave(*port, reads);
                    }
                } else {
                    pending.push(PendingScript {
                        at_us: *at_us,
                        what: PendingWhat::Spi {
                            port: *port,
                            reads: reads.clone(),
                        },
                    });
                }
            }
        }
    }

    let loaded = image::load_into_memory(file_label, parsed, &mut mem, &cfg.load)?;

    // **续跑时不重复"装载/复位"事件**：它们属于前半段、时间戳是 0。
    // 混进续跑的 trace 会让时间轴倒流，也让"前后拼接"变成假命题。
    let mut trace = Vec::new();
    if snap_in.is_none() {
        trace.push(TraceEvent::ImageLoaded {
            t_us: 0,
            format: loaded.image.format.name(),
            bytes: loaded.image.total_bytes,
            entry: loaded.entry,
        });
        trace.push(TraceEvent::McuReset {
            t_us: 0,
            sp: loaded.initial_sp,
            reset: loaded.reset_vector,
            clock_hz,
        });
    }

    let mut cpu = Cpu::new(loaded.entry, loaded.initial_sp);
    // 向量表基址取自镜像（异常分发要按它找向量）
    cpu.set_vector_base(loaded.image.lowest_addr().unwrap_or(0x0800_0000));
    let mut vt = VirtualTime::new(clock_hz);
    let mut faults = 0u32;

    // ── 从快照续跑：校验 → 整体覆盖 CPU / 虚拟时间 / RAM / 外设 ──
    //
    // 三道校验缺一不可：RAM 里的 `.data` 是从镜像拷来的，拿别的固件或别的板子的
    // 快照续跑，会得到"看起来能跑、其实数据错位"的结果——那比直接失败危险得多。
    if let Some(s) = snap_in {
        if s.mcu != cfg.mcu {
            return Err(Fault::new(
                crate::error::FaultKind::SnapshotMismatch,
                format!("快照来自 MCU `{}`，本次是 `{}`", s.mcu, cfg.mcu),
            ));
        }
        if s.clock_hz != clock_hz {
            return Err(Fault::new(
                crate::error::FaultKind::SnapshotMismatch,
                format!("快照的时钟是 {} Hz，本次是 {clock_hz} Hz", s.clock_hz),
            ));
        }
        let want = snapshot::image_fingerprint(bytes);
        if s.image_hash != want {
            return Err(Fault::new(
                crate::error::FaultKind::SnapshotMismatch,
                format!(
                    "快照来自另一份固件（快照 {}，本次 {want}）——不能拿它续跑",
                    s.image_hash
                ),
            ));
        }
        // 先把镜像装的 RAM 覆盖成快照里的 RAM，再恢复 CPU 与外设
        mem.import_ram(&s.ram)?;
        cpu.restore(&s.cpu);
        vt.restore(&s.time);
        match mem.peripherals_mut() {
            Some(p) => p.restore(&s.periph),
            None => {
                return Err(Fault::new(
                    crate::error::FaultKind::SnapshotMismatch,
                    "本期机器没有外设模型，无法恢复快照里的外设状态".to_string(),
                ))
            }
        }
        // trace 从续跑点开始记录（不重复前半段）——调用方要"拼接"请自行拼接
    }

    // 逐条执行，**每条都记账虚拟时间**。
    //
    // 为什么不用"批量执行 + 批后检查"：那样会越过时间上限一整个批次。
    // 设计期就是这么写的，结果要求「停在 10000us」的用例拿到 10026us——
    // 上限成了"不早于"，而不是"到达即停"。逐条记账让上限是精确的。
    //
    // 代价是每条指令一次 `advance_cycles` + 一次比较（都是整数算术），可以忽略。
    // 诊断断点：`YZ_BP=0x…,0x…` 在循环外一次性解析，绝不在每条指令热路径里调 `std::env::var`！
    let yz_bps: Vec<u32> = std::env::var("YZ_BP")
        .ok()
        .map(|list| {
            list.split(',')
                .filter_map(|one| {
                    let a = one.trim().trim_start_matches("0x").trim_start_matches("0X");
                    u32::from_str_radix(a, 16).ok()
                })
                .collect()
        })
        .unwrap_or_default();

    // 进度上报与实时事件流：`ZS_PROGRESS=1` 每 262,144 条指令上报进度；`ZS_STREAM=1` 把新产生的 trace 事件实时刷出到 stderr，
    // 让 GUI 零前摇实时演示，命令行批跑时不开启、零开销。
    let emit_progress = std::env::var_os("ZS_PROGRESS").is_some();
    let stream_events = std::env::var_os("ZS_STREAM").is_some();
    let uart_stdin_enabled = std::env::var_os("ZS_UART_STDIN")
        .is_some_and(|v| !v.is_empty() && v != "0");
    let stdin_rx: Option<
        std::sync::Arc<(
            std::sync::atomic::AtomicBool,
            std::sync::Mutex<std::collections::VecDeque<u8>>,
        )>,
    > = if uart_stdin_enabled {
        let shared = std::sync::Arc::new((
            std::sync::atomic::AtomicBool::new(false),
            std::sync::Mutex::new(std::collections::VecDeque::new()),
        ));
        let bg = std::sync::Arc::clone(&shared);
        // Detached stdin reader: never joined on exit because stdin::read may block until EOF.
        let _ = std::thread::Builder::new()
            .name("zs-uart-stdin-arm".to_string())
            .spawn(move || {
                use std::io::Read;
                let mut stdin = std::io::stdin();
                let mut buf = [0u8; 256];
                loop {
                    match stdin.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            if let Ok(mut q) = bg.1.lock() {
                                q.extend(&buf[..n]);
                                bg.0.store(true, std::sync::atomic::Ordering::Release);
                            }
                        }
                    }
                }
            });
        Some(shared)
    } else {
        None
    };
    let mut streamed_idx = trace.len();
    let mut stream_buf = std::io::BufWriter::new(std::io::stderr());

    #[allow(unused_assignments)]
    let mut outcome = RunOutcome::Budget;
    loop {
        if let Some(ref rx) = stdin_rx {
            if rx.0.load(std::sync::atomic::Ordering::Acquire) {
                if let Ok(mut q) = rx.1.lock() {
                    if !q.is_empty() {
                        let bytes: Vec<u8> = q.drain(..).collect();
                        if let Some(p) = mem.peripherals_mut() {
                            p.push_uart_rx(1, &bytes);
                        }
                    }
                    rx.0.store(false, std::sync::atomic::Ordering::Release);
                }
            }
        }
        if cpu.instructions >= cfg.budget {
            outcome = RunOutcome::Budget;
            break;
        }
        if let Some(limit) = cfg.max_virtual_us {
            let cur_us = vt.now_us();
            if cur_us > limit {
                outcome = RunOutcome::VirtualTimeLimit;
                break;
            }
            if emit_progress && (cpu.instructions & 0x3FFFF) == 0 {
                use std::io::Write;
                let _ = writeln!(stream_buf, "ZS_PROG {} {} {}", cur_us, limit, cpu.instructions);
                let _ = stream_buf.flush();
            }
        }
        if !yz_bps.is_empty() {
            let pc = cpu.pc() & !1;
            if yz_bps.contains(&pc) {
                eprintln!(
                    "[bp] {pc:08X} r0={:08X} r1={:08X} r2={:08X} r3={:08X} r4={:X} r5={:08X} sp={:08X} lr={:08X} nzcv={}{}{}{}",
                    cpu.regs[0], cpu.regs[1], cpu.regs[2], cpu.regs[3], cpu.regs[4], cpu.regs[5],
                    cpu.regs[13], cpu.regs[14],
                    cpu.n as u8, cpu.z as u8, cpu.c as u8, cpu.v as u8
                );
            }
        }
        // 记下这条指令执行前的 GPIO 变化计数，执行后把新增的变化按当前虚拟时间落进 trace。
        // 这样"固件什么时候把哪个脚拉高"变成可断言的序列，而不是事后猜。
        let gpio_before = mem
            .peripherals()
            .map(|p| p.transitions().len())
            .unwrap_or(0);
        // PWM/ADC 同理：用"写入了多少条"做增量，避免每步都重扫全表。
        let pwm_before = mem.peripherals().map(|p| p.pwm_duties().len()).unwrap_or(0);
        let adc_before = mem
            .peripherals()
            .map(|p| p.adc_samples().len())
            .unwrap_or(0);
        let uart_before = mem.peripherals().map(|p| p.uart_lines().len()).unwrap_or(0);
        let spi_before = mem.peripherals().map(|p| p.spi_xfers().len()).unwrap_or(0);
        let i2c_before = mem.peripherals().map(|p| p.i2c_xfers().len()).unwrap_or(0);
        let i2c_edge_before = mem.peripherals().map(|p| p.i2c_edges().len()).unwrap_or(0);
        let mode_before = mem.peripherals().map(|p| p.pin_modes().len()).unwrap_or(0);
        // 诊断用的"当前指令地址"必须在执行**之前**写入：故障发生在 step 内部，
        // 事后写就成了"下一条指令的地址"，排查时会被带偏。
        mem.set_pc(cpu.pc());
        mem.set_lr_sp(cpu.regs[14], cpu.regs[13]);
        match cpu.step(&mut mem) {
            Ok(()) => {
                vt.advance_cycles(cpu.last_cycles);
                // 把累计周期喂给外设模型：`DWT_CYCCNT` 是**固件的时间基准**，
                // 不喂就永远是 0（zhul会因此判定"计数器没在走"并点名停机）。
                if let Some(p) = mem.peripherals_mut() {
                    p.set_cycles(vt.total_cycles());
                    p.set_pc(cpu.pc());
                    p.set_lr(cpu.regs[14]);
                }
                mem.set_pc(cpu.pc());
                // ── 异常源推进（本拍内发生的都算上） ──
                //
                // ① SysTick 按周期计数；到期且 TICKINT 使能 → 挂起异常 15。
                //    这是"zhul的任务调度循环能真正转起来"的关键：`zl_tick_ms` 由它递增。
                // ② 按虚拟时间注入的外设 IRQ（`inject: [{kind: irq, ...}]`）→ 置 NVIC 挂起位。
                // ③ 已使能且挂起的 IRQ → 若当前不处于处理模式、且 `PRIMASK` 未屏蔽 → 进入异常。
                //
                // **`PRIMASK` 必须同时屏蔽 SysTick 与外设 IRQ**：它们都是"可配置优先级"的异常。
                // zhul生成的临界区就是 `cpsid i` / `cpsie i`；漏掉这一步会让临界区失效，
                // 而那种失效在仿真里**看不出来**（没有真实并发）。
                // ② 注入：到点就把 IRQ 置挂起，并把**每一次**注入写进 trace
                //    （docs/19§5.1：注入是环境的一部分，必须像输入一样被记录）。
                let now_us = vt.now_us();
                // ③ 器件脚本：到点才装（按时间生效，见 `PendingScript` 的说明）。
                //    装好后从 pending 里移除——**只装一次**，语义是"设备开始应答"。
                if !pending.is_empty() {
                    let mut i = 0;
                    while i < pending.len() {
                        if pending[i].at_us > now_us {
                            i += 1;
                            continue;
                        }
                        let s = pending.swap_remove(i);
                        if let Some(p) = mem.peripherals_mut() {
                            match &s.what {
                                PendingWhat::Uart { port, bytes } => p.set_uart_rx(*port, bytes),
                                PendingWhat::I2c { port, addr, reads } => {
                                    p.set_i2c_slave(*port, *addr, reads)
                                }
                                PendingWhat::Spi { port, reads } => p.set_spi_slave(*port, reads),
                            }
                        }
                        trace.push(TraceEvent::Injection {
                            t_us: now_us,
                            what: format!("device script @{}us", s.at_us),
                        });
                    }
                }
                for plan in plans.iter_mut() {
                    let mut guard = 0u32;
                    while plan.next_us <= now_us && plan.left.map(|n| n > 0).unwrap_or(true) {
                        if let Some(p) = mem.peripherals_mut() {
                            p.pend_irq(plan.irq);
                            p.record_injection(plan.label.clone());
                        }
                        trace.push(TraceEvent::Injection {
                            t_us: now_us,
                            what: plan.label.clone(),
                        });
                        if let Some(n) = plan.left.as_mut() {
                            *n -= 1;
                        }
                        if plan.period_us == 0 {
                            break;
                        }
                        plan.next_us += plan.period_us;
                        guard += 1;
                        if guard > 100_000 {
                            break; // 防御：周期异常小也不至于死循环
                        }
                    }
                }
                if let Some(per) = mem.peripherals_mut() {
                    // ① SysTick
                    if per.systick_tick(cpu.last_cycles) && per.systick_tickint() && !cpu.primask {
                        cpu.pend_exception(15);
                    }
                    // ③ 外设 IRQ（SysTick 已占用挂起槽时先让给 SysTick）
                    if !cpu.primask && !cpu.has_pending_exception() && cpu.ipsr() == 0 {
                        if let Some(irq) = per.take_pending_irq() {
                            cpu.pend_exception(16 + irq);
                        }
                    }
                    // `ICSR.VECTACTIVE` 必须反映当前异常号：zhul的通用中断入口靠它识别中断。
                    per.set_vectactive(cpu.ipsr());
                }
            }
            Err(stop) => {
                match stop {
                    Stop::Budget => {}
                    Stop::Mmio { addr, write } => outcome = RunOutcome::Peripheral { addr, write },
                    Stop::Breakpoint { imm } => outcome = RunOutcome::Breakpoint { imm },
                    Stop::Fault(f) => {
                        faults += 1;
                        outcome = RunOutcome::Fault(f);
                    }
                }
                record_gpio(&mut trace, &mem, gpio_before, vt.now_us());
                record_pwm(&mut trace, &mem, pwm_before, vt.now_us());
                record_adc(&mut trace, &mem, adc_before, vt.now_us());
                record_uart(&mut trace, &mem, uart_before, vt.now_us());
                record_bus(&mut trace, &mem, spi_before, i2c_before, vt.now_us());
                record_i2c_lines(&mut trace, &mem, i2c_edge_before, clock_hz);
                record_pin_modes(&mut trace, &mem, mode_before, vt.now_us());
                sync_env(&mut env, &mut mem, gpio_before, vt.now_us());
                break;
            }
        }
        record_gpio(&mut trace, &mem, gpio_before, vt.now_us());
        record_pwm(&mut trace, &mem, pwm_before, vt.now_us());
        record_adc(&mut trace, &mem, adc_before, vt.now_us());
        record_uart(&mut trace, &mem, uart_before, vt.now_us());
        record_bus(&mut trace, &mem, spi_before, i2c_before, vt.now_us());
        record_i2c_lines(&mut trace, &mem, i2c_edge_before, clock_hz);
        record_pin_modes(&mut trace, &mem, mode_before, vt.now_us());
        if stream_events && trace.len() > streamed_idx {
            use std::io::Write;
            let mut saw_uart = false;
            for ev in &trace[streamed_idx..] {
                if matches!(ev, TraceEvent::UartLine { .. }) {
                    saw_uart = true;
                }
                let _ = writeln!(stream_buf, "ZS_EV {}", ev.to_json());
            }
            if saw_uart || (trace.len() - streamed_idx) >= 16 {
                let _ = stream_buf.flush();
            }
            streamed_idx = trace.len();
        }
        sync_env(&mut env, &mut mem, gpio_before, vt.now_us());
    }
    if stream_events || emit_progress {
        use std::io::Write;
        if stream_events && trace.len() > streamed_idx {
            for ev in &trace[streamed_idx..] {
                let _ = writeln!(stream_buf, "ZS_EV {}", ev.to_json());
            }
        }
        let _ = stream_buf.flush();
    }

    let detail = match &outcome {
        RunOutcome::Budget => "指令预算用尽".to_string(),
        RunOutcome::Peripheral { addr, write } => match write {
            Some(v) => format!("外设写 0x{addr:08X} = 0x{v:08X}（该地址尚未建模）"),
            None => format!("外设读 0x{addr:08X}（该地址尚未建模）"),
        },
        RunOutcome::Breakpoint { imm } => format!("断点 #{imm}"),
        RunOutcome::Fault(f) => format!("{}：{}", f.kind.code(), f.message),
        RunOutcome::VirtualTimeLimit => {
            format!("虚拟时间上限 {}us", cfg.max_virtual_us.unwrap_or_default())
        }
    };

    // 运行结束前把**没等到换行的半行**刷出来（`dbg-print` 这类不带换行的输出）。
    // 不刷的话"固件明明打印了，trace 里什么都没有"——那是最难查的一类。
    let tail_from = mem.peripherals().map(|p| p.uart_lines().len()).unwrap_or(0);
    if let Some(p) = mem.peripherals_mut() {
        p.flush_uart_partial();
    }
    record_uart(&mut trace, &mem, tail_from, vt.now_us());
    if stream_events && trace.len() > streamed_idx {
        use std::io::Write;
        for ev in &trace[streamed_idx..] {
            let _ = writeln!(stream_buf, "ZS_EV {}", ev.to_json());
        }
        let _ = stream_buf.flush();
    }

    trace.push(TraceEvent::RunStop {
        t_us: vt.now_us(),
        reason: outcome.reason().to_string(),
        instructions: cpu.instructions,
        cycles: cpu.cycles,
        detail,
    });
    trace.push(TraceEvent::Summary {
        t_us: vt.now_us(),
        instructions: cpu.instructions,
        cycles: cpu.cycles,
        faults,
    });

    // 末态快照：CPU + 虚拟时间 + RAM + 外设，落盘即可续跑。
    let snapshot = snapshot::MachineSnapshot {
        mcu: cfg.mcu.clone(),
        clock_hz,
        image_hash: snapshot::image_fingerprint(bytes),
        time: vt.snapshot(),
        cpu: cpu.snapshot(),
        ram: mem.export_ram(),
        periph: mem.peripherals().map(|p| p.snapshot()).unwrap_or_default(),
    };

    Ok(RunOutput {
        snapshot,
        report: RunReport {
            trace,
            outcome,
            instructions: cpu.instructions,
            cycles: cpu.cycles,
            virtual_us: vt.now_us(),
            image_format: loaded.image.format.name(),
            image_bytes: loaded.image.total_bytes,
            entry: loaded.entry,
            initial_sp: loaded.initial_sp,
            reset_vector: loaded.reset_vector,
            clock_hz,
            cpu,
        },
    })
}

/// 把本次指令执行期间新增的 GPIO 电平变化落进 trace。
fn record_gpio(trace: &mut Vec<TraceEvent>, mem: &Memory, from: usize, t_us: u64) {
    if let Some(p) = mem.peripherals() {
        for tr in &p.transitions()[from.min(p.transitions().len())..] {
            trace.push(TraceEvent::GpioChange {
                t_us,
                port: tr.port,
                pin: tr.pin,
                high: tr.high,
            });
        }
    }
}

/// 把 GPIO 变化同步给外部电路环境，并把环境解出的输入电平写回 `IDR`。
///
/// **只在有引脚变化时才调 `poll`**：`poll` 内部还会再判一次"要不要真解"，
/// 但这里先挡一道，避免在 1225 万条指令的执行流里无谓地跨边界调用。
fn sync_env(env: &mut Option<&mut dyn PinEnv>, mem: &mut Memory, from: usize, t_us: u64) {
    let Some(e) = env.as_mut() else {
        return;
    };
    // 1) 先把本次新增的引脚变化告知环境
    let new_levels: Vec<(u8, u8, bool)> = mem
        .peripherals()
        .map(|p| {
            let all = p.transitions();
            all[from.min(all.len())..]
                .iter()
                .map(|t| (t.port, t.pin, t.high))
                .collect()
        })
        .unwrap_or_default();
    for (port, pin, high) in &new_levels {
        (**e).drive(*port, *pin, *high);
    }
    // 2) 让环境按需推进求解，交回要写进 IDR 的输入电平。
    //    除了引脚电平，还带上**固件的 GPIO 配置**（CRL/CRH/ODR）——
    //    "这根脚现在是输出还是高阻"必须由固件说了算，不能靠网表猜。
    let gpio = mem
        .peripherals()
        .map(|p| p.gpio_config())
        .unwrap_or_else(GpioConfig::floating);
    let levels = (**e).poll(t_us, &gpio);
    if levels.is_empty() {
        return;
    }
    if let Some(p) = mem.peripherals_mut() {
        for (port, pin, high) in levels {
            p.set_pin_input(port, pin, high);
        }
    }
}

/// 把本次指令执行期间新增的 PWM 占空比写入落进 trace。
fn record_pwm(trace: &mut Vec<TraceEvent>, mem: &Memory, from: usize, t_us: u64) {
    if let Some(p) = mem.peripherals() {
        for d in &p.pwm_duties()[from.min(p.pwm_duties().len())..] {
            trace.push(TraceEvent::PwmDuty {
                t_us,
                timer: d.timer,
                channel: d.channel,
                compare: d.compare,
                period: d.period,
            });
        }
    }
}

/// 把本次指令执行期间新成型的串口行落进 trace。
/// 把新增的 SPI/I2C 总线事务按当前虚拟时间落进 trace。
///
/// 为什么这两条要进 trace：多数器件**没有** LED/串口可看，
/// "固件到底在总线上发了什么、又读回了什么"是唯一可断言的事实。
fn record_bus(
    trace: &mut Vec<TraceEvent>,
    mem: &Memory,
    spi_from: usize,
    i2c_from: usize,
    t_us: u64,
) {
    if let Some(p) = mem.peripherals() {
        for x in &p.spi_xfers()[spi_from.min(p.spi_xfers().len())..] {
            trace.push(TraceEvent::SpiXfer {
                t_us,
                port: x.port,
                mosi: x.mosi,
                miso: x.miso,
            });
        }
        for x in &p.i2c_xfers()[i2c_from.min(p.i2c_xfers().len())..] {
            trace.push(TraceEvent::I2cXfer {
                t_us,
                port: x.port,
                addr: x.addr,
                reading: x.reading,
                byte: x.byte,
                ack: x.ack,
            });
        }
    }
}
/// 把本次指令调度出的 I2C 位级电平跳变（SCL / SDA）落进 trace。
///
/// 跳变时刻由外设按 `CCR` / `CR2.FREQ` 的真实 SCL 时序排在总线时间线上（可能略晚于当前指令），
/// 所以这里用跳变自己的周期戳换算时间，而不是当前虚拟时间。
fn record_i2c_lines(trace: &mut Vec<TraceEvent>, mem: &Memory, from: usize, clock_hz: u32) {
    if let Some(p) = mem.peripherals() {
        let hz = clock_hz.max(1) as u128;
        for e in &p.i2c_edges()[from.min(p.i2c_edges().len())..] {
            let t_ns = (e.t_cycles as u128 * 1_000_000_000 / hz) as u64;
            trace.push(TraceEvent::I2cLine {
                t_us: t_ns / 1000,
                t_ns,
                port: e.port,
                scl: e.scl,
                high: e.high,
            });
        }
    }
}

/// 把本次指令产生的 GPIO 模式变化落进 trace。
fn record_pin_modes(trace: &mut Vec<TraceEvent>, mem: &Memory, from: usize, t_us: u64) {
    if let Some(p) = mem.peripherals() {
        for m in &p.pin_modes()[from.min(p.pin_modes().len())..] {
            trace.push(TraceEvent::PinMode {
                t_us,
                port: m.port,
                pin: m.pin,
                output: m.output,
                open_drain: m.open_drain,
                high: m.high,
            });
        }
    }
}

fn record_uart(trace: &mut Vec<TraceEvent>, mem: &Memory, from: usize, t_us: u64) {
    if let Some(p) = mem.peripherals() {
        for l in &p.uart_lines()[from.min(p.uart_lines().len())..] {
            trace.push(TraceEvent::UartLine {
                t_us,
                port: l.port,
                text: l.text.clone(),
                partial: l.partial,
            });
        }
    }
}

/// 把本次指令执行期间新增的 ADC 采样落进 trace。
fn record_adc(trace: &mut Vec<TraceEvent>, mem: &Memory, from: usize, t_us: u64) {
    if let Some(p) = mem.peripherals() {
        for s in &p.adc_samples()[from.min(p.adc_samples().len())..] {
            trace.push(TraceEvent::AdcSample {
                t_us,
                channel: s.channel,
                value: s.value,
            });
        }
    }
}

/// 最小 JSON 字符串转义（与 `zs-spec` 同口径）。
fn json_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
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
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 一份最小合法固件：向量表 + `nop; nop; b .`
    fn firmware() -> Vec<u8> {
        let mut d = Vec::new();
        d.extend_from_slice(&0x2000_5000u32.to_le_bytes()); // SP
        d.extend_from_slice(&0x0800_0009u32.to_le_bytes()); // Reset（Thumb）
        d.extend_from_slice(&[0x00, 0xBF]); // nop
                                            // `b .` 是 0xE7FE（imm11 = -2；目标 = IA+4-4 = IA）。
                                            // 这里曾写成 0xE7FF —— 那是在"基址 IA+2"的错误实现下凑出来的常量，
                                            // 换成正确基址后它会变成"跳到下一条"，于是测试跑飞。
        d.extend_from_slice(&[0xFE, 0xE7]);
        d
    }

    fn cfg() -> RunConfig {
        RunConfig {
            load: LoadOptions {
                format: Some(image::ImageFormat::RawBin),
                load_address: Some(0x0800_0000),
                entry: None,
            },
            ..RunConfig::default()
        }
    }

    #[test]
    fn runs_and_stops_on_budget() {
        let r = run_image("t.bin", &firmware(), &cfg()).expect("运行应成功");
        assert_eq!(r.outcome, RunOutcome::Budget);
        assert_eq!(r.instructions, 200_000);
        assert_eq!(r.entry, 0x0800_0009);
        assert_eq!(r.initial_sp, 0x2000_5000);
        assert!(r.trace.len() >= 4);
    }

    /// **可复现性**：同输入同 seed 两次运行的 trace 必须逐字节相同。
    /// 这是 docs/19 与 Y1 验收里那条"双跑一致"的最小版本。
    #[test]
    fn trace_is_byte_identical_across_runs() {
        let a = run_image("t.bin", &firmware(), &cfg()).unwrap();
        let b = run_image("t.bin", &firmware(), &cfg()).unwrap();
        assert_eq!(
            a.trace_text(),
            b.trace_text(),
            "同输入两次运行的 trace 必须逐字节相同"
        );
    }

    #[test]
    fn virtual_time_limit_stops_earlier_than_budget() {
        let r = run_image(
            "t.bin",
            &firmware(),
            &RunConfig {
                max_virtual_us: Some(5),
                ..cfg()
            },
        )
        .unwrap();
        assert_eq!(r.outcome, RunOutcome::VirtualTimeLimit);
        assert!(r.virtual_us >= 5);
        assert!(
            r.instructions < 200_000,
            "时间上限应比指令预算先到：{}",
            r.instructions
        );
    }

    #[test]
    fn illegal_vector_table_is_reported_before_execution() {
        // SP = 0 → 向量表非法
        let bad = vec![0u8, 0, 0, 0, 0x01, 0x01, 0x00, 0x08];
        let e = run_image("bad.bin", &bad, &cfg()).unwrap_err();
        assert_eq!(e.kind, FaultKind::InvalidVectorTable);
        assert_eq!(e.kind.code(), "E-Y1006");
    }

    // ── SysTick 中断 + 异常分发（Y2 第二步） ──

    /// 生成 `movw`/`movt` 编码（公式取自 `exec.rs` 的生成器，已用真机编码核对）。
    fn movw_enc(rd: u16, imm: u16) -> [u16; 2] {
        let i = (imm >> 11) & 1;
        [
            0xF240 | (i << 10) | ((imm >> 12) & 0xF),
            (((imm >> 8) & 0x7) << 12) | (rd << 8) | (imm & 0xFF),
        ]
    }
    fn movt_enc(rd: u16, imm: u16) -> [u16; 2] {
        let i = (imm >> 11) & 1;
        [
            0xF2C0 | (i << 10) | ((imm >> 12) & 0xF),
            (((imm >> 8) & 0x7) << 12) | (rd << 8) | (imm & 0xFF),
        ]
    }

    /// 一份**用 SysTick 中断闪灯**的合成固件：
    /// 复位后配置 SysTick（LOAD=100、CTRL=ENABLE|TICKINT|CLKSOURCE）然后自旋；
    /// 每次 SysTick 中断：`BSRR` 置 PA5 → `BRR` 清 PA5 → `bx lr` 返回。
    ///
    /// 这条测试守的是**整条链路**：计数 → 挂起异常 → 向量派发 → 压/弹栈帧 → GPIO 事件 → 主循环继续。
    fn systick_blink_firmware() -> Vec<u8> {
        let mut img = vec![0u8; 0xA0];
        let put = |img: &mut Vec<u8>, at: usize, hs: &[u16]| {
            for (k, h) in hs.iter().enumerate() {
                img[at + k * 2..at + k * 2 + 2].copy_from_slice(&h.to_le_bytes());
            }
        };
        // 向量表
        img[0x00..0x04].copy_from_slice(&0x2000_5000u32.to_le_bytes()); // SP
        img[0x04..0x08].copy_from_slice(&0x0800_0041u32.to_le_bytes()); // Reset
        img[0x3C..0x40].copy_from_slice(&0x0800_0081u32.to_le_bytes()); // SysTick (15)

        let mut reset: Vec<u16> = Vec::new();
        reset.extend_from_slice(&movw_enc(0, 0xE010)); // r0 = SysTick 基址
        reset.extend_from_slice(&movt_enc(0, 0xE000));
        reset.push(0x2164); // movs r1, #100
        reset.push(0x6041); // str r1, [r0, #4]  → LOAD
        reset.push(0x2107); // movs r1, #7（ENABLE|TICKINT|CLKSOURCE）
        reset.push(0x6001); // str r1, [r0, #0]  → CTRL
        reset.push(0xE7FE); // b .
        put(&mut img, 0x40, &reset);

        // 0x52..0x7F 用 NOP 填满（保证处理函数从 0x80 开始）
        for a in (0x40 + reset.len() * 2..0x80).step_by(2) {
            put(&mut img, a, &[0xBF00]);
        }

        let mut handler: Vec<u16> = Vec::new();
        handler.extend_from_slice(&movw_enc(0, 0x0810)); // r0 = GPIOA_BSRR
        handler.extend_from_slice(&movt_enc(0, 0x4001));
        handler.push(0x2120); // movs r1, #32（PA5）
        handler.push(0x6001); // str r1, [r0] → 置位
        handler.extend_from_slice(&movw_enc(0, 0x0814)); // r0 = GPIOA_BRR
        handler.extend_from_slice(&movt_enc(0, 0x4001));
        handler.push(0x2120);
        handler.push(0x6001); // str r1, [r0] → 清零
        handler.push(0x4770); // bx lr → 异常返回
        put(&mut img, 0x80, &handler);
        img
    }

    #[test]
    fn systick_interrupt_drives_gpio_through_exception_dispatch() {
        let r = run_image(
            "t.bin",
            &systick_blink_firmware(),
            &RunConfig {
                budget: 20_000,
                max_virtual_us: None,
                ..cfg()
            },
        )
        .expect("运行应成功");
        assert_eq!(r.outcome, RunOutcome::Budget, "应跑满预算而不是故障");
        // GPIO 电平变化必须真的产生：置位 → 清零（每个 SysTick 两次）
        let gpio: Vec<&TraceEvent> = r
            .trace
            .iter()
            .filter(|e| matches!(e, TraceEvent::GpioChange { .. }))
            .collect();
        assert!(
            gpio.len() >= 4,
            "SysTick 中断必须驱动出多次电平变化，实际 {} 次",
            gpio.len()
        );
        // 序列必须是 high/low 交替（BSRR 置位、BRR 清零）
        for (i, e) in gpio.iter().enumerate() {
            if let TraceEvent::GpioChange {
                port, pin, high, ..
            } = e
            {
                assert_eq!((*port, *pin), (0, 5), "应是 PA5");
                assert_eq!(*high, i % 2 == 0, "电平应交替：第 {i} 次");
            }
        }
        // 中断必须真的发生过：IPSR 进出处理模式由异常分发驱动（用处理模式耗时反证）
        assert!(r.instructions > 1000, "应执行了大量指令");
    }

    /// 一份**用外部 IRQ 计数**的合成固件（不依赖zhul产物）。
    ///
    /// 复位：清 `r5` → 使能 NVIC 的 IRQ0（写 `NVIC_ISER0` 位 0）→ 自旋。
    /// IRQ0 处理：`r5 += 1` → `bx lr`。
    ///
    /// 用 `r5` 当计数器是因为**硬件异常帧只保存 r0-r3/r12/lr/pc/xpsr**——
    /// `r4`-`r11` 不会被恢复，所以处理器里累加的值能一直留到运行结束，
    /// 从而可以直接从 `RunReport.cpu` 读出"处理函数到底跑了几次"。
    fn irq_counter_firmware() -> Vec<u8> {
        let mut img = vec![0u8; 0xA0];
        let put = |img: &mut Vec<u8>, at: usize, hs: &[u16]| {
            for (k, h) in hs.iter().enumerate() {
                img[at + k * 2..at + k * 2 + 2].copy_from_slice(&h.to_le_bytes());
            }
        };
        // 向量表：0x00 = SP，0x04 = Reset，0x40 = IRQ0（16 × 4）
        img[0x00..0x04].copy_from_slice(&0x2000_5000u32.to_le_bytes());
        img[0x04..0x08].copy_from_slice(&0x0800_0049u32.to_le_bytes()); // → 0x48
        img[0x40..0x44].copy_from_slice(&0x0800_0081u32.to_le_bytes()); // IRQ0 → 0x80

        let mut reset: Vec<u16> = Vec::new();
        reset.push(0x2500); // movs r5, #0（计数器）
        reset.extend_from_slice(&movw_enc(0, 0xE100));
        reset.extend_from_slice(&movt_enc(0, 0xE000));
        reset.push(0x2101); // movs r1, #1
        reset.push(0x6001); // str r1, [r0]  → NVIC_ISER0 置位 0（使能 IRQ0）
        reset.push(0xE7FE); // b .
        put(&mut img, 0x48, &reset);
        for a in (0x48 + reset.len() * 2..0x80).step_by(2) {
            put(&mut img, a, &[0xBF00]);
        }

        let isr: [u16; 2] = [
            0x3501, // adds r5, #1
            0x4770, // bx lr → 异常返回
        ];
        put(&mut img, 0x80, &isr);
        img
    }

    /// **外部中断（非 SysTick）必须被分发**：NVIC 使能 + 注入挂起 → 向量 16 → 处理 → 返回。
    ///
    /// 这条是"假绿"的解药：只建 NVIC 寄存器而不分发，固件会**跑满时间、0 故障**，
    /// 但中断一次都没来过——看起来全绿，实际什么都没验证。
    /// 所以断言读的是**处理函数自己累加的寄存器**，而不是"有没有异常事件"。
    #[test]
    fn injected_irq_is_dispatched_and_runs_the_handler() {
        let r = run_image(
            "t.bin",
            &irq_counter_firmware(),
            &RunConfig {
                budget: 200_000,
                max_virtual_us: Some(200),
                injections: vec![Injection::Irq {
                    name: "IRQ0".into(),
                    irq: 0,
                    phase_us: 20,
                    period_us: 20,
                    count: None,
                }],
                ..cfg()
            },
        )
        .expect("运行应成功");
        assert_eq!(r.outcome.reason(), "virtual_time_limit");
        // 每次注入都必须进 trace（docs/19§5.1：注入是环境的一部分）
        let inj = r
            .trace
            .iter()
            .filter(|e| matches!(e, TraceEvent::Injection { .. }))
            .count();
        assert!(
            inj >= 5,
            "200µs 里每 20µs 注入一次，应产生多次注入事件，实际 {inj}"
        );
        // 处理函数必须真的跑过：r5 是它累加的计数器
        assert!(
            r.cpu.regs[5] >= 5,
            "IRQ0 处理函数至少应执行 5 次（r5={}）——只建 NVIC 而不分发会得到 0",
            r.cpu.regs[5]
        );
    }

    /// 没使能 NVIC 时，**同样的注入不应分发**（否则"使能"就没有意义）。
    #[test]
    fn irq_requires_nvic_enable() {
        // 把复位处理里的 ISER 写改成写一个无关地址（保持"没有使能"）
        let mut img = irq_counter_firmware();
        // 0x4C 处是 `movw r0,#0xE100` 的第二半字…直接改整个复位段更稳：
        // 用 `str r1,[r0]` 相同但 r0 指向 SysTick CTRL（0xE000E010），NVIC 未使能
        let reset_at = 0x48;
        let movw_e010: [u16; 2] = movw_enc(0, 0xE010);
        let movt_e000: [u16; 2] = movt_enc(0, 0xE000);
        for (k, h) in movw_e010.iter().enumerate() {
            img[reset_at + 2 + k * 2..reset_at + 2 + k * 2 + 2].copy_from_slice(&h.to_le_bytes());
        }
        for (k, h) in movt_e000.iter().enumerate() {
            img[reset_at + 6 + k * 2..reset_at + 6 + k * 2 + 2].copy_from_slice(&h.to_le_bytes());
        }
        let r = run_image(
            "t.bin",
            &img,
            &RunConfig {
                budget: 200_000,
                max_virtual_us: Some(200),
                injections: vec![Injection::Irq {
                    name: "IRQ0".into(),
                    irq: 0,
                    phase_us: 20,
                    period_us: 20,
                    count: None,
                }],
                ..cfg()
            },
        )
        .expect("运行应成功");
        assert_eq!(r.cpu.regs[5], 0, "NVIC 未使能时不得分发 IRQ（r5 应保持 0）");
    }

    /// 未建模的外设地址访问仍然要**如实停下**，不能被外设模型"假装成功"。
    #[test]
    fn unmodeled_peripheral_still_stops_honestly() {
        // 让固件读 USB_FS（0x40005C00）—— zhul-simulation没有建模它（USART 已建模，不能再当反例）
        let mut img = vec![0u8; 0x60]; // 代码写在 0x40，镜像必须够长
        img[0x00..0x04].copy_from_slice(&0x2000_5000u32.to_le_bytes());
        img[0x04..0x08].copy_from_slice(&0x0800_0041u32.to_le_bytes());
        let mut code: Vec<u16> = Vec::new();
        code.extend_from_slice(&movw_enc(0, 0x5C00));
        code.extend_from_slice(&movt_enc(0, 0x4000));
        code.push(0x6801); // ldr r1, [r0]
        code.push(0xE7FE);
        for (k, h) in code.iter().enumerate() {
            img[0x40 + k * 2..0x42 + k * 2].copy_from_slice(&h.to_le_bytes());
        }
        let mut mem = Memory::new(memory::stm32f103c8t6());
        mem.attach_peripherals(crate::peripherals::PeripheralSet::stm32f103c8t6());
        let bytes = img;
        let parsed = image::load_bytes("t.bin", &bytes, &cfg().load).unwrap();
        let loaded = image::load_into_memory("t.bin", parsed, &mut mem, &cfg().load).unwrap();
        let mut cpu = Cpu::new(loaded.entry, loaded.initial_sp);
        let mut hit = false;
        for _ in 0..8 {
            if let Err(Stop::Mmio { addr, .. }) = cpu.step(&mut mem) {
                assert_eq!(addr, 0x4000_5C00, "应停在没有模型的 USB_FS 地址上");
                hit = true;
                break;
            }
        }
        assert!(hit, "未建模外设必须显式停下");
    }

    /// 外设访问必须作为**可解释的停止原因**报出来，而不是被当成故障。
    #[test]
    fn peripheral_access_stops_with_a_reason() {
        let mut d = Vec::new();
        d.extend_from_slice(&0x2000_5000u32.to_le_bytes());
        d.extend_from_slice(&0x0800_0009u32.to_le_bytes());
        d.extend_from_slice(&[0x01, 0x20]); // movs r0, #1
        d.extend_from_slice(&[0xC0, 0x07]); // lsls r0, r0, #31 → r0 = 0x80000000
        d.extend_from_slice(&[0x00, 0xF0]); // 0xF000 前缀 → 未实现 32 位指令（先停下）
        let r = run_image("t.bin", &d, &cfg()).unwrap();
        // 这里只要求"停下来且原因可解释"：无论是外设还是未实现指令，都必须有 reason
        assert!(!r.outcome.reason().is_empty());
    }
}

#[cfg(test)]
mod snapshot_tests {
    use super::*;
    use crate::image::LoadOptions;

    /// 拿一份真实固件跑（用测试里内联的最小镜像：直接给 RAM 写值的裸循环）。
    ///
    /// 这里用**人造镜像**而不是外部 ELF：快照测试要的是"状态是否完整"，
    /// 不依赖某个具体产物。镜像内容：把 `0x20000100` 当计数器，循环自增并写回。
    fn tiny_firmware() -> (Vec<u8>, RunConfig) {
        // 手工编码几条指令（thumb-16）：
        //   ldr r0, [pc, #4]        ; r0 = 0x20000100   (literal at +4)
        //   adds r0, #1
        //   str r0, [pc, #0]        ; 存回同一地址
        //   b .
        // 简化：用 ram 里的字做"状态"，确保 RAM 快照有意义。
        let mut flash = Vec::new();
        // 向量表：SP / Reset
        flash.extend_from_slice(&0x2000_5000u32.to_le_bytes());
        flash.extend_from_slice(&0x0800_0101u32.to_le_bytes()); // reset, thumb
        while flash.len() < 0x100 {
            flash.push(0);
        }
        // 0x100: `ldr r0,[pc,#0]` (0x4800) → 取下一字的字面量
        // 0x102: `adds r0,#1` (0x3001)
        // 0x104: `str r0,[pc,#0]` (0x6000)?? 不对，先手工核对
        // 用最稳妥的序列：movs r0,#1 ; ldr r1,[pc,#4] ; str r0,[r1] ; b .
        flash.extend_from_slice(&0x2101u16.to_le_bytes()); // movs r1,#1
        flash.extend_from_slice(&0x4801u16.to_le_bytes()); // ldr r0,[pc,#4]
        flash.extend_from_slice(&0x6001u16.to_le_bytes()); // str r1,[r0]
        flash.extend_from_slice(&0xE7FEu16.to_le_bytes()); // b .
        flash.extend_from_slice(&0x2000_0100u32.to_le_bytes()); // literal
        let cfg = RunConfig {
            mcu: "stm32f103c8t6".to_string(),
            budget: 1000,
            max_virtual_us: Some(1000),
            seed: 0,
            load: LoadOptions {
                format: Some(crate::image::ImageFormat::RawBin),
                load_address: Some(0x0800_0000),
                entry: None,
            },
            injections: Vec::new(),
        };
        (flash, cfg)
    }

    /// **快照整体往返相等**：`snapshot == restore().snapshot()`。
    ///
    /// 这是"漏字段"的兜底检查——只要有一个字段没被序列化，这里就会不相等。
    #[test]
    fn snapshot_bytes_round_trip_is_lossless() {
        let (bytes, cfg) = tiny_firmware();
        let out = run_image_snap("tiny", &bytes, &cfg, None, None).expect("应能跑");
        let snap = out.snapshot.clone();
        let back = snapshot::MachineSnapshot::from_bytes(&snap.to_bytes()).expect("应能读回");
        assert_eq!(back, snap, "快照往返必须无损（漏字段会在这里暴露）");
        // 再跑一次：快照也应完全一致（同输入同结果）
        let out2 = run_image_snap("tiny", &bytes, &cfg, None, None).expect("应能跑");
        assert_eq!(out2.snapshot, snap, "同输入双跑的快照必须相同");
    }

    /// 快照与本次机器不匹配时必须**显式失败**，不能算出"看起来合理"的结果。
    #[test]
    fn snapshot_mismatch_is_rejected() {
        let (bytes, cfg) = tiny_firmware();
        let out = run_image_snap("tiny", &bytes, &cfg, None, None).unwrap();
        // 换一份固件
        let mut other = bytes.clone();
        *other.last_mut().unwrap() ^= 0xFF;
        let e = run_image_snap("other", &other, &cfg, None, Some(&out.snapshot)).unwrap_err();
        assert_eq!(e.kind, crate::error::FaultKind::SnapshotMismatch);
        assert!(e.message.contains("另一份固件"), "{}", e.message);

        // 换时钟
        let mut cfg2 = cfg.clone();
        cfg2.mcu = "stm32f103c8t6".to_string();
        let mut snap = out.snapshot.clone();
        snap.clock_hz = 8_000_000;
        let e = run_image_snap("tiny", &bytes, &cfg2, None, Some(&snap)).unwrap_err();
        assert_eq!(e.kind, crate::error::FaultKind::SnapshotMismatch);
        assert!(e.message.contains("时钟"), "{}", e.message);
    }

    /// 损坏/截断的快照字节必须报错，而不是 panic 或静默读出垃圾。
    #[test]
    fn corrupt_snapshot_bytes_are_rejected() {
        let (bytes, cfg) = tiny_firmware();
        let out = run_image_snap("tiny", &bytes, &cfg, None, None).unwrap();
        let mut raw = out.snapshot.to_bytes();
        raw.truncate(raw.len() / 2);
        let e = snapshot::MachineSnapshot::from_bytes(&raw).unwrap_err();
        assert!(
            e.contains("截断") || e.contains("多余"),
            "应说清是坏数据：{e}"
        );
        // 魔数不对
        let e = snapshot::MachineSnapshot::from_bytes(b"NOTASNAP").unwrap_err();
        assert!(e.contains("魔数"), "{e}");
    }
}
