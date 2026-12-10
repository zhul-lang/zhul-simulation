//! 8051 的地址空间与总线：CODE / IRAM / SFR（DATA 0x80..0xFF）/ XDATA / STC8H XFR 块。
//!
//! 关键约定：
//! - `direct` 数组同时承担 **DATA 0x00..0x7F** 与 **SFR 0x80..0xFF**（8051 直接寻址本就是一维 256 字节）；
//! - `iram_hi` 是 **间接寻址** `@Ri` 访问 0x80..0xFF 时的 256 B IRAM 高半区（STC8H 有 256 B IRAM；
//!   经典 8051 只有 128 B，这里按 STC8H 建模，见芯片包 `ram_len = 256`）；
//! - **XFR 门控**：STC8H 的扩展 SFR 在 `FEC0H` 段，访问前必须 `P_SW2.B7 = EAXFR = 1`
//!   （上电默认 0）——与真机一致，未开就访问 ⇒ `E-Y1011`，不静默。
//! - **引脚事件**：写端口（或对端口位做 `CPL/CLR/SETB`）后按位比较输出锁存，变化才记一条事件。

use std::collections::BTreeMap;

use zs_core::error::{Fault, FaultKind, Result};

/// CODE 空间（64 KiB）。
pub const CODE_LEN: usize = 0x1_0000;
/// STC8H8K64U 内部 RAM（256 B）。
pub const IRAM_LEN: usize = 0x100;
/// 内部扩展 RAM XDATA（8192 B）。
pub const XDATA_LEN: usize = 0x2000;
/// XFR（扩展 SFR）块的起点：STC8H 的 `FEC0H` 段。
pub const XFR_START: u16 = 0xFE00;

/// 端口地址 → 端口号（P0..P7；STC8H：P0=80H/P1=90H/P2=A0H/P3=B0H/P4=C0H/P5=C8H/P6=E8H/P7=F8H）。
fn port_index(addr: u8) -> Option<usize> {
    match addr {
        0x80 => Some(0),
        0x90 => Some(1),
        0xA0 => Some(2),
        0xB0 => Some(3),
        0xC0 => Some(4),
        0xC8 => Some(5),
        0xE8 => Some(6),
        0xF8 => Some(7),
        _ => None,
    }
}

/// 一次引脚变化（输出锁存层面的电平，不是电气求解后的电压）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PinChange {
    pub port: u8,
    pub bit: u8,
    pub high: bool,
}

/// 一次 XFR 写（寄存器地址 + 值；供上层解释成 PWM/UART 等语义）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct XfrWrite {
    pub addr: u16,
    pub value: u8,
}

