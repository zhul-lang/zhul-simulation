//! 极小的 YAML **子集**读取器。
//!
//! # 为什么自己写
//!
//! zhul-simulation目前零外部依赖（`crates/*/Cargo.toml` 里只有工作区内部依赖），
//! 而 `tests/e2e/*/case.yaml` 与 `expect/assert.zs.yaml` 用的是 YAML 的一个**很窄的子集**。
//! 引入完整 YAML 实现会把"是否支持某个构造"变成隐式的运行时行为；
//! 自己写则可以把**支持面写成一张显式的表**，并在遇到表外构造时**直接报错**——
//! 这符合 [`docs/01-定位与原则.md`](../../../docs/01-定位与原则.md) 的
//! "显式失败优于静默降级"：宁可说"这个构造我不认识"，也不要悄悄解析成别的东西。
//!
//! # 支持的子集
//!
//! | 构造 | 例子 |
//! | --- | --- |
//! | 块映射 | `key: value`、`key:` + 缩进子块 |
//! | 块序列 | `- item`、`- key: v` + 同级续行 |
//! | 流序列 | `[a, b, c]` |
//! | 流映射 | `{k: v, k2: v2}` |
//! | 标量 | 裸标量、`'单引号'`、`"双引号"` |
//! | 块标量 | `>`（折叠）、`\|`（字面），含 `-`/`+` 链式修饰 |
//! | 注释 | 整行注释、行尾 ` # 注释`（引号内与块标量内不算） |
//! | 类型 | 整数、`true`/`false`、`null`/`~` |
//!
//! # 刻意**不支持**（遇到即报错）
//!
//! 锚点与别名（`&`/`*`）、标签（`!`）、多文档（`---`/`...`）、
//! 显式键（`?`）、复杂折叠规则。这些一旦出现，**报错而不是猜**。

use std::fmt;

/// 解析失败。带行号，便于定位用例文件里的问题。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct YamlError {
    pub line: usize,
    pub message: String,
}

impl fmt::Display for YamlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "第 {} 行：{}", self.line, self.message)
    }
}

/// 一棵 YAML 值。映射保持**书写顺序**（报告里要按原顺序输出）。
#[derive(Debug, Clone, PartialEq)]
pub enum Yaml {
    Null,
    Bool(bool),
    Int(i64),
    Str(String),
    Seq(Vec<Yaml>),
    Map(Vec<(String, Yaml)>),
}

