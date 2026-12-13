//! RISC-V（ESP32-C3 / CH32V307）总线、存储器映射与外设模型。

use std::collections::{BTreeMap, VecDeque};

use zs_core::error::{Fault, FaultKind, Result};

/// 目标芯片内存映射与外设剖面。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChipProfile {
    /// Espressif ESP32-C3（RV32IMC）。
    Esp32C3,
    /// WCH CH32V307（RV32IMAC QingKe V4F）。
    Ch32V307,
}

impl ChipProfile {
    /// 串口端口名称（与 trace `uart_line` 一致）。
    pub fn uart_port_name(self) -> &'static str {
        match self {
            ChipProfile::Esp32C3 => "UART0",
            ChipProfile::Ch32V307 => "UART1",
        }
    }

    /// 默认初始栈顶（SRAM 顶对齐 16 字节）。
    pub fn default_sp(self) -> u32 {
        match self {
            ChipProfile::Esp32C3 => 0x3FCE_0000 - 16,
            ChipProfile::Ch32V307 => 0x2001_0000 - 16,
        }
    }

    /// 默认入口地址。
    pub fn default_entry(self) -> u32 {
        match self {
            ChipProfile::Esp32C3 => 0x4200_0000,
            ChipProfile::Ch32V307 => 0x0800_0000,
        }
    }

    /// 默认主频（Hz）。
    pub fn default_clock_hz(self) -> u32 {
        match self {
            ChipProfile::Esp32C3 => 160_000_000,
            ChipProfile::Ch32V307 => 144_000_000,
        }
    }
}

/// 引脚电平变化事件。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PinChange {
    pub port: u8,
    pub pin: u8,
    pub high: bool,
}

const PAGE_SIZE: u32 = 4096;

/// RISC-V 总线 + 存储器 + 外设。
#[derive(Debug, Clone)]
pub struct Bus {
    pub profile: ChipProfile,
    /// 按 4 KiB 页按需分配的稀疏存储器（Flash / DROM / SRAM / RTC_FAST）。
    pages: BTreeMap<u32, Box<[u8; PAGE_SIZE as usize]>>,
    /// 最低装入地址（未给 entry 时的回退）。
    lowest_seg: Option<u32>,
    /// 外设寄存器镜像。
    pub regs: BTreeMap<u32, u32>,
    /// GPIO 输出锁存（ESP32-C3 使用索引 0；CH32V307 使用 0..5 对应 GPIOA..GPIOE）。
    pub gpio_out: [u32; 5],
    /// GPIO 使能寄存器（ESP32-C3 ENABLE）。
    pub gpio_enable: u32,
    /// 外部电路写回的引脚电平 `(port, pin) -> high`。
    pub pin_readback: BTreeMap<(u8, u8), bool>,
    /// 本步累积的引脚变化。
    pub pin_events: Vec<PinChange>,
    /// 本步累积的 UART TX 字节。
    pub uart_tx: Vec<u8>,
    /// UART 接收 FIFO。
    pub rx_fifo: VecDeque<u8>,
    pub clock_hz: u32,
}

impl Bus {
    pub fn new(profile: ChipProfile, clock_hz: u32) -> Self {
        let mut regs = BTreeMap::new();
        if profile == ChipProfile::Ch32V307 {
            // RCC_CTLR 复位值：HSION=1, HSIRDY=1
            regs.insert(0x4002_1000, 0x0000_0083);
            // GPIOA..GPIOE CFGLR / CFGHR 复位值：浮空输入 0x4444_4444
            for port in 0..5u32 {
                let base = 0x4001_0800 + port * 0x400;
                regs.insert(base, 0x4444_4444);
                regs.insert(base + 0x04, 0x4444_4444);
            }
        }
        Self {
            profile,
            pages: BTreeMap::new(),
            lowest_seg: None,
            regs,
            gpio_out: [0; 5],
            gpio_enable: 0,
            pin_readback: BTreeMap::new(),
            pin_events: Vec::new(),
            uart_tx: Vec::new(),
            rx_fifo: VecDeque::new(),
            clock_hz,
        }
    }

