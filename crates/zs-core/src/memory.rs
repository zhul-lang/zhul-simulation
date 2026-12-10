//! 存储器模型：稀疏页 + 区域权限 + 栈上界跟踪。
//!
//! 设计依据：[`docs/03-执行内核与镜像加载.md`](../../../docs/03-执行内核与镜像加载.md)§5。
//!
//! 为什么用稀疏页而不是 `Vec`：F103 只有 20 KiB RAM，而 F407 有 192 KiB。预分配上限会浪费，
//! 预分配下限会不够。稀疏页同时让「访问未映射地址」天然可判定——读一个没分配过的页就是越界，
//! 不需要维护一张"合法地址"清单。

use crate::error::{Fault, FaultKind};
use std::collections::BTreeMap;

/// 页大小（4 KiB）。取这个值的理由：与 Cortex-M 的常见存储器保护粒度一致，
/// 且 64 KiB Flash 只需 16 个页表项。
pub const PAGE_SIZE: u32 = 4096;

/// 区域的访问属性。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    /// 可读可写。
    ReadWrite,
    /// 只读（Flash；型号声明 `self_program` 时由闪存控制器接管，不走这里的写路径）。
    ReadOnly,
    /// 读操作交给外设模型，写操作交给外设模型。
    Peripheral,
}

/// 存储器区域。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Region {
    pub name: String,
    pub start: u32,
    /// 长度，字节。
    pub len: u32,
    pub access: Access,
    /// 可执行（用于取指合法性判断）。
    pub executable: bool,
}

impl Region {
    pub fn end_exclusive(&self) -> u32 {
        self.start.saturating_add(self.len)
    }

    pub fn contains(&self, addr: u32) -> bool {
        addr >= self.start && addr < self.end_exclusive()
    }
}

/// 一次 MMIO 访问的方向。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccessKind {
    Read,
    Write,
}

/// 页内容。
#[derive(Debug, Clone)]
struct Page {
    bytes: Box<[u8; PAGE_SIZE as usize]>,
}

impl Page {
    fn new() -> Self {
        Self {
            bytes: Box::new([0u8; PAGE_SIZE as usize]),
        }
    }
}

/// 稀疏存储器。
#[derive(Debug)]
pub struct Memory {
    regions: Vec<Region>,
    pages: BTreeMap<u32, Page>,
    /// 每个可写区域的写次数（用于报告与确定性核对）。
    writes: u64,
    reads: u64,
    /// 外设模型。`None` = 还没有模型，外设访问一律如实报 `peripheral_access`。
    ///
    /// 为什么放在 Memory 而不是 CPU：外设访问的语义是"这次访存去了哪里"，
    /// 属于地址空间的属性；CPU 只负责执行指令。
    peripherals: Option<super::peripherals::PeripheralSet>,
    /// 当前指令地址（诊断用，由运行循环每步喂）。
    debug_pc: u32,
    /// 当前 LR / SP（诊断用：故障报文能给出"谁调来的、栈在哪"）。
    debug_lr: u32,
    debug_sp: u32,
}

impl Memory {
    /// 把当前指令地址喂进来（只用于诊断输出）。
    pub fn set_pc(&mut self, pc: u32) {
        self.debug_pc = pc & !1;
    }

    /// 把当前 LR / SP 喂进来（只用于诊断输出）。
    pub fn set_lr_sp(&mut self, lr: u32, sp: u32) {
        self.debug_lr = lr & !1;
        self.debug_sp = sp;
    }

    pub fn new(regions: Vec<Region>) -> Self {
        Self {
            regions,
            pages: BTreeMap::new(),
            writes: 0,
            reads: 0,
            peripherals: None,
            debug_pc: 0,
            debug_lr: 0,
            debug_sp: 0,
        }
    }

    /// 挂上外设模型。未挂载时外设访问一律报 `peripheral_access`（Y1 行为）。
    pub fn attach_peripherals(&mut self, p: super::peripherals::PeripheralSet) {
        self.peripherals = Some(p);
    }

