//! AVR 指令解码与执行（只覆盖 zhul `zl-cgen-avr` 实际发射的子集）。
//!
//! **编码事实**：AVR Instruction Set Manual（AVR081）§「Instruction Set Summary」与
//! ATmega328P 数据手册 §「Instruction Set Summary」（印刷 p.297-333）。
//! 周期数取手册的固定值（分支按是否跳转），**整体是近似表**。

use zs_core::error::{Fault, FaultKind, Result};

use crate::bus::Bus;

/// SREG 位（§7.4 Status Register，印刷 p.19）。
pub const F_C: u8 = 1 << 0;
pub const F_Z: u8 = 1 << 1;
pub const F_N: u8 = 1 << 2;
pub const F_V: u8 = 1 << 3;
pub const F_S: u8 = 1 << 4;
pub const F_H: u8 = 1 << 5;
pub const F_T: u8 = 1 << 6;
pub const F_I: u8 = 1 << 7;

/// CPU 状态快照。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CpuState {
    pub pc: u16,
    pub sp: u16,
    pub sreg: u8,
    pub steps: u64,
    pub cycles: u64,
}

/// 单步结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Continue,
    /// `RJMP .-2`（`main` 末尾的空转）。
    Halted,
}

/// AVR CPU。
#[derive(Debug, Clone)]
pub struct Cpu {
    pub r: [u8; 32],
    pub sreg: u8,
    /// 程序计数器（**字**地址）。
    pub pc: u16,
    pub steps: u64,
    pub cycles: u64,
    /// 是否在中断服务里（本模型只有一层，不嵌套）。
    pub in_isr: bool,
}

impl Cpu {
    /// `reset_vector` 是**字节**地址（Flash 首地址 0）。
    pub fn new() -> Self {
        Self {
            r: [0; 32],
            sreg: 0,
            pc: 0,
            steps: 0,
            cycles: 0,
            in_isr: false,
        }
    }

    pub fn state(&self, bus: &Bus) -> CpuState {
        CpuState {
            pc: self.pc,
            sp: u16::from_le_bytes([bus.data[0x5D], bus.data[0x5E]]),
            sreg: self.sreg,
            steps: self.steps,
            cycles: self.cycles,
        }
    }

    fn set_flag(&mut self, mask: u8, on: bool) {
        if on {
            self.sreg |= mask;
        } else {
            self.sreg &= !mask;
        }
    }

    fn flag(&self, mask: u8) -> bool {
        self.sreg & mask != 0
    }

    fn logic_flags(&mut self, result: u8) {
        self.set_flag(F_Z, result == 0);
        self.set_flag(F_N, result & 0x80 != 0);
        self.set_flag(F_V, false);
        self.set_flag(F_S, self.flag(F_N) ^ self.flag(F_V));
    }

    fn add8(&mut self, a: u8, b: u8, carry: bool) -> u8 {
        let c = u8::from(carry);
        let sum = u16::from(a) + u16::from(b) + u16::from(c);
        let res = (sum & 0xFF) as u8;
        self.set_flag(F_H, (a & 0x0F) + (b & 0x0F) + c > 0x0F);
        self.set_flag(F_C, sum > 0xFF);
        self.set_flag(F_V, (a ^ res) & (b ^ res) & 0x80 != 0);
        self.set_flag(F_N, res & 0x80 != 0);
        self.set_flag(F_Z, res == 0);
        self.set_flag(F_S, self.flag(F_N) ^ self.flag(F_V));
        res
    }

    fn sub8(&mut self, a: u8, b: u8, carry: bool) -> u8 {
        let c = u8::from(carry);
        let diff = i16::from(a) - i16::from(b) - i16::from(c);
        let res = (diff & 0xFF) as u8;
        self.set_flag(F_H, (a & 0x0F) < (b & 0x0F) + c);
        self.set_flag(F_C, diff < 0);
        self.set_flag(F_V, (a ^ b) & (a ^ res) & 0x80 != 0);
        self.set_flag(F_N, res & 0x80 != 0);
        self.set_flag(F_Z, res == 0);
        self.set_flag(F_S, self.flag(F_N) ^ self.flag(F_V));
        res
    }

    fn push8(&mut self, bus: &mut Bus, v: u8) {
        let sp = u16::from_le_bytes([bus.data[0x5D], bus.data[0x5E]]);
        bus.write_data_raw(sp, v);
        let sp = sp.wrapping_sub(1);
        bus.data[0x5D] = (sp & 0xFF) as u8;
        bus.data[0x5E] = (sp >> 8) as u8;
    }

