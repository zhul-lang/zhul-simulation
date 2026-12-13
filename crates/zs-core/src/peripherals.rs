//! 最小外设模型（Y2 第一步）。
//!
//! 设计依据：[`docs/04-MCU与外设模型.md`](../../../docs/04-MCU与外设模型.md)。
//!
//! # 为什么需要它
//!
//! Y1 的执行内核能吃掉zhul生成的机器码，但固件跑到**第一个寄存器访问**就停下了
//! （实测 12 个示例停在 32–44 条指令）。没有寄存器语义，就无法观察固件的行为：
//! LED 亮没亮、串口发了什么、时钟配成了多少。
//!
//! # 挂在哪里
//!
//! 模型挂在 `Memory` 的访问路径上，而不是 CPU 里：
//!
//! * 访问**已建模**寄存器 → 按模型语义返回值/生效，执行继续；
//! * 访问**未建模**的外设地址 → 保持 Y1 的行为（`FaultKind::Peripheral` → `peripheral_access`），
//!   **如实报告"这里还没有模型"**，而不是假装成功。
//!
//! 这条分界是刻意的：模型覆盖率可以逐步提高，但"没模型"必须能被看见
//! （[`docs/01-定位与原则.md`](../../../docs/01-定位与原则.md) 的硬约定：显式失败优于静默降级）。
//!
//! # 已声明的诚实边界
//!
//! * **引脚电平 = 输出数据寄存器**：没有电气求解器，`IDR` 直接反映 `ODR`。
//!   因此本模型能回答"固件写了什么"，**不能**回答"引脚上真的是几伏"。
//! * **时钟就绪位立即就绪**：`HSERDY`/`PLLRDY` 跟随使能位立即置位，不建模起振与锁定延时。
//!   这会让固件的轮询循环立即通过——属于 [《18-差异清单》](../../../docs/18-差异清单.md)
//!   里"时钟切换稳定时间"那一类，微秒时序只能认真机。
//! * **SysTick 不自行计数**：`VAL` 只是寄存器。节拍推进需要中断分发（第二步）。

use std::collections::BTreeMap;

/// 已建模外设的地址区间（闭区间）。
const RCC: (u32, u32) = (0x4002_1000, 0x4002_13FF);
const RCC_F4: (u32, u32) = (0x4002_3800, 0x4002_3BFF);
const RCC_H7: (u32, u32) = (0x5802_4400, 0x5802_47FF);
const FLASH: (u32, u32) = (0x4002_2000, 0x4002_23FF);
const GPIOA: (u32, u32) = (0x4001_0800, 0x4001_0BFF);
const GPIOB: (u32, u32) = (0x4001_0C00, 0x4001_0FFF);
const GPIOC: (u32, u32) = (0x4001_1000, 0x4001_13FF);
const GPIOD: (u32, u32) = (0x4001_1400, 0x4001_17FF);
/// STM32F4 (AHB1 `0x4002_0000`) / STM32H7 (AHB4 `0x5802_0000`) / STM32G0 (IOPORT `0x5000_0000`) 新式 GPIO（MODER/IDR/ODR/BSRR/BRR）。
const GPIO_F4: (u32, u32) = (0x4002_0000, 0x4002_0FFF);
const GPIO_H7: (u32, u32) = (0x5802_0000, 0x5802_0FFF);
const GPIO_G0_BASES: [u32; 3] = [0x5000_0000, 0x5000_0400, 0x5000_0C00];
/// RP2040 SIO 单周期 GPIO 寄存器窗口（`0xD000_0000..=0xD000_003F`）。
const RP2040_SIO: (u32, u32) = (0xD000_0000, 0xD000_003F);
/// nRF52840 P0 GPIO 寄存器窗口（`0x5000_0500..=0x5000_05FF`：OUT/OUTSET/OUTCLR/IN/DIR）。
const NRF52_P0: (u32, u32) = (0x5000_0500, 0x5000_05FF);
const SYSTICK: (u32, u32) = (0xE000_E010, 0xE000_E01F);
/// 通用定时器（TIM2/TIM3/TIM4 寄存器映射相同，基址连续）。
///
/// STM32F103：TIM2 = 0x40000000、TIM3 = 0x40000400、TIM4 = 0x40000800，
/// 每个占 0x400。**必须三者都建模**：zhul的 debug 档用 TIM2、release 档用 TIM3
/// （`-O2` 下 clang 选了另一路通道），只建 TIM2 会让发布档停在第一个 PWM 寄存器写。
const TIM_COMMON: (u32, u32) = (0x4000_0000, 0x4000_0BFF);
/// SCB（系统控制块）：只需要 `ICSR.VECTACTIVE`。
const SCB: (u32, u32) = (0xE000_ED00, 0xE000_ED0F);
/// NVIC：`ISER`/`ICER`/`ISPR`/`ICPR`/`IABR`/`IPR`。
const NVIC: (u32, u32) = (0xE000_E100, 0xE000_E4FF);
/// SCB 的 `DEMCR`（Debug Exception and Monitor Control Register，**独立的 32 位窗口**）。
///
/// 它不在 `SCB` 的 `0xE000ED00..0xE000ED0F` 里——`0xE000EDFC` 是给调试用的单独寄存器。
/// zhul的 release 启动路径会读它（看 `TRCENA`），不建模就会停在 `peripheral_access`。
/// 语义：**纯读写寄存器**，没有我们关心得了的硬件副作用（向量捕获没做）。
const DEMCR: (u32, u32) = (0xE000_EDFC, 0xE000_EDFF);
/// USART1/2/3（`0x40013800` / `0x40004400` / `0x40004800`）。
///
/// 为什么按"**线路级**"建模而不是"字节级收发"：固件能断言的东西是
/// **串口上出现了什么文字**，而 `str-demo` / `test-double` / `gps-uart` 这类
/// 示例的价值全在输出内容上。所以这里把 TX 字节**攒成行**再落成 `uart_line` 事件，
/// RX 则按脚本喂字节（与 ADC 的 analog_script 同一个思路）。
const USART: [(u32, u32); 3] = [
    (0x4001_3800, 0x4001_3BFF),
    (0x4000_4400, 0x4000_47FF),
    (0x4000_4800, 0x4000_4BFF),
];

/// I2C1/I2C2（`0x40005400` / `0x40005800`）。
///
/// 建模思路：**合成从机**。真实 I2C 从机的行为（传感器寄存器、Flash ID）由
/// "注入的应答脚本"表达，引擎只负责主控器的**标志与时序契约**：
/// `SB`（起始完成）/`ADDR`（地址被应答）/`TXE`/`BTF`/`RXNE`/`AF`（无应答）。
///
/// 为什么不做真实时序：仿真的价值在"固件逻辑对不对"，不在总线电平；
/// 而只要标志语义与真机一致，驱动的**轮询路径**就完全一样（这是它最容易错的地方）。
const I2C: [(u32, u32); 2] = [(0x4000_5400, 0x4000_57FF), (0x4000_5800, 0x4000_5BFF)];
/// SPI1/SPI2（`0x40013000` / `0x40003800`）。
const SPI: [(u32, u32); 2] = [(0x4001_3000, 0x4001_33FF), (0x4000_3800, 0x4000_3BFF)];

/// DWT（Data Watchpoint and Trace，`0xE0001000..`）。
///
/// zhul把 **`DWT_CYCCNT` 当作微秒时基**：`zl_delay_us` / `us_now()` 都读它，
/// 而且初始化时**读两次验证它真的在走**——不走就点名停机。
/// 所以它不是"可以不建模的调试寄存器"，而是**固件的时间基准**。
///
/// 出处：ARMv7-M 架构参考手册的 DWT 章 + CMSIS `core_cm3.h`
/// （`DWT_CTRL` 0xE0001000 bit0 = `CYCCNTENA`、`DWT_CYCCNT` 0xE0001004、
/// `DEMCR` bit24 = `TRCENA` 是总开关）。STM32F1 的厂商 SVD 里没有 DWT。
const DWT: (u32, u32) = (0xE000_1000, 0xE000_1FFF);
/// NVIC 软件触发中断寄存器 `STIR`。
const NVIC_STIR: (u32, u32) = (0xE000_EF00, 0xE000_EF03);
/// ADC1。STM32F103 上位于 0x40012400。
const ADC1: (u32, u32) = (0x4001_2400, 0x4001_27FF);

/// GPIO 端口编号（0=A）。用于把寄存器写翻译成"哪个脚变成了什么电平"。
pub type Port = u8;

/// 一次 GPIO 输出电平变化（把寄存器写翻译成可断言的事实）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GpioTransition {
    pub port: Port,
    pub pin: u8,
    /// 变化后的电平。
    pub high: bool,
}

/// 一次 GPIO 引脚模式变化（CRL/CRH 把引脚在输入 ↔ 输出之间切换）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PinModeChange {
    pub port: Port,
    pub pin: u8,
    /// 变化后是否为输出。
    pub output: bool,
    /// 输出是否为开漏。
    pub open_drain: bool,
    /// 变化时刻的 ODR 电平。
    pub high: bool,
}

/// 一次 PWM 占空比写入。
///
/// **这是一条"固件要求了什么"的记录，不是引脚波形**：计数器不跑（见模块头的诚实边界），
/// 所以zhul-simulation能断言"固件把通道 2 的占空比设成了 500/1000"，
/// **不能**断言"引脚上出现了 50% 占空比的方波"。后者需要跑计数器并做引脚复用映射。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PwmDuty {
    /// 定时器名（`TIM2`/`TIM3`/`TIM4`）。**事件必须能区分是哪一个**——
    /// 同一份固件在 debug/release 下可能走不同定时器。
    pub timer: &'static str,
    /// 定时器通道号（1–4）。
    pub channel: u8,
    /// 比较值（`CCRx`）。
    pub compare: u32,
    /// 自动重装值（`ARR`），即周期。
    pub period: u32,
}

/// 一个 GPIO 引脚的**工作模式**（由 CRL/CRH 的 4 位 + ODR 解码）。
///
/// STM32F1 的每引脚 4 位 = `CNF[1:0]` + `MODE[1:0]`：
/// - `MODE == 0` 是输入，此时 `CNF` 选 模拟 / 浮空 / 上下拉（上下拉由 `ODR` 位决定）；
/// - `MODE != 0` 是输出（2/10/50 MHz），此时 `CNF` 选 推挽/开漏、通用/复用。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GpioMode {
    Analog,
    FloatingInput,
    PullUpInput,
    PullDownInput,
    PushPullOutput,
    OpenDrainOutput,
    AfPushPull,
    AfOpenDrain,
}

impl GpioMode {
    /// 由 4 位配置 + ODR 位解码。**编码来自 RM0008 §9.1.1/§9.1.2 的表**。
    pub fn decode(nibble: u8, odr_high: bool) -> Self {
        let mode = nibble & 0x3;
        let cnf = (nibble >> 2) & 0x3;
        if mode == 0 {
            match cnf {
                0 => Self::Analog,        // 模拟输入
                1 => Self::FloatingInput, // 浮空输入（复位默认）
                2 => {
                    if odr_high {
                        Self::PullUpInput // 上拉/下拉输入：ODR=1 上拉
                    } else {
                        Self::PullDownInput
                    }
                }
                _ => Self::FloatingInput, // 保留编码，按浮空处理
            }
        } else {
            match cnf {
                0 => Self::PushPullOutput,  // 通用推挽输出
                1 => Self::OpenDrainOutput, // 通用开漏输出
                2 => Self::AfPushPull,      // 复用推挽
                _ => Self::AfOpenDrain,     // 复用开漏
            }
        }
    }
    /// 是否为输出方向。
    pub fn is_output(self) -> bool {
        matches!(
            self,
            Self::PushPullOutput | Self::OpenDrainOutput | Self::AfPushPull | Self::AfOpenDrain
        )
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Analog => "analog",
            Self::FloatingInput => "floating",
            Self::PullUpInput => "pullup",
            Self::PullDownInput => "pulldown",
            Self::PushPullOutput => "pushpull",
            Self::OpenDrainOutput => "opendrain",
            Self::AfPushPull => "af_pushpull",
            Self::AfOpenDrain => "af_opendrain",
        }
    }
}

/// 四个 GPIO 端口的配置快照（传给外部电路环境）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GpioConfig {
    /// `[port][pin]` → 工作模式。
    pub modes: [[GpioMode; 16]; 4],
    /// 每个端口的输出数据寄存器。
    pub odr: [u16; 4],
}

impl GpioConfig {
    pub fn mode(&self, port: u8, pin: u8) -> GpioMode {
        self.modes[(port as usize).min(3)][(pin as usize).min(15)]
    }
    pub fn odr(&self, port: u8, pin: u8) -> bool {
        self.odr[(port as usize).min(3)] & (1 << (pin & 0xF)) != 0
    }
    /// 复位默认（全部浮空输入），用于测试与比较。
    pub fn floating() -> Self {
        Self {
            modes: [[GpioMode::FloatingInput; 16]; 4],
            odr: [0; 4],
        }
    }
}

/// 一次 ADC 采样（固件读了数据寄存器）。
///
/// `value` 来自**测试注入的模拟量脚本**，不是真实电压——所以它回答的是
/// "固件拿到这个读数后做了什么"，而不是"这个电压真的是多少"。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AdcSample {
    /// 通道号（取自 `SQR3` 的低 5 位）。
    pub channel: u8,
    /// 转换结果。
    pub value: u16,
}

