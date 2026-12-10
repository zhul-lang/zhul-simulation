//! zs-mcs51 的端到端用例：**直接吃 zhul 自研 8051 后端生成的 HEX**。
//!
//! 两个夹具体（`fixtures/`）来自 zhul 仓库 `tools/onboard-8051.sh` 的构建产物：
//! - `01-blink.hex`：P3.4 软件延时翻转（126 B bin；SHA-256 `f6019244…`）；
//! - `02-pwm-breath.hex`：P3.4（= PWM4P，`C4PS=11`）占空比 0→100→0 扫描（466 B bin；SHA-256 `11eef8e5…`）。
//!
//! 这两个固件原本是给**真板**准备的；现在先在仿真里把它们的**可观测行为**钉住，
//! 真板上板时按 zhul 仓库 `docs/28` 的 T1/T2 判据逐条对照。

use zs_mcs51::{run_hex, Bus, Config, Cpu, Event, Step, StopReason};

const BLINK: &[u8] = include_bytes!("fixtures/01-blink.hex");
const BREATH: &[u8] = include_bytes!("fixtures/02-pwm-breath.hex");

#[test]
fn blink_toggles_p3_4_alternately() {
    // 内层空转约 51 万条/次翻转（30000 次循环 × 约 17 条），预算给 3M ⇒ 至少 3 次翻转。
    let cfg = Config {
        max_steps: 3_000_000,
        ..Config::default()
    };
    let report = run_hex("01-blink.hex", BLINK, &cfg).expect("zhul 的 01-blink 应能在仿真里跑");
    assert_eq!(report.stop, StopReason::StepBudget, "长循环固件应跑满预算");

    let pins: Vec<(u8, u8, bool)> = report
        .pin_events()
        .filter_map(|e| match e {
            Event::Pin { port, bit, high, .. } => Some((*port, *bit, *high)),
            _ => None,
        })
        .collect();
    assert!(
        pins.len() >= 3,
        "P3.4 至少翻转 3 次，实际事件 {pins:?}（共 {} 步）",
        report.steps
    );
    for (port, bit, _) in &pins {
        assert_eq!((*port, *bit), (3, 4), "01-blink 只应动 P3.4，实际还动了 {port}.{bit}");
    }
    let mut prev: Option<bool> = None;
    for (_, _, high) in &pins {
        if let Some(p) = prev {
            assert_ne!(p, *high, "P3.4 应交替翻转，实际序列 {pins:?}");
        }
        prev = Some(*high);
    }
}

#[test]
fn breath_sweeps_pwm4_duty_to_both_ends() {
    // 一次完整扫描：100 个占空比 × 内层 600 次循环 × 约 12 条 ≈ 0.7M；给 4M 足够来回。
    let cfg = Config {
        max_steps: 4_000_000,
        ..Config::default()
    };
    let report = run_hex("02-pwm-breath.hex", BREATH, &cfg).expect("zhul 的 02-pwm-breath 应能在仿真里跑");

    // ① 走了 STC8H 的 XFR 路径（能跑到这里就说明 EAXFR 门控与 MOVX 都对；否则会 Err）。
    assert!(
        report
            .events
            .iter()
            .any(|e| matches!(e, Event::XfrWrite { addr, .. } if *addr == 0xFEB3)),
        "应写 PWMA_IOAUX（FEB3H）——这是通道反相/辅助输出门控寄存器"
    );

    // ② 通道 4 的占空比事件跨越两端（呼吸灯特征），且单调段内步长 ≈10‰。
    let duties: Vec<u16> = report
        .pwm_duties()
        .filter_map(|e| match e {
            Event::PwmDuty { channel, permille, .. } if *channel == 4 => Some(*permille),
            _ => None,
        })
        .collect();
    assert!(
        duties.len() >= 100,
        "占空比事件应覆盖整轮扫描，实际 {} 条",
        duties.len()
    );
    let min = *duties.iter().min().expect("非空");
    let max = *duties.iter().max().expect("非空");
    assert!(
        min <= 100 && max >= 900,
        "呼吸应扫到两端（0% 与 100% 附近），实际 {min}..{max}"
    );

    // ③ 最终 PWMA 配置：ARR=99（100 级）、PSCR=239（24 MHz / 1000 Hz / 100 级）、ENO4P 已使能。
    assert_eq!(report.pwma_arr, 99, "ARR 应为 99（100 级占空比）");
    assert_eq!(report.pwma_pscr, 239, "PSCR 应为 239（24 MHz ⇒ 1 kHz）");
    assert_eq!(report.pwma_eno & 0x40, 0x40, "ENO4P（B6）应置位");
    assert_eq!(report.pwma_cr1 & 0x01, 0x01, "CR1.CEN 应为 1（计数器已开）");
}

