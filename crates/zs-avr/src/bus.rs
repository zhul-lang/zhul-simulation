//! AVR 数据空间 + 第一批外设（GPIO / USART0）。
//!
//! **数据空间布局**（ATmega328P 数据手册 §7「Data Memory」+ §8「Register Summary」）：
//!
//! | 地址 | 内容 |
//! | --- | --- |
//! | `0x0000..=0x001F` | 通用寄存器 `r0..r31`（本模型由 CPU 持有，总线镜像同一块） |
//! | `0x0020..=0x005F` | I/O 寄存器（`IN`/`OUT` 的 0..=0x3F 加 0x20 偏移） |
//! | `0x0060..=0x00FF` | 扩展 I/O（`LDS`/`STS` 直接用绝对地址访问） |
//! | `0x0100..=0x08FF` | SRAM（2 KiB） |
//!
//! **第一批外设**：`PINB/C/D`+`DDRB/C/D`+`PORTB/C/D`（0x23..=0x2B）、
//! `USART0`（`UCSR0A=0xC0`、`UCSR0B=0xC1`、`UCSR0C=0xC2`、`UBRR0L=0xC4`、`UBRR0H=0xC5`、
//! `UDR0=0xC6`）、`SREG=0x5F`、`SPL/SPH=0x5D/0x5E`。寄存器事实见数据手册 §19（USART0，
//! 印刷 p.143-160）与 §14（I/O 端口，印刷 p.72-90）。

/// 端口字母（trace 用）：B/C/D ⇒ 1/2/3（`GpioChange` 的端口口径，与 STM32 的 `PB5` 一致）。
pub const PORT_B: u8 = 1;
pub const PORT_C: u8 = 2;
pub const PORT_D: u8 = 3;

/// 引脚电平变化（输出口）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PinChange {
    pub port: u8,
    pub pin: u8,
    pub high: bool,
}

/// 总线：FLASH + 数据空间 + 第一批外设。
#[derive(Debug, Clone)]
pub struct Bus {
    /// 程序存储器（字节寻址；AVR 的 PC 是**字**寻址，CPU 负责 ×2）。
    pub flash: Vec<u8>,
    /// 数据空间（0x0000..=0x0FFF：寄存器 + I/O + SRAM）。
    pub data: Vec<u8>,
    /// 本步发生的引脚变化。
    pub pin_events: Vec<PinChange>,
    /// 本步 UART0 已"发完"的字节。
    pub uart_tx: Vec<u8>,
    /// 外部世界发来的 UART0 接收字节（FIFO；固件读 `UDR0` 取走）。
    pub rx_queue: std::collections::VecDeque<u8>,
    /// 当前时钟（Hz），用于报告里的虚拟时间换算。
    pub clock_hz: u32,
    /// 外部电路写回的引脚电平（输入读回；本批只存值）。
    pub pin_readback: std::collections::BTreeMap<(u8, u8), bool>,
    /// Timer0 预分频余数累计（不足一个计数的周期）。
    pub t0_acc: u64,
    /// Timer1 预分频余数累计（不足一个计数的周期）。
    pub t1_acc: u64,
    /// Timer1 PWM 在 OC1A（PB1）上的最后输出电平（只在变化时发引脚事件）。
    pub t1_pin_level: bool,
    /// Timer0 PWM（OC0A=PD6 / OC0B=PD5）的引脚最后电平。
    pub t0_pin_level_a: bool,
    pub t0_pin_level_b: bool,
    /// Timer2（8 位 PWM）预分频余数与 OC2A（PB3）最后电平。
    pub t2_acc: u64,
    pub t2_pin_level: bool,
    /// **ADC 转换剩余周期**（`ADCSRA.ADSC` 置位后倒数；到 0 时写结果、清 ADSC、置 ADIF）。
    pub adc_remaining: u64,
    /// ADC 各通道的 10 位原始码（默认 768 ≈ 3.75 V @5 V 参考；用例可按需改）。
    pub adc_raw: [u16; 8],
}

impl Bus {
    pub fn new(clock_hz: u32) -> Self {
        Self {
            flash: vec![0xFF; 32 * 1024],
            data: vec![0; 0x1000],
            pin_events: Vec::new(),
            uart_tx: Vec::new(),
            rx_queue: std::collections::VecDeque::new(),
            clock_hz,
            pin_readback: std::collections::BTreeMap::new(),
            t0_acc: 0,
            t1_acc: 0,
            t1_pin_level: false,
            t0_pin_level_a: false,
            t0_pin_level_b: false,
            t2_acc: 0,
            t2_pin_level: false,
            adc_remaining: 0,
            adc_raw: [768; 8],
        }
    }

