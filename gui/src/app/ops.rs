//! 电气编辑操作（纯函数，作用于网表）：脱线 / 改接 / 并网 / 拆网。
//!
//! 所有操作返回是否发生变化；由 `Editor` 负责记录 Undo（before/after 快照）。
//! 这样"引脚级编辑"与 UI 解耦，可单测。

use std::collections::BTreeMap;

type Nets = BTreeMap<String, Vec<String>>;

/// 引脚引用所在网。
#[allow(dead_code)]
pub fn net_of_ref<'a>(nets: &'a Nets, r: &str) -> Option<&'a String> {
    nets.iter().find(|(_, refs)| refs.iter().any(|x| x == r)).map(|(n, _)| n)
}

/// 网的端点引用（起始引脚 / 末端引脚）。
#[allow(dead_code)]
pub fn endpoint_refs(nets: &Nets, net: &str) -> (Option<String>, Option<String>) {
    match nets.get(net) {
        Some(refs) if !refs.is_empty() => (Some(refs[0].clone()), refs.last().cloned()),
        _ => (None, None),
    }
}

/// 从网里移除一个引脚引用；网变空则删网。
pub fn detach_ref(nets: &mut Nets, net: &str, r: &str) -> bool {
    let Some(refs) = nets.get_mut(net) else { return false };
    let before = refs.len();
    refs.retain(|x| x != r);
    if refs.len() == before {
        return false;
    }
    if refs.is_empty() {
        nets.remove(net);
    }
    true
}

/// 改接：网 `net` 里的旧引用换成新引用。
/// 若新引用已在别的网里 → 两网合并（旧网的其余成员并入新网）。
pub fn reattach_ref(nets: &mut Nets, net: &str, old: &str, new: &str) -> bool {
    if old == new {
        return false;
    }
    let Some(refs) = nets.get(net).cloned() else { return false };
    if !refs.iter().any(|x| x == old) {
        return false;
    }
    // 另一网已有 new → 合并到另一网
    let other = nets
        .iter()
        .find(|(n, rs)| n.as_str() != net && rs.iter().any(|x| x == new))
        .map(|(n, _)| n.clone());
    if let Some(other) = other {
        let merged_from = nets.remove(net).unwrap_or_default();
        let target = nets.entry(other).or_default();
        for r in merged_from {
            if r == old {
                continue;
            }
            if !target.contains(&r) {
                target.push(r);
            }
        }
        return true;
    }
    let entry = nets.entry(net.to_string()).or_default();
    for r in entry.iter_mut() {
        if r == old {
            *r = new.to_string();
        }
    }
    entry.dedup();
    true
}

/// 把 `merge` 网并入 `keep` 网（保留 keep 名字）。
#[allow(dead_code)]
pub fn merge_nets(nets: &mut Nets, keep: &str, merge: &str) -> bool {
    if keep == merge {
        return false;
    }
    let Some(from) = nets.remove(merge) else { return false };
    let target = nets.entry(keep.to_string()).or_default();
    for r in from {
        if !target.contains(&r) {
            target.push(r);
        }
    }
    true
}

/// 把某引用从所在网拆出来，单独成新网（自动命名 `Nk`）。
#[allow(dead_code)]
pub fn split_ref(nets: &mut Nets, r: &str) -> Option<String> {
    let net = net_of_ref(nets, r)?.clone();
    detach_ref(nets, &net, r);
    let mut k = 1usize;
    let name = loop {
        let cand = format!("N{k}");
        if !nets.contains_key(&cand) {
            break cand;
        }
        k += 1;
    };
    nets.insert(name.clone(), vec![r.to_string()]);
    Some(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nets() -> Nets {
        let mut n = Nets::new();
        n.insert("V33".into(), vec!["V1.pos".into(), "R1.a".into()]);
        n.insert("LED_A".into(), vec!["R1.b".into(), "D1.anode".into()]);
        n
    }

    #[test]
    fn detach_removes_ref_and_deletes_empty_net() {
        let mut n = nets();
        assert!(detach_ref(&mut n, "LED_A", "R1.b"));
        assert_eq!(n.get("LED_A").unwrap(), &vec!["D1.anode".to_string()]);
        assert!(detach_ref(&mut n, "LED_A", "D1.anode"));
        assert!(!n.contains_key("LED_A"), "空网应删除");
        assert!(!detach_ref(&mut n, "V33", "不存在"));
    }

    #[test]
    fn reattach_replaces_or_merges() {
        // 同网内换引脚
        let mut n = nets();
        assert!(reattach_ref(&mut n, "V33", "V1.pos", "V1.neg"));
        assert_eq!(n.get("V33").unwrap(), &vec!["V1.neg".to_string(), "R1.a".to_string()]);
        // 改接到另一个网已有的引脚 → 合并
        let mut n = nets();
        assert!(reattach_ref(&mut n, "V33", "R1.a", "R1.b"));
        assert!(!n.contains_key("V33"), "旧网应并入新网");
        let merged = n.get("LED_A").unwrap();
        assert!(merged.contains(&"V1.pos".to_string()) && merged.contains(&"R1.b".to_string()));
    }

    #[test]
    fn merge_and_split() {
        let mut n = nets();
        assert!(merge_nets(&mut n, "V33", "LED_A"));
        assert_eq!(n.get("V33").unwrap().len(), 4);
        assert!(!n.contains_key("LED_A"));
        let new = split_ref(&mut n, "R1.b").expect("应拆出新网");
        assert!(n.get(&new).unwrap().contains(&"R1.b".to_string()));
        assert!(!n.get("V33").unwrap().contains(&"R1.b".to_string()));
    }
}