/// I2C 主控器 + **合成从机**的状态（一组）。
///
/// 字段名对齐 RM0008 第 26 章：`SB`/`ADDR`/`BTF`/`TXE`/`RXNE`/`AF` 在 SR1，
/// `MSL`/`BUSY` 在 SR2。`ADDR` 的清除条件是**先读 SR1 再读 SR2**——驱动就是这么做的。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct I2cState {
    /// 起始条件已完成（`SR1.SB`）。
    pub sb: bool,
    /// 地址阶段完成且被应答（`SR1.ADDR`）。
    pub addr_done: bool,
    /// 是否处于"已寻址"状态（地址阶段之后、STOP 之前）。
    pub addressed: bool,
    /// 当前方向：`true` = 主机读（从机发）。
    pub reading: bool,
    /// 无应答（`SR1.AF`，写 0 清除）。
    pub nack: bool,
    /// 总线忙（`SR2.BUSY`；起始前置 1、STOP 后落 0）。
    pub busy: bool,
    /// 本次事务的从机地址（7 位）。
    pub addr: u8,
    /// 主机写出的数据字节。
    pub wr: Vec<u8>,
    /// 合成从机的 7 位地址（注入设置）；`None` = 一律不应答。
    pub slave_addr: Option<u8>,
    /// **从机的应答脚本**（注入设置，跨事务复用）。
    ///
    /// 与 `rd` 分开的原因：`rd` 是"本次事务还剩几个字节"，而脚本是**器件属性**。
    /// 曾经把两者合成一个字段，于是在 START 时清空 → 下次事务从机"忘记怎么回答"，
    /// 地址阶段直接 NACK——驱动看到的就是"器件不存在"。
    pub script: Vec<u8>,
    /// 本次事务从机还要返回的字节队列。
    pub rd: Vec<u8>,
    /// 总线时间线末尾（CPU 周期）：当前起始/字节/停止在线上真正移完的时刻。
    ///
    /// SB / ADDR / TXE / BTF 只在 `cycles >= bus_t` 后才置位——真硬件上 400 kHz 一个字节要 9 个 SCL 周期（22.5 µs），
    /// 不建模这个等待，固件就会在几百纳秒内"发完"一整屏数据，时序与波形都是假的。
    pub bus_t: u64,
    /// SCL / SDA 当前是否被拉低（默认 false = 上拉空闲高电平）。
    pub scl_low: bool,
    pub sda_low: bool,
}

/// I2C 总线上一次**真实电平跳变**（按位时序生成：START / 8 位数据 / ACK / STOP）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct I2cEdge {
    /// I2C 端口号（1 起）。
    pub port: u8,
    /// 跳变时刻（累计 CPU 周期）。
    pub t_cycles: u64,
    /// `true` = SCL，`false` = SDA。
    pub scl: bool,
    /// 跳变后的电平（`true` = 高）。
    pub high: bool,
}

/// SPI 主控器 + **合成从机**的状态（一组）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SpiState {
    /// 已发送字节（供断言/dump）。
    pub wr: Vec<u8>,
    /// 从机应答队列（每写一个字节，就从这里弹一个作为"同时收到的字节"）。
    pub rd: Vec<u8>,
    /// 最近一次交换收到的字节（`RXNE` 时读 DR 得到）。
    pub rx: Vec<u8>,
}

/// 一次 SPI **字节交换**：写 `DR` 发一个字节、同时收一个字节。
///
/// 为什么值得进 trace：很多器件没有 LED/串口可看，**总线上的字节就是唯一事实**。
/// 有了它，"注入的从机应答被固件读到了"可以直接断言，而不是靠固件碰巧点个灯。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpiXfer {
    /// SPI 端口号（1 起，与 `inject: spi.slave` 的 `port` 一致）。
    pub port: u8,
    /// 主机发出的字节（MOSI）。
    pub mosi: u8,
    /// 从机同时返回的字节（MISO）。
    pub miso: u8,
}

/// 一次 I2C **事务动作**：地址阶段或一个数据字节。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct I2cXfer {
    /// I2C 端口号（1 起）。
    pub port: u8,
    /// 7 位从机地址（来自地址阶段）。
    pub addr: u8,
    /// `true` = 主机读（从机发数据）。
    pub reading: bool,
    /// 本次动作的字节值。
    pub byte: u8,
    /// 是否被应答（`false` = NACK）。
    pub ack: bool,
}

/// 一行串口输出（TX 侧攒到换行才成型）。
///
/// 为什么按"行"而不是"字节"落事件：固件能断言的价值在**输出内容**。
/// 字节级事件对"断言串口打印了什么"毫无用处，还会把 trace 灌满。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UartLine {
    /// 端口名（`USART1`/`USART2`/`USART3`）。
    pub port: &'static str,
    /// 行内容（已去掉行尾 `\r\n`）。
    pub text: String,
    /// 是不是"没等到换行、运行结束时被迫刷出来的半行"。
    pub partial: bool,
}

/// 外设模型的可保存状态（`zmach/1` 的一部分）。
///
/// **逐字段列出**而不是"把整个 PeripheralSet clone 下来"：快照必须能落盘，
/// 而落盘要求读写对称、版本可辨。漏字段由 `snapshot == restore().snapshot()` 测试兜住。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PeripheralSnapshot {
    pub regs: Vec<(u32, u32)>,
    pub writes: Vec<(u32, u32)>,
    pub transitions: Vec<GpioTransition>,
    pub systick_val: u32,
    pub systick_countflag: bool,
    pub pwm_duties: Vec<PwmDuty>,
    pub analog_script: Vec<u16>,
    pub analog_cursor: usize,
    pub adc_last_value: u16,
    pub adc_samples: Vec<AdcSample>,
    pub adc_pending: bool,
    pub vectactive: u32,
    pub nvic_enabled: [u32; 8],
    pub nvic_pending: [u32; 8],
    pub injections: Vec<String>,
    pub idr_external: [u16; 4],
    pub idr_external_mask: [u16; 4],
    pub cycles: u64,
    pub cyccnt_anchor_cycles: u64,
    pub cyccnt_anchor_value: u32,
    /// 每个 USART 未完成的行。
    pub uart_tx_line: [String; 3],
    /// 已完成的串口输出行。
    pub uart_lines: Vec<UartLine>,
    /// 每个 USART 待接收字节。
    pub uart_rx: [Vec<u8>; 3],
    /// I2C 控制器 + 合成从机状态。
    pub i2c: [I2cState; 2],
    /// SPI 控制器 + 合成从机状态。
    pub spi: [SpiState; 2],
    /// SPI 字节交换记录。
    pub spi_xfers: Vec<SpiXfer>,
    /// I2C 事务动作记录。
    pub i2c_xfers: Vec<I2cXfer>,
}

/// 已建模的外设寄存器集合。
///
/// 用 `BTreeMap` 而不是 `HashMap`：迭代顺序确定，便于"双跑逐字节一致"的回归。
#[derive(Debug, Clone, Default)]
pub struct PeripheralSet {
    regs: BTreeMap<u32, u32>,
    /// 每次寄存器写（按发生顺序），供报告与断言。
    writes: Vec<(u32, u32)>,
    /// GPIO 输出电平变化序列。
    transitions: Vec<GpioTransition>,
    /// SysTick 当前计数值（自 LOAD 向下计数；到 0 触发并重装）。
    systick_val: u32,
    /// SysTick COUNTFLAG（读 CTRL 时清零，符合芯片语义）。
    systick_countflag: bool,
    /// PWM 占空比写入序列。
    pwm_duties: Vec<PwmDuty>,
    /// 模拟量脚本：每次 ADC 转换按顺序取一个值，取完后停在最后一个。
    analog_script: Vec<u16>,
    /// 下一次 ADC 转换取脚本的第几个值。
    analog_cursor: usize,
    /// 最近一次转换结果（没新转换时读 `DR` 返回它，与真机一致）。
    adc_last_value: u16,
    /// 采样记录。
    adc_samples: Vec<AdcSample>,
    /// 是否有一个"已完成但还没被读走"的转换（`CR2.SWSTART` 触发，读 `DR` 消费）。
    ///
    /// 为什么需要它：以前 `SR` 恒返回 EOC，且采样按"值相同"去重——
    /// 结果是**固件又转换了一次、值也一样，事件就被吞掉**。
    /// 症状是"任务明明在跑，trace 里却只有第一次的采样"，
    /// 而按值去重看起来"更干净"，实际上是在**静默丢事实**。
    adc_pending: bool,
    /// 当前异常号（由运行循环同步）；`ICSR.VECTACTIVE` 直接反映它。
    vectactive: u32,
    /// NVIC 使能位（按 32 位分组）。
    nvic_enabled: [u32; 8],
    /// NVIC 挂起位。
    nvic_pending: [u32; 8],
    /// 中断注入记录（每次注入都进 trace，见 docs/19§5.1）。
    injections: Vec<String>,
    /// 外部电路提供的**输入电平**（按端口）。
    ///
    /// 为什么需要它：GPIO 的 IDR 原本只是 ODR 的镜像（"输出什么就读到什么"），
    /// 那只对"只做输出"的固件成立。一旦接上电路，输入引脚的电平由**节点电压**决定
    /// （按键、分压、外部驱动），固件必须能读到那个值——否则"读引脚"永远是自说自话。
    idr_external: [u16; 4],
    /// 哪些位由外部电路决定（其余位仍按 ODR 镜像）。
    idr_external_mask: [u16; 4],
    /// 当前累计周期数（由运行循环每步喂进来，供 `DWT_CYCCNT` 读回）。
    cycles: u64,
    /// 当前 LR（诊断用：能看出"是谁在访问外设"）。
    cpu_lr: u32,
    /// 当前指令地址（由运行循环每步喂进来，**只用于诊断报文**）。
    ///
    /// 有它，"外设访问出错"才能报出"是哪条指令干的"——`docs/00` 的 hint 就要求
    /// "报文必须给出地址与最近的可疑符号"，而地址只有一半信息。
    cpu_pc: u32,
    /// 每个 USART 的**当前未完成行**（TX 侧）。
    uart_tx_line: [String; 3],
    /// 已完成的**串口输出行**（按发生顺序）。
    uart_lines: Vec<UartLine>,
    /// 每个 USART 的待接收字节（RX 脚本，由注入设置）。
    uart_rx: [std::collections::VecDeque<u8>; 3],
    /// I2C 控制器状态（按端口）。
    i2c: [I2cState; 2],
    /// SPI 控制器状态（按端口）。
    spi: [SpiState; 2],
    /// SPI 字节交换记录（顺序 = 发生顺序）。
    spi_xfers: Vec<SpiXfer>,
    /// I2C 事务动作记录。
    i2c_xfers: Vec<I2cXfer>,
    /// I2C 总线位级电平跳变（SCL / SDA）。
    i2c_edges: Vec<I2cEdge>,
    /// GPIO 引脚模式变化（输入 ↔ 输出）。
    pin_modes: Vec<PinModeChange>,
    /// 内核时钟（Hz）：I2C 按 `CR2.FREQ` / `CCR` 换算 SCL 周期时用；0 = 按 72 MHz。
    cpu_hz: u64,
    /// `CYCCNT` 上次被写时的周期基准与写入值。
    ///
    /// 真硬件上 `CYCCNT` 每来一个内核时钟 +1，写它就从写的值重新开始数。
    /// 仿真里用"基准 + 差值"表达，既不丢周期，也不用每步去改一个寄存器。
    cyccnt_anchor_cycles: u64,
    cyccnt_anchor_value: u32,
}

impl PeripheralSet {
    /// STM32F103C8T6 的默认实例（含各寄存器的复位值）。
    pub fn stm32f103c8t6() -> Self {
        let mut s = Self::default();
        // RCC_CR 复位值：HSION=1、HSITRIM=0x10、HSIRDY=1 → 0x0000_0083
        s.regs.insert(RCC.0, 0x0000_0083);
        // FLASH_ACR 复位值：PRFTBE=1、PRFTBS=1 → 0x30（LATENCY=0）
        s.regs.insert(FLASH.0, 0x0000_0030);
        // GPIO CRL/CRH 复位值：0x44444444（浮空输入）
        for base in [GPIOA.0, GPIOB.0, GPIOC.0, GPIOD.0] {
            s.regs.insert(base, 0x4444_4444);
            s.regs.insert(base + 0x04, 0x4444_4444);
        }
        // SysTick_CALIB：TENMS=9000（72 MHz 下 1 ms 的 10 倍）
        s.regs.insert(SYSTICK.0 + 0x0C, 0x0000_2328);
        s
    }

    pub fn writes(&self) -> &[(u32, u32)] {
        &self.writes
    }

    pub fn transitions(&self) -> &[GpioTransition] {
        &self.transitions
    }

    /// 某个 GPIO 端口当前的输出数据寄存器值（可观测的"引脚被驱动成什么"）。
    pub fn gpio_odr(&self, port: Port) -> u16 {
        self.regs
            .get(&(gpio_base(port) + 0x0C))
            .copied()
            .unwrap_or(0) as u16
    }

