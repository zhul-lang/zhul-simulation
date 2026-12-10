<p align="center">
  <a href="https://github.com/zhul-lang/zhul-simulation">
    <img src="assets/logo.svg" width="110" height="110" alt="zhul-simulation logo" />
  </a>
</p>

<h1 align="center">zhul-simulation</h1>

**MCUTest 的仿真运行时与元器件系统**：吃一份**已编译的二进制镜像**（Intel HEX / SREC / 裸 BIN / ELF）
和一份电路描述，在虚拟时间上执行，给出**可断言、可回归**的观测结果。

命令行入口是 **`zs`**，实现语言是 **Rust**。

> zhul-simulation是zhul（Zhulong）生态里的「夜」相：`镜像 + 电路 → 仿真 → 断言 → 回归`。
> 它**不解析源码**——源码到镜像是zhul或任何第三方工具链的职责。这条边界是设计的第一原则，
> 理由见 [01-定位与原则](docs/01-定位与原则.md)§2。

---

## 状态

| 项 | 状态 |
| --- | --- |
| 设计文档 | **本仓库 `docs/` 已完成**（31 篇，含术语/错误码表、里程碑、**仿真能力与证据矩阵**、**目标验收记录**与写作简报） |
| 规范性契约 | **`spec/schema/` 已落地**：10 个 JSON Schema + 1 份引脚电气类型语义表 |
| 参考包 | **7 个**：6 个元器件（电阻、电容、LED、按键、直流源、SSD1306 代码型示范）+ 1 个 MCU 型号包（`models/mcu/st.stm32f103c8t6`） |
| 电路级示例 | `tests/circuit/`：工程清单 + 网表 + **期望 trace**（JSONL） |
| E2E 用例 | `tests/e2e/t1-boot/`：第 5 层 `firmware_e2e` 的结构示范（占位 hex，含装载负例） |
| 门禁 | `python3 tools/check-spec.py` + `python3 tools/check-docs.py` **双绿**（44 个数据文件 / 7 个包 / 22 篇文档 / 66 个登记错误码 / 1 条 E2E 用例） |
| 实现 | **三块 ISA 的仿真核已可用**：`zs-mcs51`（8051/STC8H）、`zs-avr`（ATmega328P）、`zs-xtensa`（ESP8266）——各自吃 zhul 自研后端产物，共用 `zs <核> <hex>` / `zs test` / 统一 trace 与断言；8051/AVR/Xtensa 都有与 `zs-net` 的电气联合仿真用例。清单见 [26-仿真能力与证据矩阵](docs/26-仿真能力与证据矩阵.md)；**目标条款 → 证据**逐条对照见 [28-目标验收记录](docs/28-目标验收记录.md) |

成熟度定义（每级都说明「能算什么、不能算什么」）：

| 级 | 能力 |
| --- | --- |
| M0 执行器 | 装载镜像、跑 ARMv7-M 指令、SysTick 推进虚拟时间、MMIO 可观测 |
| M1 逻辑-电路 | 引脚↔节点、推挽/开漏阻抗、LED/按键/开关、`Unknown` 电平、连接检查 |
| M2 电气级 | RLC 瞬态、PWL 二极管/LED、BJT/MOSFET 开关模型、过流/欠压 |
| M3 器件与设备 | I²C/SPI 器件、显示屏/数码管/传感器、蜂鸣器音频、像素与帧导出 |
| M4 系统级 | 多板拓扑、功耗估算、覆盖率、断点续跑 |
| M5 硬件产出衔接 | 与zhul-hardware共享封装/网表数据、接线表与 ERC 输入 |

## 跑起来

