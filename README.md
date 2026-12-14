<p align="center">
  <a href="https://github.com/zhul-lang/zhul-simulation">
    <img src="assets/logo.svg" width="110" height="110" alt="zhul-simulation logo" />
  </a>
</p>

<h1 align="center">zhul-simulation</h1>

<p align="center">
  <strong>纯硬件原理图捕获 × 多架构指令级固件与电路数字孪生仿真平台（<code>zs</code> / <code>zs-gui</code>）</strong>
</p>

<p align="center">
  <a href="https://zhul-lang.github.io/zhul-simulation/"><img src="https://img.shields.io/badge/docs-zhul--simulation-10b981?style=flat-square" alt="zhul-simulation docs" /></a>
  <a href="https://zhul-lang.github.io/zhul/"><img src="https://img.shields.io/badge/ecosystem-zhul-7c3aed?style=flat-square" alt="zhul ecosystem" /></a>
  <a href="LICENSE-MIT"><img src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue?style=flat-square" alt="License" /></a>
  <img src="https://img.shields.io/badge/version-0.1.0-0ea5e9?style=flat-square" alt="Version 0.1.0" />
</p>

---

**zhul-simulation** 是面向嵌入式硬件工程师的原生桌面原理图编辑器与硬件数字孪生仿真平台。它**不依赖源码、不内置代码编辑器**——直接加载任意编译器产出的真实固件镜像（Intel HEX / BIN / ELF），在确定性虚拟时间上联合执行 MCU 指令核、电气网络求解器与器件行为模型，并支持与 KiCad / EasyEDA / SPICE / BOM 无缝互通。

## 核心特性

