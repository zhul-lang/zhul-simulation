//! 严格 JSON 子集：只做「网表标准」需要的那部分，**不引外部依赖**（见 `docs/02`）。
//!
//! 为什么自己写而不是复用 YAML：JSON 是标准正文的**权威线路格式**，
//! 必须**严格**——拒绝注释、尾逗号、单引号、`NaN`/`Infinity`、前导零。
//! YAML 太宽容，拿它当 JSON 用会放过一批本该报错的输入，
//! 而"输入少了一个引号却静默按别的东西解析"是最难查的一类问题。
//!
//! 只实现读；写由各模块手写（本仓库的既有约定：字段固定、格式就是契约）。

use std::fmt;

/// JSON 值。
#[derive(Debug, Clone, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

impl Json {
    pub fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Obj(m) => m.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Json::Str(s) => Some(s),
            _ => None,
        }
    }
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Json::Bool(b) => Some(*b),
            _ => None,
        }
    }
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Json::Num(n) => Some(*n),
            _ => None,
        }
    }
    pub fn as_arr(&self) -> Option<&[Json]> {
        match self {
            Json::Arr(a) => Some(a),
            _ => None,
        }
    }
    pub fn as_obj(&self) -> Option<&[(String, Json)]> {
        match self {
            Json::Obj(m) => Some(m),
            _ => None,
        }
    }
    /// 是否为数字且有限（JSON 不允许 `NaN`/`Infinity`，这里再兜一层）。
    pub fn as_finite(&self) -> Option<f64> {
        self.as_f64().filter(|v| v.is_finite())
    }
}

/// 解析错误：带**字节偏移**，方便定位（不是只报"格式错误"）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JsonError {
    pub offset: usize,
    pub message: String,
}

impl fmt::Display for JsonError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "偏移 {}：{}", self.offset, self.message)
    }
}

/// 解析一段 JSON 文本。**严格**：见模块文档。
pub fn parse(src: &str) -> Result<Json, JsonError> {
    let mut p = Parser {
        b: src.as_bytes(),
        i: 0,
    };
    p.skip_ws();
    let v = p.value()?;
    p.skip_ws();
    if p.i != p.b.len() {
        return Err(p.err("JSON 结束后还有多余内容"));
    }
    Ok(v)
}

struct Parser<'a> {
    b: &'a [u8],
    i: usize,
}

