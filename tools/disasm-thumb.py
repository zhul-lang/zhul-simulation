#!/usr/bin/env python3
"""极简 ARMv7-M Thumb 反汇编器（只覆盖zhul-simulation执行内核已实现的编码 + 常见指令）。

用途：定位固件"从哪条指令跳到哪"这类问题。**不是**通用反汇编器：
遇到不认识的编码就打 .hword，宁可说不知道，也不猜。

用法： disasm-thumb.py <文件.elf|.bin> [--at 0x地址] [--count N]
"""
import struct
import sys


def flat_image(segs):
    """把可加载段拼成 (base, bytes)，中间空洞补 0。

    为什么需要：链接器常把只读数据与代码分成两个 PT_LOAD，
    只取第一个段会得到一个"只有几十字节"的假映像。
    """
    lo = min(segs)
    hi = max(k + len(v) for k, v in segs.items())
    buf = bytearray(hi - lo)
    for k, v in segs.items():
        buf[k - lo:k - lo + len(v)] = v
    return lo, bytes(buf)


def load_bin(path):
    """从 ELF 取出可加载段；非 ELF 则当作裸二进制。"""
    data = open(path, "rb").read()
    if data[:4] != b"\x7fELF":
        return {0x08000000: data}
    if data[4] != 1 or data[5] != 1:
        raise SystemExit("只支持 32 位小端 ELF")
    e_phoff, = struct.unpack_from("<I", data, 28)
    e_phentsize, e_phnum = struct.unpack_from("<HH", data, 42)
    segs = {}
    for i in range(e_phnum):
        off = e_phoff + i * e_phentsize
        p_type, p_offset, p_vaddr, _, p_filesz, _ = struct.unpack_from("<IIIIII", data, off)
        if p_type == 1 and p_filesz:
            segs[p_vaddr] = data[p_offset:p_offset + p_filesz]
    return segs


def seg_at(segs, addr):
    for base, b in sorted(segs.items()):
        if base <= addr < base + len(b):
            return base, b
    return None, None


def u16(segs, addr):
    base, b = seg_at(segs, addr)
    if b is None or addr + 2 > base + len(b):
        return None
    return struct.unpack_from("<H", b, addr - base)[0]


def u32(segs, addr):
    base, b = seg_at(segs, addr)
    if b is None or addr + 4 > base + len(b):
        return None
    return struct.unpack_from("<I", b, addr - base)[0]


CONDS = ["eq", "ne", "cs", "cc", "mi", "pl", "vs", "vc",
         "hi", "ls", "ge", "lt", "gt", "le", "-", "-"]


