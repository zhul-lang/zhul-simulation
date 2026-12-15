#!/usr/bin/env python3
"""
生成完整的「提示符徽章 (Prompt Badge)」2 页工程原理图 `examples/prompt-badge/badge.zsch.json`：
- Page 1（主控、供电、传感与驱动）：
  CH32V203C8T6 + 12MHz 晶振 + USB-C (5.1k CC) + 0.75A PTC + ME6211(3V3)
  + LSM6DS3TR-C(SPI) + RESET/BOOT/MODE 按键 + 1x4 SWD 排针 + 2×HT16K33A(双路 I2C 上拉 5V)
- Page 2（32×8 红色 LED 点阵 · 256 颗 0402）：
  D_R0_C0 .. D_R7_C31，左半屏 C0..C15 由 U2 HT16K33A 驱动，右半屏 C16..C31 由 U3 HT16K33A 驱动。
每颗物料均携带真实立创商城编号 (LCSC Part #)。
"""

import json
from pathlib import Path


def make_el(eid, comp, x, y, pins, params=None, footprint=None, lcsc=None, sheet=0, rotation=0):
    e = {
        "id": eid,
        "component": comp,
        "x": float(x),
        "y": float(y),
        "rotation": rotation,
        "pins": pins,
        "params": params or {},
        "sheet": sheet,
    }
    if footprint:
        e["footprint"] = footprint
    if lcsc:
        e["lcsc"] = lcsc
    return e


