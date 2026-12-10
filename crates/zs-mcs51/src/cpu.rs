//! MCS-51（8051）指令核：**只实现 zhul 8051 后端产物用到的子集**，未实现的编码显式报错。
//!
//! 语义依据：Intel MCS-51 用户手册 §3（指令集）与 STC8H 手册 §11（印刷 p.364-367）的指令表；
//! 位地址映射按经典 8051：`00H..7FH` = `20H..2FH` 位区、`80H..FFH` = SFR 位区。
//!
//! 已实现（`zhul` 后端当前会发的）：`NOP`/`MOV`（A/direct/Rn/@Ri/DPTR/立即数）/
//! `MOVX`（@DPTR，经 [`crate::bus::Bus`] 的 EAXFR 门控）/`ADD`·`ADDC`·`SUBB`（A,dir 与 A,#imm）/
//! `ANL`·`ORL`（A/直接字节，立即数与 A 两种源）/`INC`·`DEC`（A/direct/Rn/@Ri）/`CLR`·`SETB`·`CPL`
//! （C/位/`A`）/`JC`·`JNC`·`JZ`·`JNZ`·`JB`·`JNB`·`JBC`/`CJNE`/`DJNZ`/`SJMP`/`LJMP`/`LCALL`/`RET`/`RETI`/
//! `PUSH`·`POP`/`MOV C,bit`·`MOV bit,C`/`ANL C,bit`·`ORL C,bit`/`RR`·`RL`·`RRC`·`RLC`/`XCH A,dir`。
//!
//! **未实现**：`AJMP`/`ACALL`/`JMP @A+DPTR`/`MOV direct,direct`/乘法除法（`MUL`/`DIV`）/
//! `DA A`/`XCHD`/`MOVX @Ri`/位区外其它编码——遇到一律 `E-Y1021`（指名操作码与 PC），不静默当 NOP。

use zs_core::error::{Fault, FaultKind, Result};

use crate::bus::Bus;

/// CPU 架构状态（快照/报告用）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CpuState {
    pub a: u8,
    pub psw: u8,
    pub dptr: u16,
    pub pc: u16,
    pub steps: u64,
    /// 累计**机器周期**（MCS-51 一个机器周期 = 12 个 SYSclk 时钟）。
    /// 只用固定周期表近似（见 [`cycles_for`]），仿真级精度，不声称与硅上一致。
    pub cycles: u64,
}

/// 一步执行的结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Continue,
    /// 自跳转死循环（`SJMP $`）——固件的"停机"惯用法；`run` 循环据此收尾。
    Halted,
}

const SFR_SP: u8 = 0x81;

/// 8051 CPU。
#[derive(Debug, Clone)]
pub struct Cpu {
    pub st: CpuState,
    /// 是否在中断服务程序里（只有一个中断层级；不允许嵌套）。
    pub in_isr: bool,
}

impl Cpu {
    /// 从复位向量/入口建立 CPU（`PC = entry`）。`SP` 的复位值 `0x07` 由 [`crate::run`]
    /// 在建立总线时写入（`SP` 是 SFR `81H`，与真机一致只存在一处）。
    pub fn new(entry: u16) -> Self {
        Self {
            st: CpuState {
                pc: entry,
                ..CpuState::default()
            },
            in_isr: false,
        }
    }

    /// 进入中断：把**下一条要执行的地址**压栈，跳到向量地址（中断层级 +1）。
    pub fn enter_isr(&mut self, bus: &mut Bus, vector: u16) {
        let ret = self.st.pc;
        self.push(bus, ret as u8);
        self.push(bus, (ret >> 8) as u8);
        self.st.pc = vector;
        self.in_isr = true;
    }

    fn cy(&self) -> bool {
        self.st.psw & 0x80 != 0
    }
    fn set_cy(&mut self, v: bool) {
        if v {
            self.st.psw |= 0x80;
        } else {
            self.st.psw &= !0x80;
        }
    }
    fn set_ac(&mut self, v: bool) {
        if v {
            self.st.psw |= 0x40;
        } else {
            self.st.psw &= !0x40;
        }
    }
    fn set_ov(&mut self, v: bool) {
        if v {
            self.st.psw |= 0x04;
        } else {
            self.st.psw &= !0x04;
        }
    }

    /// 当前寄存器组里 `Rn` 的直接地址（PSW 的 RS1:RS0；zhul 后端只用 bank 0）。
    fn rn_addr(&self, n: u8) -> u8 {
        let bank = (self.st.psw & 0x18) >> 3;
        bank * 8 + n
    }