    /// 推进 SysTick 计数；返回"本次是否到期"（上层据此挂起 SysTick 异常）。
    ///
    /// `load == 0` 时按规范每周期都到期；为避免在此处形成循环，直接置 COUNTFLAG 并消费全部周期。
    pub fn systick_tick(&mut self, cycles: u64) -> bool {
        let ctrl = self.get(SYSTICK.0);
        if ctrl & 0x1 == 0 {
            return false; // ENABLE = 0
        }
        // CLKSOURCE = 0 表示走参考时钟（HCLK/8），计数速度是处理器时钟的 1/8
        let cycles = if ctrl & 0x4 != 0 { cycles } else { cycles / 8 };
        let load = self.get(SYSTICK.0 + 0x04) & 0x00FF_FFFF;
        if load == 0 {
            self.systick_countflag = true;
            return true;
        }
        let mut fired = false;
        let mut left = cycles;
        while left > 0 {
            if self.systick_val == 0 {
                self.systick_val = load; // 到 0 后重装
            }
            let step = left.min(self.systick_val as u64);
            self.systick_val = self.systick_val.saturating_sub(step as u32);
            left -= step;
            if self.systick_val == 0 {
                fired = true;
                self.systick_countflag = true;
            }
        }
        fired
    }

    /// 设置模拟量脚本：每次 ADC 转换按顺序取一个值，取完后停在最后一个。
    ///
    /// 这是"仿真测试"要的核心能力之一：**注入输入，断言输出**。
    pub fn set_analog_script(&mut self, values: Vec<u16>) {
        self.analog_script = values;
        self.analog_cursor = 0;
    }

    fn next_analog(&mut self) -> u16 {
        if self.analog_script.is_empty() {
            return 0;
        }
        let i = self.analog_cursor.min(self.analog_script.len() - 1);
        self.analog_cursor = self.analog_cursor.saturating_add(1);
        self.analog_script[i]
    }

    /// ADC 采样记录。
    pub fn adc_samples(&self) -> &[AdcSample] {
        &self.adc_samples
    }

    /// TX 收到一个字节：可打印就攒进当前行，换行就成型。
    fn uart_push_tx(&mut self, idx: usize, byte: u8) {
        if byte == b'\n' {
            let mut text = std::mem::take(&mut self.uart_tx_line[idx]);
            if text.ends_with('\r') {
                text.pop();
            }
            self.uart_lines.push(UartLine {
                port: usart_name(USART[idx].0),
                text,
                partial: false,
            });
            return;
        }
        // 防止固件刷屏把内存吃光：单行上限 512 字节，超出就强制成一行（标记 partial）
        if self.uart_tx_line[idx].len() >= 512 {
            let text = std::mem::take(&mut self.uart_tx_line[idx]);
            self.uart_lines.push(UartLine {
                port: usart_name(USART[idx].0),
                text,
                partial: true,
            });
        }
        // 只保留可打印字符（\t 与 >=0x20）；控制字节丢弃但**计为可见**?
        // 不：控制字节不进文本，避免把二进制噪声混进"输出内容"。
        if byte == b'\t' || byte >= 0x20 {
            self.uart_tx_line[idx].push(byte as char);
        }
    }

    /// 运行结束时把**没等到换行的半行**刷出来（`dbg-print` 这类不带 `\n` 的输出）。
    pub fn flush_uart_partial(&mut self) {
        for (idx, line) in self.uart_tx_line.iter_mut().enumerate() {
            if line.is_empty() {
                continue;
            }
            let text = std::mem::take(line);
            self.uart_lines.push(UartLine {
                port: usart_name(USART[idx].0),
                text,
                partial: true,
            });
        }
    }

    /// 给 I2C 装一个**合成从机**：地址 + 读方向要返回的字节。
    ///
    /// 地址不匹配时控制器会给 NACK（`AF`）——与真机一致：驱动器据此判断"器件不在"。
    pub fn set_i2c_slave(&mut self, port: u8, addr: u8, reads: &[u8]) {
        let idx = (port as usize).saturating_sub(1).min(1);
        self.i2c[idx].slave_addr = Some(addr & 0x7F);
        self.i2c[idx].script = reads.to_vec();
    }

    /// 给 SPI 装一个**合成从机**：每写一个字节就回一个（按序取）。
    pub fn set_spi_slave(&mut self, port: u8, reads: &[u8]) {
        let idx = (port as usize).saturating_sub(1).min(1);
        self.spi[idx].rd = reads.to_vec();
    }

    /// 已完成的串口输出行。
    pub fn uart_lines(&self) -> &[UartLine] {
        &self.uart_lines
    }

    /// SPI 字节交换记录（按发生顺序）。
    pub fn spi_xfers(&self) -> &[SpiXfer] {
        &self.spi_xfers
    }

    /// I2C 事务动作记录（按发生顺序）。
    pub fn i2c_xfers(&self) -> &[I2cXfer] {
        &self.i2c_xfers
    }

    /// I2C 总线位级电平跳变（按产生顺序；同一端口内时间单调不减）。
    pub fn i2c_edges(&self) -> &[I2cEdge] {
        &self.i2c_edges
    }

    /// 设置内核时钟（运行循环在第一条指令前调用）。
    pub fn set_cpu_hz(&mut self, hz: u64) {
        self.cpu_hz = hz;
    }

    /// GPIO 引脚模式变化（按发生顺序）。
    pub fn pin_modes(&self) -> &[PinModeChange] {
        &self.pin_modes
    }

    /// 按 RM0008 §26.6.8 换算 SCL 低/高电平持续时间（CPU 周期）。
    ///
    /// * 标准模式：T_low = T_high = CCR × T_pclk；
    /// * 快速模式 DUTY=0：T_low = 2·CCR，T_high = CCR；DUTY=1：T_low = 16·CCR，T_high = 9·CCR；
    /// * CCR 或 FREQ 未配置时按 100 kHz 标准模式。
    fn i2c_scl_timing(&self, idx: usize) -> (u64, u64) {
        let base = I2C[idx].0;
        let cpu = if self.cpu_hz == 0 { 72_000_000 } else { self.cpu_hz };
        let ccr_reg = self.get(base + 0x1C);
        let ccr = (ccr_reg & 0xFFF) as u64;
        let freq_mhz = (self.get(base + 0x04) & 0x3F) as u64;
        let (lo_pclk, hi_pclk) = if ccr_reg & (1 << 15) == 0 {
            (ccr, ccr)
        } else if ccr_reg & (1 << 14) == 0 {
            (2 * ccr, ccr)
        } else {
            (16 * ccr, 9 * ccr)
        };
        if ccr == 0 || freq_mhz == 0 {
            let half = (cpu / 200_000).max(1);
            return (half, half);
        }
        let pclk = freq_mhz * 1_000_000;
        let conv = |p: u64| ((p as u128 * cpu as u128) / pclk as u128).max(1) as u64;
        (conv(lo_pclk), conv(hi_pclk))
    }

    fn i2c_line(&mut self, idx: usize, t: u64, scl: bool, high: bool) {
        let st = &mut self.i2c[idx];
        let cur_low = if scl { st.scl_low } else { st.sda_low };
        if cur_low == !high {
            return;
        }
        if scl {
            st.scl_low = !high;
        } else {
            st.sda_low = !high;
        }
        self.i2c_edges.push(I2cEdge { port: idx as u8 + 1, t_cycles: t, scl, high });
    }

    /// 在总线时间线上调度 START（含重复起始）。
    fn i2c_bus_start(&mut self, idx: usize) {
        let (lo, hi) = self.i2c_scl_timing(idx);
        let mut t = self.cycles.max(self.i2c[idx].bus_t);
        if self.i2c[idx].scl_low {
            // 重复起始：SCL 低时先释放 SDA，再拉高 SCL
            self.i2c_line(idx, t, false, true);
            t += lo;
            self.i2c_line(idx, t, true, true);
            t += hi / 2;
        }
        // START：SCL 高时 SDA 下降，然后 SCL 下降
        self.i2c_line(idx, t, false, false);
        t += hi;
        self.i2c_line(idx, t, true, false);
        self.i2c[idx].bus_t = t;
    }

    /// 在总线时间线上调度一个字节（8 位 MSB 先 + 第 9 位 ACK；`ack` = 接收方拉低 SDA）。
    fn i2c_bus_byte(&mut self, idx: usize, byte: u8, ack: bool) {
        let (lo, hi) = self.i2c_scl_timing(idx);
        let mut t = self.cycles.max(self.i2c[idx].bus_t);
        for k in (0..8).rev() {
            self.i2c_line(idx, t + lo / 4, false, (byte >> k) & 1 != 0);
            self.i2c_line(idx, t + lo, true, true);
            self.i2c_line(idx, t + lo + hi, true, false);
            t += lo + hi;
        }
        self.i2c_line(idx, t + lo / 4, false, !ack);
        self.i2c_line(idx, t + lo, true, true);
        self.i2c_line(idx, t + lo + hi, true, false);
        t += lo + hi;
        self.i2c[idx].bus_t = t;
    }

    /// 在总线时间线上调度 STOP：SCL 低时 SDA 拉低 → SCL 拉高 → SDA 上升。
    fn i2c_bus_stop(&mut self, idx: usize) {
        let (lo, hi) = self.i2c_scl_timing(idx);
        let mut t = self.cycles.max(self.i2c[idx].bus_t);
        self.i2c_line(idx, t + lo / 4, false, false);
        t += lo;
        self.i2c_line(idx, t, true, true);
        t += hi;
        self.i2c_line(idx, t, false, true);
        self.i2c[idx].bus_t = t;
    }

    /// 给某个 USART 装接收脚本（RX 侧按序吐出这些字节；会覆盖未读队列）。
    pub fn set_uart_rx(&mut self, port: u8, bytes: &[u8]) {
        let idx = (port as usize).saturating_sub(1).min(2);
        self.uart_rx[idx] = bytes.iter().copied().collect();
    }

    /// 往某个 USART 的接收队列**追加**字节（不覆盖尚未读取的 FIFO 内容；用于实时 stdin RX 流）。
    pub fn push_uart_rx(&mut self, port: u8, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        let idx = (port as usize).saturating_sub(1).min(2);
        self.uart_rx[idx].extend(bytes.iter().copied());
    }

    /// 取出可保存状态。
    pub fn snapshot(&self) -> PeripheralSnapshot {
        PeripheralSnapshot {
            regs: self.regs.iter().map(|(k, v)| (*k, *v)).collect(),
            writes: self.writes.clone(),
            transitions: self.transitions.clone(),
            systick_val: self.systick_val,
            systick_countflag: self.systick_countflag,
            pwm_duties: self.pwm_duties.clone(),
            analog_script: self.analog_script.clone(),
            analog_cursor: self.analog_cursor,
            adc_last_value: self.adc_last_value,
            adc_samples: self.adc_samples.clone(),
            adc_pending: self.adc_pending,
            vectactive: self.vectactive,
            nvic_enabled: self.nvic_enabled,
            nvic_pending: self.nvic_pending,
            injections: self.injections.clone(),
            idr_external: self.idr_external,
            idr_external_mask: self.idr_external_mask,
            cycles: self.cycles,
            cyccnt_anchor_cycles: self.cyccnt_anchor_cycles,
            cyccnt_anchor_value: self.cyccnt_anchor_value,
            uart_tx_line: self.uart_tx_line.clone(),
            uart_lines: self.uart_lines.clone(),
            uart_rx: std::array::from_fn(|i| self.uart_rx[i].iter().copied().collect()),
            i2c: self.i2c.clone(),
            spi: self.spi.clone(),
            spi_xfers: self.spi_xfers.clone(),
            i2c_xfers: self.i2c_xfers.clone(),
        }
    }

    /// 从状态恢复（整体覆盖）。
    pub fn restore(&mut self, s: &PeripheralSnapshot) {
        self.spi_xfers = s.spi_xfers.clone();
        self.i2c_xfers = s.i2c_xfers.clone();
        self.regs = s.regs.iter().copied().collect();
        self.writes = s.writes.clone();
        self.transitions = s.transitions.clone();
        self.systick_val = s.systick_val;
        self.systick_countflag = s.systick_countflag;
        self.pwm_duties = s.pwm_duties.clone();
        self.analog_script = s.analog_script.clone();
        self.analog_cursor = s.analog_cursor;
        self.adc_last_value = s.adc_last_value;
        self.adc_samples = s.adc_samples.clone();
        self.adc_pending = s.adc_pending;
        self.vectactive = s.vectactive;
        self.nvic_enabled = s.nvic_enabled;
        self.nvic_pending = s.nvic_pending;
        self.injections = s.injections.clone();
        self.idr_external = s.idr_external;
        self.idr_external_mask = s.idr_external_mask;
        self.cycles = s.cycles;
        self.cyccnt_anchor_cycles = s.cyccnt_anchor_cycles;
        self.cyccnt_anchor_value = s.cyccnt_anchor_value;
        self.uart_tx_line = s.uart_tx_line.clone();
        self.uart_lines = s.uart_lines.clone();
        self.uart_rx = std::array::from_fn(|i| s.uart_rx[i].iter().copied().collect());
        self.i2c = s.i2c.clone();
        self.spi = s.spi.clone();
    }

    /// 把运行循环的**累计周期数**喂进来（供 `DWT_CYCCNT` 读回）。
    ///
    /// 每步一次 u64 写入，代价可忽略；换来的是"固件自己的微秒时基"真的在走——
    /// zhul的 `zl_delay_us` / `us_now()` 直接读它，不建模就只能停机。
    pub fn set_cycles(&mut self, cycles: u64) {
        self.cycles = cycles;
    }

    /// 把当前指令地址喂进来（诊断用：外设访问报文能带上"哪条指令"）。
    pub fn set_pc(&mut self, pc: u32) {
        self.cpu_pc = pc & !1;
    }

