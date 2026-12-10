#!/usr/bin/env bash
# 构建示例固件：rustc + rust-lld → ELF → Intel HEX。
#
# 为什么不用 arm-none-eabi：本机没有它，而这条链路同样能产出**真实**的
# thumbv7m 产物（rust-lld 是 rust 自带的 LLVM 链接器）。
# 它同时证明了zhul-simulation「支持任意工具链产物」这条定位不是空话。
#
# 用法： firmware/build.sh [输出目录，默认 target/smoke]
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
out="${1:-$root/target/smoke}"
mkdir -p "$out"

rustc --target thumbv7m-none-eabi --edition 2021 -O --crate-type bin \
  -C link-arg=-T"$root/firmware/linker.ld" \
  -C link-arg=-eReset_Handler \
  -C link-arg=--gc-sections \
  -C linker=rust-lld \
  -o "$out/blink.elf" "$root/firmware/blink.rs"

# ELF → Intel HEX（只搬可装载段；校验和按二补数）
python3 - "$out/blink.elf" "$out/blink.hex" <<'PY'
import struct, sys, pathlib

elf = pathlib.Path(sys.argv[1]).read_bytes()
out = pathlib.Path(sys.argv[2])

assert elf[:4] == b"\x7fELF", "不是 ELF"
e_phoff, = struct.unpack_from("<I", elf, 28)
e_phentsize, e_phnum = struct.unpack_from("<HH", elf, 42)

segs = []
for i in range(e_phnum):
    off = e_phoff + i * e_phentsize
    p_type, p_offset, p_vaddr, _, p_filesz, p_memsz = struct.unpack_from("<IIIIII", elf, off)
    if p_type != 1:            # PT_LOAD
        continue
    data = bytearray(elf[p_offset:p_offset + p_filesz])
    data.extend(b"\x00" * (p_memsz - p_filesz))   # .bss 补零（HEX 里只搬有内容的部分）
    segs.append((p_vaddr, bytes(data)))

segs.sort()

def rec(rtype: int, offset: int, data: bytes) -> str:
    b = bytes([len(data)]) + struct.pack(">H", offset) + bytes([rtype]) + data
    return ":" + b.hex().upper() + f"{(-sum(b)) & 0xFF:02X}"

lines, upper = [], None
for addr, data in segs:
    hi = addr >> 16
    if hi != upper:
        lines.append(rec(0x04, 0, struct.pack(">H", hi)))
        upper = hi
    for i in range(0, len(data), 16):
        lines.append(rec(0x00, (addr + i) & 0xFFFF, data[i:i + 16]))
lines.append(rec(0x01, 0, b""))
out.write_text("\n".join(lines) + "\n")
print(f"{out}: {len(lines)} 条记录, {sum(len(d) for _, d in segs)} 字节")
PY

echo "ELF: $out/blink.elf"
echo "HEX: $out/blink.hex"
