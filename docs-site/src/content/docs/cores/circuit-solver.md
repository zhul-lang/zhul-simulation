---
title: 电气求解器 zs-net
description: znet/1 网表格式、节点电压/支路电流求解与引脚驱动模型
---

`zs-net` 是内置的零依赖电路网络求解器，负责将 MCU 引脚驱动状态与外围电路（电源、电阻、电容、电感、LED）联立求解，输出每个节点的精确电压、每条支路的电流与 LED 亮度。

## 支持的引脚驱动模式

| 驱动类型 | `drive` 字段值 | 等效电气模型 |
|---|---|---|
| 推挽高电平 | `pushpull_high` | 经内阻接 `io_v` |
| 推挽低电平 | `pushpull_low` | 经内阻接 `GND` |
| 开漏高电平（释放） | `opendrain_high` | 高阻释放（靠外部上拉电阻拉高） |
| 开漏低电平（拉低） | `opendrain_low` | 经内阻拉低至 `GND` |
| 上拉输入 | `input_pullup` | 经弱上拉电阻接 `io_v` |
| 下拉输入 | `input_pulldown` | 经弱下拉电阻接 `GND` |
| 模拟输入 / 高阻 | `analog` / `highz` | 高阻输入，不扰动外部节点电压 |

## `znet/1` 网表示例

```json
{
  "format": "znet/1",
  "ground": "GND",
  "io_v": 3.3,
  "elements": [
    { "id": "V1", "kind": "vsource", "pins": ["V33", "GND"], "voltage_v": 3.3 },
    { "id": "R1", "kind": "resistor", "pins": ["V33", "LED0_A"], "resistance_ohm": 330 },
    { "id": "D1", "kind": "led", "pins": ["LED0_A", "CH0"], "forward_voltage_v": 2.0 }
  ],
  "pins": [
    { "id": "PC13", "node": "CH0", "drive": "pushpull_low" }
  ]
}
```

## 命令行调用

```bash
# 对 znet/1 网表执行直流求解并输出 JSON 结果
zs net examples/stm32-chaser/circuit.znet.json --json

# 从原理图场景文件直接导出 znet/1 网表
zs-gui --export-znet out.znet.json examples/stm32-chaser/circuit.zsch.json .
```

输出包含：
- `nodes`：每个网络的电压（V）；
- `elements`：每个元件两端压降（`voltage_v`）、电流（`current_a`）与 LED 归一化亮度（`brightness`）；
- `pins`：每个 MCU 引脚的实测电压与逻辑电平（`high` / `low` / `unknown`）。