/// 8051 总线 + 存储器。
#[derive(Debug, Clone)]
pub struct Bus {
    pub code: Vec<u8>,
    /// DATA + SFR（0x00..0xFF 直接寻址空间）。
    pub direct: [u8; 256],
    /// 间接寻址的高半区（0x80..0xFF）。
    pub iram_hi: [u8; 128],
    pub xdata: Vec<u8>,
    pub xfr: BTreeMap<u16, u8>,
    /// 镜像装载到的最高地址 + 1（取指越界判 `E-Y1010`，不把未装载的 00 当 NOP）。
    pub code_end: u16,
    /// P0..P7 输出锁存（与 `direct[0x80..]` 同步；事件比较用）。
    pub port_latch: [u8; 8],
    /// 本步产生的引脚变化（由 run 循环取走）。
    pub pin_events: Vec<PinChange>,
    /// 本步产生的 XFR 写（由 run 循环取走）。
    pub xfr_writes: Vec<XfrWrite>,
    /// 数据指针 `DPTR`（SFR 82H/83H 的合成视图）。
    pub dptr: u16,
    /// **接收** SBUF（与发送共地址 99H，但物理上两个寄存器：写 = 发，读 = 收）。
    pub sbuf_rx: u8,
    /// 接收侧是否"已投递但还没被读走"。中断 ISR 会**先清 RI 再读 SBUF**，
    /// 若只看 RI 就会在 CLR RI 之后立刻投递下一个字节、覆盖还没读的 sbuf_rx
    /// （2026-11-16：UART 接收中断联调发现）。
    pub sbuf_pending: bool,
    /// 本步固件是否读过 `SCON(98H)`（=在轮询/读取接收状态）。`Cell`：`read_direct` 是 `&self`。
    pub scon_read: std::cell::Cell<bool>,
    /// UART1 接收队列（外部世界发来的字节，待 `service_uart_rx` 装进 `SBUF`）。
    pub rx_queue: std::collections::VecDeque<u8>,
    /// 外部电路写回的引脚电平（`(port, bit) → high`）。
    pub pin_readback: std::collections::BTreeMap<(u8, u8), bool>,
    /// 本步指令是否通过**直接寻址/位操作**写过 `ACC`(E0H) / `PSW`(D0H) 的 SFR 影子
    /// （`POP ACC`、`CLR PSW.3`…）。CPU 在指令结束时据此决定"以影子为准"还是"以寄存器为准"。
    pub sfr_wrote_acc: bool,
    pub sfr_wrote_psw: bool,
    /// 本步 UART1 已"发完"的字节（写 `SBUF` 入队；`TI` 在**一个字节时间之后**才置起，
    /// 见 [`Bus::tick_uart_tx`]）。
    pub uart_tx: Vec<u8>,
    /// **发送完成时刻**（周期数）：写 `SBUF` 后要等满一个字节时间才置 `TI`。
    ///
    /// 真机：`TI` 在**停止位发完**时置位（§16.3.1 p.551）。模型原来"写 SBUF 立即置 TI"，
    /// 于是 `tx_interrupt` 产物的 ISR 会在主循环把后续字节入环**之前**就进场、看到空环就收尾
    /// ⇒ 只发出两个字节（2026-11-17 联调定位，docs/20 D-2026-11-17-01）。
    pub tx_done_at: Option<u64>,
    /// 当前虚拟周期（由 run 循环每步写入）。
    pub now_cycles: u64,
    /// 系统时钟（Hz，来自 `Config::clock_hz`；算字节时间用）。
    pub clock_hz: u32,
}

impl Default for Bus {
    fn default() -> Self {
        Self::new()
    }
}

impl Bus {
    pub fn new() -> Self {
        Self {
            code: vec![0; CODE_LEN],
            iram_hi: [0; 128],
            xdata: vec![0; XDATA_LEN],
            xfr: BTreeMap::new(),
            code_end: 0,
            // **复位值 = 0xFF**：STC8H 的 P0..P7 口锁存器上电全 1（手册 §11.1「端口上电为
            // 准双向口、锁存器为 1」）。写成 0 会让固件第一次 `CPL Px.y` 从 0 开始，
            // 仿真看不出"上电即高"这个真板事实（2026-11-16 联调发现）。
            port_latch: [0xFF; 8],
            // 同上：端口 SFR 的**影子字节**也必须是 0xFF，否则 `write_direct` 的
            // "值没变就早退" 会让固件第一次写 0（`CLR P3.4`）被吞掉、不产生引脚事件。
            direct: {
                let mut d = [0u8; 256];
                for a in [0x80u8, 0x90, 0xA0, 0xB0, 0xC0, 0xC8, 0xE8, 0xF8] {
                    d[a as usize] = 0xFF;
                }
                d
            },
            pin_events: Vec::new(),
            xfr_writes: Vec::new(),
            dptr: 0,
            sbuf_rx: 0,
            sbuf_pending: false,
            scon_read: std::cell::Cell::new(false),
            rx_queue: std::collections::VecDeque::new(),
            pin_readback: std::collections::BTreeMap::new(),
            sfr_wrote_acc: false,
            sfr_wrote_psw: false,
            uart_tx: Vec::new(),
            tx_done_at: None,
            now_cycles: 0,
            clock_hz: 24_000_000,
        }
    }

    /// 装入镜像段（地址 + 字节）。越出 CODE 空间 ⇒ `E-Y1005`。
    pub fn load_segments(&mut self, segments: &[(u32, Vec<u8>)]) -> Result<()> {
        for (addr, data) in segments {
            let start = *addr as usize;
            let end = start
                .checked_add(data.len())
                .ok_or_else(|| Fault::new(FaultKind::OutOfRange, "镜像段地址溢出"))?;
            if end > CODE_LEN {
                return Err(Fault::new(
                    FaultKind::OutOfRange,
                    format!("镜像段 0x{start:04X}..0x{end:04X} 超出 8051 的 64 KiB CODE 空间"),
                )
                .field("segment", format!("0x{start:04X}+{}", data.len())));
            }
            self.code[start..end].copy_from_slice(data);
            self.code_end = self.code_end.max(end as u16);
        }
        Ok(())
    }

