//! 内置特定型号 MCU 目录（与 `zs` 仿真运行时支持的真实指令集一一对应）。

use std::collections::BTreeMap;

use crate::model::library::{Graphic, Layer, Package, PinDecl, SymPin, Symbol};
use crate::model::scene::Element;

/// 一个内置 MCU 型号的硬件规格。
#[derive(Debug, Clone, Copy)]
pub struct McuSpec {
    /// 场景 `Element::component` 键（如 `"mcu.atmega328p"`）。
    pub dir: &'static str,
    /// 包 ID（如 `"microchip.atmega328p"`）。
    pub id: &'static str,
    /// 传给 `zs` 仿真器的型号名。
    pub zs_model: &'static str,
    /// 芯片型号显示名。
    pub name: &'static str,
    /// 架构与主频简介。
    pub arch: &'static str,
    pub clock_hz: u64,
    pub io_v: f64,
    /// 默认引出的常用 GPIO/ADC 引脚。
    pub default_pins: &'static [&'static str],
}

pub const MCU_SPECS: &[McuSpec] = &[
    McuSpec {
        dir: "mcu.stm32f103c8t6",
        id: "st.stm32f103c8t6",
        zs_model: "st.stm32f103c8t6",
        name: "STM32F103C8T6",
        arch: "ARM Cortex-M3 · 72 MHz",
        clock_hz: 72_000_000,
        io_v: 3.3,
        default_pins: &["PA0", "PA5", "PB0", "PC13"],
    },
    McuSpec {
        dir: "mcu.atmega328p",
        id: "microchip.atmega328p",
        zs_model: "microchip/atmega328p",
        name: "ATmega328P",
        arch: "AVR 8-bit · 16 MHz",
        clock_hz: 16_000_000,
        io_v: 5.0,
        default_pins: &["PC0", "PB3", "PB5", "PD2"],
    },
    McuSpec {
        dir: "mcu.stc8h8k64u",
        id: "stc.stc8h8k64u",
        zs_model: "stc/stc8h8k64u",
        name: "STC8H8K64U",
        arch: "MCS-51 (8051) · 24 MHz",
        clock_hz: 24_000_000,
        io_v: 3.3,
        default_pins: &["P3.4", "P3.5", "P1.0", "P1.1"],
    },
    McuSpec {
        dir: "mcu.esp32s3",
        id: "espressif.esp32s3",
        zs_model: "espressif/esp32s3",
        name: "ESP32-S3",
        arch: "Xtensa LX7 · 240 MHz",
        clock_hz: 240_000_000,
        io_v: 3.3,
        default_pins: &["GPIO1", "GPIO2", "GPIO45", "GPIO48"],
    },
];

pub fn is_mcu_component(component: &str) -> bool {
    component == "mcu" || component.starts_with("mcu.")
}

pub fn mcu_spec_for(component: &str) -> Option<&'static McuSpec> {
    if component == "mcu" {
        return MCU_SPECS.iter().find(|m| m.dir == "mcu.stc8h8k64u");
    }
    MCU_SPECS.iter().find(|m| m.dir == component || m.id == component || m.zs_model == component)
}

/// 为指定引脚列表生成 QFP 方块符号（引脚沿顶边均匀排布）。
pub fn mcu_symbol_for_pins(pin_ids: &[String]) -> Symbol {
    let pins: Vec<SymPin> = if pin_ids.is_empty() {
        vec![SymPin { id: "P3.4".into(), at: (-12.0, -26.0), rotation: 90, length: 10.0, hidden: false }]
    } else if pin_ids.len() == 1 {
        vec![SymPin { id: pin_ids[0].clone(), at: (-12.0, -26.0), rotation: 90, length: 10.0, hidden: false }]
    } else {
        let n = pin_ids.len();
        pin_ids
            .iter()
            .enumerate()
            .map(|(i, id)| {
                let t = i as f32 / (n - 1) as f32;
                let x = -18.0 + t * 36.0;
                SymPin { id: id.clone(), at: (x, -26.0), rotation: 90, length: 10.0, hidden: false }
            })
            .collect()
    };
    Symbol {
        name: "mcu.box".into(),
        graphic: vec![Graphic {
            layer: Layer::Body,
            points: vec![(-26.0, -26.0), (26.0, -26.0), (26.0, 26.0), (-26.0, 26.0)],
            closed: true,
            text: None,
            text_at: (0.0, 0.0),
        }],
        pins,
    }
}

/// 根据场景中的 MCU 元素生成动态符号（优先用场景声明的 `el.pins`，否则用该型号默认引脚）。
pub fn symbol_for_mcu_element(el: &Element) -> Symbol {
    if !el.pins.is_empty() {
        let ids: Vec<String> = el.pins.keys().cloned().collect();
        return mcu_symbol_for_pins(&ids);
    }
    if let Some(spec) = mcu_spec_for(&el.component) {
        let ids: Vec<String> = spec.default_pins.iter().map(|s| (*s).to_string()).collect();
        return mcu_symbol_for_pins(&ids);
    }
    mcu_symbol_for_pins(&[])
}

/// 生成供器件库加载的内置 MCU `Package` 列表。
pub fn builtin_mcu_packages() -> Vec<Package> {
    MCU_SPECS
        .iter()
        .map(|spec| {
            let pin_ids: Vec<String> = spec.default_pins.iter().map(|s| (*s).to_string()).collect();
            let pins = spec
                .default_pins
                .iter()
                .enumerate()
                .map(|(i, p)| PinDecl {
                    id: (*p).to_string(),
                    name: (*p).to_string(),
                    number: format!("{}", i + 1),
                })
                .collect();
            Package {
                dir: spec.dir.to_string(),
                id: spec.id.to_string(),
                name: spec.name.to_string(),
                name_zh: Some(format!("{} 微控制器", spec.name)),
                symbol: mcu_symbol_for_pins(&pin_ids),
                pins,
                defaults: BTreeMap::new(),
                params: BTreeMap::new(),
            }
        })
        .collect()
}
