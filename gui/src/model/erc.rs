//! ERC（基础）：悬空引脚 / 单端网 / 未知组件。

use std::collections::BTreeMap;

use crate::model::library::Library;
use crate::model::scene::Scene;
use crate::model::znet::{elem_mapping, is_behavioral_module};
// ── ERC（基础：悬空引脚 / 单端网 / 未知组件）────────────────────────
#[derive(Debug, Clone)]
pub struct Issue {
    pub severity: &'static str,
    pub msg: String,
    /// 关联对象：`ID.pin`（引脚级问题）或 `ID`（元件级问题）；网级问题为 None。
    pub at: Option<String>,
}

impl Issue {
    pub fn key(&self) -> String {
        format!("{}|{}|{}", self.severity, self.at.as_deref().unwrap_or(""), self.msg)
    }
}

pub fn erc(scene: &Scene, lib: &Library) -> Vec<Issue> {
    let mut out = Vec::new();
    // 网表里的节点集合
    let mut nodes_in_nets: BTreeMap<&str, usize> = BTreeMap::new();
    for refs in scene.nets.values() {
        for r in refs {
            *nodes_in_nets.entry(r.as_str()).or_default() += 1;
        }
    }
    // 悬空引脚
    for el in &scene.elements {
        let sym = lib.symbol_for(el);
        for p in &sym.pins {
            let key = format!("{}.{}", el.id, p.id);
            if !nodes_in_nets.contains_key(key.as_str()) {
                out.push(Issue {
                    severity: "warn",
                    msg: format!("{} 的引脚 {} 悬空（未连线）", el.id, p.id),
                    at: Some(format!("{}.{}", el.id, p.id)),
                });
            }
        }
        if !el.component.is_empty()
            && !crate::model::mcu_catalog::is_mcu_component(&el.component)
            && elem_mapping(&el.component).is_none()
            && !is_behavioral_module(&el.component)
            && lib.get(&el.component).is_none()
            && el.component != "push-button"
        {
            out.push(Issue {
                severity: "error",
                msg: format!("{}：组件包 {} 不能导出网表", el.id, el.component),
                at: Some(el.id.clone()),
            });
        }
    }
    // 单端网
    for (name, refs) in &scene.nets {
        // 接地网只有一个端点（另一个是接地符号）是正常的，不报。
        if refs.len() < 2 && !name.to_ascii_uppercase().contains("GND") {
            out.push(Issue { severity: "warn", msg: format!("网 {name} 只有 {} 个端点", refs.len()), at: None });
        }
    }
    // 驱动冲突：同一网里有 ≥2 个 pushpull 驱动（或 high/low 同时存在）
    for (name, refs) in &scene.nets {
        let mut drivers: Vec<(String, String)> = Vec::new();
        for r in refs {
            let Some((id, pin)) = r.split_once('.') else { continue };
            let Some(el) = scene.elements.iter().find(|e| e.id == id) else { continue };
            if let Some(drive) = el.pin_drives.get(pin) {
                if drive.starts_with("pushpull") {
                    drivers.push((r.clone(), drive.clone()));
                }
            }
        }
        if drivers.len() >= 2 {
            let desc: Vec<String> = drivers.iter().map(|(r, d)| format!("{r}({d})")).collect();
            out.push(Issue {
                severity: "error",
                msg: format!("网 {name} 存在多个推挽驱动，可能冲突：{}", desc.join(", ")),
                at: Some(drivers[0].0.clone()),
            });
        } else if drivers.len() == 1 {
            // 单驱动正常；记录为 info? 暂不输出
        }
    }
    // 总线成员网不存在（拼写/展开错误）
    for bus in &scene.buses {
        for m in bus.expand() {
            if !scene.nets.contains_key(&m) {
                out.push(Issue {
                    severity: "warn",
                    msg: format!("总线 {} 的成员网 {m} 不存在", bus.name),
                    at: None,
                });
            }
        }
    }
    // 引用了不存在的元件
    for (name, refs) in &scene.nets {
        for r in refs {
            if let Some((id, _)) = r.split_once('.') {
                if !scene.elements.iter().any(|e| e.id == id) {
                    out.push(Issue {
                        severity: "error",
                        msg: format!("网 {name} 引用了不存在的元件 {id}"),
                        at: Some(id.to_string()),
                    });
                }
            }
        }
    }
    out
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Element, Library, Scene, Sheet};
    use std::path::PathBuf;

    fn lib() -> Library {
        Library::load(&PathBuf::from("../"))
    }

    fn el(id: &str, component: &str, drive: Option<&str>) -> Element {
        let mut pin_drives = BTreeMap::new();
        if let Some(d) = drive {
            pin_drives.insert("P".to_string(), d.to_string());
        }
        Element {
            id: id.into(),
            component: component.into(),
            symbol: "mcu.box".into(),
            x: 0.0,
            y: 0.0,
            rotation: 0,
            mirror: false,
            pins: Default::default(),
            params: Default::default(),
            pin_drives,
            firmware: None,
        }
    }

    fn scene(elements: Vec<Element>, nets: BTreeMap<String, Vec<String>>) -> Scene {
        Scene {
            format: "zsch/1".into(),
            sheet: Sheet { w: 100.0, h: 100.0, grid: 20.0, symbol_scale: None },
            elements,
            nets,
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
            label_nets: Default::default(),
            net_port_pos: Default::default(),
            net_label_pos: Default::default(),
            texts: Default::default(),
        }
    }

    #[test]
    fn detects_pushpull_drive_conflict() {
        let mut nets = BTreeMap::new();
        nets.insert("N1".to_string(), vec!["U1.P".to_string(), "U2.P".to_string()]);
        let s = scene(vec![el("U1", "mcu", Some("pushpull_high")), el("U2", "mcu", Some("pushpull_low"))], nets);
        let issues = erc(&s, &lib());
        assert!(issues.iter().any(|i| i.severity == "error" && i.msg.contains("推挽")), "{issues:?}");
    }

    #[test]
    fn single_driver_is_fine() {
        let mut nets = BTreeMap::new();
        nets.insert("N1".to_string(), vec!["U1.P".to_string(), "R1.a".to_string()]);
        let s = scene(vec![el("U1", "mcu", Some("pushpull_high")), el("R1", "resistor", None)], nets);
        let issues = erc(&s, &lib());
        assert!(!issues.iter().any(|i| i.msg.contains("推挽")), "{issues:?}");
    }

    #[test]
    fn doorbell_schematics_have_zero_erc_errors() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
        let lib = Library::load(&root);
        for rel in [
            "examples/wifi-video-doorbell/door.zsch.json",
            "examples/wifi-video-doorbell/indoor.zsch.json",
        ] {
            let s = Scene::load(&root.join(rel)).expect(rel);
            let errors: Vec<_> = erc(&s, &lib).into_iter().filter(|i| i.severity == "error").collect();
            assert!(errors.is_empty(), "{rel} 不应有 ERC 错误：{errors:#?}");
        }
    }
}