```bash
cargo test --workspace          # 三核 + CLI（318 个测试）
zs test                         # 全部 E2E 用例（28 条，含三核 cosim 双向闭环）
python3 tools/check-docs.py     # 文档门禁
python3 tools/check-spec.py     # spec 门禁

# 直接跑 zhul 真产物
zs mcs51  crates/zs-mcs51/tests/fixtures/01-blink.hex --steps 3000000
zs avr    crates/zs-avr/tests/fixtures/02-avr-uart.hex
zs xtensa crates/zs-xtensa/tests/fixtures/01-esp8266-alive.hex --steps 2000000
```

## 可视化（2026-11-17）

trace 可以直接变成可交互的仿真回放页（**Apache ECharts 6.1**，本地 vendor）：

```bash
zs mcs51 crates/zs-mcs51/tests/fixtures/12-uart-tx-irq.hex --steps 300000 > /tmp/t.jsonl
zs avr   crates/zs-avr/tests/fixtures/09-avr-pwm-timer0.hex --steps 4000000 \
         --cycles 100000 --clock-hz 16000000 --idle-loop > /tmp/p.jsonl

zs wave /tmp/p.jsonl /tmp/t.jsonl --html out/report.html --titles "AVR PWM|8051 UART"
python3 tools/viz/render_web.py out/report.html --png out/report.png --gif out/replay.gif
zs wave /tmp/t.jsonl --vcd out/wave.vcd        # GTKWave / Surfer / sigrok 可打开

# 数据文件 + 预期核对（数值级回归，不只是看图）
zs wave /tmp/t.jsonl --data out/wave.json --expect tests/wave/03-mcs51-uart-tx-irq.expect.zs.yaml
```

样例：`target/demo/web/report.png`、`replay.gif`。选型与边界见 [docs/29](docs/29-可视化方案.md)。

## 原理图编辑器（GPUI，实验）

`gui/` 是基于 **GPUI 0.2.2** 的原生原理图编辑器（独立 workspace，不污染仿真内核）：

```bash
cd gui && cargo run --release            # 打开窗口：组件包符号 + ZSCH/1 场景，拖拽/缩放/保存
cargo run --release -- --svg out.svg     # 无窗口 SVG 预览
```

数据来源是**我们自己的组件包**（`components/*/symbols/*.yaml`）与 `ZSCH/1` 场景，不依赖 KiCad。
选型与环境要求见 [docs/32](docs/32-原理图编辑器（GPUI）.md)。

## 核心设计决策（六条）

1. **仿真二进制，不仿真源码**。支持任意工具链；仿真的是真实产物，因此能暴露链接、初始化、指令级问题。
2. **先解电气，再谈展示**。LED 亮度由**解出的电流**决定，不是由 GPIO 高低电平决定。
   没接限流电阻、开漏缺上拉、两个 GPIO 对拉——这些接错必须被算出来，而不是被静默忽略。
3. **四接口分层**：电气模型 API / 逻辑与协议 API / 运行时事件 API / 设备能力 API，各自版本化；
   元器件只实现自己声明的层。钩子只是**调度时机**，不是能力边界。
4. **虚拟时间是唯一时间轴**。真实时钟只用于挂死保护（`E-Y3603`）。同输入 + 同 seed → 同 trace。
5. **元器件系统是核心，不是附属**。「加芯片 + 画电路 + 连线」只能做成简单 MCU 仿真器；
   要走向 Proteus 那类工具，必须把**元器件模型、引脚与电气行为、设备能力映射、元器件开发规范**
   作为独立核心系统设计。
6. **诚实边界**。微秒级时序、中断延迟、上电时序、电气特性、芯片勘误一律**不在仿真范围内**，
   必须由真机验证；平台要主动说出自己算不准的东西。

## 目录