    /// 把当前 LR 喂进来（诊断用：能看出调用者是谁）。
    pub fn set_lr(&mut self, lr: u32) {
        self.cpu_lr = lr & !1;
    }

    /// 最近一次外设访问发生的指令地址。
    pub fn cpu_pc(&self) -> u32 {
        self.cpu_pc
    }

    /// 读出四个 GPIO 端口的**当前配置**（CRL/CRH/ODR 解码）。
    ///
    /// 为什么需要它：引脚的输入/输出方向是**固件配置出来的**，不是网表猜的。
    /// 没有这一层，仿真就无法回答"这根脚现在到底是输出还是高阻"——
    /// 而这恰恰决定了电路里该用推挽等效还是 1 GΩ 泄漏等效。
    pub fn gpio_config(&self) -> GpioConfig {
        let mut cfg = GpioConfig {
            modes: [[GpioMode::FloatingInput; 16]; 4],
            odr: [0; 4],
        };
        for port in 0..4u8 {
            let base = gpio_base(port);
            let crl = self.get(base);
            let crh = self.get(base + 0x04);
            cfg.odr[port as usize] = self.get(base + 0x0C) as u16;
            for pin in 0..16u8 {
                let word = if pin < 8 { crl } else { crh };
                let shift = ((pin % 8) * 4) as u32;
                let nibble = ((word >> shift) & 0xF) as u8;
                cfg.modes[port as usize][pin as usize] =
                    GpioMode::decode(nibble, cfg.odr[port as usize] & (1 << pin) != 0);
            }
        }
        cfg
    }

    /// 由外部电路写回某个引脚的输入电平（`IDR` 的对应位以它为准）。
    ///
    /// 只影响**读回**，不影响 ODR——"固件写了什么"与"引脚实际是什么电平"
    /// 是两件事，混在一起就会让"输出/输入"互相污染。
    pub fn set_pin_input(&mut self, port: u8, pin: u8, high: bool) {
        let p = (port as usize).min(3);
        let bit = 1u16 << (pin & 0xF);
        self.idr_external_mask[p] |= bit;
        if high {
            self.idr_external[p] |= bit;
        } else {
            self.idr_external[p] &= !bit;
        }
    }

    /// 清除某个引脚的外部输入覆盖（回到 ODR 镜像）。
    pub fn clear_pin_input(&mut self, port: u8, pin: u8) {
        let p = (port as usize).min(3);
        let bit = 1u16 << (pin & 0xF);
        self.idr_external_mask[p] &= !bit;
    }

    /// 同步"当前异常号"，供 `ICSR.VECTACTIVE` 读回。
    pub fn set_vectactive(&mut self, n: u32) {
        self.vectactive = n;
    }

    /// 置某个 IRQ 为挂起（供注入与 `STIR` 使用）。
    pub fn pend_irq(&mut self, irq: u32) {
        if irq < 256 {
            self.nvic_pending[(irq / 32) as usize] |= 1 << (irq % 32);
        }
    }

    /// 取一个**已使能且挂起**的 IRQ，并清掉它的挂起位。取编号最小的那个。
    ///
    /// 不建模抢占优先级：同刻多个挂起时按 IRQ 编号从小到大取。
    /// 这条简化写在模块头的诚实边界里。
    pub fn take_pending_irq(&mut self) -> Option<u32> {
        for i in 0..8 {
            let ready = self.nvic_pending[i] & self.nvic_enabled[i];
            if ready != 0 {
                let bit = ready.trailing_zeros();
                let irq = (i as u32) * 32 + bit;
                self.nvic_pending[i] &= !(1 << bit);
                return Some(irq);
            }
        }
        None
    }

    /// 记录一次注入（每次注入都必须落到 trace，见 docs/19§5.1）。
    pub fn record_injection(&mut self, what: String) {
        self.injections.push(what);
    }

    pub fn injections(&self) -> &[String] {
        &self.injections
    }

    /// PWM 占空比写入序列。
    pub fn pwm_duties(&self) -> &[PwmDuty] {
        &self.pwm_duties
    }

    /// TICKINT 是否使能（决定到期时要不要真的产生异常）。
    pub fn systick_tickint(&self) -> bool {
        self.get(SYSTICK.0) & 0x2 != 0
    }

    /// 该地址是否落在**已建模**外设上（未建模时上层应保持 `peripheral_access`）。
    pub fn models(&self, addr: u32) -> bool {
        device_of(addr).is_some()
    }

    /// 读一个 32 位寄存器。`None` = 该地址没有模型。
    pub fn read(&mut self, addr: u32) -> Option<u32> {
        let reg = align4(addr);
        // **必须用 `device_of` 返回的基址**：GPIO 有 4 个端口，基址各不相同。
        // 这里曾经把它丢掉、改用 `device_base(dev)`（对 `Gpio` 恒返回 GPIOA），
        // 于是 GPIOB/C/D 的 `off` 全部偏掉，`BSRR`/`BRR`/`ODR` 的语义**从不命中**——
        // 表现为"固件在写 BSRR，却一个电平变化事件都没有"，
        // 而寄存器读写看起来又都对（因为绝对值被存对了）。
        let (dev, base) = device_of(reg)?;
        let off = reg - base;
        Some(self.read_reg(dev, base, off))
    }

    /// 写一个 32 位寄存器。`None` = 该地址没有模型。
    pub fn write(&mut self, addr: u32, value: u32) -> Option<()> {
        let reg = align4(addr);
        let (dev, base) = device_of(reg)?;
        let off = reg - base;
        self.write_reg(dev, base, off, value);
        self.writes.push((reg, value));
        Some(())
    }

    // ── 设备语义 ──

    fn get(&self, addr: u32) -> u32 {
        self.regs.get(&addr).copied().unwrap_or(0)
    }

    fn read_reg(&mut self, dev: Device, base: u32, off: u32) -> u32 {
        match dev {
            // RCC：就绪位跟随使能位（见模块头的诚实边界），SWS 跟随 SW。
            Device::Rcc => match off {
                0x00 => {
                    let cr = self.get(base);
                    let mut v = cr;
                    for (on, ready) in [(0u32, 1u32), (16, 17), (24, 25)] {
                        if cr & (1 << on) != 0 {
                            v |= 1 << ready;
                        } else {
                            v &= !(1 << ready);
                        }
                    }
                    v
                }
                0x04 => {
                    let cfgr = self.get(base + 0x04);
                    // SWS（位 3-2）镜像 SW（位 1-0），使"等时钟切换完成"的轮询立即成立
                    (cfgr & !0xC) | ((cfgr & 0x3) << 2)
                }
                _ => self.get(base + off),
            },
            // FLASH：SR 恒为"空闲且无错误"，使"等 BSY 清零"的轮询成立。
            Device::Flash => match off {
                0x10 => 0,
                _ => self.get(base + off),
            },
            // GPIO：**输入位有外部电路的电平时以外部为准**，其余位仍镜像 ODR；
            // BSRR/BRR 是只写寄存器，读回 0。
            Device::Gpio => match off {
                0x08 => {
                    let port = port_of_base(base) as usize;
                    let odr = self.get(base + 0x0C);
                    let mask = self.idr_external_mask[port.min(3)] as u32;
                    (odr & !mask) | (self.idr_external[port.min(3)] as u32 & mask)
                }
                0x10 | 0x14 => 0,
                _ => self.get(base + off),
            },
            // STM32F4 / H7 / G0 GPIO：IDR=0x10, ODR=0x14, BSRR=0x18(只写), BRR=0x28(只写)
            Device::GpioV2 => match off {
                0x10 => {
                    let port = port_of_base(base) as usize;
                    let odr = self.get(base + 0x14);
                    let mask = self.idr_external_mask[port.min(3)] as u32;
                    (odr & !mask) | (self.idr_external[port.min(3)] as u32 & mask)
                }
                0x18 | 0x28 => 0,
                _ => self.get(base + off),
            },
            // RP2040 SIO：GPIO_IN=0x04 反映外部输入与 GPIO_OUT(0x10)；SET/CLR/XOR 只写返回 0
            Device::Rp2040Sio => match off {
                0x04 => {
                    let out = self.get(base + 0x10);
                    let mask0 = self.idr_external_mask[0] as u32;
                    let mask1 = (self.idr_external_mask[1] as u32) << 16;
                    let ext0 = self.idr_external[0] as u32;
                    let ext1 = (self.idr_external[1] as u32) << 16;
                    let mask = mask0 | mask1;
                    (out & !mask) | ((ext0 | ext1) & mask)
                }
                0x14 | 0x18 | 0x1C | 0x24 | 0x28 | 0x2C => 0,
                _ => self.get(base + off),
            },
            // nRF52840 P0：IN=0x10 反映外部输入与 OUT(0x04)
            Device::NrfGpio => match off {
                0x10 => {
                    let out = self.get(base + 0x04);
                    let mask0 = self.idr_external_mask[0] as u32;
                    let mask1 = (self.idr_external_mask[1] as u32) << 16;
                    let ext0 = self.idr_external[0] as u32;
                    let ext1 = (self.idr_external[1] as u32) << 16;
                    let mask = mask0 | mask1;
                    (out & !mask) | ((ext0 | ext1) & mask)
                }
                0x08 | 0x0C | 0x18 | 0x1C => 0,
                _ => self.get(base + off),
            },
            // SysTick：VAL 是当前计数值；CTRL 的 COUNTFLAG 反映真实到期，且**读后清零**。
            // ADC1：`SR.EOC` 恒置位（转换总是"已完成"）、`CR2.CAL` 自清（校准瞬时完成）、
            // `DR` 返回**脚本注入**的模拟量。这三条都是刻意的简化（见模块头的诚实边界），
            // 目的是让"启动转换 → 等 EOC → 读 DR"的轮询成立，从而能观察固件**拿到读数后的行为**。
            Device::Adc => match off {
                // SR：只有**真正完成过一次转换**才置 EOC（bit1）。
                // 恒返回 EOC 会让"等转换完成"的代码看起来正常，但也就没法区分
                // "又转换了一次"和"在读同一份旧数据"。
                0x00 => {
                    if self.adc_pending {
                        0x02
                    } else {
                        0x00
                    }
                }
                // CR2：CAL(位 2) 与 RSTCAL(位 3) 都是"校准完成后由硬件自清"。
                // 固件会 `lsls r1,r1,#28` 把 RSTCAL 移到符号位再 `bpl` 轮询；
                // 只清 CAL 会让它在这里死循环（本轮真实踩过）。
                0x08 => self.get(base + 0x08) & !(0x4 | 0x8),
                0x4C => {
                    let ch = (self.get(base + 0x34) & 0x1F) as u8;
                    // 读 DR **一次**消费一次转换（真机上 EOC 由读 DR 清除）。
                    // 没转换就再读一次 → 返回上次的值，**不**产生新采样：
                    // 这样"每次转换一条事件"既不丢，也不会被重复读放大。
                    if !self.adc_pending {
                        return self.adc_last_value as u32;
                    }
                    self.adc_pending = false;
                    let value = self.next_analog();
                    self.adc_last_value = value;
                    self.adc_samples.push(AdcSample { channel: ch, value });
                    value as u32
                }
                _ => self.get(base + off),
            },
            // SCB：只建模 `ICSR` 的 `VECTACTIVE`（位 0-8）。
            // 它必须反映**当前正在执行的异常号**——zhul生成的通用中断入口
            // 就是读 `(*(volatile u32*)0xE000ED04) & 0x1FF` 来识别是哪个 IRQ。
            Device::Scb => match off {
                0x04 => self.vectactive & 0x1FF,
                _ => self.get(base + off),
            },
            // DWT：`CYCCNT` 由周期计数实时算出来，其余是普通寄存器。
            Device::Dwt => match off {
                0x004 => self.cyccnt_now(),
                _ => self.get(base + off),
            },
            // USART：**线路级**建模。SR 的 TXE/TC 恒为 1（我们"瞬时发送"），
            // RXNE 跟随接收队列；读 DR 取一个字节（队列空则 0）。
            Device::Usart => {
                let idx = usart_index(base).unwrap_or(0);
                match off {
                    // SR：TXE(7) | TC(6) 常置；RXNE(5) 看队列
                    0x00 => {
                        let mut v = (1 << 7) | (1 << 6);
                        if !self.uart_rx[idx].is_empty() {
                            v |= 1 << 5;
                        }
                        if std::env::var("YZ_USART_TRACE").is_ok() {
                            eprintln!(
                                "[usart] SR read -> 0x{v:X} q={} at 0x{:08X}",
                                self.uart_rx[idx].len(),
                                self.cpu_pc
                            );
                        }
                        v
                    }
                    // DR：读走一个已收字节；没有就返回 0（RXNE 已为 0）
                    0x04 => {
                        let v = self.uart_rx[idx].pop_front().map(|b| b as u32).unwrap_or(0);
                        if std::env::var("YZ_USART_TRACE").is_ok() {
                            eprintln!(
                                "[usart] DR<-{v:02X} q={} at 0x{:08X} lr=0x{:08X}",
                                self.uart_rx[idx].len(),
                                self.cpu_pc,
                                self.cpu_lr
                            );
                        }
                        v
                    }
                    _ => self.get(base + off),
                }
            }
            // I2C：SR1/SR2 反映合成从机的应答；DR 读返回从机字节。
            Device::I2c => {
                let idx = I2C.iter().position(|(b, _)| *b == base).unwrap_or(0);
                let now = self.cycles;
                let st = &self.i2c[idx];
                // 总线上当前动作（起始/字节/停止）是否已经按 SCL 时序真正移完
                let idle = now >= st.bus_t;
                match off {
                    // SR1：SB(0) ADDR(1) BTF(2) RXNE(6) TXE(7) AF(10)
                    0x14 => {
                        let mut v = 0u32;
                        if st.sb && idle {
                            v |= 1 << 0;
                        }
                        if st.addr_done && idle {
                            v |= 1 << 1;
                        }
                        // 已寻址：移位寄存器把上一字节发完后 TXE / BTF 才置位
                        if st.addressed && !st.reading && idle {
                            v |= (1 << 7) | (1 << 2);
                        }
                        // 读方向：队列还有字节 → RXNE
                        if st.addressed && st.reading && !st.rd.is_empty() && idle {
                            v |= 1 << 6;
                        }
                        if st.nack && idle {
                            v |= 1 << 10;
                        }
                        v
                    }
                    // SR2：MSL(0) BUSY(1)；**读 SR1 再读 SR2 会清 ADDR**
                    0x18 => {
                        let mut v = 0u32;
                        if st.addressed {
                            v |= 1 << 0; // MSL
                        }
                        // STOP 之后直到停止条件真正在线上完成，BUSY 才落 0
                        if st.busy || !idle {
                            v |= 1 << 1;
                        }
                        if !idle {
                            return v;
                        }
                        // 读 SR2 时清 ADDR（前提是刚读过 SR1；驱动正是这个顺序）
                        self.i2c[idx].addr_done = false;
                        v
                    }
                    // DR：读走一个从机字节
                    0x10 => {
                        let b = self.i2c[idx].rd.first().copied().unwrap_or(0);
                        if !self.i2c[idx].rd.is_empty() {
                            self.i2c[idx].rd.remove(0);
                            // 主机读：从机驱动 8 位数据，主机按 CR1.ACK 应答
                            let master_ack = self.get(base) & (1 << 10) != 0;
                            self.i2c_bus_byte(idx, b, master_ack);
                        }
                        // 主机读方向：每读走一个字节也是一次事务动作
                        let (addr, port) = (self.i2c[idx].addr, idx as u8 + 1);
                        self.i2c_xfers.push(I2cXfer {
                            port,
                            addr,
                            reading: true,
                            byte: b,
                            ack: !self.i2c[idx].nack,
                        });
                        b as u32
                    }
                    _ => self.get(base + off),
                }
            }
            // SPI：SR 的 TXE 恒 1、RXNE 看有没有收到的字节。
            Device::Spi => {
                let idx = SPI.iter().position(|(b, _)| *b == base).unwrap_or(0);
                match off {
                    // SR：RXNE(0) | TXE(1)
                    0x08 => {
                        let mut v = 1 << 1;
                        if !self.spi[idx].rx.is_empty() {
                            v |= 1 << 0;
                        }
                        v
                    }
                    // DR：读走一个已收字节
                    0x0C => {
                        let b = self.spi[idx].rx.first().copied().unwrap_or(0);
                        if !self.spi[idx].rx.is_empty() {
                            self.spi[idx].rx.remove(0);
                        }
                        b as u32
                    }
                    _ => self.get(base + off),
                }
            }
            // DEMCR 是普通读写寄存器：读回写过什么（复位 0）。
            // 不把它当成"未建模"——固件读它是合法行为，返回 0 也是真实芯片的复位值。
            Device::Demcr => self.get(base + off),
            // NVIC：**按窗口基址分派**（`off` 是窗口内的偏移）。
            // 不能只看 `off`：`IPR0` 正好落在 `0xE000E400`，它的 `off` 也是 0，
            // 会与 `ISER0`（`0xE000E100` + off 0）和 `STIR`（`0xE000EF00` + off 0）相撞。
            Device::Nvic => {
                if base == NVIC_STIR.0 {
                    return 0;
                }
                match base {
                    0xE000_E100 => self.nvic_enabled[(off / 4) as usize],
                    0xE000_E200 => self.nvic_pending[(off / 4) as usize],
                    0xE000_E180 | 0xE000_E280 => 0, // ICER/ICPR 只写
                    0xE000_E300 => 0,               // IABR：没有嵌套/活动状态
                    _ => self.get(base + off),
                }
            }
            // 定时器：寄存器读写；`CNT` 恒为 0、`EGR` 只写
            // （计数器不跑——见模块头的诚实边界）。
            Device::Tim => match off {
                0x24 => 0,
                0x14 => 0,
                _ => self.get(base + off),
            },
            Device::SysTick => match off {
                0x00 => {
                    let v = self.get(base) | ((self.systick_countflag as u32) << 16);
                    self.systick_countflag = false; // 读 CTRL 清 COUNTFLAG（芯片语义）
                    v
                }
                0x08 => self.systick_val,
                _ => self.get(base + off),
            },
        }
    }

