use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use zs_core::error::FaultKind;
use zs_core::image::{load_bytes, Image, ImageFormat, LoadOptions, Segment};
use zs_core::run::TraceEvent;
use zs_riscv::{
    run_hex, run_image, run_image_with_env_and_rx, Bus, ChipProfile, Config, Cpu, PinEnv,
    StopReason,
};

// ── Minimal RV32IMC assembler helpers for tests ──────────────────────────────

fn r_type(funct7: u32, rs2: u32, rs1: u32, funct3: u32, rd: u32, opcode: u32) -> u32 {
    (funct7 << 25) | (rs2 << 20) | (rs1 << 15) | (funct3 << 12) | (rd << 7) | opcode
}

fn i_type(imm: i32, rs1: u32, funct3: u32, rd: u32, opcode: u32) -> u32 {
    (((imm as u32) & 0xFFF) << 20) | (rs1 << 15) | (funct3 << 12) | (rd << 7) | opcode
}

fn s_type(imm: i32, rs2: u32, rs1: u32, funct3: u32, opcode: u32) -> u32 {
    let u = imm as u32;
    (((u >> 5) & 0x7F) << 25)
        | (rs2 << 20)
        | (rs1 << 15)
        | (funct3 << 12)
        | ((u & 0x1F) << 7)
        | opcode
}

fn b_type(imm: i32, rs2: u32, rs1: u32, funct3: u32) -> u32 {
    let u = imm as u32;
    (((u >> 12) & 1) << 31)
        | (((u >> 5) & 0x3F) << 25)
        | (rs2 << 20)
        | (rs1 << 15)
        | (funct3 << 12)
        | (((u >> 1) & 0xF) << 8)
        | (((u >> 11) & 1) << 7)
        | 0x63
}

fn u_type(imm20: u32, rd: u32, opcode: u32) -> u32 {
    (imm20 & 0xFFFF_F000) | (rd << 7) | opcode
}

fn j_type(imm: i32, rd: u32) -> u32 {
    let u = imm as u32;
    (((u >> 20) & 1) << 31)
        | (((u >> 1) & 0x3FF) << 21)
        | (((u >> 11) & 1) << 20)
        | (((u >> 12) & 0xFF) << 12)
        | (rd << 7)
        | 0x6F
}

fn lui(rd: u32, imm: u32) -> u32 {
    u_type(imm, rd, 0x37)
}
fn auipc(rd: u32, imm: u32) -> u32 {
    u_type(imm, rd, 0x17)
}
fn addi(rd: u32, rs1: u32, imm: i32) -> u32 {
    i_type(imm, rs1, 0, rd, 0x13)
}
fn slti(rd: u32, rs1: u32, imm: i32) -> u32 {
    i_type(imm, rs1, 2, rd, 0x13)
}
fn sltiu(rd: u32, rs1: u32, imm: i32) -> u32 {
    i_type(imm, rs1, 3, rd, 0x13)
}
fn xori(rd: u32, rs1: u32, imm: i32) -> u32 {
    i_type(imm, rs1, 4, rd, 0x13)
}
fn ori(rd: u32, rs1: u32, imm: i32) -> u32 {
    i_type(imm, rs1, 6, rd, 0x13)
}
fn andi(rd: u32, rs1: u32, imm: i32) -> u32 {
    i_type(imm, rs1, 7, rd, 0x13)
}
fn slli(rd: u32, rs1: u32, shamt: u32) -> u32 {
    r_type(0x00, shamt & 0x1F, rs1, 1, rd, 0x13)
}
fn srli(rd: u32, rs1: u32, shamt: u32) -> u32 {
    r_type(0x00, shamt & 0x1F, rs1, 5, rd, 0x13)
}
fn srai(rd: u32, rs1: u32, shamt: u32) -> u32 {
    r_type(0x20, shamt & 0x1F, rs1, 5, rd, 0x13)
}
fn add(rd: u32, rs1: u32, rs2: u32) -> u32 {
    r_type(0x00, rs2, rs1, 0, rd, 0x33)
}
fn sub(rd: u32, rs1: u32, rs2: u32) -> u32 {
    r_type(0x20, rs2, rs1, 0, rd, 0x33)
}
fn sll(rd: u32, rs1: u32, rs2: u32) -> u32 {
    r_type(0x00, rs2, rs1, 1, rd, 0x33)
}
fn slt(rd: u32, rs1: u32, rs2: u32) -> u32 {
    r_type(0x00, rs2, rs1, 2, rd, 0x33)
}
fn sltu(rd: u32, rs1: u32, rs2: u32) -> u32 {
    r_type(0x00, rs2, rs1, 3, rd, 0x33)
}
fn xor(rd: u32, rs1: u32, rs2: u32) -> u32 {
    r_type(0x00, rs2, rs1, 4, rd, 0x33)
}
fn srl(rd: u32, rs1: u32, rs2: u32) -> u32 {
    r_type(0x00, rs2, rs1, 5, rd, 0x33)
}
fn sra(rd: u32, rs1: u32, rs2: u32) -> u32 {
    r_type(0x20, rs2, rs1, 5, rd, 0x33)
}
fn or(rd: u32, rs1: u32, rs2: u32) -> u32 {
    r_type(0x00, rs2, rs1, 6, rd, 0x33)
}
fn and(rd: u32, rs1: u32, rs2: u32) -> u32 {
    r_type(0x00, rs2, rs1, 7, rd, 0x33)
}
fn mul(rd: u32, rs1: u32, rs2: u32) -> u32 {
    r_type(0x01, rs2, rs1, 0, rd, 0x33)
}
fn mulh(rd: u32, rs1: u32, rs2: u32) -> u32 {
    r_type(0x01, rs2, rs1, 1, rd, 0x33)
}
fn mulhsu(rd: u32, rs1: u32, rs2: u32) -> u32 {
    r_type(0x01, rs2, rs1, 2, rd, 0x33)
}
fn mulhu(rd: u32, rs1: u32, rs2: u32) -> u32 {
    r_type(0x01, rs2, rs1, 3, rd, 0x33)
}
fn div(rd: u32, rs1: u32, rs2: u32) -> u32 {
    r_type(0x01, rs2, rs1, 4, rd, 0x33)
}
fn divu(rd: u32, rs1: u32, rs2: u32) -> u32 {
    r_type(0x01, rs2, rs1, 5, rd, 0x33)
}
fn rem(rd: u32, rs1: u32, rs2: u32) -> u32 {
    r_type(0x01, rs2, rs1, 6, rd, 0x33)
}
fn remu(rd: u32, rs1: u32, rs2: u32) -> u32 {
    r_type(0x01, rs2, rs1, 7, rd, 0x33)
}