impl<'a> Parser<'a> {
    fn err(&self, msg: impl Into<String>) -> JsonError {
        JsonError {
            offset: self.i,
            message: msg.into(),
        }
    }
    fn peek(&self) -> Option<u8> {
        self.b.get(self.i).copied()
    }
    fn bump(&mut self) -> Option<u8> {
        let c = self.peek()?;
        self.i += 1;
        Some(c)
    }
    fn skip_ws(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.i += 1;
        }
    }
    fn expect(&mut self, c: u8) -> Result<(), JsonError> {
        if self.peek() == Some(c) {
            self.i += 1;
            Ok(())
        } else {
            Err(self.err(format!(
                "期望 `{}`，实际 {}",
                c as char,
                match self.peek() {
                    Some(x) => format!("`{}`", x as char),
                    None => "文件结束".to_string(),
                }
            )))
        }
    }

    fn value(&mut self) -> Result<Json, JsonError> {
        match self.peek() {
            None => Err(self.err("意外的文件结束（缺少值）")),
            Some(b'{') => self.object(),
            Some(b'[') => self.array(),
            Some(b'"') => Ok(Json::Str(self.string()?)),
            Some(b't') => self.literal(b"true", Json::Bool(true)),
            Some(b'f') => self.literal(b"false", Json::Bool(false)),
            Some(b'n') => self.literal(b"null", Json::Null),
            Some(c) if c == b'-' || c.is_ascii_digit() => self.number(),
            Some(c) => Err(self.err(format!(
                "非法字符 `{}`（不支持注释/单引号/NaN/Infinity）",
                c as char
            ))),
        }
    }

    fn literal(&mut self, want: &[u8], v: Json) -> Result<Json, JsonError> {
        if self.b.len() >= self.i + want.len() && &self.b[self.i..self.i + want.len()] == want {
            self.i += want.len();
            Ok(v)
        } else {
            Err(self.err("非法字面量"))
        }
    }

    fn object(&mut self) -> Result<Json, JsonError> {
        self.expect(b'{')?;
        let mut out = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.i += 1;
            return Ok(Json::Obj(out));
        }
        loop {
            self.skip_ws();
            if self.peek() != Some(b'"') {
                return Err(self.err("对象的键必须是双引号字符串"));
            }
            let k = self.string()?;
            self.skip_ws();
            self.expect(b':')?;
            self.skip_ws();
            let v = self.value()?;
            if out.iter().any(|(ek, _)| *ek == k) {
                return Err(self.err(format!("对象里有重复的键 `{k}`")));
            }
            out.push((k, v));
            self.skip_ws();
            match self.peek() {
                Some(b',') => {
                    self.i += 1;
                    self.skip_ws();
                    // 严格模式：不允许尾逗号
                    if self.peek() == Some(b'}') {
                        return Err(self.err("对象不允许尾逗号"));
                    }
                }
                Some(b'}') => {
                    self.i += 1;
                    return Ok(Json::Obj(out));
                }
                _ => return Err(self.err("对象里期望 `,` 或 `}`")),
            }
        }
    }

    fn array(&mut self) -> Result<Json, JsonError> {
        self.expect(b'[')?;
        let mut out = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.i += 1;
            return Ok(Json::Arr(out));
        }
        loop {
            self.skip_ws();
            out.push(self.value()?);
            self.skip_ws();
            match self.peek() {
                Some(b',') => {
                    self.i += 1;
                    self.skip_ws();
                    if self.peek() == Some(b']') {
                        return Err(self.err("数组不允许尾逗号"));
                    }
                }
                Some(b']') => {
                    self.i += 1;
                    return Ok(Json::Arr(out));
                }
                _ => return Err(self.err("数组里期望 `,` 或 `]`")),
            }
        }
    }

    fn string(&mut self) -> Result<String, JsonError> {
        self.expect(b'"')?;
        let mut s = String::new();
        loop {
            let c = self.bump().ok_or_else(|| self.err("字符串未闭合"))?;
            match c {
                b'"' => return Ok(s),
                b'\\' => {
                    let e = self.bump().ok_or_else(|| self.err("转义未闭合"))?;
                    match e {
                        b'"' => s.push('"'),
                        b'\\' => s.push('\\'),
                        b'/' => s.push('/'),
                        b'b' => s.push('\u{8}'),
                        b'f' => s.push('\u{c}'),
                        b'n' => s.push('\n'),
                        b'r' => s.push('\r'),
                        b't' => s.push('\t'),
                        b'u' => {
                            let hi = self.hex4()?;
                            // 代理对
                            let cp = if (0xD800..0xDC00).contains(&hi) {
                                if self.peek() == Some(b'\\') {
                                    self.i += 1;
                                    self.expect(b'u')?;
                                    let lo = self.hex4()?;
                                    if !(0xDC00..0xE000).contains(&lo) {
                                        return Err(self.err("非法的 UTF-16 代理对"));
                                    }
                                    0x10000 + ((hi - 0xD800) << 10) + (lo - 0xDC00)
                                } else {
                                    return Err(self.err("缺少 UTF-16 低位代理"));
                                }
                            } else {
                                hi
                            };
                            s.push(char::from_u32(cp).ok_or_else(|| self.err("非法码点"))?);
                        }
                        _ => return Err(self.err("非法转义")),
                    }
                }
                c if c < 0x20 => return Err(self.err("字符串里不允许裸控制字符（要用 \\u 转义）")),
                c => {
                    // UTF-8 多字节：把原始字节拼回去
                    let start = self.i - 1;
                    let len = utf8_len(c);
                    if self.i + len - 1 > self.b.len() {
                        return Err(self.err("截断的 UTF-8 序列"));
                    }
                    let sl = std::str::from_utf8(&self.b[start..start + len])
                        .map_err(|_| self.err("非法 UTF-8"))?;
                    s.push_str(sl);
                    self.i = start + len;
                }
            }
        }
    }

    fn hex4(&mut self) -> Result<u32, JsonError> {
        let mut v = 0u32;
        for _ in 0..4 {
            let c = self.bump().ok_or_else(|| self.err("\\u 转义不完整"))?;
            let d = (c as char)
                .to_digit(16)
                .ok_or_else(|| self.err("\\u 转义里有非十六进制字符"))?;
            v = v * 16 + d;
        }
        Ok(v)
    }

    fn number(&mut self) -> Result<Json, JsonError> {
        let start = self.i;
        if self.peek() == Some(b'-') {
            self.i += 1;
        }
        // 整数部分：严格禁止前导零
        match self.peek() {
            Some(b'0') => {
                self.i += 1;
                if matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
                    return Err(self.err("数字不允许前导零"));
                }
            }
            Some(c) if c.is_ascii_digit() => {
                while matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
                    self.i += 1;
                }
            }
            _ => return Err(self.err("数字缺少整数部分")),
        }
        if self.peek() == Some(b'.') {
            self.i += 1;
            if !matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
                return Err(self.err("小数点后必须有数字"));
            }
            while matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
                self.i += 1;
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.i += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.i += 1;
            }
            if !matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
                return Err(self.err("指数部分必须有数字"));
            }
            while matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
                self.i += 1;
            }
        }
        let text = std::str::from_utf8(&self.b[start..self.i]).unwrap_or("");
        let v: f64 = text.parse().map_err(|_| self.err("数字无法解析"))?;
        if !v.is_finite() {
            return Err(self.err("数字超出可表示范围"));
        }
        Ok(Json::Num(v))
    }
}