    pub fn peripherals(&self) -> Option<&super::peripherals::PeripheralSet> {
        self.peripherals.as_ref()
    }

    pub fn peripherals_mut(&mut self) -> Option<&mut super::peripherals::PeripheralSet> {
        self.peripherals.as_mut()
    }

    pub fn regions(&self) -> &[Region] {
        &self.regions
    }

    pub fn reads(&self) -> u64 {
        self.reads
    }

    pub fn writes(&self) -> u64 {
        self.writes
    }

    /// 找到地址所属区域。
    pub fn region_of(&self, addr: u32) -> Option<&Region> {
        self.regions.iter().find(|r| r.contains(addr))
    }

    /// **可写区域**（RAM）的地址区间，按地址升序：`(start, len)`。
    ///
    /// 快照只存这些区域——Flash 由镜像决定、外设由 `PeripheralSet` 存，
    /// 存第二份只会让"哪个才是真的"变得含糊。
    pub fn writable_ranges(&self) -> Vec<(u32, u32)> {
        let mut v: Vec<(u32, u32)> = self
            .regions
            .iter()
            .filter(|r| r.access == Access::ReadWrite)
            .map(|r| (r.start, r.len))
            .collect();
        v.sort_unstable();
        v
    }

    /// 把 RAM 全量导出（按 `writable_ranges` 顺序拼接）。
    pub fn export_ram(&self) -> Vec<u8> {
        let mut out = Vec::new();
        for (start, len) in self.writable_ranges() {
            for addr in start..start + len {
                let key = Self::page_key(addr);
                let off = (addr % PAGE_SIZE) as usize;
                out.push(self.pages.get(&key).map(|p| p.bytes[off]).unwrap_or(0));
            }
        }
        out
    }

    /// 把 RAM 全量写回。长度必须与当前 MCU 的 RAM 一致——否则报错（不截断、不补齐）。
    pub fn import_ram(&mut self, bytes: &[u8]) -> Result<(), Fault> {
        let expect: u32 = self.writable_ranges().iter().map(|(_, l)| l).sum();
        if bytes.len() as u32 != expect {
            return Err(Fault::new(
                FaultKind::SnapshotMismatch,
                format!(
                    "快照的 RAM 是 {} 字节，本 MCU 的 RAM 是 {expect} 字节——不是同一台机器",
                    bytes.len()
                ),
            ));
        }
        let mut at = 0usize;
        for (start, len) in self.writable_ranges() {
            for addr in start..start + len {
                let b = bytes[at];
                at += 1;
                if b == 0 {
                    // 零字节不需要建页（省内存），但**必须在页已存在时写 0**，
                    // 否则"曾经是 1、现在是 0"的位会残留。
                    if let Some(pg) = self.pages.get_mut(&Self::page_key(addr)) {
                        pg.bytes[(addr % PAGE_SIZE) as usize] = 0;
                    }
                    continue;
                }
                let key = Self::page_key(addr);
                let page = self.pages.entry(key).or_insert_with(Page::new);
                page.bytes[(addr % PAGE_SIZE) as usize] = b;
            }
        }
        Ok(())
    }

    /// 已分配页数（内存占用可观测量）。
    pub fn allocated_pages(&self) -> usize {
        self.pages.len()
    }

    fn page_key(addr: u32) -> u32 {
        addr / PAGE_SIZE
    }

    /// 该地址是否落在外设区间（由调用方转交外设模型）。
    pub fn is_peripheral(&self, addr: u32) -> bool {
        matches!(
            self.region_of(addr).map(|r| r.access),
            Some(Access::Peripheral)
        )
    }

