//! 最小 PDF 写出器（P2 导出/打印）：把画布共用的 `Prim` 指令序列化为单页 PDF 1.4。
//!
//! 设计要点：
//! * 零依赖：只写 5 个对象（Catalog / Pages / Page / 内容流 / Helvetica 字体）+ 交叉引用表 xref，
//!   每条 xref 记录固定 20 字节，`startxref` 指向 `xref` 关键字的字节偏移，阅读器据此定位全部对象；
//! * 坐标：PDF 原点在左下角、y 向上；Prim 是世界坐标、y 向下 → 统一用 `ty(y) = vh - (y - vy)` 翻转；
//!   页面尺寸 = 视口宽高（1 世界单位 = 1 pt），打印时由阅读器缩放到纸张；
//! * 透明度：PDF 1.4 的透明需要 ExtGState，这里改为**预先与背景色混合**（导出是静态图，效果等价）；
//! * 文字：使用标准 14 字体 Helvetica（WinAnsi 编码，无需嵌入字体）。ASCII 直接写（转义 `( ) \`），
//!   Latin-1 区（如 `°` `µ`）用八进制转义，`Ω` 写成 `Ohm`；其它字符（中文等）暂以 `?` 占位——
//!   要完整支持 CJK 需嵌入 CID 字体子集，留作后续。

use gpui_kit::{rgb, Rgba};

use crate::model::{Library, Scene};
use crate::render::prim::Prim;
use crate::theme as t;

/// 把 Prim 序列化为单页 PDF 字节。
///
/// * `viewport`：(x, y, w, h) 世界坐标视口；页面 MediaBox = `[0 0 w h]`。
/// * 背景色取主题 `BG2`，与 SVG 导出一致（浅色主题下导出即为浅底，便于打印）。
pub fn prims_to_pdf(prims: &[Prim], viewport: (f32, f32, f32, f32)) -> Vec<u8> {
    let (_, _, vw, vh) = viewport;
    let bg = rgb(t::BG2());
    let content = content_stream(prims, viewport, &bg);

    // 内容流对象：字典里的 /Length 必须等于 stream 与 endstream 之间的字节数
    let mut stream_obj = format!("<< /Length {} >>\nstream\n", content.len()).into_bytes();
    stream_obj.extend_from_slice(&content);
    stream_obj.extend_from_slice(b"\nendstream");

    let objects: Vec<Vec<u8>> = vec![
        // 1：文档目录
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        // 2：页树（单页）
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
        // 3：页面：尺寸、字体资源、内容流引用
        format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {} {}] /Resources << /Font << /F1 5 0 R >> >> /Contents 4 0 R >>",
            num(vw),
            num(vh)
        )
        .into_bytes(),
        // 4：内容流
        stream_obj,
        // 5：标准字体，无需嵌入
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_vec(),
    ];
    assemble(&objects)
}

/// 按顺序写出对象（编号从 1 开始）、xref 表与 trailer，返回完整文件字节。
fn assemble(objects: &[Vec<u8>]) -> Vec<u8> {
    let mut out = Vec::new();
    // 第二行是含高位字节的注释：提示传输工具按二进制处理文件（PDF 规范推荐写法）
    out.extend_from_slice(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");
    let mut offsets = Vec::with_capacity(objects.len());
    for (i, body) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
        out.extend_from_slice(body);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref_at = out.len();
    // xref：0 号对象是空闲链表头；每条记录 "oooooooooo ggggg n \n" 恰好 20 字节
    out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes());
    for off in &offsets {
        out.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_at}\n%%EOF\n", objects.len() + 1).as_bytes(),
    );
    out
}