impl Yaml {
    /// 取映射里的字段；不是映射或没有该键时返回 `None`。
    pub fn get(&self, key: &str) -> Option<&Yaml> {
        match self {
            Yaml::Map(m) => m.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    /// 按 `a.b.c` 路径取字段。
    pub fn path(&self, dotted: &str) -> Option<&Yaml> {
        let mut cur = self;
        for seg in dotted.split('.') {
            cur = cur.get(seg)?;
        }
        Some(cur)
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Yaml::Str(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Yaml::Int(i) => Some(*i),
            _ => None,
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Yaml::Int(i) => Some(*i as f64),
            Yaml::Str(s) => s.parse().ok(),
            _ => None,
        }
    }

    pub fn as_seq(&self) -> Option<&[Yaml]> {
        match self {
            Yaml::Seq(s) => Some(s),
            _ => None,
        }
    }

    /// 字符串序列（`stop_on`、`sequence` 这类用）。
    pub fn as_str_seq(&self) -> Option<Vec<&str>> {
        self.as_seq()?.iter().map(|v| v.as_str()).collect()
    }

    #[allow(dead_code)] // 保留为公共读取接口的一部分：调用方按需使用
    pub fn is_null(&self) -> bool {
        matches!(self, Yaml::Null)
    }
}

/// 一行的种类。
///
/// **不能在校验前就把注释行丢掉**：块标量（`>`/`|`）的内容里，
/// `#` 开头的行是**正文**而不是注释。预处理阶段只做分类，丢弃交给语法层决定。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Content,
    Blank,
    Comment,
}

/// 一行原文 + 它的缩进（空格数）。
struct Line {
    no: usize,
    indent: usize,
    text: String,
    kind: Kind,
}

/// 解析一份 YAML 子集文档。
pub fn parse(src: &str) -> Result<Yaml, YamlError> {
    let lines = preprocess(src)?;
    if lines.is_empty() {
        return Ok(Yaml::Null);
    }
    let mut p = Parser { lines, pos: 0 };
    let first_indent = p.lines[0].indent;
    let v = p.parse_block(first_indent)?;
    if p.pos < p.lines.len() {
        let l = &p.lines[p.pos];
        return Err(YamlError {
            line: l.no,
            message: format!("多余的缩进层级（内容 {:?}）", l.text),
        });
    }
    Ok(v)
}

/// 预处理：切行、剥注释、丢弃空行，并算出缩进。
///
/// 块标量（`>`/`|`）的**内容行原样保留**（在解析阶段处理），
/// 所以这里只做"是否为空行/整行注释"的判断，不在这里改内容。
fn preprocess(src: &str) -> Result<Vec<Line>, YamlError> {
    let mut out = Vec::new();
    for (i, raw) in src.lines().enumerate() {
        let no = i + 1;
        // 制表符会让缩进语义变得不可预测，直接拒绝
        if raw.contains('\t') {
            return Err(YamlError {
                line: no,
                message: "缩进不得使用制表符（YAML 规范禁止）".into(),
            });
        }
        let indent = raw.len() - raw.trim_start_matches(' ').len();
        let body = &raw[indent..];
        let kind = if body.is_empty() {
            Kind::Blank
        } else if body.starts_with('#') {
            Kind::Comment
        } else {
            Kind::Content
        };
        if kind == Kind::Content {
            for marker in ["---", "..."] {
                if body == marker {
                    return Err(YamlError {
                        line: no,
                        message: format!("不支持多文档标记 `{marker}`"),
                    });
                }
            }
        }
        out.push(Line {
            no,
            indent,
            text: body.to_string(),
            kind,
        });
    }
    Ok(out)
}

struct Parser {
    lines: Vec<Line>,
    pos: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Line> {
        self.lines.get(self.pos)
    }

    /// 跳过空行与注释行（块结构层面它们不产生节点）。
    fn skip_trivia(&mut self) {
        while matches!(
            self.peek().map(|l| l.kind),
            Some(Kind::Blank) | Some(Kind::Comment)
        ) {
            self.pos += 1;
        }
    }

    fn parse_block(&mut self, indent: usize) -> Result<Yaml, YamlError> {
        self.skip_trivia();
        let Some(l) = self.peek() else {
            return Ok(Yaml::Null);
        };
        if l.indent < indent {
            return Ok(Yaml::Null);
        }
        if l.text.starts_with("- ") || l.text == "-" {
            self.parse_seq(indent)
        } else {
            self.parse_map(indent)
        }
    }

    fn parse_seq(&mut self, indent: usize) -> Result<Yaml, YamlError> {
        let mut items = Vec::new();
        loop {
            self.skip_trivia();
            let Some(l) = self.peek() else { break };
            if l.indent != indent || !(l.text.starts_with("- ") || l.text == "-") {
                break;
            }
            let no = l.no;
            let rest = if l.text == "-" {
                String::new()
            } else {
                l.text[2..].to_string()
            };
            self.pos += 1;
            if rest.is_empty() {
                // `-` 后面直接换行：值是更深一层的块
                items.push(self.parse_block(indent + 1)?);
                continue;
            }
            // `- key: value`：把这一项当作一个映射，起点是 `- ` 之后的位置
            if let Some((k, v)) = split_key(&rest, no)? {
                let item_indent = indent + 2;
                let mut map = vec![(k, self.scalar_or_block(v, item_indent, no)?)];
                // 同级续行属于同一个映射
                loop {
                    self.skip_trivia();
                    let Some(n) = self.peek() else { break };
                    if n.indent != item_indent || n.text.starts_with("- ") {
                        break;
                    }
                    let nno = n.no;
                    let (k2, v2) = match split_key(&n.text, nno)? {
                        Some(kv) => kv,
                        None => {
                            return Err(YamlError {
                                line: nno,
                                message: format!("序列项内应为 `key: value`，实际 {:?}", n.text),
                            })
                        }
                    };
                    self.pos += 1;
                    map.push((k2, self.scalar_or_block(v2, item_indent + 1, nno)?));
                }
                items.push(Yaml::Map(map));
            } else {
                items.push(self.scalar_or_block(rest, indent + 1, no)?);
            }
        }
        Ok(Yaml::Seq(items))
    }

