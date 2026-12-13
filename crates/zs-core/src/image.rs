//! 镜像装载：Intel HEX / SREC / 裸 BIN / ELF → 内存映像。
//!
//! 设计依据：[`docs/03-执行内核与镜像加载.md`](../../../docs/03-执行内核与镜像加载.md)§2。
//!
//! 三条纪律：
//! 1. **每个失败都要能定位**：说清第几条记录、期望值、实际值、合法区间。
//! 2. **失败要给码**：`E-Y1001`–`E-Y1007`，见 [`crate::error::FaultKind`]。
//! 3. **不猜**：显式格式声明与自动判定不一致就报错，而不是挑一个继续。

use crate::error::{Fault, FaultKind, Result};
use crate::memory::Memory;

/// 镜像格式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageFormat {
    /// Intel HEX（首字符 `:`）。
    IntelHex,
    /// Motorola S-record（首字符 `S`）。
    Srec,
    /// 裸二进制：**必须**由清单给出加载地址。
    RawBin,
    /// ELF（`\x7fELF`）。
    Elf,
}

impl ImageFormat {
    pub fn name(self) -> &'static str {
        match self {
            ImageFormat::IntelHex => "intel_hex",
            ImageFormat::Srec => "srec",
            ImageFormat::RawBin => "raw_bin",
            ImageFormat::Elf => "elf",
        }
    }

    /// 从内容自动判定。判定不了返回 `None`（调用方报 `E-Y1002`）。
    pub fn detect(bytes: &[u8]) -> Option<Self> {
        if bytes.starts_with(b"\x7fELF") {
            return Some(ImageFormat::Elf);
        }
        match bytes.first() {
            Some(b':') => Some(ImageFormat::IntelHex),
            Some(b'S') => Some(ImageFormat::Srec),
            _ => None,
        }
    }
}

/// 一段已定位的镜像数据。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Segment {
    pub addr: u32,
    pub data: Vec<u8>,
}

/// 解析后的镜像（尚未写入存储器）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    pub format: ImageFormat,
    pub segments: Vec<Segment>,
    /// 记录里显式给出的入口（HEX 的类型 05、SREC 的 S7/S8/S9、ELF 的 e_entry）。
    /// 为 `None` 时入口由向量表推断。
    pub entry: Option<u32>,
    /// 字节总数（校验和通过的数据）。
    pub total_bytes: usize,
}

impl Image {
    /// 最低装载地址（用于向量表判定）。
    pub fn lowest_addr(&self) -> Option<u32> {
        self.segments.iter().map(|s| s.addr).min()
    }

    /// 把镜像写入存储器。`load_address` 仅对裸 BIN 有意义。
    pub fn load_into(&self, mem: &mut Memory) -> Result<()> {
        for seg in &self.segments {
            mem.load_bytes(seg.addr, &seg.data)?;
        }
        Ok(())
    }
}

/// 装载选项（来自工程清单的 `image` 段）。
#[derive(Debug, Clone, Default)]
pub struct LoadOptions {
    /// 显式格式；`None` 表示自动判定。
    pub format: Option<ImageFormat>,
    /// 裸 BIN 的加载地址。
    pub load_address: Option<u32>,
    /// 显式入口覆盖。
    pub entry: Option<u32>,
}

/// 校验显式加载地址与产物自带地址是否冲突（`E-Y1003`）。
///
/// 什么时候会冲突：清单里给了 `image.load_address`，但产物（hex/srec/elf）自己带地址，
/// 且两者不一致。这时**不能**挑一个继续——用户的意思是"我想放到这里"，
/// 产物的意思是"我本来就该在那里"；两种意图矛盾必须报出来。
///
/// 裸 BIN 不适用：它没有自带地址，`load_address` 就是唯一来源。
fn check_load_address_agreement(file_label: &str, image: &Image, opts: &LoadOptions) -> Result<()> {
    let Some(want) = opts.load_address else {
        return Ok(());
    };
    if image.format == ImageFormat::RawBin {
        return Ok(());
    }
    let Some(lowest) = image.lowest_addr() else {
        return Ok(());
    };
    if lowest != want {
        return Err(Fault::new(
            FaultKind::AddressConflict,
            format!("{file_label}: 清单给的加载地址与产物自带地址不一致"),
        )
        .field("image.load_address", format!("0x{want:08X}"))
        .field(
            format!("产物（{}）自带", image.format.name()),
            format!("0x{lowest:08X}"),
        ));
    }
    Ok(())
}

/// 装载结果：镜像 + 向量表 + 入口。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedImage {
    pub image: Image,
    /// 初始栈顶（向量表第 0 项）。
    pub initial_sp: u32,
    /// 复位向量（向量表第 1 项，已保留 Thumb 位）。
    pub reset_vector: u32,
    /// 实际执行入口：显式入口 > 复位向量。
    pub entry: u32,
}