/// 生成页面内容流（PDF 绘图指令，每条指令独占一行，便于调试与测试断言）。
fn content_stream(prims: &[Prim], viewport: (f32, f32, f32, f32), bg: &Rgba) -> Vec<u8> {
    let (vx, vy, vw, vh) = viewport;
    // 世界坐标 → 页面坐标（y 翻转）
    let tx = |x: f32| x - vx;
    let ty = |y: f32| vh - (y - vy);
    // 折线路径：首点 m（moveto），其余 l（lineto）
    let path = |s: &mut String, pts: &[(f32, f32)]| {
        for (i, p) in pts.iter().enumerate() {
            let op = if i == 0 { "m" } else { "l" };
            s.push_str(&format!("{} {} {op}\n", num(tx(p.0)), num(ty(p.1))));
        }
    };

    let mut s = String::new();
    // 背景铺满整页
    s.push_str(&format!("{} rg\n0 0 {} {} re\nf\n", color_ops(bg), num(vw), num(vh)));
    // 圆头圆角，与 SVG 导出 stroke-linejoin="round" 观感一致
    s.push_str("1 J\n1 j\n");

    for p in prims {
        match p {
            Prim::Rect { x, y, w, h, color } => {
                if *w <= 0.0 || *h <= 0.0 {
                    continue;
                }
                // re 的锚点是矩形左下角：世界坐标里的下边 y + h 翻转后即页面左下 y
                s.push_str(&format!(
                    "{} rg\n{} {} {} {} re\nf\n",
                    color_ops(&blend(color, bg)),
                    num(tx(*x)),
                    num(ty(*y + *h)),
                    num(*w),
                    num(*h)
                ));
            }
            Prim::Fill { pts, color } => {
                if pts.len() < 3 {
                    continue;
                }
                s.push_str(&format!("{} rg\n", color_ops(&blend(color, bg))));
                path(&mut s, pts);
                s.push_str("h\nf\n");
            }
            Prim::Stroke { pts, w, color, dashed, closed } => {
                if pts.len() < 2 {
                    continue;
                }
                // 每条线都显式设置线宽与虚线状态，避免继承上一条的图形状态
                s.push_str(&format!("{} RG\n{} w\n", color_ops(&blend(color, bg)), num(*w)));
                s.push_str(if *dashed { "[6 4] 0 d\n" } else { "[] 0 d\n" });
                path(&mut s, pts);
                if *closed {
                    s.push_str("h\n");
                }
                s.push_str("S\n");
            }
            Prim::Text { x, y, size, color, text } => {
                let txt = pdf_text(text);
                if txt.is_empty() {
                    continue;
                }
                // Prim 的文字 y 是基线，与 PDF Td 的基线语义一致，只需翻转
                s.push_str(&format!(
                    "BT\n/F1 {} Tf\n{} rg\n{} {} Td\n({txt}) Tj\nET\n",
                    num(*size),
                    color_ops(&blend(color, bg)),
                    num(tx(*x)),
                    num(ty(*y))
                ));
            }
        }
    }
    s.into_bytes()
}

/// 把半透明颜色与背景预混合成不透明色（PDF 1.4 不用 ExtGState 时没有 alpha）。
fn blend(c: &Rgba, bg: &Rgba) -> Rgba {
    let a = c.a.clamp(0.0, 1.0);
    Rgba {
        r: c.r * a + bg.r * (1.0 - a),
        g: c.g * a + bg.g * (1.0 - a),
        b: c.b * a + bg.b * (1.0 - a),
        a: 1.0,
    }
}

/// 颜色分量 "r g b"（0–1），后接 rg（填充）或 RG（描边）。
fn color_ops(c: &Rgba) -> String {
    format!("{:.3} {:.3} {:.3}", c.r, c.g, c.b)
}

/// 数值统一保留两位小数（PDF 不接受指数形式，`{:.2}` 永远是定点格式）。
fn num(v: f32) -> String {
    format!("{v:.2}")
}

/// 文字转成 PDF 字面量字符串内容（不含两侧括号），按 WinAnsi 编码：
/// * `(` `)` `\` 需要反斜杠转义；ASCII 可见字符原样；
/// * U+00A0–U+00FF 与 WinAnsi 同码位，写八进制转义 `\ooo`；
/// * `Ω`（电阻单位，WinAnsi 没有）写成 `Ohm`；其它字符以 `?` 占位。
fn pdf_text(text: &str) -> String {
    let mut out = String::new();
    for ch in text.chars() {
        match ch {
            '(' | ')' | '\\' => {
                out.push('\\');
                out.push(ch);
            }
            ' '..='~' => out.push(ch),
            '\u{a0}'..='\u{ff}' => out.push_str(&format!("\\{:03o}", ch as u32)),
            'Ω' | '\u{2126}' => out.push_str("Ohm"),
            _ => out.push('?'),
        }
    }
    out
}