def decode(segs, a):
    """返回 (反汇编文本, 长度字节)。不认识就返回 (.hword, 2)。"""
    h = u16(segs, a)
    if h is None:
        return None, 2
    # 32 位前缀
    if (h >> 11) in (0b11101, 0b11110, 0b11111):
        h2 = u16(segs, a + 2)
        if h2 is None:
            return ".hword", 2
        w = (h << 16) | h2
        # BL / BLX
        if (h & 0xF800) == 0xF000 and (h2 & 0x1000):
            s = (h >> 10) & 1
            imm10 = h & 0x3FF
            j1 = (h2 >> 13) & 1
            j2 = (h2 >> 11) & 1
            imm11 = h2 & 0x7FF
            i1 = (~(j1 ^ s)) & 1
            i2 = (~(j2 ^ s)) & 1
            off = (s << 24) | (i1 << 23) | (i2 << 22) | (imm10 << 12) | (imm11 << 1)
            off = (off ^ (1 << 24)) - (1 << 24)
            # BL 是 32 位指令：目标 = addr + 4 + off
            return f"bl 0x{a + 4 + off:08X}", 4
        # MOVW / MOVT
        if (h & 0xF800) == 0xF000 and (h2 & 0x8000) == 0:
            field = h & 0x03F0
            i = (h >> 10) & 1
            imm4 = h & 0xF
            imm3 = (h2 >> 12) & 7
            rd = (h2 >> 8) & 0xF
            imm8 = h2 & 0xFF
            imm16 = (imm4 << 12) | (i << 11) | (imm3 << 8) | imm8
            if field == 0x0240:
                return f"movw r{rd}, #0x{imm16:04X}", 4
            if field == 0x02C0:
                return f"movt r{rd}, #0x{imm16:04X}", 4
            if field == 0x0200:
                return f"addw r{rd}, r{h & 0xF}, #0x{imm16:03X}", 4
            if field == 0x02A0:
                return f"subw r{rd}, r{h & 0xF}, #0x{imm16:03X}", 4
        return f".word 0x{w:08X}", 4
    # 16 位
    top = h >> 12
    if top in (0x0, 0x1) and (h & 0x1800) == 0x1800:
        # ADDS/SUBS reg
        op = "adds" if (h >> 9) & 1 else "subs"
        return f"{op} r{h & 7}, r{(h >> 3) & 7}, r{(h >> 6) & 7}", 2
    if top in (0x0, 0x1):
        return ".hword", 2
    if top == 0x2:
        if (h & 0x1800) == 0x0000:
            return f"movs r{(h >> 8) & 7}, #{(h & 0xFF)}", 2
        if (h & 0x1800) == 0x0800:
            return f"cmp r{(h >> 8) & 7}, #{(h & 0xFF)}", 2
        if (h & 0x1800) == 0x1000:
            return f"adds r{(h >> 8) & 7}, #{(h & 0xFF)}", 2
        return f"subs r{(h >> 8) & 7}, #{(h & 0xFF)}", 2
    if top == 0x3:
        return f"adds r{(h >> 8) & 7}, #{(h & 0xFF)}", 2
    if top == 0x4:
        if (h & 0xFC00) == 0x4400:
            op = ["add", "cmp", "mov", "bx"][(h >> 8) & 3]
            dm, rn = (h >> 7) & 1, (h & 7) | (((h >> 7) & 1) << 3)
            rm = (h >> 3) & 0xF
            if op == "bx":
                return f"bx r{rm}", 2
            rd = (h & 7) | (((h >> 7) & 1) << 3)
            return f"{op} r{rd}, r{rm}", 2
        if (h & 0xFF00) == 0xBF00:
            if h == 0xBF00:
                return "nop", 2
            return ".hword", 2
        return ".hword", 2
    if top == 0x5:
        return f"ldr/str r{(h >> 0) & 7}, [r{(h >> 3) & 7}, r{(h >> 6) & 7}]", 2
    if top in (0x6, 0x7):
        size = "b" if h & 0x1000 else ""
        load = "ldr" if h & 0x0800 else "str"
        return f"{load}{size} r{h & 7}, [r{(h >> 3) & 7}, #{(h >> 6) & 0x1F}]", 2
    if top == 0x8:
        load = "ldrh" if h & 0x0800 else "strh"
        return f"{load} r{h & 7}, [r{(h >> 3) & 7}, #{(h >> 6) & 0x1F}]", 2
    if top == 0x9:
        load = "ldr" if h & 0x0800 else "str"
        return f"{load} r{(h >> 8) & 7}, [sp, #{(h & 0xFF) * 4}]", 2
    if top == 0xA:
        rd = (h >> 8) & 7
        if h & 0x0800:
            return f"adr r{rd}, 0x{((a + 4) & ~3) + (h & 0xFF) * 4:08X}", 2
        return f"add r{rd}, sp, #{(h & 0xFF) * 4}", 2
    if top == 0xB:
        if (h & 0xFF00) == 0xB000:
            op = "sub" if h & 0x80 else "add"
            return f"{op} sp, #{(h & 0x7F) * 4}", 2
        if (h & 0xFE00) == 0xB400:
            return f"push {{...}} (0x{h & 0x1FF:03X})", 2
        if (h & 0xFE00) == 0xBC00:
            return f"pop {{...}} (0x{h & 0x1FF:03X})", 2
        if (h & 0xFF00) == 0xBE00:
            return f"bkpt #0x{h & 0xFF:02X}", 2
        if (h & 0xF500) == 0xB100:
            return ".hword (cbz/cbnz)", 2
        return ".hword (extend/it)", 2
    if top == 0xC:
        load = "ldr" if h & 0x0800 else "str"
        return f"{load} r{(h >> 8) & 7}, [r{(h >> 3) & 7}, #{(h & 0xFF) * 4}]", 2
    if top == 0xD:
        cond = (h >> 8) & 0xF
        off = h & 0xFF
        off = (off ^ 0x80) - 0x80
        # 16 位条件分支：目标 = addr + 2 + 2*imm8（不是 addr+4）
        return f"b{CONDS[cond]} 0x{a + 2 + off * 2:08X}", 2
    if top == 0xE:
        off = h & 0x7FF
        off = (off ^ 0x400) - 0x400
        # 16 位无条件分支：目标 = addr + 2 + 2*imm11
        return f"b 0x{a + 2 + off * 2:08X}", 2
    return ".hword", 2


