//! RISC-V RV32IMC 指令解码与执行核（含基础机器态 CSR）。

use zs_core::error::{Fault, FaultKind, Result};

use crate::bus::Bus;

/// CPU 状态快照。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CpuState {
    pub x: [u32; 32],
    pub pc: u32,
    pub mstatus: u32,
    pub mie: u32,
    pub mtvec: u32,
    pub mepc: u32,
    pub mcause: u32,
    pub mip: u32,
    pub mhartid: u32,
    pub steps: u64,
    pub cycles: u64,
}

/// 单步执行结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Continue,
    /// 执行到 `EBREAK` / `C.EBREAK` 且 `stop_on_ebreak == true`。
    Halted,
}

/// RV32IMC CPU。
#[derive(Debug, Clone)]
pub struct Cpu {
    pub x: [u32; 32],
    pub pc: u32,
    pub mstatus: u32,
    pub mie: u32,
    pub mtvec: u32,
    pub mscratch: u32,
    pub mepc: u32,
    pub mcause: u32,
    pub mtval: u32,
    pub mip: u32,
    pub mhartid: u32,
    pub steps: u64,
    pub cycles: u64,
    pub stop_on_ebreak: bool,
}

impl Cpu {
    pub fn new(entry: u32, sp: u32) -> Self {
        let mut x = [0u32; 32];
        x[2] = sp;
        Self {
            x,
            pc: entry & !1,
            mstatus: 0,
            mie: 0,
            mtvec: 0,
            mscratch: 0,
            mepc: 0,
            mcause: 0,
            mtval: 0,
            mip: 0,
            mhartid: 0,
            steps: 0,
            cycles: 0,
            stop_on_ebreak: true,
        }
    }

    pub fn state(&self) -> CpuState {
        CpuState {
            x: self.x,
            pc: self.pc,
            mstatus: self.mstatus,
            mie: self.mie,
            mtvec: self.mtvec,
            mepc: self.mepc,
            mcause: self.mcause,
            mip: self.mip,
            mhartid: self.mhartid,
            steps: self.steps,
            cycles: self.cycles,
        }
    }

    #[inline]
    fn reg(&self, idx: usize) -> u32 {
        if idx == 0 {
            0
        } else {
            self.x[idx]
        }
    }

    #[inline]
    fn set_reg(&mut self, idx: usize, val: u32) {
        if idx != 0 {
            self.x[idx] = val;
        }
    }

    fn illegal(&self, pc: u32, insn: u32) -> Fault {
        Fault::new(
            FaultKind::IllegalInstruction,
            format!("RISC-V 非法指令 0x{insn:08X}（PC=0x{pc:08X}）"),
        )
        .field("pc", format!("0x{pc:08X}"))
        .field("insn", format!("0x{insn:08X}"))
    }

    fn read_csr(&self, csr: u32) -> u32 {
        match csr {
            0x300 => self.mstatus,
            0x301 => 0x4000_1104, // RV32IMC
            0x304 => self.mie,
            0x305 => self.mtvec,
            0x340 => self.mscratch,
            0x341 => self.mepc,
            0x342 => self.mcause,
            0x343 => self.mtval,
            0x344 => self.mip,
            0xB00 | 0xC00 => self.cycles as u32,
            0xB80 | 0xC80 => (self.cycles >> 32) as u32,
            0xB02 | 0xC02 => self.steps as u32,
            0xB82 | 0xC82 => (self.steps >> 32) as u32,
            0xF14 => self.mhartid,
            _ => 0,
        }
    }

    fn write_csr(&mut self, csr: u32, val: u32) {
        match csr {
            0x300 => self.mstatus = val,
            0x304 => self.mie = val,
            0x305 => self.mtvec = val,
            0x340 => self.mscratch = val,
            0x341 => self.mepc = val,
            0x342 => self.mcause = val,
            0x343 => self.mtval = val,
            0x344 => self.mip = val,
            _ => {}
        }
    }