fn lb(rd: u32, rs1: u32, imm: i32) -> u32 {
    i_type(imm, rs1, 0, rd, 0x03)
}
fn lh(rd: u32, rs1: u32, imm: i32) -> u32 {
    i_type(imm, rs1, 1, rd, 0x03)
}
fn lw(rd: u32, rs1: u32, imm: i32) -> u32 {
    i_type(imm, rs1, 2, rd, 0x03)
}
fn lbu(rd: u32, rs1: u32, imm: i32) -> u32 {
    i_type(imm, rs1, 4, rd, 0x03)
}
fn lhu(rd: u32, rs1: u32, imm: i32) -> u32 {
    i_type(imm, rs1, 5, rd, 0x03)
}
fn sb(rs2: u32, rs1: u32, imm: i32) -> u32 {
    s_type(imm, rs2, rs1, 0, 0x23)
}
fn sh(rs2: u32, rs1: u32, imm: i32) -> u32 {
    s_type(imm, rs2, rs1, 1, 0x23)
}
fn sw(rs2: u32, rs1: u32, imm: i32) -> u32 {
    s_type(imm, rs2, rs1, 2, 0x23)
}

fn beq(rs1: u32, rs2: u32, imm: i32) -> u32 {
    b_type(imm, rs2, rs1, 0)
}
fn bne(rs1: u32, rs2: u32, imm: i32) -> u32 {
    b_type(imm, rs2, rs1, 1)
}
fn blt(rs1: u32, rs2: u32, imm: i32) -> u32 {
    b_type(imm, rs2, rs1, 4)
}
fn bge(rs1: u32, rs2: u32, imm: i32) -> u32 {
    b_type(imm, rs2, rs1, 5)
}
fn bltu(rs1: u32, rs2: u32, imm: i32) -> u32 {
    b_type(imm, rs2, rs1, 6)
}
fn bgeu(rs1: u32, rs2: u32, imm: i32) -> u32 {
    b_type(imm, rs2, rs1, 7)
}
fn jal(rd: u32, imm: i32) -> u32 {
    j_type(imm, rd)
}
fn jalr(rd: u32, rs1: u32, imm: i32) -> u32 {
    i_type(imm, rs1, 0, rd, 0x67)
}
fn csrrw(rd: u32, csr: u32, rs1: u32) -> u32 {
    ((csr & 0xFFF) << 20) | (rs1 << 15) | (1 << 12) | (rd << 7) | 0x73
}
fn csrrs(rd: u32, csr: u32, rs1: u32) -> u32 {
    ((csr & 0xFFF) << 20) | (rs1 << 15) | (2 << 12) | (rd << 7) | 0x73
}
fn csrrc(rd: u32, csr: u32, rs1: u32) -> u32 {
    ((csr & 0xFFF) << 20) | (rs1 << 15) | (3 << 12) | (rd << 7) | 0x73
}
fn csrrwi(rd: u32, csr: u32, uimm: u32) -> u32 {
    ((csr & 0xFFF) << 20) | ((uimm & 0x1F) << 15) | (5 << 12) | (rd << 7) | 0x73
}
fn csrrsi(rd: u32, csr: u32, uimm: u32) -> u32 {
    ((csr & 0xFFF) << 20) | ((uimm & 0x1F) << 15) | (6 << 12) | (rd << 7) | 0x73
}
fn csrrci(rd: u32, csr: u32, uimm: u32) -> u32 {
    ((csr & 0xFFF) << 20) | ((uimm & 0x1F) << 15) | (7 << 12) | (rd << 7) | 0x73
}

const FENCE: u32 = 0x0FF0_000F;
const ECALL: u32 = 0x0000_0073;
const EBREAK: u32 = 0x0010_0073;
const MRET: u32 = 0x3020_0073;
const WFI: u32 = 0x1050_0073;

fn li32(rd: u32, val: u32) -> [u32; 2] {
    let lo = (val & 0xFFF) as i32;
    let lo_signed = if lo >= 0x800 { lo - 0x1000 } else { lo };
    let hi = val.wrapping_sub(lo_signed as u32);
    [lui(rd, hi), addi(rd, rd, lo_signed)]
}