    /// `DWT_CYCCNT` 的当前值。
    ///
    /// 真硬件：`DEMCR.TRCENA` 与 `DWT_CTRL.CYCCNTENA` 都打开才计数。
    /// 仿真把"计数"表达成"基准值 + 自基准以来的周期数"，于是：
    /// - 没使能 → **恒为写入值**（复位 0）。zhul的 `zl_delay_init` 正是靠
    ///   "读两次必须不同"来发现这种情况并点名停机——所以这里绝不能假装在走；
    /// - 使能 → 每个内核周期 +1，与真机同一条时间轴（72 MHz 下 59.6 秒回绕）。
    fn cyccnt_now(&self) -> u32 {
        let demcr = self.get(DEMCR.0);
        let ctrl = self.get(DWT.0);
        let enabled = (demcr >> 24) & 1 == 1 && ctrl & 1 == 1;
        if !enabled {
            return self.cyccnt_anchor_value;
        }
        let delta = self.cycles.saturating_sub(self.cyccnt_anchor_cycles);
        self.cyccnt_anchor_value.wrapping_add(delta as u32)
    }

    fn write_reg(&mut self, dev: Device, base: u32, off: u32, value: u32) {
        // 写 `CYCCNT`：从写入值重新开始数（ARMv7-M：写 0 清零）。
        // 放在 match 之前是为了**不碰**通用寄存器路径——它是"会改变计数基准"的写，
        // 与"存下来就行"的普通寄存器语义不同。
        // 写 `CR2.SWSTART` = 软件触发一次规则转换。
        // 我们的模型里转换"立刻完成"（不模拟 ADC 时钟），于是直接置 EOC；
        // `SWSTART` 自清（真机行为），这样下一次再写才是一次新的转换。
        if dev == Device::Adc && off == 0x08 && value & (1 << 22) != 0 {
            self.regs.insert(base + off, value & !(1 << 22));
            self.adc_pending = true;
            return;
        }
        // 使能 `CYCCNTENA` 的那一刻，计数基准对齐到当前周期数：
        // 真机上 CYCCNT 只累加"使能之后"的周期，不是从复位开始补算。
        if dev == Device::Dwt && off == 0x000 {
            let was_on = self.get(base) & 1 == 1;
            let now_on = value & 1 == 1;
            if !was_on && now_on {
                self.cyccnt_anchor_cycles = self.cycles;
            }
        }
        if dev == Device::Dwt && off == 0x004 {
            self.regs.insert(base + off, value);
            self.cyccnt_anchor_value = value;
            self.cyccnt_anchor_cycles = self.cycles;
            return;
        }
        match dev {
            // I2C：START/STOP/DR/地址阶段的合成从机语义。
            Device::I2c => {
                let idx = I2C.iter().position(|(b, _)| *b == base).unwrap_or(0);
                match off {
                    // CR1：START(8) / STOP(9) / ACK(10) / PE(0)
                    0x00 => {
                        let start = value & (1 << 8) != 0;
                        let stop = value & (1 << 9) != 0;
                        if start {
                            self.i2c_bus_start(idx);
                            // 起始完成：SB=1、总线忙、清上一轮
                            self.i2c[idx].sb = true;
                            self.i2c[idx].busy = true;
                            self.i2c[idx].addr_done = false;
                            self.i2c[idx].addressed = false;
                            self.i2c[idx].nack = false;
                            self.i2c[idx].reading = false;
                            self.i2c[idx].wr.clear();
                            self.i2c[idx].rd.clear(); // 本次事务的待发字节；**脚本不动**
                        }
                        if stop {
                            self.i2c_bus_stop(idx);
                            self.i2c[idx].busy = false;
                            self.i2c[idx].addressed = false;
                            self.i2c[idx].sb = false;
                            self.i2c[idx].addr_done = false;
                            self.i2c[idx].nack = false;
                        }
                        // RM0008：CR1.START(8) 与 CR1.STOP(9) 为硬件自清位，不能留在寄存器里污染下次 `CR1 |= START`
                        self.regs.insert(base + off, value & !((1 << 8) | (1 << 9)));
                    }
                    // DR
                    0x10 => {
                        let byte = (value & 0xFF) as u8;
                        let st = &mut self.i2c[idx];
                        // 起始之后的第一个字节是地址
                        if !st.addressed && st.sb {
                            st.sb = false;
                            st.addr = byte >> 1;
                            st.reading = byte & 1 != 0;
                            if st.reading {
                                // 读方向：每次寻址都从脚本重新装填"本次要发的字节"
                                st.rd = st.script.clone();
                            }
                            // 地址必须与合成从机一致；不一致 → NACK（真机就是这样）
                            let addr_ok = st.slave_addr == Some(st.addr);
                            let has_slave = addr_ok && (!st.reading || !st.rd.is_empty());
                            if has_slave {
                                st.addr_done = true;
                                st.addressed = true;
                            } else {
                                st.nack = true;
                            }
                            let ack = has_slave;
                            let (addr, reading) = (st.addr, st.reading);
                            self.i2c_bus_byte(idx, byte, ack);
                            self.i2c_xfers.push(I2cXfer {
                                port: idx as u8 + 1,
                                addr,
                                reading,
                                byte,
                                ack,
                            });
                        } else {
                            st.wr.push(byte);
                            let (addr, reading, ack) = (st.addr, st.reading, !st.nack);
                            self.i2c_bus_byte(idx, byte, ack);
                            self.i2c_xfers.push(I2cXfer {
                                port: idx as u8 + 1,
                                addr,
                                reading,
                                byte,
                                ack,
                            });
                        }
                    }
                    // SR1：写 0 清 BERR/ARLO/AF/OVR（我们只建模 AF）
                    0x14 => {
                        if value & (1 << 10) == 0 {
                            self.i2c[idx].nack = false;
                        }
                        self.regs.insert(base + off, value);
                    }
                    _ => {
                        self.regs.insert(base + off, value);
                    }
                }
            }
            // SPI：写 DR = 交换一个字节，从机应答从脚本取。
            Device::Spi => {
                let idx = SPI.iter().position(|(b, _)| *b == base).unwrap_or(0);
                if off == 0x0C {
                    let byte = (value & 0xFF) as u8;
                    self.spi[idx].wr.push(byte);
                    // 合成从机：队列里还有就回一个，没有就回 0xFF（真总线浮空常见值）
                    let got = if self.spi[idx].rd.is_empty() {
                        0xFF
                    } else {
                        self.spi[idx].rd.remove(0)
                    };
                    self.spi[idx].rx.push(got);
                    // 字节级事务记录：器件的应答就是"固件到底读到了什么"的唯一事实。
                    self.spi_xfers.push(SpiXfer {
                        port: idx as u8 + 1,
                        mosi: byte,
                        miso: got,
                    });
                } else {
                    self.regs.insert(base + off, value);
                }
            }
            // USART：写 DR = 发一个字节。按行攒，换行才落事件（见 `UartLine`）。
            Device::Usart => {
                let idx = usart_index(base).unwrap_or(0);
                if off == 0x04 {
                    let byte = (value & 0xFF) as u8;
                    self.uart_push_tx(idx, byte);
                } else {
                    self.regs.insert(base + off, value);
                }
            }
            Device::Gpio => match off {
                // BSRR：低 16 位置位（`BSx`），高 16 位清零（`BRx`）。
                //
                // **同一位同时被置位与清零时 `BSx` 优先**（RM0008 的 `GPIOx_BSRR` 明文规定：
                // "If both BSx and BRx are set, BSx has priority"）。
                //
                // 这里原先写成 `(odr | set) & !clear`（清零优先），于是一条
                // `BSRR = 0x2000_2000`（置位并清零 PC13）被算成"没有变化"——
                // 而真机上是**置位**。症状是 GPIO 电平事件凭空消失：
                // 固件明明在写 BSRR，trace 里却一个电平变化都没有。
                //
                // 真实用例：zhul `blink` 的 LED 在 PC13（低电平点亮），
                // 100ms 任务切换亮度时写出的正是这种"两位同时"的值。
                0x10 => {
                    let odr = self.get(base + 0x0C);
                    let set = value & 0xFFFF;
                    let clear = (value >> 16) & 0xFFFF;
                    let new = (odr & !clear) | set;
                    self.regs.insert(base + 0x0C, new);
                    self.record_odr_change(base, odr, new);
                }
                // BRR：写 1 清零
                0x14 => {
                    let odr = self.get(base + 0x0C);
                    let new = odr & !(value & 0xFFFF);
                    self.regs.insert(base + 0x0C, new);
                    self.record_odr_change(base, odr, new);
                }
                // ODR：直接赋值
                0x0C => {
                    let odr = self.get(base + 0x0C);
                    let new = value & 0xFFFF;
                    self.regs.insert(base + 0x0C, new);
                    self.record_odr_change(base, odr, new);
                }
                // CRL / CRH：引脚在输入↔输出之间切换时记录一次模式变化（输出时带上当前 ODR 电平），
                // 否则"配置成输出、ODR 保持复位值 0"的引脚在 trace 里永远看不到——电路侧会把它当成高阻。
                0x00 | 0x04 => {
                    let old = self.get(base + off);
                    self.regs.insert(base + off, value);
                    let odr = self.get(base + 0x0C);
                    let port = port_of_base(base);
                    for k in 0..8u32 {
                        let pin = if off == 0x00 { k } else { k + 8 } as u8;
                        let o = (old >> (k * 4)) & 0xF;
                        let n = (value >> (k * 4)) & 0xF;
                        let was_out = o & 0x3 != 0;
                        let is_out = n & 0x3 != 0;
                        let od_changed = is_out && was_out && ((o >> 2) & 1) != ((n >> 2) & 1);
                        if was_out != is_out || od_changed {
                            self.pin_modes.push(PinModeChange {
                                port,
                                pin,
                                output: is_out,
                                open_drain: is_out && (n >> 2) & 1 == 1,
                                high: odr & (1 << pin) != 0,
                            });
                        }
                    }
                }
                _ => {
                    self.regs.insert(base + off, value);
                }
            },
            // STM32F4 / H7 / G0 GPIO：MODER=0x00, ODR=0x14, BSRR=0x18, BRR=0x28
            Device::GpioV2 => match off {
                0x18 => {
                    let odr = self.get(base + 0x14);
                    let set = value & 0xFFFF;
                    let clear = (value >> 16) & 0xFFFF;
                    let new = (odr & !clear) | set;
                    self.regs.insert(base + 0x14, new);
                    self.record_odr_change(base, odr, new);
                }
                0x28 => {
                    let odr = self.get(base + 0x14);
                    let new = odr & !(value & 0xFFFF);
                    self.regs.insert(base + 0x14, new);
                    self.record_odr_change(base, odr, new);
                }
                0x14 => {
                    let odr = self.get(base + 0x14);
                    let new = value & 0xFFFF;
                    self.regs.insert(base + 0x14, new);
                    self.record_odr_change(base, odr, new);
                }
                0x00 => {
                    let old = self.get(base);
                    self.regs.insert(base, value);
                    let odr = self.get(base + 0x14);
                    let port = port_of_base(base);
                    for pin in 0..16u8 {
                        let o = (old >> (pin * 2)) & 0x3;
                        let n = (value >> (pin * 2)) & 0x3;
                        let was_out = o == 1 || o == 2;
                        let is_out = n == 1 || n == 2;
                        if was_out != is_out {
                            self.pin_modes.push(PinModeChange {
                                port,
                                pin,
                                output: is_out,
                                open_drain: false,
                                high: (odr >> pin) & 1 == 1,
                            });
                        }
                    }
                }
                _ => {
                    self.regs.insert(base + off, value);
                }
            },
            // RP2040 SIO GPIO：OUT(0x10) / SET(0x14) / CLR(0x18) / XOR(0x1C), OE(0x20..0x2C)
            Device::Rp2040Sio => match off {
                0x10 | 0x14 | 0x18 | 0x1C => {
                    let old = self.get(base + 0x10);
                    let new = match off {
                        0x10 => value,
                        0x14 => old | value,
                        0x18 => old & !value,
                        _ => old ^ value,
                    };
                    self.regs.insert(base + 0x10, new);
                    self.record_odr_change(GPIOA.0, old & 0xFFFF, new & 0xFFFF);
                    self.record_odr_change(GPIOB.0, (old >> 16) & 0xFFFF, (new >> 16) & 0xFFFF);
                }
                0x20 | 0x24 | 0x28 | 0x2C => {
                    let old = self.get(base + 0x20);
                    let new = match off {
                        0x20 => value,
                        0x24 => old | value,
                        0x28 => old & !value,
                        _ => old ^ value,
                    };
                    self.regs.insert(base + 0x20, new);
                }
                _ => {
                    self.regs.insert(base + off, value);
                }
            },
            // nRF52840 P0 GPIO：OUT(0x04) / OUTSET(0x08) / OUTCLR(0x0C), DIR(0x14..0x1C)
            Device::NrfGpio => match off {
                0x04 | 0x08 | 0x0C => {
                    let old = self.get(base + 0x04);
                    let new = match off {
                        0x04 => value,
                        0x08 => old | value,
                        _ => old & !value,
                    };
                    self.regs.insert(base + 0x04, new);
                    self.record_odr_change(GPIOA.0, old & 0xFFFF, new & 0xFFFF);
                    self.record_odr_change(GPIOB.0, (old >> 16) & 0xFFFF, (new >> 16) & 0xFFFF);
                }
                0x14 | 0x18 | 0x1C => {
                    let old = self.get(base + 0x14);
                    let new = match off {
                        0x14 => value,
                        0x18 => old | value,
                        _ => old & !value,
                    };
                    self.regs.insert(base + 0x14, new);
                }
                _ => {
                    self.regs.insert(base + off, value);
                }
            },
            // SysTick：写 VAL 清零；写 LOAD 只改重装值（不动当前值）；写 CTRL 清 COUNTFLAG。
            // `CCRx` 的写入被记成 PWM 占空比事件，便于测试断言。
            // NVIC：`ISER`/`ISPR` 写 1 置位、`ICER`/`ICPR` 写 1 清零；
            // `IPR` 按字节可写（优先级只存不用——不建模抢占优先级）。
            Device::Nvic => {
                if base == NVIC_STIR.0 {
                    // STIR：写中断号 → 置挂起
                    if value < 256 {
                        self.pend_irq(value);
                    }
                } else {
                    match base {
                        0xE000_E100 => self.nvic_enabled[(off / 4) as usize] |= value,
                        0xE000_E180 => self.nvic_enabled[(off / 4) as usize] &= !value,
                        0xE000_E200 => self.nvic_pending[(off / 4) as usize] |= value,
                        0xE000_E280 => self.nvic_pending[(off / 4) as usize] &= !value,
                        _ => {
                            // IPR 与其余只读/保留位：存起来即可
                            self.regs.insert(base + off, value);
                        }
                    }
                }
            }
            Device::Tim => match off {
                0x14 => {
                    if value & 0x1 != 0 {
                        let sr = self.get(base + 0x10) | 0x1; // UIF
                        self.regs.insert(base + 0x10, sr);
                    }
                }
                0x34 | 0x38 | 0x3C | 0x40 => {
                    self.regs.insert(base + off, value);
                    let channel = ((off - 0x34) / 4 + 1) as u8;
                    let period = self.get(base + 0x2C);
                    let d = PwmDuty {
                        timer: timer_name(base),
                        channel,
                        compare: value,
                        period,
                    };
                    // **不去重**：每次写 CCR 都是一次真事件。
                    // 按值去重会把"任务又跑了一轮、占空比没变"这一事实吞掉，
                    // 于是"任务是否在周期执行"就没法从 trace 里看出来。
                    self.pwm_duties.push(d);
                }
                _ => {
                    self.regs.insert(base + off, value);
                }
            },
            Device::SysTick => match off {
                0x00 => {
                    self.systick_countflag = false;
                    self.regs.insert(base, value);
                }
                0x04 => {
                    self.regs.insert(base + 0x04, value & 0x00FF_FFFF);
                }
                0x08 => {
                    self.systick_val = 0;
                }
                _ => {
                    self.regs.insert(base + off, value);
                }
            },
            _ => {
                self.regs.insert(base + off, value);
            }
        }
    }