    /// 把芯片物理地址归一化到稀疏页空间（处理 CH32V307 0x0000_0000 ↔ 0x0800_0000 别名）。
    fn normalize_mem_addr(&self, addr: u32) -> Option<u32> {
        match self.profile {
            ChipProfile::Esp32C3 => {
                if (0x4200_0000..0x4280_0000).contains(&addr)
                    || (0x3C00_0000..0x3C80_0000).contains(&addr)
                    || (0x3FC8_0000..0x3FCE_0000).contains(&addr)
                    || (0x5000_0000..0x5000_2000).contains(&addr)
                {
                    Some(addr)
                } else {
                    None
                }
            }
            ChipProfile::Ch32V307 => {
                if (0x0000_0000..0x0008_0000).contains(&addr) {
                    Some(0x0800_0000 | addr)
                } else if (0x0800_0000..0x0808_0000).contains(&addr)
                    || (0x2000_0000..0x2001_0000).contains(&addr)
                {
                    Some(addr)
                } else {
                    None
                }
            }
        }
    }

    fn read_mem_byte(&self, addr: u32) -> Option<u8> {
        let norm = self.normalize_mem_addr(addr)?;
        let page_addr = norm & !(PAGE_SIZE - 1);
        let off = (norm & (PAGE_SIZE - 1)) as usize;
        Some(
            self.pages
                .get(&page_addr)
                .map(|p| p[off])
                .unwrap_or(0),
        )
    }

    fn write_mem_byte(&mut self, addr: u32, value: u8) -> Option<()> {
        let norm = self.normalize_mem_addr(addr)?;
        let page_addr = norm & !(PAGE_SIZE - 1);
        let off = (norm & (PAGE_SIZE - 1)) as usize;
        let page = self
            .pages
            .entry(page_addr)
            .or_insert_with(|| Box::new([0u8; PAGE_SIZE as usize]));
        page[off] = value;
        Some(())
    }

    /// 装载镜像分段。越出目标芯片内存映射时返回 `E-Y1005`。
    pub fn load_segments(&mut self, segments: &[(u32, Vec<u8>)]) -> Result<()> {
        for (addr, data) in segments {
            if !data.is_empty() {
                self.lowest_seg = Some(match self.lowest_seg {
                    Some(prev) => prev.min(*addr),
                    None => *addr,
                });
            }
            for (i, &b) in data.iter().enumerate() {
                let a = addr.wrapping_add(i as u32);
                if self.write_mem_byte(a, b).is_none() {
                    return Err(Fault::new(
                        FaultKind::OutOfRange,
                        format!(
                            "RISC-V 镜像地址 0x{a:08X} 超出 {:?} 存储器映射",
                            self.profile
                        ),
                    ));
                }
            }
        }
        Ok(())
    }

    /// 最低装入地址。
    pub fn lowest_segment(&self) -> Option<u32> {
        self.lowest_seg
    }

    /// 外部电路写回引脚电平（输入读回）。
    pub fn set_pin_readback(&mut self, port: u8, pin: u8, high: bool) {
        self.pin_readback.insert((port, pin), high);
    }

    /// 往 UART 接收 FIFO 追加字节。
    pub fn push_uart_rx(&mut self, bytes: &[u8]) {
        self.rx_fifo.extend(bytes.iter().copied());
    }

