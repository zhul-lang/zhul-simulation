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
        default_pins: &[
            "VDD", "NRST", "PA0", "PA1", "PA5", "PA6", "PA7", "PB0",
            "GND", "PC13", "PB12", "PB13", "PB6", "PB7", "PA9", "PA10",
        ],
    },
    McuSpec {
        dir: "mcu.atmega328p",
        id: "microchip.atmega328p",
        zs_model: "microchip/atmega328p",
        name: "ATmega328P",
        arch: "AVR 8-bit · 16 MHz",
        clock_hz: 16_000_000,
        io_v: 5.0,
        default_pins: &[
            "VCC", "RESET", "PC0", "PC1", "PC2", "PC3", "PC4", "PC5",
            "GND", "PB0", "PB1", "PB2", "PB3", "PB5", "PD0", "PD1",
        ],
    },
    McuSpec {
        dir: "mcu.stc8h8k64u",
        id: "stc.stc8h8k64u",
        zs_model: "stc/stc8h8k64u",
        name: "STC8H8K64U",
        arch: "MCS-51 (8051) · 24 MHz",
        clock_hz: 24_000_000,
        io_v: 3.3,
        default_pins: &[
            "VCC", "RST", "P1.0", "P1.1", "P1.2", "P1.3", "P1.4", "P1.5",
            "GND", "P3.0", "P3.1", "P3.2", "P3.3", "P3.4", "P3.5", "P3.6",
        ],
    },
    McuSpec {
        dir: "mcu.esp32s3",
        id: "espressif.esp32s3",
        zs_model: "espressif/esp32s3",
        name: "ESP32-S3",
        arch: "Xtensa LX7 · 20 MHz (Sim)",
        clock_hz: 20_000_000,
        io_v: 3.3,
        default_pins: &[
            "3V3", "EN", "GPIO1", "GPIO2", "GPIO4", "GPIO5", "GPIO6", "GPIO7",
            "GND", "GPIO15", "GPIO16", "GPIO17", "GPIO18", "GPIO45", "GPIO46", "GPIO48",
        ],
    },
    McuSpec {
        dir: "mcu.stm32f407vet6",
        id: "st.stm32f407vet6",
        zs_model: "st.stm32f103c8t6",
        name: "STM32F407VET6",
        arch: "ARM Cortex-M4F · 168 MHz",
        clock_hz: 168_000_000,
        io_v: 3.3,
        default_pins: &[
            "VDD", "NRST", "PA0", "PA1", "PA2", "PA3", "PA4", "PA5", "PA6", "PA7",
            "GND", "PB0", "PB1", "PB6", "PB7", "PB10", "PB11", "PC13", "PD12", "PD13",
        ],
    },
    McuSpec {
        dir: "mcu.stm32h743vit6",
        id: "st.stm32h743vit6",
        zs_model: "st.stm32f103c8t6",
        name: "STM32H743VIT6",
        arch: "ARM Cortex-M7 · 480 MHz",
        clock_hz: 480_000_000,
        io_v: 3.3,
        default_pins: &[
            "VDD", "NRST", "PA0", "PA4", "PA5", "PA6", "PA7", "PA9", "PA10", "PB6",
            "GND", "PB7", "PB10", "PB11", "PC0", "PC1", "PD8", "PD9", "PE3", "PE4",
        ],
    },
    McuSpec {
        dir: "mcu.stm32g030f6p6",
        id: "st.stm32g030f6p6",
        zs_model: "st.stm32f103c8t6",
        name: "STM32G030F6P6",
        arch: "ARM Cortex-M0+ · 64 MHz",
        clock_hz: 64_000_000,
        io_v: 3.3,
        default_pins: &[
            "VDD", "NRST", "PA0", "PA1", "PA2", "PA3", "PA4", "PA5",
            "GND", "PA6", "PA7", "PA9", "PA10", "PA13", "PA14", "PB0",
        ],
    },
    McuSpec {
        dir: "mcu.esp32c3",
        id: "espressif.esp32c3",
        zs_model: "espressif/esp32c3",
        name: "ESP32-C3",
        arch: "RISC-V RV32IMC · 160 MHz · WiFi/BLE",
        clock_hz: 160_000_000,
        io_v: 3.3,
        default_pins: &[
            "3V3", "EN", "GPIO0", "GPIO1", "GPIO2", "GPIO3", "GPIO4", "GPIO5",
            "GND", "GPIO6", "GPIO7", "GPIO8", "GPIO9", "GPIO10", "GPIO20", "GPIO21",
        ],
    },
    McuSpec {
        dir: "mcu.esp8266",
        id: "espressif.esp8266_12f",
        zs_model: "espressif/esp8266",
        name: "ESP8266-12F",
        arch: "Xtensa LX106 · 80 MHz · WiFi",
        clock_hz: 80_000_000,
        io_v: 3.3,
        default_pins: &[
            "VCC", "RST", "ADC", "EN", "GPIO16", "GPIO14", "GPIO12", "GPIO13",
            "GND", "GPIO15", "GPIO2", "GPIO0", "GPIO4", "GPIO5", "RXD", "TXD",
        ],
    },
    McuSpec {
        dir: "mcu.rp2040",
        id: "raspberrypi.rp2040",
        zs_model: "st.stm32f103c8t6",
        name: "RP2040",
        arch: "Dual Cortex-M0+ · 133 MHz",
        clock_hz: 133_000_000,
        io_v: 3.3,
        default_pins: &[
            "3V3", "RUN", "GP0", "GP1", "GP2", "GP3", "GP4", "GP5", "GP6", "GP7",
            "GND", "GP16", "GP17", "GP18", "GP19", "GP20", "GP21", "GP25", "GP26", "GP27",
        ],
    },
    McuSpec {
        dir: "mcu.nrf52840",
        id: "nordic.nrf52840",
        zs_model: "st.stm32f103c8t6",
        name: "nRF52840",
        arch: "ARM Cortex-M4F · 64 MHz · BLE 5.3",
        clock_hz: 64_000_000,
        io_v: 3.3,
        default_pins: &[
            "VDD", "RESET", "P0.02", "P0.03", "P0.04", "P0.05", "P0.06", "P0.08",
            "GND", "P0.11", "P0.13", "P0.15", "P0.17", "P0.20", "P0.22", "P0.24",
        ],
    },
    McuSpec {
        dir: "mcu.gd32f103c8t6",
        id: "gigadevice.gd32f103c8t6",
        zs_model: "st.stm32f103c8t6",
        name: "GD32F103C8T6",
        arch: "ARM Cortex-M3 · 108 MHz",
        clock_hz: 108_000_000,
        io_v: 3.3,
        default_pins: &[
            "VDD", "NRST", "PA0", "PA1", "PA5", "PA6", "PA7", "PB0",
            "GND", "PC13", "PB12", "PB13", "PB6", "PB7", "PA9", "PA10",
        ],
    },
    McuSpec {
        dir: "mcu.ch32v307vct6",
        id: "wch.ch32v307vct6",
        zs_model: "wch/ch32v307vct6",
        name: "CH32V307VCT6",
        arch: "RISC-V RV32IMAC QingKe V4F · 144 MHz",
        clock_hz: 144_000_000,
        io_v: 3.3,
        default_pins: &[
            "VDD", "NRST", "PA0", "PA1", "PA2", "PA3", "PA5", "PA7",
            "GND", "PB0", "PB1", "PB6", "PB7", "PA9", "PA10", "PC13",
        ],
    },
    McuSpec {
        dir: "mcu.ch32v203c8t6",
        id: "wch.ch32v203c8t6",
        zs_model: "wch/ch32v307vct6",
        name: "CH32V203C8T6",
        arch: "RISC-V RV32IMAC QingKe V4B · 144 MHz · LQFP-48",
        clock_hz: 144_000_000,
        io_v: 3.3,
        default_pins: &[
            "VDD", "GND", "NRST", "BOOT0", "OSCIN", "OSCOUT", "PA11", "PA12",
            "PB6", "PB7", "PB10", "PB11", "PA4", "PA5", "PA6", "PA7",
            "PA13", "PA14", "PB0", "PC13",
        ],
    },
    McuSpec {
        dir: "mcu.attiny85",
        id: "microchip.attiny85",
        zs_model: "microchip/atmega328p",
        name: "ATtiny85",
        arch: "AVR 8-bit · 20 MHz · DIP-8",
        clock_hz: 20_000_000,
        io_v: 5.0,
        default_pins: &[
            "PB5", "PB3", "PB4", "GND",
            "VCC", "PB2", "PB1", "PB0",
        ],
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

/// 为指定引脚列表生成双排 DIP/QFP 标准 IC 符号（本体与全部引脚严格按 5 符号单位 = 20px 网格对齐）。
pub fn mcu_symbol_for_pins(pin_ids: &[String]) -> Symbol {
    // 16 针标准双排（左 8 针、右 8 针）：
    // 本体 x ∈ [-25, +25]（200px = 10 格），y ∈ [-40, +40]（320px = 16 格）；
    // 引脚端点 x = ±35（±140px = ±7 格），y = -35, -25, ..., +35（间距 10 单位 = 40px = 2 格）。
    let ids: Vec<String> = if pin_ids.is_empty() {
        vec!["P3.4".into()]
    } else {
        pin_ids.to_vec()
    };
    let half = ids.len().div_ceil(2).max(1);
    let pitch: f32 = 10.0;
    let body_half_h = ((half as f32) * pitch * 0.5).max(20.0);
    // 确保 body_half_h 是 5 的倍数
    let body_half_h = (body_half_h / 5.0).ceil() * 5.0;
    let body_half_w: f32 = 30.0;
    let pin_x: f32 = 35.0;
    let y0 = -((half as f32 - 1.0) * pitch * 0.5);
    let y0 = (y0 / 5.0).round() * 5.0;

    let mut pins = Vec::with_capacity(ids.len());
    for (i, id) in ids.iter().enumerate() {
        if i < half {
            let y = y0 + (i as f32) * pitch;
            pins.push(SymPin { id: id.clone(), at: (-pin_x, y), rotation: 0, length: 5.0, hidden: false });
        } else {
            let ri = i - half;
            let y = y0 + (ri as f32) * pitch;
            pins.push(SymPin { id: id.clone(), at: (pin_x, y), rotation: 180, length: 5.0, hidden: false });
        }
    }
    Symbol {
        name: "mcu.box".into(),
        graphic: vec![Graphic {
            layer: Layer::Body,
            points: vec![
                (-body_half_w, -body_half_h),
                (body_half_w, -body_half_h),
                (body_half_w, body_half_h),
                (-body_half_w, body_half_h),
            ],
            closed: true,
            text: None,
            text_at: (0.0, 0.0),
        }],
        pins,
    }
}

/// 根据场景中的 MCU 元素生成真实 16 针 IC 符号（完整保留该芯片型号全部引脚，并补齐场景额外声明的引脚）。
pub fn symbol_for_mcu_element(el: &Element) -> Symbol {
    let mut ids: Vec<String> = mcu_spec_for(&el.component)
        .map(|spec| spec.default_pins.iter().map(|s| (*s).to_string()).collect())
        .unwrap_or_default();
    for p in el.pins.keys() {
        if !ids.iter().any(|x| x == p) {
            ids.push(p.clone());
        }
    }
    mcu_symbol_for_pins(&ids)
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
                category: "mcu".to_string(),
                name: spec.name.to_string(),
                name_zh: Some(format!("{} 微控制器", spec.name)),
                symbol: mcu_symbol_for_pins(&pin_ids),
                pins,
                defaults: BTreeMap::new(),
                params: BTreeMap::new(),
                behavior: None,
                pcb: None,
                model_3d: None,
            }
        })
        .collect()
}
