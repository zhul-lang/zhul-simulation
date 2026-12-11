---
title: 内置元器件与 1U 网格规范
description: 浏览内置 12 款元器件包及 1U 原理图符号设计规范
---

`components/` 目录存放全部内置元器件包。所有元器件均遵循统一的 **1U 网格与边缘引脚契约**，由自动化单测守卫，确保任意摆放、旋转、缩放与自动布线都整齐规范。

## 内置元器件一览

| 分类 | 目录 | 名称 | 引脚数 | 电气 / 表面能力 |
|---|---|---|---|---|
| 无源器件 | `components/resistor` | 电阻 | 2P | `zs-net` 电阻模型（默认 `1 kΩ`，支持工程单位输入） |
| 无源器件 | `components/capacitor` | 电容 | 2P | `zs-net` 电容模型（默认 `100 nF`） |
| 电源 | `components/dc-source` | 直流电压源 | 2P | `zs-net` 理想电压源（默认 `3.3 V` / `5 V`） |
| 指示与输入 | `components/led` | 发光二极管 (LED) | 2P | 正向导通压降 + 实时亮度光晕渲染 |
| 指示与输入 | `components/push-button` | 轻触按键 | 2P | 按键开关符号与交互输入 |
| 显示屏 | `components/ssd1306` | SSD1306 OLED 128×64 (4 针 I²C) | 4P | 2:1 宽体比例、底部 4 针排针、真实 128×64 GDDRAM 像素渲染 |
| 显示屏 | `components/ssd1306-spi` | SSD1306 OLED 128×64 (7 针 SPI) | 7P | 2:1 宽体比例、底部 7 针排针、`display.framebuffer` |
| 显示屏 | `components/st7789-spi` | ST7789 TFT 240×240 (8 针 SPI) | 8P | 1:1 方形屏比例、底部 8 针排针、`display.framebuffer` |
| 微控制器 | `components/stm32f103c8t6` | STM32F103C8T6 | 16P | ARM Cortex-M3 · 72 MHz · 支持加载 `.hex`/`.bin`/`.elf` |
| 微控制器 | `components/atmega328p` | ATmega328P | 16P | AVR 8-bit · 16 MHz · 支持加载 `.hex` + ADC 电路闭环 |
| 微控制器 | `components/stc8h8k64u` | STC8H8K64U | 16P | 8051 · 24 MHz · 支持加载 `.hex` |
| 微控制器 | `components/esp32s3` | ESP32-S3 | 16P | Xtensa LX7 · 240 MHz · 支持加载 `.hex`/`.elf` |

## 1U 网格与边缘引脚规范

- **网格单位**：`1U = 5 符号单位 = 20px`（默认 `symbol_scale = 4.0`）。
- **本体对齐**：元器件主体矩形的宽度、高度与四个顶点均必须是 `1U`（5 符号单位）的整数倍。
- **边缘引脚**：所有引脚必须严格从本体外边缘向外垂直伸出，长度统一为 `1U`（5 符号单位），保证引脚端点永远落在原理图整网格点上。
- **真实长宽比**：功能性模块（如 OLED 屏幕、TFT 屏幕）按实物比例与常见排针位置（底部排针）设计，便于识别与排布。