fn utf8_len(first: u8) -> usize {
    if first < 0x80 {
        1
    } else if first >> 5 == 0b110 {
        2
    } else if first >> 4 == 0b1110 {
        3
    } else {
        4
    }
}

/// 把一个 `f64` 写成 JSON 数字：**最短往返**、无 `-0`、拒绝非有限值。
///
/// 确定性要求：同一个 `f64` 在任何平台上必须得到同一串文本，
/// 否则"同输入 → 同字节 trace"在跨平台时会破（见 `docs/22`）。
pub fn num_to_json(v: f64) -> String {
    if !v.is_finite() {
        // 到这一步说明求解器出了问题；宁可写一个显式的非法标记也别写 NaN
        return "null".to_string();
    }
    let v = if v == 0.0 { 0.0 } else { v }; // 归一化 -0
                                            // Rust 的 `{}` 对 f64 就是最短往返表示
    format!("{v}")
}

/// JSON 字符串转义（最小集，与本仓库其它模块同口径）。
pub fn str_to_json(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_basic_values() {
        assert_eq!(parse("null").unwrap(), Json::Null);
        assert_eq!(parse("true").unwrap(), Json::Bool(true));
        assert_eq!(parse(" -12.5e2 ").unwrap(), Json::Num(-1250.0));
        assert_eq!(parse(r#""a\\b""#).unwrap(), Json::Str("a\\b".into()));
        let v = parse(r#"{"a":[1,2],"b":{"c":null}}"#).unwrap();
        assert_eq!(v.get("a").and_then(|x| x.as_arr()).unwrap().len(), 2);
        assert_eq!(v.get("b").and_then(|x| x.get("c")), Some(&Json::Null));
    }

    #[test]
    fn rejects_what_json_forbids() {
        // 注释
        assert!(parse("{/*x*/}").is_err());
        // 尾逗号
        assert!(parse("[1,]").is_err());
        assert!(parse(r#"{"a":1,}"#).is_err());
        // 单引号
        assert!(parse("'a'").is_err());
        // NaN / Infinity 不是 JSON
        assert!(parse("NaN").is_err());
        assert!(parse("Infinity").is_err());
        // 前导零
        assert!(parse("01").is_err());
        // 重复键
        assert!(parse(r#"{"a":1,"a":2}"#).is_err());
        // 结尾多内容
        assert!(parse("{} {}").is_err());
        // 字符串未闭合
        assert!(parse(r#""abc"#).is_err());
    }

    #[test]
    fn number_output_is_canonical() {
        assert_eq!(num_to_json(1.65), "1.65");
        assert_eq!(num_to_json(-0.0), "0"); // 归一化 -0
        assert_eq!(num_to_json(1000.0), "1000");
        assert_eq!(num_to_json(f64::NAN), "null"); // 绝不写出 NaN
                                                   // 最短往返：解析回来必须完全相等
        for v in [1.65, -1.65e-3, 1e-12, 123_456.789, 3.3] {
            let s = num_to_json(v);
            assert_eq!(
                parse(&s).unwrap().as_f64().unwrap(),
                v,
                "往返不一致：{v} → {s}"
            );
        }
    }

    #[test]
    fn parses_utf8_strings() {
        let v = parse(r#""电感 1mH""#).unwrap();
        assert_eq!(v.as_str(), Some("电感 1mH"));
        let v = parse(r#""\u7535\u611f""#).unwrap();
        assert_eq!(v.as_str(), Some("电感"));
    }
}