    /// 装载扁平分段（地址是**字节地址**，与 Intel HEX 的地址一致）。
    pub fn load_segments(&mut self, segments: &[(u32, Vec<u8>)]) -> zs_core::error::Result<()> {
        for (addr, data) in segments {
            let addr = *addr as usize;
            let end = addr + data.len();
            if end > self.flash.len() {
                return Err(zs_core::error::Fault::new(
                    zs_core::error::FaultKind::OutOfRange,
                    format!(
                        "AVR 镜像超出 FLASH：0x{addr:04X}..0x{end:04X}（FLASH 32 KiB）"
                    ),
                ));
            }
            self.flash[addr..end].copy_from_slice(data);
        }
        Ok(())
    }

    /// 读一条**指令字**（`pc` 是字地址）。
    pub fn fetch_word(&self, pc: u16) -> u16 {
        let a = (pc as usize) * 2;
        if a + 1 >= self.flash.len() {
            return 0x0000;
        }
        u16::from_le_bytes([self.flash[a], self.flash[a + 1]])
    }

    pub fn read_data(&mut self, addr: u16) -> u8 {
        let addr = addr as usize;
        // `PINB/PINC/PIND`（0x23/0x26/0x29）读的是**引脚实际电平**：外部电路写回的值优先，
        // 没有外部驱动时退回 PORT 锁存（本模型对纯输出场景的既有行为不变）。
        if let Some(port) = pin_port_of(addr) {
            let mut v = self.data[addr];
            for bit in 0..8u8 {
                if let Some(high) = self.pin_readback.get(&(port, bit)).copied() {
                    if high {
                        v |= 1 << bit;
                    } else {
                        v &= !(1 << bit);
                    }
                }
            }
            return v;
        }
        // 读 `UDR0` 收字节（§19.7.3 印刷 p.154：读 UDR0 清 RXC0）——验收点。
        if addr == 0xC6 {
            let b = self.rx_queue.pop_front().unwrap_or(0);
            if self.rx_queue.is_empty() {
                self.data[0xC0] &= !0x80; // RXC0 = 0
            }
            return b;
        }
        // `PINx` 读回端口引脚电平（本模型 = PORT 锁存；外部驱动暂不建模）。
        self.data[addr]
    }

    pub fn write_data(&mut self, addr: u16, value: u8) {
        let addr = addr as usize;
        if addr >= self.data.len() {
            return;
        }
        // `TIFR0`（0x35）是**写 1 清**的标志寄存器（§14.9.2 印刷 p.92）。
        if addr == 0x35 {
            self.data[0x35] &= !value;
            return;
        }
        // `UCSR0A`（0xC0）只有 MPCM0/U2X0 可写；RXC0/TXC0/UDRE0/FE0/DOR0/UPE0 是**只读状态位**
        // （§19.9.1 印刷 p.160）。整体覆盖会把 UDRE0 抹掉 ⇒ 固件永远等不到"可写"，卡死。
        if addr == 0xC0 {
            self.data[0xC0] = (self.data[0xC0] & 0xFC) | (value & 0x03);
            return;
        }
        // USART0：写 `UDR0` ⇒ 发一字节 + 置 UDRE0/TXC0（§19.7.1/19.7.2 印刷 p.152-153）。
        if addr == 0xC6 {
            self.uart_tx.push(value);
            self.data[0xC0] |= 0x20 | 0x40; // UDRE0 | TXC0
            self.data[addr] = value;
            return;
        }
        // GPIO：`PORTx` 位变化且 `DDRx` 对应位是输出 ⇒ 记引脚事件。
        if let Some((port, ddr_addr)) = port_of(addr) {
            let old = self.data[addr];
            self.data[addr] = value;
            let changed = old ^ value;
            if changed != 0 {
                let ddr = self.data[ddr_addr];
                for bit in 0..8u8 {
                    let mask = 1u8 << bit;
                    if changed & mask != 0 && ddr & mask != 0 {
                        self.pin_events.push(PinChange {
                            port,
                            pin: bit,
                            high: value & mask != 0,
                        });
                    }
                }
            }
            return;
        }
        self.data[addr] = value;
    }

    /// 原始写（不触发外设副作用）：PUSH 只用它写 SRAM。
    pub fn write_data_raw(&mut self, addr: u16, value: u8) {
        let a = addr as usize;
        if a < self.data.len() {
            self.data[a] = value;
        }
    }

