---
title: 文件格式与数据契约
description: zsch/1 原理图、znet/1 网表与 trace.jsonl 事件流规范
---

`zhul-simulation` 所有持久化与交换文件均采用可读的 JSON / JSONL / YAML 格式，方便版本控制、脚本生成与 AI Agent 直接读写。

## 1. 原理图场景（`*.zsch.json`，`zsch/1`）

```json
{
  "format": "zsch/1",
  "sheet": { "w": 1160, "h": 820, "grid": 20, "symbol_scale": 4.0 },
  "elements": [
    {
      "id": "U1",
      "component": "mcu.stm32f103c8t6",
      "symbol": "mcu.box",
      "x": 200, "y": 500, "rotation": 0,
      "pins": { "VDD": "V33", "GND": "GND", "PB6": "I2C_SCL", "PB7": "I2C_SDA" },
      "firmware": "firmware/app.hex"
    }
  ],
  "nets": {
    "V33": ["V1.pos", "R1.a", "R2.a", "U1.VDD", "U2.vcc"],
    "GND": ["V1.neg", "U1.GND", "U2.gnd"]
  },
  "io_v": 3.3
}
```

## 2. 电气网表（`*.znet.json`，`znet/1`）

供 `zs net` 求解节点电压、支路电流与 LED 亮度，详见 [电气求解器 zs-net](/cores/circuit-solver)。

## 3. 仿真事件流（`*.trace.jsonl`）

每行一条 JSON 事件，按虚拟时间升序记录：

| `kind` | 关键字段 | 含义 |
|---|---|---|
| `image_loaded` | `format`, `bytes`, `entry` | 固件镜像装载完成 |
| `mcu_reset` | `sp`, `reset`, `clock_hz` | MCU 复位与初始栈顶/入口 |
| `gpio_mode` | `t_us`, `port`, `pin`, `mode`, `level` | 引脚在输入 / 推挽 / 开漏间切换 |
| `gpio` | `t_us`, `port`, `pin`, `level` | GPIO 输出电平翻转 |
| `i2c` | `t_us`, `port`, `addr`, `dir`, `byte`, `ack` | I²C 字节级事务与应答 |
| `i2c_line` | `t_us`, `t_ns`, `port`, `line`, `level` | I²C SCL/SDA 位级纳秒跳变 |
| `spi` | `t_us`, `port`, `mosi`, `miso` | SPI 字节交换 |
| `uart_line` | `t_us`, `port`, `text`, `partial` | UART 串口输出行 |
| `pwm_duty` | `t_us`, `timer`, `channel`, `compare`, `period` | PWM 占空比写入 |
| `adc_sample` | `t_us`, `channel`, `value` | ADC 采样结果 |
| `run_stop` | `t_us`, `reason`, `instructions`, `cycles` | 仿真停止原因与统计 |
| `summary` | `t_us`, `instructions`, `cycles`, `faults` | 汇总行 |