/// 将多页 `(Prim 列表, 视口)` 序列化为标准多页 PDF 1.4 字节流（零依赖）。
pub fn pages_to_pdf(pages: &[(Vec<Prim>, (f32, f32, f32, f32))]) -> Vec<u8> {
    if pages.len() <= 1 {
        return match pages.first() {
            Some((prims, vp)) => prims_to_pdf(prims, *vp),
            None => prims_to_pdf(&[], (0.0, 0.0, 100.0, 100.0)),
        };
    }
    let bg = rgb(t::BG2());
    let n = pages.len();
    // 对象编号：1=Catalog, 2=Pages, 3=Font, 4..=4+2i=Page_i, 5+2i=Stream_i
    let mut kids = String::new();
    for i in 0..n {
        if i > 0 {
            kids.push(' ');
        }
        kids.push_str(&format!("{} 0 R", 4 + i * 2));
    }
    let mut objects: Vec<Vec<u8>> = Vec::with_capacity(3 + n * 2);
    objects.push(b"<< /Type /Catalog /Pages 2 0 R >>".to_vec());
    objects.push(format!("<< /Type /Pages /Kids [{kids}] /Count {n} >>").into_bytes());
    objects.push(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_vec());
    for (i, (prims, vp)) in pages.iter().enumerate() {
        let (_, _, vw, vh) = *vp;
        let stream_id = 5 + i * 2;
        let content = content_stream(prims, *vp, &bg);
        let mut stream_obj = format!("<< /Length {} >>\nstream\n", content.len()).into_bytes();
        stream_obj.extend_from_slice(&content);
        stream_obj.extend_from_slice(b"\nendstream");
        objects.push(
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {} {}] /Resources << /Font << /F1 3 0 R >> >> /Contents {stream_id} 0 R >>",
                num(vw),
                num(vh)
            )
            .into_bytes(),
        );
        objects.push(stream_obj);
    }
    assemble(&objects)
}

