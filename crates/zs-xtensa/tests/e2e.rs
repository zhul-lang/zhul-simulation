//! `zs-xtensa` 的端到端测试：吃 zhul 自研 Xtensa 后端（`zl-cgen-xtensa`）的 ESP8266 自证程序。

use zs_xtensa::run::{Config, Event, StopReason};
use zs_xtensa::run_hex;

const ALIVE: &[u8] = include_bytes!("fixtures/01-esp8266-alive.hex");

/// **ESP8266 `ZL8266-ALIVE` 自证程序**：手写（不经 MIR）的 Xtensa 机器码，往 UART0 FIFO
/// 反复打印 `ZL8266-ALIVE\r\n`（真板实测 2 s 收到 145 行）。
///
/// 覆盖：`L32R`（常量池）、`MOVI`、`S32I`（写 UART0 FIFO / WDT）、`CALL0`/`RET`、`ADDI`、
/// `BNEZ`、`J` 整条链。
#[test]
fn esp8266_alive_prints_over_uart0() {
    let cfg = Config {
        max_steps: 5_000_000,
        ..Config::default()
    };
    let report = run_hex("01-esp8266-alive.hex", ALIVE, &cfg).expect("alive 程序应能跑");
    let text = report.uart_text();
    assert!(
        text.starts_with("ZL8266-ALIVE\r\n"),
        "UART0 输出应以 `ZL8266-ALIVE\\r\\n` 开头，实际 {text:?}（{} 步）",
        report.steps
    );
    assert!(
        text.matches("ZL8266-ALIVE").count() >= 2,
        "应至少打印两行（主循环），实际 {} 行",
        text.matches("ZL8266-ALIVE").count()
    );
    // 只装了一段 IRAM：入口 = 最低段 + 8（常量池占前 8 字节）。
    assert_eq!(report.cpu.pc & 0xFFFF_0000, 0x4010_0000, "PC 应仍在 IRAM");
    let _ = StopReason::StepBudget;
    let _: Vec<&Event> = report.events.iter().collect();
}

const READBACK: &[u8] = include_bytes!("fixtures/02-esp8266-gpio-readback.hex");

/// **GPIO 寄存器读回自证**：每轮"置位 GPIO2 → 读 `GPIO_OUT` → 清零 → 再读 → 差值必须
/// 恰好是 `1<<2`"，通过打 `1`、失败打 `?`。这条覆盖 `L32I`（读 GPIO_OUT）、`SUB`、
/// `GPIO_OUT_W1TS/W1TC` 的读回语义。
#[test]
fn esp8266_gpio_readback_self_test_passes() {
    let cfg = Config {
        max_steps: 2_000_000,
        // 读回程序的常量池是 **4 个字**（16 字节），入口 = IRAM 起点 + 16；
        // HEX 没有入口字段 ⇒ 这里显式给（`zs xtensa --entry` 同口径）。
        entry: Some(0x4010_0010),
        ..Config::default()
    };
    let report = run_hex("02-esp8266-gpio-readback.hex", READBACK, &cfg).expect("读回程序应能跑");
    let text = report.uart_text();
    assert!(!text.is_empty(), "应至少打出一个自证字节");
    assert!(
        text.chars().all(|c| c == '1'),
        "读回自证应全部打 `1`（通过）；出现 `?` 表示 GPIO_OUT 读回不对，实际 {text:?}"
    );
    // GPIO2（bit2）应出现高/低电平事件（置位 → 清零）。
    let pins: Vec<(u8, bool)> = report
        .pin_events()
        .filter_map(|e| match e {
            Event::Pin { pin, high, .. } if *pin == 2 => Some((*pin, *high)),
            _ => None,
        })
        .collect();
    assert!(
        pins.iter().any(|(_, high)| *high) && pins.iter().any(|(_, high)| !*high),
        "GPIO2 应出现置位与清零事件，实际 {pins:?}"
    );
}

const GPIO_INPUT: &[u8] = include_bytes!("fixtures/03-esp8266-gpio-input.hex");

/// 测试用最小环境：把 `GPIO2` 读回成给定电平（模拟外部电路解出来的输入）。
struct Gpio2(bool);
impl zs_xtensa::PinEnv for Gpio2 {
    fn drive(&mut self, _port: u8, _pin: u8, _high: bool) {}
    fn poll(&mut self, _t_us: u64) -> Vec<(u8, u8, bool)> {
        vec![(0, 2, self.0)]
    }
}

