---
title: 片上外设与总线时序
description: GPIO、I²C 位级时序、SPI、UART、PWM 与 ADC 闭环建模说明
---

`zhul-simulation` 对常用片上外设提供寄存器级与总线时序级建模，确保真实驱动代码（包括轮询状态标志与中断服务）可以原样运行。

## GPIO（通用输入输出）

- **STM32F103**：支持 `CRL` / `CRH`、`IDR`、`ODR`、`BSRR`（遵循 RM0008 `BSx` 优先于 `BRx`）、`BRR`。
- **模式与电平双事件**：
  - `gpio_mode`：写入 `CRL`/`CRH` 将引脚在输入 ↔ 推挽输出 ↔ 开漏输出间切换时立即记录当前驱动模式与 `ODR` 电平；
  - `gpio`：输出电平翻转时记录时间戳与新电平。
- **外部输入回读**：在联合仿真模式下，外部电路求解出的节点电压会按阈值写回 `IDR` / `PINx`，按键与分压电路可被固件真实读到。

## I²C（位级真实总线时序）

- **寄存器语义**：遵循 RM0008 第 26 章，`CR1.START`/`CR1.STOP` 硬件自清，`SR1.SB`/`ADDR`/`TXE`/`BTF`/`RXNE`/`AF` 与 `SR2.MSL`/`BUSY` 严格同步，先读 `SR1` 再读 `SR2` 清除 `ADDR`。
- **真实 SCL 周期换算**：按固件写入的 `CR2.FREQ` 与 `CCR`（标准模式 / 快速模式 `DUTY=0` 或 `DUTY=1`）计算 SCL 高低电平周期。例如 72 MHz 内核、APB1 36 MHz、快速模式 `CCR = 30` 对应标准 400 kHz（低 `1667 ns` / 高 `833 ns`）。
- **位级波形事件（`i2c_line`）**：每个字节按 `START → 8 位数据（MSB 在先）→ ACK/NACK → STOP` 在总线时间线上输出纳秒级 `scl`/`sda` 跳变；在移位完成前 `TXE`/`BTF` 不会提前置位，固件耗时与真实示波器一致。
- **从机地址注入**：通过 `--inject-i2c-slave <addr>:<bytes>`（GUI 对场景中的 SSD1306 自动注册），地址匹配返回 ACK，不匹配如实返回 NACK。

## ADC（模数转换闭环）

- **STM32**：支持 `ADC1` 校准自清、触发转换、读取 `DR` 与 `inject: [{ kind: "adc.value", series: [...] }]` 序列注入。
- **AVR ATmega328P**：支持 `ADCSRA.ADSC` 启动、按 `ADPS` 分频计算 13 个 ADC 时钟的转换耗时、写入 `ADCL`/`ADCH` 与 `ADIF`。
- **桌面端电路闭环**：在 `zs-gui` 中运行 AVR 仿真前，会自动对原理图做直流求解，把 `PC0`–`PC5` 节点电压按 $\text{ADC} = \text{round}(V_{\text{in}} \times 1024 / V_{\text{ref}})$ 注入对应通道。

## SPI / UART / PWM / 定时器

- **SPI**：写 `DR` 同步完成 MOSI/MISO 字节交换，支持从机应答脚本注入与 `spi` 事件记录。
- **UART**：支持 TX 文本行聚合（`uart_line`）与 RX 脚本延迟注入（`uart.rx`）。
- **SysTick & Timer**：支持 STM32 SysTick 周期中断、AVR Timer0/1/2 溢出中断与 PWM 占空比事件（`pwm_duty`）。
