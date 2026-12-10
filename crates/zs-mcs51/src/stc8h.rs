//! STC8H8K64U 的最小外设模型：只建模「zhul 8051 后端会写的寄存器」+ 可断言事件。
//!
//! 已建模：
//! - **GPIO**：输出锁存与引脚事件在 [`crate::bus::Bus`]（写端口 / 位操作都会产生事件）；
//!   端口模式寄存器只记录、不解释（真机上它决定推挽/高阻，但仿真里引脚 = 输出锁存）。
//! - **PWMA**（STC8H 高级 PWM，XFR `FEB1H..FEDEH`）：`ARR`/`PSCR`/`CCMR1-4`/`CCER1-2`/
//!   `ENO`/`PS`/`IOAUX`/`BKR`/`CR1`/`EGR`/`CCR1-4`；写 `EGR.UG`（B0）时按
//!   「有 CCMR=0x68 且 CCER 使能」的通道算 **占空比事件**（`duty = CCR×1000/(ARR+1)`）。
//!   寄存器事实见 zhul 仓库 `packages/chip/stc/stc8h8k64u/SOURCE §21` 与手册 §22.7（印刷 p.808-833）。
//! - **XFR 门控**（`EAXFR`）在总线层强制（未开就访问 ⇒ `E-Y1011`）。
//!
//! **未建模 ✗**（遇到只记录，不假装）：定时器溢出/中断派发、UART 收发的逐位时序、
//! ADC 转换过程（只记录 `ADC_CONTR/RES` 寄存器写）、PWMA 中断标志置位。
//! 真板未验证 ⇒ 本模型只能声明"仿真级"。

/// PWMA 寄存器地址（XFR 段；手册 §22 总表印刷 p.315-317）。
pub mod pwma {
    pub const ENO: u16 = 0xFEB1;
    pub const PS: u16 = 0xFEB2;
    pub const IOAUX: u16 = 0xFEB3;
    pub const CR1: u16 = 0xFEC0;
    pub const EGR: u16 = 0xFEC7;
    pub const CCMR1: u16 = 0xFEC8;
    pub const CCMR2: u16 = 0xFEC9;
    pub const CCMR3: u16 = 0xFECA;
    pub const CCMR4: u16 = 0xFECB;
    pub const CCER1: u16 = 0xFECC;
    pub const CCER2: u16 = 0xFECD;
    pub const PSCRH: u16 = 0xFED0;
    pub const PSCRL: u16 = 0xFED1;
    pub const ARRH: u16 = 0xFED2;
    pub const ARRL: u16 = 0xFED3;
    pub const CCR1H: u16 = 0xFED5;
    pub const CCR1L: u16 = 0xFED6;
    pub const CCR2H: u16 = 0xFED7;
    pub const CCR2L: u16 = 0xFED8;
    pub const CCR3H: u16 = 0xFED9;
    pub const CCR3L: u16 = 0xFEDA;
    pub const CCR4H: u16 = 0xFEDB;
    pub const CCR4L: u16 = 0xFEDC;
    pub const BKR: u16 = 0xFEDD;
    pub const DTR: u16 = 0xFEDE;
}

/// 一次「PWM 占空比已生效」事件。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PwmDuty {
    /// 通道号 1..=4。
    pub channel: u8,
    /// 占空比（千分比，0..=1000；`CCR×1000/(ARR+1)`，截断）。
    pub permille: u16,
}

/// PWMA 寄存器镜像。
#[derive(Debug, Clone, Default)]
pub struct Pwma {
    pub ps: u8,
    pub ioaux: u8,
    pub cr1: u8,
    pub ccmr: [u8; 4],
    pub ccer1: u8,
    pub ccer2: u8,
    pub eno: u8,
    pub arr: u16,
    pub pscr: u16,
    pub ccr: [u16; 4],
    pub bkr: u8,
}

impl Pwma {
    /// 通道 x 的 `CCxE` 位（通道 1/2 在 CCER1 的 B0/B4；通道 3/4 在 CCER2 的 B0/B4）。
    fn cce(&self, channel: u8) -> bool {
        match channel {
            1 => self.ccer1 & 0x01 != 0,
            2 => self.ccer1 & 0x10 != 0,
            3 => self.ccer2 & 0x01 != 0,
            4 => self.ccer2 & 0x10 != 0,
            _ => false,
        }
    }
}

