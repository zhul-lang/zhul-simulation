//! Xtensa（LX106）指令解码与执行：只覆盖 ESP8266 `ZL8266-ALIVE` 自证程序用到的子集。
//!
//! **编码事实**：Espressif《Overview of Xtensa ISA》v0021604 §2.4/§3 与 Tensilica
//! ISA Reference Manual 2010（zhul 仓库 vendor 版）。格式（小端，24 位指令）：
//!
//! * `RRI8`：`imm8[23:16] op1[15:12] s[11:8] t[7:4] op0[3:0]`
//! * `BRI12`：`imm12[23:12] s[11:8] m[7:4] n[3:0]`
//! * `CALL`：`imm18[23:6] n[5:4] op0[3:0]`
//! * `RI16`：`imm16[23:8] t[7:4] op0[3:0]`
//!
//! **两处单位陷阱**（RM 原文见 `zl-cgen-xtensa/src/isa.rs`）：
//! `L32I/S32I` 的 `imm8` 零扩展后**左移 2 位**；`J` 的偏移是**字节**、`CALL0` 的是**字**。

use zs_core::error::{Fault, FaultKind, Result};

use crate::bus::Bus;

/// CPU 状态快照。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CpuState {
    pub pc: u32,
    /// `SAR`（移位量特殊寄存器；由 `SSL/SSR/SSAI/SSA8L` 设置，`SLL/SRL/SRA` 消费）。
    pub sar: u32,
    pub steps: u64,
    pub cycles: u64,
}

/// 单步结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Continue,
    /// 全零字（`ILL`）：`Config::stop_on_ill` 决定是收尾还是报错。
    Halted,
}

/// Xtensa CPU（非窗口 ABI 的 `call0` 子集）。
#[derive(Debug, Clone)]
pub struct Cpu {
    /// `a0..a15`。
    pub a: [u32; 16],
    pub pc: u32,
    /// `SAR`（移位量特殊寄存器；由 `SSL/SSR/SSAI/SSA8L` 设置，`SLL/SRL/SRA` 消费）。
    pub sar: u32,
    pub steps: u64,
    pub cycles: u64,
}

impl Cpu {
    pub fn new(entry: u32) -> Self {
        Self {
            a: [0; 16],
            pc: entry & !3,
            sar: 0,
            steps: 0,
            cycles: 0,
        }
    }

    pub fn state(&self) -> CpuState {
        CpuState {
            pc: self.pc,
            sar: self.sar,
            steps: self.steps,
            cycles: self.cycles,
        }
    }

    fn fault(&self, w: u32, pc: u32) -> Fault {
        Fault::new(
            FaultKind::UnimplementedInstruction,
            format!(
                "Xtensa 指令 0x{w:06X} 未实现（PC=0x{pc:08X}）；zs-xtensa 只覆盖 ESP8266 自证程序用到的子集，见 crate 文档"
            ),
        )
    }

