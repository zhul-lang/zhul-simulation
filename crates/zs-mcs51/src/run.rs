//! 运行循环与可观测事件：装载 zhul 产物 → 执行 MCS-51 → 产出**可断言事件**。
//!
//! 事件是仿真的对外接口（与 `zs-core` 的 trace 同思路）：
//! - [`Event::Pin`]：端口输出锁存变化（`gpio:P3.4=high` 这类断言的基础）；
//! - [`Event::XfrWrite`]：STC8H 扩展 SFR 写（PWM/UART/ADC 寄存器序列可逐字节断言）；
//! - [`Event::PwmDuty`]：`EGR.UG` 生效后某通道的占空比（千分比），用于"呼吸灯在扫"这类断言。
//!
//! **不声称的东西**：不做电气求解（引脚 = 输出锁存）、只有一层中断（不嵌套/不建模优先级）、不建模 UART 逐位时序，
//! 所以本 crate 的结论只能是**仿真级**；真板对照见 zhul 仓库 `docs/28-8051上板验证待办.md`。

use zs_core::error::Result;
use zs_core::image::{load_bytes, Image, LoadOptions};

use crate::bus::Bus;
use crate::cpu::{Cpu, CpuState, Step};
use crate::stc8h::{Stc8h, Timer0};

/// 8051 的复位向量固定为 0（此处放 `LJMP main`，zhul 产物就是这样）。
pub const RESET_VECTOR: u16 = 0x0000;
/// `SP` 复位值（SFR `81H`）。
const SFR_SP: u8 = 0x81;

/// 一次可断言事件。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    /// 端口某位输出锁存变化。
    Pin {
        t_us: u64,
        port: u8,
        bit: u8,
        high: bool,
    },
    /// STC8H XFR 写（`FEC0H` 段，已通过 EAXFR 门控）。
    XfrWrite { t_us: u64, addr: u16, value: u8 },
    /// `PWMA_EGR.UG` 生效后某通道的占空比（千分比）。
    PwmDuty {
        t_us: u64,
        channel: u8,
        permille: u16,
    },
    /// UART1 发出一个字节（写 `SBUF` 即视为发送完成；**不建模波特率/逐位时序**）。
    UartTx { t_us: u64, byte: u8 },
}

impl Event {
    /// 事件发生时刻（虚拟微秒）。
    pub fn t_us(&self) -> u64 {
        match self {
            Event::Pin { t_us, .. }
            | Event::XfrWrite { t_us, .. }
            | Event::PwmDuty { t_us, .. }
            | Event::UartTx { t_us, .. } => *t_us,
        }
    }
}

/// 停止原因。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopReason {
    /// 执行到 `SJMP $`（固件的停机惯用法）。
    Halted,
    /// 用完指令预算（长循环固件的正常结局）。
    StepBudget,
    /// 用完虚拟时钟预算（`Config::max_cycles`；定时器固件用它）。
    CycleBudget,
}

/// 运行配置。
#[derive(Debug, Clone)]
pub struct Config {
    /// 指令预算（默认 2,000,000；zhul 的 LED 固件内层循环约 51 万条/次翻转）。
    pub max_steps: u64,
    /// 事件上限（防止 trace 无限增长；超出后**继续执行但不再记录**）。
    pub trace_limit: usize,
    /// 入口覆盖（缺省 = [`RESET_VECTOR`]，即 8051 复位行为）。
    pub entry: Option<u16>,
    /// 虚拟时钟上限（机器周期数；`None` 不看时间）。定时器固件用它比指令预算更直观：
    /// 24 MHz 下 1 ms ≈ 2000 个机器周期（1 机器周期 = 12 时钟）。
    pub max_cycles: Option<u64>,
    /// SYSclk（仅用于把机器周期换算成虚拟时间；缺省 24 MHz 与 zhul 板级夹具一致）。
    pub clock_hz: u32,
    /// **UART1 接收数据**（仿真侧的"外部世界发来的字节"）：按 FIFO 逐字节装进 `SBUF`
    /// 并置 `RI`；固件 `match console.read()`（轮询 `JNB RI` + 读 `SBUF` + 软件清 RI）即可收到。
    /// **不建模波特率/逐位时序**，也不建模 UART 接收中断（见 `docs/25` M11）。
    pub uart_rx: Vec<u8>,
    /// 遇到 `SJMP $` 时是否直接收尾（缺省 `true`，与"停机惯用法"一致）。
    /// **中断驱动的固件要设 `false`**：`fn main() { loop {} }` 就是一条 `SJMP $`，
    /// 真机上它是"空转等中断"，仿真里必须让它继续烧机器周期、好让定时器中断能进来。
    pub stop_on_self_jump: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            max_steps: 2_000_000,
            trace_limit: 100_000,
            entry: None,
            max_cycles: None,
            clock_hz: 24_000_000,
            uart_rx: Vec::new(),
            stop_on_self_jump: true,
        }
    }
}