fn words_to_bytes(words: &[u32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(words.len() * 4);
    for &w in words {
        out.extend_from_slice(&w.to_le_bytes());
    }
    out
}

fn make_elf(e_machine: u16, entry: u32, vaddr: u32, payload: &[u8]) -> Vec<u8> {
    let mut elf = vec![0u8; 52 + 32 + payload.len()];
    elf[0..4].copy_from_slice(b"\x7fELF");
    elf[4] = 1;
    elf[5] = 1;
    elf[6] = 1;
    elf[16..18].copy_from_slice(&2u16.to_le_bytes());
    elf[18..20].copy_from_slice(&e_machine.to_le_bytes());
    elf[20..24].copy_from_slice(&1u32.to_le_bytes());
    elf[24..28].copy_from_slice(&entry.to_le_bytes());
    elf[28..32].copy_from_slice(&52u32.to_le_bytes());
    elf[40..42].copy_from_slice(&52u16.to_le_bytes());
    elf[42..44].copy_from_slice(&32u16.to_le_bytes());
    elf[44..46].copy_from_slice(&1u16.to_le_bytes());
    let ph = 52;
    elf[ph..ph + 4].copy_from_slice(&1u32.to_le_bytes());
    elf[ph + 4..ph + 8].copy_from_slice(&84u32.to_le_bytes());
    elf[ph + 8..ph + 12].copy_from_slice(&vaddr.to_le_bytes());
    elf[ph + 12..ph + 16].copy_from_slice(&vaddr.to_le_bytes());
    elf[ph + 16..ph + 20].copy_from_slice(&(payload.len() as u32).to_le_bytes());
    elf[ph + 20..ph + 24].copy_from_slice(&(payload.len() as u32).to_le_bytes());
    elf[ph + 24..ph + 28].copy_from_slice(&5u32.to_le_bytes());
    elf[84..84 + payload.len()].copy_from_slice(payload);
    elf
}

fn run_words(profile: ChipProfile, words: &[u32]) -> zs_riscv::Report {
    let entry = profile.default_entry();
    let img = Image {
        format: ImageFormat::RawBin,
        segments: vec![Segment {
            addr: entry,
            data: words_to_bytes(words),
        }],
        entry: Some(entry),
        total_bytes: words.len() * 4,
    };
    let cfg = Config {
        profile,
        max_steps: 50_000,
        ..Config::default()
    };
    run_image(&img, &cfg).expect("RV32IMC 程序运行失败")
}

// ── Tests ────────────────────────────────────────────────────────────────────

#[test]
fn rv32i_alu_mem_branch_jump_csr_and_x0_invariants() {
    let sram = 0x3FC8_0000u32;
    let [lui_sram, addi_sram] = li32(10, sram); // x10 = SRAM base
    let [lui_neg, addi_neg] = li32(11, (-42i32) as u32); // x11 = -42
    let code = vec![
        // x0 is immutable
        addi(0, 0, 123),
        // LUI / AUIPC
        lui(1, 0x1234_5000),
        auipc(2, 0x0000_1000), // x2 = 0x4200_0008 + 0x1000 = 0x4200_1008
        // ALU immediates
        addi(3, 0, 15),
        slti(4, 3, 10),         // 0
        slti(5, 3, 20),         // 1
        sltiu(6, 3, -1),        // 1 (15 < 0xFFFFFFFF)
        xori(7, 3, 0x0F),       // 0
        ori(8, 7, 0x55),        // 0x55
        andi(9, 8, 0x0F),       // 0x05
        slli(12, 9, 4),         // 0x50
        srli(13, 12, 2),        // 0x14 (20)
        lui_neg,
        addi_neg,               // x11 = -42
        srai(14, 11, 1),        // -21
        // Register ALU
        add(15, 3, 9),          // 20
        sub(16, 15, 9),         // 15
        sll(17, 9, 3),          // 5 << 15 = 0x28000
        slt(18, 11, 3),         // 1 (-42 < 15)
        sltu(19, 11, 3),        // 0 (unsigned -42 > 15)
        xor(20, 8, 9),          // 0x50
        srl(21, 17, 3),         // 5
        sra(22, 11, 5),         // -21 (x5 = 1)
        or(23, 9, 12),          // 0x55
        and(24, 23, 9),         // 0x05
        // Store & Load (SB/SH/SW, LB/LBU/LH/LHU/LW)
        lui_sram,
        addi_sram,              // x10 = 0x3FC8_0000
        addi(25, 0, -128),      // 0xFFFFFF80
        sb(25, 10, 0),          // [sram+0] = 0x80
        lb(26, 10, 0),          // 0xFFFFFF80 (-128)
        lbu(27, 10, 0),         // 0x00000080 (128)
        addi(25, 0, -2),        // 0xFFFFFFFE
        sh(25, 10, 4),          // [sram+4..6] = 0xFFFE
        lh(28, 10, 4),          // -2
        lhu(29, 10, 4),         // 0xFFFE
        sw(1, 10, 8),           // [sram+8] = 0x1234_5000
        lw(30, 10, 8),          // 0x1234_5000
        // Branches & Jumps
        beq(3, 16, 8),          // taken (15 == 15), skip next
        addi(31, 0, 999),       // skipped
        bne(3, 9, 8),           // taken
        addi(31, 0, 999),       // skipped
        blt(11, 3, 8),          // taken (-42 < 15)
        addi(31, 0, 999),       // skipped
        bge(3, 11, 8),          // taken (15 >= -42)
        addi(31, 0, 999),       // skipped
        bltu(3, 11, 8),         // taken (15 < 0xFFFFFFD6)
        addi(31, 0, 999),       // skipped
        bgeu(11, 3, 8),         // taken
        addi(31, 0, 999),       // skipped
        jal(31, 8),             // x31 = pc + 4, jump over next
        addi(30, 0, 0),         // skipped
        auipc(25, 0),
        jalr(25, 25, 12),       // skip next 1 insn (+12 from auipc+4)
        addi(30, 0, 0),         // skipped
        FENCE,
        WFI,
        // CSRs: mscratch = 0x340
        csrrwi(0, 0x340, 0x15),
        csrrsi(25, 0x340, 0x0A), // old = 0x15, new = 0x1F
        csrrci(25, 0x340, 0x05), // old = 0x1F, new = 0x1A
        addi(25, 0, 0x0F),
        csrrw(25, 0x340, 25),    // old = 0x1A, new = 0x0F
        csrrs(25, 0x340, 0),     // read 0x0F without side effect
        csrrc(27, 0x340, 9),     // old = 0x0F, new = 0x0F & !5 = 0x0A
        csrrs(28, 0x340, 0),     // read 0x0A
        EBREAK,
    ];

    let r = run_words(ChipProfile::Esp32C3, &code);
    assert_eq!(r.stop, StopReason::Halted);
    assert_eq!(r.cpu.x[0], 0);
    assert_eq!(r.cpu.x[1], 0x1234_5000);
    assert_eq!(r.cpu.x[2], 0x4200_1008);
    assert_eq!(r.cpu.x[4], 0);
    assert_eq!(r.cpu.x[5], 1);
    assert_eq!(r.cpu.x[6], 1);
    assert_eq!(r.cpu.x[7], 0);
    assert_eq!(r.cpu.x[8], 0x55);
    assert_eq!(r.cpu.x[9], 0x05);
    assert_eq!(r.cpu.x[12], 0x50);
    assert_eq!(r.cpu.x[13], 20);
    assert_eq!(r.cpu.x[14] as i32, -21);
    assert_eq!(r.cpu.x[15], 20);
    assert_eq!(r.cpu.x[16], 15);
    assert_eq!(r.cpu.x[17], 0x28000);
    assert_eq!(r.cpu.x[18], 1);
    assert_eq!(r.cpu.x[19], 0);
    assert_eq!(r.cpu.x[20], 0x50);
    assert_eq!(r.cpu.x[21], 5);
    assert_eq!(r.cpu.x[22] as i32, -21);
    assert_eq!(r.cpu.x[23], 0x55);
    assert_eq!(r.cpu.x[24], 0x05);
    assert_eq!(r.cpu.x[26] as i32, -128);
    assert_eq!(r.cpu.x[27], 0x0F); // overwritten by csrrc old value
    assert_eq!(r.cpu.x[28], 0x0A); // overwritten by csrrs final read
    assert_eq!(r.cpu.x[29], 0xFFFE);
    assert_eq!(r.cpu.x[30], 0x1234_5000);
    assert_ne!(r.cpu.x[31], 999);
    assert_eq!(r.cpu.x[25], 0x0F);
}

#[test]
fn rv32i_ecall_traps_to_mtvec_and_mret_returns() {
    let entry = ChipProfile::Esp32C3.default_entry();
    let handler_pc = entry + 24;
    let [lui_h, addi_h] = li32(5, handler_pc);
    let code = vec![
        lui_h,
        addi_h,
        csrrw(0, 0x305, 5), // mtvec = handler_pc
        ECALL,              // traps -> handler_pc, mepc = entry + 12, mcause = 11
        addi(6, 0, 77),     // executed after MRET
        EBREAK,
        // handler_pc (entry + 24):
        csrrs(7, 0x342, 0),  // x7 = mcause (11)
        csrrs(8, 0x341, 0),  // x8 = mepc
        addi(8, 8, 4),       // advance past ECALL
        csrrw(0, 0x341, 8),  // mepc = entry + 16
        MRET,
    ];
    let r = run_words(ChipProfile::Esp32C3, &code);
    assert_eq!(r.stop, StopReason::Halted);
    assert_eq!(r.cpu.x[6], 77);
    assert_eq!(r.cpu.x[7], 11);
}

#[test]
fn rv32m_multiply_divide_and_edge_cases() {
    let [lui_min, addi_min] = li32(10, i32::MIN as u32);
    let [lui_neg3, addi_neg3] = li32(11, (-3i32) as u32);
    let [lui_big, addi_big] = li32(12, 0x8000_0001u32);
    let [lui_7, addi_7] = li32(13, 7);
    let [lui_neg1, addi_neg1] = li32(14, (-1i32) as u32);
    let code = vec![
        lui_min,
        addi_min,
        lui_neg3,
        addi_neg3,
        lui_big,
        addi_big,
        lui_7,
        addi_7,
        lui_neg1,
        addi_neg1,
        mul(1, 11, 13),     // -3 * 7 = -21
        mulh(2, 11, 13),    // upper 32 of (-21) = -1
        mulhsu(3, 11, 12),  // (-3 as i64 * 0x8000_0001 as u64) >> 32
        mulhu(4, 12, 12),   // (0x8000_0001^2) >> 32 = 0x4000_0001
        div(5, 11, 13),     // -3 / 7 = 0
        div(6, 10, 14),     // i32::MIN / -1 = i32::MIN
        div(7, 13, 0),      // div by zero = -1
        divu(8, 12, 13),    // 0x8000_0001 / 7
        divu(9, 13, 0),     // divu by zero = u32::MAX
        rem(15, 10, 14),    // i32::MIN % -1 = 0
        rem(16, 11, 0),     // rem by zero = dividend (-3)
        remu(17, 12, 13),   // 0x8000_0001 % 7
        remu(18, 13, 0),    // remu by zero = dividend (7)
        EBREAK,
    ];
    let r = run_words(ChipProfile::Esp32C3, &code);
    assert_eq!(r.stop, StopReason::Halted);
    assert_eq!(r.cpu.x[1] as i32, -21);
    assert_eq!(r.cpu.x[2] as i32, -1);
    assert_eq!(
        r.cpu.x[3],
        (((-3i64) * (0x8000_0001u32 as i64)) >> 32) as u32
    );
    assert_eq!(r.cpu.x[4], 0x4000_0001);
    assert_eq!(r.cpu.x[5], 0);
    assert_eq!(r.cpu.x[6], i32::MIN as u32);
    assert_eq!(r.cpu.x[7], u32::MAX);
    assert_eq!(r.cpu.x[8], 0x8000_0001u32 / 7);
    assert_eq!(r.cpu.x[9], u32::MAX);
    assert_eq!(r.cpu.x[15], 0);
    assert_eq!(r.cpu.x[16], (-3i32) as u32);
    assert_eq!(r.cpu.x[17], 0x8000_0001u32 % 7);
    assert_eq!(r.cpu.x[18], 7);
}

#[test]
fn rv32c_compressed_instructions_q0_q1_q2() {
    // Encode 16-bit RV32C sequence into Esp32C3 IROM
    let entry = ChipProfile::Esp32C3.default_entry();
    // Helper encodings:
    let c_nop: u16 = 0x0001;
    // c.li x8, 5 -> funct3=010, imm[5]=0, rd=8, imm[4:0]=5 -> (0b010<<13)|(8<<7)|(5<<2)|0b01
    let c_li_x8_5: u16 = (0b010 << 13) | (8 << 7) | (5 << 2) | 0b01;
    // c.addi x8, 3 -> funct3=000, rd=8, imm=3
    let c_addi_x8_3: u16 = (8 << 7) | (3 << 2) | 0b01;
    // c.lui x9, 0x1 -> funct3=011, rd=9, nzimm=1 (0x1000)
    let c_lui_x9_1: u16 = (0b011 << 13) | (9 << 7) | (1 << 2) | 0b01;
    // c.addi16sp -16 -> funct3=011, rd=2, imm[9]=1(bit12), imm[4]=1(bit6), imm[6]=1(bit5), imm[8:7]=11(bits4:3), imm[5]=1(bit2)
    let c_addi16sp_m16: u16 = (0b011 << 13) | (1 << 12) | (2 << 7) | (1 << 6) | (1 << 5) | (0b11 << 3) | (1 << 2) | 0b01;
    // c.addi4spn x10, sp, 4 -> funct3=000, nzuimm[3]=1(bit5) -> (1<<5)|(2<<2)|0b00
    let c_addi4spn_x10_4: u16 = (1 << 5) | ((10 - 8) << 2);
    // c.swsp x8, 0(sp) -> funct3=110, rs2=8
    let c_swsp_x8_0: u16 = (0b110 << 13) | (8 << 2) | 0b10;
    // c.lwsp x11, 0(sp) -> funct3=010, rd=11
    let c_lwsp_x11_0: u16 = (0b010 << 13) | (11 << 7) | 0b10;
    // c.sw x8, 0(x10) -> funct3=110, rs1'=2(x10), rs2'=0(x8)
    let c_sw_x8_x10: u16 = (0b110 << 13) | ((10 - 8) << 7);
    // c.lw x12, 0(x10) -> funct3=010, rs1'=2(x10), rd'=4(x12)
    let c_lw_x12_x10: u16 = (0b010 << 13) | ((10 - 8) << 7) | ((12 - 8) << 2);
    // c.slli x12, 2 -> funct3=000, rd=12, shamt=2
    let c_slli_x12_2: u16 = (12 << 7) | (2 << 2) | 0b10; // 32 (8 << 2)
    // c.srli x12, 1 -> funct3=100, sub=00, rd'=4(x12), shamt=1
    let c_srli_x12_1: u16 = (0b100 << 13) | ((12 - 8) << 7) | (1 << 2) | 0b01; // 16
    // c.andi x12, 0x0F -> funct3=100, sub=10, rd'=4(x12), imm=0x0F
    let c_andi_x12_0f: u16 = (0b100 << 13) | (0b10 << 10) | ((12 - 8) << 7) | (0x0F << 2) | 0b01;
    // c.mv x13, x12 -> funct3=100, bit12=0, rd=13, rs2=12
    let c_mv_x13_x12: u16 = (0b100 << 13) | (13 << 7) | (12 << 2) | 0b10;
    // c.add x13, x8 -> funct3=100, bit12=1, rd=13, rs2=8 -> 16 + 8 = 24
    let c_add_x13_x8: u16 = (0b100 << 13) | (1 << 12) | (13 << 7) | (8 << 2) | 0b10;
    // c.sub x13, x8 -> funct3=100, sub=11, op2=00, rd'=5(x13), rs2'=0(x8) -> 16
    let c_sub_x13_x8: u16 = (0b100 << 13) | (0b11 << 10) | ((13 - 8) << 7) | 0b01;
    // c.xor x13, x8 -> op2=01 -> 16 ^ 8 = 24
    let c_xor_x13_x8: u16 = (0b100 << 13) | (0b11 << 10) | ((13 - 8) << 7) | (0b01 << 5) | 0b01;
    // c.or x13, x11 -> op2=10 (x11=8, x13=24 -> 24)
    let c_or_x13_x11: u16 = (0b100 << 13) | (0b11 << 10) | ((13 - 8) << 7) | (0b10 << 5) | ((11 - 8) << 2) | 0b01;
    // c.and x13, x11 -> op2=11 (24 & 8 = 8)
    let c_and_x13_x11: u16 = (0b100 << 13) | (0b11 << 10) | ((13 - 8) << 7) | (0b11 << 5) | ((11 - 8) << 2) | 0b01;
    // c.bnez x8, +4 (skip next 2-byte insn) -> imm[2:1]=0b10 -> bits[4:3]=0b10
    let c_bnez_x8_4: u16 = (0b111 << 13) | (0b10 << 3) | 0b01;
    // c.li x14, 99 (skipped)
    let c_li_x14_99: u16 = (0b010 << 13) | (14 << 7) | (1 << 2) | 0b01;
    // c.beqz x14, +4 (taken, since x14==0)
    let c_beqz_x14_4: u16 = (0b110 << 13) | ((14 - 8) << 7) | (0b10 << 3) | 0b01;
    // c.j +4 -> offset=4: bit3 (offset[1]) -> 0, bit4 (offset[2]) -> 1, etc: imm[3:1] in bits[5:3] -> 2<<3
    let c_j_4: u16 = (0b101 << 13) | (0b010 << 3) | 0b01;
    // c.jal +4 -> offset=4: funct3=001
    let c_jal_4: u16 = (0b001 << 13) | (0b010 << 3) | 0b01;
    // c.ebreak -> 0x9002
    let c_ebreak: u16 = 0x9002;

    let halfwords = [
        c_nop,
        c_li_x8_5,
        c_addi_x8_3,
        c_lui_x9_1,
        c_addi16sp_m16,
        c_addi4spn_x10_4,
        c_swsp_x8_0,
        c_lwsp_x11_0,
        c_sw_x8_x10,
        c_lw_x12_x10,
        c_slli_x12_2,
        c_srli_x12_1,
        c_andi_x12_0f,
        c_mv_x13_x12,
        c_add_x13_x8,
        c_sub_x13_x8,
        c_xor_x13_x8,
        c_or_x13_x11,
        c_and_x13_x11,
        c_bnez_x8_4,
        c_li_x14_99,
        c_beqz_x14_4,
        c_li_x14_99,
        c_j_4,
        c_li_x14_99,
        c_jal_4,
        c_li_x14_99,
        c_ebreak,
    ];
    let mut data = Vec::with_capacity(halfwords.len() * 2);
    for h in halfwords {
        data.extend_from_slice(&h.to_le_bytes());
    }
    let img = Image {
        format: ImageFormat::RawBin,
        segments: vec![Segment { addr: entry, data }],
        entry: Some(entry),
        total_bytes: halfwords.len() * 2,
    };
    let r = run_image(&img, &Config::default()).expect("RV32C 序列应执行成功");
    assert_eq!(r.stop, StopReason::Halted);
    assert_eq!(r.cpu.x[8], 8);
    assert_eq!(r.cpu.x[9], 0x1000);
    assert_eq!(r.cpu.x[11], 8);
    assert_eq!(r.cpu.x[12], 0); // 16 & 0x0F == 0!
    assert_eq!(r.cpu.x[13], 8);
    assert_eq!(r.cpu.x[14], 0);
    assert_ne!(r.cpu.x[1], 0, "C.JAL 应写入 ra");
}

#[test]
fn illegal_instruction_returns_fault_with_pc_and_opcode_hex() {
    let entry = ChipProfile::Esp32C3.default_entry();
    let mut bus = Bus::new(ChipProfile::Esp32C3, 160_000_000);
    bus.load_segments(&[(entry, vec![0x00, 0x00, 0x00, 0x00])])
        .unwrap();
    let mut cpu = Cpu::new(entry, ChipProfile::Esp32C3.default_sp());
    let err = cpu.step(&mut bus).unwrap_err();
    assert_eq!(err.kind, FaultKind::IllegalInstruction);
    assert!(err.message.contains("0x42000000"));
    assert!(err.message.contains("0x00000000"));

    // 32-bit unknown opcode
    let mut bus2 = Bus::new(ChipProfile::Esp32C3, 160_000_000);
    bus2.load_segments(&[(entry, 0xFFFF_FFFFu32.to_le_bytes().to_vec())])
        .unwrap();
    let mut cpu2 = Cpu::new(entry, ChipProfile::Esp32C3.default_sp());
    let err2 = cpu2.step(&mut bus2).unwrap_err();
    assert_eq!(err2.kind, FaultKind::IllegalInstruction);
    assert!(err2.message.contains("0xFFFFFFFF"));

    // C.LUI with rd == 0, nzimm != 0 is reserved in RV32C -> IllegalInstruction
    let c_lui_x0: u16 = (0b011 << 13) | (1 << 2) | 0b01; // funct3=011, rd=0, nzimm=1
    let mut bus3 = Bus::new(ChipProfile::Esp32C3, 160_000_000);
    bus3.load_segments(&[(entry, c_lui_x0.to_le_bytes().to_vec())])
        .unwrap();
    let mut cpu3 = Cpu::new(entry, ChipProfile::Esp32C3.default_sp());
    let err3 = cpu3.step(&mut bus3).unwrap_err();
    assert_eq!(err3.kind, FaultKind::IllegalInstruction);
    assert!(err3.message.contains("0x00006005"));
}

#[test]
fn esp32c3_elf_gpio_uart_bidirectional_and_pinenv() {
    struct MockEnv {
        driven: Vec<(u8, u8, bool)>,
    }
    impl PinEnv for MockEnv {
        fn drive(&mut self, port: u8, pin: u8, high: bool) {
            self.driven.push((port, pin, high));
        }
        fn poll(&mut self, _t_us: u64) -> Vec<(u8, u8, bool)> {
            vec![(0, 5, true)]
        }
    }

    let entry = 0x4200_0000u32;
    let drom = 0x3C00_0000u32;
    let uart0 = 0x6000_0000u32;
    let gpio = 0x6000_4000u32;
    let iomux = 0x6000_9000u32;

    // Program:
    // 1. Write IO_MUX, enable GPIO2, set GPIO2 high then low via W1TS/W1TC
    // 2. Read GPIO_IN (0x6000_403C); if bit 5 set, write "C3:" else "NO:"
    // 3. Wait for UART0_STATUS RXFIFO_CNT > 0, pop 2 bytes from FIFO, echo them + '\n', EBREAK
    let [l_iomux, a_iomux] = li32(10, iomux);
    let [l_gpio, a_gpio] = li32(11, gpio);
    let [l_uart, a_uart] = li32(12, uart0);
    let [l_drom, a_drom] = li32(13, drom);
    let mut words = vec![
        l_iomux,
        a_iomux,
        addi(1, 0, 0x200),
        sw(1, 10, 0),
        l_gpio,
        a_gpio,
        addi(2, 0, 4),          // bit 2 (GPIO2)
        sw(2, 11, 0x24),        // ENABLE_W1TS
        sw(2, 11, 0x08),        // OUT_W1TS (GPIO2 high)
        sw(2, 11, 0x0C),        // OUT_W1TC (GPIO2 low)
        lw(3, 11, 0x3C),        // GPIO_IN
        andi(3, 3, 0x20),       // bit 5
        l_uart,
        a_uart,
        beq(3, 0, 12),          // if bit5 == 0 skip 'C','3'
        addi(4, 0, b'C' as i32),
        sw(4, 12, 0x00),
        addi(4, 0, b'3' as i32),
        sw(4, 12, 0x00),
        l_drom,
        a_drom,
        lbu(4, 13, 0),          // read ':' from DROM
        sw(4, 12, 0x00),
        // loop 2 times reading from UART0 RX FIFO
        addi(5, 0, 2),
        // poll_rx: (offset +0)
        lw(6, 12, 0x1C),        // UART_STATUS_REG
        andi(6, 6, 0x3FF),
        beq(6, 0, -8),          // wait until RXFIFO_CNT > 0
        lbu(7, 12, 0x00),       // pop byte from FIFO
        sw(7, 12, 0x00),        // echo to TX FIFO
        addi(5, 5, -1),
        bne(5, 0, -24),         // back to poll_rx
        addi(4, 0, b'\n' as i32),
        sw(4, 12, 0x00),
        EBREAK,
    ];
    let _ = &mut words;
    let payload = words_to_bytes(&words);
    // Build a 2-segment ELF (IROM + DROM) or use ELF for IROM + test Image for DROM
    let elf = make_elf(243, entry, entry, &payload);
    let mut img = load_bytes("esp32c3.elf", &elf, &LoadOptions::default()).unwrap();
    img.segments.push(Segment {
        addr: drom,
        data: b":".to_vec(),
    });

    let rx_q = Arc::new(Mutex::new(VecDeque::new()));
    let rx_prod = Arc::clone(&rx_q);
    let producer = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(5));
        rx_prod.lock().unwrap().extend(b"OK");
    });

    let mut env = MockEnv { driven: Vec::new() };
    let cfg = Config {
        profile: ChipProfile::Esp32C3,
        max_steps: 2_000_000,
        ..Config::default()
    };
    let report = run_image_with_env_and_rx(&img, &cfg, Some(&mut env), Some(rx_q)).unwrap();
    producer.join().unwrap();

    assert_eq!(report.stop, StopReason::Halted);
    assert_eq!(report.uart_text(), "C3:OK\n");
    assert_eq!(env.driven, vec![(0, 2, true), (0, 2, false)]);

    let trace = report.trace_events(cfg.clock_hz);
    assert!(trace.iter().any(|ev| matches!(
        ev,
        TraceEvent::UartLine { port: "UART0", text, partial: false, .. } if text == "C3:OK"
    )));
    assert!(trace.iter().any(|ev| matches!(
        ev,
        TraceEvent::Pin { port: 0, pin: 2, high: true, .. }
    )));
}