    /// **Timer0**（普通模式 + Fast PWM）推进：`TCCR0B.CS02:0` 选分频（Table 14-9 p.87），
    /// `TCNT0(0x46)` 溢出时置 `TIFR0.TOV0(0x35.B0)`（§14.9.2 印刷 p.92，写 1 清）。
    ///
    /// `WGM0=3`（Fast PWM，TOP=0xFF）时**同时**驱动输出比较脚（§14.9.3 p.80）：
    /// 非反相（COM0A/COM0B=0b10）BOTTOM 置高、比较匹配清零；OC0A=PD6、OC0B=PD5。
    pub fn advance_timer0(&mut self, cycles: u64) {
        let cs = self.data[0x45] & 0x07; // TCCR0B
        let presc: u64 = match cs {
            1 => 1,
            2 => 8,
            3 => 64,
            4 => 256,
            5 => 1024,
            _ => return, // 0 = 停止；6/7 = 外部时钟（zhul 不发射）
        };
        self.t0_acc += cycles;
        let ticks = self.t0_acc / presc;
        self.t0_acc %= presc;
        if ticks == 0 {
            return;
        }
        // Fast PWM（WGM=3）：逐拍驱动 OC0A/OC0B。
        let tccr0a = self.data[0x44];
        let fast_pwm = (tccr0a & 0x03) == 0x03;
        if fast_pwm {
            let mut tcnt = self.data[0x46];
            let ocr_a = self.data[0x47];
            let ocr_b = self.data[0x48];
            let com_a = (tccr0a & 0xC0) == 0x80;
            let com_b = (tccr0a & 0x30) == 0x20;
            for _ in 0..ticks {
                if tcnt == 0 {
                    if com_a {
                        self.set_oc0(6, true);
                    }
                    if com_b {
                        self.set_oc0(5, true);
                    }
                }
                if com_a && tcnt == ocr_a {
                    self.set_oc0(6, false);
                }
                if com_b && tcnt == ocr_b {
                    self.set_oc0(5, false);
                }
                tcnt = tcnt.wrapping_add(1);
            }
            self.data[0x46] = tcnt;
            if ticks > 0 {
                self.data[0x35] |= 0x01; // 溢出（每 256 拍至少一次；中断模式用它的上界判据）
            }
            return;
        }
        let total = u64::from(self.data[0x46]) + ticks; // TCNT0
        if total >= 256 {
            self.data[0x35] |= 0x01; // TIFR0.TOV0
        }
        self.data[0x46] = (total & 0xFF) as u8;
    }

    /// OC0A/OC0B（PD6/PD5）电平变化 ⇒ 记引脚事件（DDRD 对应位必须是输出）。
    fn set_oc0(&mut self, pin: u8, high: bool) {
        let level = if pin == 6 {
            &mut self.t0_pin_level_a
        } else {
            &mut self.t0_pin_level_b
        };
        if *level == high {
            return;
        }
        *level = high;
        let ddr = self.data[0x2A]; // DDRD
        if ddr & (1 << pin) != 0 {
            self.pin_events.push(PinChange {
                port: PORT_D,
                pin,
                high,
            });
        }
    }