    fn parse_map(&mut self, indent: usize) -> Result<Yaml, YamlError> {
        let mut map = Vec::new();
        loop {
            self.skip_trivia();
            let Some(l) = self.peek() else { break };
            if l.indent != indent {
                break;
            }
            if l.text.starts_with("- ") {
                break;
            }
            let no = l.no;
            let (k, v) = match split_key(&l.text, no)? {
                Some(kv) => kv,
                None => {
                    return Err(YamlError {
                        line: no,
                        message: format!("应为 `key: value`，实际 {:?}", l.text),
                    })
                }
            };
            self.pos += 1;
            map.push((k, self.scalar_or_block(v, indent + 1, no)?));
        }
        Ok(Yaml::Map(map))
    }

    /// 处理 `key:` 之后的部分：空 → 更深一层的块；否则是标量/流集合/块标量。
    fn scalar_or_block(
        &mut self,
        raw: String,
        child_indent: usize,
        no: usize,
    ) -> Result<Yaml, YamlError> {
        let raw = raw.trim();
        if raw.is_empty() {
            // 看下一行的缩进决定是子块还是空值
            let save = self.pos;
            self.skip_trivia();
            match self.peek() {
                Some(n) if n.indent >= child_indent => self.parse_block(n.indent),
                _ => {
                    self.pos = save;
                    Ok(Yaml::Null)
                }
            }
        } else if raw.starts_with('>') || raw.starts_with('|') {
            self.parse_block_scalar(raw, child_indent)
        } else {
            parse_flow_or_scalar(raw, no)
        }
    }