/// 从"文件内容 + 文件名"装载。
///
/// `file_label` 只用于报文（诊断要能指回文件），不参与解析。
pub fn load_bytes(file_label: &str, bytes: &[u8], opts: &LoadOptions) -> Result<Image> {
    let detected = ImageFormat::detect(bytes);
    let format = match (opts.format, detected) {
        // 显式声明优先，但**必须**与自动判定一致，否则报错（不猜）
        (Some(explicit), Some(auto)) if explicit != auto => {
            return Err(Fault::new(
                FaultKind::UnsupportedFormat,
                format!(
                    "{file_label}: 显式声明的格式 ({}) 与内容判定 ({}) 不一致",
                    explicit.name(),
                    auto.name()
                ),
            )
            .field("前 16 字节", hex_preview(bytes)));
        }
        (Some(explicit), _) => explicit,
        (None, Some(auto)) => auto,
        // 给了加载地址就是裸 BIN 的意图：先按意图走，让越界之类的真正问题在**它自己的层**
        // 报出来（E-Y1005），而不是被一个笼统的"格式无法识别"（E-Y1002）挡在前面。
        (None, None) if opts.load_address.is_some() => ImageFormat::RawBin,
        (None, None) => {
            return Err(Fault::new(
                FaultKind::UnsupportedFormat,
                format!(
                    "{file_label}: 无法判定产物格式（既不是 hex/srec/elf，也不是可识别的裸二进制）"
                ),
            )
            .field("前 16 字节", hex_preview(bytes)));
        }
    };

    let image = match format {
        ImageFormat::IntelHex => parse_intel_hex(file_label, bytes),
        ImageFormat::Srec => parse_srec(file_label, bytes),
        ImageFormat::Elf => parse_elf(file_label, bytes, opts),
        ImageFormat::RawBin => {
            let Some(addr) = opts.load_address else {
                return Err(Fault::new(
                    FaultKind::UnsupportedFormat,
                    format!("{file_label}: 裸二进制必须由清单给出加载地址（image.load_address）"),
                ));
            };
            Ok(Image {
                format,
                segments: vec![Segment {
                    addr,
                    data: bytes.to_vec(),
                }],
                entry: opts.entry,
                total_bytes: bytes.len(),
            })
        }
    }?;
    check_load_address_agreement(file_label, &image, opts)?;
    Ok(image)
}

/// 把镜像写入存储器，并从向量表确定入口与栈顶。
///
/// 校验顺序刻意如此：先装载（能发现越界），再验向量表（能发现"装了但跑不起来"）。
/// 反过来的话，一个越界镜像会先报"向量表非法"，把真正的原因藏起来。
pub fn load_into_memory(
    file_label: &str,
    image: Image,
    mem: &mut Memory,
    opts: &LoadOptions,
) -> Result<LoadedImage> {
    image.load_into(mem)?;

    let base = image.lowest_addr().ok_or_else(|| {
        Fault::new(
            FaultKind::InvalidVectorTable,
            format!("{file_label}: 镜像没有任何数据段"),
        )
    })?;

    let initial_sp = mem
        .read_u32(base)
        .map_err(|e| vector_fault(file_label, base, &e))?;
    let reset_vector = mem
        .read_u32(base + 4)
        .map_err(|e| vector_fault(file_label, base, &e))?;

    let ram = mem
        .regions()
        .iter()
        .find(|r| r.name == "ram")
        .map(|r| (r.start, r.end_exclusive()));

    // ① SP 必须落在 RAM 内（对齐 8 字节是 AAPCS 的硬要求，见 spec/abi-and-targets.md§2）
    let (ram_start, ram_end) = ram.ok_or_else(|| {
        Fault::new(
            FaultKind::InvalidVectorTable,
            format!("{file_label}: 存储器布局里没有 ram 区域，无法校验栈顶"),
        )
    })?;
    if initial_sp < ram_start || initial_sp > ram_end {
        return Err(Fault::new(
            FaultKind::InvalidVectorTable,
            format!("{file_label}: 向量表第 0 项（初始栈顶）非法"),
        )
        .field("SP", format!("0x{initial_sp:08X}"))
        .field(
            "合法区间",
            format!("0x{ram_start:08X}–0x{ram_end:08X}（含末地址）"),
        ));
    }

    // ② Reset 不能为 0，且最低位必须是 1（Thumb）
    if reset_vector == 0 || reset_vector & 1 == 0 {
        return Err(Fault::new(
            FaultKind::InvalidVectorTable,
            format!("{file_label}: 向量表第 1 项（Reset）非法"),
        )
        .field("Reset", format!("0x{reset_vector:08X}"))
        .field("要求", "非 0，且最低位为 1（Thumb 状态）"));
    }

    // ③ 入口必须落在可执行区域
    let entry = opts.entry.unwrap_or(reset_vector);
    let entry_addr = entry & !1;
    if entry == 0 {
        return Err(Fault::new(
            FaultKind::InvalidEntry,
            format!("{file_label}: 入口为 0"),
        ));
    }
    match mem.region_of(entry_addr) {
        Some(r) if r.executable => {}
        Some(r) => {
            return Err(Fault::new(
                FaultKind::InvalidEntry,
                format!(
                    "{file_label}: 入口 0x{entry_addr:08X} 落在不可执行区域 {}",
                    r.name
                ),
            ));
        }
        None => {
            return Err(Fault::new(
                FaultKind::InvalidEntry,
                format!("{file_label}: 入口 0x{entry_addr:08X} 不属于任何区域"),
            ));
        }
    }

    Ok(LoadedImage {
        image,
        initial_sp,
        reset_vector,
        entry,
    })
}

fn vector_fault(file_label: &str, base: u32, e: &Fault) -> Fault {
    Fault::new(
        FaultKind::InvalidVectorTable,
        format!(
            "{file_label}: 无法读取向量表（起始 0x{base:08X}）：{}",
            e.message
        ),
    )
}

fn hex_preview(bytes: &[u8]) -> String {
    bytes
        .iter()
        .take(16)
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(" ")
}

// ── Intel HEX ────────────────────────────────────────────────────────────────

