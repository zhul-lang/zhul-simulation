//! 运行循环与报告（Xtensa 核第一批）。

use zs_core::error::Result;
use zs_core::image::{load_bytes, Image, LoadOptions};
use zs_core::run::TraceEvent;

use crate::bus::Bus;
use crate::cpu::{Cpu, CpuState, Step};

/// 一次可断言事件。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    /// UART0 发出一个字节（一次 32 位 FIFO 写 = 一个字节）。
    UartTx { t_us: u64, byte: u8 },
    /// GPIO 输出位变化（读回程序用）。
    Pin { t_us: u64, pin: u8, high: bool },
}

impl Event {
    pub fn t_us(&self) -> u64 {
        match self {
            Event::UartTx { t_us, .. } | Event::Pin { t_us, .. } => *t_us,
        }
    }
}

/// 停止原因。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopReason {
    /// 执行到 ILL（全零字）。
    Halted,
    StepBudget,
    CycleBudget,
}

/// 运行配置。
#[derive(Debug, Clone)]
pub struct Config {
    pub max_steps: u64,
    pub trace_limit: usize,
    /// CPU 周期上限（Xtensa：1 条指令 ≈ 1 周期，近似表）。
    pub max_cycles: Option<u64>,
    /// ESP8266 缺省 80 MHz。
    pub clock_hz: u32,
    /// 入口覆盖（缺省 = 最低分段的**第 8 字节**：alive 程序的常量池占前 8 字节）。
    pub entry: Option<u32>,
    /// 遇到 ILL（全零字）时是否直接收尾（缺省 `true`）。
    pub stop_on_ill: bool,
    /// **UART0 接收数据**（仿真侧的"外部世界发来的字节"）：预装进 RX FIFO，
    /// 固件 `console.read()`（读 `STATUS.RXFIFO_CNT` + `l8ui` FIFO 出队）即可读到。
    pub uart_rx: Vec<u8>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            max_steps: 5_000_000,
            trace_limit: 100_000,
            max_cycles: None,
            clock_hz: 80_000_000,
            entry: None,
            stop_on_ill: true,
            uart_rx: Vec::new(),
        }
    }
}

/// **固件 GPIO → 外部电路**的接缝（依赖倒置：zs-xtensa 不依赖 `zs-net`）。
///
/// ESP8266 的 GPIO 是 16 位单端口：`port` 恒为 0，`pin` 是 GPIO 位号；
/// 引脚名口径 **`GPIO2`**（与 zhul 的读回程序一致）。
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

    /// 引脚事件（`(pin, high, t_us)`）。
    pub fn pin_events(&self) -> impl Iterator<Item = &Event> {
        self.events.iter().filter(|e| matches!(e, Event::Pin { .. }))
    }

    /// 映射到 `zs-core` 的统一 trace（`uart_line` / `gpio` / `run_stop` / `summary`）。
    pub fn trace_events(&self, clock_hz: u32) -> Vec<TraceEvent> {
        let mut out = Vec::new();
        let mut line: Vec<u8> = Vec::new();
        for e in &self.events {
            match e {
                Event::UartTx { t_us, byte } => {
                    if *byte == b'\n' {
                        let mut text = String::from_utf8_lossy(&line).into_owned();
                        if text.ends_with('\r') {
                            text.pop();
                        }
                        out.push(TraceEvent::UartLine {
                            t_us: *t_us,
                            port: "UART0",
                            text,
                            partial: false,
                        });
                        line.clear();
                    } else {
                        line.push(*byte);
                    }
                }
                // Xtensa 的 GPIO 是 16 位单端口 ⇒ 用数字端口 0 + `GpioChange` 的字母口径不合适，
                // 这里沿用 `TraceEvent::Pin`（port=0，pin=GPIO 位号，断言写 `pin:P0.2=high`）。
                Event::Pin { t_us, pin, high } => out.push(TraceEvent::Pin {
                    t_us: *t_us,
                    port: 0,
                    pin: *pin,
                    high: *high,
                }),
            }
        }
        if !line.is_empty() {
            out.push(TraceEvent::UartLine {
                t_us: self.virtual_us(clock_hz),
                port: "UART0",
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
            detail: format!("core=xtensa steps={}", self.steps),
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
    // 外部世界预发给 UART0 的字节（`console.read()`/`keyboard.read()` 轮询 `STATUS` + 读 FIFO）。
    bus.rx_fifo.extend(cfg.uart_rx.iter().copied());
    let segments: Vec<(u32, Vec<u8>)> = image
        .segments
        .iter()
        .map(|s| (s.addr, s.data.clone()))
        .collect();
    bus.load_segments(&segments)?;
    let entry = cfg
        .entry
        .or(image.entry)
        .or(bus.lowest_segment().map(|a| a + 8))
        .unwrap_or(0x4010_0008);
    let mut cpu = Cpu::new(entry);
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
            .name("zs-uart-stdin-xtensa".to_string())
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
    let mut last_stream_us = [u64::MAX; 64];
    let mut streamed_count: usize = 0;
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
                "ZS_EV {{\"t_us\":{t_us},\"kind\":\"uart_line\",\"port\":\"UART0\",\"text\":\"{esc}\"}}"
            );
            let _ = out.flush();
        }
    };

    while cpu.steps < cfg.max_steps {
        if let Some(ref rx) = stdin_rx {
            if rx.0.load(std::sync::atomic::Ordering::Acquire) {
                if let Ok(mut q) = rx.1.lock() {
                    if !q.is_empty() {
                        bus.rx_fifo.extend(q.drain(..));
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
        match cpu.step(&mut bus)? {
            Step::Halted => {
                if cfg.stop_on_ill {
                    stop = StopReason::Halted;
                    break;
                }
            }
            Step::Continue => {}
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
        for change in bus.take_pin_events() {
            let t_us = now_us(cpu.cycles);
            let idx = (change.pin as usize).min(63);
            let prev = last_stream_us[idx];
            // 按引脚做时间节流（每 2ms 最多刷一次，兼顾高频脉冲与 5~10s 全窗实时显示）
            if stream_events && (prev == u64::MAX || t_us.saturating_sub(prev) >= 2_000) {
                use std::io::Write;
                let lv = if change.high { "high" } else { "low" };
                let _ = writeln!(
                    stream_buf,
                    "ZS_EV {{\"t_us\":{t_us},\"kind\":\"gpio\",\"port\":\"\",\"pin\":\"GPIO{}\",\"level\":\"{lv}\"}}",
                    change.pin
                );
                last_stream_us[idx] = t_us;
                streamed_count += 1;
                if (streamed_count & 0xF) == 0 {
                    let _ = stream_buf.flush();
                }
            }
            if events.len() < cfg.trace_limit {
                events.push(Event::Pin {
                    t_us,
                    pin: change.pin,
                    high: change.high,
                });
            }
            if let Some(e) = env.as_deref_mut() {
                e.drive(0, change.pin, change.high);
            }
        }
        // 输入读回：环境解出的引脚电平写回 `GPIO_IN`（cosim 的"电路 → 固件"方向）。
        if let Some(e) = env.as_deref_mut() {
            for (_port, pin, high) in e.poll(now_us(cpu.cycles)) {
                bus.set_pin_readback(pin, high);
            }
        }
    }
    if stream_events {
        emit_uart_line(&mut uart_line_buf, now_us(cpu.cycles), &mut stream_buf);
    }

    Ok(Report {
        events,
        steps: cpu.steps,
        stop,
        cpu: cpu.state(),
        clock_cycles: cpu.cycles,
        clock_hz: cfg.clock_hz,
    })
}