    /// **Timer1 Fast PWM（WGM13:0 = 14，TOP = ICR1）→ OC1A（PB1）**（§15.9.3 p.101-102）。
    ///
    /// 只建模 **非反相（COM1A=0b10）**：BOTTOM 置高、比较匹配清零。`zhul` 的 AVR 后端发的是
    /// 这一种（`zl-cgen-avr` 的 `Pwm` 初始化：`TCCR1A=0x02` → 运行期 `TCCR1A=0x82`、
    /// `TCCR1B=0x18|CS`、`ICR1=TOP`、`OCR1A=high−1`）。其它 COM/WGM 组合不静默：本模型不输出
    /// 波形（等于"没建模"），用例层的期望波形只在上述组合下成立。
    pub fn advance_timer1(&mut self, cycles: u64) {
        if std::env::var("ZS_PWMDBG").is_ok() {
            eprintln!(
                "PWMDBG top tccr1a={:02X} tccr1b={:02X} ddrb={:02X} data80..90={:02X?}",
                self.data[0x80],
                self.data[0x81],
                self.data[0x24],
                &self.data[0x80..0x8C]
            );
        }
        let tccr1a = self.data[0x80];
        let tccr1b = self.data[0x81];
        let cs = tccr1b & 0x07;
        let presc: u64 = match cs {
            1 => 1,
            2 => 8,
            3 => 64,
            4 => 256,
            5 => 1024,
            _ => return, // 0 = 停止；6/7 = 外部时钟（zhul 不发射）
        };
        // WGM13:0 = 14：TCCR1A[1:0]=0b10 且 TCCR1B[4:3]=0b11。
        let wgm_fast14 = (tccr1a & 0x03) == 0x02 && (tccr1b & 0x18) == 0x18;
        if !wgm_fast14 {
            return;
        }
        let non_inverting = (tccr1a & 0xC0) == 0x80;
        if !non_inverting {
            return;
        }
        if std::env::var("ZS_PWMDBG").is_ok() {
            eprintln!("PWMDBG tccr1a={:02X} tccr1b={:02X} ddrb={:02X} icr={:02X}{:02X} ocr={:02X}{:02X}",
                tccr1a, tccr1b, self.data[0x24], self.data[0x87], self.data[0x86], self.data[0x89], self.data[0x88]);
        }
        let top = u16::from(self.data[0x86]) | (u16::from(self.data[0x87]) << 8);
        let ocr = u16::from(self.data[0x88]) | (u16::from(self.data[0x89]) << 8);
        let mut tcnt = u16::from(self.data[0x84]) | (u16::from(self.data[0x85]) << 8);
        if top == 0 {
            return;
        }
        self.t1_acc += cycles;
        let ticks = self.t1_acc / presc;
        self.t1_acc %= presc;
        for _ in 0..ticks {
            // 先判断 BOTTOM（置高）再比较匹配（清零）：同一拍 BOTTOM 优先，与手册的
            // "BOTTOM 置位、比较匹配清零"一致。
            if tcnt == 0 {
                self.set_oc1a(true);
            }
            if tcnt == ocr {
                self.set_oc1a(false);
            }
            if tcnt >= top {
                tcnt = 0;
            } else {
                tcnt += 1;
            }
        }
        self.data[0x84] = (tcnt & 0xFF) as u8;
        self.data[0x85] = (tcnt >> 8) as u8;
    }

    /// OC1A（PB1）电平变化 ⇒ 记引脚事件（DDRB.PB1 必须是输出）。
    fn set_oc1a(&mut self, high: bool) {
        if self.t1_pin_level == high {
            return;
        }
        self.t1_pin_level = high;
        let ddr = self.data[0x24]; // DDRB
        if ddr & 0x02 != 0 {
            self.pin_events.push(PinChange {
                port: PORT_B,
                pin: 1,
                high,
            });
        }
    }

    /// **Timer2 Fast PWM（WGM=3，TOP=0xFF）→ OC2A（PB3）**（ATmega328P §17.7.3 p.122）。
    ///
    /// 只建模**非反相（COM2A=0b10）**：BOTTOM 置高、比较匹配清零；`zhul` 的 AVR `Pwm` 在
    /// Timer2 上发射的就是这一种（`TCCR2A=0x03` → 运行期 `0x83`、`TCCR2B=CS`、`OCR2A=high−1`）。
    /// 寄存器：`TCCR2A=0xB0`、`TCCR2B=0xB1`、`TCNT2=0xB2`、`OCR2A=0xB3`（TRM §17.11.1 p.127）。
    pub fn advance_timer2(&mut self, cycles: u64) {
        let tccr2a = self.data[0xB0];
        let tccr2b = self.data[0xB1];
        let cs = tccr2b & 0x07;
        let presc: u64 = match cs {
            1 => 1,
            2 => 8,
            3 => 32,
            4 => 64,
            5 => 128,
            6 => 256,
            7 => 1024,
            _ => return,
        };
        // WGM=3（Fast PWM，TOP=0xFF）：TCCR2A[1:0]=0b11 且 TCCR2B.WGM22=0。
        if (tccr2a & 0x03) != 0x03 || (tccr2b & 0x08) != 0 {
            return;
        }
        if (tccr2a & 0xC0) != 0x80 {
            return;
        }
        let ocr = self.data[0xB3];
        let mut tcnt = self.data[0xB2];
        self.t2_acc += cycles;
        let ticks = self.t2_acc / presc;
        self.t2_acc %= presc;
        for _ in 0..ticks {
            if tcnt == 0 {
                self.set_oc2a(true);
            }
            if tcnt == ocr {
                self.set_oc2a(false);
            }
            tcnt = tcnt.wrapping_add(1); // 8 位：0xFF → 0x00 即 BOTTOM
        }
        self.data[0xB2] = tcnt;
    }