/// STC8H8K64U 的 12 位 ADC 最小模型（寄存器：`ADC_CONTR=BCH`、`ADCCFG=DEH`、
/// `ADC_RES=BDH`/`ADC_RESL=BEH`；事实见手册 §19.1.1 印刷 p.677-680）。
///
/// 行为：`ADC_CONTR` 的 `START`（B6）置 1 ⇒ `conv_cycles` 个机器周期后置 `FLAG`（B5）、
/// 把 `resolve(channel)` 的 12 位结果写进 `ADC_RES`/`ADC_RESL`（`RESFMT=1` 右对齐：
/// `RES` 低 4 位 = D11:D8、`RESL` = D7:D0）；**`START` 由硬件自动清零**、`FLAG` 必须软件清 0
///（手册 §19.1.1 p.678 与 §12.4.1 p.383）。
///
/// **不建模**：真实转换时序/采样保持/通道串扰/内部 BGV 的物理值——结果由 [`Adc::channel_mv_raw`]
/// 的可编程表给出（测试可以钉死"这个通道读到多少"）。
#[derive(Debug, Clone)]
pub struct Adc {
    /// 正在转换的通道。
    converting: Option<u8>,
    /// 剩余机器周期。
    remaining: u64,
    /// 一次转换需要多少机器周期（缺省 30，约 15 µs @24 MHz，仿真级）。
    pub conv_cycles: u64,
    /// 每个通道的 12 位原始码（缺省 ch15 = 1365 ≈ 1.19 V/3.57 V；其它 = 2048）。
    pub channel_raw: [u16; 16],
}

impl Default for Adc {
    fn default() -> Self {
        let mut channel_raw = [2048u16; 16];
        channel_raw[15] = 1365; // 内部 1.19V BGV：VCC≈3.57 V 时的原始码（仿真实测值可改）
        Self {
            converting: None,
            remaining: 0,
            conv_cycles: 30,
            channel_raw,
        }
    }
}

impl Adc {
    pub fn new() -> Self {
        Self::default()
    }

    /// 每个机器周期推进 ADC（`ADC_CONTR` 的读写都在总线里，这里只做"转换完成"）。
    pub fn advance(&mut self, bus: &mut crate::bus::Bus, _cycles: u64) {
        let contr = bus.read_direct(0xBC);
        // START（B6）=1 且当前没有在转换 ⇒ 开始一次转换；硬件随后自动清 START。
        if contr & 0x40 != 0 && self.converting.is_none() {
            let channel = contr & 0x0F;
            self.converting = Some(channel);
            self.remaining = self.conv_cycles;
            bus.write_direct(0xBC, contr & !0x40);
        }
        let Some(channel) = self.converting else {
            return;
        };
        if self.remaining > 0 {
            self.remaining -= 1;
            return;
        }
        // 完成：写结果 + 置 FLAG（B5）。
        let raw = self.channel_raw[channel as usize] & 0x0FFF;
        // RESFMT=1 右对齐（zhul 的 ISR 读 ADC_RES & 0x0F : ADC_RESL）。
        bus.write_direct(0xBD, ((raw >> 8) & 0x0F) as u8);
        bus.write_direct(0xBE, (raw & 0xFF) as u8);
        let contr = bus.read_direct(0xBC);
        bus.write_direct(0xBC, contr | 0x20);
        if std::env::var("ZS_MCS51_DEBUG").is_ok() {
            eprintln!("DBG adc done ch={channel} raw={raw:04X} RES={:02X} RESL={:02X}",
                bus.read_direct(0xBD), bus.read_direct(0xBE));
        }
        self.converting = None;
    }
}

/// STC8H8K64U 外设集合（GPIO 在总线层；这里只有 PWMA/ADC/Timer0）。
#[derive(Debug, Clone, Default)]
pub struct Stc8h {
    pub pwma: Pwma,
    pub adc: Adc,
}

impl Stc8h {
    pub fn new() -> Self {
        Self::default()
    }

    /// 每个机器周期推进一次外设（目前只有 ADC；Timer0 在 [`Timer0::advance`]）。
    pub fn advance(&mut self, bus: &mut crate::bus::Bus, cycles: u64) {
        self.adc.advance(bus, cycles);
    }