    /// 读一个字节。
    ///
    /// 落在未映射地址 → `E-Y1010`；落在外设区间 → `FaultKind::Peripheral`（由上层转交外设模型）。
    pub fn read_u8(&mut self, addr: u32) -> Result<u8, Fault> {
        match self.region_of(addr).map(|r| r.access) {
            None => Err(Fault::new(
                FaultKind::Unmapped,
                format!("读未映射地址 0x{addr:08X}（不属于任何已声明区域）"),
            )
            .field("指令地址", format!("0x{:08X}", self.debug_pc))
            .field("LR", format!("0x{:08X}", self.debug_lr))
            .field("SP", format!("0x{:08X}", self.debug_sp))),
            Some(Access::Peripheral) => {
                // 已建模 → 按模型语义返回值；未建模 → 如实报"这里还没有模型"。
                if let Some(p) = self.peripherals.as_mut() {
                    if let Some(word) = p.read(addr) {
                        self.reads += 1;
                        return Ok(((word >> (8 * (addr % 4))) & 0xFF) as u8);
                    }
                }
                Err(Fault::new(
                    FaultKind::Peripheral,
                    format!("读外设地址 0x{addr:08X}"),
                ))
            }
            Some(_) => {
                self.reads += 1;
                let key = Self::page_key(addr);
                let off = (addr % PAGE_SIZE) as usize;
                Ok(self.pages.get(&key).map(|p| p.bytes[off]).unwrap_or(0))
            }
        }
    }

    /// 写一个字节。
    pub fn write_u8(&mut self, addr: u32, value: u8) -> Result<(), Fault> {
        match self.region_of(addr).map(|r| r.access) {
            None => Err(Fault::new(
                FaultKind::Unmapped,
                format!("写未映射地址 0x{addr:08X}（不属于任何已声明区域）"),
            )
            .field("指令地址", format!("0x{:08X}", self.debug_pc))
            .field("LR", format!("0x{:08X}", self.debug_lr))
            .field("SP", format!("0x{:08X}", self.debug_sp))),
            Some(Access::Peripheral) => {
                if let Some(p) = self.peripherals.as_mut() {
                    if p.models(addr) {
                        // 字节写要落到 32 位寄存器上：读-改-写（真实 APB 外设允许字节访问）
                        let word = p.read(addr).unwrap_or(0);
                        let shift = 8 * (addr % 4);
                        let new = (word & !(0xFFu32 << shift)) | ((value as u32) << shift);
                        p.write(addr, new);
                        self.writes += 1;
                        return Ok(());
                    }
                }
                Err(Fault::new(
                    FaultKind::Peripheral,
                    format!("写外设地址 0x{addr:08X} = 0x{value:02X}"),
                ))
            }
            Some(Access::ReadOnly) => {
                let name = self
                    .region_of(addr)
                    .map(|r| r.name.clone())
                    .unwrap_or_default();
                Err(Fault::new(
                    FaultKind::WriteToReadOnly,
                    format!("写只读区域 {name}：0x{addr:08X} = 0x{value:02X}"),
                ))
            }
            Some(Access::ReadWrite) => {
                // 诊断：监听指定 RAM 区间的写入（`YZ_RAM_TRACE=起:止` 十六进制）
                if let Ok(spec) = std::env::var("YZ_RAM_TRACE") {
                    if let Some((a, b)) = spec.split_once(':') {
                        let lo = u32::from_str_radix(a.trim_start_matches("0x"), 16).unwrap_or(0);
                        let hi = u32::from_str_radix(b.trim_start_matches("0x"), 16).unwrap_or(0);
                        if addr >= lo && addr <= hi {
                            eprintln!("[ram] {addr:08X} <- {value:02X} at 0x{:08X}", self.debug_pc);
                        }
                    }
                }
                self.writes += 1;
                let key = Self::page_key(addr);
                let off = (addr % PAGE_SIZE) as usize;
                let page = self.pages.entry(key).or_insert_with(Page::new);
                page.bytes[off] = value;
                Ok(())
            }
        }
    }

