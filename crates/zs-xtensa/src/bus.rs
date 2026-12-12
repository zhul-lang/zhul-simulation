//! Xtensa（ESP8266）存储器 + 第一批外设（UART0 / WDT / GPIO）。

use zs_core::error::{Fault, FaultKind, Result};

/// UART0 基址（zhul `alive.rs` 引用 SDK `esp8266-rtos-sdk-uart_register.h:24`）。
pub const UART0_BASE: u32 = 0x6000_0000;
/// WDT 基址（SDK `eagle_soc.h:161`）。
pub const WDT_BASE: u32 = 0x6000_0900;
/// GPIO 基址（TRM v1.7 Appendix 1，PDF p.107）。
pub const GPIO_BASE: u32 = 0x6000_0300;
/// **ESP32-S3（LX7）** 外设基址：GPIO（TRM p.408/p.507）、IO_MUX（p.408/p.498）。
pub const S3_GPIO_BASE: u32 = 0x6000_4000;
/// S3 的 IO_MUX 基址（写进去的值只做吸收，不建模电气）。
pub const S3_IOMUX_BASE: u32 = 0x6000_9000;
/// S3 的 `UART_STATUS_REG` 偏移（TRM 物理页 961：`TXFIFO_CNT` bits 25:16、`RXFIFO_CNT` bits 9:0）。
pub const UART_STATUS_OFFSET: u32 = 0x1C;

/// `GPIO_IN` 相对 GPIO 基址的偏移（`0x6000_0318`，TRM v1.7 Appendix 1，PDF p.107；
/// `GPIO_IN_DATA[15:0]` = "The input value when the GPIO pin is set as input."）。
pub const GPIO_IN_OFFSET: u32 = 0x18;

/// ESP32-S3 GPIO bank 寄存器偏移（`GpioFacts::esp32s3`，TRM p.507/p.496）。
pub const S3_REG_OUT0: u32 = 0x04;
pub const S3_REG_OUT_W1TS0: u32 = 0x08;
pub const S3_REG_OUT_W1TC0: u32 = 0x0C;
pub const S3_REG_OUT1: u32 = 0x10;
pub const S3_REG_OUT_W1TS1: u32 = 0x14;
pub const S3_REG_OUT_W1TC1: u32 = 0x18;
pub const S3_REG_IN0: u32 = 0x3C;
pub const S3_REG_IN1: u32 = 0x40;

/// 地址 → S3 GPIO 的 `(bank, 寄存器偏移)`；不在 S3 GPIO 段返回 `None`。
fn s3_gpio_reg(addr: u32) -> Option<(u8, u32)> {
    if !(S3_GPIO_BASE..S3_GPIO_BASE + 0x80).contains(&addr) {
        return None;
    }
    let off = addr - S3_GPIO_BASE;
    Some((if off >= S3_REG_OUT1 { 1 } else { 0 }, off))
}

/// ESP32-S3 数据 RAM 窗口：DRAM `0x3FC8_8000..0x3FD0_0000`、IRAM `0x4037_8000..0x403E_0000`
/// （TRM 内存映射表；HEX 只带代码段，栈与 `state` 落在这些窗口）。
fn is_s3_data_ram(addr: u32) -> bool {
    (0x3FC8_8000..0x3FD0_0000).contains(&addr) || (0x4037_8000..0x403E_0000).contains(&addr)
}

/// 引脚电平变化（GPIO_OUT 位）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PinChange {
    pub pin: u8,
    pub high: bool,
}