    fn fetch8(&mut self, bus: &Bus) -> Result<u8> {
        let v = bus.fetch(self.st.pc)?;
        self.st.pc = self.st.pc.wrapping_add(1);
        Ok(v)
    }

    /// 取 16 位操作数（8051 是大端：先高字节）。
    fn fetch16(&mut self, bus: &Bus) -> Result<u16> {
        let hi = self.fetch8(bus)? as u16;
        let lo = self.fetch8(bus)? as u16;
        Ok((hi << 8) | lo)
    }

    /// 取相对转移偏移，算出目标地址（基于**下一条指令**的 PC）。
    fn rel_target(&mut self, bus: &Bus) -> Result<u16> {
        let off = self.fetch8(bus)? as i8;
        Ok(self.st.pc.wrapping_add(off as i16 as u16))
    }

    fn push(&mut self, bus: &mut Bus, value: u8) {
        let sp = bus.read_direct(SFR_SP).wrapping_add(1);
        bus.write_direct(SFR_SP, sp);
        bus.write_direct(sp, value);
    }

    fn pop(&mut self, bus: &mut Bus) -> u8 {
        let sp = bus.read_direct(SFR_SP);
        let value = bus.read_direct(sp);
        bus.write_direct(SFR_SP, sp.wrapping_sub(1));
        value
    }

    fn add_a(&mut self, v: u8, with_carry: bool) {
        let a = self.st.a;
        let c = u16::from(self.cy() && with_carry);
        let sum = u16::from(a) + u16::from(v) + c;
        let r = sum as u8;
        self.set_cy(sum > 0xFF);
        self.set_ac((u16::from(a & 0x0F) + u16::from(v & 0x0F) + c) > 0x0F);
        let ov = (!(a ^ v) & (a ^ r) & 0x80) != 0;
        self.set_ov(ov);
        self.st.a = r;
    }

    fn subb_a(&mut self, v: u8) {
        let a = self.st.a;
        let c = i16::from(self.cy());
        let diff = i16::from(a) - i16::from(v) - c;
        let r = (diff & 0xFF) as u8;
        self.set_cy(diff < 0);
        self.set_ac((i16::from(a & 0x0F) - i16::from(v & 0x0F) - c) < 0);
        self.set_ov((!(a ^ v) & (a ^ r) & 0x80) != 0);
        self.st.a = r;
    }

    fn inc(&mut self, v: u8) -> u8 {
        v.wrapping_add(1)
    }
    fn dec(&mut self, v: u8) -> u8 {
        v.wrapping_sub(1)
    }

    /// 执行一条指令。`pc0` 是本条指令的起始地址（自跳转判定用）。
    pub fn step(&mut self, bus: &mut Bus) -> Result<Step> {
        // **SFR 影子同步**：`ACC`(E0H) 与 `PSW`(D0H) 是**位寻址 SFR**，固件会用
        // `MOV A,ACC` / `JNB ACC.5,rel` / `CLR PSW.x` 这类指令直接读写它们；
        // 本核把 A/PSW 存在 CPU 状态里，所以每条指令前后与总线影子保持同步
        //（只同步这两位寄存器；DPL/DPH 由 `MOV DPTR` 维护，不参与位操作）。
        // 指令执行前：把 A/PSW 写进 SFR 影子（供 `PUSH ACC`/`JNB ACC.5`/位操作读取）。
        bus.direct[0xE0] = self.st.a;
        bus.direct[0xD0] = self.st.psw;
        bus.dptr = self.st.dptr;
        bus.sfr_wrote_acc = false;
        bus.sfr_wrote_psw = false;
        let pc0 = self.st.pc;
        let op = self.fetch8(bus)?;
        self.st.steps += 1;
        let result = self.exec(pc0, op, bus)?;
        // 指令结束后**只在指令真的写过影子时**才以影子为准（`POP ACC`/`POP PSW`/
        // `CLR PSW.x` 这类**直接寻址或位操作**）；否则以 CPU 寄存器为准——
        // 否则会把本条指令刚算出的 CY/OV 覆盖成上一条的旧值，或把 `POP PSW` 的恢复丢掉
        //（后者曾让"长除被 ADC 中断打断"算出错误商，见 zhul PROGRESS §197）。
        self.st.dptr = bus.dptr;
        if bus.sfr_wrote_acc {
            self.st.a = bus.direct[0xE0];
        }
        if bus.sfr_wrote_psw {
            self.st.psw = bus.direct[0xD0];
        }
        let len = self.st.pc.wrapping_sub(pc0) as usize;
        self.st.cycles += u64::from(cycles_for(op, len));
        Ok(result)
    }