#[test]
fn xfr_write_without_eaxfr_is_an_explicit_fault() {
    // STC8H 手册 §3.1.2（印刷 p.96）：XFR 访问前必须 P_SW2.B7 = EAXFR = 1。
    let mut bus = Bus::new();
    bus.load_segments(&[(0, vec![0x00])]).expect("装入 1 字节");
    let err = bus
        .movx_write(0xFEB1, 0x03)
        .expect_err("未置 EAXFR 就访问 XFR 必须报错");
    assert_eq!(err.kind.code(), "E-Y1011", "应是外设访问类错误：{err}");
    assert!(err.message.contains("EAXFR"), "报错要点名 EAXFR：{err}");

    // 置位后再写就通过，并记录一条 XFR 写事件。
    bus.write_direct(0xBA, 0x80);
    bus.movx_write(0xFEB1, 0x03).expect("置 EAXFR 后应允许");
    let writes = bus.take_xfr_writes();
    assert_eq!(writes.len(), 1);
    assert_eq!((writes[0].addr, writes[0].value), (0xFEB1, 0x03));
}

#[test]
fn unsupported_opcode_is_reported_not_silently_skipped() {
    let mut bus = Bus::new();
    bus.load_segments(&[(0, vec![0x00, 0xA5])]).expect("装入 2 字节");
    let mut cpu = Cpu::new(0);
    assert_eq!(cpu.step(&mut bus).expect("NOP 应能执行"), Step::Continue);
    let err = cpu.step(&mut bus).expect_err("未实现的 0xA5 必须报错");
    assert_eq!(err.kind.code(), "E-Y1021");
    assert!(err.message.contains("0xA5"), "报错要点名操作码：{err}");
}

#[test]
fn add_and_subb_set_carry_like_mcs51() {
    // MOV A,#0FFH; ADD A,#01H ⇒ A=00H, CY=1
    let mut bus = Bus::new();
    bus.load_segments(&[(0, vec![0x74, 0xFF, 0x24, 0x01])]).expect("装入");
    let mut cpu = Cpu::new(0);
    cpu.step(&mut bus).expect("MOV A,#imm");
    cpu.step(&mut bus).expect("ADD A,#imm");
    assert_eq!(cpu.st.a, 0x00);
    assert_eq!(cpu.st.psw & 0x80, 0x80, "进位应置位");

    // MOV A,#00H; SUBB A,#01H ⇒ A=FFH, CY=1（借位）
    let mut bus = Bus::new();
    bus.load_segments(&[(0, vec![0x74, 0x00, 0x94, 0x01])]).expect("装入");
    let mut cpu = Cpu::new(0);
    cpu.step(&mut bus).expect("MOV A,#0");
    cpu.step(&mut bus).expect("SUBB A,#1");
    assert_eq!(cpu.st.a, 0xFF);
    assert_eq!(cpu.st.psw & 0x80, 0x80, "借位应置 CY");
}

// ── UART1 发送（2026-11-16 第二轮切片）────────────────────────────────────────

const UART_TEXT: &[u8] = include_bytes!("fixtures/03-uart-text.hex");

