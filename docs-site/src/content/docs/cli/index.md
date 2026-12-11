---
title: zs 命令行参考
description: zs 子命令、参数选项与退出码完整参考
---

`zs` 是 `zhul-simulation` 的无头命令行入口，适合脚本自动化、AI Agent 驱动与 CI 持续集成。所有核心命令均支持 `--json` 输出结构化机器可读结果。

## 子命令一览

| 命令 | 用途 |
|---|---|
| `zs run <镜像>` | 直接执行固件镜像（HEX / SREC / BIN / ELF）并输出 trace |
| `zs test [用例…]` | 运行 `case.yaml` 端到端回归用例，校验证据断言与固化 trace |
| `zs net <网表.json>` | 无头求解 `znet/1` 电气网络，输出节点电压、支路电流与 LED 亮度 |
| `zs cosim <用例.yaml>` | 固件 × 电路联合仿真（事件驱动，引脚电平双向回写） |
| `zs wave <trace.jsonl>` | 将事件流导出为交互 HTML（ECharts）、VCD（GTKWave）或 SVG/GIF 波形 |
| `zs timeline <trace.jsonl>` | 按时刻或时间区间查询可观测状态（无头时间轴回放） |
| `zs schematic <case.yaml>` | 渲染静态原理图与指定时刻电气状态 SVG |
| `zs viz <用例路径>` | 一键跑用例并生成版图 + 波形 SVG / 动图 GIF |
| `zs image <镜像>` / `zs check <镜像>` | 解析并校验固件镜像落位与向量表（不执行） |
| `zs trace <file>` / `zs trace diff <a> <b>` | 查看 trace 摘要或逐行比对两次运行差异 |
| `zs explain <诊断码>` | 解释具体诊断码的含义与排查方向 |

## 常用选项（`zs run`）

```bash
zs run app.hex \
  --mcu stm32f103c8t6 \
  --ticks-us 50000 \
  --budget 5000000 \
  --inject-i2c-slave 60:0 \
  --trace run.trace.jsonl \
  --json
```

| 选项 | 说明 |
|---|---|
| `--format <intel_hex\|srec\|raw_bin\|elf>` | 显式指定镜像格式（默认自动识别） |
| `--load-address <0x…>` / `--entry <0x…>` | 覆盖裸 BIN 加载地址或入口地址 |
| `--mcu <型号>` | 目标 MCU 型号（如 `stm32f103c8t6`） |
| `--ticks-us <N>` | 虚拟时间上限（微秒） |
| `--budget <N>` | 最大指令数预算 |
| `--inject-i2c-slave <addr>:<hex>` | 注册 I²C 合成从机（7 位地址 + 读应答字节） |
| `--trace <路径>` | 将全部事件写入 JSONL 文件 |
| `--json` | 输出 JSON 结构化摘要 |

## 退出码

| 退出码 | 含义 |
|---|---|
| `0` | 执行通过且全部断言满足 |
| `1` | 固件故障、断言失败或固化 trace 不一致 |
| `2` | 命令行参数错误或配置文件格式错误 |