### 1. 原理图视图 / 仿真视图双模式（`Cmd+1` / `Cmd+2`）
- **原理图视图**：专注学术/工程级电路绘制，自动收起仿真看板，提供工程图框（Title Block）、自动位号重编号（Annotate）、不连接标记 `×`（`Q`）、整网高亮查线（`` ` ``）、远程标签模块化接线、总线（`D[7:0]` / `D[0..7]`）、层级子图（Subsheet）跨页展平、多选对齐与等距分布、无痕文本编辑。
- **仿真视图**：展开实时示波器/逻辑分析仪波形面板（双游标 `Δt` / `f` 测量、HTML ECharts & CSV 导出、通道一键移除）、时间轴回放、硬件外设交互控制与自动化仿真剧本（录制 / 保存 / 自动加载 / 回放）。

### 2. 108 个官方器件与 MCU 库（100% 行为覆盖）
- 12 个专业分组默认收起，支持搜索、热重载与外部组件包导入。
- **L1 编译表达式 VM**（`behavior.yaml`，所有 93 个非 MCU 器件 100% 覆盖）、**L2 纯 Rust WASM 沙箱**（内置官方 `wasm-comparator` 器件及 `examples/wasm-plugin-template` 模板）、**L3 常驻 stdio 进程插件**三层可扩展运行时协议（详见 [docs/component-runtime-protocol.md](docs/component-runtime-protocol.md)）。
- 内置 **UART / RS-485 / RS-232 / CAN / I²C / SPI / 示波器** 协议仿真器与双向交互外设（键盘、NFC/RFID、摄像头、蜂鸣器、麦克风、OLED/TFT 屏幕）。

### 3. 五大架构真实指令级执行核（零外部依赖 `crates/*`）
- **ARM Cortex-M**（`zs-core`）：支持 STM32F1/GD32F1、STM32F4、STM32H7、STM32G0、RP2040（SIO GPIO）、nRF52840（P0 GPIO）。
- **RISC-V RV32IMC**（`zs-riscv`）：支持 ESP32-C3、CH32V307。
- **Xtensa**（`zs-xtensa`）：支持 ESP32-S3、ESP8266。
- **AVR**（`zs-avr`）：支持 ATmega328P、ATtiny85。
- **MCS-51**（`zs-mcs51`）：支持 STC8H8K64U。
- 固件产物外部热监听（1.5s 自动检测 `.hex`/`.bin`/`.elf` 变更并提示一键重跑）。

### 4. ERC 电气规则 + 智能硬件审图 + 生态互通
- **ERC & Smart Lint**：悬空引脚（支持列表一键 `标 ×` 修复）、单端网、推挽冲突、总线与子图端口校验，以及 I²C 缺上拉电阻、感性负载缺续流二极管、3.3V 引脚过压、电源轨短路审查。
- **双向 EDA 互通**：支持 **KiCad (`.kicad_sch`)** 与 **EasyEDA / 立创 EDA (`.json`)** 双向导入导出，以及 **SVG / PDF（含工程图框） / SPICE (`.cir`) / BOM CSV（含 `Footprint` & `LCSC` 编号）** 导出。
- **8 种主流语言**：简体中文、繁體中文、English、日本語、한국어、Deutsch、Français、Español，支持减少动效与键盘无障碍导航。

## 快速开始

```bash
git clone https://github.com/zhul-lang/zhul-simulation.git
cd zhul-simulation

# 1. 运行全仓库底层 crate 测试
cargo test --workspace --release

# 2. 构建命令行仿真器 zs
cargo build --release -p zs-cli
./target/release/zs --help

# 3. 运行桌面端 GUI 测试并启动（以 Wi-Fi 音视频门铃完整项目为例）
cargo test --manifest-path gui/Cargo.toml --release
cargo build --manifest-path gui/Cargo.toml --release
./gui/target/release/zs-gui examples/wifi-video-doorbell/door.zsch.json .
```

## 桌面端打包

```bash
# macOS (.app + .dmg，内置 zs-gui、zs CLI、108 器件库与静态资源)
ZS_GUI_VERSION=0.1.0 bash gui/scripts/bundle-macos.sh

# Windows (.exe + .msi)
pwsh -NoProfile -ExecutionPolicy Bypass -File gui/scripts/bundle-windows.ps1

# Linux (.AppImage + .deb)
bash gui/scripts/bundle-linux.sh
```

> **macOS 首次打开提示**：若下载的是未公证的开源安装包，首次运行前可执行 `xattr -cr "/Applications/Zhul Schematic.app"` 解除系统隔离标记。

## 常用快捷键

| 快捷键 | 功能 |
| :--- | :--- |
| `Cmd+1` / `Cmd+2` | 切换「原理图视图」/「仿真视图」 |
| `V` / `W` / `T` / `Q` | 选择 / 连线 / 文本 / 不连接标记 `×` |
| `` ` `` | 整网高亮聚焦查线模式 |
| `R` / `X` / `Cmd+D` | 旋转 / 镜像 / 复制元件 |
| `Cmd+Z` / `Cmd+Shift+Z` | 撤销 / 重做 |
| `Cmd+0` / `Cmd++` / `Cmd+-` | 适应画布 / 放大 / 缩小（180ms 平滑动画） |
| `Space` / `Cmd+F` / `?` | 播放/暂停仿真 / 查找元件与网络 / 快捷键帮助 |

## 仓库结构

```text
zhul-simulation/
├── crates/       # 零外部依赖核心：zs-core / zs-riscv / zs-xtensa / zs-avr / zs-mcs51 / zs-net / zs-spec / zs-cli
├── components/   # 94 个官方器件包（含 93 个 L1 behavior.yaml + 官方 L2 wasm-comparator）
├── examples/     # 完整工程示例（ESP32-S3 音视频门铃+演示剧本、STM32 流水灯/SSD1306、AVR ADC、WASM 插件模板）
├── gui/          # 原生 GPUI 桌面端编辑器与跨平台打包脚本
├── assets/       # 图标与离线 ECharts 资源
└── docs/         # 架构规格与器件运行时协议文档
```

## 许可证

采用 **MIT OR Apache-2.0** 双许可证授权（详见 [LICENSE-MIT](LICENSE-MIT) 与 [LICENSE-APACHE](LICENSE-APACHE)）。