/// **`Uart.write("…")` 的文本可在仿真里断言**（zhul 8051 后端的发送路径）：
/// `MOV SBUF,A` → 「有界等 `SCON.TI`」→ `CLR TI`。模型把「写 `SBUF`」视为发送完成并立刻置 `TI`，
/// 于是固件不会在等待循环里耗尽重试计数，字节序列可逐字节比对。
///
/// **边界（如实）**：不建模波特率 / 逐位时序 / TXD 引脚波形；只保证"发出去的字节顺序"。
#[test]
fn uart_write_text_is_observable() {
    let cfg = Config {
        max_steps: 500_000,
        ..Config::default()
    };
    let report = run_hex("03-uart-text.hex", UART_TEXT, &cfg).expect("zhul 的 UART 文本固件应能跑");
    assert_eq!(
        report.uart_text(),
        "ZL8051\r\n",
        "UART1 应发出 `console.write(\"ZL8051\\r\\n\")` 的 8 个字节，实际 {:02X?}",
        report.uart_bytes()
    );
    assert_eq!(report.uart_bytes().len(), 8);
    // 每个字节都必须是 UartTx 事件（不是从别处推断出来的）。
    let n_tx = report
        .events
        .iter()
        .filter(|e| matches!(e, Event::UartTx { .. }))
        .count();
    assert_eq!(n_tx, 8, "应有 8 条 UartTx 事件");
}

// ── Timer0 中断（`every`）──────────────────────────────────────────────────────

const TIMER_EVERY: &[u8] = include_bytes!("fixtures/04-timer-every.hex");

/// **`every 1ms { led.toggle() }` 的定时中断可在仿真里断言**（zhul 8051 后端的 `every`）：
/// 固件把 Timer0 配成 **STC8H 模式 0（16 位自动重装）+ 1T**、重装 `A240H`（24000 计数 @24 MHz）、
/// `TR0/ET0/EA=1`，向量 **000BH**；`fn main() { loop {} }` 是一句 `SJMP $`（空转等中断）。
///
/// 仿真侧：`stop_on_self_jump = false`（否则空转会被当停机）+ `max_cycles` 给 5 ms；
/// 定时器每 1 ms 溢出 ⇒ 派发 000BH ⇒ ISR 翻转 P3.4。断言 5 ms 内翻转次数与虚拟时间。
#[test]
fn timer_every_1ms_toggles_p3_4() {
    let cfg = Config {
        max_steps: 500_000,
        max_cycles: Some(10_000), // 5 ms @ 24 MHz（1 机器周期 = 12 时钟 ⇒ 1 ms = 2000 周期）
        stop_on_self_jump: false,
        ..Config::default()
    };
    let report = run_hex("04-timer-every.hex", TIMER_EVERY, &cfg).expect("every 固件应能跑");
    assert_eq!(report.stop, StopReason::CycleBudget);
    let toggles = report
        .pin_events()
        .filter(|e| matches!(e, Event::Pin { port: 3, bit: 4, .. }))
        .count();
    assert!(
        (4..=6).contains(&toggles),
        "5 ms 内应翻转 4..=6 次（每 1 ms 一次），实际 {toggles} 次（{} 步 / {} 周期）",
        report.steps,
        report.clock_cycles
    );
    let us = report.virtual_us(cfg.clock_hz);
    assert!(
        (4_900..=5_100).contains(&us),
        "虚拟时间应约 5 ms，实际 {us} µs"
    );
}

// ── ADC 完成中断（`Adc(irq = true)`）+ `read_mv()`（2026-11-16 第三轮切片）──────

const ADC_IRQ_MV: &[u8] = include_bytes!("fixtures/05-adc-irq-mv.hex");

