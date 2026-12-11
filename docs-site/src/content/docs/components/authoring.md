---
title: 开发元器件包与表面协议
description: 编写自定义元器件包并通过解耦动态表面协议接入 GUI 渲染
---

`zhul-simulation` 采用 **元器件包与 GUI 渲染解耦** 的设计：第三方开发者无需修改 GUI 核心代码，只需在 `components/<name>/` 下提供声明文件，并在仿真轨迹中按协议输出表面状态，画布就会自动呈现动态视觉效果。

## 元器件包目录结构

```text
components/my-sensor/
├── component.yaml           # 元数据、默认参数、能力声明
└── symbols/
    └── my_sensor.module.yaml # 1U 网格符号图形与边缘引脚坐标
```

### `component.yaml` 示例

```yaml
schema_version: "1.0"
id: "display.ssd1306"
name: "SSD1306 OLED 128×64 (4P I²C)"
category: "display"
defaults:
  address: 60
params:
  address:
    description: "I²C 7-bit address"
    unit: ""
    min: 1
    max: 127
```

### `symbols/*.yaml` 示例

```yaml
schema_version: "1.0"
symbol:
  name: "ssd1306.module"
  unit_count: 1
  graphics:
    - shape: "rect"
      layer: "body"
      at: [-30, -20]
      size: [60, 40]
    - shape: "rect"
      layer: "background"
      at: [-26, -16]
      size: [52, 26]
  pins:
    - { id: "vcc", at: [-15, 25], rotation: 270, length: 5, style: "line" }
    - { id: "gnd", at: [-5, 25],  rotation: 270, length: 5, style: "line" }
    - { id: "scl", at: [5, 25],   rotation: 270, length: 5, style: "clock" }
    - { id: "sda", at: [15, 25],  rotation: 270, length: 5, style: "line" }
```

## 解耦动态表面协议（`surfaces.<elem_id>`）

在仿真快照 `Sample.surfaces` 中按元件 ID 输出以下任意一种结构，GUI 即会自动在元器件屏幕区域内实时渲染：

| 表面类型 `kind` | 适用器件 | 字段说明 |
|---|---|---|
| `display.framebuffer` | OLED / LCD / 点阵屏 | `width`, `height`, `power_on`, `rows`（点阵行 `#` 亮 `.` 灭）或 `text` |
| `display.segments` | 7 段数码管 | `mask`（bit0–bit6 对应 a–g 段）, `dp`（小数点） |
| `instrument.scope` | 虚拟示波器模块 | `channels`（多通道归一化 `[-1.0, 1.0]` 采样数组） |
| `audio.output` / `audio.input` | 扬声器 / 麦克风 | `active`, `freq_hz`, `level`（`0.0..1.0`） |

## 提交前校验

运行 GUI 测试套件中的契约单测，自动检查 1U 网格、边缘引脚与所有示例的零重叠路由：

```bash
cargo test --manifest-path gui/Cargo.toml --release all_packages_obey_unit_grid_and_edge_pin_contract
```
