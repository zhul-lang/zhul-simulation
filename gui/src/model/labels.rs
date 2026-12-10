//! 网络标签（local / global）：命名网、跨页连接（global 同名合并）。

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum LabelKind {
    #[default]
    Local,
    Global,
}

impl LabelKind {
    pub fn is_global(self) -> bool {
        matches!(self, LabelKind::Global)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NetLabel {
    /// 挂接的网名（net 重命名时同步更新）
    pub net: String,
    /// 标签文本（local 显示用；global 用作文本同名跨页连接）
    pub text: String,
    pub kind: LabelKind,
    /// 世界坐标（标签锚点）
    pub x: f32,
    pub y: f32,
}

/// 全局标签跨页合并：同名 global 标签把各自挂的网并成一个网（网名 = 标签文本）。
///
/// local 标签不参与合并。返回合并后的网表（供导出/连通性使用，不修改原场景）。
pub fn merge_global(nets: &BTreeMap<String, Vec<String>>, labels: &[NetLabel]) -> BTreeMap<String, Vec<String>> {
    let mut out = nets.clone();
    let mut groups: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for l in labels.iter().filter(|l| l.kind.is_global()) {
        let members = groups.entry(l.text.clone()).or_default();
        if !members.contains(&l.net) {
            members.push(l.net.clone());
        }
    }
    for (text, members) in groups {
        let mut merged: Vec<String> = out.get(&text).cloned().unwrap_or_default();
        for m in members {
            if m == text {
                continue;
            }
            if let Some(refs) = out.remove(&m) {
                for r in refs {
                    if !merged.contains(&r) {
                        merged.push(r);
                    }
                }
            }
        }
        if !merged.is_empty() {
            out.insert(text, merged);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nets() -> BTreeMap<String, Vec<String>> {
        let mut n = BTreeMap::new();
        n.insert("N1".into(), vec!["R1.a".into(), "R2.a".into()]);
        n.insert("N2".into(), vec!["R3.a".into(), "R4.a".into()]);
        n
    }

    #[test]
    fn local_labels_do_not_merge() {
        let labels = vec![
            NetLabel { net: "N1".into(), text: "A".into(), kind: LabelKind::Local, x: 0.0, y: 0.0 },
            NetLabel { net: "N2".into(), text: "B".into(), kind: LabelKind::Local, x: 0.0, y: 0.0 },
        ];
        let merged = merge_global(&nets(), &labels);
        assert_eq!(merged.len(), 2);
    }

    #[test]
    fn global_labels_merge_same_name() {
        // N1、N2 各挂一个文本相同的 global 标签 "GND" → 合并到 GND
        let labels = vec![
            NetLabel { net: "N1".into(), text: "GND".into(), kind: LabelKind::Global, x: 0.0, y: 0.0 },
            NetLabel { net: "N2".into(), text: "GND".into(), kind: LabelKind::Global, x: 0.0, y: 0.0 },
        ];
        let merged = merge_global(&nets(), &labels);
        assert_eq!(merged.get("GND").map(|v| v.len()).unwrap_or(0), 4, "{merged:?}");
        assert!(!merged.contains_key("N1") && !merged.contains_key("N2"));
    }
}
