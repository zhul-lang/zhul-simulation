<p align="center">
  <a href="https://github.com/zhul-lang/zhul-simulation">
    <img src="assets/logo.svg" width="110" height="110" alt="zhul-simulation logo" />
  </a>
</p>

<h1 align="center">zhul-simulation (Zhul-EDA)</h1>

<p align="center">
  <strong>原理图捕获 × 多架构指令级固件仿真 × 多层 PCB 布局布线 × 高保真 3D 与嘉立创一键制造导出（<code>zs</code> / <code>zs-gui</code>）</strong>
</p>

<p align="center">
  <a href="https://zhul-lang.github.io/zhul-simulation/"><img src="https://img.shields.io/badge/docs-zhul--simulation-10b981?style=flat-square" alt="zhul-simulation docs" /></a>
  <a href="https://zhul-lang.github.io/zhul/"><img src="https://img.shields.io/badge/ecosystem-zhul-7c3aed?style=flat-square" alt="zhul ecosystem" /></a>
  <a href="LICENSE-MIT"><img src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue?style=flat-square" alt="License" /></a>
  <a href="https://github.com/zhul-lang/zhul-simulation/releases/tag/v0.2.0"><img src="https://img.shields.io/badge/version-0.2.0-0ea5e9?style=flat-square" alt="Version 0.2.0" /></a>
</p>

---

**zhul-simulation (Zhul-EDA)** 是面向嵌入式硬件工程师的原生桌面全流程 EDA 与硬件数字孪生仿真平台。它**不依赖源码、不内置代码编辑器**——直接加载任意编译器产出的真实固件镜像（Intel HEX / BIN / ELF），在确定性虚拟时间上联合执行 MCU 指令核、电气网络求解器与器件行为模型，并无缝打通 **原理图 → 仿真 → 多层 PCB 布局布线 → 3D 预览 → 嘉立创 Gerber/BOM/CPL 生产制造** 完整闭环。

## 核心特性

