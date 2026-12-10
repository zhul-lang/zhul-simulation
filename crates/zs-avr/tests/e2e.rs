//! `zs-avr` 的端到端测试：吃 zhul 自研 AVR 后端（`zl-cgen-avr`）产物。

use zs_avr::run::{Config, Event, StopReason};
use zs_avr::run_hex;

const BLINK: &[u8] = include_bytes!("fixtures/01-avr-blink.hex");
const UART: &[u8] = include_bytes!("fixtures/02-avr-uart.hex");
const BLINK_UNO: &[u8] = include_bytes!("fixtures/03-avr-blink-uno.hex");

/// **GPIO**：zhul AVR 固件 `Gpio.Output on chip.pb5` + `led.toggle()`。
/// PB5 复位后为低（DDRB/PORTB 初值 0），toggle 后应为高。
#[test]
fn avr_blink_toggles_pb5() {
    let cfg = Config {
        max_steps: 200_000,
        ..Config::default()
    };
    let report = run_hex("01-avr-blink.hex", BLINK, &cfg).expect("blink 固件应能跑");
    let pins: Vec<(u8, u8, bool)> = report
        .pin_events()
        .filter_map(|e| match e {
            Event::Pin { port, pin, high, .. } => Some((*port, *pin, *high)),
            _ => None,
        })
        .collect();
    assert!(
        pins.contains(&(1, 5, true)),
        "PB5 应被拉高（实际事件 {pins:?}，{} 步，stop={:?}）",
        report.steps,
        report.stop
    );
}

/// **USART0 发送**：zhul AVR 固件 `console.write("AVR-OK\r\n")`。
/// 模型：写 `UDR0` = 发出一个字节并置 `UDRE0/TXC0`（不建模波特率/逐位时序）。
#[test]
fn avr_uart_writes_text() {
    let cfg = Config {
        max_steps: 200_000,
        ..Config::default()
    };
    let report = run_hex("02-avr-uart.hex", UART, &cfg).expect("UART 固件应能跑");
    assert_eq!(
        report.uart_text(),
        "AVR-OK\r\n",
        "USART0 输出应逐字节相符（{} 步）",
        report.steps
    );
    assert_eq!(report.stop, StopReason::Halted, "main 的 loop{{}} 应收尾");
}


/// **Timer0 溢出中断 + `every`**：zhul 完整 UNO 示例（`examples/blink-uno`）——
/// `every 500ms { led.toggle() }` + `every 1s { console.write("UNO-ALIVE\r\n") }`。
///
/// 断言（跑 1.2 s 虚拟时间 = 19.2M 周期）：
/// * PB5 至少翻转 2 次（500ms 一次）；
/// * USART0 至少出现 1 行 `UNO-ALIVE`。
#[test]
fn avr_blink_uno_every_interrupts_run() {
    let cfg = Config {
        max_steps: 20_000_000,
        max_cycles: Some(19_200_000), // 1.2 s @ 16 MHz
        clock_hz: 16_000_000,
        stop_on_self_jump: false,
        ..Config::default()
    };
    let report = run_hex("03-avr-blink-uno.hex", BLINK_UNO, &cfg).expect("blink-uno 应能整份跑通");
    let toggles = report
        .pin_events()
        .filter(|e| matches!(e, Event::Pin { port: 1, pin: 5, .. }))
        .count();
    let text = report.uart_text();
    assert!(
        toggles >= 2,
        "PB5 应至少翻转 2 次（每 500ms 一次），实际 {toggles} 次（{} 步 / {} 周期）",
        report.steps,
        report.clock_cycles
    );
    assert!(
        text.contains("UNO-ALIVE"),
        "每 1s 应打印一行 UNO-ALIVE，实际 UART 文本 {text:?}"
    );
}

const INPUT_READBACK: &[u8] = include_bytes!("fixtures/05-avr-input-readback.hex");

/// 测试用的最小环境：只把 `PB5` 读回成**高**（模拟外部上拉解出来的结果）。
struct Pb5High;
impl zs_avr::PinEnv for Pb5High {
    fn drive(&mut self, _port: u8, _pin: u8, _high: bool) {}
    fn poll(&mut self, _t_us: u64) -> Vec<(u8, u8, bool)> {
        vec![(zs_avr::bus::PORT_B, 5, true)]
    }
}

