//! 连线并网 + 场景 → `znet/1` 网表导出。

use std::collections::BTreeMap;

use crate::model::library::Library;
use crate::model::scene::Scene;
// ── 连线/并网（纯函数，便于单测）────────────────────────────────────
/// 把两个引脚引用连到一起：复用已有网（任一端点已属某网）或新建 `Nk`；
/// 合并时保留两端点原来的网名之一，空网会被清掉。
pub fn connect_refs(
    nets: &BTreeMap<String, Vec<String>>,
    ra: &str,
    rb: &str,
) -> (BTreeMap<String, Vec<String>>, String) {
    let mut out: BTreeMap<String, Vec<String>> = nets
        .iter()
        .map(|(k, v)| (k.clone(), v.iter().filter(|r| *r != ra && *r != rb).cloned().collect::<Vec<_>>()))
        .filter(|(_, v)| !v.is_empty())
        .collect();
    let name = nets
        .iter()
        .find(|(_, refs)| refs.iter().any(|r| r == ra || r == rb))
        .map(|(n, _)| n.clone())
        .unwrap_or_else(|| {
            let mut k = 1;
            loop {
                let cand = format!("N{k}");
                if !out.contains_key(&cand) {
                    break cand;
                }
                k += 1;
            }
        });
    let entry = out.entry(name.clone()).or_default();
    for r in [ra, rb] {
        if !entry.iter().any(|x| x == r) {
            entry.push(r.to_string());
        }
    }
    (out, name)
}

// ── 网表导出（ZSCH → znet/1）────────────────────────────────────────
/// 组件包 → znet/1 元件种类 + 参数映射。
pub(crate) fn elem_mapping(component: &str) -> Option<(&'static str, &'static str, &'static str)> {
    // (znet kind, 包参数名, znet 字段名)
    Some(match component {
        "resistor" => ("resistor", "resistance", "resistance_ohm"),
        "capacitor" => ("capacitor", "capacitance", "capacitance_f"),
        "dc-source" => ("vsource", "voltage", "voltage_v"),
        "led" => ("led", "forward_voltage_v", "forward_voltage_v"),
        "inductor" => ("inductor", "inductance", "inductance_h"),
        _ => return None,
    })
}

/// 行为级/数字/功率/传感/执行模块：在 `znet/1` 模拟网表导出与 ERC 中按已建模外设放行，不报"不能导出网表"。
pub(crate) fn is_behavioral_module(component: &str) -> bool {
    component.starts_with("ssd1306")
        || component.starts_with("st7789")
        || component.starts_with("ili9341")
        || component.starts_with("plugin.")
        || matches!(
            component,
            "fuse"
                | "diode"
                | "schottky-diode"
                | "zener-diode"
                | "mosfet-n"
                | "mosfet-p"
                | "npn-bjt"
                | "pnp-bjt"
                | "tps563201"
                | "ams1117-3v3"
                | "lm7805"
                | "mt3608"
                | "ov2640"
                | "inmp441"
                | "max98357a"
                | "speaker"
                | "buzzer"
                | "rc522"
                | "pcf8574"
                | "keypad-4x4"
                | "ws2812b"
                | "pc817"
                | "relay-5v"
                | "solenoid-lock"
                | "uart-sim"
                | "rs485-sim"
                | "rs232-sim"
                | "can-sim"
                | "i2c-analyzer"
                | "spi-analyzer"
                | "oscilloscope"
                | "max485"
                | "tja1050"
                | "ch340g"
                | "cp2102"
                | "at24c256"
                | "w25q128"
                | "ds3231"
                | "ads1115"
                | "mcp4725"
                | "mpu6050"
                | "bmp280"
                | "hc-sr04"
                | "bh1750"
                | "ds18b20"
                | "mq2-gas"
                | "ldr"
                | "ntc-thermistor"
                | "l298n"
                | "a4988"
                | "uln2003"
                | "lm358"
                | "74hc595"
                | "74hc00"
                | "74hc04"
                | "rotary-encoder"
                | "joystick"
                | "dip-switch-4"
                | "logic-analyzer"
                | "signal-gen"
                | "wasm-plugin-template"
        )
}

/// 把场景编译成 `znet/1` 网表 JSON（纯函数，便于单测/CI）。
pub fn export_znet_json(scene: &Scene, lib: &Library, io_v: f64) -> Result<String, String> {
    let mut elements = Vec::new();
    let mut pins = Vec::new();
    for el in &scene.elements {
        if crate::model::mcu_catalog::is_mcu_component(&el.component) {
            for (pin, net) in &el.pins {
                let drive = el.pin_drives.get(pin).cloned().unwrap_or_else(|| "highz".into());
                pins.push(serde_json::json!({ "id": pin, "node": net, "drive": drive }));
            }
            continue;
        }
        // 数字/行为级外设模块（含所有已安装第三方组件包，排除显式未映射的 push-button）不阻塞模拟网表求解
        if is_behavioral_module(&el.component)
            || (el.component != "push-button" && elem_mapping(&el.component).is_none() && lib.get(&el.component).is_some())
        {
            continue;
        }
        let Some((kind, pkg_param, field)) = elem_mapping(&el.component) else {
            return Err(format!("元件 {} 的组件包 {} 还不能导出到 znet/1", el.id, el.component));
        };
        let sym = lib.symbol_for(el);
        let terminal = |pin: &str| -> Result<String, String> {
            el.pins
                .get(pin)
                .cloned()
                .ok_or_else(|| format!("元件 {} 的引脚 {pin} 未连线", el.id))
        };
        let a = terminal(sym.pins.first().map(|p| p.id.as_str()).unwrap_or("a"))?;
        let b = terminal(sym.pins.get(1).map(|p| p.id.as_str()).unwrap_or("b"))?;
        let value = el
            .params
            .get(pkg_param)
            .copied()
            .or_else(|| lib.get(&el.component).and_then(|p| p.defaults.get(pkg_param).copied()))
            .ok_or_else(|| format!("元件 {} 缺少参数 {pkg_param}", el.id))?;
        let mut obj = serde_json::json!({
            "id": el.id,
            "kind": kind,
            "pins": [a, b],
        });
        obj[field] = serde_json::json!(value);
        elements.push(obj);
    }
    let doc = serde_json::json!({
        "format": "znet/1",
        "ground": "GND",
        "io_v": io_v,
        "elements": elements,
        "pins": pins,
    });
    serde_json::to_string_pretty(&doc).map_err(|e| format!("序列化失败：{e}"))
}



pub fn export_znet_file(
    scene_path: &std::path::Path,
    roots: &std::path::Path,
    out: &std::path::Path,
) -> Result<(), String> {
    let scene = Scene::load(scene_path)?;
    let lib = Library::load(roots);
    let json = export_znet_json(&scene, &lib, scene.io_v.unwrap_or(3.3))?;
    std::fs::write(out, json).map_err(|e| format!("写 {} 失败：{e}", out.display()))
}
