//! RISC-V（ESP32-C3 / CH32V307）运行循环与统一 trace 映射。

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use zs_core::error::Result;
use zs_core::image::{load_bytes, Image, LoadOptions};
use zs_core::run::TraceEvent;

use crate::bus::{Bus, ChipProfile};
use crate::cpu::{Cpu, CpuState, Step};

/// 一次可断言事件。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    UartTx { t_us: u64, byte: u8 },
    Pin {
        t_us: u64,
        port: u8,
        pin: u8,
        high: bool,
    },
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
    Halted,
    StepBudget,
    CycleBudget,
}

/// 运行配置。
#[derive(Debug, Clone)]
pub struct Config {
    pub profile: ChipProfile,
    pub max_steps: u64,
    pub trace_limit: usize,
    pub max_cycles: Option<u64>,
    pub clock_hz: u32,
    pub entry: Option<u32>,
    pub sp: Option<u32>,
    pub stop_on_ebreak: bool,
    pub uart_rx: Vec<u8>,
}

impl Default for Config {
    fn default() -> Self {
        let profile = ChipProfile::Esp32C3;
        Self {
            profile,
            max_steps: 5_000_000,
            trace_limit: 100_000,
            max_cycles: None,
            clock_hz: profile.default_clock_hz(),
            entry: None,
            sp: None,
            stop_on_ebreak: true,
            uart_rx: Vec::new(),
        }
    }
}

/// 固件 GPIO → 外部电路的接缝。
pub trait PinEnv {
    fn drive(&mut self, port: u8, pin: u8, high: bool);
    fn poll(&mut self, _t_us: u64) -> Vec<(u8, u8, bool)> {
        Vec::new()
    }
    fn solves(&self) -> u64 {
        0
    }
}

/// 运行报告。
#[derive(Debug, Clone)]
pub struct Report {
    pub profile: ChipProfile,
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

    pub fn pin_events(&self) -> impl Iterator<Item = &Event> {
        self.events.iter().filter(|e| matches!(e, Event::Pin { .. }))
    }