    /// 取指（CODE 空间；越界 ⇒ `E-Y1010`）。
    pub fn fetch(&self, pc: u16) -> Result<u8> {
        if pc >= self.code_end {
            return Err(Fault::new(
                FaultKind::Unmapped,
                format!("取指越界：PC=0x{pc:04X}，已装载代码只到 0x{:04X}", self.code_end),
            )
            .field("pc", format!("0x{pc:04X}"))
            .field("code_end", format!("0x{:04X}", self.code_end)));
        }
        Ok(self.code[pc as usize])
    }

    /// 直接寻址读。
    pub fn read_direct(&self, addr: u8) -> u8 {
        // **端口读回**：`Pn` 位被外部电路驱动时，读引脚应读到外部电平（输入读回闭环）。
        // 没有外部驱动的位退回输出锁存（纯输出场景行为不变）。
        if let Some(port) = port_index(addr) {
            let mut v = self.direct[addr as usize];
            for bit in 0..8u8 {
                if let Some(high) = self.pin_readback.get(&(port as u8, bit)).copied() {
                    if high {
                        v |= 1 << bit;
                    } else {
                        v &= !(1 << bit);
                    }
                }
            }
            // `scon_read` 语义只对 SCON(98H) 有意义，端口读不影响它。
            return v;
        }
        // DPL/DPH（82H/83H）是 **DPTR 的低/高字节**：直接寻址读写必须映射到同一个 DPTR，
        // 否则 `MOV DPL,A` 与 `MOVX @DPTR` 会各说各话（2026-11-16：UART 接收中断的
        // 环形缓冲写发现——两个字节都写进了 XDATA[0]）。
        match addr {
            0x82 => return (self.dptr & 0xFF) as u8,
            0x83 => return (self.dptr >> 8) as u8,
            _ => {}
        }
        // 固件"在等/在读串口状态"才会让新字节到达：否则初始化阶段写 SCON 清 RI 之后
        // 预装的下一个字节会**把前一个还没读的字节挤掉**（2026-11-16 联调发现）。
        if addr == 0x98 {
            self.scon_read.set(true);
        }
        self.direct[addr as usize]
    }

    /// 读 `SBUF(99H)` 会清 `SCON.RI(98H.B0)`（§16.3.1 p.551：RI 由软件清）。
    /// 固件的 `match console.read()` 就是「`JNB RI` → `MOV A,SBUF` → 软件清 RI」这条路径。
    pub fn read_sbuf(&mut self) -> u8 {
        let v = self.sbuf_rx;
        self.direct[0x98] &= !0x01;
        self.sbuf_pending = false;
        v
    }

    /// 接收方向：接收队列里有字节且 `RI==0` ⇒ 装进 `SBUF` 并置 `RI`（模拟"收到一个字节"）。
    /// 每次指令边界调用；不建模波特率/逐位时序，也不建模中断（RI 走轮询，与 zhul 的
    /// `console.read()` 一致；UART 接收中断另见 docs/25 M11 的待办）。
    /// 接收投递（轮询路径）：固件**读过 SCON**（`JNB RI` 等）才投；标记消费掉。
    pub fn service_uart_rx_polled(&mut self) {
        if !self.scon_read.replace(false) {
            return;
        }
        self.deliver_uart_rx();
    }

    /// 接收投递（**中断**路径）：`REN` + `IE.ES` 都开、且当前不在 ISR 里时投递
    /// （真机上字节要走完一帧才到，仿真里用"ISR 期间不投递"近似，见 run 循环注释）。
    pub fn service_uart_rx_irq(&mut self) {
        let ren = self.direct[0x98] & 0x10 != 0;
        let es = self.direct[0xA8] & 0x10 != 0;
        if !ren || !es {
            return;
        }
        self.deliver_uart_rx();
    }

    fn deliver_uart_rx(&mut self) {
        if self.direct[0x98] & 0x01 != 0 || self.sbuf_pending {
            return; // 上一个字节还没被取走
        }
        if let Some(b) = self.rx_queue.pop_front() {
            self.sbuf_rx = b;
            self.sbuf_pending = true;
            self.direct[0x98] |= 0x01;
        }
    }