    fn exec(&mut self, pc0: u16, op: u8, bus: &mut Bus) -> Result<Step> {
        use Step::{Continue, Halted};
        match op {
            // ── 控制转移 ──
            0x00 => Ok(Continue), // NOP
            0x02 => {
                let target = self.fetch16(bus)?;
                self.st.pc = target;
                Ok(Continue)
            }
            0x80 => {
                let target = self.rel_target(bus)?;
                if target == pc0 {
                    Ok(Halted)
                } else {
                    self.st.pc = target;
                    Ok(Continue)
                }
            }
            0x12 => {
                let target = self.fetch16(bus)?;
                let ret = self.st.pc;
                self.push(bus, ret as u8);
                self.push(bus, (ret >> 8) as u8);
                self.st.pc = target;
                Ok(Continue)
            }
            0x22 | 0x32 => {
                let hi = self.pop(bus);
                let lo = self.pop(bus);
                self.st.pc = (u16::from(hi) << 8) | u16::from(lo);
                if op == 0x32 {
                    // RETI：退出中断层级（本模型只有一层）。
                    self.in_isr = false;
                }
                Ok(Continue)
            }
            0x40 => {
                let target = self.rel_target(bus)?;
                if self.cy() {
                    self.st.pc = target;
                }
                Ok(Continue)
            }
            0x50 => {
                let target = self.rel_target(bus)?;
                if !self.cy() {
                    self.st.pc = target;
                }
                Ok(Continue)
            }
            0x60 => {
                let target = self.rel_target(bus)?;
                if self.st.a == 0 {
                    self.st.pc = target;
                }
                Ok(Continue)
            }
            0x70 => {
                let target = self.rel_target(bus)?;
                if self.st.a != 0 {
                    self.st.pc = target;
                }
                Ok(Continue)
            }
            0x20 | 0x30 => {
                let bit = self.fetch8(bus)?;
                let target = self.rel_target(bus)?;
                let v = bus.read_bit(bit);
                let take = if op == 0x20 { v } else { !v };
                if take {
                    self.st.pc = target;
                }
                Ok(Continue)
            }
            0x10 => {
                let bit = self.fetch8(bus)?;
                let target = self.rel_target(bus)?;
                let v = bus.read_bit(bit);
                if v {
                    bus.write_bit(bit, false);
                    self.st.pc = target;
                }
                Ok(Continue)
            }
            0xB4 => {
                let imm = self.fetch8(bus)?;
                let target = self.rel_target(bus)?;
                self.set_cy(self.st.a < imm);
                if self.st.a != imm {
                    self.st.pc = target;
                }
                Ok(Continue)
            }
            0xB5 => {
                let dir = self.fetch8(bus)?;
                let target = self.rel_target(bus)?;
                let v = bus.read_direct(dir);
                self.set_cy(self.st.a < v);
                if self.st.a != v {
                    self.st.pc = target;
                }
                Ok(Continue)
            }
            0xD5 => {
                let dir = self.fetch8(bus)?;
                let target = self.rel_target(bus)?;
                let v = bus.read_direct(dir).wrapping_sub(1);
                bus.write_direct(dir, v);
                if v != 0 {
                    self.st.pc = target;
                }
                Ok(Continue)
            }
            0xD8..=0xDF => {
                let n = op & 0x07;
                let addr = self.rn_addr(n);
                let target = self.rel_target(bus)?;
                let v = bus.read_direct(addr).wrapping_sub(1);
                bus.write_direct(addr, v);
                if v != 0 {
                    self.st.pc = target;
                }
                Ok(Continue)
            }

            // ── 位操作 ──
            0xC3 => {
                self.set_cy(false);
                Ok(Continue)
            }
            0xD3 => {
                self.set_cy(true);
                Ok(Continue)
            }
            0xB3 => {
                let c = self.cy();
                self.set_cy(!c);
                Ok(Continue)
            }
            0xC2 | 0xD2 | 0xB2 => {
                let bit = self.fetch8(bus)?;
                let high = bus.read_bit(bit);
                let target = match op {
                    0xC2 => false,
                    0xD2 => true,
                    _ => !high,
                };
                bus.write_bit(bit, target);
                Ok(Continue)
            }
            0xA2 => {
                let bit = self.fetch8(bus)?;
                let v = bus.read_bit(bit);
                self.set_cy(v);
                Ok(Continue)
            }
            0x92 => {
                let bit = self.fetch8(bus)?;
                let c = self.cy();
                bus.write_bit(bit, c);
                Ok(Continue)
            }
            0x72 | 0x82 | 0xA0 | 0xB0 => {
                let bit = self.fetch8(bus)?;
                // 0xA0（ORL C,/bit）与 0xB0（ANL C,/bit）取反
                let mut v = bus.read_bit(bit);
                if op == 0xA0 || op == 0xB0 {
                    v = !v;
                }
                let new = match op {
                    0x72 | 0xA0 => self.cy() || v,
                    _ => self.cy() && v,
                };
                self.set_cy(new);
                Ok(Continue)
            }

            // ── 数据传送 ──
            0x74 => {
                self.st.a = self.fetch8(bus)?;
                Ok(Continue)
            }
            0x75 => {
                let dir = self.fetch8(bus)?;
                let imm = self.fetch8(bus)?;
                bus.write_direct(dir, imm);
                Ok(Continue)
            }
            0x78..=0x7F => {
                let n = op & 0x07;
                let imm = self.fetch8(bus)?;
                let addr = self.rn_addr(n);
                bus.write_direct(addr, imm);
                Ok(Continue)
            }
            0xE5 => {
                let dir = self.fetch8(bus)?;
                // 读 `SBUF(99H)` 的清 RI 副作用必须真的发生（`match console.read()` 依赖它）。
                self.st.a = if dir == 0x99 {
                    bus.read_sbuf()
                } else {
                    bus.read_direct(dir)
                };
                Ok(Continue)
            }
            0xF5 => {
                let dir = self.fetch8(bus)?;
                let a = self.st.a;
                bus.write_direct(dir, a);
                Ok(Continue)
            }
            0xE8..=0xEF => {
                let n = op & 0x07;
                let addr = self.rn_addr(n);
                self.st.a = bus.read_direct(addr);
                Ok(Continue)
            }
            0xF8..=0xFF => {
                let n = op & 0x07;
                let addr = self.rn_addr(n);
                let a = self.st.a;
                bus.write_direct(addr, a);
                Ok(Continue)
            }
            0xA8..=0xAF => {
                let n = op & 0x07;
                let dir = self.fetch8(bus)?;
                let addr = self.rn_addr(n);
                let v = bus.read_direct(dir);
                bus.write_direct(addr, v);
                Ok(Continue)
            }
            0x76..=0x77 => {
                let n = op & 0x01;
                let imm = self.fetch8(bus)?;
                let ri = bus.read_direct(self.rn_addr(n));
                bus.write_indirect(ri, imm);
                Ok(Continue)
            }
            0xE6..=0xE7 => {
                let n = op & 0x01;
                let ri = bus.read_direct(self.rn_addr(n));
                self.st.a = bus.read_indirect(ri);
                Ok(Continue)
            }
            0xF6..=0xF7 => {
                let n = op & 0x01;
                let ri = bus.read_direct(self.rn_addr(n));
                let a = self.st.a;
                bus.write_indirect(ri, a);
                Ok(Continue)
            }
            0x86..=0x87 => {
                let n = op & 0x01;
                let dir = self.fetch8(bus)?;
                let ri = bus.read_direct(self.rn_addr(n));
                let v = bus.read_indirect(ri);
                bus.write_direct(dir, v);
                Ok(Continue)
            }
            0xA6..=0xA7 => {
                let n = op & 0x01;
                let dir = self.fetch8(bus)?;
                let ri = bus.read_direct(self.rn_addr(n));
                let v = bus.read_direct(dir);
                bus.write_indirect(ri, v);
                Ok(Continue)
            }
            0xC5 => {
                let dir = self.fetch8(bus)?;
                let v = bus.read_direct(dir);
                bus.write_direct(dir, self.st.a);
                self.st.a = v;
                Ok(Continue)
            }
            0x90 => {
                bus.dptr = self.fetch16(bus)?;
                self.st.dptr = bus.dptr;
                Ok(Continue)
            }
            0xA3 => {
                bus.dptr = bus.dptr.wrapping_add(1);
                self.st.dptr = bus.dptr;
                Ok(Continue)
            }
            0xE0 => {
                let addr = self.st.dptr;
                self.st.a = bus.movx_read(addr)?;
                Ok(Continue)
            }
            0xF0 => {
                let addr = self.st.dptr;
                let a = self.st.a;
                bus.movx_write(addr, a)?;
                Ok(Continue)
            }
            0xC0 => {
                let dir = self.fetch8(bus)?;
                let v = bus.read_direct(dir);
                self.push(bus, v);
                Ok(Continue)
            }
            0xD0 => {
                let dir = self.fetch8(bus)?;
                let v = self.pop(bus);
                bus.write_direct(dir, v);
                Ok(Continue)
            }

            // ── 逻辑/算术 ──
            0xA4 => {
                // MUL AB：A×B ⇒ BA（A=低 8 位、B=高 8 位）；CY=0；B≠0 ⇒ OV=1。
                let prod = u16::from(self.st.a) * u16::from(bus.read_direct(0xF0));
                self.st.a = (prod & 0xFF) as u8;
                bus.write_direct(0xF0, (prod >> 8) as u8);
                self.set_cy(false);
                self.set_ov(prod > 0xFF);
                Ok(Continue)
            }
            0x84 => {
                // DIV AB：A/B ⇒ 商在 A、余数在 B；B=0 ⇒ OV=1（A/B 不变）。
                let a = self.st.a;
                let b = bus.read_direct(0xF0);
                match a.checked_div(b) {
                    Some(q) => {
                        self.st.a = q;
                        bus.write_direct(0xF0, a % b);
                        self.set_ov(false);
                    }
                    None => self.set_ov(true),
                }
                self.set_cy(false);
                Ok(Continue)
            }
            0xC4 => {
                // SWAP A：高低半字节交换。
                let a = self.st.a;
                self.st.a = a.rotate_right(4);
                Ok(Continue)
            }
            0xE4 => {
                self.st.a = 0;
                Ok(Continue)
            }
            0xF4 => {
                self.st.a = !self.st.a;
                Ok(Continue)
            }
            0x04 => {
                self.st.a = self.inc(self.st.a);
                Ok(Continue)
            }
            0x14 => {
                self.st.a = self.dec(self.st.a);
                Ok(Continue)
            }
            0x05 => {
                let dir = self.fetch8(bus)?;
                let v = bus.read_direct(dir);
                bus.write_direct(dir, self.inc(v));
                Ok(Continue)
            }
            0x15 => {
                let dir = self.fetch8(bus)?;
                let v = bus.read_direct(dir);
                bus.write_direct(dir, self.dec(v));
                Ok(Continue)
            }
            0x08..=0x0F => {
                let n = op & 0x07;
                let addr = self.rn_addr(n);
                let v = bus.read_direct(addr);
                bus.write_direct(addr, self.inc(v));
                Ok(Continue)
            }
            0x18..=0x1F => {
                let n = op & 0x07;
                let addr = self.rn_addr(n);
                let v = bus.read_direct(addr);
                bus.write_direct(addr, self.dec(v));
                Ok(Continue)
            }
            0x06..=0x07 => {
                let n = op & 0x01;
                let ri = bus.read_direct(self.rn_addr(n));
                let v = bus.read_indirect(ri);
                bus.write_indirect(ri, self.inc(v));
                Ok(Continue)
            }
            0x16..=0x17 => {
                let n = op & 0x01;
                let ri = bus.read_direct(self.rn_addr(n));
                let v = bus.read_indirect(ri);
                bus.write_indirect(ri, self.dec(v));
                Ok(Continue)
            }
            0x03 => {
                let a = self.st.a;
                self.st.a = a.rotate_right(1);
                Ok(Continue)
            }
            0x13 => {
                let a = self.st.a;
                let c = self.cy();
                self.st.a = (a >> 1) | if c { 0x80 } else { 0 };
                self.set_cy(a & 0x01 != 0);
                Ok(Continue)
            }
            0x23 => {
                let a = self.st.a;
                self.st.a = a.rotate_left(1);
                Ok(Continue)
            }
            0x33 => {
                let a = self.st.a;
                let c = self.cy();
                self.st.a = (a << 1) | u8::from(c);
                self.set_cy(a & 0x80 != 0);
                Ok(Continue)
            }
            0x24 => {
                let imm = self.fetch8(bus)?;
                self.add_a(imm, false);
                Ok(Continue)
            }
            0x34 => {
                let imm = self.fetch8(bus)?;
                self.add_a(imm, true);
                Ok(Continue)
            }
            0x94 => {
                let imm = self.fetch8(bus)?;
                self.subb_a(imm);
                Ok(Continue)
            }
            0x25 => {
                let dir = self.fetch8(bus)?;
                let v = bus.read_direct(dir);
                self.add_a(v, false);
                Ok(Continue)
            }
            0x35 => {
                let dir = self.fetch8(bus)?;
                let v = bus.read_direct(dir);
                self.add_a(v, true);
                Ok(Continue)
            }
            0x95 => {
                let dir = self.fetch8(bus)?;
                let v = bus.read_direct(dir);
                self.subb_a(v);
                Ok(Continue)
            }
            0x43 | 0x53 => {
                let dir = self.fetch8(bus)?;
                let imm = self.fetch8(bus)?;
                let v = bus.read_direct(dir);
                let new = if op == 0x43 { v | imm } else { v & imm };
                bus.write_direct(dir, new);
                Ok(Continue)
            }
            0x42 | 0x52 => {
                let dir = self.fetch8(bus)?;
                let v = bus.read_direct(dir);
                let a = self.st.a;
                let new = if op == 0x42 { v | a } else { v & a };
                bus.write_direct(dir, new);
                Ok(Continue)
            }
            0x44 | 0x54 => {
                let imm = self.fetch8(bus)?;
                self.st.a = if op == 0x44 { self.st.a | imm } else { self.st.a & imm };
                Ok(Continue)
            }
            0x62 | 0x63 => {
                // XRL direct,A / XRL direct,#imm
                let dir = self.fetch8(bus)?;
                let operand = if op == 0x62 {
                    self.st.a
                } else {
                    self.fetch8(bus)?
                };
                let v = bus.read_direct(dir);
                bus.write_direct(dir, v ^ operand);
                Ok(Continue)
            }
            0x64 => {
                let imm = self.fetch8(bus)?;
                self.st.a ^= imm;
                Ok(Continue)
            }
            0x65 => {
                let dir = self.fetch8(bus)?;
                let v = bus.read_direct(dir);
                self.st.a ^= v;
                Ok(Continue)
            }
            0x66 | 0x67 => {
                let n = op & 0x01;
                let ri = bus.read_direct(self.rn_addr(n));
                let v = bus.read_indirect(ri);
                self.st.a ^= v;
                Ok(Continue)
            }
            0x68..=0x6F => {
                let n = op & 0x07;
                let addr = self.rn_addr(n);
                let v = bus.read_direct(addr);
                self.st.a ^= v;
                Ok(Continue)
            }
            0x45 | 0x55 => {
                let dir = self.fetch8(bus)?;
                let v = bus.read_direct(dir);
                self.st.a = if op == 0x45 { self.st.a | v } else { self.st.a & v };
                Ok(Continue)
            }

            other => Err(Fault::new(
                FaultKind::UnimplementedInstruction,
                format!(
                    "MCS-51 指令 0x{other:02X} 未实现（PC=0x{pc0:04X}）；\
                     zs-mcs51 目前只覆盖 zhul 8051 后端产物用到的子集，见 crate 文档"
                ),
            )
            .field("opcode", format!("0x{other:02X}"))
            .field("pc", format!("0x{pc0:04X}"))),
        }
    }
}

/// **近似机器周期表**（MCS-51 经典时序；仿真级，用于定时器/虚拟时间，不声称与硅上一致）：
/// 1 字节多为 1 周期；`MOV direct,#imm` / 移动类 2 字节 2 周期；3 字节 2 周期；
/// `MOVX` +1；`LJMP/LCALL/RET/RETI/PUSH/POP` 2 周期；`MUL/AB` 4 周期（未实现但留位）。
fn cycles_for(op: u8, len: usize) -> u8 {
    let base = match len {
        1 => 1,
        2 => {
            if op == 0x75 {
                2 // MOV direct,#imm
            } else {
                1
            }
        }
        _ => 2,
    };
    match op {
        0x02 | 0x12 | 0x22 | 0x32 | 0xC0 | 0xD0 | 0xA3 => 2,
        0xA4 | 0x84 => 4, // MUL AB / DIV AB
        0xE0 | 0xF0 => base + 1, // MOVX
        _ => base,
    }
}