    /// 映射到 `zs-core` 统一 trace（`uart_line` / `gpio` / `pin` / `run_stop` / `summary`）。
    pub fn trace_events(&self, clock_hz: u32) -> Vec<TraceEvent> {
        let mut out = Vec::new();
        let mut line: Vec<u8> = Vec::new();
        let uart_port = self.profile.uart_port_name();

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
                            port: uart_port,
                            text,
                            partial: false,
                        });
                        line.clear();
                    } else {
                        line.push(*byte);
                    }
                }
                Event::Pin {
                    t_us,
                    port,
                    pin,
                    high,
                } => match self.profile {
                    ChipProfile::Esp32C3 => out.push(TraceEvent::Pin {
                        t_us: *t_us,
                        port: 0,
                        pin: *pin,
                        high: *high,
                    }),
                    ChipProfile::Ch32V307 => out.push(TraceEvent::GpioChange {
                        t_us: *t_us,
                        port: *port,
                        pin: *pin,
                        high: *high,
                    }),
                },
            }
        }
        if !line.is_empty() {
            out.push(TraceEvent::UartLine {
                t_us: self.virtual_us(clock_hz),
                port: uart_port,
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
            detail: format!("core=riscv steps={}", self.steps),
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

/// 从已解析的镜像运行，并接上外部电路环境。
pub fn run_image_with_env(
    image: &Image,
    cfg: &Config,
    env: Option<&mut dyn PinEnv>,
) -> Result<Report> {
    run_image_with_env_and_rx(image, cfg, env, None)
}

/// 从已解析的镜像运行，支持外部电路环境与共享实时 RX 队列。
pub fn run_image_with_env_and_rx(
    image: &Image,
    cfg: &Config,
    mut env: Option<&mut dyn PinEnv>,
    rx_queue: Option<Arc<Mutex<VecDeque<u8>>>>,
) -> Result<Report> {
    let mut bus = Bus::new(cfg.profile, cfg.clock_hz);
    bus.push_uart_rx(&cfg.uart_rx);
    let segments: Vec<(u32, Vec<u8>)> = image
        .segments
        .iter()
        .map(|s| (s.addr, s.data.clone()))
        .collect();
    bus.load_segments(&segments)?;

    let entry = cfg
        .entry
        .or(image.entry)
        .or(bus.lowest_segment())
        .unwrap_or_else(|| cfg.profile.default_entry());
    let sp = cfg.sp.unwrap_or_else(|| cfg.profile.default_sp());
    let mut cpu = Cpu::new(entry, sp);
    cpu.stop_on_ebreak = cfg.stop_on_ebreak;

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
    let uart_stdin_enabled = rx_queue.is_none()
        && std::env::var_os("ZS_UART_STDIN").is_some_and(|v| !v.is_empty() && v != "0");
    let stdin_rx: Option<
        Arc<(
            std::sync::atomic::AtomicBool,
            Mutex<VecDeque<u8>>,
        )>,
    > = if uart_stdin_enabled {
        let shared = Arc::new((
            std::sync::atomic::AtomicBool::new(false),
            Mutex::new(VecDeque::new()),
        ));
        let bg = Arc::clone(&shared);
        let _ = std::thread::Builder::new()
            .name("zs-uart-stdin-riscv".to_string())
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
    let uart_port = cfg.profile.uart_port_name();

    let emit_uart_line =
        |buf: &mut Vec<u8>, t_us: u64, out: &mut std::io::BufWriter<std::io::Stderr>| {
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
                    "ZS_EV {{\"t_us\":{t_us},\"kind\":\"uart_line\",\"port\":\"{uart_port}\",\"text\":\"{esc}\"}}"
                );
                let _ = out.flush();
            }
        };

    while cpu.steps < cfg.max_steps {
        if let Some(ref rx) = rx_queue {
            if (cpu.steps & 0x3F) == 0 {
                if let Ok(mut q) = rx.try_lock() {
                    if !q.is_empty() {
                        bus.rx_fifo.extend(q.drain(..));
                    }
                }
            }
        } else if let Some(ref rx) = stdin_rx {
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
            let _ = writeln!(
                stream_buf,
                "ZS_PROG {} {} {}",
                now_us(cpu.cycles),
                limit_us,
                cpu.steps
            );
            let _ = stream_buf.flush();
        }
        match cpu.step(&mut bus)? {
            Step::Halted => {
                stop = StopReason::Halted;
                break;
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
            if stream_events {
                use std::io::Write;
                let lv = if change.high { "high" } else { "low" };
                match cfg.profile {
                    ChipProfile::Esp32C3 => {
                        let _ = writeln!(
                            stream_buf,
                            "ZS_EV {{\"t_us\":{t_us},\"kind\":\"gpio\",\"port\":\"\",\"pin\":\"GPIO{}\",\"level\":\"{lv}\"}}",
                            change.pin
                        );
                    }
                    ChipProfile::Ch32V307 => {
                        let port_ch = (b'A' + change.port) as char;
                        let _ = writeln!(
                            stream_buf,
                            "ZS_EV {{\"t_us\":{t_us},\"kind\":\"gpio\",\"port\":\"{port_ch}\",\"pin\":{},\"level\":\"{lv}\"}}",
                            change.pin
                        );
                    }
                }
                let _ = stream_buf.flush();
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
    }

    if stream_events {
        emit_uart_line(&mut uart_line_buf, now_us(cpu.cycles), &mut stream_buf);
    }
    if emit_progress || stream_events {
        use std::io::Write;
        let _ = writeln!(
            stream_buf,
            "ZS_PROG {} {} {}",
            now_us(cpu.cycles),
            limit_us,
            cpu.steps
        );
        let _ = stream_buf.flush();
    }

    Ok(Report {
        profile: cfg.profile,
        events,
        steps: cpu.steps,
        stop,
        cpu: cpu.state(),
        clock_cycles: cpu.cycles,
        clock_hz: cfg.clock_hz,
    })
}