    /// OC2A（PB3）电平变化 ⇒ 记引脚事件（DDRB.PB3 必须是输出）。
    fn set_oc2a(&mut self, high: bool) {
        if self.t2_pin_level == high {
            return;
        }
        self.t2_pin_level = high;
        let ddr = self.data[0x24]; // DDRB
        if ddr & 0x08 != 0 {
            self.pin_events.push(PinChange {
                port: PORT_B,
                pin: 3,
                high,
            });
        }
    }

    /// **ADC 推进**：`ADCSRA(0x7A)` 的 `ADSC(B6)` 置位 ⇒ 转换中；`ADPS(B2:0)` 选分频
    /// （§23.5.2 p.211、Table 23-5 p.212）。13 个 ADC 时钟一次转换的近似（仿真级）。
    /// 完成后把 `ADC`（10 位，`ADMUX.B3:0` 选通道）写进 `ADCL(0x78)/ADCH(0x79)`，
    /// 清 `ADSC`、置 `ADIF(B4)`（真机：ADIF 在结果写入后置位，§23.5.2 p.210）。
    pub fn advance_adc(&mut self, cycles: u64) {
        let adcsra = self.data[0x7A];
        if adcsra & 0x40 == 0 {
            // ADSC 没置位：没有转换在跑
            self.adc_remaining = 0;
            return;
        }
        if self.adc_remaining == 0 {
            // 刚置位 ADSC：按 ADPS 分频算 13 个 ADC 时钟（1 ADC 时钟 = 分频后的 CPU 周期）。
            let div: u64 = match adcsra & 0x07 {
                0 | 1 => 2,
                2 => 4,
                3 => 8,
                4 => 16,
                5 => 32,
                6 => 64,
                _ => 128,
            };
            self.adc_remaining = 13 * div;
        }
        if self.adc_remaining > cycles {
            self.adc_remaining -= cycles;
            return;
        }
        self.adc_remaining = 0;
        let ch = (self.data[0x7C] & 0x0F) as usize;
        let raw = self.adc_raw.get(ch).copied().unwrap_or(0) & 0x03FF;
        self.data[0x78] = (raw & 0xFF) as u8; // ADCL
        self.data[0x79] = (raw >> 8) as u8; // ADCH
        // ADSC 清 0、ADIF 置 1（ADEN/ADPS 等配置位保持）
        self.data[0x7A] = (self.data[0x7A] & !0x40) | 0x10;
    }

    /// Timer0 溢出中断是否"使能且挂起"：`TIMSK0.TOIE0(0x6E.B0)` + `TIFR0.TOV0(0x35.B0)`。
    pub fn timer0_pending(&self) -> bool {
        self.data[0x35] & 0x01 != 0 && self.data[0x6E] & 0x01 != 0
    }

    /// 响应中断：硬件清 `TOV0`。
    pub fn clear_timer0_flag(&mut self) {
        self.data[0x35] &= !0x01;
    }

    /// 外部电路写回引脚电平（`PINx` 输入；本批只存值，读 `PINx` 仍取 PORT 锁存）。
    pub fn set_pin_readback(&mut self, port: u8, pin: u8, high: bool) {
        self.pin_readback.insert((port, pin), high);
    }

    /// 置 RXC0 并把字节放进接收队列（外部世界发来一个字节）。
    pub fn push_rx(&mut self, bytes: &[u8]) {
        self.rx_queue.extend(bytes.iter().copied());
        if !self.rx_queue.is_empty() {
            self.data[0xC0] |= 0x80; // RXC0
        }
    }

    pub fn take_pin_events(&mut self) -> Vec<PinChange> {
        std::mem::take(&mut self.pin_events)
    }

    pub fn take_uart_tx(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.uart_tx)
    }
}

/// `PINx` 数据地址 → 端口字母编号。
fn pin_port_of(addr: usize) -> Option<u8> {
    match addr {
        0x23 => Some(PORT_B),
        0x26 => Some(PORT_C),
        0x29 => Some(PORT_D),
        _ => None,
    }
}

/// `PORTx` 数据地址 → `(端口字母编号, 对应 DDRx 地址)`。
fn port_of(addr: usize) -> Option<(u8, usize)> {
    match addr {
        0x25 => Some((PORT_B, 0x24)), // PORTB
        0x28 => Some((PORT_C, 0x27)), // PORTC
        0x2B => Some((PORT_D, 0x2A)), // PORTD
        _ => None,
    }
}