/// 机器快照（最小形态：CPU 状态；外设/存储器快照留到后续切片）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Snapshot {
    pub cpu: CpuState,
}

/// **固件引脚 → 外部电路**的接缝（依赖倒置：zs-mcs51 不依赖 `zs-net`）。
///
/// 与 `zs-core::run::PinEnv` 同一思路，但 8051 没有 `GPIOx_CRL/ODR` 那套配置寄存器：
/// - [`drive`](PinEnv::drive)：固件把 `Pn.m` 驱动成高/低（端口锁存变化时调用）；
/// - [`poll`](PinEnv::poll)：环境返回"要写回固件的输入电平"——**8051 侧暂不支持读回**
///   （STC8H 的准双向口读回语义还没建模），实现可返回空；
/// - [`solves`](PinEnv::solves)：环境解了多少次（报告用）。
///
/// 8051 的引脚名口径是 **`P3.4`**（数字端口 + 点），与 trace 的 `pin` 事件一致。
pub trait PinEnv {
    fn drive(&mut self, port: u8, bit: u8, high: bool);
    fn poll(&mut self, _t_us: u64) -> Vec<(u8, u8, bool)> {
        Vec::new()
    }
    fn solves(&self) -> u64 {
        0
    }
}

/// 一次运行的结果。
#[derive(Debug, Clone)]
pub struct Report {
    pub events: Vec<Event>,
    pub steps: u64,
    pub stop: StopReason,
    pub cpu: CpuState,
    /// 累计机器周期（1 机器周期 = 12 个 SYSclk 时钟）。
    pub clock_cycles: u64,
    /// 停止时的 PWMA 寄存器镜像（便于断言"最后写进去的 ARR/PSCR"）。
    pub pwma_arr: u16,
    pub pwma_pscr: u16,
    pub pwma_eno: u8,
    pub pwma_cr1: u8,
}

/// 从 Intel HEX / SREC / ELF / 裸 BIN 字节装载并运行（文件标签只用于诊断报文）。
pub fn run_hex(label: &str, bytes: &[u8], cfg: &Config) -> Result<Report> {
    let image = load_bytes(label, bytes, &LoadOptions::default())?;
    run_image(&image, cfg)
}

/// 从已解析的镜像运行。
pub fn run_image(image: &Image, cfg: &Config) -> Result<Report> {
    run_image_with_env(image, cfg, None)
}

