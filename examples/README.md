# zhul-simulation 内置示例工程

每个示例目录均包含完整的 **ZL 源码（`main.zl`）**、**真实编译固件产物（`firmware/*.hex` / `*.bin`）**、**原理图（`circuit.zsch.json`）**、**求解网表（`circuit.znet.json`）** 与 **仿真轨迹（`circuit.circuit.jsonl`）**，可在 GUI 工具栏点击 **「示例」** 一键切换体验。

| 示例目录 | MCU 型号 | 固件产物 | 演示内容 |
| --- | --- | --- | --- |
| [`stm32-chaser`](stm32-chaser/) | `STM32F103C8T6` (ARM Cortex-M3) | `firmware/app.hex` / `app.bin` | 4 路流水灯（`PC13 → PB12 → PB13 → PB0` 每 200ms 依次点亮 4 颗 LED） |
| [`stm32-ssd1306`](stm32-ssd1306/) | `STM32F103C8T6` (ARM Cortex-M3) | `firmware/app.hex` / `app.bin` | I²C1 (`PB6/PB7` + `4.7kΩ` 上拉) 驱动 `SSD1306 128×64 OLED`（0x3C） |
| [`esp32s3-blink`](esp32s3-blink/) | `ESP32-S3` (Xtensa LX7) | `firmware/app.hex` / `app.bin` | `GPIO45` LED 闪烁 + `UART0` 输出 `S3-OK`（由 `zl-cgen-xtensa` 原生后端生成） |
| [`avr-adc`](avr-adc/) | `ATmega328P` (AVR 8-bit) | `firmware/adc.hex` | `5V` 分压 + `100nF` RC 滤波 → `PC0/ADC0` 采样 → 过 `2.5V` 阈值点亮 `PB3` LED |

## 在 GUI 中打开

```bash
# 直接打开任意示例，或在工具栏点击「示例」随时切换
./gui/target/release/zs-gui examples/stm32-chaser/circuit.zsch.json
./gui/target/release/zs-gui examples/stm32-ssd1306/circuit.zsch.json
./gui/target/release/zs-gui examples/esp32s3-blink/circuit.zsch.json
./gui/target/release/zs-gui examples/avr-adc/circuit.zsch.json
```
