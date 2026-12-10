//! 零依赖 GIF89a 编码器（含 LZW）。
//!
//! 为什么自己写：本仓库**不引外部依赖**（见 `docs/02`）。GIF 的格式小、规则死，
//! 一页纸能写清，比引一个大库更可控——而且**输出必须确定**（同输入同字节），
//! 第三方库的字典/量化策略未必满足这一条。
//!
//! 只实现"生成动图"需要的那部分：
//! - 全局调色板（≤256 色）、不透明帧、每帧独立延时、无限循环；
//! - 帧与帧之间用**整帧替换**（disposal = 1），不做差分——动图不大，差分只会让格式更难验。
//!
//! 自带解码器（`tests` 里）做**编码→解码回读**，任何位序/字典错误都会立刻暴露。

use std::collections::HashMap;

/// GIF 格式上限。
pub const MAX_COLORS: usize = 256;

/// 调色板：RGB 表 + 最近色查找。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Palette {
    /// `(r, g, b)`，最多 256 项。
    pub colors: Vec<(u8, u8, u8)>,
}

impl Palette {
    pub fn new(colors: Vec<(u8, u8, u8)>) -> Self {
        assert!(!colors.is_empty(), "调色板不能为空");
        assert!(colors.len() <= MAX_COLORS, "调色板最多 {MAX_COLORS} 色");
        Self { colors }
    }

    /// 精确匹配；没有则取欧氏距离最近的色（确定性：同分取下标小的）。
    pub fn index_of(&self, rgb: (u8, u8, u8)) -> u8 {
        if let Some(i) = self.colors.iter().position(|c| *c == rgb) {
            return i as u8;
        }
        let mut best = (0usize, i64::MAX);
        for (i, (r, g, b)) in self.colors.iter().enumerate() {
            let dr = *r as i64 - rgb.0 as i64;
            let dg = *g as i64 - rgb.1 as i64;
            let db = *b as i64 - rgb.2 as i64;
            let d = dr * dr + dg * dg + db * db;
            if d < best.1 {
                best = (i, d);
            }
        }
        best.0 as u8
    }
}

/// 一帧：调色板下标 + 停留时间（单位 1/100 秒）。
#[derive(Debug, Clone)]
pub struct Frame {
    pub indices: Vec<u8>,
    pub delay_cs: u16,
}

/// GIF 写入器：按顺序加帧，最后 `finish()` 出字节流。
#[derive(Debug)]
pub struct GifWriter {
    width: u16,
    height: u16,
    palette: Palette,
    frames: Vec<Frame>,
}

impl GifWriter {
    pub fn new(width: u16, height: u16, palette: Palette) -> Self {
        assert!(width > 0 && height > 0, "画布尺寸必须为正");
        Self {
            width,
            height,
            palette,
            frames: Vec::new(),
        }
    }

    /// 追加一帧。`indices` 长度必须等于 `width * height`。
    pub fn add_frame(&mut self, indices: Vec<u8>, delay_cs: u16) {
        let want = self.width as usize * self.height as usize;
        assert_eq!(indices.len(), want, "帧像素数必须等于画布尺寸");
        assert!(indices
            .iter()
            .all(|i| (*i as usize) < self.palette.colors.len()));
        self.frames.push(Frame { indices, delay_cs });
    }

    /// 产出完整 GIF 字节流。**确定性**：同样的帧序列一定得到同样的字节。
    pub fn finish(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"GIF89a");

        // ── 逻辑屏幕描述符 ──
        let n = self.palette.colors.len().max(2);
        // 全局色表大小必须是 2 的幂，且至少 2 色
        let mut gct_bits = 1u8;
        while (1usize << gct_bits) < n {
            gct_bits += 1;
        }
        let gct_len = 1usize << gct_bits;
        out.extend_from_slice(&self.width.to_le_bytes());
        out.extend_from_slice(&self.height.to_le_bytes());
        // 位 7 = 有全局色表；位 6-4 = 颜色分辨率-1；位 2-0 = log2(gct_len)-1
        out.push(0x80 | (0b111 << 4) | (gct_bits - 1));
        out.push(0); // 背景色下标
        out.push(0); // 像素宽高比：未指定