/// 从已解析的镜像运行，并接上外部电路环境（`zs test` 的 `circuit.cosim: true` 用它）。
pub fn run_image_with_env(
    image: &Image,
    cfg: &Config,
    mut env: Option<&mut dyn PinEnv>,
) -> Result<Report> {
    let mut bus = Bus::new();
    bus.clock_hz = cfg.clock_hz;
    // 复位值：SP = 07H（其余 SFR/DATA 为 0）。
    bus.write_direct(SFR_SP, 0x07);
    let segments: Vec<(u32, Vec<u8>)> = image
        .segments
        .iter()
        .map(|s| (s.addr, s.data.clone()))
        .collect();
    bus.load_segments(&segments)?;

    if !cfg.uart_rx.is_empty() {
        bus.push_uart_rx(&cfg.uart_rx);
    }
    let entry = cfg
        .entry
        .or_else(|| image.entry.map(|e| e as u16))
        .unwrap_or(RESET_VECTOR);
    let mut cpu = Cpu::new(entry);
    let mut stc = Stc8h::new();
    let mut timer0 = Timer0::new();
    let mut events: Vec<Event> = Vec::new();
    let mut stop = StopReason::StepBudget;
    // 机器周期 → 虚拟微秒（1 机器周期 = 12 个 SYSclk 时钟）。
    let now_us = |cycles: u64| -> u64 {
        if cfg.clock_hz == 0 {
            0
        } else {
            cycles.saturating_mul(12).saturating_mul(1_000_000) / u64::from(cfg.clock_hz)
        }
    };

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
        let _ = std::thread::Builder::new()
            .name("zs-uart-stdin-mcs51".to_string())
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
    let limit_us = cfg.max_cycles.map(&now_us).unwrap_or(0);
    let mut stream_buf = std::io::BufWriter::new(std::io::stderr());
    let mut uart_line_buf: Vec<u8> = Vec::new();
    let emit_uart_line = |buf: &mut Vec<u8>, t_us: u64, out: &mut std::io::BufWriter<std::io::Stderr>| {
        if buf.is_empty() {
            return;
        }
        if buf.last() == Some(&b'\r') {
            buf.pop();
        }
        let raw = String::from_utf8_lossy(buf);
        let mut esc = String::with_capacity(raw.len() + 8);
        for ch in raw.chars() {
            match ch {
                '\\' => esc.push_str("\\\\"),
                '"' => esc.push_str("\\\""),
                '\n' => esc.push_str("\\n"),
                '\r' => esc.push_str("\\r"),
                '\t' => esc.push_str("\\t"),
                c if (c as u32) < 0x20 => {}
                c => esc.push(c),
            }
        }
        buf.clear();
        if !esc.is_empty() {
            use std::io::Write;
            let _ = writeln!(
                out,
                "ZS_EV {{\"t_us\":{t_us},\"kind\":\"uart_line\",\"port\":\"UART1\",\"text\":\"{esc}\"}}"
            );
            let _ = out.flush();
        }
    };

    while cpu.st.steps < cfg.max_steps {
        if let Some(ref rx) = stdin_rx {
            if rx.0.load(std::sync::atomic::Ordering::Acquire) {
                if let Ok(mut q) = rx.1.lock() {
                    if !q.is_empty() {
                        let bytes: Vec<u8> = q.drain(..).collect();
                        bus.push_uart_rx(&bytes);
                    }
                    rx.0.store(false, std::sync::atomic::Ordering::Release);
                }
            }
        }
        if let Some(limit) = cfg.max_cycles {
            if cpu.st.cycles >= limit {
                stop = StopReason::CycleBudget;
                break;
            }
        }
        if emit_progress && (cpu.st.steps & 0x3FFFF) == 0 {
            use std::io::Write;
            let _ = writeln!(
                stream_buf,
                "ZS_PROG {} {} {}",
                now_us(cpu.st.cycles),
                limit_us,
                cpu.st.steps
            );
            let _ = stream_buf.flush();
        }
        // 串口接收：队列里有字节且固件在听 ⇒ 装进 SBUF 并置 RI（轮询与接收中断共用）。
        // **中断服务期间不投递**：真机上一个字节要 138 µs 后才到，而仿真里投递是零成本的；
        // 若在 ISR 中途投递，ISR 末尾的 `ANL SCON,#0xFE`（清 RI）会把新字节的 RI 一起清掉，
        // 第二个字节就永远进不了中断（2026-11-16 联调发现）。
        if !cpu.in_isr {
            bus.service_uart_rx_irq();
        }
        // **中断派发**（只有一层、不嵌套）：
        //   ① ADC 完成（ADC_FLAG=ADC_CONTR.B5、EADC=IE.B5）⇒ 向量 **002BH**；
        //   ② Timer0 溢出（TF0=TCON.B5、ET0=IE.B1）⇒ 向量 **000BH**；
        //   ③ PWMA 更新事件（`PWMA_SR1(FEC5H).UIF=B0`、`PWMA_IER(FEC4H).UIE=B0`）⇒
        //      向量 **00D3H**（§12.3 p.373）。三者都要 `EA=1`；ADC 的 FLAG 与 PWMA 的 UIF
        //      都由 ISR 软件清（手册：ADC_FLAG / UIF「由软件清 0」），Timer0 的 TF0 硬件清。
        if !cpu.in_isr && bus.read_bit(0xAF) {
            // ADC_CONTR(0xBC) **不是**位寻址 SFR（只有地址为 8 的倍数的 SFR 才有位地址）⇒ 按字节取 B5。
            let adc_pending = bus.read_direct(0xBC) & 0x20 != 0 && bus.read_bit(0xAD);
            let pwm_sr1 = bus.xfr.get(&0xFEC5).copied().unwrap_or(0);
            let pwm_ier = bus.xfr.get(&0xFEC4).copied().unwrap_or(0);
            // 更新中断（UIF=B0）或比较中断（CC1IF..CC4IF=B1..B4）：共用向量 00D3H
            //（§22.7.8 p.816 / §22.7.9 p.817 / §12.3 p.373），按各自使能位判定。
            let pwm_pending = pwm_sr1 & pwm_ier & 0x1F != 0;
            if adc_pending {
                cpu.enter_isr(&mut bus, 0x002B);
            } else if bus.read_bit(0x8D) && bus.read_bit(0xA9) {
                bus.write_bit(0x8D, false);
                cpu.enter_isr(&mut bus, 0x000B);
            } else if pwm_pending {
                cpu.enter_isr(&mut bus, 0x00D3);
            } else {
                // UART1 中断（**RI 或 TI** + ES + EA）⇒ 向量 **0023H**（§12.3 p.372，次序 4）。
                // 8051 的串口中断请求是 `RI || TI`（§16.3.1 p.551，两者都不被硬件清）；
                // zhul 的 rx-only ISR 已在 task-287 补上中断源判定（RI=0 ⇒ 清 TI 返回），
                // 所以这里按硬件真值派发（见 zhul-simulation docs/25 M11）。
                let uart_rx_pending = bus.read_direct(0x98) & 0x03 != 0 && bus.read_bit(0xAC);
                if uart_rx_pending {
                    cpu.enter_isr(&mut bus, 0x0023);
                }
            }
        }
        let cycles_before = cpu.st.cycles;
        match cpu.step(&mut bus)? {
            Step::Halted => {
                if cfg.stop_on_self_jump {
                    stop = StopReason::Halted;
                    break;
                }
                // 中断驱动固件的 `loop {}`：继续空转（周期照常累计 ⇒ 定时器能溢出）。
            }
            Step::Continue => {}
        }
        // 串口接收：只在固件**读过 SCON**（在轮询接收状态）时才把下一个字节装进 SBUF 并置 RI——
        // 避免初始化阶段写 SCON 清 RI 之后预装的字节把"还没被读的字节"挤掉。
        // 定时器推进（Timer0 模式 0/1T；每个机器周期 = 12 个 SYSclk 时钟）⇒ 可能置 TF0，
        // 下一轮循环顶部派发中断（本模型只有一层、不嵌套）。
        bus.service_uart_rx_polled();
        // **发送完成计时**：`TI` 在一个字节时间（10 bit）后才置起（真机语义）。
        bus.now_cycles = cpu.st.cycles;
        bus.tick_uart_tx();
        let delta = cpu.st.cycles - cycles_before;
        timer0.advance(&mut bus, delta);
        stc.advance(&mut bus, delta);
        for change in bus.take_pin_events() {
            let t_us = now_us(cpu.st.cycles);
            if stream_events {
                use std::io::Write;
                let lv = if change.high { "high" } else { "low" };
                let _ = writeln!(
                    stream_buf,
                    "ZS_EV {{\"t_us\":{t_us},\"kind\":\"pin\",\"port\":{},\"pin\":{},\"level\":\"{lv}\"}}",
                    change.port, change.bit
                );
            }
            if events.len() < cfg.trace_limit {
                events.push(Event::Pin {
                    t_us,
                    port: change.port,
                    bit: change.bit,
                    high: change.high,
                });
            }
            // 固件驱动了引脚 ⇒ 交给外部电路（是否真有这根脚由环境自己决定）。
            if let Some(e) = env.as_deref_mut() {
                e.drive(change.port, change.bit, change.high);
            }
        }
        // 输入读回（8051 侧暂为空；接口先钉住，接 zs-net 时再补）。
        if let Some(e) = env.as_deref_mut() {
            for (port, bit, high) in e.poll(now_us(cpu.st.cycles)) {
                bus.set_pin_readback(port, bit, high);
            }
        }
        for byte in bus.take_uart_tx() {
            let t_us = now_us(cpu.st.cycles);
            if stream_events {
                if byte == b'\n' {
                    emit_uart_line(&mut uart_line_buf, t_us, &mut stream_buf);
                } else {
                    uart_line_buf.push(byte);
                    if uart_line_buf.len() >= 128 {
                        emit_uart_line(&mut uart_line_buf, t_us, &mut stream_buf);
                    }
                }
            }
            if events.len() < cfg.trace_limit {
                events.push(Event::UartTx { t_us, byte });
            }
        }
        for write in bus.take_xfr_writes() {
            if events.len() < cfg.trace_limit {
                events.push(Event::XfrWrite {
                    t_us: now_us(cpu.st.cycles),
                    addr: write.addr,
                    value: write.value,
                });
            }
            if let Some(duty) = stc.on_xfr_write(write.addr, write.value) {
                if events.len() < cfg.trace_limit {
                    events.push(Event::PwmDuty {
                        t_us: now_us(cpu.st.cycles),
                        channel: duty.channel,
                        permille: duty.permille,
                    });
                }
            }
            // `PWMA_EGR(FEC7H).UG=B0` 产生一次**更新事件** ⇒ 硬件置
            // `PWMA_SR1(FEC5H).UIF=B0`（§22.7.9 p.817；由软件写 0 清，zhul 的 ISR 负责清）。
            if write.addr == 0xFEC7 && write.value & 0x01 != 0 {
                let ier = bus.xfr.get(&0xFEC4).copied().unwrap_or(0);
                let ccer1 = bus.xfr.get(&0xFECC).copied().unwrap_or(0);
                let ccer2 = bus.xfr.get(&0xFECD).copied().unwrap_or(0);
                let mut sr1 = bus.xfr.get(&0xFEC5).copied().unwrap_or(0) | 0x01; // UIF
                // 通道 1..4 的输出使能位（CCER1：CC1E=B0/CC2E=B4；CCER2：CC3E=B0/CC4E=B4）。
                for ch in 1..=4u8 {
                    let out_en = match ch {
                        1 => ccer1 & 0x01 != 0,
                        2 => ccer1 & 0x10 != 0,
                        3 => ccer2 & 0x01 != 0,
                        _ => ccer2 & 0x10 != 0,
                    };
                    // 比较事件：本模型把"更新事件"当作一次周期边界，于是开了 CCxIE 的
                    // 输出通道在本次更新里各产生一次 CCxIF（§22.7.9 p.817 的语义简化）。
                    if out_en && ier & (1 << ch) != 0 {
                        sr1 |= 1 << ch;
                    }
                }
                bus.xfr.insert(0xFEC5, sr1);
            }
        }
    }
    if stream_events {
        emit_uart_line(&mut uart_line_buf, now_us(cpu.st.cycles), &mut stream_buf);
    }
    if emit_progress || stream_events {
        use std::io::Write;
        let _ = writeln!(
            stream_buf,
            "ZS_PROG {} {} {}",
            now_us(cpu.st.cycles),
            limit_us,
            cpu.st.steps
        );
        let _ = stream_buf.flush();
    }

    Ok(Report {
        events,
        steps: cpu.st.steps,
        stop,
        cpu: cpu.st,
        clock_cycles: cpu.st.cycles,
        pwma_arr: stc.pwma.arr,
        pwma_pscr: stc.pwma.pscr,
        pwma_eno: stc.pwma.eno,
        pwma_cr1: stc.pwma.cr1,
    })
}

