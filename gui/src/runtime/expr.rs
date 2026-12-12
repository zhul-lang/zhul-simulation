//! L1 进程内编译表达式引擎：加载组件包时一次解析为紧凑 AST，仿真步进期零字符串解析。

use std::collections::BTreeMap;

/// 表达式求值上下文（单步内只读引用，零堆分配）。
pub struct EvalCtx<'a> {
    pub pins: &'a BTreeMap<String, f64>,
    pub params: &'a BTreeMap<String, f64>,
    pub controls: &'a BTreeMap<String, f64>,
    pub state: &'a BTreeMap<String, f64>,
    pub t_ms: f64,
}

#[derive(Debug, Clone)]
pub enum Expr {
    Num(f64),
    TimeMs,
    Pin(String),
    High(String),
    Low(String),
    Param(String),
    Ctrl(String),
    State(String),
    Neg(Box<Expr>),
    Not(Box<Expr>),
    Bin(BinOp, Box<Expr>, Box<Expr>),
    Ternary(Box<Expr>, Box<Expr>, Box<Expr>),
    Call(String, Vec<Expr>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Gt,
    Lt,
    Ge,
    Le,
    Eq,
    Ne,
    And,
    Or,
}

impl Expr {
    pub fn parse(src: &str) -> Result<Self, String> {
        let toks = tokenize(src)?;
        let mut p = Parser { toks: &toks, pos: 0 };
        let e = p.parse_ternary()?;
        if p.pos < p.toks.len() {
            return Err(format!("多余词元: {:?}", p.toks[p.pos]));
        }
        Ok(e)
    }