    /// 块标量：`>` 折叠、`|` 字面；`-`/`+` 修饰只影响末尾换行，这里统一按"行内用换行连接"处理。
    fn parse_block_scalar(&mut self, header: &str, child_indent: usize) -> Result<Yaml, YamlError> {
        let folded = header.starts_with('>');
        // 块标量的内容行允许出现 `#`、`:`、`-`，**一律原样保留**（含 `#` 开头的正文行）。
        let mut parts: Vec<Option<String>> = Vec::new();
        let mut base: Option<usize> = None;
        while let Some(l) = self.peek() {
            if l.kind == Kind::Blank {
                parts.push(None);
                self.pos += 1;
                continue;
            }
            if l.indent < child_indent {
                break;
            }
            let b = *base.get_or_insert(l.indent);
            if l.indent < b {
                break;
            }
            let pad = l.indent - b;
            parts.push(Some(format!("{}{}", " ".repeat(pad), l.text)));
            self.pos += 1;
        }
        // 去掉尾部空行
        while matches!(parts.last(), Some(None)) {
            parts.pop();
        }
        let joined = if folded {
            // 折叠：相邻行用空格连接；空行还原成换行
            let mut out = String::new();
            for p in &parts {
                match p {
                    Some(s) => {
                        if !out.is_empty() && !out.ends_with('\n') {
                            out.push(' ');
                        }
                        out.push_str(s);
                    }
                    None => out.push('\n'),
                }
            }
            out
        } else {
            parts
                .iter()
                .map(|p| p.clone().unwrap_or_default())
                .collect::<Vec<_>>()
                .join("\n")
        };
        Ok(Yaml::Str(joined))
    }
}

/// 拆 `key: value`。返回 `None` 表示这一行不是映射项。
fn split_key(text: &str, no: usize) -> Result<Option<(String, String)>, YamlError> {
    let bytes = text.as_bytes();
    let mut i = 0;
    let mut quote: Option<u8> = None;
    while i < bytes.len() {
        let c = bytes[i];
        match quote {
            Some(q) => {
                if c == q {
                    quote = None;
                } else if c == b'\\' && q == b'"' {
                    i += 1; // 跳过后一个字符
                }
            }
            None => {
                if c == b'"' || c == b'\'' {
                    quote = Some(c);
                } else if c == b':' {
                    // `:` 之后必须是行尾或空白，否则是裸标量里的冒号（如 `http://x`）
                    let next = bytes.get(i + 1).copied();
                    if next.is_none() || next == Some(b' ') {
                        let key = text[..i].trim();
                        let val = text[i + 1..].trim();
                        if key.is_empty() {
                            return Err(YamlError {
                                line: no,
                                message: "键为空".into(),
                            });
                        }
                        return Ok(Some((unquote(key), val.to_string())));
                    }
                } else if c == b'#' && i > 0 && bytes[i - 1] == b' ' {
                    break; // 行尾注释
                }
            }
        }
        i += 1;
    }
    Ok(None)
}

/// 解析流集合或标量。
fn parse_flow_or_scalar(raw: &str, no: usize) -> Result<Yaml, YamlError> {
    for bad in ['&', '*', '!'] {
        if raw.starts_with(bad) {
            return Err(YamlError {
                line: no,
                message: format!("不支持的 YAML 构造 `{bad}`（锚点/别名/标签）"),
            });
        }
    }
    if raw == "?" {
        return Err(YamlError {
            line: no,
            message: "不支持显式键 `?`".into(),
        });
    }
    if raw.starts_with('[') {
        if !raw.ends_with(']') {
            return Err(YamlError {
                line: no,
                message: format!("流序列未闭合：{raw:?}"),
            });
        }
        let inner = &raw[1..raw.len() - 1];
        let mut items = Vec::new();
        for part in split_flow(inner, no)? {
            let part = part.trim().to_string();
            if part.is_empty() {
                continue;
            }
            items.push(parse_flow_or_scalar(&part, no)?);
        }
        return Ok(Yaml::Seq(items));
    }
    if raw.starts_with('{') {
        if !raw.ends_with('}') {
            return Err(YamlError {
                line: no,
                message: format!("流映射未闭合：{raw:?}"),
            });
        }
        let inner = &raw[1..raw.len() - 1];
        let mut map = Vec::new();
        for part in split_flow(inner, no)? {
            let part = part.trim();
            if part.is_empty() {
                continue;
            }
            match split_key(part, no)? {
                Some((k, v)) => map.push((k, parse_flow_or_scalar(v.trim(), no)?)),
                None => {
                    return Err(YamlError {
                        line: no,
                        message: format!("流映射项应为 `key: value`，实际 {part:?}"),
                    })
                }
            }
        }
        return Ok(Yaml::Map(map));
    }
    Ok(scalar(raw))
}

/// 按逗号切分流集合（跳过引号内的逗号）。
fn split_flow(s: &str, no: usize) -> Result<Vec<String>, YamlError> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    // **必须跟踪嵌套深度**：`points: [[-6, -8], [6, -8]]` 里的逗号属于内层序列，
    // 不是本层的分隔符。只按逗号切会把 `[-6` 当成一个完整元素，于是报
    // "内层流序列未闭合"——而真实符号文件（`symbols/led.yaml` 的 `points`）全是这种写法，
    // 症状是"所有带符号的元器件都加载不出几何"，离根因很远。
    let mut depth = 0i32;
    for c in s.chars() {
        match quote {
            Some(q) => {
                if c == q {
                    quote = None;
                }
                cur.push(c);
            }
            None => match c {
                '"' | '\'' => {
                    quote = Some(c);
                    cur.push(c);
                }
                '[' | '{' => {
                    depth += 1;
                    cur.push(c);
                }
                ']' | '}' => {
                    depth -= 1;
                    cur.push(c);
                }
                ',' if depth <= 0 => {
                    out.push(std::mem::take(&mut cur));
                }
                _ => cur.push(c),
            },
        }
    }
    if quote.is_some() {
        return Err(YamlError {
            line: no,
            message: "流集合里的引号未闭合".into(),
        });
    }
    out.push(cur);
    Ok(out)
}