    /// 把 ODR 的变化翻译成逐引脚的电平变化序列。
    fn record_odr_change(&mut self, base: u32, old: u32, new: u32) {
        let port = port_of_base(base);
        let changed = (old ^ new) & 0xFFFF;
        if changed == 0 {
            return;
        }
        for pin in 0..16u8 {
            if changed & (1 << pin) != 0 {
                self.transitions.push(GpioTransition {
                    port,
                    pin,
                    high: new & (1 << pin) != 0,
                });
            }
        }
    }
}

/// 已建模的设备种类。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Device {
    Adc,
    Rcc,
    Flash,
    Gpio,
    GpioV2,
    Rp2040Sio,
    NrfGpio,
    SysTick,
    Tim,
    Scb,
    Demcr,
    Dwt,
    Nvic,
    Usart,
    I2c,
    Spi,
}

/// 设备基址（GPIO 按端口分别给基址）。
/// USART 基址 → 0/1/2 索引。
fn usart_index(base: u32) -> Option<usize> {
    USART.iter().position(|(b, _)| *b == base)
}

/// USART 端口名。
fn usart_name(base: u32) -> &'static str {
    match usart_index(base) {
        Some(0) => "USART1",
        Some(1) => "USART2",
        Some(2) => "USART3",
        _ => "USART?",
    }
}

fn gpio_base(port: Port) -> u32 {
    match port {
        0 => GPIOA.0,
        1 => GPIOB.0,
        2 => GPIOC.0,
        _ => GPIOD.0,
    }
}

/// 定时器实例名（供事件与报告区分）。
fn timer_name(base: u32) -> &'static str {
    match base {
        0x4000_0000 => "TIM2",
        0x4000_0400 => "TIM3",
        0x4000_0800 => "TIM4",
        _ => "TIM?",
    }
}

fn port_of_base(base: u32) -> Port {
    match base {
        b if b == GPIOA.0 => 0,
        b if b == GPIOB.0 => 1,
        b if b == GPIOC.0 => 2,
        b if b == GPIOD.0 => 3,
        b if b >= GPIO_F4.0 && b <= GPIO_F4.1 => ((b - GPIO_F4.0) / 0x400) as Port,
        b if b >= GPIO_H7.0 && b <= GPIO_H7.1 => ((b - GPIO_H7.0) / 0x400) as Port,
        0x5000_0000 => 0,
        0x5000_0400 => 1,
        0x5000_0C00 => 3,
        _ => 0,
    }
}

/// 地址落在哪个设备上；返回 (设备, 设备基址)。
fn device_of(addr: u32) -> Option<(Device, u32)> {
    let in_range = |r: (u32, u32)| addr >= r.0 && addr <= r.1;
    if in_range(RCC) {
        return Some((Device::Rcc, RCC.0));
    }
    if in_range(RCC_F4) {
        return Some((Device::Rcc, RCC_F4.0));
    }
    if in_range(RCC_H7) {
        return Some((Device::Rcc, RCC_H7.0));
    }
    if in_range(FLASH) {
        return Some((Device::Flash, FLASH.0));
    }
    for (base, _) in [(GPIOA.0, 0), (GPIOB.0, 1), (GPIOC.0, 2), (GPIOD.0, 3)] {
        if addr >= base && addr <= base + 0x3FF {
            return Some((Device::Gpio, base));
        }
    }
    if in_range(GPIO_F4) {
        let base = GPIO_F4.0 + ((addr - GPIO_F4.0) / 0x400) * 0x400;
        return Some((Device::GpioV2, base));
    }
    if in_range(GPIO_H7) {
        let base = GPIO_H7.0 + ((addr - GPIO_H7.0) / 0x400) * 0x400;
        return Some((Device::GpioV2, base));
    }
    for base in GPIO_G0_BASES {
        if addr >= base && addr <= base + 0x3F {
            return Some((Device::GpioV2, base));
        }
    }
    if in_range(NRF52_P0) {
        return Some((Device::NrfGpio, NRF52_P0.0));
    }
    if in_range(RP2040_SIO) {
        return Some((Device::Rp2040Sio, RP2040_SIO.0));
    }
    if in_range(SYSTICK) {
        return Some((Device::SysTick, SYSTICK.0));
    }
    // 定时器：按 0x400 步进切出每个实例的基址（TIM2/3/4）。
    if in_range(SCB) {
        return Some((Device::Scb, SCB.0));
    }
    if in_range(DEMCR) {
        return Some((Device::Demcr, DEMCR.0));
    }
    if in_range(DWT) {
        return Some((Device::Dwt, DWT.0));
    }
    for (b, e) in USART {
        if addr >= b && addr <= e {
            return Some((Device::Usart, b));
        }
    }
    for (b, e) in I2C {
        if addr >= b && addr <= e {
            return Some((Device::I2c, b));
        }
    }
    for (b, e) in SPI {
        if addr >= b && addr <= e {
            return Some((Device::Spi, b));
        }
    }
    if in_range(NVIC) {
        let base = NVIC.0 + ((addr - NVIC.0) / 0x80) * 0x80;
        return Some((Device::Nvic, base));
    }
    if in_range(NVIC_STIR) {
        return Some((Device::Nvic, NVIC_STIR.0));
    }
    if in_range(TIM_COMMON) {
        let base = TIM_COMMON.0 + ((addr - TIM_COMMON.0) / 0x400) * 0x400;
        return Some((Device::Tim, base));
    }
    if in_range(ADC1) {
        return Some((Device::Adc, ADC1.0));
    }
    None
}