/// 解析 Intel HEX。
///
/// 记录类型：`00` 数据、`01` 结束、`02` 扩展段地址、`03` 起始段地址、`04` 扩展线性地址、`05` 起始线性地址。
/// 每种类型的**记录长度**都要校验：长度写错是产物损坏的常见形态，不能靠"看起来像"放过去。
fn parse_intel_hex(file_label: &str, bytes: &[u8]) -> Result<Image> {
    let text = std::str::from_utf8(bytes).map_err(|_| {
        Fault::new(
            FaultKind::UnsupportedFormat,
            format!("{file_label}: 首字符是 `:` 但不是合法 UTF-8 文本"),
        )
    })?;

    let mut segments: Vec<Segment> = Vec::new();
    let mut upper: u32 = 0; // 扩展线性/段地址的高位
    let mut entry: Option<u32> = None;
    let mut total: usize = 0;
    let mut saw_eof = false;

    for (idx, raw) in text.lines().enumerate() {
        let lineno = (idx + 1) as u32;
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if !line.starts_with(':') {
            return Err(Fault::new(
                FaultKind::ChecksumMismatch,
                format!("{file_label}: 第 {lineno} 行不是 Intel HEX 记录（应以 `:` 开头）"),
            )
            .field("该行", line.chars().take(24).collect::<String>()));
        }
        let body = &line[1..];
        if body.len() % 2 != 0 {
            return Err(Fault::new(
                FaultKind::ChecksumMismatch,
                format!("{file_label}: 第 {lineno} 行十六进制字符个数为奇数"),
            ));
        }
        let raw_bytes: Vec<u8> = (0..body.len())
            .step_by(2)
            .map(|i| {
                u8::from_str_radix(&body[i..i + 2], 16).map_err(|_| {
                    Fault::new(
                        FaultKind::ChecksumMismatch,
                        format!("{file_label}: 第 {lineno} 行含非十六进制字符"),
                    )
                })
            })
            .collect::<Result<Vec<u8>>>()?;

        // 校验和覆盖长度+地址+类型+数据（即除校验和字节以外的全部），加上校验和本身应为 0
        let sum: u32 = raw_bytes.iter().map(|b| *b as u32).sum();
        if sum & 0xFF != 0 {
            return Err(Fault::new(
                FaultKind::ChecksumMismatch,
                format!("{file_label}: 第 {lineno} 行校验和错误"),
            )
            .field("该行", line.to_string())
            .field(
                "字节和 & 0xFF",
                format!("0x{:02X}（应为 0x00）", sum & 0xFF),
            ));
        }

        let len = raw_bytes[0] as usize;
        if raw_bytes.len() != len + 5 {
            return Err(Fault::new(
                FaultKind::ChecksumMismatch,
                format!("{file_label}: 第 {lineno} 行长度字段与实际字节数不符"),
            )
            .field("长度字段", len.to_string())
            .field(
                "实际数据字节",
                (raw_bytes.len().saturating_sub(5)).to_string(),
            ));
        }
        let offset = ((raw_bytes[1] as u32) << 8) | raw_bytes[2] as u32;
        let rtype = raw_bytes[3];
        let data = &raw_bytes[4..4 + len];

        match rtype {
            0x00 => {
                let addr = upper.wrapping_add(offset);
                // 按内容切段：相邻记录若地址连续则并入同一段，否则新开一段
                if let Some(last) = segments.last_mut() {
                    let end = last.addr as usize + last.data.len();
                    if end == addr as usize {
                        last.data.extend_from_slice(data);
                        total += data.len();
                        continue;
                    }
                }
                segments.push(Segment {
                    addr,
                    data: data.to_vec(),
                });
                total += data.len();
            }
            0x01 => {
                saw_eof = true;
                break;
            }
            0x02 => {
                expect_len(file_label, lineno, len, 2, "扩展段地址")?;
                upper = (((data[0] as u32) << 8) | data[1] as u32) << 4;
            }
            0x04 => {
                expect_len(file_label, lineno, len, 2, "扩展线性地址")?;
                upper = ((data[0] as u32) << 8 | data[1] as u32) << 16;
            }
            0x03 => {
                expect_len(file_label, lineno, len, 4, "起始段地址")?;
                // CS:IP 形式；仿真里入口只取 IP 部分意义不大，记录为 0 段内的偏移
                entry = Some(((data[2] as u32) << 8 | data[3] as u32) | 1);
            }
            0x05 => {
                expect_len(file_label, lineno, len, 4, "起始线性地址")?;
                entry = Some(
                    ((data[0] as u32) << 24)
                        | ((data[1] as u32) << 16)
                        | ((data[2] as u32) << 8)
                        | data[3] as u32,
                );
            }
            other => {
                return Err(Fault::new(
                    FaultKind::ChecksumMismatch,
                    format!("{file_label}: 第 {lineno} 行含未知记录类型 0x{other:02X}"),
                ));
            }
        }
    }

    if !saw_eof {
        return Err(Fault::new(
            FaultKind::ChecksumMismatch,
            format!("{file_label}: 缺少结束记录（`:00000001FF`），文件可能被截断"),
        ));
    }
    if segments.is_empty() {
        return Err(Fault::new(
            FaultKind::ChecksumMismatch,
            format!("{file_label}: 没有任何数据记录"),
        ));
    }
    segments.sort_by_key(|s| s.addr);
    detect_overlap(file_label, &segments, "记录")?;

    Ok(Image {
        format: ImageFormat::IntelHex,
        segments,
        entry,
        total_bytes: total,
    })
}

fn expect_len(file_label: &str, lineno: u32, got: usize, want: usize, what: &str) -> Result<()> {
    if got != want {
        return Err(Fault::new(
            FaultKind::ChecksumMismatch,
            format!("{file_label}: 第 {lineno} 行 {what} 记录长度应为 {want}，实际 {got}"),
        ));
    }
    Ok(())
}

/// 段重叠检测。重叠说明产物有问题（重复链接或拼接错误），不能静默取其一。
fn detect_overlap(file_label: &str, segments: &[Segment], what: &str) -> Result<()> {
    for w in segments.windows(2) {
        let (a, b) = (&w[0], &w[1]);
        let a_end = a.addr as usize + a.data.len();
        if a_end > b.addr as usize {
            return Err(Fault::new(
                FaultKind::AddressConflict,
                format!(
                    "{file_label}: {what}地址重叠：0x{:08X}–0x{:08X} 与 0x{:08X}–0x{:08X}",
                    a.addr,
                    a_end - 1,
                    b.addr,
                    b.addr as usize + b.data.len() - 1
                ),
            ));
        }
    }
    Ok(())
}

// ── Motorola S-record ────────────────────────────────────────────────────────