#[test]
fn ch32v307_rcc_gpio_bshr_priority_and_usart1_echo() {
    let rcc = 0x4002_1000u32;
    let gpioa = 0x4001_0800u32;
    let gpioe = 0x4001_1800u32;
    let usart1 = 0x4001_3800u32;

    let [l_rcc, a_rcc] = li32(10, rcc);
    let [l_pa, a_pa] = li32(11, gpioa);
    let [l_pe, a_pe] = li32(12, gpioe);
    let [l_u1, a_u1] = li32(13, usart1);
    // Test BSHR simultaneous set+reset priority: 0x0020_0020 sets PA5 (BS5 overrides BR5)
    let [l_bshr_both, a_bshr_both] = li32(14, 0x0020_0020);
    // Set HSEON (bit 16) and PLLON (bit 24)
    let [l_rcc_on, a_rcc_on] = li32(15, (1 << 16) | (1 << 24) | 1);
    let [l_rdy_mask, a_rdy_mask] = li32(16, (1 << 17) | (1 << 25));

    let words = vec![
        // RCC clock init poll
        l_rcc,
        a_rcc,
        l_rcc_on,
        a_rcc_on,
        sw(15, 10, 0x00),       // CTLR
        l_rdy_mask,
        a_rdy_mask,
        // wait_rdy:
        lw(1, 10, 0x00),
        and(1, 1, 16),
        bne(1, 16, -8),
        // GPIOA: BSHR BS5+BR5 simultaneous -> PA5 high, then BCR -> PA5 low
        l_pa,
        a_pa,
        l_bshr_both,
        a_bshr_both,
        sw(14, 11, 0x10),       // BSHR -> PA5 = high
        addi(2, 0, 0x20),
        sw(2, 11, 0x14),        // BCR -> PA5 = low
        // GPIOE: OUTDR PE2 = high
        l_pe,
        a_pe,
        addi(3, 0, 0x04),
        sw(3, 12, 0x0C),        // OUTDR -> PE2 = high
        // USART1: wait RXNE, read DATAR, write DATAR
        l_u1,
        a_u1,
        addi(4, 0, b'V' as i32),
        sw(4, 13, 0x04),
        addi(5, 0, 2),
        // poll_rx:
        lw(6, 13, 0x00),        // STATR
        andi(6, 6, 1 << 5),     // RXNE
        beq(6, 0, -8),
        lw(7, 13, 0x04),        // DATAR
        sw(7, 13, 0x04),        // echo
        addi(5, 5, -1),
        bne(5, 0, -20),
        addi(4, 0, b'\n' as i32),
        sw(4, 13, 0x04),
        EBREAK,
    ];

    // Pack as Intel HEX at 0x0800_0000 and verify flash alias 0x0000_0000 too
    let payload = words_to_bytes(&words);
    let mut hex = String::from(":020000040800F2\n");
    for (idx, chunk) in payload.chunks(16).enumerate() {
        let addr = (idx * 16) as u16;
        let mut rec = vec![chunk.len() as u8, (addr >> 8) as u8, (addr & 0xFF) as u8, 0x00];
        rec.extend_from_slice(chunk);
        let sum: u32 = rec.iter().map(|&b| u32::from(b)).sum();
        let cksum = (0u32.wrapping_sub(sum) & 0xFF) as u8;
        hex.push(':');
        for b in rec {
            hex.push_str(&format!("{b:02X}"));
        }
        hex.push_str(&format!("{cksum:02X}\n"));
    }
    hex.push_str(":00000001FF\n");

    let cfg = Config {
        profile: ChipProfile::Ch32V307,
        clock_hz: 144_000_000,
        uart_rx: b"HI".to_vec(),
        max_steps: 100_000,
        ..Config::default()
    };
    let report = run_hex("ch32v307.hex", hex.as_bytes(), &cfg).unwrap();
    assert_eq!(report.stop, StopReason::Halted);
    assert_eq!(report.uart_text(), "VHI\n");

    let trace = report.trace_events(cfg.clock_hz);
    assert!(trace.iter().any(|ev| matches!(
        ev,
        TraceEvent::UartLine { port: "UART1", text, .. } if text == "VHI"
    )));
    assert!(trace.iter().any(|ev| matches!(
        ev,
        TraceEvent::GpioChange { port: 0, pin: 5, high: true, .. }
    )));
    assert!(trace.iter().any(|ev| matches!(
        ev,
        TraceEvent::GpioChange { port: 0, pin: 5, high: false, .. }
    )));
    assert!(trace.iter().any(|ev| matches!(
        ev,
        TraceEvent::GpioChange { port: 4, pin: 2, high: true, .. }
    )));

    // Verify 0x0000_0000 flash alias works for execution too
    let img = load_bytes("ch32v307.hex", hex.as_bytes(), &LoadOptions::default()).unwrap();
    let alias_cfg = Config {
        entry: Some(0x0000_0000),
        ..cfg
    };
    let alias_report = run_image(&img, &alias_cfg).unwrap();
    assert_eq!(alias_report.stop, StopReason::Halted);
    assert_eq!(alias_report.uart_text(), "VHI\n");
}

