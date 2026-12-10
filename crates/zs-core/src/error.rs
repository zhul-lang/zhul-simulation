//! 故障模型：所有失败都带**具体原因**与**对应诊断码**。
//!
//! 设计依据：[`docs/03-执行内核与镜像加载.md`](../../../docs/03-执行内核与镜像加载.md)§2.2。
//!
//! 为什么不用 `anyhow` / 裸 `String`：运行时的每一个失败都要能回答三件事——
//! **哪一类**（码）、**在哪里**（地址/文件行）、**怎么办**（建议）。
//! 只给「失败了」的报错会让使用者去猜，而猜错的代价是查错层。

use zs_spec::{Diagnostic, Severity};

/// 故障种类。每一个都对应码表里的一个码（见 `zs_spec::ALL`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FaultKind {
    // ── 1xxx 装载 ──
    ImageNotFound,
    UnsupportedFormat,
    AddressConflict,
    ChecksumMismatch,
    OutOfRange,
    InvalidVectorTable,
    InvalidEntry,
    // ── 1xxx 执行 ──
    Unmapped,
    Peripheral,
    WriteToReadOnly,
    StackOverflow,
    IllegalInstruction,
    UnimplementedInstruction,
    NoExceptionHandler,
    // ── 1xxx 快照 ──
    /// 快照与本次机器不匹配（MCU/时钟/镜像指纹/RAM 长度）。
    SnapshotMismatch,
    // ── 6xxx 时间 ──
    TimeWentBackwards,
    // ── 其它（不属任何已登记码；用于"不该发生"的内部不变量） ──
    Internal,
}

impl FaultKind {
    /// 对应的诊断码。
    pub fn code(self) -> &'static str {
        match self {
            FaultKind::ImageNotFound => "E-Y1001",
            FaultKind::UnsupportedFormat => "E-Y1002",
            FaultKind::AddressConflict => "E-Y1003",
            FaultKind::ChecksumMismatch => "E-Y1004",
            FaultKind::OutOfRange => "E-Y1005",
            FaultKind::InvalidVectorTable => "E-Y1006",
            FaultKind::InvalidEntry => "E-Y1007",
            FaultKind::Unmapped => "E-Y1010",
            FaultKind::Peripheral => "E-Y1011",
            FaultKind::WriteToReadOnly => "E-Y1012",
            FaultKind::StackOverflow => "E-Y1013",
            FaultKind::IllegalInstruction => "E-Y1020",
            FaultKind::UnimplementedInstruction => "E-Y1021",
            FaultKind::NoExceptionHandler => "E-Y1022",
            FaultKind::SnapshotMismatch => "E-Y1301",
            FaultKind::TimeWentBackwards => "E-Y6304",
            FaultKind::Internal => "E-Y0000",
        }
    }
}

/// 一次故障：种类 + 具体报文 + 可选的附加字段。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fault {
    pub kind: FaultKind,
    pub message: String,
    pub fields: Vec<(String, String)>,
}

impl Fault {
    pub fn new(kind: FaultKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            fields: Vec::new(),
        }
    }

    pub fn field(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.fields.push((key.into(), value.into()));
        self
    }

    /// 转成规范侧的诊断。码未登记时 `zs_spec` 会把它标成「未登记」而不是静默接受。
    pub fn to_diagnostic(&self) -> Diagnostic {
        let mut d = Diagnostic::new(self.kind.code(), self.message.clone());
        if self.kind == FaultKind::Internal {
            d.severity = Severity::Error;
            d.hint = Some("这是内部不变量被破坏，属于zhul-simulation缺陷；报文里应带上最小复现".into());
        }
        for (k, v) in &self.fields {
            d = d.field(k.clone(), v.clone());
        }
        d
    }

    pub fn render_text(&self) -> String {
        self.to_diagnostic().render_text()
    }
}

impl std::fmt::Display for Fault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}[{}]: {}",
            zs_spec::Severity::Error.name(),
            self.kind.code(),
            self.message
        )
    }
}

impl std::error::Error for Fault {}

/// `Result` 别名。
pub type Result<T> = std::result::Result<T, Fault>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_maps_to_a_registered_code() {
        // 这条测试是「码表纪律」的自动化部分：故障种类不许映射到未登记的码。
        // 唯一的例外是 Internal，它是内部不变量，不属于任何用户可见语义。
        for kind in [
            FaultKind::ImageNotFound,
            FaultKind::UnsupportedFormat,
            FaultKind::AddressConflict,
            FaultKind::ChecksumMismatch,
            FaultKind::OutOfRange,
            FaultKind::InvalidVectorTable,
            FaultKind::InvalidEntry,
            FaultKind::Unmapped,
            FaultKind::Peripheral,
            FaultKind::WriteToReadOnly,
            FaultKind::StackOverflow,
            FaultKind::IllegalInstruction,
            FaultKind::UnimplementedInstruction,
            FaultKind::NoExceptionHandler,
            FaultKind::TimeWentBackwards,
        ] {
            let code = kind.code();
            assert!(
                zs_spec::lookup(code).is_some(),
                "{:?} 映射到未登记的码 {code}",
                kind
            );
        }
        assert!(zs_spec::lookup(FaultKind::Internal.code()).is_none());
    }

    #[test]
    fn fault_renders_fields() {
        let f = Fault::new(FaultKind::InvalidVectorTable, "向量表非法")
            .field("SP", "0x00000000")
            .field("合法区间", "0x20000000–0x20004FFF");
        let text = f.render_text();
        assert!(text.contains("E-Y1006"));
        assert!(text.contains("合法区间"));
    }
}