/// 解析 SREC。支持 S0/S1/S2/S3（数据）、S5/S6（计数）、S7/S8/S9（起始地址）。
fn parse_srec(file_label: &str, bytes: &[u8]) -> Result<Image> {
    let text = std::str::from_utf8(bytes).map_err(|_| {
        Fault::new(
            FaultKind::UnsupportedFormat,
            format!("{file_label}: 首字符是 `S` 但不是合法 UTF-8 文本"),
        )
    })?;

    let mut segments: Vec<Segment> = Vec::new();
    let mut entry: Option<u32> = None;
    let mut total = 0usize;
    let mut saw_data = false;
    let mut saw_terminator = false;

    for (idx, raw) in text.lines().enumerate() {
        let lineno = (idx + 1) as u32;
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        let b = line.as_bytes();
        if b.len() < 4 || b[0] != b'S' {
            return Err(Fault::new(
                FaultKind::ChecksumMismatch,
                format!("{file_label}: 第 {lineno} 行不是 S-record（应以 `S` 开头）"),
            ));
        }
        let kind = b[1];
        let body = &line[2..];
        if body.len() % 2 != 0 {
            return Err(Fault::new(
                FaultKind::ChecksumMismatch,
                format!("{file_label}: 第 {lineno} 行十六进制字符个数为奇数"),
            ));
        }
        let raw_bytes: Vec<u8> = (0..body.len())
            .step_by(2)
            .map(|i| {
                u8::from_str_radix(&body[i..i + 2], 16).map_err(|_| {
                    Fault::new(
                        FaultKind::ChecksumMismatch,
                        format!("{file_label}: 第 {lineno} 行含非十六进制字符"),
                    )
                })
            })
            .collect::<Result<Vec<u8>>>()?;

        let count = raw_bytes[0] as usize;
        if raw_bytes.len() != count + 1 {
            return Err(Fault::new(
                FaultKind::ChecksumMismatch,
                format!("{file_label}: 第 {lineno} 行字节计数与实际不符"),
            )
            .field("计数字段", count.to_string())
            .field(
                "实际后续字节",
                raw_bytes.len().saturating_sub(1).to_string(),
            ));
        }
        // S-record 校验和：计数字节 + 地址 + 数据 + 校验和 == 0xFF
        let one = raw_bytes[..raw_bytes.len() - 1]
            .iter()
            .fold(0u32, |acc, x| acc + *x as u32);
        let checksum = raw_bytes[raw_bytes.len() - 1] as u32;
        if (one + checksum) & 0xFF != 0xFF {
            return Err(Fault::new(
                FaultKind::ChecksumMismatch,
                format!("{file_label}: 第 {lineno} 行校验和错误"),
            )
            .field("该行", line.to_string())
            .field(
                "校验字节",
                format!("0x{checksum:02X}（应为 0x{:02X}）", (!one) & 0xFF),
            ));
        }

        let addr_len = match kind {
            b'0' | b'1' | b'5' | b'9' => 2,
            b'2' | b'6' | b'8' => 3,
            b'3' | b'7' => 4,
            other => {
                return Err(Fault::new(
                    FaultKind::ChecksumMismatch,
                    format!("{file_label}: 第 {lineno} 行含未知 S-record 类型 S{other}"),
                ));
            }
        };
        if raw_bytes.len() < 1 + addr_len + 1 {
            return Err(Fault::new(
                FaultKind::ChecksumMismatch,
                format!("{file_label}: 第 {lineno} 行太短，放不下 {addr_len} 字节地址"),
            ));
        }
        let mut addr: u32 = 0;
        for i in 0..addr_len {
            addr = (addr << 8) | raw_bytes[1 + i] as u32;
        }
        let data = &raw_bytes[1 + addr_len..raw_bytes.len() - 1];

        match kind {
            b'1' | b'2' | b'3' => {
                if let Some(last) = segments.last_mut() {
                    let end = last.addr as usize + last.data.len();
                    if end == addr as usize {
                        last.data.extend_from_slice(data);
                        total += data.len();
                        saw_data = true;
                        continue;
                    }
                }
                segments.push(Segment {
                    addr,
                    data: data.to_vec(),
                });
                total += data.len();
                saw_data = true;
            }
            b'7' | b'8' | b'9' => {
                entry = Some(addr);
                saw_terminator = true;
            }
            // S0 头、S5/S6 计数：校验和已查，内容不参与装载
            _ => {}
        }
    }

    if !saw_data {
        return Err(Fault::new(
            FaultKind::ChecksumMismatch,
            format!("{file_label}: 没有任何数据记录（S1/S2/S3）"),
        ));
    }
    if !saw_terminator {
        return Err(Fault::new(
            FaultKind::ChecksumMismatch,
            format!("{file_label}: 缺少终止记录（S7/S8/S9），文件可能被截断"),
        ));
    }
    segments.sort_by_key(|s| s.addr);
    detect_overlap(file_label, &segments, "记录")?;

    Ok(Image {
        format: ImageFormat::Srec,
        segments,
        entry,
        total_bytes: total,
    })
}

// ── ELF ──────────────────────────────────────────────────────────────────────