### 1. 四大一体化工作区（`Cmd+1` / `Cmd+2` / `Cmd+3` / `Cmd+4`）
- **原理图视图（`Cmd+1`）**：学术/工程级多页原理图绘制，支持手画/拖拽/缩放/行内编辑模块框（`B`）、物理导线（`W`）与 KiCad 风格网络标签（`L`，支持自动递增如 `D0→D1`）、工程图框（Title Block）、自动位号重编号（Annotate）、不连接标记 `×`（`Q`）、整网高亮查线（`` ` ``）、总线（`D[7:0]`）与层级子图（Subsheet）、原理图 ↔ PCB 双向交叉探测（Cross-Probing）。
- **仿真视图（`Cmd+2`）**：展开实时示波器/逻辑分析仪波形面板（双游标 `Δt` / `f` 测量、HTML ECharts & CSV 导出）、时间轴回放、硬件外设交互控制与自动化仿真剧本（`.scenario.json`）。
- **多层 PCB 视图（`Cmd+3`）**：
  - **完整叠层与板框编辑**：支持 2/4/6 层板（`F.Cu` / `In1.Cu` / `In2.Cu` / `B.Cu`）、单层独显（`Shift+S`）、2D 背面翻转视角（`Shift+F`）、6 种异形板框预设 + 交互式 `Edge.Cuts` 顶点/中点增删/2mm 倒角/手绘板内镂空槽（`K`）、M2/M2.5/M3 安装孔配置，以及 FR-4 / 铝基板 / 罗杰斯 / 柔性板与沉金 ENIG / 喷锡 HASL / OSP 工艺。
  - **智能自动排版与布线**：嘉立创风格模块化亲和力自动排版（自动避让 RF 天线净空与四角安装孔，支持双面 LED 点阵排版），以及 2/4 层过孔 A* 自动布线（含 `In1=GND` / `In2=5V/3V3` 内电层直连与多轮 Rip-up & Reroute，严格 DRC 守门）。
  - **交互式高速布线与工艺**：支持手动走线（`W`）、45° 斜角拐角（`Shift+W`）、实时 DRC 间距预警红圈、走线拐点拖拽 + **推挤布线（Push & Shove）**、**差分对自动识别与 45° 蛇形等长绕线**、**泪滴补强（Teardrops）**、**真实多边形裁剪动态覆铜与死铜孤岛剔除**、**GND 缝合过孔**、可拖拽板面丝印文字（`T`）、测量标尺（`M`）、内置轻量封装编辑器与 40 步 PCB 撤销/重做。
- **高保真 3D 视图（`Cmd+4`）**：整板预烘焙单网格加速渲染、Blinn-Phong 金属镜面高光、接触阴影、360° 自由球面翻转、**3D X 光透视模式（`X`）**、**3D 剖切截面滑块（`15%–100%`）**，并支持为任意封装一键导入本地自定义 `.obj` 3D 模型。

### 2. 121+ 官方器件包与工业接插件库（100% 行为覆盖）
- 涵盖 MCU、无源器件、传感器、通信接口、电源芯片、显示屏、音频、以及 **18 款标准工业接插件**（单/双排公母针座、FPC 6/12/24/40P 软排线座、JST-PH、KF301 接线端子、DC-005 电源座）与 `GND`/`3V3`/`5V`/`VCC` 电源符号。
- 器件库预览支持**原理图符号 / PCB 封装 / 3D 模型三视图切换**与多封装变体即时切换。
- **L1 编译表达式 VM**（`behavior.yaml`）、**L2 纯 Rust WASM 沙箱**（`components/wasm-comparator`）、**L3 常驻 stdio 进程插件**三层可扩展运行时协议（详见 [docs/component-runtime-protocol.md](docs/component-runtime-protocol.md)）。

### 3. 五大架构真实指令级执行核（零外部依赖 `crates/*`）
- **ARM Cortex-M**（`zs-core`）：STM32F1/GD32F1、STM32F4、STM32H7、STM32G0、RP2040、nRF52840。
- **RISC-V RV32IMC**（`zs-riscv`）：CH32V203、CH32V307、ESP32-C3。
- **Xtensa**（`zs-xtensa`）：ESP32-S3、ESP8266。
- **AVR**（`zs-avr`）：ATmega328P、ATtiny85。
- **MCS-51**（`zs-mcs51`）：STC8H8K64U。

### 4. 全栈制造导出、生态互通与 AI/CLI 自动化
- **原生「另存为」多格式导出**：
  - **生产制造包**：嘉立创一键下单 `gerber.zip`（全层 Gerber RS-274X + Excellon 钻孔）、`BOM_JLC.csv`（含 LCSC 料号）、`CPL.csv`（贴片坐标）、`.zpcb.json`。
  - **5 种 3D 模型导出**：`glTF 2.0 (.gltf)`、二进制 `STL (.stl)`、`Wavefront OBJ + MTL`、**B-Rep 异形实体 `ISO STEP AP214 (.step)`**、彩色 `Stanford PLY (.ply)`。
  - **原理图互通**：KiCad (`.kicad_sch`) 与 EasyEDA (`.json`) 双向导入导出、多页矢量 PDF、SVG、SPICE (`.cir`)。
- **可视化 Git 变更对比（Git Diff）**：一键比对当前原理图与 `HEAD` 版本的元件增删/位移与网络变化。
- **实时窗口自动化接口（`zs-gui --cli`）**：支持本地脚本与 AI Agent 通过 `zs-gui --cli <status|open|view|sheet|pcb-sync|pcb-autoplace|pcb-autoroute|pcb-drc|pcb-export|camera3d|screenshot>` 操控窗口与截图验收。
- **8 种主流语言**：简体中文、繁體中文、English、日本語、한국어、Deutsch、Français、Español。

## 快速开始

```bash
git clone https://github.com/zhul-lang/zhul-simulation.git
cd zhul-simulation

# 1. 运行全仓库底层零依赖 crate 测试
cargo test --workspace --release

# 2. 构建命令行仿真器 zs
cargo build --release -p zs-cli
./target/release/zs --help

# 3. 运行桌面端 GUI 测试并启动（以 4 层 32×8 LED 提示符徽章为例）
cargo test --manifest-path gui/Cargo.toml --release
cargo build --manifest-path gui/Cargo.toml --release
./gui/target/release/zs-gui examples/prompt-badge/badge.zsch.json
```

## 桌面端打包

```bash
# macOS 快速打包 (.app + .dmg → dist/)
./scripts/package_macos_app.sh

# 或使用跨平台 CI 打包脚本
ZS_GUI_VERSION=0.2.0 bash gui/scripts/bundle-macos.sh
pwsh -NoProfile -ExecutionPolicy Bypass -File gui/scripts/bundle-windows.ps1
bash gui/scripts/bundle-linux.sh
```

> **macOS 首次打开提示**：若下载的是未公证的开源安装包，首次运行前可执行 `xattr -cr "/Applications/Zhul-EDA.app"`（或 `Zhul Schematic.app`）解除系统隔离标记。

## 常用快捷键

| 快捷键 | 功能 |
| :--- | :--- |
| `Cmd+1` / `Cmd+2` / `Cmd+3` / `Cmd+4` | 切换「原理图」/「仿真」/「PCB」/「3D」视图 |
| `V` / `W` / `L` / `B` / `T` / `Q` | 选择 / 物理连线 / 网络标签 / 模块框 / 文本 / 不连接标记 `×` |
| `Shift+W` / `V` / `R` / `F`（PCB） | 切换 45° 走线 / 换层打过孔 / 旋转 90° / 翻转正背面 |
| `Shift+S` / `Shift+F` / `K` / `M`（PCB） | 单层独显 / 背面翻转视角 / 手绘镂空槽 / 测量标尺 |
| `X`（3D） | 切换 3D X 光透视基板模式 |
| `Cmd+Z` / `Cmd+Shift+Z` / `?` | 撤销 / 重做 / 快捷键与操作指南 |

## 仓库结构

```text
zhul-simulation/
├── crates/       # 零外部依赖核心：zs-core / zs-riscv / zs-xtensa / zs-avr / zs-mcs51 / zs-net / zs-pcb / zs-spec / zs-cli
├── components/   # 121+ 官方器件与接插件包（含原理图符号、PCB 封装、3D OBJ 与行为模型）
├── examples/     # 完整参考工程（4层 32×8 LED 提示符徽章、ESP32-S3 音视频门铃、STM32、AVR、WASM 插件模板）
├── gui/          # 原生 GPUI 桌面端编辑器与跨平台打包脚本
├── scripts/      # macOS 本地 .app / .dmg 打包脚本与辅助工具
├── assets/       # 图标与离线 ECharts 资源
└── docs/         # 架构规格与器件运行时协议文档
```

## 社区与贡献

欢迎参与 **zhul-simulation** 开源社区建设！
- 提交 Bug、功能建议或新器件/封装需求：请前往 [GitHub Issues](https://github.com/zhul-lang/zhul-simulation/issues) 并选择对应模板。
- 参与代码、器件包、3D 模型或翻译贡献：请先阅读 [CONTRIBUTING.md](CONTRIBUTING.md)。
- 社区行为准则与安全响应：详见 [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md) 与 [SECURITY.md](SECURITY.md)。

## 许可证

采用 **MIT OR Apache-2.0** 双许可证授权（详见 [LICENSE-MIT](LICENSE-MIT) 与 [LICENSE-APACHE](LICENSE-APACHE)）。