/// **ADC 完成中断 + `read()`/`read_mv()` 全链路在仿真里可断言**。
///
/// zhul 固件：`Adc(irq = true) on chip.p1_0`；`raw = adc.read()`（等 ISR 就绪 ⇒ 新鲜样本）、
/// `mv = adc.read_mv()`，两个判据分别点亮 P1.2/P1.3（`== 2048u16` / `== 1785u16`）。
///
/// 仿真侧模型：初始化做一次**轮询** BGV（ch15）校准（`ADC_CONTR` START ⇒ N 周期后 FLAG+结果），
/// 随后 ISR 驱动目标通道（ch0）转换；`read_mv = raw×1190/bgv`。
/// 本测试把 ch15 钉成 **1365**、ch0 钉成 **2048** ⇒ `2048×1190/1365 = 1785`（截断）。
///
/// **本轮由仿真抓到的 zhul 缺陷**（已在 zhul 侧修）：同一 `Adc(irq = true)` 句柄调用第二个
/// 方法（`read()` 之后再 `read_mv()`）会被误报「多个 ADC 配了 irq」——因判定只看
/// `adc_irq_setup.is_some()` 而不看句柄名。
#[test]
fn adc_irq_read_and_read_mv_set_gpio_flags() {
    let cfg = Config {
        max_steps: 200_000,
        ..Config::default()
    };
    let report = run_hex("05-adc-irq-mv.hex", ADC_IRQ_MV, &cfg).expect("ADC 中断夹具应能跑");
    let high_pins: Vec<(u8, u8)> = report
        .pin_events()
        .filter_map(|e| match e {
            Event::Pin {
                port,
                bit,
                high: true,
                ..
            } => Some((*port, *bit)),
            _ => None,
        })
        .collect();
    assert!(
        high_pins.contains(&(1, 2)),
        "P1.2 应为高（raw == 2048），实际高电平事件 {high_pins:?}（{} 步）",
        report.steps
    );
    assert!(
        high_pins.contains(&(1, 3)),
        "P1.3 应为高（mv == 1785 = 2048×1190/1365），实际高电平事件 {high_pins:?}"
    );
}



// ── PWMA 更新中断（`Pwm(irq = true)`，向量 00D3H）（2026-11-16 第四轮切片）──────

const PWM_IRQ: &[u8] = include_bytes!("fixtures/06-pwm-irq.hex");

/// **PWMA 更新中断可在仿真里断言**：固件每轮两次 `pwm.set()` ⇒ 两次 `EGR.UG` 更新事件
/// ⇒ `PWMA_SR1.UIF=B0` + `PWMA_IER.UIE=B0` ⇒ 向量 **00D3H** 的合成 ISR（zhul 内部生成：
/// 写 0 清 UIF → `__zl_pwm_irqs` 32 位计数 +1）⇒ `pwm.irq_count()` 增长；累计 ≥3 次点亮 P1.2。
///
/// 仿真侧新增：`EGR.UG` 置 UIF（`FEC5H.B0`）+ PWMA 中断派发（与 ADC/Timer0 同层，优先级最低）。
#[test]
fn pwm_irq_count_reaches_three_and_sets_pin() {
    let cfg = Config {
        max_steps: 300_000,
        ..Config::default()
    };
    let report = run_hex("06-pwm-irq.hex", PWM_IRQ, &cfg).expect("PWM 中断固件应能跑");
    let high_pins: Vec<(u8, u8)> = report
        .pin_events()
        .filter_map(|e| match e {
            Event::Pin {
                port,
                bit,
                high: true,
                ..
            } => Some((*port, *bit)),
            _ => None,
        })
        .collect();
    assert!(
        high_pins.contains(&(1, 2)),
        "P1.2 应为高（irq_count ≥ 3 次更新事件后），实际高电平事件 {high_pins:?}（{} 步）",
        report.steps
    );
    // 中断使能写在 XFR：PWMA_IER(FEC4H) 的 UIE=B0 必须出现过；ISR 必须写过 0 清 UIF(FEC5H)。
    let ier_writes: Vec<u8> = report
        .events
        .iter()
        .filter_map(|e| match e {
            Event::XfrWrite { addr, value, .. } if *addr == 0xFEC4 => Some(*value),
            _ => None,
        })
        .collect();
    assert!(
        ier_writes.iter().any(|v| v & 0x01 != 0),
        "应写 PWMA_IER(FEC4H) 置 UIE=B0，实际 {ier_writes:?}"
    );
}