/// 解析 ELF（32 位小端，ARM / RISC-V）。
///
/// Y1 只取「可装载的程序头 + e_entry」：目标是能装载并回显符号所依赖的地址，
/// 不是做完整的 ELF 工具。落在这条线之外的东西（重定位、动态链接）明确不做——
/// 裸机固件里也不存在。
fn parse_elf(file_label: &str, bytes: &[u8], opts: &LoadOptions) -> Result<Image> {
    if bytes.len() < 52 {
        return Err(Fault::new(
            FaultKind::UnsupportedFormat,
            format!("{file_label}: ELF 文件过短（{} 字节）", bytes.len()),
        ));
    }
    let ei_class = bytes[4];
    let ei_data = bytes[5];
    if ei_class != 1 {
        return Err(Fault::new(
            FaultKind::UnsupportedFormat,
            format!("{file_label}: 只支持 32 位 ELF（EI_CLASS={ei_class}）"),
        ));
    }
    if ei_data != 1 {
        return Err(Fault::new(
            FaultKind::UnsupportedFormat,
            format!("{file_label}: 只支持小端 ELF（EI_DATA={ei_data}）"),
        ));
    }
    let e_type = rd16(bytes, 16);
    let e_machine = rd16(bytes, 18);
    if e_machine != 40 && e_machine != 243 {
        return Err(Fault::new(
            FaultKind::UnsupportedFormat,
            format!("{file_label}: ELF 机器码应为 ARM(40) 或 RISC-V(243)，实际 {e_machine}"),
        ));
    }
    let e_entry = rd32(bytes, 24);
    let e_phoff = rd32(bytes, 28) as usize;
    let e_phentsize = rd16(bytes, 42) as usize;
    let e_phnum = rd16(bytes, 44) as usize;

    if e_phnum == 0 || e_phentsize < 32 {
        return Err(Fault::new(
            FaultKind::UnsupportedFormat,
            format!("{file_label}: ELF 没有程序头（可执行文件应至少有一个 PT_LOAD）"),
        ));
    }

    let mut segments = Vec::new();
    let mut total = 0usize;
    for i in 0..e_phnum {
        let off = e_phoff + i * e_phentsize;
        if off + 32 > bytes.len() {
            return Err(Fault::new(
                FaultKind::ChecksumMismatch,
                format!("{file_label}: 第 {i} 个程序头越出文件末尾"),
            ));
        }
        let p_type = rd32(bytes, off);
        if p_type != 1 {
            continue; // 只装载 PT_LOAD
        }
        let p_offset = rd32(bytes, off + 4) as usize;
        let p_vaddr = rd32(bytes, off + 8);
        let p_filesz = rd32(bytes, off + 16) as usize;
        let p_memsz = rd32(bytes, off + 20) as usize;
        if p_offset + p_filesz > bytes.len() {
            return Err(Fault::new(
                FaultKind::ChecksumMismatch,
                format!("{file_label}: 第 {i} 个 PT_LOAD 的文件范围越出末尾"),
            ));
        }
        let mut data = bytes[p_offset..p_offset + p_filesz].to_vec();
        // .bss：memsz > filesz 的尾部补零
        if p_memsz > p_filesz {
            data.resize(p_memsz, 0);
        }
        total += data.len();
        segments.push(Segment {
            addr: p_vaddr,
            data,
        });
    }
    if segments.is_empty() {
        return Err(Fault::new(
            FaultKind::UnsupportedFormat,
            format!("{file_label}: ELF 里没有 PT_LOAD 段"),
        ));
    }
    segments.sort_by_key(|s| s.addr);
    detect_overlap(file_label, &segments, "程序头")?;

    let _ = e_type; // ET_EXEC 与 ET_DYN 在裸机场景都不影响装载；不做判断也不假装支持

    Ok(Image {
        format: ImageFormat::Elf,
        segments,
        entry: if e_entry != 0 {
            Some(e_entry)
        } else {
            opts.entry
        },
        total_bytes: total,
    })
}

fn rd16(b: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([b[off], b[off + 1]])
}