```text
zhul-simulation/
├─ docs/          设计文档（为什么这样设计；**进度看 docs/25 里程碑与完成度**）
│  ├─ README.md                 文档索引
│  ├─ 00-术语与错误码表.md       ← 先看这个
│  ├─ 01-定位与原则.md           ← 二进制输入、电气先行、四接口、分级模型
│  ├─ 02-总体架构与子系统.md     ← 六子系统、数据流、主循环、扩展点
│  ├─ 03-执行内核与镜像加载.md
│  ├─ 04-MCU与外设模型.md
│  ├─ 05-电气网络与求解器.md     ← MNA、印记、PWL、步长、引脚↔节点
│  ├─ 06-虚拟时间与事件总线.md
│  ├─ 07-元器件规范与开发方式.md
│  ├─ 08-代码型元器件API.md      ← 四接口 trait、WASM 沙箱
│  ├─ 09-引脚系统.md
│  ├─ 10-封装符号与外观.md
│  ├─ 11-设备能力接口.md         ← 能力、Provider、LED/蜂鸣器/显示屏链路
│  ├─ 12-运行时钩子与事件流.md
│  ├─ 13-CLI与GUI客户端契约.md
│  ├─ 14-元器件注册与分发.md
│  ├─ 15-元器件与仿真测试规范.md
│  ├─ 19-固件E2E测试分类.md       ← 九类 E2E、四种仿真独有能力
│  ├─ 16-与zhul的关系与迁移影响.md
│  ├─ 17-路线图与成熟度模型.md
│  └─ _brief.md                 写作约定（给协作者与 agent）
├─ spec/          规范性契约（到底是什么）
│  ├─ README.md
│  └─ schema/     9 个 JSON Schema + 引脚电气类型表
├─ components/    参考元器件包（内置，走同一套格式）
│  ├─ resistor/  capacitor/  led/  push-button/  dc-source/
│  └─ ssd1306/    代码型元器件的结构示范
├─ models/mcu/    MCU 型号包（同格式，但型号不是电路元件）
│  └─ st.stm32f103c8t6/
├─ tests/
│  ├─ circuit/     电路级示例：工程清单 + 网表 + 期望 trace
│  └─ e2e/         固件 E2E 用例（第 5 层，见 docs/19）
└─ tools/         check-spec.py（spec 与示例的一致性门禁）
```

## 构建与测试

```console
$ cargo test --workspace     # 268 个测试（zs-spec 8 + zs-core 139 + zs-net 54 + zs-cli 单元 24 + CLI 集成 43）
$ cargo clippy --workspace --all-targets   # 干净（工作区 lint：unsafe_code = deny）
$ cargo fmt --all --check

# 生成示例固件（rustc + rust-lld，不依赖 arm-none-eabi）
$ ./firmware/build.sh        # → target/smoke/blink.elf / blink.hex
```

## 快速上手

**已可用**（Y1 的第一块：装载与检查）：

```console
$ cargo run -p zs-cli -- image firmware.hex
镜像：firmware.hex
  格式        intel_hex
  数据字节    14
  段          1 段
    [0] 0x08000000–0x0800000D（14 字节）
  MCU         stm32f103c8t6（RAM 页占用 1）
  初始栈顶    SP    = 0x20005000
  复位向量    Reset = 0x08000009
  执行入口    Entry = 0x08000009（由向量表推断）

$ cargo run -p zs-cli -- check firmware.hex --json     # 机器可读，给 CI 与 agent
$ cargo run -p zs-cli -- explain E-Y1006               # 诊断码解释
```

非法向量表会**在装载阶段**就报出来（这正是 `tests/e2e/t1-boot/` 那条负例用例守的东西）：

```console
$ cargo run -p zs-cli -- image tests/e2e/t1-boot/image/firmware.hex
error[E-Y1006]: 向量表第 0 项（初始栈顶）非法
  = SP: 0x00000000
  = 合法区间: 0x20000000–0x20005000（含末地址）
  = 建议：确认镜像链接了启动文件，且向量表位于 Flash 起始
```

**已可用**（Y1 的三条闭环链路）：