    pub fn eval(&self, ctx: &EvalCtx<'_>) -> f64 {
        match self {
            Expr::Num(n) => *n,
            Expr::TimeMs => ctx.t_ms,
            Expr::Pin(k) => ctx.pins.get(k).copied().unwrap_or(0.0),
            Expr::High(k) => {
                if ctx.pins.get(k).copied().unwrap_or(0.0) > 1.65 {
                    1.0
                } else {
                    0.0
                }
            }
            Expr::Low(k) => {
                if ctx.pins.get(k).copied().unwrap_or(0.0) <= 0.8 {
                    1.0
                } else {
                    0.0
                }
            }
            Expr::Param(k) => ctx.params.get(k).copied().unwrap_or(0.0),
            Expr::Ctrl(k) => ctx.controls.get(k).copied().unwrap_or(0.0),
            Expr::State(k) => ctx.state.get(k).copied().unwrap_or(0.0),
            Expr::Neg(a) => -a.eval(ctx),
            Expr::Not(a) => {
                if a.eval(ctx).abs() < 1e-9 {
                    1.0
                } else {
                    0.0
                }
            }
            Expr::Bin(op, a, b) => {
                let l = a.eval(ctx);
                match op {
                    BinOp::And => {
                        if l.abs() < 1e-9 {
                            return 0.0;
                        }
                        return if b.eval(ctx).abs() >= 1e-9 { 1.0 } else { 0.0 };
                    }
                    BinOp::Or => {
                        if l.abs() >= 1e-9 {
                            return 1.0;
                        }
                        return if b.eval(ctx).abs() >= 1e-9 { 1.0 } else { 0.0 };
                    }
                    _ => {}
                }
                let r = b.eval(ctx);
                match op {
                    BinOp::Add => l + r,
                    BinOp::Sub => l - r,
                    BinOp::Mul => l * r,
                    BinOp::Div => {
                        if r.abs() < 1e-12 {
                            0.0
                        } else {
                            l / r
                        }
                    }
                    BinOp::Rem => {
                        if r.abs() < 1e-12 {
                            0.0
                        } else {
                            l % r
                        }
                    }
                    BinOp::Gt => if l > r { 1.0 } else { 0.0 },
                    BinOp::Lt => if l < r { 1.0 } else { 0.0 },
                    BinOp::Ge => if l >= r { 1.0 } else { 0.0 },
                    BinOp::Le => if l <= r { 1.0 } else { 0.0 },
                    BinOp::Eq => if (l - r).abs() < 1e-6 { 1.0 } else { 0.0 },
                    BinOp::Ne => if (l - r).abs() >= 1e-6 { 1.0 } else { 0.0 },
                    BinOp::And | BinOp::Or => unreachable!(),
                }
            }
            Expr::Ternary(c, t, f) => {
                if c.eval(ctx).abs() >= 1e-9 {
                    t.eval(ctx)
                } else {
                    f.eval(ctx)
                }
            }
            Expr::Call(name, args) => {
                let v = |i: usize| args.get(i).map(|e| e.eval(ctx)).unwrap_or(0.0);
                match name.as_str() {
                    "clamp" => v(0).clamp(v(1), v(2)),
                    "min" => v(0).min(v(1)),
                    "max" => v(0).max(v(1)),
                    "abs" => v(0).abs(),
                    "floor" => v(0).floor(),
                    "round" => v(0).round(),
                    "sin" => v(0).sin(),
                    "cos" => v(0).cos(),
                    _ => 0.0,
                }
            }
        }
    }
}

/// 渲染带 `{expr:.2f}` 占位符的实时文本模板。
pub fn format_template(tpl: &str, ctx: &EvalCtx<'_>) -> String {
    let mut out = String::with_capacity(tpl.len() + 12);
    let mut rest = tpl;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else {
            out.push('{');
            rest = after;
            continue;
        };
        let inside = &after[..close];
        let (expr_str, fmt) = match inside.split_once(':') {
            Some((e, f)) => (e.trim(), Some(f.trim())),
            None => (inside.trim(), None),
        };
        let val = Expr::parse(expr_str).map(|e| e.eval(ctx)).unwrap_or(0.0);
        match fmt {
            Some(".0f") => out.push_str(&format!("{val:.0}")),
            Some(".1f") => out.push_str(&format!("{val:.1}")),
            Some(".2f") => out.push_str(&format!("{val:.2}")),
            Some(".3f") => out.push_str(&format!("{val:.3}")),
            _ => {
                if (val - val.round()).abs() < 1e-6 {
                    out.push_str(&format!("{val:.0}"));
                } else {
                    out.push_str(&format!("{val:.2}"));
                }
            }
        }
        rest = &after[close + 1..];
    }
    out.push_str(rest);
    out
}

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Num(f64),
    Ident(String),
    Str(String),
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Gt,
    Lt,
    Ge,
    Le,
    EqEq,
    NotEq,
    AndAnd,
    OrOr,
    Bang,
    Question,
    Colon,
    LParen,
    RParen,
    Comma,
}

fn tokenize(s: &str) -> Result<Vec<Tok>, String> {
    let bytes = s.as_bytes();
    let mut i = 0;
    let mut out = Vec::new();
    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if b.is_ascii_digit() || (b == b'.' && i + 1 < bytes.len() && bytes[i + 1].is_ascii_digit()) {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'.') {
                i += 1;
            }
            let n: f64 = s[start..i].parse().map_err(|_| format!("无效数字: {}", &s[start..i]))?;
            out.push(Tok::Num(n));
            continue;
        }
        if b == b'\'' || b == b'"' {
            let q = b;
            i += 1;
            let start = i;
            while i < bytes.len() && bytes[i] != q {
                i += 1;
            }
            out.push(Tok::Str(s[start..i].to_string()));
            if i < bytes.len() {
                i += 1;
            }
            continue;
        }
        if b.is_ascii_alphabetic() || b == b'_' {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            out.push(Tok::Ident(s[start..i].to_string()));
            continue;
        }
        let two = if i + 1 < bytes.len() { &s[i..i + 2] } else { "" };
        match two {
            ">=" => { out.push(Tok::Ge); i += 2; continue; }
            "<=" => { out.push(Tok::Le); i += 2; continue; }
            "==" => { out.push(Tok::EqEq); i += 2; continue; }
            "!=" => { out.push(Tok::NotEq); i += 2; continue; }
            "&&" => { out.push(Tok::AndAnd); i += 2; continue; }
            "||" => { out.push(Tok::OrOr); i += 2; continue; }
            _ => {}
        }
        match b {
            b'+' => out.push(Tok::Plus),
            b'-' => out.push(Tok::Minus),
            b'*' => out.push(Tok::Star),
            b'/' => out.push(Tok::Slash),
            b'%' => out.push(Tok::Percent),
            b'>' => out.push(Tok::Gt),
            b'<' => out.push(Tok::Lt),
            b'!' => out.push(Tok::Bang),
            b'?' => out.push(Tok::Question),
            b':' => out.push(Tok::Colon),
            b'(' => out.push(Tok::LParen),
            b')' => out.push(Tok::RParen),
            b',' => out.push(Tok::Comma),
            _ => return Err(format!("未知字符: {}", b as char)),
        }
        i += 1;
    }
    Ok(out)
}