    /// 消费一次 XFR 写：更新寄存器镜像；写 `EGR.UG`（B0）时返回本周期生效的占空比事件。
    ///
    /// `EGR.UG` = 「重新初始化计数器并产生更新事件」⇒ 预装载的 `ARR/PSCR/CCR` 生效
    /// （手册 §22.7.11 印刷 p.819；这是 zhul 后端 `set()` 的生效点）。
    pub fn on_xfr_write(&mut self, addr: u16, value: u8) -> Option<PwmDuty> {
        use pwma::*;
        let p = &mut self.pwma;
        match addr {
            PS => p.ps = value,
            IOAUX => p.ioaux = value,
            CR1 => p.cr1 = value,
            CCMR1 => p.ccmr[0] = value,
            CCMR2 => p.ccmr[1] = value,
            CCMR3 => p.ccmr[2] = value,
            CCMR4 => p.ccmr[3] = value,
            CCER1 => p.ccer1 = value,
            CCER2 => p.ccer2 = value,
            ENO => p.eno = value,
            ARRH => p.arr = (p.arr & 0x00FF) | ((value as u16) << 8),
            ARRL => p.arr = (p.arr & 0xFF00) | value as u16,
            PSCRH => p.pscr = (p.pscr & 0x00FF) | ((value as u16) << 8),
            PSCRL => p.pscr = (p.pscr & 0xFF00) | value as u16,
            CCR1H => p.ccr[0] = (p.ccr[0] & 0x00FF) | ((value as u16) << 8),
            CCR1L => p.ccr[0] = (p.ccr[0] & 0xFF00) | value as u16,
            CCR2H => p.ccr[1] = (p.ccr[1] & 0x00FF) | ((value as u16) << 8),
            CCR2L => p.ccr[1] = (p.ccr[1] & 0xFF00) | value as u16,
            CCR3H => p.ccr[2] = (p.ccr[2] & 0x00FF) | ((value as u16) << 8),
            CCR3L => p.ccr[2] = (p.ccr[2] & 0xFF00) | value as u16,
            CCR4H => p.ccr[3] = (p.ccr[3] & 0x00FF) | ((value as u16) << 8),
            CCR4L => p.ccr[3] = (p.ccr[3] & 0xFF00) | value as u16,
            BKR => p.bkr = value,
            EGR if value & 0x01 != 0 => {
                // UG：预装载的值生效 ⇒ 对所有「已使能 + PWM 模式 1（CCMR=0x68）」的通道算占空比。
                let arr = p.arr;
                let denom = u32::from(arr) + 1;
                for ch in 1..=4u8 {
                    let idx = (ch - 1) as usize;
                    if !p.cce(ch) || p.ccmr[idx] != 0x68 {
                        continue;
                    }
                    let permille = (u32::from(p.ccr[idx]) * 1000 / denom.max(1)) as u16;
                    return Some(PwmDuty {
                        channel: ch,
                        permille: permille.min(1000),
                    });
                }
            }
            _ => {}
        }
        None
    }
}

/// **Timer0 的 STC8H 模式 0（16 位自动重装）+ 1T** 的最小模型（zhul `every` 用这个）。
///
/// 事实：zhul 8051 后端把 `every <period>` 编译成
/// `TMOD &= 0xF0`（Timer0 模式 0）+ `AUXR |= 0x80`（1T）+ `TH0:TL0 = 65536−ticks` +
/// `TR0=1/ET0=1/EA=1`，向量 **000BH**（STC8H 手册 §16 印刷 p.1146-1148；STC8H 的
/// Timer0 模式 0 是**16 位自动重装**，与经典 8051 的 13 位不同）。
///
/// 模型：`TR0`（TCON.4，位地址 8CH）置位后，每个 SYSclk 时钟计数一次（1T ⇒ 一个机器周期
/// = 12 个时钟）；溢出时按 `TH0:TL0` 自动重装并置 `TF0`（TCON.5，位地址 8DH），
/// 由 `run` 循环负责派发中断（`IE.EA`/`IE.ET0` + 向量 000BH，见 [`crate::run`]）。
#[derive(Debug, Clone, Default)]
pub struct Timer0 {
    /// 距下次溢出的时钟数（1T 计数）。
    pub ticks: u64,
    /// 上次锁存的自动重装值（`TH0:TL0`）。
    pub reload: u16,
    latched: bool,
}

impl Timer0 {
    pub fn new() -> Self {
        Self::default()
    }

    /// 机器周期推进；返回本次是否发生溢出。
    pub fn advance(&mut self, bus: &mut crate::bus::Bus, cycles: u64) -> bool {
        // TR0 = TCON.4（TCON=88H ⇒ 位地址 8CH）。
        if !bus.read_bit(0x8C) {
            self.latched = false;
            return false;
        }
        if !self.latched {
            // 模式 0：TH0=8CH、TL0=8AH 是自动重装值（16 位，高字节在 TH0）。
            let hi = bus.read_direct(0x8C) as u16;
            let lo = bus.read_direct(0x8A) as u16;
            self.reload = (hi << 8) | lo;
            self.ticks = 0;
            self.latched = true;
        }
        self.ticks += cycles.saturating_mul(12); // 1T：计数 = SYSclk 时钟
        let period = 0x1_0000u64 - u64::from(self.reload);
        if self.ticks < period.max(1) {
            return false;
        }
        self.ticks %= period.max(1);
        // TF0 = TCON.5（位地址 8DH）；硬件在响应中断时清它（由 run 循环负责清）。
        bus.write_bit(0x8D, true);
        true
    }
}