    fn pop8(&mut self, bus: &mut Bus) -> u8 {
        let sp = u16::from_le_bytes([bus.data[0x5D], bus.data[0x5E]]).wrapping_add(1);
        bus.data[0x5D] = (sp & 0xFF) as u8;
        bus.data[0x5E] = (sp >> 8) as u8;
        bus.read_data(sp)
    }

    fn z(&self) -> u16 {
        u16::from_le_bytes([self.r[30], self.r[31]])
    }

    fn set_z(&mut self, z: u16) {
        self.r[30] = (z & 0xFF) as u8;
        self.r[31] = (z >> 8) as u8;
    }

    /// **进入中断**（硬件序列，§7.7 p.22）：压返回地址（先低后高）→ 清 I → 跳到向量。
    /// `vector_words` 是**字**地址（向量表里那条 JMP 的位置）。
    pub fn enter_isr(&mut self, bus: &mut Bus, vector_words: u16) {
        let ret = self.pc;
        self.push8(bus, (ret & 0xFF) as u8);
        self.push8(bus, (ret >> 8) as u8);
        self.set_flag(F_I, false);
        self.pc = vector_words;
        self.in_isr = true;
        self.cycles += 4;
    }

    /// 执行一条指令，返回**近似周期数**。
    pub fn step(&mut self, bus: &mut Bus) -> Result<Step> {
        let pc0 = self.pc;
        let w = bus.fetch_word(pc0);
        self.pc = self.pc.wrapping_add(1);
        let cycles = self.exec(bus, w)?;
        self.cycles += cycles;
        self.steps += 1;
        bus.data[0..32].copy_from_slice(&self.r);
        bus.data[0x5F] = self.sreg;
        Ok(if w == 0xCFFF && self.pc == pc0 {
            Step::Halted
        } else {
            Step::Continue
        })
    }

    fn fault(&self, w: u16) -> Fault {
        Fault::new(
            FaultKind::UnimplementedInstruction,
            format!(
                "AVR 机器字 0x{w:04X} 未实现（PC=0x{:04X}，字地址）；zs-avr 只覆盖 zhul AVR 后端用到的子集，见 crate 文档",
                self.pc.wrapping_sub(1)
            ),
        )
    }

