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
    # =========================================================================
    # PAGE 1: 主控·供电·传感·驱动（32 个核心器件，模块化分页 + 远程网络标签，零乱线、极速流畅）
    # =========================================================================
    p1_elements = []
    p1_modules = [
        {"title": "1. USB-C POWER & 3V3 LDO", "subtitle": "VBUS -> 0.75A PTC -> 5V -> ME6211 3V3", "x": 40, "y": 40, "w": 920, "h": 460, "color": "#475569", "dashed": False},
        {"title": "2. MCU CORE", "subtitle": "CH32V203C8T6 (LQFP-48) + 12MHz XTAL", "x": 960, "y": 40, "w": 840, "h": 980, "color": "#475569", "dashed": False},
        {"title": "3. DUAL HT16K33A LED DRIVERS", "subtitle": "Dual I2C (4.7k -> 5V) · 0x70 Left / 0x71 Right", "x": 1800, "y": 40, "w": 1000, "h": 980, "color": "#475569", "dashed": False},
        {"title": "4. LSM6DS3TR-C 6-AXIS IMU", "subtitle": "SPI Bus (3.3V)", "x": 40, "y": 500, "w": 920, "h": 520, "color": "#475569", "dashed": False},
        {"title": "5. KEYS & SWD DEBUG", "subtitle": "RESET / BOOT / MODE + 1x4 SWD Header", "x": 40, "y": 1020, "w": 2760, "h": 420, "color": "#475569", "dashed": False},
    ]

    # 1. USB-C + CC 5.1k + 0.75A PTC + ME6211 3.3V + 滤波电容
    p1_elements.append(make_el(
        "J1", "usb-c", 220, 260,
        {"vbus": "VBUS", "gnd": "GND", "cc1": "USB_CC1", "cc2": "USB_CC2", "dp": "USB_DP", "dm": "USB_DM"},
        footprint="USB-C-16P", lcsc="C2765186",
    ))
    p1_elements.append(make_el("R_CC1", "resistor", 380, 180, {"a": "USB_CC1", "b": "GND"}, {"resistance": 5100}, "R_0402", "C25905"))
    p1_elements.append(make_el("R_CC2", "resistor", 380, 320, {"a": "USB_CC2", "b": "GND"}, {"resistance": 5100}, "R_0402", "C25905"))
    p1_elements.append(make_el("F1", "ptc-fuse", 540, 200, {"a": "VBUS", "b": "5V"}, {"hold_current": 0.75}, "PTC_1206", "C70058"))
    p1_elements.append(make_el("C_IN", "capacitor", 540, 360, {"pos": "5V", "neg": "GND"}, {"capacitance": 1e-5}, "C_0603", "C15850"))
    p1_elements.append(make_el(
        "U4", "me6211", 720, 240,
        {"vin": "5V", "gnd": "GND", "en": "5V", "vout": "3V3"},
        footprint="SOT-23-5", lcsc="C82942",
    ))
    p1_elements.append(make_el("C_OUT", "capacitor", 860, 360, {"pos": "3V3", "neg": "GND"}, {"capacitance": 1e-5}, "C_0603", "C15850"))

    # 2. 主控 CH32V203C8T6 + 12MHz 晶振 + 负载/去耦电容
    p1_elements.append(make_el(
        "U1", "mcu.ch32v203c8t6", 1420, 520,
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
    p1_elements.append(make_el("Y1", "crystal", 1120, 220, {"x1": "XTAL_IN", "x2": "XTAL_OUT"}, {"freq_hz": 12000000}, "SMD-3225", "C13738"))
    p1_elements.append(make_el("C_X1", "capacitor", 1060, 380, {"pos": "XTAL_IN", "neg": "GND"}, {"capacitance": 2e-11}, "C_0402", "C1648"))
    p1_elements.append(make_el("C_X2", "capacitor", 1180, 380, {"pos": "XTAL_OUT", "neg": "GND"}, {"capacitance": 2e-11}, "C_0402", "C1648"))
    for i in range(1, 5):
        p1_elements.append(make_el(f"C_D{i}", "capacitor", 1020 + i * 110, 900, {"pos": "3V3", "neg": "GND"}, {"capacitance": 1e-7}, "C_0402", "C1525"))

    # 3. 两颗 HT16K33A（各管 16×8 半屏）+ 4 颗 4.7k 上拉接 5V
    p1_elements.append(make_el("R_I2C1_SCL", "resistor", 1960, 160, {"a": "5V", "b": "I2C1_SCL"}, {"resistance": 4700}, "R_0402", "C25900"))
    p1_elements.append(make_el("R_I2C1_SDA", "resistor", 2140, 160, {"a": "5V", "b": "I2C1_SDA"}, {"resistance": 4700}, "R_0402", "C25900"))
    p1_elements.append(make_el("R_I2C2_SCL", "resistor", 2420, 160, {"a": "5V", "b": "I2C2_SCL"}, {"resistance": 4700}, "R_0402", "C25900"))
    p1_elements.append(make_el("R_I2C2_SDA", "resistor", 2600, 160, {"a": "5V", "b": "I2C2_SDA"}, {"resistance": 4700}, "R_0402", "C25900"))

    u2_pins = {"vdd": "5V", "gnd": "GND", "scl": "I2C1_SCL", "sda": "I2C1_SDA"}
    for r in range(8):
        u2_pins[f"com{r}"] = f"L_ROW{r}"
    for c in range(16):
        u2_pins[f"row{c}"] = f"L_COL{c}"
    p1_elements.append(make_el("U2", "ht16k33a", 2060, 560, u2_pins, {"i2c_addr": 112}, "SOP-28", "C5145368"))

    u3_pins = {"vdd": "5V", "gnd": "GND", "scl": "I2C2_SCL", "sda": "I2C2_SDA"}
    for r in range(8):
        u3_pins[f"com{r}"] = f"R_ROW{r}"
    for c in range(16):
        u3_pins[f"row{c}"] = f"R_COL{c}"
    p1_elements.append(make_el("U3", "ht16k33a", 2540, 560, u3_pins, {"i2c_addr": 113}, "SOP-28", "C5145368"))
    p1_elements.append(make_el("C_HT1", "capacitor", 2060, 920, {"pos": "5V", "neg": "GND"}, {"capacitance": 1e-7}, "C_0402", "C1525"))
    p1_elements.append(make_el("C_HT2", "capacitor", 2540, 920, {"pos": "5V", "neg": "GND"}, {"capacitance": 1e-7}, "C_0402", "C1525"))

    # 4. LSM6DS3TR-C 六轴 IMU（SPI）
    p1_elements.append(make_el(
        "U5", "lsm6ds3tr-c", 520, 740,
        {
            "vdd": "3V3", "vddio": "3V3", "gnd": "GND",
            "cs": "IMU_CS", "scl": "SPI_SCK", "sda": "SPI_MOSI", "sdo": "SPI_MISO",
            "sdx": "GND", "scx": "GND", "int1": "IMU_INT1",
        },
        footprint="LGA-14", lcsc="C365732",
    ))
    p1_elements.append(make_el("C_IMU", "capacitor", 240, 740, {"pos": "3V3", "neg": "GND"}, {"capacitance": 1e-7}, "C_0402", "C1525"))

    # 5. RESET / BOOT / MODE 按键 + 1x4 SWD 排针
    p1_elements.append(make_el("SW_RST", "push-button", 240, 1220, {"a": "NRST", "b": "GND"}, {}, "SW-SMD-4P", "C318884"))
    p1_elements.append(make_el("R_RST", "resistor", 440, 1220, {"a": "3V3", "b": "NRST"}, {"resistance": 10000}, "R_0402", "C25744"))
    p1_elements.append(make_el("SW_BOOT", "push-button", 780, 1220, {"a": "BOOT0", "b": "3V3"}, {}, "SW-SMD-4P", "C318884"))
    p1_elements.append(make_el("R_BOOT", "resistor", 980, 1220, {"a": "BOOT0", "b": "GND"}, {"resistance": 10000}, "R_0402", "C25744"))
    p1_elements.append(make_el("SW_MODE", "push-button", 1320, 1220, {"a": "KEY_MODE", "b": "GND"}, {}, "SW-SMD-4P", "C318884"))
    p1_elements.append(make_el("R_MODE", "resistor", 1520, 1220, {"a": "3V3", "b": "KEY_MODE"}, {"resistance": 10000}, "R_0402", "C25744"))
    p1_elements.append(make_el(
        "J_SWD", "swd-debug", 2200, 1220,
        {"vcc": "3V3", "swdio": "SWDIO", "swclk": "SWCLK", "gnd": "GND"},
        footprint="PinHeader_1x4_P2.54mm", lcsc="C492401",
    ))

    # =========================================================================
    # PAGE 2: 32×8 红色 LED 点阵（256 颗 0402，独立分页 + 远程网络标签，清晰无缠线）
    # =========================================================================
    p2_elements = []
    p2_modules = [
        {"title": "LEFT 16x8 RED LED MATRIX", "subtitle": "128x 0402 C84256 -> U2 HT16K33A (0x70)", "x": 40, "y": 40, "w": 1360, "h": 1400, "color": "#475569", "dashed": False},
        {"title": "RIGHT 16x8 RED LED MATRIX", "subtitle": "128x 0402 C84256 -> U3 HT16K33A (0x71)", "x": 1420, "y": 40, "w": 1360, "h": 1400, "color": "#475569", "dashed": False},
    ]
    for r in range(8):
        for c in range(32):
            if c < 16:
                row_net = f"L_ROW{r}"
                col_net = f"L_COL{c}"
                sx = 100 + c * 82
            else:
                row_net = f"R_ROW{r}"
                col_net = f"R_COL{c - 16}"
                sx = 1480 + (c - 16) * 82
            sy = 160 + r * 160
            p2_elements.append(make_el(
                f"D_R{r}_C{c}",
                "led",
                sx,
                sy,
                {"anode": row_net, "cathode": col_net},
                {"vf": 2.0},
                footprint="LED_0402",
                lcsc="C84256",
            ))

    def build_nets(elems):
        m = {}
        for el in elems:
            for pid, net_name in el["pins"].items():
                if net_name:
                    m.setdefault(net_name, []).append(f"{el['id']}.{pid}")
        return m

    p1_nets = build_nets(p1_elements)
    p2_nets = build_nets(p2_elements)

    doc = {
        "format": "zsch/1",
        "sheet": {
            "w": 2840.0,
            "h": 1520.0,
            "grid": 20,
            "symbol_scale": 4.0,
        },
        "page_name": "1. 主控·供电·传感·驱动",
        "title_block": {
            "title": "提示符徽章 · 32×8 0402 LED 点阵",
            "subtitle": "CH32V203C8T6 + 2×HT16K33A + LSM6DS3TR-C + USB-C (4L 96.5×49.5mm)",
            "company": "Zhul Hardware Lab",
            "author": "周工",
            "rev": "V1.0",
            "date": "2026-12-15",
            "size": "A2",
            "sheet_no": "1 / 2",
        },
        "modules": p1_modules,
        "elements": p1_elements,
        "nets": p1_nets,
        "label_nets": sorted(p1_nets.keys()),
        "no_connects": ["U4.nc", "U5.int2"],
        "extra_pages": [
            {
                "name": "2. 32×8 LED 点阵 (256×0402)",
                "elements": p2_elements,
                "nets": p2_nets,
                "label_nets": sorted(p2_nets.keys()),
                "modules": p2_modules,
            }
        ],
    }
    return doc


def main():
    out = Path(__file__).resolve().parent / "badge.zsch.json"
    doc = build_badge_schematic()
    out.write_text(json.dumps(doc, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    total = len(doc["elements"]) + sum(len(p["elements"]) for p in doc["extra_pages"])
    print(f"Generated {out}: {total} components across {1 + len(doc['extra_pages'])} clean modular pages.")


if __name__ == "__main__":
    main()