/// 把场景导出为单页或多页 PDF（自动包含 `extra_pages` 全部原理图分页；供文件菜单「导出 PDF」）。
///
/// 视口与 SVG 导出一致：整张图纸 `(0, 0, sheet.w, sheet.h)`，最小 100×100。
pub fn export_scene_pdf(scene: &Scene, lib: &Library, out: &std::path::Path) -> Result<(), String> {
    if scene.extra_pages.is_empty() {
        let prims = crate::render::svg::sheet_prims(scene, lib);
        let viewport = (0.0, 0.0, scene.sheet.w.max(100.0), scene.sheet.h.max(100.0));
        return std::fs::write(out, prims_to_pdf(&prims, viewport)).map_err(|e| format!("写 PDF 失败：{e}"));
    }
    let mut all_pages: Vec<(Vec<Prim>, (f32, f32, f32, f32))> = Vec::with_capacity(1 + scene.extra_pages.len());
    let vp0 = (0.0, 0.0, scene.sheet.w.max(100.0), scene.sheet.h.max(100.0));
    all_pages.push((crate::render::svg::sheet_prims(scene, lib), vp0));
    for pg in &scene.extra_pages {
        let mut s_pg = scene.clone();
        s_pg.page_name = pg.name.clone();
        s_pg.elements = pg.elements.clone();
        s_pg.nets = pg.nets.clone();
        s_pg.net_routes = pg.net_routes.clone();
        s_pg.wire_45.clear();
        s_pg.net_trunks.clear();
        s_pg.label_nets = pg.label_nets.clone();
        s_pg.net_port_pos.clear();
        s_pg.no_connects = pg.no_connects.clone();
        s_pg.texts = pg.texts.clone();
        s_pg.modules = pg.modules.clone();
        s_pg.extra_pages.clear();
        let vp = (0.0, 0.0, s_pg.sheet.w.max(100.0), s_pg.sheet.h.max(100.0));
        all_pages.push((crate::render::svg::sheet_prims(&s_pg, lib), vp));
    }
    std::fs::write(out, pages_to_pdf(&all_pages)).map_err(|e| format!("写 PDF 失败：{e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// xref 中每条记录的偏移都应指向对应编号的 "N 0 obj"。
    #[test]
    fn xref_offsets_point_to_objects() {
        let prims = vec![Prim::Rect { x: 0.0, y: 0.0, w: 10.0, h: 10.0, color: rgb(0xff0000) }];
        let pdf = prims_to_pdf(&prims, (0.0, 0.0, 100.0, 100.0));
        let text = String::from_utf8_lossy(&pdf).to_string();
        // lossy 会把高位字节替换成多字节字符，偏移失真 → 直接在字节上找 xref。
        // 必须匹配独占一行的 "\nxref\n"：只找 "xref\n" 会先命中 trailer 里 "startxref\n" 的尾部。
        let at = pdf.windows(6).position(|w| w == b"\nxref\n").expect("应有 xref") + 1;
        // 表头 "xref\n0 6\n" 之后是 6 条定长记录：0 号空闲记录 + 5 个对象。
        // 规范要求每条记录恰好 20 字节（"oooooooooo ggggg n \n"，行尾是空格 + 换行），直接按字节切分校验。
        let head = b"xref\n0 6\n";
        assert!(pdf[at..].starts_with(head), "xref 表头应为 'xref 0 6'");
        let body = &pdf[at + head.len()..];
        assert!(body.starts_with(b"0000000000 65535 f \n"), "0 号记录应为空闲链表头");
        for i in 1..=5 {
            let rec = &body[i * 20..(i + 1) * 20];
            assert!(rec.ends_with(b" n \n"), "第 {i} 条记录应为 20 字节且以 ' n \\n' 结尾：{:?}", String::from_utf8_lossy(rec));
            let off: usize = std::str::from_utf8(&rec[..10]).unwrap().parse().unwrap();
            assert!(pdf[off..].starts_with(format!("{i} 0 obj").as_bytes()), "对象 {i} 偏移错误");
        }
        assert!(body[6 * 20..].starts_with(b"trailer"), "6 条记录之后应紧跟 trailer");
        assert!(text.contains("/Count 1"));
    }

    /// y 轴翻转：世界坐标 (0,0) 处 10×10 的矩形在 100 高的页面上锚点为 (0, 90)。
    #[test]
    fn rect_is_flipped_to_pdf_coordinates() {
        let prims = vec![Prim::Rect { x: 0.0, y: 0.0, w: 10.0, h: 10.0, color: rgb(0xff0000) }];
        let s = String::from_utf8(content_stream(&prims, (0.0, 0.0, 100.0, 100.0), &rgb(0x000000))).unwrap();
        assert!(s.contains("1.000 0.000 0.000 rg\n0.00 90.00 10.00 10.00 re\nf\n"), "{s}");
    }

    /// /Length 与实际流长度一致。
    #[test]
    fn stream_length_matches() {
        let prims = vec![Prim::Stroke { pts: vec![(0.0, 0.0), (50.0, 50.0)], w: 1.5, color: rgb(0x00ff00), dashed: true, closed: false }];
        let pdf = prims_to_pdf(&prims, (0.0, 0.0, 100.0, 100.0));
        let s = String::from_utf8_lossy(&pdf).to_string();
        let len: usize = s.split("/Length ").nth(1).unwrap().split_whitespace().next().unwrap().parse().unwrap();
        let start = s.find("stream\n").unwrap() + "stream\n".len();
        let end = s.find("\nendstream").unwrap();
        assert_eq!(end - start, len);
        assert!(s.contains("[6 4] 0 d\n0.00 100.00 m\n50.00 50.00 l\nS\n"), "{s}");
    }

    /// 文字转义与 WinAnsi 映射。
    #[test]
    fn text_escaping() {
        assert_eq!(pdf_text("a(b)\\"), "a\\(b\\)\\\\");
        assert_eq!(pdf_text("10kΩ"), "10kOhm");
        assert_eq!(pdf_text("25°"), "25\\260");
        assert_eq!(pdf_text("电阻"), "??");
    }
}
