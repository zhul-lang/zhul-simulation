//! 数据层：场景 / 组件包 / 求解快照 / 网表导出 / ERC。
//!
//! 只做数据与纯逻辑，不依赖 GPUI（可直接单测）。

pub mod erc;
pub mod bus;
pub mod eda_export;
pub mod eda_import;
pub mod fixtures;
pub mod junctions;
pub mod net_highlight;
pub mod labels;
pub mod refdes;
pub mod routing;
pub mod seg_query;
pub mod pin_query;
pub mod obstacle_index;
pub mod sheet;
pub mod shortcuts;
pub mod library;
pub mod mcu_catalog;
pub mod scene;
pub mod text;
pub mod trace;
pub mod znet;

pub use erc::erc;
pub use bus::Bus;
#[allow(unused_imports)]
pub use sheet::{PortSide, SheetPort, SheetRef};
pub use labels::{LabelKind, NetLabel};
pub use erc::Issue;
pub use fixtures::perf_scene;
pub use refdes::{next_refdes, prefix_for};
pub use library::{Layer, Library};
#[allow(unused_imports)]
pub use library::Symbol;
pub use scene::{rotate, Element, Scene};
pub use text::{TextItem, TextStyle};
#[allow(unused_imports)]
pub use scene::Sheet;
pub use trace::{CircuitTrace, Sample};
pub use znet::{connect_refs, export_znet_file, export_znet_json};

#[cfg(test)]
mod tests {
    use super::*;

    fn lib() -> Library {
        Library::load(&std::path::PathBuf::from("../"))
    }

    #[test]
    fn rotate_quarter_turns() {
        let p = rotate((10.0, 0.0), 90);
        assert!((p.0).abs() < 1e-5 && (p.1 - 10.0).abs() < 1e-5, "{p:?}");
        let p = rotate((10.0, 0.0), 180);
        assert!((p.0 + 10.0).abs() < 1e-5, "{p:?}");
    }

    #[test]
    fn element_bbox_and_pin_world_include_symbol_scale() {
        let lib = lib();
        let el = Element {
            id: "R1".into(),
            component: "resistor".into(),
            symbol: "resistor.iec".into(),
            x: 400.0,
            y: 220.0,
            rotation: 0,
            mirror: false,
            pins: Default::default(),
            params: Default::default(),
            pin_drives: Default::default(),
            firmware: None,
            footprint: None,
            lcsc: None,
        };
        let sym = lib.symbol_for(&el);
        let (x0, y0, x1, y1) = el.bbox(&sym, 4.0);
        assert!((x0 - 340.0).abs() < 1e-3, "pin a 在 -15*4 = -60 → 340，实际 {x0}");
        assert!((x1 - 460.0).abs() < 1e-3, "pin b 在 +15*4 = +60 → 460，实际 {x1}");
        assert!(y1 > y0);
        let pin = el.pin_world(&sym, "a", 4.0).expect("有引脚 a");
        assert!((pin.0 - 340.0).abs() < 1e-3);
    }

    #[test]
    fn library_loads_all_component_packages_with_symbols() {
        let lib = lib();
        assert!(lib.packages.len() >= 5, "至少 5 个带符号的组件包");
        for dir in ["led", "resistor", "capacitor", "dc-source", "push-button"] {
            let pkg = lib.get(dir).unwrap_or_else(|| panic!("缺少组件包 {dir}"));
            assert!(!pkg.symbol.graphic.is_empty(), "{dir} 符号应有图元");
            assert!(!pkg.symbol.pins.is_empty(), "{dir} 符号应有引脚");
        }
    }
}

#[cfg(test)]
mod export_tests {
    use super::*;
    use std::collections::BTreeMap;

    fn repo() -> std::path::PathBuf {
        std::path::PathBuf::from("..")
    }

    #[test]
    fn exported_netlist_matches_cosim_led_values() {
        let scene_path = repo().join("gui/scenes/led.zsch.json");
        let lib = Library::load(&repo());
        let scene = Scene::load(&scene_path).expect("读场景");
        let json = export_znet_json(&scene, &lib, scene.io_v.unwrap_or(3.3)).expect("导出 znet/1");
        let out = std::env::temp_dir().join(format!("zs-gui-e2e-{}.znet.json", std::process::id()));
        std::fs::write(&out, &json).expect("写网表");
        // 用真实的 zs 求解器验证：GUI 场景 → znet/1 → 电气量
        let zs = repo().join("target/debug/zs");
        let run = std::process::Command::new(&zs)
            .args(["net", out.to_str().unwrap(), "--json"])
            .output()
            .expect("跑 zs net");
        assert!(run.status.success(), "zs net 失败：{}", String::from_utf8_lossy(&run.stderr));
        let text = String::from_utf8_lossy(&run.stdout);
        let needle = |s: &str| text.contains(s);
        assert!(needle("\"brightness\":0.2988") || needle("\"brightness\":0.298"), "亮度应约 0.2988：{text}");
        assert!(!needle("\"p3.4\"")); // 小写 pin id 不应出现（引脚是小写 id，节点大写）
        assert!(text.contains("\"level\":\"low\""), "P3.4 应判为 low");
        let _ = std::fs::remove_file(&out);
    }