    fn trap(&mut self, pc: u32, cause: u32, tval: u32) {
        self.mepc = pc;
        self.mcause = cause;
        self.mtval = tval;
        // 保存 MIE 到 MPIE (bit 7)，关 MIE (bit 3)，MPP=3 (bits 12:11)
        let mie = (self.mstatus >> 3) & 1;
        self.mstatus = (self.mstatus & !((1 << 3) | (1 << 7) | (0x3 << 11)))
            | (mie << 7)
            | (0x3 << 11);
        self.pc = self.mtvec & !0x3;
    }

    /// 执行一条指令（16 位压缩或 32 位标准）。
    pub fn step(&mut self, bus: &mut Bus) -> Result<Step> {
        let pc = self.pc;
        let h0 = bus.fetch16(pc)?;

        if (h0 & 0x03) != 0x03 {
            self.steps += 1;
            self.cycles += 1;
            return self.step_compressed(pc, h0, bus);
        }

        let h1 = bus.fetch16(pc.wrapping_add(2))?;
        let insn = (u32::from(h1) << 16) | u32::from(h0);
        self.steps += 1;
        self.cycles += 1;
        self.step_32(pc, insn, bus)
    }

    fn step_32(&mut self, pc: u32, insn: u32, bus: &mut Bus) -> Result<Step> {
        let opcode = insn & 0x7F;
        let rd = ((insn >> 7) & 0x1F) as usize;
        let funct3 = (insn >> 12) & 0x7;
        let rs1 = ((insn >> 15) & 0x1F) as usize;
        let rs2 = ((insn >> 20) & 0x1F) as usize;
        let funct7 = (insn >> 25) & 0x7F;
        let next_pc = pc.wrapping_add(4);

        match opcode {
            // LUI
            0x37 => {
                self.set_reg(rd, insn & 0xFFFF_F000);
                self.pc = next_pc;
                Ok(Step::Continue)
            }
            // AUIPC
            0x17 => {
                self.set_reg(rd, pc.wrapping_add(insn & 0xFFFF_F000));
                self.pc = next_pc;
                Ok(Step::Continue)
            }
            // JAL
            0x6F => {
                let imm = imm_j(insn);
                self.set_reg(rd, next_pc);
                self.pc = pc.wrapping_add(imm);
                Ok(Step::Continue)
            }
            // JALR
            0x67 => {
                if funct3 != 0 {
                    return Err(self.illegal(pc, insn));
                }
                let imm = imm_i(insn);
                let target = self.reg(rs1).wrapping_add(imm) & !1;
                self.set_reg(rd, next_pc);
                self.pc = target;
                Ok(Step::Continue)
            }
            // BRANCH
            0x63 => {
                let a = self.reg(rs1);
                let b = self.reg(rs2);
                let take = match funct3 {
                    0 => a == b,
                    1 => a != b,
                    4 => (a as i32) < (b as i32),
                    5 => (a as i32) >= (b as i32),
                    6 => a < b,
                    7 => a >= b,
                    _ => return Err(self.illegal(pc, insn)),
                };
                self.pc = if take {
                    pc.wrapping_add(imm_b(insn))
                } else {
                    next_pc
                };
                Ok(Step::Continue)
            }
            // LOAD
            0x03 => {
                let addr = self.reg(rs1).wrapping_add(imm_i(insn));
                let val = match funct3 {
                    0 => (bus.read8(addr)? as i8) as i32 as u32,  // LB
                    1 => (bus.read16(addr)? as i16) as i32 as u32, // LH
                    2 => bus.read32(addr)?,                        // LW
                    4 => u32::from(bus.read8(addr)?),              // LBU
                    5 => u32::from(bus.read16(addr)?),             // LHU
                    _ => return Err(self.illegal(pc, insn)),
                };
                self.set_reg(rd, val);
                self.pc = next_pc;
                Ok(Step::Continue)
            }
            // STORE
            0x23 => {
                let addr = self.reg(rs1).wrapping_add(imm_s(insn));
                let val = self.reg(rs2);
                match funct3 {
                    0 => bus.write8(addr, (val & 0xFF) as u8)?,
                    1 => bus.write16(addr, (val & 0xFFFF) as u16)?,
                    2 => bus.write32(addr, val)?,
                    _ => return Err(self.illegal(pc, insn)),
                }
                self.pc = next_pc;
                Ok(Step::Continue)
            }
            // OP-IMM
            0x13 => {
                let a = self.reg(rs1);
                let imm = imm_i(insn);
                let shamt = (insn >> 20) & 0x1F;
                let res = match funct3 {
                    0 => a.wrapping_add(imm),                           // ADDI
                    2 => u32::from((a as i32) < (imm as i32)),          // SLTI
                    3 => u32::from(a < imm),                            // SLTIU
                    4 => a ^ imm,                                       // XORI
                    6 => a | imm,                                       // ORI
                    7 => a & imm,                                       // ANDI
                    1 => {
                        if funct7 != 0x00 {
                            return Err(self.illegal(pc, insn));
                        }
                        a << shamt                                      // SLLI
                    }
                    5 => match funct7 {
                        0x00 => a >> shamt,                             // SRLI
                        0x20 => ((a as i32) >> shamt) as u32,           // SRAI
                        _ => return Err(self.illegal(pc, insn)),
                    },
                    _ => return Err(self.illegal(pc, insn)),
                };
                self.set_reg(rd, res);
                self.pc = next_pc;
                Ok(Step::Continue)
            }
            // OP (RV32I + RV32M)
            0x33 => {
                let a = self.reg(rs1);
                let b = self.reg(rs2);
                let res = match (funct7, funct3) {
                    (0x00, 0) => a.wrapping_add(b),                     // ADD
                    (0x20, 0) => a.wrapping_sub(b),                     // SUB
                    (0x00, 1) => a << (b & 0x1F),                       // SLL
                    (0x00, 2) => u32::from((a as i32) < (b as i32)),    // SLT
                    (0x00, 3) => u32::from(a < b),                      // SLTU
                    (0x00, 4) => a ^ b,                                 // XOR
                    (0x00, 5) => a >> (b & 0x1F),                       // SRL
                    (0x20, 5) => ((a as i32) >> (b & 0x1F)) as u32,     // SRA
                    (0x00, 6) => a | b,                                 // OR
                    (0x00, 7) => a & b,                                 // AND
                    // RV32M
                    (0x01, 0) => a.wrapping_mul(b),                     // MUL
                    (0x01, 1) => {
                        ((i64::from(a as i32).wrapping_mul(i64::from(b as i32))) >> 32) as u32
                    } // MULH
                    (0x01, 2) => {
                        ((i64::from(a as i32).wrapping_mul(i64::from(b))) >> 32) as u32
                    } // MULHSU
                    (0x01, 3) => ((u64::from(a).wrapping_mul(u64::from(b))) >> 32) as u32, // MULHU
                    (0x01, 4) => {
                        // DIV
                        let sa = a as i32;
                        let sb = b as i32;
                        if sb == 0 {
                            u32::MAX
                        } else if sa == i32::MIN && sb == -1 {
                            i32::MIN as u32
                        } else {
                            (sa / sb) as u32
                        }
                    }
                    (0x01, 5) => a.checked_div(b).unwrap_or(u32::MAX), // DIVU
                    (0x01, 6) => {
                        // REM
                        let sa = a as i32;
                        let sb = b as i32;
                        if sb == 0 {
                            a
                        } else if sa == i32::MIN && sb == -1 {
                            0
                        } else {
                            (sa % sb) as u32
                        }
                    }
                    (0x01, 7) => a.checked_rem(b).unwrap_or(a), // REMU
                    _ => return Err(self.illegal(pc, insn)),
                };
                self.set_reg(rd, res);
                self.pc = next_pc;
                Ok(Step::Continue)
            }
            // MISC-MEM (FENCE / FENCE.I)
            0x0F => {
                if funct3 == 0 || funct3 == 1 {
                    self.pc = next_pc;
                    Ok(Step::Continue)
                } else {
                    Err(self.illegal(pc, insn))
                }
            }
            // SYSTEM
            0x73 => {
                let csr = insn >> 20;
                match funct3 {
                    0 => match insn {
                        // ECALL
                        0x0000_0073 => {
                            if self.mtvec != 0 {
                                self.trap(pc, 11, 0);
                                Ok(Step::Continue)
                            } else {
                                Ok(Step::Halted)
                            }
                        }
                        // EBREAK
                        0x0010_0073 => {
                            if self.stop_on_ebreak {
                                self.pc = pc;
                                Ok(Step::Halted)
                            } else {
                                self.trap(pc, 3, pc);
                                Ok(Step::Continue)
                            }
                        }
                        // MRET
                        0x3020_0073 => {
                            let mpie = (self.mstatus >> 7) & 1;
                            self.mstatus = (self.mstatus & !(1 << 3)) | (mpie << 3) | (1 << 7);
                            self.pc = self.mepc;
                            Ok(Step::Continue)
                        }
                        // WFI
                        0x1050_0073 => {
                            self.pc = next_pc;
                            Ok(Step::Continue)
                        }
                        _ => Err(self.illegal(pc, insn)),
                    },
                    // CSRRW
                    1 => {
                        let new_val = self.reg(rs1);
                        let old = if rd != 0 { self.read_csr(csr) } else { 0 };
                        self.write_csr(csr, new_val);
                        self.set_reg(rd, old);
                        self.pc = next_pc;
                        Ok(Step::Continue)
                    }
                    // CSRRS
                    2 => {
                        let old = self.read_csr(csr);
                        let mask = self.reg(rs1);
                        if rs1 != 0 {
                            self.write_csr(csr, old | mask);
                        }
                        self.set_reg(rd, old);
                        self.pc = next_pc;
                        Ok(Step::Continue)
                    }
                    // CSRRC
                    3 => {
                        let old = self.read_csr(csr);
                        let mask = self.reg(rs1);
                        if rs1 != 0 {
                            self.write_csr(csr, old & !mask);
                        }
                        self.set_reg(rd, old);
                        self.pc = next_pc;
                        Ok(Step::Continue)
                    }
                    // CSRRWI
                    5 => {
                        let zimm = rs1 as u32;
                        let old = if rd != 0 { self.read_csr(csr) } else { 0 };
                        self.write_csr(csr, zimm);
                        self.set_reg(rd, old);
                        self.pc = next_pc;
                        Ok(Step::Continue)
                    }
                    // CSRRSI
                    6 => {
                        let zimm = rs1 as u32;
                        let old = self.read_csr(csr);
                        if zimm != 0 {
                            self.write_csr(csr, old | zimm);
                        }
                        self.set_reg(rd, old);
                        self.pc = next_pc;
                        Ok(Step::Continue)
                    }
                    // CSRRCI
                    7 => {
                        let zimm = rs1 as u32;
                        let old = self.read_csr(csr);
                        if zimm != 0 {
                            self.write_csr(csr, old & !zimm);
                        }
                        self.set_reg(rd, old);
                        self.pc = next_pc;
                        Ok(Step::Continue)
                    }
                    _ => Err(self.illegal(pc, insn)),
                }
            }
            _ => Err(self.illegal(pc, insn)),
        }
    }