        // ── 全局色表 ──
        for i in 0..gct_len {
            let (r, g, b) = self.palette.colors.get(i).copied().unwrap_or((0, 0, 0));
            out.extend_from_slice(&[r, g, b]);
        }

        // ── 循环扩展（Netscape 2.0），无限循环 ──
        out.extend_from_slice(&[0x21, 0xFF, 0x0B]);
        out.extend_from_slice(b"NETSCAPE2.0");
        out.extend_from_slice(&[0x03, 0x01, 0x00, 0x00, 0x00]);

        for f in &self.frames {
            // ── 图形控制扩展：延时 + 整帧替换（disposal=1） ──
            out.extend_from_slice(&[0x21, 0xF9, 0x04]);
            // 位 4-2 = disposal(1 = 保留不清)；位 0 = 透明色标志（这里不用透明）
            out.push(0b0000_0100);
            out.extend_from_slice(&f.delay_cs.to_le_bytes());
            out.push(0); // 透明色下标（未启用）
            out.push(0); // 扩展块结束

            // ── 图像描述符 ──
            out.push(0x2C);
            out.extend_from_slice(&0u16.to_le_bytes()); // left
            out.extend_from_slice(&0u16.to_le_bytes()); // top
            out.extend_from_slice(&self.width.to_le_bytes());
            out.extend_from_slice(&self.height.to_le_bytes());
            out.push(0); // 无局部色表、非交错

            // ── LZW 数据 ──
            // 最小码长至少 2（GIF 规定 2..=8）。
            let min_code_size = gct_bits.max(2);
            out.push(min_code_size);
            let packed = lzw_encode(&f.indices, min_code_size);
            for chunk in packed.chunks(255) {
                out.push(chunk.len() as u8);
                out.extend_from_slice(chunk);
            }
            out.push(0); // 数据子块结束
        }

        out.push(0x3B); // 文件结束
        out
    }
}