    /// 装载用：**无条件**写入（绕过权限检查，因为它表示的是"装载时把镜像放进存储器"，
    /// 而不是固件的一次写访问）。落在未映射地址仍然报错。
    pub fn load_bytes(&mut self, addr: u32, data: &[u8]) -> Result<(), Fault> {
        for (i, b) in data.iter().enumerate() {
            let a = addr.wrapping_add(i as u32);
            if self.region_of(a).is_none() {
                return Err(Fault::new(
                    FaultKind::OutOfRange,
                    format!("镜像地址 0x{a:08X} 不属于任何已声明区域"),
                ));
            }
            let key = Self::page_key(a);
            let off = (a % PAGE_SIZE) as usize;
            self.pages.entry(key).or_insert_with(Page::new).bytes[off] = *b;
        }
        Ok(())
    }

    /// 小端读 16 位。
    pub fn read_u16(&mut self, addr: u32) -> Result<u16, Fault> {
        // 半字读同理：外设寄存器一次访问完成，不能拆成两个字节读
        // （`DR` 这种读敏感的寄存器被读两次就丢一个数据字节）。
        if addr % 2 == 0 {
            if let Some(p) = self.peripherals.as_mut() {
                if p.models(addr) {
                    let word = match p.read(addr) {
                        Some(v) => v,
                        None => {
                            return Err(Fault::new(
                                FaultKind::Peripheral,
                                format!("读外设地址 0x{addr:08X}"),
                            ))
                        }
                    };
                    self.reads += 1;
                    return Ok(if addr % 4 == 0 {
                        (word & 0xFFFF) as u16
                    } else {
                        (word >> 16) as u16
                    });
                }
            }
        }
        let lo = self.read_u8(addr)? as u16;
        let hi = self.read_u8(addr.wrapping_add(1))? as u16;
        Ok(lo | (hi << 8))
    }

    /// 小端读 32 位。
    pub fn read_u32(&mut self, addr: u32) -> Result<u32, Fault> {
        // **外设必须一次读完整个字**，不能拆成 2×16 位 / 4×8 位。
        //
        // 原因：有些寄存器的"读"是有副作用的——`USART_DR`/`I2C_DR`/`SPI_DR`
        // 每读一次就**消费一个数据字节**。拆成 4 次字节读，等于一次 `ldr` 吃掉 4 个字节，
        // 固件只拿到最低那个，其余三个静默丢失。
        // 实测症状（本轮真实踩到）：串口注入 7 个字节，固件只存下 2 个
        // （`h` 和 `o`——第 1 个和第 5 个），`take_line` 永远拿不到整行。
        //
        // 写入侧早在 D33 就修过同一类问题（`BSRR` 被拆成字节写）；读侧此前漏了。
        if addr % 4 == 0 {
            if let Some(done) = self.try_read_peripheral_word(addr) {
                return done;
            }
        }
        let lo = self.read_u16(addr)? as u32;
        let hi = self.read_u16(addr.wrapping_add(2))? as u32;
        Ok(lo | (hi << 16))
    }

    /// 一次完整的字读取落在**已建模外设**上：整字直接交给外设模型（只访问一次）。
    ///
    /// 返回 `None` 表示"不适用"（未建模 / 未附加外设），调用方走逐字节路径。
    fn try_read_peripheral_word(&mut self, addr: u32) -> Option<Result<u32, Fault>> {
        let p = self.peripherals.as_mut()?;
        if !p.models(addr) {
            return None;
        }
        let v = p.read(addr)?;
        self.reads += 1;
        Some(Ok(v))
    }

