//! PDF 导出（P2）UI 测试：文件菜单「导出 PDF」→ 在场景旁写出同名 `.pdf`。
//!
//! 守护：
//! 1. 文件头为 `%PDF-1.4`、结尾为 `%%EOF`；
//! 2. `startxref` 记录的字节偏移恰好指向 `xref` 关键字（交叉引用表可被阅读器定位）；
//! 3. 内容流里确实有线条绘制指令（元件符号被画出来，而不是空白页）；
//! 4. 导出是只读操作：不写撤销栈、不改场景几何；状态栏提示导出路径。

use std::path::PathBuf;

use gpui_kit::TestAppContext;

use crate::ui_tests::open_scene;

/// 写出测试场景：两个电阻 + 一条两端网（保证有元件线条与走线）。
fn scene(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join("zs-gui-tests");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    let scene = serde_json::json!({
        "format": "zsch/1",
        "sheet": {"w": 800.0, "h": 600.0, "grid": 20.0, "symbol_scale": 4.0},
        "elements": [
            {"id": "R1", "component": "resistor", "symbol": "resistor.iec", "x": 200, "y": 200},
            {"id": "R2", "component": "resistor", "symbol": "resistor.iec", "x": 500, "y": 200}
        ],
        "nets": {"N1": ["R1.b", "R2.a"]},
        "values": {}, "io_v": 3.3
    });
    std::fs::write(&path, serde_json::to_string_pretty(&scene).unwrap()).unwrap();
    path
}

/// 在字节串里找最后一次出现的子串（PDF 含二进制注释行，不能先转成 UTF-8 字符串再算偏移）。
fn rfind(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).rposition(|w| w == needle)
}

#[gpui_kit::test]
fn export_pdf_writes_structurally_valid_file(cx: &mut TestAppContext) {
    let path = scene("pdf_export.zsch.json");
    // `with_extension` 只替换最后一段扩展名：pdf_export.zsch.json → pdf_export.zsch.pdf（与 SVG 导出规则一致）
    let out = path.with_extension("pdf");
    let _ = std::fs::remove_file(&out);
    let (editor, mut vcx) = open_scene(cx, path.clone());
    let (undo0, elems0) = editor.read_with(&vcx, |e, _| (e.undo.len(), e.scene.elements.len()));

    editor.update(&mut vcx, |e, cx| e.export_pdf(cx));

    assert!(out.is_file(), "应写出 PDF：{}", out.display());
    let bytes = std::fs::read(&out).unwrap();
    assert!(bytes.starts_with(b"%PDF-1.4"), "文件头应为 %PDF-1.4");
    let tail = String::from_utf8_lossy(&bytes[bytes.len().saturating_sub(16)..]).to_string();
    assert!(tail.trim_end().ends_with("%%EOF"), "应以 %%EOF 结尾：{tail:?}");

    // startxref 后一行是 xref 表的字节偏移
    let sx = rfind(&bytes, b"startxref").expect("应有 startxref");
    let after = String::from_utf8_lossy(&bytes[sx + "startxref".len()..]).to_string();
    let off: usize = after.split_whitespace().next().unwrap().parse().expect("startxref 后应是数字");
    assert!(bytes[off..].starts_with(b"xref"), "startxref 偏移应指向 xref 关键字");

    // 内容流里应有折线（m … l … S）——元件符号与走线被画出来
    assert!(rfind(&bytes, b" l\n").is_some() && rfind(&bytes, b"\nS\n").is_some(), "内容流应含线条指令");

    let (undo1, elems1, status) = editor.read_with(&vcx, |e, _| (e.undo.len(), e.scene.elements.len(), e.status.clone()));
    assert_eq!(undo1, undo0, "导出不应写撤销");
    assert_eq!(elems1, elems0, "导出不应改场景");
    assert!(status.contains("PDF"), "状态栏应提示已导出 PDF：{status}");
}