/// 存储器分段 + 第一批外设。
#[derive(Debug, Clone)]
pub struct Bus {
    /// 分段（基址 → 字节）；alive 程序只有 IRAM 一段（`0x4010_0000` 起）。
    pub segments: Vec<(u32, Vec<u8>)>,
    /// 未建模外设的 32 位寄存器镜像（只读回，不静默当内存）。
    pub regs: std::collections::BTreeMap<u32, u32>,
    /// 本步 UART0 已"发完"的字节。
    pub uart_tx: Vec<u8>,
    /// GPIO 输出锁存（`GPIO_OUT` 的低 16 位）。
    pub gpio_out: u32,
    /// 本步引脚变化。
    pub pin_events: Vec<PinChange>,
    /// S3 bank1（GPIO32..48）的输出锁存。
    pub gpio_out1: u32,
    /// S3 bank0/bank1 的输入读回值（外部电路写回）。
    pub gpio_in0: u32,
    /// S3 bank1 的输入读回值。
    pub gpio_in1: u32,
    /// S3 的**数据 RAM** 写入（DRAM `0x3FC8_8000..` / IRAM `0x4037_8000..`；HEX 不带 data 段，
    /// 启动垫片清 `state` 与栈都落在这里）。只做字节存储，不建模内存属性。
    pub s3_ram: std::collections::BTreeMap<u32, u8>,
    /// S3 UART0 的接收 FIFO（`console.read()` 用；容量按 128 B 记）。
    pub rx_fifo: std::collections::VecDeque<u8>,
    /// 外部电路写回的引脚电平（`GPIO_IN` 读回来用它合成；见 [`Bus::set_pin_readback`]）。
    pub pin_readback: std::collections::BTreeMap<u8, bool>,
    pub clock_hz: u32,
}

impl Bus {
    pub fn new(clock_hz: u32) -> Self {
        Self {
            segments: Vec::new(),
            regs: std::collections::BTreeMap::new(),
            uart_tx: Vec::new(),
            gpio_out: 0,
            pin_events: Vec::new(),
            s3_ram: std::collections::BTreeMap::new(),
            gpio_out1: 0,
            gpio_in0: 0,
            gpio_in1: 0,
            rx_fifo: std::collections::VecDeque::new(),
            pin_readback: std::collections::BTreeMap::new(),
            clock_hz,
        }
    }

    pub fn load_segments(&mut self, segments: &[(u32, Vec<u8>)]) -> Result<()> {
        for (addr, data) in segments {
            self.segments.push((*addr, data.clone()));
        }
        self.segments.sort_by_key(|(a, _)| *a);
        Ok(())
    }

    /// 最低装入地址（入口推导用）。
    pub fn lowest_segment(&self) -> Option<u32> {
        self.segments.first().map(|(a, _)| *a)
    }

    fn locate(&self, addr: u32) -> Option<(usize, usize)> {
        for (i, (base, data)) in self.segments.iter().enumerate() {
            if addr >= *base && (addr - *base) < data.len() as u32 {
                return Some((i, (addr - *base) as usize));
            }
        }
        None
    }

    /// 取一条 24 位指令（Xtensa 为小端；`op0` 在第一个字节的低半字节）。
    pub fn fetch_instr(&self, pc: u32) -> Option<u32> {
        let mut word = 0u32;
        for i in 0..3u32 {
            let (seg, off) = self.locate(pc + i)?;
            word |= u32::from(self.segments[seg].1[off]) << (8 * i);
        }
        Some(word)
    }

    pub fn read8(&self, addr: u32) -> Option<u8> {
        // S3 `console.read()`：读 `UART_FIFO_REG` 从 RX FIFO 出队一个字节（TRM p.928/p.947）。
        // 注意 `read8` 是 `&self`：用 `Cell` 太重，这里把出队做成"读出后由 run 循环清"不现实 ⇒
        // 改成在 `read8` 里从 `rx_fifo` 取队首（真正的弹出在 [`Bus::pop_uart_rx`]，由 CPU 的
        // L8UI 路径调用）。这样 `read8` 保持只读语义。
        if addr == UART0_BASE {
            return Some(self.rx_fifo.front().copied().unwrap_or(0));
        }
        if is_s3_data_ram(addr) {
            return Some(self.s3_ram.get(&addr).copied().unwrap_or(0));
        }
        let (seg, off) = self.locate(addr)?;
        Some(self.segments[seg].1[off])
    }