    #[allow(clippy::too_many_lines)]
    fn exec(&mut self, bus: &mut Bus, w: u16) -> Result<u64> {
        let d5 = ((w >> 4) & 0x1F) as usize;
        let r5 = ((w & 0x0F) | ((w >> 5) & 0x10)) as usize;
        let k8 = (((w >> 4) & 0xF0) as u8) | (w & 0x0F) as u8;
        let d4 = 16 + ((w >> 4) & 0x0F) as usize;

        // ── 两位寄存器操作（0000 11rd… 等）──────────────────────────────
        match w & 0xFC00 {
            0x0400 => {
                // CPC
                let _ = self.sub8(self.r[d5], self.r[r5], self.flag(F_C));
                return Ok(1);
            }
            0x0800 => {
                // SBC
                let res = self.sub8(self.r[d5], self.r[r5], self.flag(F_C));
                self.r[d5] = res;
                return Ok(1);
            }
            0x0C00 => {
                // ADD
                let res = self.add8(self.r[d5], self.r[r5], false);
                self.r[d5] = res;
                return Ok(1);
            }
            0x1400 => {
                // CP
                let _ = self.sub8(self.r[d5], self.r[r5], false);
                return Ok(1);
            }
            0x1800 => {
                // SUB
                let res = self.sub8(self.r[d5], self.r[r5], false);
                self.r[d5] = res;
                return Ok(1);
            }
            0x1C00 => {
                // ADC
                let res = self.add8(self.r[d5], self.r[r5], self.flag(F_C));
                self.r[d5] = res;
                return Ok(1);
            }
            0x2000 => {
                // AND
                self.r[d5] &= self.r[r5];
                self.logic_flags(self.r[d5]);
                return Ok(1);
            }
            0x2400 => {
                // EOR
                self.r[d5] ^= self.r[r5];
                self.logic_flags(self.r[d5]);
                return Ok(1);
            }
            0x2800 => {
                // OR
                self.r[d5] |= self.r[r5];
                self.logic_flags(self.r[d5]);
                return Ok(1);
            }
            0x2C00 => {
                // MOV
                self.r[d5] = self.r[r5];
                return Ok(1);
            }
            0x9C00 => {
                // MUL
                let res = u16::from(self.r[d5]) * u16::from(self.r[r5]);
                self.r[0] = (res & 0xFF) as u8;
                self.r[1] = (res >> 8) as u8;
                self.set_flag(F_C, res & 0x8000 != 0);
                self.set_flag(F_Z, res == 0);
                return Ok(2);
            }
            _ => {}
        }
        // ── 立即数族 ───────────────────────────────────────────────────
        match w & 0xF000 {
            0x3000 => {
                // CPI
                let _ = self.sub8(self.r[d4], k8, false);
                return Ok(1);
            }
            0x4000 => {
                // SBCI
                let res = self.sub8(self.r[d4], k8, self.flag(F_C));
                self.r[d4] = res;
                return Ok(1);
            }
            0x5000 => {
                // SUBI
                let res = self.sub8(self.r[d4], k8, false);
                self.r[d4] = res;
                return Ok(1);
            }
            0x6000 => {
                // ORI
                self.r[d4] |= k8;
                self.logic_flags(self.r[d4]);
                return Ok(1);
            }
            0x7000 => {
                // ANDI
                self.r[d4] &= k8;
                self.logic_flags(self.r[d4]);
                return Ok(1);
            }
            0xE000 => {
                // LDI
                self.r[d4] = k8;
                return Ok(1);
            }
            _ => {}
        }
        // ── 专用单字/双字指令（按精确编码，先后顺无关）───────────────────
        match w {
            0x0000 => return Ok(1), // NOP
            w if w & 0xFE0F == 0x9400 => {
                // COM
                self.r[d5] = !self.r[d5];
                self.logic_flags(self.r[d5]);
                self.set_flag(F_C, true);
                return Ok(1);
            }
            w if w & 0xFE0F == 0x9403 => {
                // INC
                let res = self.r[d5].wrapping_add(1);
                self.r[d5] = res;
                self.set_flag(F_Z, res == 0);
                self.set_flag(F_N, res & 0x80 != 0);
                self.set_flag(F_V, res == 0x80);
                self.set_flag(F_S, self.flag(F_N) ^ self.flag(F_V));
                return Ok(1);
            }
            w if w & 0xFE0F == 0x9406 => {
                // LSR
                let a = self.r[d5];
                self.r[d5] = a >> 1;
                self.set_flag(F_C, a & 0x01 != 0);
                self.logic_flags(self.r[d5]);
                return Ok(1);
            }
            w if w & 0xFE0F == 0x9407 => {
                // ROR
                let a = self.r[d5];
                let c_in = self.flag(F_C);
                let c_out = a & 0x01 != 0;
                self.r[d5] = (a >> 1) | (u8::from(c_in) << 7);
                self.set_flag(F_C, c_out);
                let res = self.r[d5];
                self.set_flag(F_Z, res == 0);
                self.set_flag(F_N, res & 0x80 != 0);
                self.set_flag(F_V, self.flag(F_N) ^ self.flag(F_C));
                self.set_flag(F_S, self.flag(F_N) ^ self.flag(F_V));
                return Ok(1);
            }
            w if w & 0xFE0F == 0x9405 => {
                // ASR
                let a = self.r[d5];
                self.r[d5] = (a >> 1) | (a & 0x80);
                self.set_flag(F_C, a & 0x01 != 0);
                let res = self.r[d5];
                self.set_flag(F_Z, res == 0);
                self.set_flag(F_N, res & 0x80 != 0);
                self.set_flag(F_V, self.flag(F_N) ^ self.flag(F_C));
                self.set_flag(F_S, self.flag(F_N) ^ self.flag(F_V));
                return Ok(1);
            }
            w if w & 0xFE0F == 0x9402 => {
                // SWAP
                let a = self.r[d5];
                self.r[d5] = a.rotate_left(4);
                return Ok(1);
            }
            w if w & 0xFE0F == 0x9401 => {
                // NEG
                let res = 0u8.wrapping_sub(self.r[d5]);
                self.r[d5] = res;
                self.set_flag(F_C, res != 0);
                self.set_flag(F_Z, res == 0);
                self.set_flag(F_N, res & 0x80 != 0);
                self.set_flag(F_V, res == 0x80);
                self.set_flag(F_S, self.flag(F_N) ^ self.flag(F_V));
                return Ok(1);
            }
            w if w & 0xFE0F == 0x940A => {
                // DEC
                let res = self.r[d5].wrapping_sub(1);
                self.r[d5] = res;
                self.set_flag(F_Z, res == 0);
                self.set_flag(F_N, res & 0x80 != 0);
                self.set_flag(F_V, res == 0x7F);
                self.set_flag(F_S, self.flag(F_N) ^ self.flag(F_V));
                return Ok(1);
            }
            0x9478 => {
                // SEI
                self.set_flag(F_I, true);
                return Ok(1);
            }
            0x94F8 => {
                // CLI
                self.set_flag(F_I, false);
                return Ok(1);
            }
            0x9508 => {
                // RET：AVR 压栈顺序是"先低字节、后高字节"，所以**先弹回高字节**
                let hi = self.pop8(bus);
                let lo = self.pop8(bus);
                self.pc = u16::from_le_bytes([lo, hi]);
                self.in_isr = false;
                return Ok(4);
            }
            0x9518 => {
                // RETI：同 RET 的弹出顺序，并重新开中断
                let hi = self.pop8(bus);
                let lo = self.pop8(bus);
                self.pc = u16::from_le_bytes([lo, hi]);
                self.set_flag(F_I, true);
                self.in_isr = false;
                return Ok(4);
            }
            _ => {}
        }
        // LDS/STS/POP/PUSH：`1001 000d dddd 0000` 等（d 是 5 位寄存器号，占 bits 8..4）
        let d5b = ((w >> 4) & 0x1F) as usize;
        match w & 0xFE0F {
            0x9000 => {
                // LDS Rd,k（双字）
                let k = bus.fetch_word(self.pc);
                self.pc = self.pc.wrapping_add(1);
                self.r[d5b] = bus.read_data(k);
                return Ok(2);
            }
            0x9200 => {
                // STS k,Rr（双字）
                let k = bus.fetch_word(self.pc);
                self.pc = self.pc.wrapping_add(1);
                bus.write_data(k, self.r[d5b]);
                return Ok(2);
            }
            0x900F => {
                // POP Rd
                self.r[d5b] = self.pop8(bus);
                return Ok(2);
            }
            0x920F => {
                // PUSH Rr
                self.push8(bus, self.r[d5b]);
                return Ok(2);
            }
            _ => {}
        }
        if w & 0xFE0F == 0x9001 {
            // LD Rd,Z+
            let z = self.z();
            self.r[d5] = bus.read_data(z);
            self.set_z(z.wrapping_add(1));
            return Ok(2);
        }
        if w & 0xFE0F == 0x9002 {
            // LD Rd,-Z
            let z = self.z().wrapping_sub(1);
            self.set_z(z);
            self.r[d5] = bus.read_data(z);
            return Ok(2);
        }
        if w & 0xFE0F == 0x9201 {
            // ST Z+,Rr
            let z = self.z();
            bus.write_data(z, self.r[d5]);
            self.set_z(z.wrapping_add(1));
            return Ok(2);
        }
        if w & 0xFE0F == 0x9202 {
            // ST -Z,Rr
            let z = self.z().wrapping_sub(1);
            self.set_z(z);
            bus.write_data(z, self.r[d5]);
            return Ok(2);
        }
        if w & 0xFE0F == 0x8000 {
            // LD Rd,Z
            let z = self.z();
            self.r[d5] = bus.read_data(z);
            return Ok(2);
        }
        if w & 0xFE0F == 0x8200 {
            // ST Z,Rr
            let z = self.z();
            bus.write_data(z, self.r[d5]);
            return Ok(2);
        }
        // ── 双字 JMP/CALL（1001 010k kkkk 110k / 111k）──────────────────
        if w & 0xFE0E == 0x940C || w & 0xFE0E == 0x940E {
            let lo = bus.fetch_word(self.pc);
            self.pc = self.pc.wrapping_add(1);
            let k = (u32::from((w >> 4) & 0x1F) << 17)
                | (u32::from(w & 0x01) << 16)
                | u32::from(lo);
            if w & 0x0002 != 0 {
                // CALL：压返回地址（字地址）
                let ret = self.pc;
                self.push8(bus, (ret & 0xFF) as u8);
                self.push8(bus, (ret >> 8) as u8);
            }
            self.pc = k as u16;
            return Ok(if w & 0x0002 != 0 { 4 } else { 3 });
        }
        // ── IN/OUT（1011 0AAd dddd AAAA / 1011 1AAr rrrr AAAA）─────────
        if w & 0xF000 == 0xB000 {
            let a = ((w & 0x0F) | ((w >> 5) & 0x30)) + 0x20;
            if w & 0x0800 != 0 {
                bus.write_data(a, self.r[d5]);
            } else {
                self.r[d5] = bus.read_data(a);
            }
            return Ok(1);
        }
        // ── RJMP/RCALL ────────────────────────────────────────────────
        if w & 0xF000 == 0xC000 || w & 0xF000 == 0xD000 {
            let mut k = (w & 0x0FFF) as i16;
            if k & 0x0800 != 0 {
                k -= 0x1000;
            }
            if w & 0x1000 != 0 {
                let ret = self.pc;
                self.push8(bus, (ret & 0xFF) as u8);
                self.push8(bus, (ret >> 8) as u8);
            }
            self.pc = (i32::from(self.pc) + i32::from(k)) as u16;
            return Ok(if w & 0x1000 != 0 { 3 } else { 2 });
        }
        // ── 条件分支（1111 00kk kkkk ksss / 1111 01kk kkkk ksss）────────
        if w & 0xFC00 == 0xF000 || w & 0xFC00 == 0xF400 {
            // 编码：1111 00kk kkkk ksss（BRBS）/ 1111 01kk kkkk ksss（BRBC）
            // ⇒ **k 是 bits 9..3（7 位有符号）**，**s 是 bits 2..0**。
            let mut k = ((w >> 3) & 0x007F) as i16;
            if k & 0x40 != 0 {
                k -= 0x80;
            }
            let bit = (w & 0x07) as u8;
            let want_set = w & 0x0400 == 0;
            let set = self.sreg & (1 << bit) != 0;
            if set == want_set {
                self.pc = (i32::from(self.pc) + i32::from(k)) as u16;
                return Ok(2);
            }
            return Ok(1);
        }
        // ── 位操作 ────────────────────────────────────────────────────
        if w & 0xFF00 == 0x9A00 || w & 0xFF00 == 0x9800 {
            // SBI/CBI（IO 0..=31 的位）
            let a = ((w >> 3) & 0x1F) + 0x20;
            let bit = w & 0x07;
            let v = bus.read_data(a);
            let v = if w & 0xFF00 == 0x9A00 {
                v | (1 << bit)
            } else {
                v & !(1 << bit)
            };
            bus.write_data(a, v);
            return Ok(1);
        }
        if w & 0xFE00 == 0xFC00 || w & 0xFE00 == 0xFE00 {
            // SBRC/SBRS：位测试后跳下一条
            let bit = w & 0x07;
            let set = self.r[d5] & (1 << bit) != 0;
            // SBRC = 位为 0 跳过；SBRS = 位为 1 跳过（§「SBRC/SBRS」）
            let skip = if w & 0xFE00 == 0xFE00 { set } else { !set };
            if skip {
                self.pc = self.pc.wrapping_add(1);
            }
            return Ok(1);
        }
        if w & 0xFF00 == 0x9600 || w & 0xFF00 == 0x9700 {
            // ADIW / SBIW（r24/26/28/30 寄存器对）
            let d = (((w >> 4) & 0x03) as usize) * 2 + 24;
            let k = u16::from(((w >> 2) & 0x30) as u8 | (w & 0x0F) as u8);
            let v = u16::from_le_bytes([self.r[d], self.r[d + 1]]);
            let add = w & 0xFF00 == 0x9600;
            let res = if add {
                v.wrapping_add(k)
            } else {
                v.wrapping_sub(k)
            };
            self.set_flag(F_C, if add { res < v } else { v < k });
            self.set_flag(F_Z, res == 0);
            self.set_flag(F_N, res & 0x8000 != 0);
            self.set_flag(F_V, if add { v & 0x8000 == 0 && res & 0x8000 != 0 } else { v & 0x8000 != 0 && res & 0x8000 == 0 });
            self.set_flag(F_S, self.flag(F_N) ^ self.flag(F_V));
            self.r[d] = (res & 0xFF) as u8;
            self.r[d + 1] = (res >> 8) as u8;
            return Ok(2);
        }
        if w & 0xFF00 == 0x0100 {
            // MOVW
            let d = (((w >> 4) & 0x0F) * 2) as usize;
            let r = ((w & 0x0F) * 2) as usize;
            self.r[d] = self.r[r];
            self.r[d + 1] = self.r[r + 1];
            return Ok(1);
        }
        // SBIC/SBIS（IO 位测试后跳下一条）：0x9900 / 0x9B00
        if w & 0xFF00 == 0x9900 || w & 0xFF00 == 0x9B00 {
            let a = ((w >> 3) & 0x1F) + 0x20;
            let bit = w & 0x07;
            let set = bus.read_data(a) & (1 << bit) != 0;
            let skip = if w & 0xFF00 == 0x9B00 { set } else { !set };
            if skip {
                self.pc = self.pc.wrapping_add(1);
            }
            return Ok(1);
        }
        let _ = (d5, r5);
        Err(self.fault(w))
    }
}

impl Default for Cpu {
    fn default() -> Self {
        Self::new()
    }
}
