//! 查找（位号 / 元件 id / 网名 / 总线 / 标签 / 引脚）：纯函数，返回可点击结果。
//!
//! 引脚查找只在查询含 `.` 时启用（如 `R1.a`、`u1.p3`），避免普通查询被大量引脚淹没；
//! 候选引脚 = 网表里出现的全部引用 + 调用方额外传入的引用（悬空引脚，需要器件库才能列出）。

use std::collections::BTreeSet;

use crate::model::Scene;

#[derive(Debug, Clone, PartialEq)]
pub enum MatchKind {
    Element(usize),
    Net(String),
    Bus(usize),
    Label(usize),
    /// 引脚引用 `"元件.引脚"`（悬空引脚也可查到）
    Pin(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Match {
    pub kind: MatchKind,
    /// 显示文本（"R1 · resistor" / "V33"）
    pub label: String,
}

/// 子串匹配（不区分大小写）：先元件（位号/component），再网名；结果去重、限 20 条。
/// 等价于 [`find_with_pins`] 不传额外引脚（只能查到已连入网的引脚）。
/// 编辑器运行时统一走 `find_with_pins`（需要悬空引脚候选），本函数只作为测试便捷入口保留。
#[cfg(test)]
pub fn find(scene: &Scene, query: &str) -> Vec<Match> {
    find_with_pins(scene, query, &[])
}

/// 完整查找：`extra_pins` 是网表之外的候选引脚引用（通常是全部符号引脚，用于查悬空引脚）。
///
/// 顺序：元件 → 网 → 总线 → 标签 → 引脚；引脚结果的显示文本带所属网（悬空显示"悬空"）。
pub fn find_with_pins(scene: &Scene, query: &str, extra_pins: &[String]) -> Vec<Match> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    for (i, el) in scene.elements.iter().enumerate() {
        let hay = format!("{} {} {}", el.id, el.component, el.symbol).to_ascii_lowercase();
        if hay.contains(&q) && seen.insert(format!("E:{i}")) {
            out.push(Match { kind: MatchKind::Element(i), label: format!("{} · {}", el.id, el.component) });
        }
    }
    for name in scene.nets.keys() {
        if name.to_ascii_lowercase().contains(&q) && seen.insert(format!("N:{name}")) {
            out.push(Match { kind: MatchKind::Net(name.clone()), label: name.clone() });
        }
    }
    for (i, b) in scene.buses.iter().enumerate() {
        if b.name.to_ascii_lowercase().contains(&q) && seen.insert(format!("B:{i}")) {
            out.push(Match { kind: MatchKind::Bus(i), label: format!("⧉ {}", b.name) });
        }
    }
    for (i, l) in scene.net_labels.iter().enumerate() {
        if l.text.to_ascii_lowercase().contains(&q) && seen.insert(format!("L:{i}")) {
            out.push(Match { kind: MatchKind::Label(i), label: format!("◈ {}", l.text) });
        }
    }
    // 引脚：查询含 "." 才启用。候选 = 网表引用（带网名）∪ extra_pins（悬空），按引用名去重。
    if q.contains('.') {
        let mut cands: std::collections::BTreeMap<&str, Option<&str>> = std::collections::BTreeMap::new();
        for (net, refs) in &scene.nets {
            for r in refs {
                cands.entry(r.as_str()).or_insert(Some(net.as_str()));
            }
        }
        for r in extra_pins {
            cands.entry(r.as_str()).or_insert(None);
        }
        for (r, net) in cands {
            if r.to_ascii_lowercase().contains(&q) && seen.insert(format!("P:{r}")) {
                let tail = net.map(|n| format!("→ {n}")).unwrap_or_else(|| "悬空".to_string());
                out.push(Match { kind: MatchKind::Pin(r.to_string()), label: format!("⊙ {r} {tail}") });
            }
        }
    }
    out.truncate(20);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Element, Scene, Sheet};

    fn scene() -> Scene {
        let el = Element {
            id: "R1".into(),
            component: "resistor".into(),
            symbol: "resistor.iec".into(),
            x: 0.0,
            y: 0.0,
            rotation: 0,
            mirror: false,
            pins: Default::default(),
            params: Default::default(),
            pin_drives: Default::default(),
            firmware: None,
            footprint: None,
            lcsc: None,
        };
        let mut scene = Scene {
            format: "zsch/1".into(),
            sheet: Sheet { w: 100.0, h: 100.0, grid: 20.0, symbol_scale: None },
            elements: vec![el],
            nets: Default::default(),
            values: Default::default(),
            io_v: None,
            net_routes: Default::default(),
            wire_45: Default::default(),
            net_trunks: Default::default(),
            net_labels: Default::default(),
            buses: Default::default(),
            subsheets: Default::default(),
            sim_duration_ms: None,
            sim_step_us: None,
            no_connects: std::collections::BTreeSet::new(),
            title_block: None,
            modules: Vec::new(),
            page_name: "主图".into(),
            extra_pages: Vec::new(),
            label_nets: Default::default(),
            net_port_pos: Default::default(),
            net_label_pos: Default::default(),
            texts: Default::default(),
        };
        scene.nets.insert("V33".into(), vec!["R1.a".into()]);
        scene
    }

    #[test]
    fn find_by_element_id_and_net() {
        let s = scene();
        let r = find(&s, "r1");
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].kind, MatchKind::Element(0));
        let v = find(&s, "v3");
        assert_eq!(v[0].kind, MatchKind::Net("V33".into()));
        assert!(find(&s, "zzz").is_empty());
        assert!(find(&s, "  ").is_empty());
    }

    #[test]
    fn find_pin_by_dotted_ref_with_net_or_dangling() {
        let s = scene();
        // 已连网的引脚：显示所属网
        let r = find(&s, "r1.a");
        assert_eq!(r.len(), 1, "{r:?}");
        assert_eq!(r[0].kind, MatchKind::Pin("R1.a".into()));
        assert!(r[0].label.contains("V33"), "{r:?}");
        // 悬空引脚：只有调用方传入才能查到，显示"悬空"
        assert!(find(&s, "r1.b").is_empty());
        let r = find_with_pins(&s, "r1.b", &["R1.a".into(), "R1.b".into()]);
        assert_eq!(r.iter().map(|m| m.kind.clone()).collect::<Vec<_>>(), vec![MatchKind::Pin("R1.b".into())]);
        assert!(r[0].label.contains("悬空"));
    }

    #[test]
    fn pin_search_requires_a_dot() {
        // 不含 "." 的查询不列引脚（"r1" 只命中元件本身）
        let r = find_with_pins(&scene(), "r1", &["R1.a".into(), "R1.b".into()]);
        assert!(r.iter().all(|m| !matches!(m.kind, MatchKind::Pin(_))), "{r:?}");
    }
}