/// 寄存器都是 4 字节对齐的；字节/半字访问落到同一个寄存器上。
fn align4(addr: u32) -> u32 {
    addr & !0x3
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p() -> PeripheralSet {
        PeripheralSet::stm32f103c8t6()
    }

    /// **回归**：GPIO **B/C/D 端口必须有语义**，不能只对 GPIOA 生效。
    ///
    /// 这里曾经把 `device_of` 返回的端口基址丢掉、改用"对 Gpio 恒返回 GPIOA"的
    /// `device_base(dev)`，于是 B/C/D 的寄存器偏移全错：`BSRR`/`BRR`/`ODR`
    /// 一个都命中不了。症状极具迷惑性——**寄存器读写看起来都对**
    /// （因为绝对值被存对了），只有"电平变化事件"凭空消失。
    ///
    /// zhul `blink` 的 LED 正在 **PC13**，所以这条 bug 让整条 GPIO 事件通路看起来是坏的。
    #[test]
    fn gpio_ports_bcd_have_bsrr_semantics_too() {
        for (port, base) in [(1u8, 0x4001_0C00u32), (2, 0x4001_1000), (3, 0x4001_1400)] {
            let mut s = p();
            let bsrr = base + 0x10;
            let odr = base + 0x0C;
            s.write(bsrr, 1 << 5); // 置位
            assert_eq!(
                s.gpio_odr(port) & 0x20,
                0x20,
                "端口 {port} 的 BSRR 置位必须生效"
            );
            assert!(
                s.transitions()
                    .iter()
                    .any(|t| t.port == port && t.pin == 5 && t.high),
                "端口 {port} 的置位必须记成一次电平变化"
            );
            s.write(bsrr, 1 << 21); // 清零
            assert_eq!(
                s.gpio_odr(port) & 0x20,
                0,
                "端口 {port} 的 BSRR 清零必须生效"
            );
            assert_eq!(
                s.read(odr).unwrap() & 0x20,
                0,
                "端口 {port} 的 ODR 读回必须一致"
            );
        }
    }

    /// **回归（芯片语义）**：`BSRR` 同一位同时置位与清零时，**置位优先**（RM0008）。
    ///
    /// 这条不是"两种实现都说得通"的取舍：写反会让**真实的电平变化凭空消失**——
    /// 固件在写 BSRR，trace 里却一个 gpio 事件都没有。
    #[test]
    fn bsrr_set_has_priority_over_clear() {
        let mut s = p();
        let bsrr = 0x4001_0810u32;
        let odr = 0x4001_080Cu32;
        // 先清 PA5（复位后 ODR = 0，无变化）
        s.write(bsrr, 1 << 21);
        assert_eq!(s.read(odr).unwrap() & 0x20, 0, "清零后 PA5 仍是 0");
        // 同时置位并清零 PA5 → 置位优先 → PA5 = 1，且必须记到一次电平变化
        let before = s.transitions().len();
        s.write(bsrr, (1 << 5) | (1 << 21));
        assert_eq!(
            s.read(odr).unwrap() & 0x20,
            0x20,
            "BSx 与 BRx 同时置位时 BSx 优先（RM0008）"
        );
        assert_eq!(
            s.transitions().len(),
            before + 1,
            "置位必须产生一次电平变化事件"
        );
        assert!(s.transitions().last().unwrap().high);
    }

    #[test]
    fn unmodeled_address_is_left_to_the_caller() {
        let mut s = p();
        // 未建模的外设地址必须返回 None，让上层保持 peripheral_access 的诚实报告。
        // 样本用 **USB_FS（0x40005C00）**：不在本项目已建模清单里，也不在近期计划内。
        // 这条断言是"未建模必须显式失败"的守卫——真给它建模了，这里就该改成下一个缺口。
        assert!(!s.models(0x4000_5C00), "0x40005C00 是 USB_FS，尚未建模");
        assert!(s.read(0x4000_5C00).is_none());
        assert!(s.write(0x4000_5C00, 1).is_none());
        // 已建模的必须接住
        assert!(s.read(FLASH.0).is_some());
    }

    #[test]
    fn flash_acr_reads_reset_value_so_clock_init_can_proceed() {
        let mut s = p();
        // zhul时钟初始化第一步就是读 FLASH_ACR 判断等待周期
        assert_eq!(s.read(FLASH.0), Some(0x30));
        s.write(FLASH.0, 0x32); // LATENCY=2
        assert_eq!(s.read(FLASH.0), Some(0x32));
        // FLASH_SR 恒为空闲（等 BSY 清零的轮询必须能通过）
        assert_eq!(s.read(FLASH.0 + 0x10), Some(0));
    }

    #[test]
    fn rcc_ready_bits_follow_enable_bits() {
        let mut s = p();
        // 复位后 HSI 已就绪
        let cr = s.read(RCC.0).unwrap();
        assert_eq!(cr & 0x1, 1, "HSION 默认开");
        assert_eq!((cr >> 1) & 1, 1, "HSIRDY 应就绪");
        // 使能 HSE/PLL → 就绪位立即跟随（诚实边界：不建模起振/锁定延时）
        s.write(RCC.0, cr | (1 << 16) | (1 << 24));
        let cr = s.read(RCC.0).unwrap();
        assert_eq!((cr >> 17) & 1, 1, "HSERDY 跟随 HSEON");
        assert_eq!((cr >> 25) & 1, 1, "PLLRDY 跟随 PLLON");
        // 关闭后必须清掉，不能永远说"就绪"
        s.write(RCC.0, cr & !((1 << 16) | (1 << 24)));
        let cr = s.read(RCC.0).unwrap();
        assert_eq!((cr >> 17) & 1, 0);
        assert_eq!((cr >> 25) & 1, 0);
    }

    #[test]
    fn rcc_sws_mirrors_sw_so_switch_polling_terminates() {
        let mut s = p();
        s.write(RCC.0 + 0x04, 0b10); // SW = PLL
        assert_eq!(
            s.read(RCC.0 + 0x04).unwrap() & 0b1100,
            0b1000,
            "SWS 跟随 SW"
        );
    }

    #[test]
    fn gpio_bsrr_sets_and_clears_by_write_one() {
        let mut s = p();
        // BSRR 低 16 位置位：置 PA5
        s.write(GPIOA.0 + 0x10, 1 << 5);
        assert_eq!(s.gpio_odr(0), 1 << 5, "BSRR 置位");
        assert_eq!(
            s.transitions(),
            &[GpioTransition {
                port: 0,
                pin: 5,
                high: true
            }],
            "必须记录成可断言的电平变化"
        );
        // BSRR 高 16 位清零：清 PA5
        s.write(GPIOA.0 + 0x10, 1 << (5 + 16));
        assert_eq!(s.gpio_odr(0), 0, "BSRR 清零");
        // BRR 清零
        s.write(GPIOA.0 + 0x10, 1 << 3);
        s.write(GPIOA.0 + 0x14, 1 << 3);
        assert_eq!(s.gpio_odr(0), 0, "BRR 清零");
        // 抬起 → 拉低 → 抬起 → 拉低：共 4 次电平变化
        assert_eq!(s.transitions().len(), 4, "每次电平变化都要记");
    }

    #[test]
    fn gpio_odr_write_replaces_all_bits_and_idr_reads_back() {
        let mut s = p();
        s.write(GPIOA.0 + 0x0C, 0x1234);
        assert_eq!(s.gpio_odr(0), 0x1234);
        // IDR 反映 ODR（已声明的诚实边界：没有电气求解器）
        assert_eq!(s.read(GPIOA.0 + 0x08), Some(0x1234));
        // 端口之间互不影响
        s.write(GPIOB.0 + 0x0C, 0x00FF);
        assert_eq!(s.gpio_odr(0), 0x1234);
        assert_eq!(s.gpio_odr(1), 0x00FF);
    }

    #[test]
    fn gpio_crl_crh_keep_reset_value_as_floating_input() {
        let mut s = p();
        assert_eq!(s.read(GPIOA.0), Some(0x4444_4444), "CRL 复位为浮空输入");
        assert_eq!(s.read(GPIOA.0 + 0x04), Some(0x4444_4444), "CRH 同上");
        s.write(GPIOA.0, 0x4444_4411); // PA0 配成推挽输出
        assert_eq!(s.read(GPIOA.0), Some(0x4444_4411));
    }

    #[test]
    fn systick_registers_are_rw_and_val_clears_on_write() {
        let mut s = p();
        s.write(SYSTICK.0 + 0x04, 72_000 - 1);
        assert_eq!(s.read(SYSTICK.0 + 0x04), Some(71_999), "LOAD 可读写");
        s.write(SYSTICK.0 + 0x08, 0xFFFF);
        assert_eq!(s.read(SYSTICK.0 + 0x08), Some(0), "写 VAL 即清零");
        // COUNTFLAG 不自行置位（节拍靠中断分发）
        s.write(SYSTICK.0, 0x7);
        assert_eq!(s.read(SYSTICK.0).unwrap() & 0x0001_0000, 0);
        // CALIB 的 TENMS 是只读常量
        s.write(SYSTICK.0 + 0x0C, 0);
        assert_eq!(s.read(SYSTICK.0 + 0x0C), Some(0), "CALIB 按普通寄存器存储");
    }

    #[test]
    fn byte_access_through_memory_lands_on_the_same_register() {
        // `PeripheralSet::write` 收的是**整字**；字节访问的读-改-写由 `Memory` 负责。
        // 这条测试走完整路径，验证"字节写不会把整个寄存器抹掉"。
        use crate::memory::{self, Memory};
        let mut m = Memory::new(memory::stm32f103c8t6());
        m.attach_peripherals(p());
        // FLASH_ACR 复位 0x30；只改最低字节的低 2 位（LATENCY）
        assert_eq!(m.read_u32(FLASH.0).unwrap(), 0x30);
        m.write_u8(FLASH.0, 0x32).unwrap();
        assert_eq!(
            m.read_u32(FLASH.0).unwrap(),
            0x32,
            "字节写必须保留同一寄存器的其它字节"
        );
    }

    #[test]
    fn write_only_registers_read_back_zero() {
        let mut s = p();
        s.write(GPIOA.0 + 0x10, 1 << 5); // BSRR
        assert_eq!(s.read(GPIOA.0 + 0x10), Some(0), "BSRR 只写，读回 0");
        s.write(GPIOA.0 + 0x14, 1 << 5); // BRR
        assert_eq!(s.read(GPIOA.0 + 0x14), Some(0), "BRR 只写，读回 0");
        // 但电平变化本身必须生效
        assert_eq!(s.gpio_odr(0), 0);
        assert_eq!(s.transitions().len(), 2);
    }

    #[test]
    fn writes_are_logged_in_order_for_reports() {
        let mut s = p();
        s.write(FLASH.0, 0x32);
        s.write(GPIOA.0 + 0x10, 1 << 5);
        let w = s.writes();
        assert_eq!(w[0], (FLASH.0, 0x32));
        assert_eq!(w[1], (GPIOA.0 + 0x10, 1 << 5));
    }
}

#[cfg(test)]
mod gpio_mode_tests {
    use super::*;

    /// 4 位配置的解码表必须与 **RM0008 §9.1.1/§9.1.2** 一致，
    /// 且与zhul驱动实际写入的值对得上（下面注释里的值都是真实固件写出的）。
    #[test]
    fn decodes_all_sixteen_nibbles() {
        // 输入组（MODE = 0）
        assert_eq!(GpioMode::decode(0x0, false), GpioMode::Analog); // PA6 ADC 引脚
        assert_eq!(GpioMode::decode(0x4, false), GpioMode::FloatingInput); // 复位默认
        assert_eq!(GpioMode::decode(0x8, true), GpioMode::PullUpInput); // PA0 上拉
        assert_eq!(GpioMode::decode(0x8, false), GpioMode::PullDownInput);
        assert_eq!(GpioMode::decode(0xC, false), GpioMode::FloatingInput); // 保留编码
                                                                           // 输出组（MODE != 0）：三个速度档行为一致
        for mode in 1..=3u8 {
            assert_eq!(GpioMode::decode(mode, false), GpioMode::PushPullOutput); // PC13 LED
            assert_eq!(
                GpioMode::decode(0x4 | mode, false),
                GpioMode::OpenDrainOutput
            );
            assert_eq!(GpioMode::decode(0x8 | mode, false), GpioMode::AfPushPull); // PA1 PWM
            assert_eq!(GpioMode::decode(0xC | mode, false), GpioMode::AfOpenDrain);
        }
    }

    /// 真实固件写出的 CRL/CRH 必须被正确解码成"哪根脚是什么模式"。
    ///
    /// 三个值都来自zhul blink 的实际产物：
    /// - `GPIOA CRL = 0x404444B4` → PA1 = AF 推挽（PWM）、PA6 = 模拟（ADC）；
    /// - `GPIOC CRH = 0x44244444` → PC13 = 推挽输出（LED）。
    #[test]
    fn decodes_real_firmware_register_values() {
        let mut per = PeripheralSet::stm32f103c8t6();
        // 直接写寄存器（模拟固件的 CRL/CRH 写）
        per.write(0x4001_0800, 0x4044_44B4); // GPIOA CRL
        per.write(0x4001_1004, 0x4424_4444); // GPIOC CRH
        let cfg = per.gpio_config();
        assert_eq!(
            cfg.mode(0, 1),
            GpioMode::AfPushPull,
            "PA1 应为复用推挽（PWM）"
        );
        assert_eq!(cfg.mode(0, 6), GpioMode::Analog, "PA6 应为模拟输入（ADC）");
        assert_eq!(
            cfg.mode(2, 13),
            GpioMode::PushPullOutput,
            "PC13 应为推挽输出（LED）"
        );
        // 没被配置的引脚应保持复位默认（浮空输入）
        assert_eq!(cfg.mode(0, 5), GpioMode::FloatingInput);
    }