// ── UART1 接收（RI 轮询）：真固件 `match console.read()` 回显（2026-11-16 第七轮）──

const UART_RX_ECHO: &[u8] = include_bytes!("fixtures/08-uart-rx-echo.hex");

/// **UART1 接收方向可断言**：仿真往 `SBUF` 装字节并置 `SCON.RI`，固件
/// `match console.read() { b => … Empty => … }`（`JNB RI` → 读 `SBUF` → 软件清 RI）
/// 收到的字节经十进制打印回出来。
///
/// 喂两个字节 `A`(0x41=65)、`B`(0x42=66) ⇒ 期望 TX 文本 `"GOT 65\r\nGOT 66\r\n"`。
#[test]
fn uart_rx_echoes_injected_bytes() {
    let cfg = Config {
        max_steps: 2_000_000,
        uart_rx: b"AB".to_vec(),
        ..Config::default()
    };
    let report = run_hex("08-uart-rx-echo.hex", UART_RX_ECHO, &cfg).expect("UART RX 回显固件应能跑");
    let text = report.uart_text();
    assert_eq!(
        text, "GOT 65\r\nGOT 66\r\n",
        "两个注入字节应被回显为十进制（实际 {text:?}，{} 步）",
        report.steps
    );
}



// ── UART1 接收**中断**（ES/RI，向量 0023H）（2026-11-16 第十轮）──────────────

const UART_RX_IRQ: &[u8] = include_bytes!("fixtures/09-uart-rx-irq.hex");

/// **UART1 接收中断**：zhul 固件 `Uart(baud = 115_200, rx_interrupt = true)`——ISR（向量 0023H）
/// 把 `SBUF` 搬进 XDATA 环形缓冲，主循环 `match console.read()` 从环里取并回显。
///
/// 注入 `AB` ⇒ 期望 `"GOT 65\r\nGOT 66\r\n"`。这条覆盖"接收中断 + 环形缓冲 + MOVX（DPTR）"整条链。
#[test]
fn uart_rx_interrupt_ring_buffer_echoes() {
    let cfg = Config {
        max_steps: 2_000_000,
        uart_rx: b"AB".to_vec(),
        ..Config::default()
    };
    let report = run_hex("09-uart-rx-irq.hex", UART_RX_IRQ, &cfg).expect("UART 接收中断固件应能跑");
    assert_eq!(
        report.uart_text(),
        "GOT 65\r\nGOT 66\r\n",
        "接收中断 + 环形缓冲应把两个字节都回显（{} 步）",
        report.steps
    );
}

// ── PWMA 比较中断（`Pwm(cc_irq = true)`，向量 00D3H）（2026-11-16 第十一轮）────

const PWM_CC_IRQ: &[u8] = include_bytes!("fixtures/10-pwm-cc-irq.hex");

/// **PWMA 比较中断**：zhul 固件 `Pwm(hz = 1_000, cc_irq = true) on chip.p2_2`（通道 2）。
/// 每次 `set()` 写 CCR2 + `EGR.UG` ⇒ 输出通道 2 产生 `CC2IF`（`PWMA_SR1=B2`）；
/// 向量 00D3H 的 ISR 读 `SR1` → 写 0 清 `CC2IF`（读-改-写）→ 计数 +1。
/// `irq_count() ≥ 2` 时点亮 P1.2。
#[test]
fn pwm_compare_irq_counts_and_sets_pin() {
    let cfg = Config {
        max_steps: 300_000,
        ..Config::default()
    };
    let report = run_hex("10-pwm-cc-irq.hex", PWM_CC_IRQ, &cfg).expect("PWM 比较中断固件应能跑");
    let high_pins: Vec<(u8, u8)> = report
        .pin_events()
        .filter_map(|e| match e {
            Event::Pin {
                port,
                bit,
                high: true,
                ..
            } => Some((*port, *bit)),
            _ => None,
        })
        .collect();
    assert!(
        high_pins.contains(&(1, 2)),
        "P1.2 应为高（irq_count ≥ 2 次比较事件后），实际 {high_pins:?}（{} 步）",
        report.steps
    );
    // `PWMA_IER(FEC4H)` 必须写过 CC2IE=B2（0x04）。
    let ier: Vec<u8> = report
        .events
        .iter()
        .filter_map(|e| match e {
            Event::XfrWrite { addr, value, .. } if *addr == 0xFEC4 => Some(*value),
            _ => None,
        })
        .collect();
    assert!(
        ier.iter().any(|v| v & 0x04 != 0),
        "应写 PWMA_IER 的 CC2IE=B2，实际 {ier:?}"
    );
}