/// **输入读回（PINx）**：固件 `if btn.is_high() { led.high() } else { led.low() }`，
/// 环境把 `PB5` 读回成高 ⇒ 输出 `PB3` 必须变高。
///
/// 这条不依赖 `zs-net`：只验证 `zs-avr` 的 `PinEnv::poll → bus.set_pin_readback → 读 PINx`
/// 这条接缝本身。
#[test]
fn avr_input_readback_mirrors_to_output() {
    let bytes = INPUT_READBACK;
    let image = zs_core::image::load_bytes(
        "05-avr-input-readback.hex",
        bytes,
        &zs_core::image::LoadOptions::default(),
    )
    .expect("装载");
    let cfg = Config {
        max_steps: 200_000,
        ..Config::default()
    };
    let mut env = Pb5High;
    let report =
        zs_avr::run_image_with_env(&image, &cfg, Some(&mut env)).expect("带环境的运行应成功");
    let pins: Vec<(u8, u8, bool)> = report
        .pin_events()
        .filter_map(|e| match e {
            Event::Pin { port, pin, high, .. } => Some((*port, *pin, *high)),
            _ => None,
        })
        .collect();
    assert!(
        pins.contains(&(1, 3, true)),
        "读到 PB5 高 ⇒ PB3 应变高，实际事件 {pins:?}（{} 步）",
        report.steps
    );
}

const PWM_UNO: &[u8] = include_bytes!("fixtures/06-avr-pwm-uno.hex");

/// **AVR Timer1 Fast PWM（WGM=14，TOP=ICR1）→ OC1A（PB1）**：运行 zhul 的
/// `examples/pwm-uno`（1 kHz 呼吸灯，`every 20ms` 调 `lamp.set(percent)`）。
///
/// 断言方式：从引脚事件的**高电平持续时间**算占空比（1 kHz ⇒ 1 ms 一拍），
/// 在 20/40/60/80 ms 的窗口里应分别 ≈5% / 10% / 15% / 20%（固件每 20 ms +5%）。
#[test]
fn avr_pwm_uno_breathing_duty() {
    let cfg = Config {
        max_steps: 4_000_000,
        max_cycles: Some(2_000_000), // 125 ms @16 MHz（覆盖到 100 ms 窗口末）
        // `main` 末尾是空转循环：不把它当停机，否则定时器不再推进（CLI 的 `--idle-loop`）。
        stop_on_self_jump: false,
        ..Config::default()
    };
    let report = run_hex("06-avr-pwm-uno.hex", PWM_UNO, &cfg).expect("应能跑");
    let mut highs: Vec<u64> = Vec::new();
    let mut lows: Vec<u64> = Vec::new();
    for e in &report.events {
        if let Event::Pin { t_us, port, pin, high } = e {
            if (*port, *pin) == (1, 1) {
                if *high {
                    highs.push(*t_us);
                } else {
                    lows.push(*t_us);
                }
            }
        }
    }
    // 每个 20 ms 窗口里的平均占空比（%）。第 0 个窗口是 `main` 里的 `set(0)`（COM 断开、
    // PB1 恒低）⇒ 从 20 ms 起的四个窗口才有波形。
    for (window, expect) in [(1usize, 5.0f64), (2, 10.0), (3, 15.0), (4, 20.0)] {
        let t0 = window as u64 * 20_000;
        let t1 = t0 + 20_000;
        let mut sum = 0u64;
        let mut n = 0u32;
        for &h in highs.iter().filter(|t| (t0..t1).contains(t)) {
            if let Some(l) = lows.iter().find(|l| **l > h) {
                sum += l - h;
                n += 1;
            }
        }
        assert!(n >= 15, "窗口 {t0}..{t1} µs 应有至少 15 个 PWM 周期（1 kHz），实际 {n}");
        let duty = sum as f64 / f64::from(n) / 10.0; // µs 高电平 / 1000 µs 周期
        assert!(
            (duty - expect).abs() <= 1.0,
            "窗口 {t0}..{t1} µs 的占空比应 ≈{expect}%，实际 {duty:.2}%"
        );
    }
}

const ADC: &[u8] = include_bytes!("fixtures/07-avr-adc.hex");

