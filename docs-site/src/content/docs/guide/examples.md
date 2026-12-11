---
title: 内置示例导览
description: 开箱即用的完整电路 + zhul 源码 + 预编译固件示例
---

仓库的 `examples/` 目录内置了多个完整可运行的示例项目，每个目录均包含原理图 `circuit.zsch.json`、网表 `circuit.znet.json`、`main.zl` 源码与已编译好的 `firmware/*.hex`，既可以直接在 `zs-gui` 顶部 **「项目」** 菜单一键切换，也可以通过命令行打开。

## 示例一览

| 示例 | 路径 | 目标芯片 | 展示能力 |
|---|---|---|---|
| **STM32 四路流水灯** | `examples/stm32-chaser` | STM32F103C8T6 | `every 200ms` 周期任务、GPIO 推挽输出、板载 PC13 低电平点亮 + 三路高电平点亮、事件级方波 |
| **STM32 + SSD1306 OLED** | `examples/stm32-ssd1306` | STM32F103C8T6 | 400 kHz I²C 主机真实位级时序、4.7 kΩ 上拉、SSD1306 128×64 GDDRAM 像素解码与显示 |
| **AVR ADC 分压采样** | `examples/avr-adc` | ATmega328P | 5 V 电阻分压（10 kΩ / 30 kΩ → 3.75 V）、电路求解自动注入 10-bit ADC 码、超半量程点亮 LED |
| **ESP32-S3 GPIO 闪烁** | `examples/esp32s3-blink` | ESP32-S3 | Xtensa LX7 固件镜像加载与 GPIO 电平翻转 |
| **8051 基础 LED** | `gui/scenes/led.zsch.json` | STC8H8K64U | 8051 最小 LED 驱动回路与网表求解 |

## 推荐体验路径

### 1. STM32 四路流水灯（实时动画 + 波形）

```bash
./gui/target/release/zs-gui examples/stm32-chaser/circuit.zsch.json .
```

- 右键 `LED0_A` ~ `LED3_A` 添加探针。
- 选中 `U1`，设置步长 `200ms`、时长 `5s`，点击 **「运行仿真」**。
- 可实时看到 `D1 → D2 → D3 → D4` 依次亮起，底部波形呈现精确的 200 ms 阶梯方波。

### 2. STM32 + SSD1306 OLED（真实 I²C 波形 + 像素屏）

```bash
./gui/target/release/zs-gui examples/stm32-ssd1306/circuit.zsch.json .
```

- 右键 `I2C_SCL` 和 `I2C_SDA` 添加探针。
- 设置时长 `50ms`、步长 `5ms`，点击 **「运行仿真」**。
- `U2` OLED 屏幕在约 33 ms 内逐字节接收 1,259 字节 I²C 指令与点阵并显示 `HELLO`；在波形区用鼠标滚轮放大到微秒级，可逐位观察 START、8 位数据、ACK 与 STOP。

### 3. AVR ADC 闭环采样（改电阻直接改变固件行为）

```bash
./gui/target/release/zs-gui examples/avr-adc/circuit.zsch.json .
```

- 默认 `R1 = 10 kΩ`、`R2 = 30 kΩ`、`V1 = 5 V`，`ADC_IN = 3.75 V`（ADC 码 `768 > 512`），运行后 `PB3` 拉高点亮 `D1`。
- 选中 `R1`，在右侧电阻输入框把 `10 kΩ` 改为 `50k` 回车（`ADC_IN` 降至 `1.875 V`，ADC 码 `384`），再次点击 **「运行仿真」**，`D1` 会真实熄灭。