    pub fn take_uart_tx(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.uart_tx)
    }

    pub fn take_pin_events(&mut self) -> Vec<PinChange> {
        std::mem::take(&mut self.pin_events)
    }

    /// 取 16 位半字（支持指令流 fetch，先查内存映射）。
    pub fn fetch16(&self, addr: u32) -> Result<u16> {
        let b0 = self.read_mem_byte(addr).ok_or_else(|| {
            Fault::new(
                FaultKind::Unmapped,
                format!("RISC-V 取指越界：PC=0x{addr:08X} 不在 {:?} 可执行区域", self.profile),
            )
        })?;
        let b1 = self.read_mem_byte(addr.wrapping_add(1)).ok_or_else(|| {
            Fault::new(
                FaultKind::Unmapped,
                format!(
                    "RISC-V 取指越界：PC=0x{:08X} 不在 {:?} 可执行区域",
                    addr.wrapping_add(1),
                    self.profile
                ),
            )
        })?;
        Ok(u16::from_le_bytes([b0, b1]))
    }

    fn is_uart_fifo_addr(&self, addr: u32) -> bool {
        match self.profile {
            ChipProfile::Esp32C3 => addr == 0x6000_0000,
            ChipProfile::Ch32V307 => addr == 0x4001_3804 || addr == 0x4000_4404,
        }
    }

    fn is_periph_addr(&self, addr: u32) -> bool {
        match self.profile {
            ChipProfile::Esp32C3 => {
                (0x6000_0000..0x6000_1000).contains(&addr)
                    || (0x6000_4000..0x6000_4400).contains(&addr)
                    || (0x6000_9000..0x6000_9400).contains(&addr)
            }
            ChipProfile::Ch32V307 => {
                (0x4002_1000..0x4002_1400).contains(&addr)
                    || (0x4001_0800..0x4001_1C00).contains(&addr)
                    || (0x4001_3800..0x4001_3C00).contains(&addr)
                    || (0x4000_4400..0x4000_4800).contains(&addr)
            }
        }
    }

    fn read_periph32(&mut self, reg: u32) -> Option<u32> {
        match self.profile {
            ChipProfile::Esp32C3 => {
                // UART0
                if (0x6000_0000..0x6000_1000).contains(&reg) {
                    let off = reg - 0x6000_0000;
                    return Some(match off {
                        0x00 => u32::from(self.rx_fifo.pop_front().unwrap_or(0)),
                        0x1C => (self.rx_fifo.len() as u32) & 0x3FF,
                        _ => self.regs.get(&reg).copied().unwrap_or(0),
                    });
                }
                // GPIO
                if (0x6000_4000..0x6000_4400).contains(&reg) {
                    let off = reg - 0x6000_4000;
                    return Some(match off {
                        0x04 => self.gpio_out[0],
                        0x08 | 0x0C | 0x24 | 0x28 => 0,
                        0x20 => self.gpio_enable,
                        0x3C => {
                            let mut v = 0u32;
                            for (&(port, pin), &high) in &self.pin_readback {
                                if port == 0 && high && pin < 22 {
                                    v |= 1u32 << pin;
                                }
                            }
                            v
                        }
                        _ => self.regs.get(&reg).copied().unwrap_or(0),
                    });
                }
                // IO_MUX
                if (0x6000_9000..0x6000_9400).contains(&reg) {
                    return Some(self.regs.get(&reg).copied().unwrap_or(0));
                }
                None
            }
            ChipProfile::Ch32V307 => {
                // RCC
                if (0x4002_1000..0x4002_1400).contains(&reg) {
                    let off = reg - 0x4002_1000;
                    return Some(match off {
                        0x00 => {
                            let ctlr = self.regs.get(&reg).copied().unwrap_or(0x0000_0083);
                            let mut v = ctlr;
                            for (on, rdy) in [(0u32, 1u32), (16, 17), (24, 25)] {
                                if ctlr & (1 << on) != 0 {
                                    v |= 1 << rdy;
                                } else {
                                    v &= !(1 << rdy);
                                }
                            }
                            v
                        }
                        0x04 => {
                            let cfgr = self.regs.get(&reg).copied().unwrap_or(0);
                            (cfgr & !0xC) | ((cfgr & 0x3) << 2)
                        }
                        _ => self.regs.get(&reg).copied().unwrap_or(0),
                    });
                }
                // GPIOA..GPIOE
                if (0x4001_0800..0x4001_1C00).contains(&reg) {
                    let port = ((reg - 0x4001_0800) / 0x400) as usize;
                    let off = (reg - 0x4001_0800) % 0x400;
                    return Some(match off {
                        0x08 => {
                            let mut v = self.gpio_out[port] & 0xFFFF;
                            for pin in 0..16u8 {
                                if let Some(&high) = self.pin_readback.get(&(port as u8, pin)) {
                                    if high {
                                        v |= 1 << pin;
                                    } else {
                                        v &= !(1 << pin);
                                    }
                                }
                            }
                            v
                        }
                        0x0C => self.gpio_out[port] & 0xFFFF,
                        0x10 | 0x14 => 0,
                        _ => self.regs.get(&reg).copied().unwrap_or(0),
                    });
                }
                // USART1 / USART2
                if (0x4001_3800..0x4001_3C00).contains(&reg)
                    || (0x4000_4400..0x4000_4800).contains(&reg)
                {
                    let off = reg & 0x3FF;
                    return Some(match off {
                        0x00 => {
                            let mut v = (1 << 7) | (1 << 6); // TXE | TC
                            if !self.rx_fifo.is_empty() {
                                v |= 1 << 5; // RXNE
                            }
                            v
                        }
                        0x04 => u32::from(self.rx_fifo.pop_front().unwrap_or(0)),
                        _ => self.regs.get(&reg).copied().unwrap_or(0),
                    });
                }
                None
            }
        }
    }

    fn write_periph32(&mut self, reg: u32, value: u32) -> Option<()> {
        match self.profile {
            ChipProfile::Esp32C3 => {
                if (0x6000_0000..0x6000_1000).contains(&reg) {
                    let off = reg - 0x6000_0000;
                    if off == 0x00 {
                        self.uart_tx.push((value & 0xFF) as u8);
                    } else {
                        self.regs.insert(reg, value);
                    }
                    return Some(());
                }
                if (0x6000_4000..0x6000_4400).contains(&reg) {
                    let off = reg - 0x6000_4000;
                    match off {
                        0x04 => {
                            let old = self.gpio_out[0];
                            let new = value & 0x003F_FFFF;
                            self.gpio_out[0] = new;
                            self.record_pin_diff(0, 22, old, new);
                        }
                        0x08 => {
                            let old = self.gpio_out[0];
                            let new = old | (value & 0x003F_FFFF);
                            self.gpio_out[0] = new;
                            self.record_pin_diff(0, 22, old, new);
                        }
                        0x0C => {
                            let old = self.gpio_out[0];
                            let new = old & !(value & 0x003F_FFFF);
                            self.gpio_out[0] = new;
                            self.record_pin_diff(0, 22, old, new);
                        }
                        0x20 => self.gpio_enable = value,
                        0x24 => self.gpio_enable |= value,
                        0x28 => self.gpio_enable &= !value,
                        _ => {
                            self.regs.insert(reg, value);
                        }
                    }
                    return Some(());
                }
                if (0x6000_9000..0x6000_9400).contains(&reg) {
                    self.regs.insert(reg, value);
                    return Some(());
                }
                None
            }
            ChipProfile::Ch32V307 => {
                if (0x4002_1000..0x4002_1400).contains(&reg) {
                    self.regs.insert(reg, value);
                    return Some(());
                }
                if (0x4001_0800..0x4001_1C00).contains(&reg) {
                    let port = ((reg - 0x4001_0800) / 0x400) as usize;
                    let off = (reg - 0x4001_0800) % 0x400;
                    match off {
                        0x0C => {
                            let old = self.gpio_out[port];
                            let new = value & 0xFFFF;
                            self.gpio_out[port] = new;
                            self.record_pin_diff(port as u8, 16, old, new);
                        }
                        0x10 => {
                            let old = self.gpio_out[port];
                            let set = value & 0xFFFF;
                            let clear = (value >> 16) & 0xFFFF;
                            let new = (old & !clear) | set;
                            self.gpio_out[port] = new;
                            self.record_pin_diff(port as u8, 16, old, new);
                        }
                        0x14 => {
                            let old = self.gpio_out[port];
                            let new = old & !(value & 0xFFFF);
                            self.gpio_out[port] = new;
                            self.record_pin_diff(port as u8, 16, old, new);
                        }
                        _ => {
                            self.regs.insert(reg, value);
                        }
                    }
                    return Some(());
                }
                if (0x4001_3800..0x4001_3C00).contains(&reg)
                    || (0x4000_4400..0x4000_4800).contains(&reg)
                {
                    let off = reg & 0x3FF;
                    if off == 0x04 {
                        self.uart_tx.push((value & 0xFF) as u8);
                    } else {
                        self.regs.insert(reg, value);
                    }
                    return Some(());
                }
                None
            }
        }
    }

    fn record_pin_diff(&mut self, port: u8, max_pins: u8, old: u32, new: u32) {
        let diff = old ^ new;
        if diff == 0 {
            return;
        }
        for pin in 0..max_pins {
            if diff & (1u32 << pin) != 0 {
                self.pin_events.push(PinChange {
                    port,
                    pin,
                    high: (new & (1u32 << pin)) != 0,
                });
            }
        }
    }

    pub fn read8(&mut self, addr: u32) -> Result<u8> {
        if self.is_uart_fifo_addr(addr) {
            return Ok(self.rx_fifo.pop_front().unwrap_or(0));
        }
        if self.is_periph_addr(addr) {
            let reg = addr & !3;
            let shift = (addr & 3) * 8;
            let w = self.read_periph32(reg).ok_or_else(|| {
                Fault::new(
                    FaultKind::Peripheral,
                    format!("RISC-V 外设读失败 0x{addr:08X}"),
                )
            })?;
            return Ok(((w >> shift) & 0xFF) as u8);
        }
        self.read_mem_byte(addr).ok_or_else(|| {
            Fault::new(
                FaultKind::Unmapped,
                format!("RISC-V 读未映射地址 0x{addr:08X}（{:?}）", self.profile),
            )
        })
    }

    pub fn read16(&mut self, addr: u32) -> Result<u16> {
        if self.is_uart_fifo_addr(addr) {
            return Ok(u16::from(self.rx_fifo.pop_front().unwrap_or(0)));
        }
        if self.is_periph_addr(addr) {
            let reg = addr & !3;
            let shift = (addr & 3) * 8;
            let w = self.read_periph32(reg).ok_or_else(|| {
                Fault::new(
                    FaultKind::Peripheral,
                    format!("RISC-V 外设读失败 0x{addr:08X}"),
                )
            })?;
            return Ok(((w >> shift) & 0xFFFF) as u16);
        }
        let b0 = self.read_mem_byte(addr).ok_or_else(|| {
            Fault::new(
                FaultKind::Unmapped,
                format!("RISC-V 读未映射地址 0x{addr:08X}（{:?}）", self.profile),
            )
        })?;
        let b1 = self.read_mem_byte(addr.wrapping_add(1)).ok_or_else(|| {
            Fault::new(
                FaultKind::Unmapped,
                format!(
                    "RISC-V 读未映射地址 0x{:08X}（{:?}）",
                    addr.wrapping_add(1),
                    self.profile
                ),
            )
        })?;
        Ok(u16::from_le_bytes([b0, b1]))
    }

    pub fn read32(&mut self, addr: u32) -> Result<u32> {
        if self.is_periph_addr(addr) {
            let reg = addr & !3;
            return self.read_periph32(reg).ok_or_else(|| {
                Fault::new(
                    FaultKind::Peripheral,
                    format!("RISC-V 外设读失败 0x{addr:08X}"),
                )
            });
        }
        let mut bytes = [0u8; 4];
        for (i, slot) in bytes.iter_mut().enumerate() {
            let a = addr.wrapping_add(i as u32);
            *slot = self.read_mem_byte(a).ok_or_else(|| {
                Fault::new(
                    FaultKind::Unmapped,
                    format!("RISC-V 读未映射地址 0x{a:08X}（{:?}）", self.profile),
                )
            })?;
        }
        Ok(u32::from_le_bytes(bytes))
    }

    pub fn write8(&mut self, addr: u32, value: u8) -> Result<()> {
        if self.is_uart_fifo_addr(addr) {
            self.uart_tx.push(value);
            return Ok(());
        }
        if self.is_periph_addr(addr) {
            let reg = addr & !3;
            let shift = (addr & 3) * 8;
            let cur = self.read_periph32(reg).unwrap_or(0);
            let next = (cur & !(0xFF << shift)) | (u32::from(value) << shift);
            self.write_periph32(reg, next).ok_or_else(|| {
                Fault::new(
                    FaultKind::Peripheral,
                    format!("RISC-V 外设写失败 0x{addr:08X}"),
                )
            })?;
            return Ok(());
        }
        self.write_mem_byte(addr, value).ok_or_else(|| {
            Fault::new(
                FaultKind::Unmapped,
                format!("RISC-V 写未映射地址 0x{addr:08X}（{:?}）", self.profile),
            )
        })
    }

    pub fn write16(&mut self, addr: u32, value: u16) -> Result<()> {
        if self.is_uart_fifo_addr(addr) {
            self.uart_tx.push((value & 0xFF) as u8);
            return Ok(());
        }
        if self.is_periph_addr(addr) {
            let reg = addr & !3;
            let shift = (addr & 3) * 8;
            let cur = self.read_periph32(reg).unwrap_or(0);
            let next = (cur & !(0xFFFFu32.wrapping_shl(shift))) | (u32::from(value) << shift);
            self.write_periph32(reg, next).ok_or_else(|| {
                Fault::new(
                    FaultKind::Peripheral,
                    format!("RISC-V 外设写失败 0x{addr:08X}"),
                )
            })?;
            return Ok(());
        }
        let bytes = value.to_le_bytes();
        for (i, &b) in bytes.iter().enumerate() {
            let a = addr.wrapping_add(i as u32);
            self.write_mem_byte(a, b).ok_or_else(|| {
                Fault::new(
                    FaultKind::Unmapped,
                    format!("RISC-V 写未映射地址 0x{a:08X}（{:?}）", self.profile),
                )
            })?;
        }
        Ok(())
    }

    pub fn write32(&mut self, addr: u32, value: u32) -> Result<()> {
        if self.is_periph_addr(addr) {
            let reg = addr & !3;
            return self.write_periph32(reg, value).ok_or_else(|| {
                Fault::new(
                    FaultKind::Peripheral,
                    format!("RISC-V 外设写失败 0x{addr:08X}"),
                )
            });
        }
        let bytes = value.to_le_bytes();
        for (i, &b) in bytes.iter().enumerate() {
            let a = addr.wrapping_add(i as u32);
            self.write_mem_byte(a, b).ok_or_else(|| {
                Fault::new(
                    FaultKind::Unmapped,
                    format!("RISC-V 写未映射地址 0x{a:08X}（{:?}）", self.profile),
                )
            })?;
        }
        Ok(())
    }
}