/// 剥掉行尾注释（引号外、且 `#` 前是空白）。
fn strip_comment(raw: &str) -> &str {
    let bytes = raw.as_bytes();
    let mut quote: Option<u8> = None;
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        match quote {
            Some(q) => {
                if c == q {
                    quote = None;
                } else if c == b'\\' && q == b'"' {
                    i += 1;
                }
            }
            None => {
                if c == b'"' || c == b'\'' {
                    quote = Some(c);
                } else if c == b'#' && i > 0 && bytes[i - 1] == b' ' {
                    return raw[..i].trim_end();
                }
            }
        }
        i += 1;
    }
    raw
}

fn unquote(s: &str) -> String {
    let s = strip_comment(s).trim();
    if s.len() >= 2 {
        let b = s.as_bytes();
        if (b[0] == b'"' && b[s.len() - 1] == b'"') || (b[0] == b'\'' && b[s.len() - 1] == b'\'') {
            let inner = &s[1..s.len() - 1];
            return if b[0] == b'"' {
                inner.replace("\\\"", "\"").replace("\\\\", "\\")
            } else {
                inner.replace("''", "'")
            };
        }
    }
    s.to_string()
}

fn scalar(raw: &str) -> Yaml {
    let s = unquote(raw);
    let t = s.trim();
    match t {
        "null" | "~" | "" => Yaml::Null,
        "true" | "yes" => Yaml::Bool(true),
        "false" | "no" => Yaml::Bool(false),
        // **不在这里**把 `0xEF` 解析成整数：`load_address`/`size` 这类字段是按
        // 字符串读的，全局改成 Int 会让它们静默取不到值（实测把两条既有用例弄挂）。
        // 十六进制只在该支持的地方支持——见 `case::yaml_byte`（注入脚本的字节/地址）。
        _ => match t.parse::<i64>() {
            Ok(i) => Yaml::Int(i),
            Err(_) => Yaml::Str(s),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_scalars_and_types() {
        let v = parse("a: 1\nb: true\nc: null\nd: hello\ne: \"q: x\"\nf: 'it''s'\n").unwrap();
        assert_eq!(v.get("a"), Some(&Yaml::Int(1)));
        assert_eq!(v.get("b"), Some(&Yaml::Bool(true)));
        assert_eq!(v.get("c"), Some(&Yaml::Null));
        assert_eq!(v.get("d").unwrap().as_str(), Some("hello"));
        assert_eq!(v.get("e").unwrap().as_str(), Some("q: x"));
        assert_eq!(v.get("f").unwrap().as_str(), Some("it's"));
    }

    #[test]
    fn parses_nested_map_and_seq() {
        let v = parse("m:\n  k: v\n  n:\n    deep: 1\nl:\n  - 1\n  - 2\n").unwrap();
        assert_eq!(v.path("m.k").unwrap().as_str(), Some("v"));
        assert_eq!(v.path("m.n.deep"), Some(&Yaml::Int(1)));
        assert_eq!(v.path("l").unwrap().as_seq().unwrap().len(), 2);
    }

    #[test]
    fn parses_seq_of_maps_with_continuation() {
        let src = "assertions:\n  - type: \"pin_state\"\n    pin: \"PA5\"\n    expected: \"high_z\"\n  - type: \"note\"\n    text: \"x\"\n";
        let v = parse(src).unwrap();
        let a = v.get("assertions").unwrap().as_seq().unwrap();
        assert_eq!(a.len(), 2);
        assert_eq!(a[0].get("type").unwrap().as_str(), Some("pin_state"));
        assert_eq!(a[0].get("pin").unwrap().as_str(), Some("PA5"));
        assert_eq!(a[1].get("text").unwrap().as_str(), Some("x"));
    }

    #[test]
    fn parses_flow_collections() {
        let v = parse("s: [\"fault\", \"assert_fail\"]\nm: { \"3v3\": \"VCC\", gnd: \"GND\" }\n")
            .unwrap();
        assert_eq!(
            v.get("s").unwrap().as_str_seq().unwrap(),
            vec!["fault", "assert_fail"]
        );
        assert_eq!(v.path("m.3v3").unwrap().as_str(), Some("VCC"));
        assert_eq!(v.path("m.gnd").unwrap().as_str(), Some("GND"));
    }

    #[test]
    fn parses_block_scalars_and_skips_comments() {
        let src = "# 顶部注释\nnote: >\n  第一行\n  第二行\nlit: |\n  a: b\n  # 不是注释\nx: 1 # 行尾注释\n";
        let v = parse(src).unwrap();
        assert_eq!(v.get("note").unwrap().as_str(), Some("第一行 第二行"));
        assert_eq!(v.get("lit").unwrap().as_str(), Some("a: b\n# 不是注释"));
        assert_eq!(v.get("x"), Some(&Yaml::Int(1)));
    }

    /// **嵌套流式序列/映射**必须支持：符号文件的 `points: [[x, y], …]` 全是这种写法。
    ///
    /// 这里曾经只按逗号切分、不跟踪嵌套深度，于是 `[[-6, -8], [6, -8]]` 被切成
    /// `[-6` 与 ` -8]` 这样的碎片，报"流序列未闭合"。症状离根因很远：
    /// 所有带符号的元器件都加载不出几何，而报错信息看起来像文件写错了。
    #[test]
    fn parses_nested_flow_collections() {
        let y = parse("points: [[-6, -8], [6, -8], [6, 8]]\n").unwrap();
        let pts = y.get("points").and_then(|v| v.as_seq()).unwrap();
        assert_eq!(pts.len(), 3, "外层应有 3 个点");
        assert_eq!(pts[0].as_seq().unwrap().len(), 2, "每个点是 2 个坐标");
        assert_eq!(pts[0].as_seq().unwrap()[0].as_i64(), Some(-6));
        assert_eq!(pts[2].as_seq().unwrap()[1].as_i64(), Some(8));

        // 流映射里再嵌流序列
        let y = parse("pins: { a: \"VCC\", b: [1, 2] }\n").unwrap();
        let pins = y.get("pins").unwrap();
        assert_eq!(pins.get("a").and_then(|v| v.as_str()), Some("VCC"));
        assert_eq!(pins.get("b").and_then(|v| v.as_seq()).unwrap().len(), 2);

        // 引号里的方括号不能被当成嵌套
        let y = parse("s: \"a[b,c]d\"\n").unwrap();
        assert_eq!(y.get("s").and_then(|v| v.as_str()), Some("a[b,c]d"));
    }

    /// 表外构造必须**报错**，不能猜。
    #[test]
    fn unsupported_constructs_fail_loudly() {
        for (src, needle) in [
            ("a: &anchor 1\n", "锚点"),
            ("a: *ref\n", "别名"),
            ("a: !!int 1\n", "标签"),
            ("---\na: 1\n", "多文档"),
            ("a:\tb\n", "制表符"),
        ] {
            let e = parse(src).unwrap_err();
            assert!(
                e.message.contains(needle),
                "{src:?} 应报含 {needle:?} 的错误，实际 {e}"
            );
        }
    }

    /// **真实用例文件必须能被解析**——这是解析器支持面的最终判据。
    #[test]
    fn parses_all_real_e2e_case_files() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/e2e");
        let mut cases = 0;
        let mut asserts = 0;
        for entry in std::fs::read_dir(&root).expect("读取 tests/e2e") {
            let dir = entry.unwrap().path();
            if !dir.is_dir() {
                continue;
            }
            for (name, counter) in [("case.yaml", 0), ("expect/assert.zs.yaml", 1)] {
                let f = dir.join(name);
                if !f.exists() {
                    continue;
                }
                let src = std::fs::read_to_string(&f).unwrap();
                parse(&src).unwrap_or_else(|e| panic!("{} 解析失败：{e}", f.display()));
                if counter == 0 {
                    cases += 1;
                } else {
                    asserts += 1;
                }
            }
        }
        assert!(cases >= 3, "应至少解析 3 个 case.yaml，实际 {cases}");
        assert!(asserts >= 3, "应至少解析 3 个 assert 文件，实际 {asserts}");
    }
}
