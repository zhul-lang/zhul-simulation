---
title: 多架构执行核矩阵
description: zhul-simulation 内置指令级执行核与外设支持一览
---

`zhul-simulation` 的所有指令执行核均使用纯 Rust 编写，**零外部 crate 依赖**，直接执行已编译好的真实固件镜像（Intel HEX / SREC / Raw BIN / ELF）。

## 支持矩阵

| 指令集 | 内核 crate | 代表芯片 | 默认主频 | 已支持能力 | 状态 |
|---|---|---|---|---|---|
| **ARMv7-M (Thumb / Thumb-2)** | `zs-core` | STM32F103C8T6 | 72 MHz | 完整 16/32 位 Thumb-2 算术/逻辑/移位/分支/访存、SysTick、NVIC、GPIO（含模式检测）、I²C（位级时序）、SPI、UART、PWM、ADC、DWT_CYCCNT、实时流式输出 | 稳定 |
| **AVR 8-bit** | `zs-avr` | ATmega328P (Arduino Uno) | 16 MHz | AVR 核心指令集、Timer0/1/2、PWM、UART、ADC（支持外部电路分压注入）、GPIO 联合仿真与回读、实时流式输出 | 稳定 |
| **MCS-51 (8051)** | `zs-mcs51` | STC8H8K64U | 24 MHz | 8051 指令集、SFR、GPIO 端口、Timer、UART 收发 | 稳定 |
| **Xtensa LX7** | `zs-xtensa` | ESP32-S3 | 240 MHz | Xtensa 核心指令子集、GPIO 输出翻转、HEX/ELF 镜像加载 | 演进中 |
| **RISC-V RV32IMC** | 规划中 | ESP32-C3 / CH32V003 / GD32VF103 | — | 社区共建计划中，欢迎提交 PR | 开发中 |

## 确定性执行保证

- **固定周期换算**：每条指令推进确定的虚拟时钟周期（`VirtualTime`），与宿主机 CPU 速度无关。
- **同输入逐字节一致**：在相同固件镜像、电路网表与注入配置下，连续多次运行产出的 `trace.jsonl` 逐字节完全一致。
- **不静默吞错**：遇到非法向量表、越界访存或未建模外设寄存器时，立即停止并输出结构化诊断码与当前 `PC` / `LR` / 寄存器现场。