impl Report {
    /// **映射到 `zs-core` 的统一 trace 事件**（CLI / case.yaml / 断言管道复用同一份 schema）：
    /// - `Event::Pin` ⇒ `GpioChange`（`gpio:P3.4=high` 这类断言的事件源）；
    /// - `Event::PwmDuty` ⇒ `PwmDuty`（`timer="PWMA"`、`period=1000`、`compare=permille`）；
    /// - `Event::UartTx` ⇒ 先攒行，遇 `\n` 成型为 `UartLine`（`port="UART1"`；`\r` 去掉）；
    /// - 末尾补 `RunStop` + `Summary`（与其它核的 trace 结构一致）。
    ///
    /// `XfrWrite` 是**8051 特有**的寄存器写事件，统一 trace 里不映射（用 `Report.events` 直接断言）。
    pub fn trace_events(&self, clock_hz: u32) -> Vec<zs_core::run::TraceEvent> {
        use zs_core::run::TraceEvent;
        let mut out = Vec::new();
        let mut line: Vec<u8> = Vec::new();
        let mut line_t: u64 = 0;
        for e in &self.events {
            match e {
                Event::Pin {
                    t_us,
                    port,
                    bit,
                    high,
                } => out.push(TraceEvent::Pin {
                    t_us: *t_us,
                    port: *port,
                    pin: *bit,
                    high: *high,
                }),
                Event::PwmDuty {
                    t_us,
                    channel,
                    permille,
                } => out.push(TraceEvent::PwmDuty {
                    t_us: *t_us,
                    timer: "PWMA",
                    channel: *channel,
                    compare: u32::from(*permille),
                    period: 1000,
                }),
                Event::UartTx { t_us, byte } => {
                    if line.is_empty() {
                        line_t = *t_us;
                    }
                    if *byte == b'\n' {
                        let mut text = String::from_utf8_lossy(&line).into_owned();
                        if text.ends_with('\r') {
                            text.pop();
                        }
                        out.push(TraceEvent::UartLine {
                            t_us: *t_us,
                            port: "UART1",
                            text,
                            partial: false,
                        });
                        line.clear();
                    } else {
                        line.push(*byte);
                    }
                }
                Event::XfrWrite { .. } => {}
            }
        }
        if !line.is_empty() {
            out.push(TraceEvent::UartLine {
                t_us: self.virtual_us(clock_hz),
                port: "UART1",
                text: String::from_utf8_lossy(&line).into_owned(),
                partial: true,
            });
            let _ = line_t;
        }
        out.push(TraceEvent::RunStop {
            t_us: self.virtual_us(clock_hz),
            reason: match self.stop {
                StopReason::Halted => "halted".to_string(),
                StopReason::StepBudget => "step_budget".to_string(),
                StopReason::CycleBudget => "cycle_budget".to_string(),
            },
            instructions: self.steps,
            cycles: self.clock_cycles,
            detail: format!("core=mcs51 steps={}", self.steps),
        });
        out.push(TraceEvent::Summary {
            t_us: self.virtual_us(clock_hz),
            instructions: self.steps,
            cycles: self.clock_cycles,
            faults: 0,
        });
        out
    }