    fn step_compressed(&mut self, pc: u32, h: u16, bus: &mut Bus) -> Result<Step> {
        let op = h & 0x3;
        let funct3 = (h >> 13) & 0x7;
        let next_pc = pc.wrapping_add(2);
        let hw = u32::from(h);

        match op {
            // Q0
            0b00 => match funct3 {
                // C.ADDI4SPN
                0b000 => {
                    let nzuimm = (((hw >> 7) & 0xF) << 6)
                        | (((hw >> 11) & 0x3) << 4)
                        | (((hw >> 5) & 1) << 3)
                        | (((hw >> 6) & 1) << 2);
                    if nzuimm == 0 {
                        return Err(self.illegal(pc, hw));
                    }
                    let rd = 8 + ((hw >> 2) & 0x7) as usize;
                    self.set_reg(rd, self.reg(2).wrapping_add(nzuimm));
                    self.pc = next_pc;
                    Ok(Step::Continue)
                }
                // C.LW
                0b010 => {
                    let offset = (((hw >> 5) & 1) << 6)
                        | (((hw >> 10) & 0x7) << 3)
                        | (((hw >> 6) & 1) << 2);
                    let rs1 = 8 + ((hw >> 7) & 0x7) as usize;
                    let rd = 8 + ((hw >> 2) & 0x7) as usize;
                    let addr = self.reg(rs1).wrapping_add(offset);
                    let val = bus.read32(addr)?;
                    self.set_reg(rd, val);
                    self.pc = next_pc;
                    Ok(Step::Continue)
                }
                // C.SW
                0b110 => {
                    let offset = (((hw >> 5) & 1) << 6)
                        | (((hw >> 10) & 0x7) << 3)
                        | (((hw >> 6) & 1) << 2);
                    let rs1 = 8 + ((hw >> 7) & 0x7) as usize;
                    let rs2 = 8 + ((hw >> 2) & 0x7) as usize;
                    let addr = self.reg(rs1).wrapping_add(offset);
                    bus.write32(addr, self.reg(rs2))?;
                    self.pc = next_pc;
                    Ok(Step::Continue)
                }
                _ => Err(self.illegal(pc, hw)),
            },
            // Q1
            0b01 => match funct3 {
                // C.NOP / C.ADDI
                0b000 => {
                    let rd = ((hw >> 7) & 0x1F) as usize;
                    let imm = sign_ext((((hw >> 12) & 1) << 5) | ((hw >> 2) & 0x1F), 6);
                    if rd != 0 {
                        self.set_reg(rd, self.reg(rd).wrapping_add(imm));
                    }
                    self.pc = next_pc;
                    Ok(Step::Continue)
                }
                // C.JAL
                0b001 => {
                    let imm = c_j_imm(hw);
                    self.set_reg(1, next_pc);
                    self.pc = pc.wrapping_add(imm);
                    Ok(Step::Continue)
                }
                // C.LI
                0b010 => {
                    let rd = ((hw >> 7) & 0x1F) as usize;
                    let imm = sign_ext((((hw >> 12) & 1) << 5) | ((hw >> 2) & 0x1F), 6);
                    self.set_reg(rd, imm);
                    self.pc = next_pc;
                    Ok(Step::Continue)
                }
                // C.ADDI16SP / C.LUI
                0b011 => {
                    let rd = ((hw >> 7) & 0x1F) as usize;
                    if rd == 2 {
                        let nzimm = sign_ext(
                            (((hw >> 12) & 1) << 9)
                                | (((hw >> 3) & 0x3) << 7)
                                | (((hw >> 5) & 1) << 6)
                                | (((hw >> 2) & 1) << 5)
                                | (((hw >> 6) & 1) << 4),
                            10,
                        );
                        if nzimm == 0 {
                            return Err(self.illegal(pc, hw));
                        }
                        self.set_reg(2, self.reg(2).wrapping_add(nzimm));
                    } else {
                        let nzimm = sign_ext(
                            (((hw >> 12) & 1) << 17) | (((hw >> 2) & 0x1F) << 12),
                            18,
                        );
                        if rd == 0 || nzimm == 0 {
                            return Err(self.illegal(pc, hw));
                        }
                        self.set_reg(rd, nzimm);
                    }
                    self.pc = next_pc;
                    Ok(Step::Continue)
                }
                // C.SRLI / C.SRAI / C.ANDI / C.SUB / C.XOR / C.OR / C.AND
                0b100 => {
                    let sub = (hw >> 10) & 0x3;
                    let rd = 8 + ((hw >> 7) & 0x7) as usize;
                    match sub {
                        0b00 => {
                            if (hw >> 12) & 1 != 0 {
                                return Err(self.illegal(pc, hw));
                            }
                            let shamt = (hw >> 2) & 0x1F;
                            self.set_reg(rd, self.reg(rd) >> shamt);
                        }
                        0b01 => {
                            if (hw >> 12) & 1 != 0 {
                                return Err(self.illegal(pc, hw));
                            }
                            let shamt = (hw >> 2) & 0x1F;
                            self.set_reg(rd, ((self.reg(rd) as i32) >> shamt) as u32);
                        }
                        0b10 => {
                            let imm = sign_ext((((hw >> 12) & 1) << 5) | ((hw >> 2) & 0x1F), 6);
                            self.set_reg(rd, self.reg(rd) & imm);
                        }
                        0b11 => {
                            if (hw >> 12) & 1 != 0 {
                                return Err(self.illegal(pc, hw));
                            }
                            let rs2 = 8 + ((hw >> 2) & 0x7) as usize;
                            let op2 = (hw >> 5) & 0x3;
                            let a = self.reg(rd);
                            let b = self.reg(rs2);
                            let res = match op2 {
                                0b00 => a.wrapping_sub(b),
                                0b01 => a ^ b,
                                0b10 => a | b,
                                _ => a & b,
                            };
                            self.set_reg(rd, res);
                        }
                        _ => unreachable!(),
                    }
                    self.pc = next_pc;
                    Ok(Step::Continue)
                }
                // C.J
                0b101 => {
                    let imm = c_j_imm(hw);
                    self.pc = pc.wrapping_add(imm);
                    Ok(Step::Continue)
                }
                // C.BEQZ
                0b110 => {
                    let rs1 = 8 + ((hw >> 7) & 0x7) as usize;
                    let imm = c_b_imm(hw);
                    self.pc = if self.reg(rs1) == 0 {
                        pc.wrapping_add(imm)
                    } else {
                        next_pc
                    };
                    Ok(Step::Continue)
                }
                // C.BNEZ
                0b111 => {
                    let rs1 = 8 + ((hw >> 7) & 0x7) as usize;
                    let imm = c_b_imm(hw);
                    self.pc = if self.reg(rs1) != 0 {
                        pc.wrapping_add(imm)
                    } else {
                        next_pc
                    };
                    Ok(Step::Continue)
                }
                _ => Err(self.illegal(pc, hw)),
            },
            // Q2
            0b10 => match funct3 {
                // C.SLLI
                0b000 => {
                    if (hw >> 12) & 1 != 0 {
                        return Err(self.illegal(pc, hw));
                    }
                    let rd = ((hw >> 7) & 0x1F) as usize;
                    let shamt = (hw >> 2) & 0x1F;
                    self.set_reg(rd, self.reg(rd) << shamt);
                    self.pc = next_pc;
                    Ok(Step::Continue)
                }
                // C.LWSP
                0b010 => {
                    let rd = ((hw >> 7) & 0x1F) as usize;
                    if rd == 0 {
                        return Err(self.illegal(pc, hw));
                    }
                    let offset = (((hw >> 2) & 0x3) << 6)
                        | (((hw >> 12) & 1) << 5)
                        | (((hw >> 4) & 0x7) << 2);
                    let addr = self.reg(2).wrapping_add(offset);
                    let val = bus.read32(addr)?;
                    self.set_reg(rd, val);
                    self.pc = next_pc;
                    Ok(Step::Continue)
                }
                // C.JR / C.MV / C.EBREAK / C.JALR / C.ADD
                0b100 => {
                    let bit12 = (hw >> 12) & 1;
                    let rs1 = ((hw >> 7) & 0x1F) as usize;
                    let rs2 = ((hw >> 2) & 0x1F) as usize;
                    match (bit12, rs1, rs2) {
                        (0, 0, 0) => return Err(self.illegal(pc, hw)),
                        (0, _, 0) => {
                            // C.JR
                            self.pc = self.reg(rs1) & !1;
                        }
                        (0, _, _) => {
                            // C.MV
                            self.set_reg(rs1, self.reg(rs2));
                            self.pc = next_pc;
                        }
                        (1, 0, 0) => {
                            // C.EBREAK
                            if self.stop_on_ebreak {
                                self.pc = pc;
                                return Ok(Step::Halted);
                            }
                            self.trap(pc, 3, pc);
                        }
                        (1, _, 0) => {
                            // C.JALR
                            let target = self.reg(rs1) & !1;
                            self.set_reg(1, next_pc);
                            self.pc = target;
                        }
                        (1, _, _) => {
                            // C.ADD
                            let sum = self.reg(rs1).wrapping_add(self.reg(rs2));
                            self.set_reg(rs1, sum);
                            self.pc = next_pc;
                        }
                        _ => return Err(self.illegal(pc, hw)),
                    }
                    Ok(Step::Continue)
                }
                // C.SWSP
                0b110 => {
                    let rs2 = ((hw >> 2) & 0x1F) as usize;
                    let offset = (((hw >> 7) & 0x3) << 6) | (((hw >> 9) & 0xF) << 2);
                    let addr = self.reg(2).wrapping_add(offset);
                    bus.write32(addr, self.reg(rs2))?;
                    self.pc = next_pc;
                    Ok(Step::Continue)
                }
                _ => Err(self.illegal(pc, hw)),
            },
            _ => Err(self.illegal(pc, hw)),
        }
    }
}