    /// 往接收队列塞字节（仿真侧的"外部世界往串口发数据"）。
    pub fn push_uart_rx(&mut self, bytes: &[u8]) {
        self.rx_queue.extend(bytes.iter().copied());
    }

    /// 直接寻址写：端口类地址要同步输出锁存并记引脚事件。
    pub fn write_direct(&mut self, addr: u8, value: u8) {
        // **SBUF 写必须先处理**：连续发两个相同字节（如 "66" 的两个 '6'）时，
        // "值没变就早退"会把第二个字节吞掉、也不置 TI（固件白等一轮超时）。
        if addr == 0x99 {
            self.uart_tx.push(value);
            self.direct[0x99] = value; // 仅"最后写过的 TX 字节"，读 SBUF 走 sbuf_rx
            // **TI 不立刻置位**：一个字节时间 = 10 bit，`baud` 由 TH1 反推（zhul 的 1T 公式
            // `baud = 2×SYSclk/(32×(256−reload))` ⇒ 字节周期 = 160×(256−TH1)）。
            // 真机上 TI 在停止位发完才置位（§16.3.1 p.551）；立即置位会让 `tx_interrupt`
            // 产物的 ISR 在主循环入环之前进场、看到空环就收尾（docs/20 D-2026-11-17-01）。
            self.tx_done_at = Some(self.now_cycles + u64::from(self.tx_byte_cycles()));
        }
        // **DPL/DPH（82H/83H）先同步 `dptr`**：影子字节可能与 `dptr` 不一致
        // （`MOV DPTR,#imm16` 直接写 `dptr`，不经过这里），若用"值没变就早退"会
        // 把 `MOV DPL,A` 吞掉 ⇒ `MOVX @DPTR` 用旧指针（2026-11-17：tx_interrupt 的
        // 发送环读到 [00] 而不是 [07]，见 docs/20 D-2026-11-17-01 的同一片联调）。
        if addr == 0x82 {
            self.direct[0x82] = value;
            self.dptr = (self.dptr & 0xFF00) | u16::from(value);
            return;
        }
        if addr == 0x83 {
            self.direct[0x83] = value;
            self.dptr = (self.dptr & 0x00FF) | (u16::from(value) << 8);
            return;
        }
        let old = self.direct[addr as usize];
        if old == value {
            self.direct[addr as usize] = value;
            return;
        }
        self.direct[addr as usize] = value;
        match addr {
            0xE0 => self.sfr_wrote_acc = true,
            0xD0 => self.sfr_wrote_psw = true,
            _ => {}
        }
        if let Some(port) = port_index(addr) {
            let changed = old ^ value;
            for bit in 0..8u8 {
                if changed & (1 << bit) != 0 {
                    self.port_latch[port] =
                        (self.port_latch[port] & !(1 << bit)) | (value & (1 << bit));
                    self.pin_events.push(PinChange {
                        port: port as u8,
                        bit,
                        high: value & (1 << bit) != 0,
                    });
                }
            }
        }
    }

    /// 间接寻址读 `@Ri`（0x00..0x7F → DATA；0x80..0xFF → IRAM 高半区）。
    pub fn read_indirect(&self, ri: u8) -> u8 {
        if ri < 0x80 {
            self.direct[ri as usize]
        } else {
            self.iram_hi[(ri - 0x80) as usize]
        }
    }

    /// 间接寻址写 `@Ri`。
    pub fn write_indirect(&mut self, ri: u8, value: u8) {
        if ri < 0x80 {
            self.write_direct(ri, value);
        } else {
            self.iram_hi[(ri - 0x80) as usize] = value;
        }
    }

    /// 位地址 → (字节地址, 位掩码)。0x00..0x7F = 0x20..0x2F 的位区；0x80..0xFF = SFR 位区。
    fn bit_target(bit_addr: u8) -> (u8, u8) {
        if bit_addr < 0x80 {
            (0x20 + (bit_addr >> 3), 1 << (bit_addr & 7))
        } else {
            (bit_addr & 0xF8, 1 << (bit_addr & 7))
        }
    }

    pub fn read_bit(&self, bit_addr: u8) -> bool {
        let (byte, mask) = Self::bit_target(bit_addr);
        self.read_direct(byte) & mask != 0
    }