#[test]
fn rv32c_jr_jalr_srai_and_ch32v307_usart2_indr_rtc_fast() {
    // Test C.SRAI, C.JALR, C.JR
    let entry = ChipProfile::Esp32C3.default_entry();
    let c_li_x8_m8: u16 = (0b010 << 13) | (1 << 12) | (8 << 7) | (0x18 << 2) | 0b01; // -8
    let c_srai_x8_2: u16 = (0b100 << 13) | (0b01 << 10) | (2 << 2) | 0b01; // -2
    // Place subroutine at entry + 12: c.addi x9, 7; c.jr x1
    let c_addi_x9_7: u16 = (9 << 7) | (7 << 2) | 0b01;
    let c_jr_x1: u16 = (0b100 << 13) | (1 << 7) | 0b10;
    // Main: c.li x8, -8; c.srai x8, 2; c.li x10, 12; [auipc x11,0 -> 32b]; c.add x10, x11?
    // Easier: load target in x10 via 32-bit li32, then c.jalr x10, then c.ebreak
    let [l_sub, a_sub] = li32(10, entry + 20);
    let c_jalr_x10: u16 = (0b100 << 13) | (1 << 12) | (10 << 7) | 0b10;
    let c_ebreak: u16 = 0x9002;
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&c_li_x8_m8.to_le_bytes()); // +0
    bytes.extend_from_slice(&c_srai_x8_2.to_le_bytes()); // +2
    bytes.extend_from_slice(&l_sub.to_le_bytes()); // +4
    bytes.extend_from_slice(&a_sub.to_le_bytes()); // +8
    bytes.extend_from_slice(&c_jalr_x10.to_le_bytes()); // +12 (ra = entry + 14)
    bytes.extend_from_slice(&c_ebreak.to_le_bytes()); // +14
    bytes.extend_from_slice(&[0x01, 0x00, 0x01, 0x00]); // +16..20 padding c.nop
    bytes.extend_from_slice(&c_addi_x9_7.to_le_bytes()); // +20
    bytes.extend_from_slice(&c_jr_x1.to_le_bytes()); // +22
    let img = Image {
        format: ImageFormat::RawBin,
        segments: vec![Segment {
            addr: entry,
            data: bytes,
        }],
        entry: Some(entry),
        total_bytes: 24,
    };
    let r = run_image(&img, &Config::default()).unwrap();
    assert_eq!(r.stop, StopReason::Halted);
    assert_eq!(r.cpu.x[8] as i32, -2);
    assert_eq!(r.cpu.x[9], 7);
    assert_eq!(r.cpu.x[1], entry + 14);

    // Test ESP32-C3 RTC_FAST (0x5000_0000) & GPIO OUT direct write
    let mut bus_c3 = Bus::new(ChipProfile::Esp32C3, 160_000_000);
    bus_c3.write32(0x5000_0100, 0xCAFE_BABE).unwrap();
    assert_eq!(bus_c3.read32(0x5000_0100).unwrap(), 0xCAFE_BABE);
    bus_c3.write32(0x6000_4004, 1 << 3).unwrap();
    assert_eq!(bus_c3.take_pin_events().len(), 1);

    // Test CH32V307 USART2 (0x4000_4400) & GPIOC INDR readback
    let mut bus_v307 = Bus::new(ChipProfile::Ch32V307, 144_000_000);
    bus_v307.push_uart_rx(b"Z");
    assert_eq!(bus_v307.read32(0x4000_4400).unwrap() & (1 << 5), 1 << 5);
    assert_eq!(bus_v307.read32(0x4000_4404).unwrap(), b'Z' as u32);
    bus_v307.write32(0x4000_4404, b'Y' as u32).unwrap();
    assert_eq!(bus_v307.take_uart_tx(), vec![b'Y']);
    bus_v307.set_pin_readback(2, 13, true); // PC13 external high
    assert_eq!(bus_v307.read32(0x4001_1008).unwrap() & (1 << 13), 1 << 13);
}