def main():
    if len(sys.argv) < 2:
        raise SystemExit(__doc__)
    segs = load_bin(sys.argv[1])
    at = None
    count = 40
    i = 2
    while i < len(sys.argv):
        if sys.argv[i] == "--at":
            at = int(sys.argv[i + 1], 16)
            i += 2
        elif sys.argv[i] == "--count":
            count = int(sys.argv[i + 1])
            i += 2
        else:
            i += 1
    if "--scan-pushpop" in sys.argv:
        # **逐段**扫描：段之间可能有巨大空洞（Flash 与 RAM 相隔 384MB），
        # 把它们补零拼起来会让线性扫描在空洞里失步。
        total = 0
        suspects = []
        for base in sorted(segs):
            seg = segs[base]
            ev = []
            a = base
            while a < base + len(seg):
                h = u16(segs, a)
                if h is None:
                    break
                if (h & 0xFE00) == 0xB400 or (h & 0xFE00) == 0xBC00:
                    n = bin(h & 0xFF).count("1") + (1 if h & 0x100 else 0)
                    ev.append((a, "push" if (h & 0xFE00) == 0xB400 else "pop", n, h))
                _, ln = decode(segs, a)
                a += ln
            total += len(ev)
            print(f"段 0x{base:08X}（{len(seg)} 字节）：{len(ev)} 条 push/pop")
            for i in range(len(ev) - 1):
                (a1, k1, n1, h1), (a2, k2, n2, _) = ev[i], ev[i + 1]
                if k1 == "push" and k2 == "pop" and n1 != n2:
                    suspects.append((a1, n1, a2, n2, h1))
        print(f"\npush/pop 合计 {total} 条；相邻 push→pop 数量不等的：")
        if suspects:
            for a1, n1, a2, n2, h1 in suspects:
                print(f"  0x{a1:08X} push {n1} vs 0x{a2:08X} pop {n2}  (0x{h1:04X})")
        else:
            print("  （无）")
        return
    if "--vectors" in sys.argv:
        base = min(k for k in segs if k >= 0x08000000)
        words = [u32(segs, base + i * 4) for i in range(16)]
        print(f"向量表（{base:#010x}）：")
        print(f"  [0]  初始栈顶   SP    = 0x{words[0]:08X}")
        names = ["Reset", "NMI", "HardFault", "MemManage", "BusFault",
                 "UsageFault", "-", "-", "-", "-", "SVCall", "-", "-",
                 "PendSV", "SysTick"]
        for i in range(1, 16):
            n = names[i - 1]
            print(f"  [{i:>2}] {n:<12} = 0x{words[i]:08X}")
        return
    if "--last" in sys.argv:
        # 从 Reset 向量开始，顺序反汇编整个 .text（遇到分支不跟随），
        # 用来定位"某地址附近有哪些指令"。
        base = min(k for k in segs if k >= 0x08000000)
        reset = u32(segs, base + 4) & ~1
        at = reset
    if at is None:
        at = min(segs)
    a = at
    for _ in range(count):
        text, n = decode(segs, a)
        if text is None:
            print(f"0x{a:08X}  <超出镜像>")
            break
        raw = u32(segs, a) if n == 4 else u16(segs, a)
        print(f"0x{a:08X}  {raw:0{n * 2}X}  {text}")
        a += n


if __name__ == "__main__":
    main()
