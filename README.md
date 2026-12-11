<p align="center">
  <a href="https://github.com/zhul-lang/zhul-simulation">
    <img src="assets/logo.svg" width="110" height="110" alt="zhul-simulation logo" />
  </a>
</p>

<h1 align="center">zhul-simulation</h1>

<p align="center">
  <strong>面向嵌入式固件的多架构执行与电路级仿真平台（<code>zs</code>）</strong>
</p>

<p align="center">
  <a href="https://zhul-lang.github.io/zhul-simulation/"><img src="https://img.shields.io/badge/docs-zhul--simulation-10b981?style=flat-square" alt="zhul-simulation docs" /></a>
  <a href="https://zhul-lang.github.io/zhul/"><img src="https://img.shields.io/badge/ecosystem-zhul-7c3aed?style=flat-square" alt="zhul ecosystem" /></a>
  <a href="https://github.com/zhul-lang/zhul-simulation/blob/main/LICENSE-MIT"><img src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue?style=flat-square" alt="License" /></a>
</p>

---

**zhul-simulation** 是 [zhul](https://github.com/zhul-lang/zhul) 生态的独立仿真运行时与元器件系统。它直接加载已编译的固件镜像（Intel HEX / BIN / ELF）与电路网表，在确定性虚拟时间上执行指令与电气求解，输出可断言、可回归的观测结果。

## 核心特性

- **多架构固件执行核**：内置 `zs-mcs51`（8051 / STC8H）、`zs-avr`（ATmega328P）、`zs-xtensa`（ESP 系列）等指令级执行核，不依赖源码，兼容 `zhul` 与任意第三方编译器产物。
- **电气与电路联合仿真**：支持引脚电平、推挽/开漏阻抗、LED、按键、电阻/电容与基础传感器模型联合仿真（`zs-net`）。
- **确定性时间与自动化回归**：通过统一 trace 与断言脚本实现 CI 级固件端到端回归测试（`zs test`）。
- **可视化桌面端（`gui/`）**：提供电路与波形观测界面。

## 快速开始

```bash
git clone https://github.com/zhul-lang/zhul-simulation.git
cd zhul-simulation

# 运行完整测试套件
cargo test --workspace

# 构建命令行工具 zs
cargo build --release -p zs-cli
./target/release/zs --help
```

## 仓库结构

```text
zhul-simulation/
├── crates/       # 指令执行核（8051 / AVR / Xtensa）、电气求解器 zs-net 与 zs CLI
├── components/   # 元器件仿真模型（LED、按键、电阻、电容、显示/传感器等）
├── models/       # MCU 型号描述包
├── gui/          # 桌面端可视化界面与 macOS 应用图标资源
├── tests/        # 电路级与固件端到端回归用例
└── docs/         # 架构与仿真规格文档
```

## 参与贡献

欢迎通过 Issue 与 Pull Request 参与贡献！请先阅读组织级 [CONTRIBUTING.md](https://github.com/zhul-lang/.github/blob/main/CONTRIBUTING.md)。

## 许可证

采用 **MIT OR Apache-2.0** 双许可证授权。