    /// 弹出 UART0 RX FIFO 的一个字节（S3 `console.read()` 的"读 FIFO 即出队"语义）。
    pub fn pop_uart_rx(&mut self) -> u8 {
        self.rx_fifo.pop_front().unwrap_or(0)
    }

    pub fn write8(&mut self, addr: u32, value: u8) -> Option<()> {
        // S3 `console.write()`：`s8i` 写 `UART_FIFO_REG` 推一个字节进 TX FIFO（TRM p.928）。
        if addr == UART0_BASE {
            self.uart_tx.push(value);
            return Some(());
        }
        // S3 数据 RAM 窗口（DRAM 0x3FC8_8000 起 512 KiB、IRAM 0x4037_8000 起 384 KiB）：
        // HEX 不带 data 段 ⇒ 启动垫片清 `state`、函数帧/栈都写到这里。
        if is_s3_data_ram(addr) {
            self.s3_ram.insert(addr, value);
            return Some(());
        }
        let (seg, off) = self.locate(addr)?;
        self.segments[seg].1[off] = value;
        Some(())
    }

    /// 32 位读：GPIO_OUT 有专门语义，其它外设段读寄存器镜像，普通段读内存。
    pub fn read32(&mut self, addr: u32) -> Result<u32> {
        if addr == GPIO_BASE {
            return Ok(self.gpio_out);
        }
        // `GPIO_IN`（`+0x18`，TRM v1.7 Appendix 1 p.107）：输入读回。**只有外部电路写回的位**
        // 才置 1，其余位为 0（本模型不建模上电默认电平/下拉；用例层只用被驱动的那一位）。
        if addr == GPIO_BASE + GPIO_IN_OFFSET {
            let mut v = 0u32;
            for (pin, high) in &self.pin_readback {
                if *high && *pin < 16 {
                    v |= 1 << pin;
                }
            }
            return Ok(v);
        }
        // **ESP32-S3 UART0 STATUS**：`TXFIFO_CNT` 恒 0（FIFO 空 ⇒ 固件的"等空间"立刻通过）、
        // `RXFIFO_CNT` 取接收队列长度（TRM p.961）。
        if addr == UART0_BASE + UART_STATUS_OFFSET {
            let tx: u32 = 0;
            let rx = (self.rx_fifo.len() as u32) & 0x3FF;
            return Ok((tx << 16) | rx);
        }
        // **ESP32-S3 GPIO bank 读**：OUT/输入寄存器（`GpioFacts::esp32s3` 的偏移）。
        if let Some((bank, off)) = s3_gpio_reg(addr) {
            let _ = bank;
            return Ok(match off {
                S3_REG_OUT0 => self.gpio_out,
                S3_REG_OUT1 => self.gpio_out1,
                S3_REG_IN0 => self.gpio_in0,
                S3_REG_IN1 => self.gpio_in1,
                _ => self.regs.get(&addr).copied().unwrap_or(0),
            });
        }
        if let Some(region) = self.peripheral_base(addr) {
            return Ok(self.regs.get(&region).copied().unwrap_or(0));
        }
        let mut v = 0u32;
        for i in 0..4 {
            let b = self.read8(addr + i).ok_or_else(|| {
                Fault::new(
                    FaultKind::Unmapped,
                    format!(
                        "Xtensa 读未映射地址 0x{addr:08X}（本模型分段只有 IRAM；外设只有 UART0/WDT/GPIO 段）"
                    ),
                )
            })?;
            v |= u32::from(b) << (8 * i);
        }
        Ok(v)
    }