    /// 复位默认必须与芯片一致：全部浮空输入（不是输出、也不是模拟）。
    #[test]
    fn reset_default_is_floating_input() {
        let per = PeripheralSet::stm32f103c8t6();
        let cfg = per.gpio_config();
        for port in 0..4u8 {
            for pin in 0..16u8 {
                assert_eq!(cfg.mode(port, pin), GpioMode::FloatingInput);
            }
        }
    }

    /// **DWT_CYCCNT 只在使能时才计数**。
    ///
    /// zhul的 `zl_delay_init` 会读两次、要求不同——如果这里"假装在走"，
    /// 固件的时间基准就是假的，而它自己还以为验证过。
    #[test]
    fn cyccnt_counts_only_when_enabled() {
        let mut per = PeripheralSet::stm32f103c8t6();
        // 未使能：不管周期怎么走，CYCCNT 都读 0（= 复位值，固件据此判定"没在走"）
        per.set_cycles(1000);
        assert_eq!(per.read(0xE000_1004), Some(0), "未使能时不该计数");
        per.set_cycles(50_000);
        assert_eq!(per.read(0xE000_1004), Some(0), "未使能时始终不计数");

        // 只开 TRCENA（DEMCR bit24）还不够，CYCCNTENA 也要开
        per.write(0xE000_EDFC, 1 << 24);
        per.set_cycles(60_000);
        assert_eq!(per.read(0xE000_1004), Some(0), "只开 TRCENA 不该计数");

        // 两个都开 → 开始计数（从 0 起，随周期走）
        per.write(0xE000_1000, 1); // DWT_CTRL.CYCCNTENA
        assert_eq!(per.read(0xE000_1004), Some(0));
        per.set_cycles(60_072);
        assert_eq!(per.read(0xE000_1004), Some(72), "72 个周期后应读到 72");
    }

    /// 写 `CYCCNT` 让它**从写入值重新开始数**（ARMv7-M：写 0 清零）。
    #[test]
    fn writing_cyccnt_restarts_the_counter() {
        let mut per = PeripheralSet::stm32f103c8t6();
        per.write(0xE000_EDFC, 1 << 24);
        per.write(0xE000_1000, 1);
        per.set_cycles(1000);
        per.write(0xE000_1004, 0); // 清零
        assert_eq!(per.read(0xE000_1004), Some(0));
        per.set_cycles(1123);
        assert_eq!(
            per.read(0xE000_1004),
            Some(123),
            "写 0 后应只数之后走过的 123 个周期"
        );
    }

    /// **USART：写 DR → 收行；读脚本 → 收字节**。
    ///
    /// 这两个方向正是"串口断言"的全部：固件打印了什么、固件收到了什么。
    #[test]
    fn usart_tx_assembles_lines_and_rx_follows_script() {
        let mut per = PeripheralSet::stm32f103c8t6();
        let base = 0x4001_3800u32;
        // SR 的 TXE|TC 必须常置（驱动的发送路径靠它）
        let sr = per.read(base).unwrap();
        assert_eq!(sr & (1 << 7), 1 << 7, "TXE 应置位");
        assert_eq!(sr & (1 << 6), 1 << 6, "TC 应置位");
        assert_eq!(sr & (1 << 5), 0, "没收到字节时 RXNE 不该置位");
        // 写一串字节，换行成型
        for b in b"hi\r\nthere" {
            per.write(base + 0x04, *b as u32);
        }
        assert_eq!(per.uart_lines().len(), 1, "第一行应已成型");
        assert_eq!(per.uart_lines()[0].text, "hi", "行尾 \\r 要去掉");
        assert!(!per.uart_lines()[0].partial);
        // 运行结束时把半行刷出来
        per.flush_uart_partial();
        assert_eq!(per.uart_lines().len(), 2);
        assert_eq!(per.uart_lines()[1].text, "there");
        assert!(per.uart_lines()[1].partial, "半行要标记 partial");

        // RX：按脚本喂两个字节，读 DR 依次拿到，读空后 RXNE 落下
        per.set_uart_rx(1, b"OK");
        assert_eq!(per.read(base).unwrap() & (1 << 5), 1 << 5, "RXNE 应置位");
        assert_eq!(per.read(base + 0x04), Some('O' as u32));
        assert_eq!(per.read(base + 0x04), Some('K' as u32));
        assert_eq!(per.read(base).unwrap() & (1 << 5), 0, "读空后 RXNE 落下");
    }

    /// **I2C：起始 → 地址 → 写 → 停止** 的合成从机语义。
    ///
    /// 驱动是照真机标志写的（SB/ADDR/TXE/BTF），所以这组标志对不上，
    /// 真实示例就会卡在轮询里或报 NACK。
    #[test]
    fn i2c_synthetic_slave_speaks_the_driver_protocol() {
        let mut per = PeripheralSet::stm32f103c8t6();
        let base = 0x4000_5400u32;
        // 从机"准备返回"两个字节（注入脚本的等价物）
        per.set_i2c_slave(1, 0x68, &[0xAB, 0xCD]);
        // 总线按真实 SCL 时序推进：每个动作之后把时间推过总线完成时刻
        let mut now = 0u64;
        let mut settle = |per: &mut PeripheralSet| {
            now += 1_000_000;
            per.set_cycles(now);
        };
        // 发起始
        per.write(base, 1 << 8); // CR1.START
        assert_eq!(per.read(base + 0x14).unwrap() & 1, 0, "START 条件还没在线上完成时 SB 不应置位");
        settle(&mut per);
        assert_eq!(per.read(base + 0x14).unwrap() & 1, 1, "SB 应置位");
        // 写地址（读方向）
        per.write(base + 0x10, (0x68u32 << 1) | 1);
        settle(&mut per);
        let sr1 = per.read(base + 0x14).unwrap();
        assert_eq!(sr1 & (1 << 1), 1 << 1, "ADDR 应置位（从机应答）");
        assert_eq!(sr1 & (1 << 6), 1 << 6, "读方向应 RXNE");
        // 读 SR1 再读 SR2 → ADDR 清除
        let _ = per.read(base + 0x14);
        let _ = per.read(base + 0x18);
        assert_eq!(per.read(base + 0x14).unwrap() & (1 << 1), 0, "ADDR 应被清");
        // 读两个字节
        assert_eq!(per.read(base + 0x10), Some(0xAB));
        settle(&mut per);
        assert_eq!(per.read(base + 0x10), Some(0xCD));
        settle(&mut per);
        // 地址不匹配 → NACK（真机语义：器件不在）
        per.write(base, 1 << 8); // 重新起始
        settle(&mut per);
        per.write(base + 0x10, (0x69u32 << 1) | 1); // 换个地址
        settle(&mut per);
        assert_eq!(
            per.read(base + 0x14).unwrap() & (1 << 10),
            1 << 10,
            "地址不匹配必须 NACK"
        );
        // 停止 → 总线不忙
        per.write(base, 1 << 9);
        settle(&mut per);
        assert_eq!(
            per.read(base + 0x18).unwrap() & (1 << 1),
            0,
            "STOP 后 BUSY 应落"
        );
        // 位级波形：4 个字节（地址+2 读+错地址）× 9 个 SCL 上升沿，SCL/SDA 最终回到空闲高
        let edges = per.i2c_edges();
        let scl_rises = edges.iter().filter(|e| e.scl && e.high).count();
        assert!(scl_rises >= 4 * 9, "每个字节应有 9 个 SCL 时钟：{scl_rises}");
        assert!(edges.windows(2).all(|w| w[0].t_cycles <= w[1].t_cycles), "跳变时间必须单调");
        let last_scl = edges.iter().rev().find(|e| e.scl).unwrap();
        let last_sda = edges.iter().rev().find(|e| !e.scl).unwrap();
        assert!(last_scl.high && last_sda.high, "STOP 后总线回到空闲高电平");
    }

    /// I2C 时序换算：72 MHz 内核、APB1 = 36 MHz、快速模式 CCR=30（DUTY=0）→ 400 kHz。
    #[test]
    fn i2c_scl_timing_follows_ccr() {
        let mut per = PeripheralSet::stm32f103c8t6();
        per.set_cpu_hz(72_000_000);
        let base = 0x4000_5400u32;
        per.write(base + 0x04, 36);
        per.write(base + 0x1C, (1 << 15) | 30);
        let (lo, hi) = per.i2c_scl_timing(0);
        assert_eq!(lo + hi, 180, "400 kHz = 2.5 µs = 180 个 72 MHz 周期");
        assert_eq!((lo, hi), (120, 60), "DUTY=0：T_low = 2 × T_high");
    }

    /// **SPI：写 DR 交换一个字节**（合成从机按脚本回），SR 的 TXE 常置。
    #[test]
    fn spi_exchange_pulls_from_the_script() {
        let mut per = PeripheralSet::stm32f103c8t6();
        let base = 0x4001_3000u32;
        assert_eq!(
            per.read(base + 0x08).unwrap() & (1 << 1),
            1 << 1,
            "TXE 常置"
        );
        assert_eq!(per.read(base + 0x08).unwrap() & 1, 0, "没数据时 RXNE=0");
        per.set_spi_slave(1, &[0xEF]);
        per.write(base + 0x0C, 0x9F); // 发 JEDEC ID 命令
        assert_eq!(per.read(base + 0x08).unwrap() & 1, 1, "RXNE 应置位");
        assert_eq!(per.read(base + 0x0C), Some(0xEF), "应读到从机应答");
        assert_eq!(per.read(base + 0x08).unwrap() & 1, 0, "读走后 RXNE 落");
    }

    /// `DEMCR` 是普通读写寄存器（不是"未建模"）：写进去要能读回来。
    #[test]
    fn demcr_is_a_plain_read_write_register() {
        let mut per = PeripheralSet::stm32f103c8t6();
        assert_eq!(per.read(0xE000_EDFC), Some(0), "复位值应为 0");
        per.write(0xE000_EDFC, 0x0100_0000);
        assert_eq!(per.read(0xE000_EDFC), Some(0x0100_0000));
    }

    /// 上下拉的**方向由 ODR 决定**（同一个 0x8 编码，ODR 位不同 → 上拉/下拉）。
    #[test]
    fn pull_direction_follows_odr_bit() {
        let mut per = PeripheralSet::stm32f103c8t6();
        per.write(0x4001_0800, 0x0000_0008); // PA0：0x8 = 输入 + 上下拉
        assert_eq!(per.gpio_config().mode(0, 0), GpioMode::PullDownInput);
        per.write(0x4001_080C, 1); // ODR0 = 1 → 上拉
        assert_eq!(per.gpio_config().mode(0, 0), GpioMode::PullUpInput);
        assert!(per.gpio_config().odr(0, 0));
    }

    #[test]
    fn push_uart_rx_appends_without_clobbering_unread_fifo() {
        let mut per = PeripheralSet::stm32f103c8t6();
        let sr = 0x4001_3800u32;
        let dr = 0x4001_3804u32;
        per.push_uart_rx(1, b"AB");
        per.push_uart_rx(1, b"CD");
        assert_eq!(per.read(sr).unwrap() & (1 << 5), 1 << 5);
        assert_eq!(per.read(dr), Some(b'A' as u32));
        per.push_uart_rx(1, b"E");
        assert_eq!(per.read(dr), Some(b'B' as u32));
        assert_eq!(per.read(dr), Some(b'C' as u32));
        assert_eq!(per.read(dr), Some(b'D' as u32));
        assert_eq!(per.read(dr), Some(b'E' as u32));
        assert_eq!(per.read(sr).unwrap() & (1 << 5), 0);
    }

    #[test]
    fn stm32f4_h7_g0_rp2040_and_nrf52_gpio_registers_work() {
        let mut per = PeripheralSet::stm32f103c8t6();
        // STM32F4 GPIOB BSRR (0x4002_0418) -> ODR (0x4002_0414) & IDR (0x4002_0410)
        per.write(0x4002_0418, 1 << 7).unwrap();
        assert_eq!(per.read(0x4002_0414), Some(1 << 7));
        assert_eq!(per.read(0x4002_0410), Some(1 << 7));
        // STM32H7 GPIOA BSRR (0x5802_0018)
        per.write(0x5802_0018, 1 << 3).unwrap();
        assert_eq!(per.read(0x5802_0014), Some(1 << 3));
        // STM32G0 GPIOA BSRR (0x5000_0018) + BRR (0x5000_0028)
        per.write(0x5000_0018, 1 << 5).unwrap();
        assert_eq!(per.read(0x5000_0014), Some(1 << 5));
        per.write(0x5000_0028, 1 << 5).unwrap();
        assert_eq!(per.read(0x5000_0014), Some(0));
        // RP2040 SIO GPIO_OUT_SET / XOR / CLR
        per.write(0xD000_0014, 1 << 25).unwrap(); // GP25 LED on Pico
        assert_eq!(per.read(0xD000_0004), Some(1 << 25));
        per.write(0xD000_001C, 1 << 25).unwrap();
        assert_eq!(per.read(0xD000_0004), Some(0));
        // nRF52840 P0 OUTSET / OUTCLR
        per.write(0x5000_0508, 1 << 13).unwrap();
        assert_eq!(per.read(0x5000_0510), Some(1 << 13));
        per.write(0x5000_050C, 1 << 13).unwrap();
        assert_eq!(per.read(0x5000_0510), Some(0));
        assert!(per.transitions.len() >= 6);
    }
}