    /// 小端写 32 位。
    ///
    /// **外设访问必须按固件使用的宽度一次性提交**，不能拆成 4 次字节读-改-写。
    /// 原因：`GPIOx_BSRR` 这类寄存器是**只写、且写 1 有效**的——
    /// 拆开之后 `BSRR = 0x2000_2000`（同时置位与清零 PC13）会先写低字节（置位 PC13），
    /// 再写高字节（清零 PC13），产生的中间态在真机上根本不存在。
    /// 实测症状：固件在写 BSRR，trace 里却一个电平变化都没有。
    pub fn write_u32(&mut self, addr: u32, value: u32) -> Result<(), Fault> {
        if addr % 4 == 0 {
            if let Some(done) = self.try_write_peripheral_word(addr, value) {
                return done;
            }
        }
        self.write_u8(addr, (value & 0xFF) as u8)?;
        self.write_u8(addr.wrapping_add(1), ((value >> 8) & 0xFF) as u8)?;
        self.write_u8(addr.wrapping_add(2), ((value >> 16) & 0xFF) as u8)?;
        self.write_u8(addr.wrapping_add(3), ((value >> 24) & 0xFF) as u8)?;
        Ok(())
    }

    /// 一次完整的字写入落在**已建模外设**上：整字直接交给外设模型。
    ///
    /// 返回 `None` 表示"不适用"（未建模 / 地址没对齐），调用方走逐字节路径。
    fn try_write_peripheral_word(&mut self, addr: u32, value: u32) -> Option<Result<(), Fault>> {
        let p = self.peripherals.as_mut()?;
        if !p.models(addr) {
            return None;
        }
        p.write(addr, value);
        self.writes += 1;
        Some(Ok(()))
    }

    /// 读一段（用于导出/比对；跨越未映射地址时报错）。
    pub fn read_block(&mut self, addr: u32, len: usize) -> Result<Vec<u8>, Fault> {
        let mut out = Vec::with_capacity(len);
        for i in 0..len {
            out.push(self.read_u8(addr.wrapping_add(i as u32))?);
        }
        Ok(out)
    }
}

