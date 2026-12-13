//! 运行循环与报告（AVR 核的第一批）。

use zs_core::error::Result;
use zs_core::image::{load_bytes, Image, LoadOptions};
use zs_core::run::TraceEvent;

use crate::bus::Bus;
use crate::cpu::{Cpu, CpuState, Step};

/// 复位向量（Flash 字节地址 0）。
pub const RESET_VECTOR: u16 = 0x0000;

/// 一次可断言事件。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    /// 端口某位输出电平变化（`port` 是 `GpioChange` 口径：1=B、2=C、3=D）。
    Pin {
        t_us: u64,
        port: u8,
        pin: u8,
        high: bool,
    },
    /// USART0 发出一个字节（写 `UDR0` 即视为发完；**不建模波特率/逐位时序**）。
    UartTx { t_us: u64, byte: u8 },
}

impl Event {
    pub fn t_us(&self) -> u64 {
        match self {
            Event::Pin { t_us, .. } | Event::UartTx { t_us, .. } => *t_us,
        }
    }
}

/// 停止原因。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopReason {
    Halted,
    StepBudget,
    CycleBudget,
}

/// 运行配置。
#[derive(Debug, Clone)]
pub struct Config {
    pub max_steps: u64,
    pub trace_limit: usize,
    /// 虚拟时钟上限（CPU 周期数；ATmega328P 缺省 16 MHz）。
    pub max_cycles: Option<u64>,
    /// **ADC 各通道的 10 位原始码**（`AnalogIn::read()` 的输入；缺省 768 ≈ 3.75 V@5 V）。
    pub adc_raw: [u16; 8],
    pub clock_hz: u32,
    /// 外部世界往 USART0 发来的字节（固件读 `UDR0` 取走）。
    pub uart_rx: Vec<u8>,
    /// 遇到 `RJMP .-2` 是否收尾（缺省 `true`）。
    pub stop_on_self_jump: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            max_steps: 5_000_000,
            trace_limit: 100_000,
            max_cycles: None,
            adc_raw: [768; 8],
            clock_hz: 16_000_000,
            uart_rx: Vec::new(),
            stop_on_self_jump: true,
        }
    }
}

/// **固件引脚 → 外部电路**的接缝（依赖倒置：zs-avr 不依赖 `zs-net`）。
///
/// AVR 的引脚名口径是 **`PB5`**（字母端口 + 位号），与 `GpioChange` 的 trace 一致。
/// `poll`（输入读回）本批返回空：`PINx` 的外部驱动还没建模。
pub trait PinEnv {
    fn drive(&mut self, port: u8, pin: u8, high: bool);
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
    pub clock_cycles: u64,
    pub clock_hz: u32,
}

impl Report {
    /// 虚拟时间（微秒）：CPU 周期 / `clock_hz`。
    pub fn virtual_us(&self, clock_hz: u32) -> u64 {
        if clock_hz == 0 {
            0
        } else {
            self.clock_cycles.saturating_mul(1_000_000) / u64::from(clock_hz)
        }
    }

    pub fn uart_bytes(&self) -> Vec<u8> {
        self.events
            .iter()
            .filter_map(|e| match e {
                Event::UartTx { byte, .. } => Some(*byte),
                Event::Pin { .. } => None,
            })
            .collect()
    }

    pub fn uart_text(&self) -> String {
        String::from_utf8_lossy(&self.uart_bytes()).into_owned()
    }

    /// 引脚事件（`(port, pin, high, t_us)`）。
    pub fn pin_events(&self) -> impl Iterator<Item = &Event> {
        self.events
            .iter()
            .filter(|e| matches!(e, Event::Pin { .. }))
    }

    /// 映射到 `zs-core` 的统一 trace（`gpio` / `uart_line` / `run_stop` / `summary`）。
    pub fn trace_events(&self, clock_hz: u32) -> Vec<TraceEvent> {
        let mut out = Vec::new();
        let mut line: Vec<u8> = Vec::new();
        for e in &self.events {
            match e {
                Event::Pin {
                    t_us,
                    port,
                    pin,
                    high,
                } => out.push(TraceEvent::GpioChange {
                    t_us: *t_us,
                    port: *port,
                    pin: *pin,
                    high: *high,
                }),
                Event::UartTx { t_us, byte } => {
                    if *byte == b'\n' {
                        let mut text = String::from_utf8_lossy(&line).into_owned();
                        if text.ends_with('\r') {
                            text.pop();
                        }
                        out.push(TraceEvent::UartLine {
                            t_us: *t_us,
                            port: "USART0",
                            text,
                            partial: false,
                        });
                        line.clear();
                    } else {
                        line.push(*byte);
                    }
                }
            }
        }
        if !line.is_empty() {
            out.push(TraceEvent::UartLine {
                t_us: self.virtual_us(clock_hz),
                port: "USART0",
                text: String::from_utf8_lossy(&line).into_owned(),
                partial: true,
            });
        }
        let stop = match self.stop {
            StopReason::Halted => "halted",
            StopReason::StepBudget => "step_budget",
            StopReason::CycleBudget => "cycle_budget",
        };
        out.push(TraceEvent::RunStop {
            t_us: self.virtual_us(clock_hz),
            reason: stop.to_string(),
            instructions: self.steps,
            cycles: self.clock_cycles,
            detail: format!("core=avr steps={}", self.steps),
        });
        out.push(TraceEvent::Summary {
            t_us: self.virtual_us(clock_hz),
            instructions: self.steps,
            cycles: self.clock_cycles,
            faults: 0,
        });
        out
    }
}