    #[test]
    fn connect_refs_creates_and_merges_nets() {
        let mut nets = BTreeMap::new();
        nets.insert("V33".to_string(), vec!["V1.pos".to_string(), "R1.a".to_string()]);
        // 新连：D1.cathode / U1.P3.4 → 应新建 N1
        let (n2, name) = connect_refs(&nets, "D1.cathode", "U1.P3.4");
        assert_eq!(name, "N1");
        assert_eq!(n2.get("N1").unwrap().len(), 2);
        // 跨网连：R1.b 与 D1.cathode 连 → 应合并到已有网名（N1 或 LED_A），不产生空网
        let mut with_led = n2.clone();
        with_led.insert("LED_A".to_string(), vec!["R1.b".to_string(), "D1.anode".to_string()]);
        let (n3, name3) = connect_refs(&with_led, "R1.b", "D1.cathode");
        assert!(name3 == "N1" || name3 == "LED_A", "网名 {name3}");
        assert!(n3.values().all(|v| !v.is_empty()), "不应留空网：{n3:?}");
    }

    #[test]
    fn circuit_trace_samples_and_lookup() {
        let path = repo().join("gui/scenes/led.circuit.jsonl");
        let trace = CircuitTrace::load(&path).expect("读 circuit trace");
        assert_eq!(trace.samples.len(), 2, "LED 用例有两个求解快照（拉低前/后）");
        let off = &trace.samples[0];
        let on = &trace.samples[1];
        assert_eq!(off.pins["P3.4"].1, "unknown");
        assert_eq!(on.pins["P3.4"].1, "low");
        let off_b = off.elems["D1"].2.unwrap_or(0.0);
        let on_b = on.elems["D1"].2.unwrap_or(0.0);
        assert!(off_b < 0.001 && on_b > 0.2, "亮度应 0 → {on_b}");
        assert!((on.nodes["LED_K"] - 0.089).abs() < 0.01);
        // 时间查找：t=2 落在第一段，t=3 落到第二条
        assert_eq!(trace.index_for_t(0), 0);
        assert_eq!(trace.index_for_t(2), 0);
        assert_eq!(trace.index_for_t(3), 1);
        assert_eq!(trace.index_for_t(9999), 1);
        // 拉低后电流约 3.56 mA
        assert!((on.elems["D1"].1 - 0.003562).abs() < 1e-4);
    }

    #[test]
    fn erc_reports_dangling_pins() {
        let scene_path = repo().join("gui/scenes/led.zsch.json");
        let lib = Library::load(&repo());
        let mut scene = Scene::load(&scene_path).expect("读场景");
        // 删掉 D1.cathode 的连线 → 应报悬空
        for refs in scene.nets.values_mut() {
            refs.retain(|r| r != "D1.cathode");
        }
        let issues = erc(&scene, &lib);
        assert!(
            issues.iter().any(|i| i.msg.contains("D1") && i.msg.contains("cathode")),
            "应报 D1.cathode 悬空：{issues:?}"
        );
    }

    #[test]
    fn export_rejects_unmapped_component_package() {
        let lib = Library::load(&repo());
        let mut scene = Scene::load(&repo().join("gui/scenes/led.zsch.json")).expect("读场景");
        // push-button 目前不在 znet 映射表里
        scene.elements.push(Element {
            id: "SW1".into(),
            component: "push-button".into(),
            symbol: "push_button.iec".into(),
            x: 100.0,
            y: 100.0,
            rotation: 0,
            mirror: false,
            pins: Default::default(),
            params: Default::default(),
            pin_drives: Default::default(),
            firmware: None,
            footprint: None,
            lcsc: None,
        });
        let err = export_znet_json(&scene, &lib, 3.3).unwrap_err();
        assert!(err.contains("SW1"), "错误信息要指名元件：{err}");
    }

    #[test]
    fn ssd1306_scene_exports_znet_so_i2c_probes_get_real_voltages() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
        let lib = Library::load(&root);
        let scene = Scene::load(&root.join("examples/stm32-ssd1306/circuit.zsch.json")).expect("load");
        let json = export_znet_json(&scene, &lib, 3.3).expect("SSD1306 场景必须能导出 znet/1");
        assert!(json.contains("I2C_SCL") && json.contains("I2C_SDA"), "{json}");
    }
}