def build_badge_schematic():
    elements = []
    module_boxes = []

    # =========================================================================
    # PAGE 0: 主控、供电、USB-C、传感、按键、SWD 与双路 HT16K33A 驱动
    # =========================================================================
    module_boxes.extend([
        {"title": "1. USB-C POWER & 3V3 LDO (VBUS -> 0.75A PTC -> 5V -> ME6211 3V3)", "x": 80, "y": 80, "w": 840, "h": 420, "sheet": 0},
        {"title": "2. MCU CORE — CH32V203C8T6 (LQFP-48) + 12MHz XTAL", "x": 920, "y": 80, "w": 880, "h": 920, "sheet": 0},
        {"title": "3. DUAL I2C PULL-UPS (4.7k -> 5V) & DUAL HT16K33A LED DRIVERS", "x": 1800, "y": 80, "w": 920, "h": 920, "sheet": 0},
        {"title": "4. LSM6DS3TR-C 6-AXIS IMU (SPI)", "x": 80, "y": 500, "w": 840, "h": 500, "sheet": 0},
        {"title": "5. RESET / BOOT / MODE KEYS & 1x4 SWD DEBUG HEADER", "x": 80, "y": 1000, "w": 2640, "h": 420, "sheet": 0},
    ])

    # 1. USB-C + CC 5.1k + 0.75A PTC + ME6211 3.3V + 滤波电容
    elements.append(make_el(
        "J1", "usb-c", 220, 260,
        {"vbus": "VBUS", "gnd": "GND", "cc1": "USB_CC1", "cc2": "USB_CC2", "dp": "USB_DP", "dm": "USB_DM"},
        footprint="USB-C-16P", lcsc="C2765186", sheet=0,
    ))
    elements.append(make_el("R_CC1", "resistor", 360, 200, {"a": "USB_CC1", "b": "GND"}, {"resistance": 5100}, "R_0402", "C25905", 0))
    elements.append(make_el("R_CC2", "resistor", 360, 320, {"a": "USB_CC2", "b": "GND"}, {"resistance": 5100}, "R_0402", "C25905", 0))
    elements.append(make_el("F1", "ptc-fuse", 500, 220, {"a": "VBUS", "b": "5V"}, {"hold_current": 0.75}, "PTC_1206", "C70058", 0))
    elements.append(make_el("C_IN", "capacitor", 500, 360, {"a": "5V", "b": "GND"}, {"capacitance": 1e-5}, "C_0603", "C15850", 0))
    elements.append(make_el(
        "U4", "me6211", 680, 260,
        {"vin": "5V", "gnd": "GND", "en": "5V", "vout": "3V3"},
        footprint="SOT-23-5", lcsc="C82942", sheet=0,
    ))
    elements.append(make_el("C_OUT", "capacitor", 820, 360, {"a": "3V3", "b": "GND"}, {"capacitance": 1e-5}, "C_0603", "C15850", 0))

    # 2. 主控 CH32V203C8T6 + 12MHz 晶振 + 负载/去耦电容
    elements.append(make_el(
        "U1", "mcu.ch32v203c8t6", 1360, 520,
        {
            "vdd": "3V3", "vss": "GND",
            "osc_in": "XTAL_IN", "osc_out": "XTAL_OUT",
            "nrst": "NRST", "boot0": "BOOT0",
            "pa0": "KEY_MODE",
            "pa4": "IMU_CS", "pa5": "SPI_SCK", "pa6": "SPI_MISO", "pa7": "SPI_MOSI",
            "pa11": "USB_DM", "pa12": "USB_DP",
            "pa13": "SWDIO", "pa14": "SWCLK",
            "pb6": "I2C1_SCL", "pb7": "I2C1_SDA",
            "pb10": "I2C2_SCL", "pb11": "I2C2_SDA",
        },
        footprint="LQFP-48", lcsc="C3029601", sheet=0,
    ))
    elements.append(make_el("Y1", "crystal", 1080, 240, {"x1": "XTAL_IN", "x2": "XTAL_OUT", "gnd": "GND"}, {"freq_hz": 12000000}, "SMD-3225", "C13738", 0))
    elements.append(make_el("C_X1", "capacitor", 1020, 380, {"a": "XTAL_IN", "b": "GND"}, {"capacitance": 2e-11}, "C_0402", "C1648", 0))
    elements.append(make_el("C_X2", "capacitor", 1140, 380, {"a": "XTAL_OUT", "b": "GND"}, {"capacitance": 2e-11}, "C_0402", "C1648", 0))
    for i in range(1, 5):
        elements.append(make_el(f"C_D{i}", "capacitor", 1000 + i * 90, 880, {"a": "3V3", "b": "GND"}, {"capacitance": 1e-7}, "C_0402", "C1525", 0))

    # 3. 两颗 HT16K33A（各管 16×8 半屏）+ 4 颗 4.7k 上拉接 5V
    elements.append(make_el("R_I2C1_SCL", "resistor", 1920, 180, {"a": "5V", "b": "I2C1_SCL"}, {"resistance": 4700}, "R_0402", "C25900", 0))
    elements.append(make_el("R_I2C1_SDA", "resistor", 2060, 180, {"a": "5V", "b": "I2C1_SDA"}, {"resistance": 4700}, "R_0402", "C25900", 0))
    elements.append(make_el("R_I2C2_SCL", "resistor", 2320, 180, {"a": "5V", "b": "I2C2_SCL"}, {"resistance": 4700}, "R_0402", "C25900", 0))
    elements.append(make_el("R_I2C2_SDA", "resistor", 2460, 180, {"a": "5V", "b": "I2C2_SDA"}, {"resistance": 4700}, "R_0402", "C25900", 0))

    u2_pins = {"vdd": "5V", "vss": "GND", "scl": "I2C1_SCL", "sda": "I2C1_SDA"}
    for r in range(8):
        u2_pins[f"com{r}"] = f"L_ROW{r}"
    for c in range(16):
        u2_pins[f"row{c}"] = f"L_COL{c}"
    elements.append(make_el("U2", "ht16k33a", 2020, 580, u2_pins, {"i2c_addr": "0x70"}, "SOP-28", "C5145368", 0))

    u3_pins = {"vdd": "5V", "vss": "GND", "scl": "I2C2_SCL", "sda": "I2C2_SDA"}
    for r in range(8):
        u3_pins[f"com{r}"] = f"R_ROW{r}"
    for c in range(16):
        u3_pins[f"row{c}"] = f"R_COL{c}"
    elements.append(make_el("U3", "ht16k33a", 2480, 580, u3_pins, {"i2c_addr": "0x71"}, "SOP-28", "C5145368", 0))
    elements.append(make_el("C_HT1", "capacitor", 2020, 920, {"a": "5V", "b": "GND"}, {"capacitance": 1e-7}, "C_0402", "C1525", 0))
    elements.append(make_el("C_HT2", "capacitor", 2480, 920, {"a": "5V", "b": "GND"}, {"capacitance": 1e-7}, "C_0402", "C1525", 0))

    # 4. LSM6DS3TR-C 六轴 IMU（SPI）
    elements.append(make_el(
        "U5", "lsm6ds3tr-c", 460, 740,
        {"vdd": "3V3", "vddio": "3V3", "gnd": "GND", "cs": "IMU_CS", "scl": "SPI_SCK", "sda": "SPI_MOSI", "sdo": "SPI_MISO"},
        footprint="LGA-14", lcsc="C365732", sheet=0,
    ))
    elements.append(make_el("C_IMU", "capacitor", 240, 740, {"a": "3V3", "b": "GND"}, {"capacitance": 1e-7}, "C_0402", "C1525", 0))

    # 5. RESET / BOOT / MODE 按键 + 1x4 SWD 排针
    elements.append(make_el("SW_RST", "push-button", 260, 1200, {"a": "NRST", "b": "GND"}, {}, "SW-SMD-4P", "C318884", 0))
    elements.append(make_el("R_RST", "resistor", 420, 1200, {"a": "3V3", "b": "NRST"}, {"resistance": 10000}, "R_0402", "C25744", 0))
    elements.append(make_el("SW_BOOT", "push-button", 760, 1200, {"a": "BOOT0", "b": "3V3"}, {}, "SW-SMD-4P", "C318884", 0))
    elements.append(make_el("R_BOOT", "resistor", 920, 1200, {"a": "BOOT0", "b": "GND"}, {"resistance": 10000}, "R_0402", "C25744", 0))
    elements.append(make_el("SW_MODE", "push-button", 1260, 1200, {"a": "KEY_MODE", "b": "GND"}, {}, "SW-SMD-4P", "C318884", 0))
    elements.append(make_el("R_MODE", "resistor", 1420, 1200, {"a": "3V3", "b": "KEY_MODE"}, {"resistance": 10000}, "R_0402", "C25744", 0))
    elements.append(make_el(
        "J_SWD", "pin-header-4", 2100, 1200,
        {"p1": "3V3", "p2": "SWDIO", "p3": "SWCLK", "p4": "GND"},
        footprint="PinHeader_1x4_P2.54mm", lcsc="C492401", sheet=0,
    ))

    # =========================================================================
    # PAGE 1: 32×8 红色 LED 点阵（256 颗 0402，C84256）
    # =========================================================================
    module_boxes.extend([
        {"title": "LEFT 16x8 RED LED MATRIX (128x 0402 C84256 -> U2 HT16K33A @ 0x70)", "x": 60, "y": 60, "w": 1340, "h": 1320, "sheet": 1},
        {"title": "RIGHT 16x8 RED LED MATRIX (128x 0402 C84256 -> U3 HT16K33A @ 0x71)", "x": 1420, "y": 60, "w": 1340, "h": 1320, "sheet": 1},
    ])
    for r in range(8):
        for c in range(32):
            if c < 16:
                row_net = f"L_ROW{r}"
                col_net = f"L_COL{c}"
                sx = 120 + c * 80
            else:
                row_net = f"R_ROW{r}"
                col_net = f"R_COL{c - 16}"
                sx = 1480 + (c - 16) * 80
            sy = 160 + r * 150
            elements.append(make_el(
                f"D_R{r}_C{c}",
                "led",
                sx,
                sy,
                {"anode": row_net, "cathode": col_net},
                {"color": "red", "vf": 2.0},
                footprint="LED_0402",
                lcsc="C84256",
                sheet=1,
            ))

    doc = {
        "schema": "zsch/1",
        "name": "prompt-badge",
        "title": "提示符徽章 · 32x8 0402 LED 点阵 (CH32V203C8T6 + 2xHT16K33A + LSM6DS3TR-C)",
        "width": 2840,
        "height": 1520,
        "grid": 20,
        "sheets": ["1. 主控·供电·传感·驱动", "2. 32×8 LED 点阵 (256×0402)"],
        "module_boxes": module_boxes,
        "elements": elements,
        "wires": [],
        "labels": [],
    }
    return doc


def main():
    out = Path(__file__).resolve().parent / "badge.zsch.json"
    doc = build_badge_schematic()
    out.write_text(json.dumps(doc, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    print(f"Generated {out}: {len(doc['elements'])} components across {len(doc['sheets'])} pages.")


if __name__ == "__main__":
    main()