/// 从 Intel HEX / SREC / ELF / 裸 BIN 字节装载并运行。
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
    let mut bus = Bus::new(cfg.clock_hz);
    bus.adc_raw = cfg.adc_raw;
    let segments: Vec<(u32, Vec<u8>)> = image
        .segments
        .iter()
        .map(|s| (s.addr, s.data.clone()))
        .collect();
    bus.load_segments(&segments)?;
    // 复位值：SP = 0x08FF（ATmega328P 的 SRAM 顶；§7.3 Stack Pointer 印刷 p.16-17）——
    // 数据手册只要求 "SP 初始化为 RAMEND"，具体值由启动代码给；zhul 的 AVR 产物
    // 自己在复位向量里设 SP，这里给个安全初值即可。
    bus.data[0x5D] = 0xFF;
    bus.data[0x5E] = 0x08;
    bus.data[0xC0] = 0x20 | 0x40; // UCSR0A: UDRE0|TXC0 初值（可立即写 UDR0）
    if !cfg.uart_rx.is_empty() {
        bus.push_rx(&cfg.uart_rx);
    }

    let mut cpu = Cpu::new();
    let mut events: Vec<Event> = Vec::new();
    let mut stop = StopReason::StepBudget;
    let now_us = |cycles: u64| -> u64 {
        if cfg.clock_hz == 0 {
            0
        } else {
            cycles.saturating_mul(1_000_000) / u64::from(cfg.clock_hz)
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
            .name("zs-uart-stdin-avr".to_string())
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
                "ZS_EV {{\"t_us\":{t_us},\"kind\":\"uart_line\",\"port\":\"USART0\",\"text\":\"{esc}\"}}"
            );
            let _ = out.flush();
        }
    };

    while cpu.steps < cfg.max_steps {
        if let Some(ref rx) = stdin_rx {
            if rx.0.load(std::sync::atomic::Ordering::Acquire) {
                if let Ok(mut q) = rx.1.lock() {
                    if !q.is_empty() {
                        let bytes: Vec<u8> = q.drain(..).collect();
                        bus.push_rx(&bytes);
                    }
                    rx.0.store(false, std::sync::atomic::Ordering::Release);
                }
            }
        }
        if let Some(limit) = cfg.max_cycles {
            if cpu.cycles >= limit {
                stop = StopReason::CycleBudget;
                break;
            }
        }
        if emit_progress && (cpu.steps & 0x3FFFF) == 0 {
            use std::io::Write;
            let _ = writeln!(stream_buf, "ZS_PROG {} {} {}", now_us(cpu.cycles), limit_us, cpu.steps);
            let _ = stream_buf.flush();
        }
        // **中断派发**：本模型只做 Timer0 溢出（向量 17，字地址 0x0020；ATmega328P
        // 数据手册 Table 11-1，印刷 p.49）。只有一层、不建模优先级/嵌套。
        if !cpu.in_isr && cpu.sreg & 0x80 != 0 && bus.timer0_pending() {
            bus.clear_timer0_flag();
            cpu.enter_isr(&mut bus, 0x0020);
        }
        let cycles_before = cpu.cycles;
        match cpu.step(&mut bus)? {
            Step::Halted => {
                if cfg.stop_on_self_jump {
                    stop = StopReason::Halted;
                    break;
                }
            }
            Step::Continue => {}
        }
        let delta = cpu.cycles - cycles_before;
        bus.advance_timer0(delta);
        bus.advance_timer1(delta);
        bus.advance_timer2(delta);
        bus.advance_adc(delta);
        for change in bus.take_pin_events() {
            let t_us = now_us(cpu.cycles);
            if stream_events {
                use std::io::Write;
                let port_ch = (b'A' + change.port) as char;
                let lv = if change.high { "high" } else { "low" };
                let _ = writeln!(
                    stream_buf,
                    "ZS_EV {{\"t_us\":{t_us},\"kind\":\"gpio\",\"port\":\"{port_ch}\",\"pin\":{},\"level\":\"{lv}\"}}",
                    change.pin
                );
            }
            if events.len() < cfg.trace_limit {
                events.push(Event::Pin {
                    t_us,
                    port: change.port,
                    pin: change.pin,
                    high: change.high,
                });
            }
            if let Some(e) = env.as_deref_mut() {
                e.drive(change.port, change.pin, change.high);
            }
        }
        if let Some(e) = env.as_deref_mut() {
            for (port, pin, high) in e.poll(now_us(cpu.cycles)) {
                bus.set_pin_readback(port, pin, high);
            }
        }
        for byte in bus.take_uart_tx() {
            let t_us = now_us(cpu.cycles);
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
    }
    if stream_events {
        emit_uart_line(&mut uart_line_buf, now_us(cpu.cycles), &mut stream_buf);
    }
    if emit_progress || stream_events {
        use std::io::Write;
        let _ = writeln!(stream_buf, "ZS_PROG {} {} {}", now_us(cpu.cycles), limit_us, cpu.steps);
        let _ = stream_buf.flush();
    }

    Ok(Report {
        events,
        steps: cpu.steps,
        stop,
        cpu: cpu.state(&bus),
        clock_cycles: cpu.cycles,
        clock_hz: cfg.clock_hz,
    })
}
