//! 漏翻审计（元测试）：把"英文模式下界面文案不应残留中文"变成会红的测试。
//!
//! 扫描 `src/app/**`、`src/ui/**` 里的字符串字面量，按 `format!` 语义把占位符
//! 换成样例值后走一遍 `localize(En, …)`；只要结果仍含 CJK，就说明新增了用户可见
//! 文案却没往 `i18n.rs` 补词条。
//!
//! 刻意跳过两类内容：
//! - 注释（不是文案）；
//! - `#[cfg(test)]` 项（测试夹具/断言里的中文只服务于失败信息，不进界面）；
//! - `assert!/expect/panic!` 所在行（panic 文案只给开发者看）。

use crate::app::settings::Lang;
use crate::i18n::localize;
use std::path::{Path, PathBuf};

fn has_cjk(s: &str) -> bool {
    s.chars().any(|c| matches!(c, '\u{3000}'..='\u{303f}' | '\u{3400}'..='\u{9fff}' | '\u{ff00}'..='\u{ffef}'))
}

/// `format!` 占位符 → 中性样例值（`{net}`、`{coord:.0}`、`{}` 都当 "1"）。
fn fill_placeholders(s: &str) -> String {
    let mut out = String::new();
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c != '{' {
            out.push(c);
            continue;
        }
        let mut closed = false;
        for c2 in chars.by_ref() {
            if c2 == '}' {
                closed = true;
                break;
            }
        }
        out.push_str(if closed { "1" } else { "{" });
    }
    out
}

struct Literal {
    line: usize,
    text: String,
}

/// 提取字符串字面量（跳过注释、字符字面量与 `#[cfg(test)]` 项）。
fn literals(src: &str) -> Vec<Literal> {
    let b: Vec<char> = src.chars().collect();
    let mut out = Vec::new();
    let mut i = 0usize;
    let mut line = 1usize;
    // Some(depth)：正在跳过某个 `#[cfg(test)]` 项的 { } 块
    let mut test_depth: Option<i32> = None;
    // 已见到 `#[cfg(test)]`，等它后面的项起始 `{` 或 `;`
    let mut pending_test_item = false;
    while i < b.len() {
        let c = b[i];
        if c == '\n' {
            line += 1;
            i += 1;
            continue;
        }
        // 行注释
        if c == '/' && b.get(i + 1) == Some(&'/') {
            while i < b.len() && b[i] != '\n' {
                i += 1;
            }
            continue;
        }
        // 块注释
        if c == '/' && b.get(i + 1) == Some(&'*') {
            i += 2;
            while i + 1 < b.len() && !(b[i] == '*' && b[i + 1] == '/') {
                if b[i] == '\n' {
                    line += 1;
                }
                i += 1;
            }
            i = (i + 2).min(b.len());
            continue;
        }
        // 字符串字面量
        if c == '"' {
            let start_line = line;
            i += 1;
            let mut buf = String::new();
            while i < b.len() {
                let ch = b[i];
                if ch == '\\' {
                    if let Some(n) = b.get(i + 1) {
                        buf.push(*n);
                    }
                    i += 2;
                    continue;
                }
                if ch == '"' {
                    i += 1;
                    break;
                }
                if ch == '\n' {
                    line += 1;
                }
                buf.push(ch);
                i += 1;
            }
            if test_depth.is_none() {
                out.push(Literal { line: start_line, text: buf });
            }
            continue;
        }
        // 跳过 cfg(test) 项的块体
        if let Some(d) = test_depth {
            if c == '{' {
                test_depth = Some(d + 1);
            } else if c == '}' {
                let left = d - 1;
                test_depth = if left <= 0 { None } else { Some(left) };
            }
            i += 1;
            continue;
        }
        if pending_test_item && c == '{' {
            pending_test_item = false;
            test_depth = Some(1);
            i += 1;
            continue;
        }
        if pending_test_item && c == ';' {
            pending_test_item = false;
            i += 1;
            continue;
        }
        // `#[cfg(test)]` 属性本身
        if c == '#' {
            let probe: String = b[i..].iter().take(12).collect();
            if probe.starts_with("#[cfg(test)]") {
                pending_test_item = true;
                i += 12;
                continue;
            }
        }
        i += 1;
    }
    out
}

fn collect_rs(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            collect_rs(&p, out);
        } else if p.extension().map(|e| e == "rs").unwrap_or(false) {
            out.push(p);
        }
    }
}

/// panic/断言类文案只给开发者，不要求翻译。
fn is_developer_message(lines: &[&str], line: usize) -> bool {
    let Some(text) = lines.get(line.saturating_sub(1)) else { return false };
    ["assert", "expect(", "panic!", "unreachable!", "debug_assert", "eprintln!", "println!"]
        .iter()
        .any(|m| text.contains(m))
}

#[test]
fn ui_sources_have_no_untranslated_literals() {
    let src_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    collect_rs(&src_root.join("app"), &mut files);
    collect_rs(&src_root.join("ui"), &mut files);
    assert!(files.len() > 10, "没扫到源码，路径不对：{src_root:?}");

    let mut leaks = Vec::new();
    let mut scanned = 0usize;
    for path in files {
        let text = std::fs::read_to_string(&path).expect("读源码");
        let lines: Vec<&str> = text.lines().collect();
        let rel = path.strip_prefix(&src_root).unwrap().display().to_string();
        for lit in literals(&text) {
            scanned += 1;
            if !has_cjk(&lit.text) || is_developer_message(&lines, lit.line) {
                continue;
            }
            let filled = fill_placeholders(&lit.text);
            let en = localize(Lang::En, &filled);
            if has_cjk(&en) {
                leaks.push(format!("{rel}:{}  {:?}  →  {en:?}", lit.line, lit.text));
            }
        }
    }
    // 解析器自检：源码里字面量以数百计；数量骤降说明扫描逻辑被改坏（而不是"真的没文案"）
    assert!(scanned > 200, "只扫到 {scanned} 条字面量，扫描器可能已失效");
    assert!(
        leaks.is_empty(),
        "英文模式下这些文案会漏中文（请往 i18n.rs 补词条/短语）：\n{}",
        leaks.join("\n")
    );
}

#[cfg(test)]
mod scanner_tests {
    use super::*;

    #[test]
    fn skips_comments_and_test_items() {
        let src = r#"
// 这是注释，不算文案
fn a() { let s = "真的文案"; }
#[cfg(test)]
mod tests {
    #[test]
    fn t() { let x = "测试夹具"; }
}
fn b() { let s = "另一条"; }
"#;
        let got: Vec<String> = literals(src).into_iter().map(|l| l.text).collect();
        assert_eq!(got, vec!["真的文案".to_string(), "另一条".to_string()]);
    }

    #[test]
    fn skips_cfg_test_function_in_the_middle() {
        let src = "#[cfg(test)]\npub fn helper() { let s = \"夹具\"; }\npub fn real() { let s = \"界面\"; }\n";
        let got: Vec<String> = literals(src).into_iter().map(|l| l.text).collect();
        assert_eq!(got, vec!["界面".to_string()]);
    }

    #[test]
    fn fills_format_placeholders() {
        assert_eq!(fill_placeholders("已放置{}网络标签 {net}"), "已放置1网络标签 1");
        assert_eq!(fill_placeholders("移动 {} → {coord:.0}"), "移动 1 → 1");
        assert_eq!(fill_placeholders("{a}{b}"), "11");
    }
}
