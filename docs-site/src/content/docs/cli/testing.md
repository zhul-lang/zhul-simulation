---
title: 自动化测试与断言
description: 编写 case.yaml、assert.zs.yaml 与环境注入进行 CI 回归测试
---

`zs test` 把嵌入式固件验证变成标准 CI 门禁：每条用例由 `case.yaml`（运行配置与环境注入）、`expect/assert.zs.yaml`（断言规则）与可选的 `expect/trace.jsonl`（固化回归基准）组成。

## `case.yaml` 示例

```yaml
schema_version: "1.0"
case:
  id: "example.avr.adc_threshold"
  class: "boot"

firmware:
  image: "firmware/adc.hex"

circuit:
  netlist: "circuit.net.yaml"
  config:
    mcu:
      model: "microchip/atmega328p"
      clock_hz: 16000000
    circuit:
      supply: { vcc: 5.0, ground_net: "GND" }

inject:
  - kind: "adc.value"
    series: [768]

run:
  virtual_time_limit: "5ms"
  seed: 1

expect:
  assert: "expect/assert.zs.yaml"
```

## 支持的环境注入（`inject[]`）

| `kind` | 适用核 | 说明 |
|---|---|---|
| `adc.value` | STM32 / AVR | 注入 ADC 原始采样码序列（`series: [120, 0, 120]`） |
| `irq` | STM32 | 按周期与相位触发外部中断（`name: EXTI0, period: 250ms`） |
| `uart.rx` | STM32 | 延迟注入串口接收字节（`port: 1, at: 5ms, text: "OK\r\n"`） |
| `i2c.slave` | STM32 | 注入 I²C 从机地址与读返回字节脚本 |
| `spi.slave` | STM32 | 注入 SPI 从机返回字节脚本 |

## 常用断言类型（`assert.zs.yaml`）

```yaml
schema_version: "1.0"
assertions:
  - id: "gpio-turns-on"
    kind: "event_sequence"
    events: ["gpio:PB3=high"]
  - id: "runs-full-window"
    kind: "time_interval"
    from: "mcu_reset"
    to: "run_stop"
    min_us: 4900
    max_us: 5100
```

## 在 GitHub Actions 中运行

```yaml
- name: Run firmware simulation regression
  run: |
    cargo build --release -p zs-cli
    ./target/release/zs test tests/e2e --json
```
