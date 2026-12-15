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


def make_el(eid, comp, x, y, pins, params=None, footprint=None, lcsc=None, rotation=0):
    e = {
        "id": eid,
        "component": comp,
        "x": float(x),
        "y": float(y),
        "rotation": rotation,
        "pins": pins,
        "params": params or {},
    }
    if footprint:
        e["footprint"] = footprint
    if lcsc:
        e["lcsc"] = lcsc
    return e


def build_badge_schematic():
    elements = []
    module_boxes = [
        {"title": "1. USB-C POWER & 3V3 LDO (VBUS -> 0.75A PTC -> 5V -> ME6211 3V3)", "x": 80, "y": 80, "w": 840, "h": 420},
        {"title": "2. MCU CORE — CH32V203C8T6 (LQFP-48) + 12MHz XTAL", "x": 920, "y": 80, "w": 880, "h": 920},
        {"title": "3. DUAL I2C PULL-UPS (4.7k -> 5V) & DUAL HT16K33A LED DRIVERS", "x": 1800, "y": 80, "w": 920, "h": 920},
        {"title": "4. LSM6DS3TR-C 6-AXIS IMU (SPI)", "x": 80, "y": 500, "w": 840, "h": 500},
        {"title": "5. RESET / BOOT / MODE KEYS & 1x4 SWD DEBUG HEADER", "x": 80, "y": 1000, "w": 2640, "h": 420},
        {"title": "6. 32x8 RED LED MATRIX (256x 0402 C84256: LEFT 16x8 -> U2, RIGHT 16x8 -> U3)", "x": 80, "y": 1440, "w": 2640, "h": 760},
    ]

    # 1. USB-C + CC 5.1k + 0.75A PTC + ME6211 3.3V + 滤波电容
    elements.append(make_el(
        "J1", "usb-c", 220, 260,
        {"vbus": "VBUS", "gnd": "GND", "cc1": "USB_CC1", "cc2": "USB_CC2", "dp": "USB_DP", "dm": "USB_DM"},
        footprint="USB-C-16P", lcsc="C2765186",
    ))
    elements.append(make_el("R_CC1", "resistor", 360, 200, {"a": "USB_CC1", "b": "GND"}, {"resistance": 5100}, "R_0402", "C25905"))
    elements.append(make_el("R_CC2", "resistor", 360, 320, {"a": "USB_CC2", "b": "GND"}, {"resistance": 5100}, "R_0402", "C25905"))
    elements.append(make_el("F1", "ptc-fuse", 500, 220, {"a": "VBUS", "b": "5V"}, {"hold_current": 0.75}, "PTC_1206", "C70058"))
    elements.append(make_el("C_IN", "capacitor", 500, 360, {"pos": "5V", "neg": "GND"}, {"capacitance": 1e-5}, "C_0603", "C15850"))
    elements.append(make_el(
        "U4", "me6211", 680, 260,
        {"vin": "5V", "gnd": "GND", "en": "5V", "vout": "3V3"},
        footprint="SOT-23-5", lcsc="C82942",
    ))
    elements.append(make_el("C_OUT", "capacitor", 820, 360, {"pos": "3V3", "neg": "GND"}, {"capacitance": 1e-5}, "C_0603", "C15850"))

    # 2. 主控 CH32V203C8T6 + 12MHz 晶振 + 负载/去耦电容
    elements.append(make_el(
        "U1", "mcu.ch32v203c8t6", 1360, 520,
        {
            "VDD": "3V3", "GND": "GND",
            "OSCIN": "XTAL_IN", "OSCOUT": "XTAL_OUT",
            "NRST": "NRST", "BOOT0": "BOOT0",
            "PB0": "KEY_MODE", "PC13": "IMU_INT1",
            "PA4": "IMU_CS", "PA5": "SPI_SCK", "PA6": "SPI_MISO", "PA7": "SPI_MOSI",
            "PA11": "USB_DM", "PA12": "USB_DP",
            "PA13": "SWDIO", "PA14": "SWCLK",
            "PB6": "I2C1_SCL", "PB7": "I2C1_SDA",
            "PB10": "I2C2_SCL", "PB11": "I2C2_SDA",
        },
        footprint="LQFP-48", lcsc="C3029601",
    ))
    elements.append(make_el("Y1", "crystal", 1080, 240, {"x1": "XTAL_IN", "x2": "XTAL_OUT"}, {"freq_hz": 12000000}, "SMD-3225", "C13738"))
    elements.append(make_el("C_X1", "capacitor", 1020, 380, {"pos": "XTAL_IN", "neg": "GND"}, {"capacitance": 2e-11}, "C_0402", "C1648"))
    elements.append(make_el("C_X2", "capacitor", 1140, 380, {"pos": "XTAL_OUT", "neg": "GND"}, {"capacitance": 2e-11}, "C_0402", "C1648"))
    for i in range(1, 5):
        elements.append(make_el(f"C_D{i}", "capacitor", 1000 + i * 90, 880, {"pos": "3V3", "neg": "GND"}, {"capacitance": 1e-7}, "C_0402", "C1525"))

    # 3. 两颗 HT16K33A（各管 16×8 半屏）+ 4 颗 4.7k 上拉接 5V
    elements.append(make_el("R_I2C1_SCL", "resistor", 1920, 180, {"a": "5V", "b": "I2C1_SCL"}, {"resistance": 4700}, "R_0402", "C25900"))
    elements.append(make_el("R_I2C1_SDA", "resistor", 2060, 180, {"a": "5V", "b": "I2C1_SDA"}, {"resistance": 4700}, "R_0402", "C25900"))
    elements.append(make_el("R_I2C2_SCL", "resistor", 2320, 180, {"a": "5V", "b": "I2C2_SCL"}, {"resistance": 4700}, "R_0402", "C25900"))
    elements.append(make_el("R_I2C2_SDA", "resistor", 2460, 180, {"a": "5V", "b": "I2C2_SDA"}, {"resistance": 4700}, "R_0402", "C25900"))

    u2_pins = {"vdd": "5V", "gnd": "GND", "scl": "I2C1_SCL", "sda": "I2C1_SDA"}
    for r in range(8):
        u2_pins[f"com{r}"] = f"L_ROW{r}"
    for c in range(16):
        u2_pins[f"row{c}"] = f"L_COL{c}"
    elements.append(make_el("U2", "ht16k33a", 2020, 580, u2_pins, {"i2c_addr": 112}, "SOP-28", "C5145368"))

    u3_pins = {"vdd": "5V", "gnd": "GND", "scl": "I2C2_SCL", "sda": "I2C2_SDA"}
    for r in range(8):
        u3_pins[f"com{r}"] = f"R_ROW{r}"
    for c in range(16):
        u3_pins[f"row{c}"] = f"R_COL{c}"
    elements.append(make_el("U3", "ht16k33a", 2480, 580, u3_pins, {"i2c_addr": 113}, "SOP-28", "C5145368"))
    elements.append(make_el("C_HT1", "capacitor", 2020, 920, {"pos": "5V", "neg": "GND"}, {"capacitance": 1e-7}, "C_0402", "C1525"))
    elements.append(make_el("C_HT2", "capacitor", 2480, 920, {"pos": "5V", "neg": "GND"}, {"capacitance": 1e-7}, "C_0402", "C1525"))

    # 4. LSM6DS3TR-C 六轴 IMU（SPI）
    elements.append(make_el(
        "U5", "lsm6ds3tr-c", 460, 740,
        {
            "vdd": "3V3", "vddio": "3V3", "gnd": "GND",
            "cs": "IMU_CS", "scl": "SPI_SCK", "sda": "SPI_MOSI", "sdo": "SPI_MISO",
            "sdx": "GND", "scx": "GND", "int1": "IMU_INT1",
        },
        footprint="LGA-14", lcsc="C365732",
    ))
    elements.append(make_el("C_IMU", "capacitor", 240, 740, {"pos": "3V3", "neg": "GND"}, {"capacitance": 1e-7}, "C_0402", "C1525"))

    # 5. RESET / BOOT / MODE 按键 + 1x4 SWD 排针
    elements.append(make_el("SW_RST", "push-button", 260, 1200, {"a": "NRST", "b": "GND"}, {}, "SW-SMD-4P", "C318884"))
    elements.append(make_el("R_RST", "resistor", 420, 1200, {"a": "3V3", "b": "NRST"}, {"resistance": 10000}, "R_0402", "C25744"))
    elements.append(make_el("SW_BOOT", "push-button", 760, 1200, {"a": "BOOT0", "b": "3V3"}, {}, "SW-SMD-4P", "C318884"))
    elements.append(make_el("R_BOOT", "resistor", 920, 1200, {"a": "BOOT0", "b": "GND"}, {"resistance": 10000}, "R_0402", "C25744"))
    elements.append(make_el("SW_MODE", "push-button", 1260, 1200, {"a": "KEY_MODE", "b": "GND"}, {}, "SW-SMD-4P", "C318884"))
    elements.append(make_el("R_MODE", "resistor", 1420, 1200, {"a": "3V3", "b": "KEY_MODE"}, {"resistance": 10000}, "R_0402", "C25744"))
    elements.append(make_el(
        "J_SWD", "swd-debug", 2100, 1200,
        {"vcc": "3V3", "swdio": "SWDIO", "swclk": "SWCLK", "gnd": "GND"},
        footprint="PinHeader_1x4_P2.54mm", lcsc="C492401",
    ))

    # 6. 32×8 红色 LED 点阵（256 颗 0402，C84256）
    for r in range(8):
        for c in range(32):
            if c < 16:
                row_net = f"L_ROW{r}"
                col_net = f"L_COL{c}"
            else:
                row_net = f"R_ROW{r}"
                col_net = f"R_COL{c - 16}"
            sx = 140 + c * 80
            sy = 1520 + r * 80
            elements.append(make_el(
                f"D_R{r}_C{c}",
                "led",
                sx,
                sy,
                {"anode": row_net, "cathode": col_net},
                {"vf": 2.0},
                footprint="LED_0402",
                lcsc="C84256",
            ))

    # 自动聚合完整 nets 字典与 remote_nets（模块化标签连线，保证原理图 ERC = 0）
    nets = {}
    for el in elements:
        for pid, net_name in el["pins"].items():
            if net_name:
                nets.setdefault(net_name, []).append(f"{el['id']}.{pid}")

    doc = {
        "format": "zsch/1",
        "sheet": {
            "w": 2840.0,
            "h": 2280.0,
            "grid": 20,
            "symbol_scale": 4.0,
        },
        "page_name": "提示符徽章 (32×8 LED)",
        "title_block": {
            "title": "提示符徽章 · 32×8 0402 LED 点阵",
            "subtitle": "CH32V203C8T6 + 2×HT16K33A + LSM6DS3TR-C + USB-C (4L 96.5×49.5mm)",
            "company": "Zhul Hardware Lab",
            "author": "周工",
            "rev": "V1.0",
            "date": "2026-12-15",
            "size": "A2",
            "sheet_no": "1 / 1",
        },
        "module_boxes": module_boxes,
        "elements": elements,
        "nets": nets,
        "remote_nets": sorted(nets.keys()),
        "wires": [],
        "labels": [],
        "no_connects": ["U4.nc", "U5.int2"],
    }
    return doc


def main():
    out = Path(__file__).resolve().parent / "badge.zsch.json"
    doc = build_badge_schematic()
    out.write_text(json.dumps(doc, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    print(f"Generated {out}: {len(doc['elements'])} components (format=zsch/1).")


if __name__ == "__main__":
    main()