/// **Xtensa GPIO 输入读回**：zhul 的 `gpio_input_program()` 每轮读 `GPIO_IN` 的 bit2，
/// 高电平打 `1`、低电平打 `0`。环境把 GPIO2 读回成高/低 ⇒ UART0 上应当全 `1` / 全 `0`。
#[test]
fn esp8266_gpio_input_readback_prints_level() {
    for (level, expect) in [(true, '1'), (false, '0')] {
        let image = zs_core::image::load_bytes(
            "03-esp8266-gpio-input.hex",
            GPIO_INPUT,
            &zs_core::image::LoadOptions::default(),
        )
        .expect("装载");
        let cfg = Config {
            max_steps: 200_000,
            max_cycles: Some(40_000),
            entry: Some(0x4010_0010),
            ..Config::default()
        };
        let mut env = Gpio2(level);
        let report =
            zs_xtensa::run_image_with_env(&image, &cfg, Some(&mut env)).expect("带环境的运行应成功");
        let text = report.uart_text();
        assert!(!text.is_empty(), "应打出至少一个字符（GPIO2={level}）");
        assert!(
            text.chars().all(|c| c == expect),
            "GPIO2={level} 时 UART0 应全打 `{expect}`，实际 {text:?}"
        );
    }
}

const S3_BLINK: &[u8] = include_bytes!("fixtures/04-esp32s3-blink.hex");

/// **Xtensa 第二批：MIR 下译的普通产物（ESP32-S3 / LX7）**。
///
/// `examples/blink-s3` 走 `zl build --target espressif/xtensa-lx7` 的 `mir_lower`：
/// 启动垫片（设栈顶 → 清 state → `call0 main`）→ GPIO45 拉高/拉低/拉高 → `j .` 自旋；
/// UART0 上打印 `S3-OK`。本模型要支持 S3 的 GPIO bank0/bank1（`GPIO_ENABLE1_W1TS` /
/// `GPIO_OUT1_W1TS/W1TC`）、IO_MUX 写吸收、`SAR` 移位族与 `s8i` 字节写。
#[test]
fn esp32s3_mir_blink_prints_and_toggles_gpio45() {
    let cfg = Config {
        max_steps: 100_000,
        max_cycles: Some(20_000),
        clock_hz: 240_000_000,
        entry: Some(0x4200_0000),
        ..Config::default()
    };
    let report = run_hex("04-esp32s3-blink.hex", S3_BLINK, &cfg).expect("S3 MIR 产物应能跑");
    assert!(
        report.uart_text().contains("S3-OK"),
        "UART0 应打印 `S3-OK`，实际 {:?}",
        report.uart_text()
    );
    let pins: Vec<(u8, bool)> = report
        .pin_events()
        .filter_map(|e| match e {
            Event::Pin { pin: 45, high, .. } => Some((45, *high)),
            _ => None,
        })
        .collect();
    assert_eq!(
        pins,
        vec![(45, true), (45, false), (45, true)],
        "GPIO45 应拉高→拉低→拉高（GPIO_OUT1_W1TS/W1TC）"
    );
}

const S3_ECHO: &[u8] = include_bytes!("fixtures/05-esp32s3-echo.hex");

/// **Xtensa 第二批：MIR 下译的 UART 回环产物（ESP32-S3）**。
///
/// `examples/echo-s3`：启动后打 `S3-ECHO`，随后循环 `keyboard.read()` → `console.write([b])`。
/// 仿真注入 `Hi` ⇒ UART0 上必须出现回显（RX `STATUS.RXFIFO_CNT` + 读 FIFO 出队 + TX 写 FIFO）。
#[test]
fn esp32s3_mir_echo_loopback() {
    let cfg = Config {
        max_steps: 500_000,
        max_cycles: Some(200_000),
        clock_hz: 240_000_000,
        entry: Some(0x4200_0000),
        uart_rx: b"Hi".to_vec(),
        ..Config::default()
    };
    let report = run_hex("05-esp32s3-echo.hex", S3_ECHO, &cfg).expect("S3 echo 产物应能跑");
    let text = report.uart_text();
    assert!(text.contains("S3-ECHO"), "应先打 `S3-ECHO`，实际 {text:?}");
    assert!(
        text.contains("Hi"),
        "注入 `Hi` 后应原样回显（UART0 RX → TX），实际 {text:?}"
    );
}