```console
# 装载 + 校验 + 回显事实
$ zs image firmware.hex --json

# 运行并产出可回归的 trace
$ zs run firmware.hex --trace out/trace.jsonl
运行：firmware.hex
  镜像        intel_hex（40 字节）
  入口        Entry = 0x08000009
  初始栈顶    SP    = 0x20005000
  执行        3 条指令 / 5 周期 / 0 µs 虚拟时间
  停止原因    peripheral_access
              外设写 0x40021018 = 0x00000004（Y1 尚无外设模型）

# 查看与比对 trace（回归的本质就是两次运行的 trace 相同）
$ zs trace out/trace.jsonl
$ zs trace diff out/a.jsonl out/b.jsonl
```

### 跨工具链：zhul的真机固件也能跑

zhul-simulation只吃二进制，不关心产物出自哪条工具链。**zhul全部 12 个示例的真机档都能跑到
第一个外设寄存器访问**，无故障、无未实现指令：

```console
$ zl build --target thumbv7m-none-eabi examples/blink/main.zl     # 在zhul仓库
$ zs run zhul-simulation/target/zl-build/thumbv7m-debug-blink-main/app.elf
  入口        Entry = 0x08000985
  初始栈顶    SP    = 0x20005000
  执行        32 条指令 / 94 周期 / 1 µs 虚拟时间
  停止原因    peripheral_access
              外设读 0x40022000（Y1 尚无外设模型）
```

| 结局 | 示例 | 指令数（300 ms 上限） |
| --- | --- | --- |
| `virtual_time_limit`（0 故障） | `blink`、`street-light` | 12 254 586 |
| `virtual_time_limit`（0 故障） | `_modtest`、`after-oneshot`、`bench-kernel`、`interrupt-counter`、`record-point`、`running-light`、`stall-watchdog` | 832 万 |
| `virtual_time_limit`（0 故障） | `native-backend` | 7 200 601 |
| `peripheral_access` | `uart-event`、`uart-line` | 5 648 / 5 708（USART1 尚未建模） |

**10/12 跑满虚拟时间且 0 故障**；剩下 2 个是诚实的模型边界（不是缺陷）。

> **为什么还没看到 GPIO 事件**：① 10 ms 只够 SysTick 走 10 个 tick，
> 而 `every 100ms` 的任务要第 100 个 tick；② 把上限提到 300 ms 后任务进场，
> 随即停在一条**zhul侧缺陷**——芯片包把 `ADC_SR.EOC` 的掩码写成位 0
> （真机是位 1，位 0 是模拟看门狗标志），模拟输入在真机上必然超时 panic。
> 证据见zhul侧 `zhul-simulation/docs/实际使用问题记录.md` 的 U4。
>
> **执行侧已经打通**：主调度循环在转（`zl_rt_tick` 被进入）、SysTick 异常真的发生
> （`IPSR = 15`、`LR = 0xFFFFFFF9`）、100 ms 任务能进场。
**已能断言行为**：不依赖中断的固件（`tests/e2e/t1-boot-real-firmware`，rustc + rust-lld）
已经产出可断言的电平序列：

```json
{"t_us":0,"kind":"gpio","port":"A","pin":5,"level":"high"}
```

固化用例见 [`tests/e2e/t1-boot-zhul-simulation-firmware/`](tests/e2e/t1-boot-zhul-simulation-firmware/case.yaml)（镜像 + sha256 + 期望 trace + 断言）。

> **这条用例抓到了zhul-simulation自己的一串缺陷**（完整记录见 [docs/20](docs/20-实现差异与缺陷记录.md)）：
> 16 位分支基址用 `IA+2`（应为 `IA+4`，所有分支偏 -2 字节）、`MOV.W` 被当成 `BL`
> （PC 跳到 `0x0784F1C4`）、`MOVT` 被当成 `MOV.W`（常量静默不生效）、`UBFX` 被吞、
> 修改立即数解码触发 shift overflow（会让仿真器 panic）。
>
> 其中 D1 与 D2 藏得特别深，因为**两个错误互相掩盖**：执行内核用错公式、
> 自带反汇编脚本用同一个错公式，于是显示"自洽"；测试的编码生成器自身也写错，
> 与错判据互相印证，长期全绿。**只有引入真实产物 + `llvm-objdump` 才能对照出来。**
>
> 教训：**自洽不能替代对照**；诊断工具的错误比被测对象的错误更贵。

