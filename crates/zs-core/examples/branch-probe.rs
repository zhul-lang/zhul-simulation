//! 判定 16 位分支的基址：与zhul产物 + llvm-objdump 的已知编码对照。
//!
//! 判据来自真实产物：`Reset_Handler` 尾部的 `0xE7FE`（自旋）位于 0x8000236，
//! llvm-objdump 解出目标 = 自身。用 `IA+4+2*imm` 才命中，`IA+2+2*imm` 偏 2。
use zs_core::exec::Cpu;
use zs_core::memory::{self, Memory};

fn run_branch(h: u16) -> u32 {
    let mut mem = Memory::new(memory::stm32f103c8t6());
    let mut bytes = [0x00u8, 0xBF].repeat(7); // 0x08000000..0x0D = NOP
    bytes.extend_from_slice(&0x4280u16.to_le_bytes()); // 0x0800000E = cmp r0, r0 → Z=1
    bytes.extend_from_slice(&h.to_le_bytes()); // 0x08000010 = B
    bytes.extend_from_slice(&[0x00, 0xBF, 0x00, 0xBF, 0x00, 0xBF]);
    mem.load_bytes(0x0800_0000, &bytes).unwrap();
    let mut cpu = Cpu::new(0x0800_0000 | 1, 0x2000_4000);
    for _ in 0..10 {
        cpu.step(&mut mem).unwrap();
    }
    cpu.pc()
}

fn main() {
    println!("指令放在 0x08000010；下表给出「标准目标」与「zhul-simulation实际」：");
    // 无条件 B 用 11 位立即数；条件分支 B<c> 用 8 位——两者不能混用同一个掩码
    for (h, bits, note) in [
        (0xE7FEu16, 11u32, "标准 b .（自旋，来自zhul产物尾部）"),
        (0xE7FF, 11, "imm11=-1 → 下一条"),
        // 0xD0xx = BEQ。必须先让 Z 置位才会跳转，所以前面放 `cmp r0, r0`（0x4280）
        (0xD002, 8, "BEQ +4（前面已有 cmp r0,r0 置 Z）"),
    ] {
        let raw = (h as u32) & ((1 << bits) - 1);
        let shift = 32 - bits;
        let signed = ((raw << shift) as i32) >> shift;
        let std = 0x0800_0010i32 + 4 + signed * 2;
        let got = run_branch(h);
        let mark = if got as i32 == std { "✅" } else { "❌" };
        println!("  0x{h:04X} {note:<28} 标准 0x{std:08X}  zhul-simulation 0x{got:08X}  {mark}");
    }
}
