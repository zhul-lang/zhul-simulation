# Zhul-Simulation 元器件可执行模型与芯片指令集运行时协议（v1.0）

> 目标：让任何第三方开发者只需上传一个标准组件包目录 `components/<pkg>/`，即可同时提供 **原理图符号**、**高性能可执行仿真逻辑**、**交互控件** 与 **基于元件坐标系的动态实时渲染**，无需修改 `zs-gui` 或仿真内核源码。

---

## 1. 组件包目录结构

```text
components/<pkg>/
├── component.yaml          # 元数据、引脚、参数、符号引用与执行模型声明
├── symbols/<pkg>.yaml      # 1U=5 网格对齐的矢量原理图符号
└── model/
    ├── behavior.yaml       # L1 进程内编译字节码/表达式模型（首选，~10-50ns/步）
    ├── model.wasm          # L2 进程内 WASM 沙箱模块（预留，~100-500ns/步）
    └── worker.py / bin     # L3 常驻外部可执行插件（事件驱动 NDJSON stdio）
```

### `component.yaml` 中的 `model` 声明（可选）
若省略 `model` 字段但存在 `model/behavior.yaml`，运行时自动按 L1 加载：

```yaml
model:
  kind: "behavior"          # behavior | worker | mcu
  file: "model/behavior.yaml"
  # 当 kind == "worker" 时：
  # exec: ["python3", "model/worker.py"]
  # 当 kind == "mcu"（第三方自定义芯片指令集仿真器）时：
  # arch: "riscv32"
  # clock_hz: 144000000
  # io_v: 3.3
  # exec: ["./bin/my-riscv-sim"]   # 省略则回退到内置 zs 内核
```

---

## 2. L1 进程内编译模型（`model/behavior.yaml`）

加载组件库时，宿主一次性把所有表达式编译为紧凑 AST（零运行时字符串解析与堆分配），并采用 **事件驱动增量调度**（仅当输入引脚电压变化 > 10mV、用户操作控件、或定时唤醒到期时才执行 `step`）。

```yaml
schema_version: "1.0"
wakeup_ms: 0                # >0 表示周期性唤醒（如 NE555 震荡器）

controls:                   # 用户可交互控件（同时呈现在画布与右侧属性面板）
  - id: "sw"
    label: "开关状态"
    kind: "toggle"          # toggle | button | slider
    default: 0.0
    min: 0.0
    max: 1.0
    rect: [0.22, 0.30, 0.56, 0.40]   # 归一化元件本体坐标 [x, y, w, h] ∈ [0, 1]

state:                      # 跨步长持久化寄存器
  phase: 0.0

outputs:                    # 引脚输出驱动表达式（返回电压 V；返回 NaN 表示高阻 High-Z）
  vout: "pin('vin') >= 4.0 ? param('vout_v') : 0.0"

surface:                    # 基于元件本体坐标 [0..1] 的实时动态渲染原语
  - kind: "rect"
    rect: [0.12, 0.18, 0.76, 0.42]
    color: "#0b1017"
    border: "#2a3b4c"
  - kind: "led"
    cx: 0.82
    cy: 0.25
    r: 0.09
    r_expr: "high('vout') ? 0.2 : 0.3"
    g_expr: "high('vout') ? 0.9 : 0.3"
    b_expr: "high('vout') ? 0.4 : 0.3"
    on_expr: "high('vout')"
  - kind: "text"
    x: 0.16
    y: 0.26
    size: 0.18
    color: "#3fb950"
    text: "{vout:.2f}V"      # 支持 {expr:.2f} 实时模板插值
```

### 表达式内置变量与函数
- `pin('id')`：读取引脚实时电压（V）
- `high('id')` / `low('id')`：判断数字电平（`> 1.65V` 为高，`<= 0.8V` 为低）
- `param('key')`：读取元件参数值
- `ctrl('id')`：读取交互控件当前值
- `state('key')`：读取内部状态寄存器
- `t_ms`：当前仿真时间（ms）
- 运算符：`+ - * / % > < >= <= == != && || ! cond ? a : b`
- 函数：`clamp(x, lo, hi)`、`min(a, b)`、`max(a, b)`、`abs(x)`、`floor(x)`、`sin(x)`

---

## 3. 基于元件坐标系的动态实时渲染（`surface`）

所有动态渲染原语均使用**相对元件本体包围盒（`body_bbox`）的归一化坐标 `[0.0 .. 1.0]`**：
- `(0.0, 0.0)` = 元件本体左上角；`(1.0, 1.0)` = 元件本体右下角
- 画布平移、缩放（15%–400%）、拖动元件时自动等比映射，组件作者无需关心像素尺寸或缩放系数。

支持原语：
1. `rect`：背景屏 / 指示区（`rect: [x, y, w, h], color, border`）
2. `led`：发光指示灯（`cx, cy, r, r_expr, g_expr, b_expr, on_expr`）
3. `bar`：进度条 / 电位器 / 电平条（`rect, value_expr, min, max, color, bg`）
4. `text`：实时数值与状态文本（`x, y, size, color, text`，支持 `{pin('pos') - pin('com'):.2f} V` 实时插值）
5. `seg7`：七段数码管（`rect, a_expr..g_expr, dp_expr, color`）

---

## 4. L3 常驻外部进程协议（`worker`）

对于需要 Python/C++/独立二进制的复杂外设，宿主在仿真启动时**拉起一次并常驻**，通过换行分隔 JSON（NDJSON）管道交互：

- **Host → Worker（仅在输入变化或控件触发时发送）**：
  ```json
  {"t_us": 125000, "pins": {"vin": 5.0, "scl": 3.3}, "params": {"address": 60}, "controls": {"btn": 1.0}}
  ```
- **Worker → Host**：
  ```json
  {"pins_out": {"vout": 3.3}, "next_wakeup_us": 200000, "surface": [{"kind": "text", "x": 0.1, "y": 0.4, "text": "OK"}]}
  ```

---

## 5. 芯片指令集运行底座协议（MCU ISA Runner）

所有 MCU（内置 `zs` 四大架构 + 第三方自定义指令集插件）统一通过 `IsaRegistry` 调度：

| 内置架构 ID | 对应内核 crate | 代表芯片 |
| :--- | :--- | :--- |
| `arm-cortex-m` | `zs-core` | STM32F1/F4/H7/G0, GD32F1, RP2040, nRF52840 |
| `avr` | `zs-avr` | ATmega328P, ATtiny85 |
| `mcs51` | `zs-mcs51` | STC8H8K64U |
| `xtensa` | `zs-xtensa` | ESP32-S3, ESP8266-12F |
| `external` | 第三方自定义可执行插件 | RISC-V (CH32V307 / ESP32-C3) 或任意自研 ISA |

第三方芯片指令集仿真器只需接受 `--firmware <path> --duration-us <us> --clock-hz <hz>` 并在 `stderr` 实时流式输出两类标准事件即可无缝接入画布、波形、UART 终端与外设联动：
- 进度行：`ZS_PROG <cur_us> <limit_us> <instructions>`
- 事件行：`ZS_EV {"t_us":100,"kind":"gpio"|"uart_line"|"i2c"|"i2c_line",...}`