    /// 虚拟时间（微秒；按 `clock_hz` 把机器周期换算，1 周期 = 12 时钟）。
    pub fn virtual_us(&self, clock_hz: u32) -> u64 {
        if clock_hz == 0 {
            return 0;
        }
        self.clock_cycles
            .saturating_mul(12)
            .saturating_mul(1_000_000)
            / u64::from(clock_hz)
    }

    /// 快照（后续切片会扩成完整机器快照）。
    pub fn snapshot(&self) -> Snapshot {
        Snapshot { cpu: self.cpu }
    }

    /// 只取引脚事件。
    pub fn pin_events(&self) -> impl Iterator<Item = &Event> {
        self.events.iter().filter(|e| matches!(e, Event::Pin { .. }))
    }

    /// UART1 发出的字节序列。
    pub fn uart_bytes(&self) -> Vec<u8> {
        self.events
            .iter()
            .filter_map(|e| match e {
                Event::UartTx { byte, .. } => Some(*byte),
                _ => None,
            })
            .collect()
    }

    /// UART1 发出的文本（UTF-8 有损解码，便于断言 `console.write("…")` 的内容）。
    pub fn uart_text(&self) -> String {
        String::from_utf8_lossy(&self.uart_bytes()).into_owned()
    }

    /// 只取 PWM 占空比事件。
    pub fn pwm_duties(&self) -> impl Iterator<Item = &Event> {
        self.events
            .iter()
            .filter(|e| matches!(e, Event::PwmDuty { .. }))
    }
}
