---
title: 安装与 5 分钟上手
description: 构建 zhul-simulation 命令行工具 zs 与原生桌面端 zs-gui
---

## 环境要求

- **Rust 工具链**（1.80+，推荐使用 `rustup`）
- macOS / Linux / Windows（桌面端 `zs-gui` 基于 GPUI 原生 GPU 渲染）

## 1. 克隆并构建命令行仿真器 `zs`

```bash
git clone https://github.com/zhul-lang/zhul-simulation.git
cd zhul-simulation

# 构建 Release 版命令行工具（零外部 crate 依赖）
cargo build --release -p zs-cli

# 验证安装
./target/release/zs --version
./target/release/zs --help
```

## 2. 构建原生桌面端 `zs-gui`

`gui/` 是独立 workspace，与核心仿真内核解耦：

```bash
cargo build --manifest-path gui/Cargo.toml --release
```

## 3. 跑通你的第一个可视化仿真

用 `zs-gui` 打开内置的 **STM32 + SSD1306 OLED** 示例：

```bash
./gui/target/release/zs-gui examples/stm32-ssd1306/circuit.zsch.json .
```

进入界面后：
1. 点击选中原理图中的 `U1`（`STM32F103C8T6`），右侧属性栏已自动绑定示例固件 `firmware/app.hex`。
2. 在右侧输入框设置 `仿真时长`（默认 `5s`）与 `仿真步长`（默认 `500ms`），也可以右键 `I2C_SCL` / `I2C_SDA` 导线添加探针。
3. 点击 **「运行仿真」**：界面会零前摇立刻开始实时执行，`U2` OLED 屏幕点亮显示真实 GDDRAM 像素 `HELLO`，底部波形面板同步绘制 400 kHz I²C 时钟与数据波形。

## 4. 跑通命令行自动化测试

```bash
# 运行全部内核单元测试与端到端回归
cargo test --workspace --release

# 单独跑一条固件端到端用例
./target/release/zs test tests/e2e/t1-boot-zhul-firmware
```

## 搭配 `zhul` 语言开发闭环

如果你正在使用 [zhul](https://zhul-lang.github.io/zhul/) 编写固件，推荐工作流：

```bash
# 1. 编译 .zl 源码生成 Intel HEX
zl build --target thumbv7m-none-eabi examples/stm32-ssd1306/main.zl

# 2. 在桌面端加载新生成的 app.hex 实时观察引脚、波形与外设画面
./gui/target/release/zs-gui examples/stm32-ssd1306/circuit.zsch.json .
```