**尚未实现**：

| 项 | 状态 | 影响 |
| --- | --- | --- |
| 32 位 Thumb-2 指令 | **大部分实现**：`BL`/`BLX`、`MOVW`/`MOVT`、`LDR.W`/`STR.W` 全家族（含字节/半字/有符号、±imm12 与 imm8+P/U/W）、`ADDW`/`SUBW`、`UBFX`、`LDM`/`STM` 已可用；`MRS`/`MSR`、`TBB`/`TBH`、`LDR.W` 寄存器偏移等仍**显式报 `E-Y1021`**（有覆盖度测试守住"不静默跳过"） | 已能跑含函数调用、常量装配、宽访存与多寄存器访存的固件；剩余缺口是特殊寄存器与表跳转 |
| 外设寄存器模型 | 已建模 6 个：RCC / FLASH / GPIO / SysTick / TIM2 / ADC1；未建模地址（如 USART1）仍如实停在 `peripheral_access` 并报出地址与值 |
| 异常与中断（NVIC/SysTick） | 未实现 | 尚无 `mcu_reset` 之外的向量分发 |
| `zs net / zs test` / `zs report` / `zs component` / `zs svd` | 未实现 | 属 Y2+ 切片 |

32 位 Thumb-2 是**下一步的头号项**：它是"能跑真实业务固件"与"只能跑最小固件"的分界线。
进度见 [17-路线图与成熟度模型](docs/17-路线图与成熟度模型.md)。

## 门禁（设计侧）

```console
$ python3 tools/check-spec.py
zhul-simulation spec 校验：检查了 44 个文件，7 个包（元器件 6 + MCU 型号 1），E2E 用例 1 条
全部通过

$ python3 tools/check-docs.py
zhul-simulation文档门禁：检查了 22 篇文档，登记错误码 66 个
全部通过
```

实现落地后的目标用法（见 [13-CLI与GUI客户端契约](docs/13-CLI与GUI客户端契约.md)）：

```console
$ zs check                          # 只做静态检查，不执行
$ zs run                            # 跑 cwd 下的 zs.toml
$ zs run --trace out/trace.jsonl    # 产出可回归的 trace
$ zs test components/led            # 跑某个元器件的四层测试
$ zs component list                 # 列出可用元器件
$ zs report                         # 资源与运行报告
```

## 文档分工

| 位置 | 回答 |
| --- | --- |
| `docs/` | **为什么这样设计**：取舍、规则来源、路线、风险、反例 |
| `spec/schema/` | **到底是什么**：字段、取值域、约束（机器可校验） |
| `components/` + `tests/` | **长什么样**：参考实现与期望输出（同一门禁校验） |

三者的一致性由 `tools/check-spec.py` 把关：结构合法性、交叉引用、引脚一致性、覆盖率、schema 自检。
这与zhul「文档自校验 + 示例必须能跑」的工程纪律刻意保持一致（见 [02§8](docs/02-总体架构与子系统.md)）。

## 与zhul的分工

| 事 | zhul | zhul-simulation |
| --- | --- | --- |
| 源码 → 镜像 | ✅ | ❌（拒绝源码输入） |
| 外设 `kind` 语义 | ✅ 定义 | ✅ 必须一致 |
| 芯片/板级事实（引脚、时钟、极性） | ✅ 权威来源 | ✅ 读取复用 |
| 二进制执行、电气网络、元器件 | ❌ | ✅ |
| 真机验证与 HIL | 提供 `zl flash` | 消费结果并回写差异清单 |

细节与迁移影响（含zhul侧需要同步的改动清单）见
[16-与zhul的关系与迁移影响](docs/16-与zhul的关系与迁移影响.md)。