/// **AVR ADC（`AnalogIn::read()`）**：固件读 ADC0（PC0）、过半量程就点亮 PB3。
///
/// 配置 `adc_raw[0]` 分别给 768（>512 ⇒ 亮）与 100（<512 ⇒ 灭），验证
/// 「ADSC 启动 → 13 个 ADC 时钟后写 ADCL/ADCH、置 ADIF → 固件读结果 → 行为随之改变」。
#[test]
fn avr_adc_read_controls_output() {
    for (raw, expect_high) in [(768u16, true), (100u16, false)] {
        let mut cfg = Config {
            max_steps: 200_000,
            ..Config::default()
        };
        cfg.adc_raw[0] = raw;
        let report = run_hex("07-avr-adc.hex", ADC, &cfg).expect("应能跑");
        let pb3: Vec<bool> = report
            .pin_events()
            .filter_map(|e| match e {
                Event::Pin { port: 1, pin: 3, high, .. } => Some(*high),
                _ => None,
            })
            .collect();
        assert!(
            !pb3.is_empty(),
            "ADC raw={raw} 时应产生 PB3 电平事件（说明 read() 拿到了结果）"
        );
        assert_eq!(
            *pb3.last().expect("至少一次 PB3 事件"),
            expect_high,
            "ADC raw={raw}（阈值 512）⇒ PB3 应为 {}，实际事件 {pb3:?}",
            if expect_high { "高" } else { "低" }
        );
    }
}

const PWM_TIMER2: &[u8] = include_bytes!("fixtures/08-avr-pwm-timer2.hex");

/// **AVR Timer2 Fast PWM（WGM=3，TOP=0xFF）→ OC2A（PB3）**：`lamp.set(25)` ⇒ 占空比 25%。
#[test]
fn avr_pwm_timer2_duty() {
    let cfg = Config {
        max_steps: 4_000_000,
        max_cycles: Some(320_000), // 20 ms @16 MHz
        stop_on_self_jump: false,
        ..Config::default()
    };
    let report = run_hex("08-avr-pwm-timer2.hex", PWM_TIMER2, &cfg).expect("应能跑");
    let mut highs = Vec::new();
    let mut lows = Vec::new();
    for e in &report.events {
        if let Event::Pin { t_us, port: 1, pin: 3, high, .. } = e {
            if *high {
                highs.push(*t_us);
            } else {
                lows.push(*t_us);
            }
        }
    }
    assert!(highs.len() >= 10, "20 ms 内应有 ≥10 个 PWM 周期，实际 {}", highs.len());
    // 周期 ≈ 1024 µs（16 MHz/(64×256) = 976.56 Hz），占空比 ≈ 25%。
    let mut sum = 0u64;
    let mut n = 0u32;
    for &h in &highs {
        if let Some(l) = lows.iter().find(|l| **l > h) {
            sum += l - h;
            n += 1;
        }
    }
    let duty = sum as f64 / f64::from(n) / 10.24; // (µs 高电平 / 1024 µs) × 100
    assert!((duty - 25.0).abs() <= 1.5, "Timer2 PWM 占空比应 ≈25%，实际 {duty:.2}%");
    if let Some(first) = highs.first() {
        if let Some(second) = highs.get(1) {
            let period = second - first;
            assert!((1000..=1050).contains(&period), "周期应 ≈1024 µs，实际 {period} µs");
        }
    }
}

const PWM_TIMER0: &[u8] = include_bytes!("fixtures/09-avr-pwm-timer0.hex");

/// **AVR Timer0 Fast PWM（WGM=3，TOP=0xFF）→ OC0A（PD6）**：`lamp.set(40)` ⇒ 占空比 ≈40%。
///
/// Timer0 同时是 `every` 的节拍源；本用例的固件**不用 `every`**，所以 PWM 与中断不冲突。
#[test]
fn avr_pwm_timer0_duty() {
    let cfg = Config {
        max_steps: 4_000_000,
        max_cycles: Some(320_000), // 20 ms @16 MHz
        stop_on_self_jump: false,
        ..Config::default()
    };
    let report = run_hex("09-avr-pwm-timer0.hex", PWM_TIMER0, &cfg).expect("应能跑");
    let mut highs = Vec::new();
    let mut lows = Vec::new();
    for e in &report.events {
        if let Event::Pin { t_us, port: 3, pin: 6, high, .. } = e {
            if *high {
                highs.push(*t_us);
            } else {
                lows.push(*t_us);
            }
        }
    }
    assert!(highs.len() >= 10, "20 ms 内应有 ≥10 个 PWM 周期，实际 {}", highs.len());
    let mut sum = 0u64;
    let mut n = 0u32;
    for &h in &highs {
        if let Some(l) = lows.iter().find(|l| **l > h) {
            sum += l - h;
            n += 1;
        }
    }
    let duty = sum as f64 / f64::from(n) / 10.24; // (µs 高电平 / 1024 µs) × 100
    assert!((duty - 40.0).abs() <= 1.5, "Timer0 PWM 占空比应 ≈40%，实际 {duty:.2}%");
    if let Some(first) = highs.first() {
        if let Some(second) = highs.get(1) {
            let period = second - first;
            assert!((1000..=1050).contains(&period), "周期应 ≈1024 µs，实际 {period} µs");
        }
    }
}