fn rd32(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory;

    /// 用一个**真实入库的夹具**回归 `E-Y1006`：E2E 用例 `tests/e2e/t1-boot/` 的占位镜像
    /// 向量表全 0。直接复用它而不是另造一份，理由是「同一份夹具被两处引用」比「两份长得一样
    /// 但会各自漂移的夹具」更安全——后者迟早会只剩一份还在被检查。
    fn zero_vector_fixture() -> Vec<u8> {
        let p = format!(
            "{}/../../tests/e2e/t1-boot-vector-invalid/image/firmware.hex",
            env!("CARGO_MANIFEST_DIR")
        );
        std::fs::read(&p).unwrap_or_else(|e| panic!("读取 E2E 夹具 {p} 失败：{e}"))
    }

    fn opts() -> LoadOptions {
        LoadOptions::default()
    }

    /// 按 Intel HEX 规则生成记录。
    ///
    /// 口径容易搞错，这里写清楚：校验和 = **二补数** = `(-sum) & 0xFF`，
    /// 使得 `sum(长度, 地址, 类型, 数据, 校验和) & 0xFF == 0`；校验和本身**不计入** sum。
    /// （SREC 的规则不同，是**一补数**，见下。）
    ///
    /// 为什么夹具用生成而不是手算：设计期手算过一个 9 条记录的 hex，其中 6 条校验和是错的，
    /// 而当时所有门禁都是绿的。
    fn hex_rec(rtype: u8, offset: u16, data: &[u8]) -> String {
        let mut bytes = vec![data.len() as u8];
        bytes.extend_from_slice(&offset.to_be_bytes());
        bytes.push(rtype);
        bytes.extend_from_slice(data);
        let sum: u32 = bytes.iter().map(|b| *b as u32).sum();
        let checksum = (0u32.wrapping_sub(sum) & 0xFF) as u8;
        format!(
            ":{}{:02X}",
            bytes.iter().map(|b| format!("{b:02X}")).collect::<String>(),
            checksum
        )
    }

    fn hex_ela(upper: u16) -> String {
        hex_rec(0x04, 0, &upper.to_be_bytes())
    }

    fn hex_data(offset: u16, data: &[u8]) -> String {
        hex_rec(0x00, offset, data)
    }

    fn hex_eof() -> String {
        hex_rec(0x01, 0, &[])
    }

    fn hex_file(upper: u16, records: &[(u16, Vec<u8>)]) -> Vec<u8> {
        let mut s = String::new();
        s.push_str(&hex_ela(upper));
        s.push('\n');
        for (off, data) in records {
            s.push_str(&hex_data(*off, data));
            s.push('\n');
        }
        s.push_str(&hex_eof());
        s.push('\n');
        s.into_bytes()
    }

    /// 按 S-record 规则生成记录：计数 = 地址字节 + 数据字节 + 1；
    /// 校验和 = **一补数** = `(!sum) & 0xFF`，使得 `sum(计数..数据, 校验和) & 0xFF == 0xFF`。
    fn srec_rec(kind: u8, addr: u32, addr_len: usize, data: &[u8]) -> String {
        let count = (addr_len + data.len() + 1) as u8;
        let mut bytes = vec![count];
        for i in (0..addr_len).rev() {
            bytes.push(((addr >> (8 * i)) & 0xFF) as u8);
        }
        bytes.extend_from_slice(data);
        let sum: u32 = bytes.iter().map(|b| *b as u32).sum();
        format!(
            "S{kind}{}{:02X}",
            bytes.iter().map(|b| format!("{b:02X}")).collect::<String>(),
            (!sum) & 0xFF
        )
    }

    #[test]
    fn detects_formats_by_content() {
        assert_eq!(
            ImageFormat::detect(b":00000001FF"),
            Some(ImageFormat::IntelHex)
        );
        assert_eq!(ImageFormat::detect(b"S0060000"), Some(ImageFormat::Srec));
        assert_eq!(ImageFormat::detect(b"\x7fELF....."), Some(ImageFormat::Elf));
        assert_eq!(ImageFormat::detect(b"\x00\x01\x02"), None);
    }

    /// 地址连续的记录应合并成一段（否则段数会随记录数膨胀）。
    #[test]
    fn merges_contiguous_hex_records() {
        let bytes = hex_file(0x0800, &[(0, vec![1, 2, 3, 4]), (4, vec![5, 6, 7, 8])]);
        let img = parse_intel_hex("t.hex", &bytes).unwrap();
        assert_eq!(img.segments.len(), 1, "地址连续的记录应合并为一段");
        assert_eq!(img.segments[0].addr, 0x0800_0000);
        assert_eq!(img.segments[0].data, vec![1, 2, 3, 4, 5, 6, 7, 8]);
        assert_eq!(img.total_bytes, 8);
    }

    /// 地址不连续则分成两段。
    #[test]
    fn keeps_disjoint_hex_records_as_separate_segments() {
        let bytes = hex_file(0x0800, &[(0, vec![1, 2]), (0x10, vec![3, 4])]);
        let img = parse_intel_hex("t.hex", &bytes).unwrap();
        assert_eq!(img.segments.len(), 2);
        assert_eq!(img.segments[1].addr, 0x0800_0010);
    }

    /// 校验和错误必须指出**第几行**，并给出字节和。
    #[test]
    fn hex_checksum_error_names_the_line() {
        let good = hex_ela(0x0800);
        let broken = format!("{}00", &good[..good.len() - 2]);
        let text = format!("{broken}\n{}\n", hex_eof());
        let e = parse_intel_hex("t.hex", text.as_bytes()).unwrap_err();
        assert_eq!(e.kind, FaultKind::ChecksumMismatch);
        assert!(e.message.contains("第 1 行"), "报文：{}", e.message);
        assert!(e.fields.iter().any(|(k, _)| k.contains("字节和")));
    }

    #[test]
    fn hex_missing_eof_is_reported() {
        let text = format!("{}\n", hex_data(0, &[1, 2]));
        let e = parse_intel_hex("t.hex", text.as_bytes()).unwrap_err();
        assert!(e.message.contains("结束记录"), "报文：{}", e.message);
    }

    #[test]
    fn hex_odd_hex_digits_is_reported() {
        let e = parse_intel_hex("t.hex", b":020000040800F\n").unwrap_err();
        assert!(e.message.contains("奇数"));
    }

    #[test]
    fn hex_not_starting_with_colon_is_reported() {
        let e = parse_intel_hex("t.hex", b"020000040800F2\n").unwrap_err();
        assert!(e.message.contains("应以 `:` 开头"));
    }

    #[test]
    fn hex_unknown_record_type_is_reported() {
        let bogus = hex_rec(0x09, 0, &[0x08, 0x00]);
        let text = format!("{bogus}\n");
        let e = parse_intel_hex("t.hex", text.as_bytes()).unwrap_err();
        assert!(e.message.contains("未知记录类型"), "报文：{}", e.message);
    }

    #[test]
    fn hex_length_field_mismatch_is_reported() {
        // 声明 4 字节数据，实际给 2 字节 → 长度字段与实际不符
        let text = ":04000000AABB99\n".to_string();
        let e = parse_intel_hex("t.hex", text.as_bytes()).unwrap_err();
        assert!(
            e.message.contains("长度字段") || e.message.contains("校验和"),
            "报文：{}",
            e.message
        );
    }

    /// 记录重叠说明产物有问题（重复链接/拼接错误），不能静默取其一。
    #[test]
    fn hex_overlapping_records_are_rejected() {
        let bytes = hex_file(
            0x0800,
            &[
                (0x0000, vec![0xAA, 0xBB, 0xCC, 0xDD]),
                (0x0002, vec![0x11, 0x22, 0x33, 0x44]),
            ],
        );
        let e = parse_intel_hex("t.hex", &bytes).unwrap_err();
        assert_eq!(e.kind, FaultKind::AddressConflict);
        assert!(e.message.contains("重叠"), "报文：{}", e.message);
    }

    #[test]
    fn hex_start_linear_address_sets_entry() {
        let mut text = String::new();
        text.push_str(&hex_ela(0x0800));
        text.push('\n');
        text.push_str(&hex_data(0, &[1, 2, 3, 4]));
        text.push('\n');
        text.push_str(&hex_rec(0x05, 0, &0x0800_0D80u32.to_be_bytes()));
        text.push('\n');
        text.push_str(&hex_eof());
        text.push('\n');
        let img = parse_intel_hex("t.hex", text.as_bytes()).unwrap();
        assert_eq!(img.entry, Some(0x0800_0D80));
    }

    #[test]
    fn parses_valid_srec_and_merges() {
        let text = format!(
            "{}\n{}\n{}\n",
            srec_rec(1, 0x0800_0000, 2, &[0x00, 0x11, 0x22, 0x33]),
            srec_rec(1, 0x0800_0004, 2, &[0x44, 0x55, 0x66, 0x77]),
            srec_rec(9, 0x0000_0001, 2, &[]),
        );
        let img = parse_srec("t.srec", text.as_bytes()).unwrap();
        assert_eq!(img.segments.len(), 1);
        assert_eq!(
            img.segments[0].data,
            vec![0x00, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77]
        );
        assert_eq!(img.entry, Some(0x0000_0001));
    }

    #[test]
    fn srec_checksum_error_names_the_line() {
        let good = srec_rec(1, 0x0800_0000, 2, &[0x00, 0x11]);
        let broken = format!("{}00", &good[..good.len() - 2]);
        let e = parse_srec("t.srec", format!("{broken}\n").as_bytes()).unwrap_err();
        assert_eq!(e.kind, FaultKind::ChecksumMismatch);
        assert!(e.message.contains("第 1 行"), "报文：{}", e.message);
        assert!(e.fields.iter().any(|(k, _)| k.contains("校验字节")));
    }

    #[test]
    fn srec_missing_terminator_is_reported() {
        let text = format!("{}\n", srec_rec(1, 0x0800_0000, 2, &[0x00, 0x11]));
        let e = parse_srec("t.srec", text.as_bytes()).unwrap_err();
        assert!(e.message.contains("终止记录"), "报文：{}", e.message);
    }

    #[test]
    fn srec_count_mismatch_is_reported() {
        let e = parse_srec("t.srec", b"S108080000001122334400\n").unwrap_err();
        assert!(
            e.message.contains("校验和错误") || e.message.contains("字节计数"),
            "报文：{}",
            e.message
        );
    }

    #[test]
    fn raw_bin_requires_load_address() {
        // 显式声明裸 BIN 却没给地址 → 报缺地址（E-Y1002 的说明里点名要 image.load_address）
        let explicit = LoadOptions {
            format: Some(ImageFormat::RawBin),
            load_address: None,
            entry: None,
        };
        let e = load_bytes("t.bin", &[1, 2, 3], &explicit).unwrap_err();
        assert!(e.message.contains("load_address"), "报文：{}", e.message);

        // 什么都不给且内容无法判定 → 报格式无法识别，并附前 16 字节
        let e = load_bytes("t.bin", &[1, 2, 3], &opts()).unwrap_err();
        assert_eq!(e.kind, FaultKind::UnsupportedFormat);
        assert!(e.fields.iter().any(|(k, _)| k == "前 16 字节"));

        let o = LoadOptions {
            format: Some(ImageFormat::RawBin),
            load_address: Some(0x0800_0000),
            entry: None,
        };
        let img = load_bytes("t.bin", &[1, 2, 3], &o).unwrap();
        assert_eq!(img.segments[0].addr, 0x0800_0000);
    }

    #[test]
    fn explicit_format_must_match_content() {
        let o = LoadOptions {
            format: Some(ImageFormat::Srec),
            load_address: None,
            entry: None,
        };
        let e = load_bytes("t.hex", b":00000001FF", &o).unwrap_err();
        assert!(e.message.contains("不一致"), "报文：{}", e.message);
        assert!(e.fields.iter().any(|(k, _)| k == "前 16 字节"));
    }

    /// 装载 + 向量表校验的正例：用仓库里的 E2E 夹具之外的合成镜像。
    #[test]
    fn loads_image_and_reads_vector_table() {
        let mut mem = memory::Memory::new(memory::stm32f103c8t6());
        // SP = 0x20005000（RAM 末尾），Reset = 0x08000101（Thumb）
        let payload: Vec<u8> = vec![
            0x00, 0x50, 0x00, 0x20, // SP
            0x01, 0x01, 0x00, 0x08, // Reset
            0x00, 0xBF, 0x00, 0xBF, // nop; nop
        ];
        let img = Image {
            format: ImageFormat::RawBin,
            segments: vec![Segment {
                addr: 0x0800_0000,
                data: payload,
            }],
            entry: None,
            total_bytes: 12,
        };
        let loaded = load_into_memory("t.bin", img, &mut mem, &opts()).unwrap();
        assert_eq!(loaded.initial_sp, 0x2000_5000);
        assert_eq!(loaded.reset_vector, 0x0800_0101);
        assert_eq!(loaded.entry, 0x0800_0101);
    }

    /// E2E 夹具（全 0 向量表）必须报 `E-Y1006`，并给出合法区间。
    #[test]
    fn zero_vector_table_reports_e1006_with_range() {
        let bytes = zero_vector_fixture();
        let img = load_bytes("vectors_zero.hex", &bytes, &opts()).unwrap();
        let mut mem = memory::Memory::new(memory::stm32f103c8t6());
        let e = load_into_memory("vectors_zero.hex", img, &mut mem, &opts()).unwrap_err();
        assert_eq!(e.kind, FaultKind::InvalidVectorTable);
        assert_eq!(e.kind.code(), "E-Y1006");
        let d = e.to_diagnostic();
        assert!(
            d.fields.iter().any(|(k, _)| k == "合法区间"),
            "应给出合法区间"
        );
    }

    #[test]
    fn image_exceeding_flash_reports_e1005() {
        let (flash_start, flash_len) = {
            let regions = memory::stm32f103c8t6();
            let flash = regions.iter().find(|r| r.name == "flash").unwrap();
            (flash.start, flash.len)
        };
        let mut mem = memory::Memory::new(memory::stm32f103c8t6());
        mem.load_bytes(flash_start, &vec![0u8; flash_len as usize])
            .expect("正好装满不应报错");
        let e = mem.load_bytes(flash_start + flash_len, &[1]).unwrap_err();
        assert_eq!(e.kind, FaultKind::OutOfRange);
        assert_eq!(e.kind.code(), "E-Y1005");
    }

    #[test]
    fn entry_outside_executable_region_reports_e1007() {
        let mut mem = memory::Memory::new(memory::stm32f103c8t6());
        // SP 合法，Reset 指向 RAM 之外的系统区（不可执行）
        let img = Image {
            format: ImageFormat::RawBin,
            segments: vec![Segment {
                addr: 0x0800_0000,
                data: vec![0x00, 0x50, 0x00, 0x20, 0x01, 0x00, 0x00, 0xE0],
            }],
            entry: None,
            total_bytes: 8,
        };
        let e = load_into_memory("t.bin", img, &mut mem, &opts()).unwrap_err();
        assert_eq!(e.kind, FaultKind::InvalidEntry);
        assert_eq!(e.kind.code(), "E-Y1007");
    }

    /// `E-Y1003`：清单给的加载地址与产物自带地址不符时必须报错（不能挑一个继续）。
    #[test]
    fn load_address_conflict_reports_e1003() {
        let bytes = hex_file(0x0800, &[(0, vec![1, 2, 3, 4])]);
        let o = LoadOptions {
            format: None,
            load_address: Some(0x0000_0000), // 产物自带 0x08000000
            entry: None,
        };
        let e = load_bytes("t.hex", &bytes, &o).unwrap_err();
        assert_eq!(e.kind, FaultKind::AddressConflict);
        assert_eq!(e.kind.code(), "E-Y1003");
        assert!(e.fields.iter().any(|(k, _)| k == "image.load_address"));
        assert!(e.fields.iter().any(|(k, _)| k.contains("自带")));
    }

    /// 一致时不报错（否则正常用法会被拦住）。
    #[test]
    fn matching_load_address_is_accepted() {
        let bytes = hex_file(0x0800, &[(0, vec![1, 2, 3, 4])]);
        let o = LoadOptions {
            format: None,
            load_address: Some(0x0800_0000),
            entry: None,
        };
        assert!(load_bytes("t.hex", &bytes, &o).is_ok());
    }

    /// 显式格式与内容不符属于**格式**问题（E-Y1002），不是地址问题。
    #[test]
    fn explicit_format_mismatch_is_e1002_not_e1003() {
        let o = LoadOptions {
            format: Some(ImageFormat::Srec),
            load_address: None,
            entry: None,
        };
        let e = load_bytes("t.hex", b":00000001FF", &o).unwrap_err();
        assert_eq!(e.kind, FaultKind::UnsupportedFormat);
        assert_eq!(e.kind.code(), "E-Y1002");
    }

    #[test]
    fn reset_without_thumb_bit_reports_e1006() {
        let mut mem = memory::Memory::new(memory::stm32f103c8t6());
        let img = Image {
            format: ImageFormat::RawBin,
            segments: vec![Segment {
                addr: 0x0800_0000,
                // Reset = 0x08000100，最低位为 0
                data: vec![0x00, 0x50, 0x00, 0x20, 0x00, 0x01, 0x00, 0x08],
            }],
            entry: None,
            total_bytes: 8,
        };
        let e = load_into_memory("t.bin", img, &mut mem, &opts()).unwrap_err();
        assert_eq!(e.kind, FaultKind::InvalidVectorTable);
        assert!(e.fields.iter().any(|(k, _)| k == "要求"));
    }

    fn make_elf32_le(e_machine: u16, e_entry: u32, p_vaddr: u32, payload: &[u8]) -> Vec<u8> {
        let mut elf = vec![0u8; 52 + 32 + payload.len()];
        elf[0..4].copy_from_slice(b"\x7fELF");
        elf[4] = 1; // ELFCLASS32
        elf[5] = 1; // ELFDATA2LSB
        elf[6] = 1; // EV_CURRENT
        elf[16..18].copy_from_slice(&2u16.to_le_bytes()); // ET_EXEC
        elf[18..20].copy_from_slice(&e_machine.to_le_bytes());
        elf[20..24].copy_from_slice(&1u32.to_le_bytes()); // e_version
        elf[24..28].copy_from_slice(&e_entry.to_le_bytes());
        elf[28..32].copy_from_slice(&52u32.to_le_bytes()); // e_phoff
        elf[40..42].copy_from_slice(&52u16.to_le_bytes()); // e_ehsize
        elf[42..44].copy_from_slice(&32u16.to_le_bytes()); // e_phentsize
        elf[44..46].copy_from_slice(&1u16.to_le_bytes()); // e_phnum
        // Program header (PT_LOAD = 1)
        let ph = 52;
        elf[ph..ph + 4].copy_from_slice(&1u32.to_le_bytes()); // p_type
        elf[ph + 4..ph + 8].copy_from_slice(&84u32.to_le_bytes()); // p_offset
        elf[ph + 8..ph + 12].copy_from_slice(&p_vaddr.to_le_bytes()); // p_vaddr
        elf[ph + 12..ph + 16].copy_from_slice(&p_vaddr.to_le_bytes()); // p_paddr
        elf[ph + 16..ph + 20].copy_from_slice(&(payload.len() as u32).to_le_bytes()); // p_filesz
        elf[ph + 20..ph + 24].copy_from_slice(&(payload.len() as u32).to_le_bytes()); // p_memsz
        elf[ph + 24..ph + 28].copy_from_slice(&5u32.to_le_bytes()); // PF_R | PF_X
        elf[84..84 + payload.len()].copy_from_slice(payload);
        elf
    }

    #[test]
    fn parse_elf_accepts_riscv_and_rejects_unknown_machine() {
        let rv_elf = make_elf32_le(243, 0x4200_0000, 0x4200_0000, &[0x13, 0x00, 0x00, 0x00]);
        let img = load_bytes("fw.elf", &rv_elf, &opts()).expect("EM_RISCV(243) 应能装载");
        assert_eq!(img.format, ImageFormat::Elf);
        assert_eq!(img.entry, Some(0x4200_0000));
        assert_eq!(img.segments[0].addr, 0x4200_0000);

        let bad_elf = make_elf32_le(3, 0x4200_0000, 0x4200_0000, &[0x90]); // EM_386 = 3
        let e = load_bytes("x86.elf", &bad_elf, &opts()).unwrap_err();
        assert_eq!(e.kind, FaultKind::UnsupportedFormat);
        assert_eq!(e.kind.code(), "E-Y1002");
    }
}