    /// 执行一条指令（24 位）。
    pub fn step(&mut self, bus: &mut Bus) -> Result<Step> {
        let pc = self.pc;
        let w = bus.fetch_instr(pc).ok_or_else(|| {
            Fault::new(
                FaultKind::Unmapped,
                format!("Xtensa 取指越界：PC=0x{pc:08X} 不在任何已装入分段"),
            )
        })?;
        self.pc = pc.wrapping_add(3);
        self.steps += 1;
        self.cycles += 1;
        let op0 = w & 0xF;
        let t = ((w >> 4) & 0xF) as usize;
        let s = ((w >> 8) & 0xF) as usize;
        let op1 = (w >> 12) & 0xF;

        // 精确编码优先：RET / NOP 不是按 op0 分派的常规格式。
        if w == 0x0000_0080 {
            // RET：PC ← AR[0]。**不能按 4 字节对齐**：`call0` 存的是 `PC+3`（下一条指令
            // 的**字节**地址，Xtensa 24 位指令不要求 4 字节对齐；RM p.297/p.478）。
            // 这一条是 2026-11-16 联调时抓到的：按 4 字节对齐会把返回地址退回半条指令。
            self.pc = self.a[0];
            return Ok(Step::Continue);
        }
        if w == 0x0000_20F0 {
            return Ok(Step::Continue); // NOP
        }

        match op0 {
            0x1 => {
                // L32R（RI16）：AR[t] ← Mem32[align4(PC+3) + sign_extend(imm16 << 2)]
                let imm16 = w >> 8;
                let delta = (0xFFFC_0000u32 | (imm16 << 2)) as i32;
                let base = pc.wrapping_add(3) & !3;
                let addr = (i64::from(base) + i64::from(delta)) as u32;
                self.a[t] = bus.read32(addr)?;
                Ok(Step::Continue)
            }
            0x2 => match op1 {
                0x2 => {
                    // L32I：AR[t] ← Mem32[AR[s] + (imm8 << 2)]
                    let imm8 = (w >> 16) & 0xFF;
                    let addr = self.a[s].wrapping_add(imm8 << 2);
                    self.a[t] = bus.read32(addr)?;
                    Ok(Step::Continue)
                }
                0x0 => {
                    // L8UI：AR[t] ← Mem8[AR[s] + imm8]
                    let imm8 = (w >> 16) & 0xFF;
                    let addr = self.a[s].wrapping_add(imm8);
                    // UART0 FIFO 的读是**出队**（真机语义），其余字节读只读。
                    let byte = if addr == crate::bus::UART0_BASE {
                        bus.pop_uart_rx()
                    } else {
                        bus.read8(addr).ok_or_else(|| {
                            zs_core::error::Fault::new(
                                zs_core::error::FaultKind::Unmapped,
                                format!("Xtensa 读未映射字节地址 0x{addr:08X}"),
                            )
                        })?
                    };
                    self.a[t] = u32::from(byte);
                    Ok(Step::Continue)
                }
                0x4 => {
                    // S8I：Mem8[AR[s] + imm8] ← AR[t][7:0]
                    let imm8 = (w >> 16) & 0xFF;
                    let addr = self.a[s].wrapping_add(imm8);
                    bus.write8(addr, (self.a[t] & 0xFF) as u8).ok_or_else(|| {
                        zs_core::error::Fault::new(
                            zs_core::error::FaultKind::Unmapped,
                            format!("Xtensa 写未映射字节地址 0x{addr:08X}"),
                        )
                    })?;
                    Ok(Step::Continue)
                }
                0x5 => {
                    // S16I：Mem16[AR[s] + (imm8 << 1)] ← AR[t][15:0]
                    let imm8 = (w >> 16) & 0xFF;
                    let addr = self.a[s].wrapping_add(imm8 << 1);
                    let v = (self.a[t] & 0xFFFF) as u16;
                    bus.write8(addr, (v & 0xFF) as u8).ok_or_else(|| {
                        zs_core::error::Fault::new(
                            zs_core::error::FaultKind::Unmapped,
                            format!("Xtensa 写未映射字节地址 0x{addr:08X}"),
                        )
                    })?;
                    bus.write8(addr + 1, (v >> 8) as u8).ok_or_else(|| {
                        zs_core::error::Fault::new(
                            zs_core::error::FaultKind::Unmapped,
                            format!("Xtensa 写未映射字节地址 0x{:08X}", addr + 1),
                        )
                    })?;
                    Ok(Step::Continue)
                }
                0x6 => {
                    // S32I：Mem32[AR[s] + (imm8 << 2)] ← AR[t]
                    let imm8 = (w >> 16) & 0xFF;
                    let addr = self.a[s].wrapping_add(imm8 << 2);
                    bus.write32(addr, self.a[t])?;
                    Ok(Step::Continue)
                }
                0xC => {
                    // ADDI：AR[t] ← AR[s] + sign_extend(imm8)
                    let imm8 = ((w >> 16) & 0xFF) as u8 as i8;
                    self.a[t] = self.a[s].wrapping_add(imm8 as u32);
                    Ok(Step::Continue)
                }
                0xA => {
                    // MOVI：AR[t] ← sign_extend(imm12)（低 8 位在 23:16、高 4 位在 11:8）
                    let low = (w >> 16) & 0xFF;
                    let high = (w >> 8) & 0xF;
                    let imm12 = low | (high << 8);
                    self.a[t] = if imm12 & 0x800 != 0 {
                        imm12 | 0xFFFF_F000
                    } else {
                        imm12
                    };
                    Ok(Step::Continue)
                }
                _ => Err(self.fault(w, pc)),
            },
            0x7 => {
                // RRI8 双寄存器分支：`imm8[23:16] r[15:12] s[11:8] t[7:4] 0111`（RM p.310）
                let imm8 = ((w >> 16) & 0xFF) as u8 as i8;
                let take = match op1 {
                    0x1 => self.a[s] == self.a[t],                         // BEQ
                    0x9 => self.a[s] != self.a[t],                         // BNE
                    0x2 => (self.a[s] as i32) < (self.a[t] as i32),        // BLT
                    0xA => (self.a[s] as i32) >= (self.a[t] as i32),       // BGE
                    0x3 => self.a[s] < self.a[t],                          // BLTU
                    0xB => self.a[s] >= self.a[t],                         // BGEU
                    _ => return Err(self.fault(w, pc)),
                };
                if take {
                    self.pc = (i64::from(pc) + 4 + i64::from(imm8)) as u32;
                }
                Ok(Step::Continue)
            }
            0x6 => {
                // 同一 op0 两种格式：
                //   * `CALL` 格式的 `J`：低 6 位 = 000110；
                //   * `BRI12` 的 `BEQZ`（n=1）/ `BNEZ`（n=5）。
                if w & 0x3F == 0x06 {
                    // J：PC ← PC + sign_extend(imm18) + 4（**字节**偏移，RM p.366）
                    let imm18 = (w >> 6) & 0x3_FFFF;
                    let delta = if imm18 & 0x2_0000 != 0 {
                        (imm18 | 0xFFFC_0000) as i32
                    } else {
                        imm18 as i32
                    };
                    self.pc = (i64::from(pc) + 4 + i64::from(delta)) as u32;
                    return Ok(Step::Continue);
                }
                // BRI12：`imm12 s m n`，n 恒为 6，m 选操作（1=BEQZ、5=BNEZ）
                let n = w & 0xF;
                let m = (w >> 4) & 0xF;
                if n != 0x6 {
                    return Err(self.fault(w, pc));
                }
                let imm12 = (w >> 12) & 0xFFF;
                let delta = if imm12 & 0x800 != 0 {
                    (imm12 | 0xFFFF_F000) as i32
                } else {
                    imm12 as i32
                };
                let take = match m {
                    0x1 => self.a[s] == 0, // BEQZ
                    0x5 => self.a[s] != 0, // BNEZ
                    _ => return Err(self.fault(w, pc)),
                };
                if take {
                    self.pc = (i64::from(pc) + 4 + i64::from(delta)) as u32;
                }
                Ok(Step::Continue)
            }
            0x5 => {
                // CALL0：AR[0] ← PC+3；PC ← ((PC>>2) + imm18 + 1) << 2（**字**偏移）
                let imm18 = (w >> 6) & 0x3_FFFF;
                let delta = if imm18 & 0x2_0000 != 0 {
                    (imm18 | 0xFFFC_0000) as i32
                } else {
                    imm18 as i32
                };
                self.a[0] = pc.wrapping_add(3);
                self.pc = (((pc >> 2) as i64 + i64::from(delta) + 1) << 2) as u32;
                Ok(Step::Continue)
            }
            0x0 => {
                // RRR 族：本批只做 SUB（`1100 0000 r s t 0000`，RM p.542）。
                let op2 = (w >> 20) & 0xF;
                let (r, s_, t) = (
                    ((w >> 12) & 0xF) as usize,
                    ((w >> 8) & 0xF) as usize,
                    ((w >> 4) & 0xF) as usize,
                );
                let op1 = (w >> 16) & 0xF;
                if op1 == 0x3 {
                    // RSR (op2=0) / WSR (op2=1)：读写特殊寄存器（CCOUNT=234, SAR=3）
                    let sr = (w >> 8) & 0xFF;
                    match op2 {
                        0x0 => {
                            self.a[t] = match sr {
                                234 => self.cycles as u32, // CCOUNT
                                3 => self.sar,             // SAR
                                _ => 0,
                            };
                            return Ok(Step::Continue);
                        }
                        0x1 => {
                            if sr == 3 {
                                self.sar = self.a[t];
                            }
                            return Ok(Step::Continue);
                        }
                        _ => {}
                    }
                }
                if op1 == 0x1 {
                    // 移位族（op2 选操作；立即数移位的字段位序各不相同，见 zhul `isa.rs`）。
                    match op2 {
                        0x0 | 0x1 => {
                            // SLLI：sh[4] 在 op2 低位、sh[3:0] 在 t
                            let sh = ((op2 & 1) << 4) | ((w >> 4) & 0xF);
                            self.a[r] = self.a[s_] << (sh & 0x1F);
                            return Ok(Step::Continue);
                        }
                        0x2 | 0x3 => {
                            // SRAI：sh[3:0] 在 s、源在 t
                            let sh = ((op2 & 1) << 4) | ((w >> 8) & 0xF);
                            self.a[r] = ((self.a[t] as i32) >> (sh & 0x1F)) as u32;
                            return Ok(Step::Continue);
                        }
                        0x4 => {
                            // SRLI：sh[3:0] 在 s、源在 t
                            let sh = (w >> 8) & 0xF;
                            self.a[r] = self.a[t] >> sh;
                            return Ok(Step::Continue);
                        }
                        0x6 => {
                            // ABS（`:18`）：`0110 0000 r 0001 t 0000`
                            self.a[r] = (self.a[t] as i32).unsigned_abs();
                            return Ok(Step::Continue);
                        }
                        0x9 => {
                            // SRL：按 SAR 逻辑右移，源在 t
                            let sa = self.sar & 0x1F;
                            self.a[r] = if sa == 0 { self.a[t] } else { self.a[t] >> sa };
                            return Ok(Step::Continue);
                        }
                        0xA => {
                            // SLL：按 SAR 左移，源在 s
                            let sa = self.sar & 0x1F;
                            self.a[r] = self.a[s_] << sa;
                            return Ok(Step::Continue);
                        }
                        0xB => {
                            // SRA：按 SAR 算术右移，源在 t
                            let sa = self.sar & 0x1F;
                            self.a[r] = if sa == 0 {
                                self.a[t]
                            } else {
                                ((self.a[t] as i32) >> sa) as u32
                            };
                            return Ok(Step::Continue);
                        }
                        _ => {}
                    }
                }
                if op1 == 0x0 {
                    match op2 {
                        0x1 => {
                            self.a[r] = self.a[s_] & self.a[t];
                            return Ok(Step::Continue);
                        }
                        0x2 => {
                            self.a[r] = self.a[s_] | self.a[t];
                            return Ok(Step::Continue);
                        }
                        0x3 => {
                            self.a[r] = self.a[s_] ^ self.a[t];
                            return Ok(Step::Continue);
                        }
                        0x6 => {
                            // NEG（`:21`）：`0110 0000 r 0000 t 0000`
                            self.a[r] = 0u32.wrapping_sub(self.a[t]);
                            return Ok(Step::Continue);
                        }
                        0x8 => {
                            self.a[r] = self.a[s_].wrapping_add(self.a[t]);
                            return Ok(Step::Continue);
                        }
                        0xC => {
                            self.a[r] = self.a[s_].wrapping_sub(self.a[t]);
                            return Ok(Step::Continue);
                        }
                        0x4 => {
                            // SAR 设置族（op1=0，r 段选具体指令）
                            let sh = (((w >> 8) & 0xF) << 4) | ((w >> 4) & 0xF);
                            match r {
                                0 => self.sar = self.a[s_] & 0x1F,        // SSR
                                1 => self.sar = (32 - (self.a[s_] & 0x1F)) & 0x1F, // SSL
                                2 => self.sar = (self.a[s_] & 0x3) << 3,  // SSA8L
                                4 => self.sar = sh & 0x1F,                // SSAI
                                _ => {}
                            }
                            return Ok(Step::Continue);
                        }
                        _ => {}
                    }
                }
                // 全零 = ILL（RM p.382 唯一的"全零字"）——不静默当 NOP
                if w == 0 {
                    Ok(Step::Halted)
                } else {
                    Err(self.fault(w, pc))
                }
            }
            _ => Err(self.fault(w, pc)),
        }
    }
}