    /// 32 位写：外设段有副作用，普通段写内存。
    pub fn write32(&mut self, addr: u32, value: u32) -> Result<()> {
        // UART0 FIFO：一次 32 位写 = **一个字节**（真板实测，见 zhul `alive.rs` 证据说明）。
        if addr == UART0_BASE {
            self.uart_tx.push((value & 0xFF) as u8);
            return Ok(());
        }
        // WDT：写 0 关看门狗（不建模计时）。
        if addr == WDT_BASE {
            self.regs.insert(WDT_BASE, value);
            return Ok(());
        }
        // **ESP32-S3 GPIO**：bank0/bank1 的 OUT_W1TS/OUT_W1TC/ENABLE_W1TS/IO_MUX 写（TRM p.507）。
        if let Some((bank, off)) = s3_gpio_reg(addr) {
            match off {
                S3_REG_OUT_W1TS0 | S3_REG_OUT_W1TS1 => {
                    if bank == 0 {
                        let changed = value & !self.gpio_out;
                        self.gpio_out |= value;
                        self.note_pins(changed, true);
                    } else {
                        let changed = value & !self.gpio_out1;
                        self.gpio_out1 |= value;
                        self.note_pins_bank1(changed, true);
                    }
                }
                S3_REG_OUT_W1TC0 | S3_REG_OUT_W1TC1 => {
                    if bank == 0 {
                        let changed = value & self.gpio_out;
                        self.gpio_out &= !value;
                        self.note_pins(changed, false);
                    } else {
                        let changed = value & self.gpio_out1;
                        self.gpio_out1 &= !value;
                        self.note_pins_bank1(changed, false);
                    }
                }
                _ => {
                    self.regs.insert(addr, value);
                }
            }
            return Ok(());
        }
        // IO_MUX（S3 0x6000_9000 起）：只吸收，不建模电气。
        if (S3_IOMUX_BASE..S3_IOMUX_BASE + 0x400).contains(&addr) {
            self.regs.insert(addr, value);
            return Ok(());
        }
        // GPIO：W1TS 置位 / W1TC 清位（读回程序用）。
        if addr == GPIO_BASE + 0x04 {
            let changed = value & !self.gpio_out;
            self.gpio_out |= value;
            self.note_pins(changed, true);
            return Ok(());
        }
        if addr == GPIO_BASE + 0x08 {
            let changed = value & self.gpio_out;
            self.gpio_out &= !value;
            self.note_pins(changed, false);
            return Ok(());
        }
        if let Some(region) = self.peripheral_base(addr) {
            self.regs.insert(region, value);
            return Ok(());
        }
        for i in 0..4u32 {
            let b = ((value >> (8 * i)) & 0xFF) as u8;
            if self.write8(addr + i, b).is_none() {
                return Err(Fault::new(
                    FaultKind::Unmapped,
                    format!("Xtensa 写未映射地址 0x{addr:08X}（本模型只有 IRAM 分段）"),
                ));
            }
        }
        Ok(())
    }

    /// 外设段归一（同一 4 KiB 段共用镜像键）。
    fn peripheral_base(&self, addr: u32) -> Option<u32> {
        if (UART0_BASE..UART0_BASE + 0x1000).contains(&addr) {
            Some(UART0_BASE)
        } else if (WDT_BASE..WDT_BASE + 0x1000).contains(&addr) {
            Some(WDT_BASE)
        } else if (GPIO_BASE..GPIO_BASE + 0x1000).contains(&addr) {
            Some(GPIO_BASE)
        } else {
            None
        }
    }

    fn note_pins(&mut self, mask: u32, high: bool) {
        for pin in 0..32u8 {
            if mask & (1u32 << pin) != 0 {
                self.pin_events.push(PinChange { pin, high });
            }
        }
    }

    fn note_pins_bank1(&mut self, mask: u32, high: bool) {
        for bit in 0..17u8 {
            if mask & (1u32 << bit) != 0 {
                self.pin_events.push(PinChange {
                    pin: 32 + bit,
                    high,
                });
            }
        }
    }

    pub fn take_uart_tx(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.uart_tx)
    }

    /// 外部电路写回引脚电平（输入读回；`GPIO_IN` 读回来用它合成）。
    pub fn set_pin_readback(&mut self, pin: u8, high: bool) {
        self.pin_readback.insert(pin, high);
    }

    pub fn take_pin_events(&mut self) -> Vec<PinChange> {
        std::mem::take(&mut self.pin_events)
    }
}