    pub fn write_bit(&mut self, bit_addr: u8, high: bool) {
        let (byte, mask) = Self::bit_target(bit_addr);
        let old = self.read_direct(byte);
        let new = if high { old | mask } else { old & !mask };
        self.write_direct(byte, new);
    }

    /// `EAXFR`（`P_SW2 = BAH` 的 B7）是否已置位。
    pub fn eaxfr(&self) -> bool {
        self.direct[0xBA] & 0x80 != 0
    }

    /// `MOVX A,@DPTR`：XDATA（0x0000..0x1FFF）或 XFR（`FEC0H` 段，需 EAXFR）。
    pub fn movx_read(&mut self, addr: u16) -> Result<u8> {
        if addr >= XFR_START {
            if !self.eaxfr() {
                return Err(Fault::new(
                    FaultKind::Peripheral,
                    format!("XFR 读 0x{addr:04X} 前必须置 EAXFR（P_SW2.B7）"),
                )
                .field("addr", format!("0x{addr:04X}"))
                .field("P_SW2", format!("0x{:02X}", self.direct[0xBA])));
            }
            Ok(self.xfr.get(&addr).copied().unwrap_or(0))
        } else if (addr as usize) < XDATA_LEN {
            Ok(self.xdata[addr as usize])
        } else {
            Err(Fault::new(
                FaultKind::Unmapped,
                format!("MOVX 读未映射地址 0x{addr:04X}（XDATA 只到 0x1FFF，XFR 从 0xFE00）"),
            )
            .field("addr", format!("0x{addr:04X}")))
        }
    }

    /// `MOVX @DPTR,A`：与读同一套解析；XFR 写会记录事件供外设模型消费。
    pub fn movx_write(&mut self, addr: u16, value: u8) -> Result<()> {
        if addr >= XFR_START {
            if !self.eaxfr() {
                return Err(Fault::new(
                    FaultKind::Peripheral,
                    format!("XFR 写 0x{addr:04X} 前必须置 EAXFR（P_SW2.B7）"),
                )
                .field("addr", format!("0x{addr:04X}"))
                .field("P_SW2", format!("0x{:02X}", self.direct[0xBA])));
            }
            self.xfr.insert(addr, value);
            self.xfr_writes.push(XfrWrite { addr, value });
            Ok(())
        } else if (addr as usize) < XDATA_LEN {
            self.xdata[addr as usize] = value;
            Ok(())
        } else {
            Err(Fault::new(
                FaultKind::Unmapped,
                format!("MOVX 写未映射地址 0x{addr:04X}（XDATA 只到 0x1FFF，XFR 从 0xFE00）"),
            )
            .field("addr", format!("0x{addr:04X}")))
        }
    }

    /// 取走本步的引脚事件。
    /// 外部电路写回引脚电平（8051 准双向口：读 `Pn` 时读到的是引脚真实电平）。
    ///
    /// **本批只存值**：读 `Pn` 仍取输出锁存（STC8H 读-改-写语义），因为 `read_direct`
    /// 无法区分"读锁存"与"读引脚"；等 8051 的读回语义单独立项时再接进来。
    pub fn set_pin_readback(&mut self, port: u8, bit: u8, high: bool) {
        self.pin_readback.insert((port, bit), high);
    }

    pub fn take_pin_events(&mut self) -> Vec<PinChange> {
        std::mem::take(&mut self.pin_events)
    }

    /// 取走本步的 XFR 写事件。
    pub fn take_xfr_writes(&mut self) -> Vec<XfrWrite> {
        std::mem::take(&mut self.xfr_writes)
    }

    /// 取走本步 UART1 发送的字节。
    /// 一个 UART1 字节占多少周期（10 bit）。`TH1` 是模式 2 的自动重装值。
    pub fn tx_byte_cycles(&self) -> u32 {
        let th1 = self.direct[0x8D] as u32;
        let reload = 256u32.wrapping_sub(th1) & 0xFF;
        let reload = if reload == 0 { 1 } else { reload };
        160 * reload
    }

    /// 每步调用：到了"发送完成"时刻就置 `TI`（§16.3.1 p.551：TI 在停止位发完时置位）。
    pub fn tick_uart_tx(&mut self) {
        if let Some(done) = self.tx_done_at {
            if self.now_cycles >= done {
                self.direct[0x98] |= 0x02; // TI=1
                self.tx_done_at = None;
            }
        }
    }

    pub fn take_uart_tx(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.uart_tx)
    }
}