/// STM32F103C8T6 的存储器布局（首个目标型号）。
///
/// 依据 [`docs/04-MCU与外设模型.md`](../../../docs/04-MCU与外设模型.md)§7 与
/// [`models/mcu/st.stm32f103c8t6/model/mcu.yaml`](../../../models/mcu/st.stm32f103c8t6/model/mcu.yaml)。
/// 型号描述落地后应由它生成，而不是像现在这样硬编码——这里先内置首个型号，
/// 让 Y1 能端到端跑通；`E-Y2001` 的型号解析在 Y2 接上。
pub fn stm32f103c8t6() -> Vec<Region> {
    vec![
        Region {
            name: "flash".into(),
            start: 0x0800_0000,
            len: 64 * 1024,
            access: Access::ReadOnly,
            executable: true,
        },
        Region {
            name: "ram".into(),
            start: 0x2000_0000,
            len: 20 * 1024,
            access: Access::ReadWrite,
            executable: true,
        },
        Region {
            name: "peripheral".into(),
            start: 0x4000_0000,
            len: 512 * 1024,
            access: Access::Peripheral,
            executable: false,
        },
        Region {
            name: "system".into(),
            start: 0xE000_0000,
            len: 1024 * 1024,
            access: Access::Peripheral,
            executable: false,
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mem() -> Memory {
        Memory::new(stm32f103c8t6())
    }

    #[test]
    fn unwritten_flash_reads_zero_and_is_sparse() {
        let mut m = mem();
        assert_eq!(m.read_u8(0x0800_0000).unwrap(), 0);
        assert_eq!(m.allocated_pages(), 0, "读不该分配页");
    }

    #[test]
    fn write_to_flash_is_rejected() {
        let mut m = mem();
        let e = m.write_u8(0x0800_0000, 0x12).unwrap_err();
        assert_eq!(e.kind, FaultKind::WriteToReadOnly);
        assert!(e.message.contains("0x08000000"));
    }

    #[test]
    fn unmapped_access_is_reported_with_address() {
        let mut m = mem();
        let e = m.read_u8(0x1234_5678).unwrap_err();
        assert_eq!(e.kind, FaultKind::Unmapped);
        assert!(e.message.contains("0x12345678"));
    }

    #[test]
    fn peripheral_access_is_routed_not_denied() {
        let mut m = mem();
        let e = m.write_u8(0x4001_080C, 0xAA).unwrap_err();
        assert_eq!(
            e.kind,
            FaultKind::Peripheral,
            "外设访问要交给外设模型，不是未映射"
        );
    }

    #[test]
    fn ram_roundtrip_and_sparse_pages() {
        let mut m = mem();
        m.write_u32(0x2000_0000, 0xDEAD_BEEF).unwrap();
        assert_eq!(m.read_u32(0x2000_0000).unwrap(), 0xDEAD_BEEF);
        // 同一页内不新增页；跨越到下一页才新增
        assert_eq!(m.allocated_pages(), 1);
        m.write_u8(0x2000_1000, 1).unwrap();
        assert_eq!(m.allocated_pages(), 2);
    }

    #[test]
    fn load_bytes_bypasses_readonly_but_still_range_checks() {
        let mut m = mem();
        m.load_bytes(0x0800_0000, &[1, 2, 3]).unwrap();
        assert_eq!(m.read_u8(0x0800_0001).unwrap(), 2);
        let e = m.load_bytes(0x3000_0000, &[1]).unwrap_err();
        assert_eq!(e.kind, FaultKind::OutOfRange);
    }

    #[test]
    fn little_endian_layout() {
        let mut m = mem();
        m.load_bytes(0x0800_0000, &[0x78, 0x56, 0x34, 0x12])
            .unwrap();
        assert_eq!(m.read_u32(0x0800_0000).unwrap(), 0x1234_5678);
    }
}

#[cfg(test)]
mod read_sensitive_tests {
    use super::*;

    /// **一次 32 位读只能访问外设一次**（D47）。
    ///
    /// `USART_DR` 这类寄存器"读一次消费一个字节"。拆成 4 次字节读时，
    /// 一次 `ldr` 会吃掉 4 个字节、固件只看到最低那个——串口接收因此只存下 1/4 的数据。
    #[test]
    fn word_read_on_peripheral_is_a_single_access() {
        let mut mem = Memory::new(stm32f103c8t6());
        let per = crate::peripherals::PeripheralSet::stm32f103c8t6();
        mem.attach_peripherals(per);
        // 给 USART1 装 4 个待收字节
        if let Some(p) = mem.peripherals_mut() {
            p.set_uart_rx(1, b"abcd");
        }
        let base = 0x4001_3800u32;
        // 32 位读 DR：只应消费 1 个字节（'a'）
        let v = mem.read_u32(base + 0x04).unwrap();
        assert_eq!(v & 0xFF, b'a' as u32, "一次 ldr 应拿到第一个字节");
        // 再读一次应拿到第二个（说明第一次只消费了 1 个）
        let v = mem.read_u32(base + 0x04).unwrap();
        assert_eq!(
            v & 0xFF,
            b'b' as u32,
            "第二次读应拿到第二个字节，而不是跳过 3 个"
        );
        // 半字读同样只消费 1 个
        let v = mem.read_u16(base + 0x04).unwrap();
        assert_eq!(u32::from(v & 0xFF), b'c' as u32);
    }

    /// 对**非读敏感**的寄存器，整字读仍然要返回正确值（不能因为快路径而错位）。
    #[test]
    fn word_read_returns_full_value_for_plain_registers() {
        let mut mem = Memory::new(stm32f103c8t6());
        mem.attach_peripherals(crate::peripherals::PeripheralSet::stm32f103c8t6());
        let base = 0x4001_3800u32;
        mem.write_u32(base + 0x08, 0x1234_5678).unwrap(); // BRR：普通寄存器
        assert_eq!(mem.read_u32(base + 0x08).unwrap(), 0x1234_5678);
    }
}
