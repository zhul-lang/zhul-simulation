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
            if !nodes_in_nets.contains_key(key.as_str()) && !scene.no_connects.contains(&key) {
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
    // 子图端口校验：端口未绑定网络或绑定网络不存在
    for sub in &scene.subsheets {
        for p in &sub.ports {
            if p.net.trim().is_empty() {
                out.push(Issue {
                    severity: "warn",
                    msg: format!("子图 {} 的端口 {} 未绑定父图网络", sub.id, p.name),
                    at: Some(sub.id.clone()),
                });
            } else if !scene.nets.contains_key(&p.net) {
                out.push(Issue {
                    severity: "warn",
                    msg: format!("子图 {} 的端口 {} 绑定了不存在的网络 {}", sub.id, p.name, p.net),
                    at: Some(sub.id.clone()),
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
    // ── 语义级硬件审图（Smart Circuit Lint）────────────────────────────
    let elem_by_id: BTreeMap<&str, &crate::model::scene::Element> =
        scene.elements.iter().map(|e| (e.id.as_str(), e)).collect();

    // 1) I²C 总线上拉电阻检查
    for (name, refs) in &scene.nets {
        let up = name.to_ascii_uppercase();
        let is_i2c = up == "SDA" || up == "SCL" || up.ends_with("_SDA") || up.ends_with("_SCL") || up.starts_with("I2C_");
        if is_i2c && refs.len() >= 2 {
            let has_resistor = refs.iter().any(|r| {
                r.split_once('.')
                    .and_then(|(id, _)| elem_by_id.get(id))
                    .map(|e| e.component == "resistor")
                    .unwrap_or(false)
            });
            if !has_resistor {
                out.push(Issue {
                    severity: "warn",
                    msg: format!("I²C 网络 {name} 缺少上拉电阻"),
                    at: refs.first().cloned(),
                });
            }
        }
    }

    // 2) 感性负载续流二极管检查
    for el in &scene.elements {
        if matches!(el.component.as_str(), "relay-5v" | "solenoid-lock") {
            let coil_nets: Vec<&String> = el
                .pins
                .iter()
                .filter(|(p, _)| matches!(p.as_str(), "coil_p" | "coil_n" | "pos" | "neg" | "a" | "b"))
                .map(|(_, n)| n)
                .collect();
            let has_flyback = coil_nets.iter().any(|net| {
                scene.nets.get(*net).map(|refs| {
                    refs.iter().any(|r| {
                        r.split_once('.')
                            .and_then(|(id, _)| elem_by_id.get(id))
                            .map(|e| matches!(e.component.as_str(), "diode" | "schottky-diode" | "zener-diode"))
                            .unwrap_or(false)
                    })
                }).unwrap_or(false)
            });
            if !coil_nets.is_empty() && !has_flyback {
                out.push(Issue {
                    severity: "warn",
                    msg: format!("感性负载 {} 缺少续流保护二极管", el.id),
                    at: Some(el.id.clone()),
                });
            }
        }
    }

    // 3) 3.3V 器件误接高压电源网（5V / 12V）跨压防烧检测
    for el in &scene.elements {
        let is_3v3_only = matches!(
            el.component.as_str(),
            "mcu.esp32s3" | "mcu.esp32c3" | "mcu.esp8266" | "mcu.stm32f103c8t6" | "mcu.stm32f407vet6"
                | "mcu.stm32h743vit6" | "mcu.stm32g030f6p6" | "mcu.rp2040" | "mcu.nrf52840"
                | "mcu.gd32f103c8t6" | "mcu.ch32v307vct6" | "rc522" | "ov2640" | "inmp441" | "bmp280"
        );
        if !is_3v3_only {
            continue;
        }
        for (pin, net) in &el.pins {
            let pu = pin.to_ascii_uppercase();
            if matches!(pu.as_str(), "3V3" | "VDD" | "VCC") {
                let nu = net.to_ascii_uppercase();
                let is_high_v = nu == "V5" || nu == "5V" || nu == "V5_RAW" || nu == "V12" || nu == "12V" || nu == "V24";
                if is_high_v {
                    out.push(Issue {
                        severity: "error",
                        msg: format!("过压风险：{}.{} (3.3V) 误接到高压网 {net}", el.id, pin),
                        at: Some(format!("{}.{}", el.id, pin)),
                    });
                }
            }
        }
    }

    // 4) 电源输出短接检测
    for (name, refs) in &scene.nets {
        let mut pwr_outs: Vec<String> = Vec::new();
        for r in refs {
            let Some((id, pin)) = r.split_once('.') else { continue };
            let Some(el) = elem_by_id.get(id) else { continue };
            let is_pwr_out = (matches!(el.component.as_str(), "dc-source" | "battery") && pin == "pos")
                || (matches!(el.component.as_str(), "ams1117-3v3" | "lm7805" | "tps563201" | "mt3608") && pin == "vout");
            if is_pwr_out {
                pwr_outs.push(r.clone());
            }
        }
        if pwr_outs.len() >= 2 {
            out.push(Issue {
                severity: "error",
                msg: format!("电源冲突：网 {name} 存在多个电源输出短接：{}", pwr_outs.join(", ")),
                at: Some(pwr_outs[0].clone()),
            });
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
            footprint: None,
            lcsc: None,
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
            no_connects: Default::default(),
            title_block: None,
            modules: Vec::new(),
            page_name: "主图".into(),
            extra_pages: Vec::new(),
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

    #[test]
    fn no_connect_suppresses_dangling_and_smart_lint_catches_hardware_hazards() {
        let lib = lib();
        let mut s = scene(
            vec![
                el("U1", "mcu.esp32s3", None),
                el("K1", "relay-5v", None),
                el("PS1", "dc-source", None),
                el("PS2", "dc-source", None),
            ],
            BTreeMap::new(),
        );
        s.no_connects.insert("U1.EN".into());
        s.elements[0].pins.insert("3V3".into(), "V5".into());
        s.elements[1].pins.insert("coil_p".into(), "COIL".into());
        s.nets.insert("V5".into(), vec!["PS1.pos".into(), "PS2.pos".into(), "U1.3V3".into()]);
        s.nets.insert("I2C_SDA".into(), vec!["U1.GPIO4".into(), "K1.com".into()]);
        s.nets.insert("COIL".into(), vec!["K1.coil_p".into(), "U1.GPIO45".into()]);
        let issues = erc(&s, &lib);
        assert!(!issues.iter().any(|i| i.at.as_deref() == Some("U1.EN")), "No-Connect × 应抑制悬空警告");
        assert!(issues.iter().any(|i| i.msg.contains("I²C 网络 I2C_SDA 缺少上拉电阻")), "应检测 I²C 缺上拉");
        assert!(issues.iter().any(|i| i.msg.contains("感性负载 K1 缺少续流保护二极管")), "应检测感性负载缺续流管");
        assert!(issues.iter().any(|i| i.severity == "error" && i.msg.contains("过压风险")), "应检测 3.3V 误接 5V");
        assert!(issues.iter().any(|i| i.severity == "error" && i.msg.contains("电源冲突")), "应检测多电源输出短接");
    }
}
