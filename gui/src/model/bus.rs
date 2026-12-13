//! 总线（bus）：把一组网打包成一条粗线，成员按 `名字[..]` 约定展开。

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Bus {
    /// 总线名（如 `LED[0..3]` 或 `DATA`）
    pub name: String,
    /// 成员网名（展开后的实际网名，如 LED0/LED1…）
    #[serde(default)]
    pub members: Vec<String>,
    /// 世界坐标折线（渲染成粗线）
    pub points: Vec<(f32, f32)>,
}

impl Bus {
    pub fn new(name: impl Into<String>, a: (f32, f32), b: (f32, f32)) -> Self {
        Self { name: name.into(), members: Vec::new(), points: vec![a, b] }
    }

    /// 展开成员网名：支持 `D[0..3]`、`D[7..0]`、`D[7:0]`、`D[0:7]`、`D[0,2]`；无成员时按名字本身。
    pub fn expand(&self) -> Vec<String> {
        if !self.members.is_empty() {
            return self.members.clone();
        }
        let Some(open) = self.name.find('[') else { return vec![self.name.clone()] };
        let Some(close) = self.name.find(']') else { return vec![self.name.clone()] };
        let base = &self.name[..open];
        let inner = &self.name[open + 1..close];
        if let Some((a, b)) = inner.split_once("..").or_else(|| inner.split_once(':')) {
            if let (Ok(lo), Ok(hi)) = (a.trim().parse::<i32>(), b.trim().parse::<i32>()) {
                if lo <= hi {
                    return (lo..=hi).map(|i| format!("{base}{i}")).collect();
                } else {
                    return (hi..=lo).rev().map(|i| format!("{base}{i}")).collect();
                }
            }
        }
        let members: Vec<String> = inner
            .split(',')
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(|s| format!("{base}{s}"))
            .collect();
        if members.is_empty() { vec![self.name.clone()] } else { members }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expand_range_and_list() {
        let b = Bus::new("D[0..3]", (0.0, 0.0), (10.0, 0.0));
        assert_eq!(b.expand(), vec!["D0", "D1", "D2", "D3"]);
        let b = Bus::new("A[0,2]", (0.0, 0.0), (10.0, 0.0));
        assert_eq!(b.expand(), vec!["A0", "A2"]);
        let b = Bus::new("V33", (0.0, 0.0), (10.0, 0.0));
        assert_eq!(b.expand(), vec!["V33"]);
    }

    #[test]
    fn explicit_members_win() {
        let mut b = Bus::new("D[0..3]", (0.0, 0.0), (10.0, 0.0));
        b.members = vec!["LED_A".into(), "LED_K".into()];
        assert_eq!(b.expand(), vec!["LED_A", "LED_K"]);
    }
}