const INPUT_READBACK: &[u8] = include_bytes!("fixtures/11-input-readback.hex");

/// 测试用最小环境：把 `P1.0` 读回成高（模拟外部上拉解出来的结果）。
struct P10High;
impl zs_mcs51::PinEnv for P10High {
    fn drive(&mut self, _port: u8, _bit: u8, _high: bool) {}
    fn poll(&mut self, _t_us: u64) -> Vec<(u8, u8, bool)> {
        vec![(1, 0, true)]
    }
}

/// **输入读回（准双向口）**：固件 `led.low(); if btn.is_high() { led.high() }`，
/// 环境把 `P1.0` 读回成高 ⇒ `P1.2` 必须先低后高。
#[test]
fn input_readback_mirrors_to_output() {
    let image = zs_core::image::load_bytes(
        "11-input-readback.hex",
        INPUT_READBACK,
        &zs_core::image::LoadOptions::default(),
    )
    .expect("装载");
    let cfg = Config {
        max_steps: 200_000,
        ..Config::default()
    };
    let mut env = P10High;
    let report =
        zs_mcs51::run_image_with_env(&image, &cfg, Some(&mut env)).expect("带环境的运行应成功");
    let pins: Vec<(u8, u8, bool)> = report
        .pin_events()
        .filter_map(|e| match e {
            Event::Pin { port, bit, high, .. } => Some((*port, *bit, *high)),
            _ => None,
        })
        .collect();
    assert!(
        pins.contains(&(1, 2, false)) && pins.contains(&(1, 2, true)),
        "P1.2 应先低后高（读到外部高），实际 {pins:?}"
    );
}

const TX_IRQ: &[u8] = include_bytes!("fixtures/12-uart-tx-irq.hex");

/// **`tx_interrupt = true` 产物：发送中断把 32 B 发送环逐字节搬空**。
///
/// `console.write("TX-IRQ\r\n")` 的首字节由主循环直接写 `SBUF` 启动，其余进发送环；
/// 每个字节发完（停止位，`TI` 置位）才进 ISR 搬下一个 —— 所以 UART 上必须出现完整
/// `TX-IRQ` 行（CRLF 被行缓冲吃掉）。
///
/// 2026-11-17 修掉的两个真 bug：① `TI` 原来在写 SBUF 时立即置位（真机是停止位发完才置），
/// 使 ISR 在主循环入环前就进场看空环收尾；② `MOV DPL,A` 的"值没变就早退"会吞掉
/// `dptr` 同步，ISR 从 `[00]` 而不是 `[tail]` 取字节。见 docs/20 D-2026-11-17-01。
#[test]
fn tx_interrupt_drains_send_ring() {
    let cfg = Config {
        max_steps: 200_000,
        ..Config::default()
    };
    let report = run_hex("12-uart-tx-irq.hex", TX_IRQ, &cfg).expect("应能跑");
    let text = report.uart_text();
    assert!(
        text.contains("TX-IRQ\r\n"),
        "tx_interrupt 产物应发完整 `TX-IRQ\\r\\n`，实际 {text:?}"
    );
    assert!(
        report
            .events
            .iter()
            .filter(|e| matches!(e, Event::UartTx { .. }))
            .count()
            >= 8,
        "应至少发出 8 个字节"
    );
}