struct Parser<'a> {
    toks: &'a [Tok],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos)
    }
    fn next(&mut self) -> Option<Tok> {
        let t = self.toks.get(self.pos).cloned();
        if t.is_some() {
            self.pos += 1;
        }
        t
    }
    fn parse_ternary(&mut self) -> Result<Expr, String> {
        let cond = self.parse_or()?;
        if self.peek() == Some(&Tok::Question) {
            self.next();
            let t = self.parse_ternary()?;
            if self.next() != Some(Tok::Colon) {
                return Err("三元表达式缺少 ':'".into());
            }
            let f = self.parse_ternary()?;
            Ok(Expr::Ternary(Box::new(cond), Box::new(t), Box::new(f)))
        } else {
            Ok(cond)
        }
    }
    fn parse_or(&mut self) -> Result<Expr, String> {
        let mut lhs = self.parse_and()?;
        while self.peek() == Some(&Tok::OrOr) {
            self.next();
            lhs = Expr::Bin(BinOp::Or, Box::new(lhs), Box::new(self.parse_and()?));
        }
        Ok(lhs)
    }
    fn parse_and(&mut self) -> Result<Expr, String> {
        let mut lhs = self.parse_cmp()?;
        while self.peek() == Some(&Tok::AndAnd) {
            self.next();
            lhs = Expr::Bin(BinOp::And, Box::new(lhs), Box::new(self.parse_cmp()?));
        }
        Ok(lhs)
    }
    fn parse_cmp(&mut self) -> Result<Expr, String> {
        let mut lhs = self.parse_add()?;
        loop {
            let op = match self.peek() {
                Some(Tok::Gt) => BinOp::Gt,
                Some(Tok::Lt) => BinOp::Lt,
                Some(Tok::Ge) => BinOp::Ge,
                Some(Tok::Le) => BinOp::Le,
                Some(Tok::EqEq) => BinOp::Eq,
                Some(Tok::NotEq) => BinOp::Ne,
                _ => break,
            };
            self.next();
            lhs = Expr::Bin(op, Box::new(lhs), Box::new(self.parse_add()?));
        }
        Ok(lhs)
    }
    fn parse_add(&mut self) -> Result<Expr, String> {
        let mut lhs = self.parse_mul()?;
        loop {
            let op = match self.peek() {
                Some(Tok::Plus) => BinOp::Add,
                Some(Tok::Minus) => BinOp::Sub,
                _ => break,
            };
            self.next();
            lhs = Expr::Bin(op, Box::new(lhs), Box::new(self.parse_mul()?));
        }
        Ok(lhs)
    }
    fn parse_mul(&mut self) -> Result<Expr, String> {
        let mut lhs = self.parse_unary()?;
        loop {
            let op = match self.peek() {
                Some(Tok::Star) => BinOp::Mul,
                Some(Tok::Slash) => BinOp::Div,
                Some(Tok::Percent) => BinOp::Rem,
                _ => break,
            };
            self.next();
            lhs = Expr::Bin(op, Box::new(lhs), Box::new(self.parse_unary()?));
        }
        Ok(lhs)
    }
    fn parse_unary(&mut self) -> Result<Expr, String> {
        match self.peek() {
            Some(Tok::Minus) => {
                self.next();
                Ok(Expr::Neg(Box::new(self.parse_unary()?)))
            }
            Some(Tok::Bang) => {
                self.next();
                Ok(Expr::Not(Box::new(self.parse_unary()?)))
            }
            _ => self.parse_primary(),
        }
    }
    fn parse_primary(&mut self) -> Result<Expr, String> {
        match self.next() {
            Some(Tok::Num(n)) => Ok(Expr::Num(n)),
            Some(Tok::LParen) => {
                let e = self.parse_ternary()?;
                if self.next() != Some(Tok::RParen) {
                    return Err("缺少 ')'".into());
                }
                Ok(e)
            }
            Some(Tok::Ident(name)) => {
                if self.peek() == Some(&Tok::LParen) {
                    self.next();
                    // 单字符串参数快捷函数：pin('a') / high('a') / low('a') / param('k') / ctrl('k') / state('k')
                    if matches!(name.as_str(), "pin" | "high" | "low" | "param" | "ctrl" | "state") {
                        let key = match self.next() {
                            Some(Tok::Str(s)) | Some(Tok::Ident(s)) => s,
                            other => return Err(format!("{name}() 需要引脚/键名，收到 {other:?}")),
                        };
                        if self.next() != Some(Tok::RParen) {
                            return Err(format!("{name}() 缺少 ')'"));
                        }
                        return Ok(match name.as_str() {
                            "pin" => Expr::Pin(key),
                            "high" => Expr::High(key),
                            "low" => Expr::Low(key),
                            "param" => Expr::Param(key),
                            "ctrl" => Expr::Ctrl(key),
                            _ => Expr::State(key),
                        });
                    }
                    let mut args = Vec::new();
                    if self.peek() != Some(&Tok::RParen) {
                        loop {
                            args.push(self.parse_ternary()?);
                            if self.peek() == Some(&Tok::Comma) {
                                self.next();
                            } else {
                                break;
                            }
                        }
                    }
                    if self.next() != Some(Tok::RParen) {
                        return Err(format!("{name}() 缺少 ')'"));
                    }
                    Ok(Expr::Call(name, args))
                } else {
                    match name.as_str() {
                        "t_ms" => Ok(Expr::TimeMs),
                        "true" => Ok(Expr::Num(1.0)),
                        "false" => Ok(Expr::Num(0.0)),
                        "NaN" | "highz" => Ok(Expr::Num(f64::NAN)),
                        other => Ok(Expr::Pin(other.to_string())),
                    }
                }
            }
            other => Err(format!("意外词元: {other:?}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expr_eval_logic_divider_and_template() {
        let mut pins = BTreeMap::new();
        pins.insert("vin".into(), 5.0);
        pins.insert("a".into(), 3.3);
        pins.insert("b".into(), 0.0);
        let mut params = BTreeMap::new();
        params.insert("vout_v".into(), 3.3);
        let mut controls = BTreeMap::new();
        controls.insert("wiper".into(), 0.5);
        let state = BTreeMap::new();
        let ctx = EvalCtx { pins: &pins, params: &params, controls: &controls, state: &state, t_ms: 120.0 };

        let e1 = Expr::parse("pin('vin') >= 4.0 ? param('vout_v') : 0.0").unwrap();
        assert!((e1.eval(&ctx) - 3.3).abs() < 1e-6);

        let e2 = Expr::parse("pin('b') + (pin('a') - pin('b')) * ctrl('wiper')").unwrap();
        assert!((e2.eval(&ctx) - 1.65).abs() < 1e-6);

        let e3 = Expr::parse("!(high('vin') && high('b')) ? 3.3 : 0.0").unwrap();
        assert!((e3.eval(&ctx) - 3.3).abs() < 1e-6);

        assert_eq!(format_template("{pin('vin'):.2f}V", &ctx), "5.00V");
    }
}