#[inline]
fn sign_ext(val: u32, bits: u32) -> u32 {
    let shift = 32 - bits;
    (((val << shift) as i32) >> shift) as u32
}

#[inline]
fn imm_i(insn: u32) -> u32 {
    sign_ext(insn >> 20, 12)
}

#[inline]
fn imm_s(insn: u32) -> u32 {
    sign_ext(((insn >> 25) << 5) | ((insn >> 7) & 0x1F), 12)
}

#[inline]
fn imm_b(insn: u32) -> u32 {
    let v = (((insn >> 31) & 1) << 12)
        | (((insn >> 7) & 1) << 11)
        | (((insn >> 25) & 0x3F) << 5)
        | (((insn >> 8) & 0xF) << 1);
    sign_ext(v, 13)
}

#[inline]
fn imm_j(insn: u32) -> u32 {
    let v = (((insn >> 31) & 1) << 20)
        | (((insn >> 12) & 0xFF) << 12)
        | (((insn >> 20) & 1) << 11)
        | (((insn >> 21) & 0x3FF) << 1);
    sign_ext(v, 21)
}

#[inline]
fn c_j_imm(hw: u32) -> u32 {
    let v = (((hw >> 12) & 1) << 11)
        | (((hw >> 8) & 1) << 10)
        | (((hw >> 9) & 0x3) << 8)
        | (((hw >> 6) & 1) << 7)
        | (((hw >> 7) & 1) << 6)
        | (((hw >> 2) & 1) << 5)
        | (((hw >> 11) & 1) << 4)
        | (((hw >> 3) & 0x7) << 1);
    sign_ext(v, 12)
}

#[inline]
fn c_b_imm(hw: u32) -> u32 {
    let v = (((hw >> 12) & 1) << 8)
        | (((hw >> 5) & 0x3) << 6)
        | (((hw >> 2) & 1) << 5)
        | (((hw >> 10) & 0x3) << 3)
        | (((hw >> 3) & 0x3) << 1);
    sign_ext(v, 9)
}