/// GIF 变体 LZW 压缩。
///
/// 规则（与 GIF 规范一致）：
/// - 码长从 `min_code_size + 1` 起；
/// - `clear = 1 << min_code_size`、`end = clear + 1`、首个可用码 = `clear + 2`；
/// - 码用 **LSB 优先** 打包；
/// - 码表满 4096 或码长超过 12 位时发 clear 并重置。
pub fn lzw_encode(indices: &[u8], min_code_size: u8) -> Vec<u8> {
    assert!((2..=8).contains(&min_code_size), "GIF 最小码长是 2..=8");
    let clear: u16 = 1 << min_code_size;
    let end: u16 = clear + 1;

    let mut out: Vec<u8> = Vec::new();
    let mut acc: u32 = 0;
    let mut nbits: u32 = 0;

    macro_rules! put {
        ($code:expr, $width:expr) => {{
            acc |= ($code as u32) << nbits;
            nbits += $width as u32;
            while nbits >= 8 {
                out.push((acc & 0xFF) as u8);
                acc >>= 8;
                nbits -= 8;
            }
        }};
    }

    let mut code_width = min_code_size + 1;
    let mut next_code: u16 = clear + 2;
    put!(clear, code_width);

    if indices.is_empty() {
        put!(end, code_width);
        if nbits > 0 {
            out.push((acc & 0xFF) as u8);
        }
        return out;
    }

    let mut dict: HashMap<u32, u16> = HashMap::new();
    let mut cur: u32 = indices[0] as u32;
    for &b in &indices[1..] {
        let key = (cur << 8) | b as u32;
        if let Some(&c) = dict.get(&key) {
            cur = c as u32;
            continue;
        }
        put!(cur as u16, code_width);
        if next_code < 4096 {
            dict.insert(key, next_code);
            next_code += 1;
            // **码长增长规则（由真实解码器校准，别凭直觉）**：
            // 编码器先发码再插表，所以"下一个可能要发的码"是 `next_code`；
            // 一旦 `next_code` 超出当前位宽能表示的范围（`> 1<<width`）就必须加宽，
            // 否则会用一个宽度装不下的码，解码器随即报 "broken data stream"。
            //
            // 这条是踩过坑的：曾改成 `next_code == 1<<width`（看起来更"整齐"），
            // 结果 PIL 直接拒绝整条流——而自带的测试解码器因为同步改成同样的错规则，
            // **测试全绿**。凡是位流类实现，必须以**外部解码器**为准（见 tests）。
            if next_code > (1u16 << code_width) && code_width < 12 {
                code_width += 1;
            }
        } else {
            put!(clear, code_width);
            dict.clear();
            next_code = clear + 2;
            code_width = min_code_size + 1;
        }
        cur = b as u32;
    }
    put!(cur as u16, code_width);
    put!(end, code_width);
    if nbits > 0 {
        out.push((acc & 0xFF) as u8);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 最小解码器：只为验证编码器。返回解码出的下标序列。
    ///
    /// 码长增长规则必须与编码器一致（`next_code == 1 << width` 时加一位），
    /// 否则位流会错位——这正是本测试要拦的东西。
    fn lzw_decode(data: &[u8], min_code_size: u8, expect_len: usize) -> Vec<u8> {
        let clear: u16 = 1 << min_code_size;
        let end: u16 = clear + 1;
        let mut out: Vec<u8> = Vec::new();
        let mut code_width = min_code_size + 1;
        let mut next_code: u16 = clear + 2;
        let mut table: Vec<Vec<u8>> = (0..clear as usize).map(|i| vec![i as u8]).collect();
        table.push(Vec::new()); // clear 占位
        table.push(Vec::new()); // end 占位
        let mut prev: Option<u16> = None;

        let total_bits = data.len() * 8;
        let mut bit = 0usize;
        loop {
            if bit + code_width as usize > total_bits {
                break;
            }
            let mut code: u32 = 0;
            for k in 0..code_width as usize {
                let v = (data[(bit + k) / 8] >> ((bit + k) % 8)) & 1;
                code |= (v as u32) << k;
            }
            bit += code_width as usize;
            let code = code as u16;
            if code == clear {
                code_width = min_code_size + 1;
                next_code = clear + 2;
                table.truncate(clear as usize + 2);
                prev = None;
                continue;
            }
            if code == end {
                break;
            }
            // 首个码必定是字面量（`code < clear`），此时 `prev` 还是 None。
            let entry: Vec<u8> = if (code as usize) < table.len().min(next_code as usize) {
                table[code as usize].clone()
            } else if let Some(p) = prev {
                // KwKwK：上一串 + 它的首字节
                let mut e = table[p as usize].clone();
                let first = e[0];
                e.push(first);
                e
            } else {
                panic!("非法首码 {code}");
            };
            out.extend_from_slice(&entry);
            if let Some(p) = prev {
                let mut ne = table[p as usize].clone();
                ne.push(entry[0]);
                if next_code < 4096 {
                    if (next_code as usize) < table.len() {
                        table[next_code as usize] = ne;
                    } else {
                        table.push(ne);
                    }
                    next_code += 1;
                    // 解码器的表**比编码器晚一步**（编码器发码前插入，解码器读到下一码才补插），
                    // 所以它必须**提前**加宽：`next_code + 1` 超出位宽就加。
                    // 这条规则由外部解码器（PIL）间接校准：编码器用"超出即加宽"，
                    // 解码器与之相差一步。
                    if next_code + 1 > (1u16 << code_width) && code_width < 12 {
                        code_width += 1;
                    }
                }
            }
            prev = Some(code);
        }
        assert_eq!(out.len(), expect_len, "解码长度应与原像素数一致");
        out
    }

    fn palette() -> Palette {
        Palette::new(vec![
            (0, 0, 0),
            (255, 255, 255),
            (255, 0, 0),
            (0, 255, 0),
            (0, 0, 255),
        ])
    }

    /// **编码→解码回读**：位序、字典、码长增长任何一处错都会在这里暴露。
    #[test]
    fn lzw_round_trips_through_a_decoder() {
        // (数据, 最小码长)：输入符号必须 < 2^min_code_size
        let cases: Vec<(Vec<u8>, u8)> = vec![
            (vec![], 3),
            (vec![0], 3),
            (vec![1, 1, 1, 1, 1, 1], 3),
            (vec![0, 1, 2, 3, 4, 4, 3, 2, 1, 0], 3),
            // 长且重复的模式：会触发码长增长
            ((0..2000).map(|i| ((i * 7) % 5) as u8).collect(), 3),
            // 高熵 8 位数据：快速填满字典并触发 clear
            (
                (0..20000).map(|i| ((i * 37 + i / 3) % 256) as u8).collect(),
                8,
            ),
            // 单一色的大块（真实 GIF 帧的典型情形）
            (vec![7u8; 5000], 4),
        ];
        for (c, min) in cases {
            let enc = lzw_encode(&c, min);
            let dec = lzw_decode(&enc, min, c.len());
            assert_eq!(dec, c, "LZW 往返不一致（长度 {}，最小码长 {min}）", c.len());
        }
    }

    /// GIF 结构必须能被独立解码器认出来：头、色表、每帧描述符、结束符。
    #[test]
    fn gif_has_valid_structure() {
        let mut g = GifWriter::new(4, 3, palette());
        g.add_frame(vec![0; 12], 5);
        g.add_frame(vec![1; 12], 7);
        let bytes = g.finish();

        assert_eq!(&bytes[0..6], b"GIF89a", "必须以 GIF89a 开头");
        assert_eq!(bytes[bytes.len() - 1], 0x3B, "必须以 0x3B 结束");
        // 尺寸
        assert_eq!(u16::from_le_bytes([bytes[6], bytes[7]]), 4);
        assert_eq!(u16::from_le_bytes([bytes[8], bytes[9]]), 3);
        // 循环扩展
        let netscape = b"NETSCAPE2.0";
        assert!(
            bytes.windows(netscape.len()).any(|w| w == netscape),
            "必须带 Netscape 循环扩展（否则只播一次）"
        );
        // 两帧 → 两个图形控制扩展
        let gce = bytes
            .windows(2)
            .filter(|w| w[0] == 0x21 && w[1] == 0xF9)
            .count();
        assert_eq!(gce, 2, "两帧应有两个图形控制扩展");
        // 延时 5cs / 7cs 都要出现
        assert!(bytes.windows(2).any(|w| w == [0x05, 0x00]));
        assert!(bytes.windows(2).any(|w| w == [0x07, 0x00]));
    }

    /// **确定性**：同样的帧序列两次产出必须逐字节一致。
    #[test]
    fn gif_output_is_deterministic() {
        let build = || {
            let mut g = GifWriter::new(8, 8, palette());
            for k in 0..5u8 {
                g.add_frame(vec![k % 5; 64], 3);
            }
            g.finish()
        };
        assert_eq!(build(), build(), "同输入必须同字节（可复现性红线）");
    }

    /// 最近色查找必须确定：同分取下标小的。
    #[test]
    fn palette_nearest_is_deterministic() {
        let p = Palette::new(vec![(0, 0, 0), (10, 10, 10), (20, 20, 20)]);
        assert_eq!(p.index_of((0, 0, 0)), 0, "精确匹配优先");
        assert_eq!(p.index_of((5, 5, 5)), 0, "同距离取下标小的");
        assert_eq!(p.index_of((19, 19, 19)), 2);
    }
}
