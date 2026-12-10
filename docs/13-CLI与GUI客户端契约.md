# CLI 与 GUI 客户端契约

> zhul-simulation（Youzhu）设计文档 · 模块 13 · 版本 v0.1 · 2026-10-13 · 状态：草案（可评审）
>
> 索引：[README.md](README.md) ｜ 相关模块：[00 术语与错误码表](00-术语与错误码表.md) ｜ [01 定位与原则](01-定位与原则.md) ｜ [02 总体架构与子系统](02-总体架构与子系统.md) ｜ [03 执行内核与镜像加载](03-执行内核与镜像加载.md) ｜ [05 电气网络与求解器](05-电气网络与求解器.md) ｜ [11 设备能力接口](11-设备能力接口.md) ｜ [12 运行时钩子与事件流](12-运行时钩子与事件流.md) ｜ [14 元器件注册与分发](14-元器件注册与分发.md) ｜ [15 元器件与仿真测试规范](15-元器件与仿真测试规范.md) ｜ [17 路线图与成熟度模型](17-路线图与成熟度模型.md)

---

## 1. 一条主线：CLI 与 GUI 是同一运行时的两个前端

`zs` 与 GUI 都只是**客户端**（`zs-cli` / `zs-gui`，见 [02§1](02-总体架构与子系统.md)）。仿真逻辑一行都不在客户端里。

| 前端 | 载体 | 接入方式 | 负责 | 不负责 |
| --- | --- | --- | --- | --- |
| `zs` | `zs-cli`，唯一二进制 | 进程内库调用（`zs-sim`）+ 文本/JSON 输出 | 清单解析、运行、断言、trace、报告、组件子命令 | 仿真语义、求解、取指 |
| GUI | `zs-gui`（后续） | 进程内库调用 + 事件订阅 / 命令 RPC 边界 | 时间轴、观察窗口、电路编辑、快照回拖 | 同上；**不得**是唯一验收通道 |
| E2E 测试客户端 | CI 脚本 | 与 `zs` 完全相同的命令面 | 跑工程、比对期望 trace | 绕过契约直接调内核 |

**规则 1：GUI 不得是唯一验收通道。** 任何只能通过 GUI 完成的验收操作都是设计缺陷。
理由：原则 9（无头优先）——GUI 依赖窗口系统与显卡，跑不进 CI，也跑不进无人值守的回归。
反例：「OLED 显示对不对」只能靠人眼看窗口，夜间回归失败无人知道，agent 也无法自证结论；
音频只能边听边看，回归就退化成主观判断。

**规则 2：两边能力对齐是可验收的。** 验收条款：同一份 `zs.toml` + 同 seed，
`zs run --headless --trace a.jsonl` 与 GUI 里「运行 → 导出 trace」得到的 `b.jsonl` **逐事件一致**；
不一致即缺陷（差异定位见 §7 的 `zs trace diff`）。

## 2. 客户端契约的边界

契约只有三层，且**只暴露这三层**（与 [02§7](02-总体架构与子系统.md) 扩展点一致）：

| 层 | 形态 | 稳定性承诺 |
| --- | --- | --- |
| 库 API | `zs-sim` 的 `Session`：装载、运行、暂停、单步、快照、导出 | 按 Rust 语义化版本 |
| 事件流 | trace JSONL（一行一事件），GUI 用同一份解码器 | schema 版本化；MINOR 只增字段 |
| 命令 RPC | 一组具名命令 + 参数（GUI ↔ 运行时进程，`--rpc stdio`） | 命令名与参数名冻结 |

| GUI 允许做 | GUI 禁止做 |
| --- | --- |
| 订阅事件流、按信号过滤、导出帧/音频/报告 | 直接改内核寄存器、内存、求解器矩阵 |
| 发命令（运行/暂停/单步/回拖/注入输入） | 自己维护一份「平行仿真状态」当真相 |
| 请求快照并回拖（见 §8） | 把展示绑到引脚逻辑电平（违反 [01§3](01-定位与原则.md)） |
| 写网表与元器件引用（编辑器职责） | 改元器件模型、view、内核中的模型参数 |
| 显示诊断（文本 + JSON 同一份数据） | 自己拼诊断文本（码与文本必须来自 `zs-spec`） |

理由：一旦 GUI 能改内核内部状态，「仿真结果」就有两个来源，回归立刻失去意义。
反例：GUI 为了让 LED 亮起来，直接改亮度而跳过求解——用户看到绿灯，电路其实是错的。

## 3. 命令面总表

| 命令 | 用途 | 执行仿真 | 典型退出码 |
| --- | --- | --- | --- |
| `zs run [<zs.toml>]` | 装载 → 运行 → 断言 → trace + 报告 | ✅ | 0 / 1 / 2 / 3 |
| `zs check [<zs.toml>]` | 只做静态检查，**不执行** | ❌ | 0 / 1 / 2 |
| `zs test [<用例路径>…]` | 跑 E2E 用例（`case.yaml`），逐条断言并给出通过/失败 | ✅ | 0 / 1 / 2 / 3 |
| `zs trace …` | trace 查看 / 过滤 / 比较 | ❌ | 0 / 1 / 2 |
| `zs report [<用例路径>…]` | 渲染仿真测试报告（汇总表 + 失败证据 + 仅真机可验收项） | ✅（同 `test`） | 0 / 1 / 2 / 3 |
| `zs viz <用例路径>` | 跑一次用例并出**可视化**：静态 SVG（仿真版图 + 波形）与动图 GIF（时间轴） | ✅ | 0 / 1 / 2 |
| `zs net <网表.json>` | 无头电气网络求解（`znet/1` → MNA → `zres/1`）：直流/瞬态/参数误差（worst、mc） | ❌（只解电路） | 0 / 1 / 2 |
| `zs cosim <用例>` | **固件 × 电路联合仿真**：事件驱动求解 + 引脚电平回写 `IDR` | ✅ | 0 / 1 / 2 |
| `zs timeline <用例\|trace.jsonl>` | **时间轴回拖**：按时刻查询可观测状态（trace 重放，`--at` 单点 / `--from..--step` 扫描） | ⚠️（只恢复可观测状态；真倒带见 `--snapshot-in`） | 0 / 2 |
| `zs snap show <文件>` | 查看机器快照（`zmach/1`）摘要：MCU/时间/PC/SP/标志/RAM/外设计数 | — | 0 / 2 |
| `zs run --inject-uart-rx <文本> [--inject-at <时长>]` | 给 USART1 注入接收脚本（调试固件"收到什么"的行为） | — | 0 / 1 / 2 |
| `zs run --inject-spi-slave <字节列表> [--inject-at]` | SPI1 从机应答脚本（如 `0,239,64,23` = 命令字节 + JEDEC ID） | — | 0 / 1 / 2 |
| `zs run --inject-i2c-slave <地址:字节列表> [--inject-at]` | I2C1 从机应答脚本（如 `118:0x60,0xD0`） | — | 0 / 1 / 2 |

**调试用的环境变量**（只在排查时打开，默认零开销）：

| 变量 | 作用 |
| --- | --- |
| `YZ_USART_TRACE=1` | 打印每次 USART `SR`/`DR` 访问：值、队列长度、当前 PC 与 LR |
| `YZ_RAM_TRACE=<起>:<止>` | 监听一段 RAM 的每次写入（十六进制地址），带指令地址 |
| `YZ_BP=0x…,0x…` | 在这些地址打印寄存器（PC/r0-r5/SP/LR/标志），排查固件控制流 |
| `YZ_GPIO_DEBUG` / `YZ_EXC_DEBUG` / `YZ_NL_DEBUG` | GPIO 写 / 异常进入 / 牛顿迭代 |
| `zs component …` | `list` / `inspect` / `validate` / `test` / `pack` / `install` | 视子命令 | 0 / 1 / 2 |
| `zs svd <file.svd> --out <dir>` | 厂商 SVD → MCU 型号描述（可选阶段） | ❌ | 0 / 1 / 2 |

通用选项（所有子命令）：`--json`（机器可读）、`-q`/`-v`、`--color auto|never`、`--offline`、`--cache-dir <dir>`。
**无 TTY 或 `--json` 时输出必须是纯 JSON**，不得混入进度条与颜色码（与zhul [08§1.4](../../zhul/docs/08-诊断接口与编辑器.md) 同一条纪律）。

### 3.1 `zs run`

```console
$ zs run                       # 等价于 zs run ./zs.toml
$ zs run tests/circuit/led-blink.zs.yaml --headless --trace out/led.trace.jsonl
```

| 选项 | 语义 | 覆盖清单里的 | 默认 |
| --- | --- | --- | --- |
| `--target <triple>` | 目标三元组，决定执行模型与内存布局 | 清单的架构假设 | `thumbv7m-none-eabi` |
| `--fidelity <档>` | `logic` / `simplified_electrical` / `continuous_time` | `circuit.solver.fidelity` | `simplified_electrical` |
| `--seed <n>` | 确定性种子（抖动、噪声） | `project.determinism_seed` | `0`（缺失即报 `E-Y3601`，不静默播种） |
| `--virtual-time-limit <dur>` | 虚拟时间上限，达到即**正常结束** | `run.virtual_time_limit` | 无（必须由清单或命令行给出） |
| `--trace <path>` | trace 输出路径（JSONL） | `run.trace` / `trace.output.path` | 不产出文件，只进内存报告 |
| `--headless` | 强制全部能力走无头 Provider | `capabilities.*.provider` | 无窗口时自动为 headless |
| `--jobs <n>` | 并行实例数（多工程/多用例），**不影响单个实例内的确定性** | — | 逻辑核数 |
| `--stop-on <list>` | 逗号分隔：`fault` / `assert_fail` / `idle` | `run.stop_on` | `fault,assert_fail` |
| `--cache-dir <dir>` | 包与解析结果缓存目录 | — | 平台默认（§9） |
| `--offline` | 禁止任何网络访问 | — | 关 |

规则：
1. `--virtual-time-limit` 必须有值（清单或命令行）。**没有时间上限的仿真等于可能永远不返回**——挂死保护（`E-Y3603`）只是兜底，不是替代品。
2. `--fidelity` 只允许**降低**档位而模型声明更高时拒绝运行（`E-Y3501`），不允许「降级近似」（[05§6](05-电气网络与求解器.md)）。
3. `--jobs` 并行的是**独立实例**；同一实例内部的事件顺序在任何 `--jobs` 下逐字节一致（否则回归不可信）。
4. 每一次覆盖都写进报告的 `overrides` 段，让人看得见「这次跑的和清单写的不一样」。

### 3.2 `zs check`：只检查，不执行

| 检查项 | 做法 | 失败码 |
| --- | --- | --- |
| 清单合法 | `zs-project.schema.json` + `component-package.schema.json` 校验 | `E-Y4001` |
| 镜像存在且能解析 | 读文件 → 判格式 → 解析段 → 校验和 → 向量表 | `E-Y1001` `E-Y1002` `E-Y1004` `E-Y1005` `E-Y1006` `E-Y1007` |
| 加载地址一致 | 显式地址 vs 产物地址 | `E-Y1003` |
| MCU 型号与外设资源 | 型号解析、实例存在性、PLL 倍频上限 | `E-Y2001` `E-Y2002` `E-Y2004` |
| 网表可求解拓扑 | 唯一参考节点、无独立地网、无悬浮子网预判 | `E-Y3403` `E-Y3404` `E-Y3204` |
| 连接与引脚 | 引脚名、`nc`、`power_in` 供电路径、开漏上拉 | `E-Y3002` `E-Y3120` `E-Y3102` `E-Y3105` |
| MCU 型号用法 | 型号只经 `mcu.model` 引用，不得出现在 `circuit/elements` | `E-Y3003` |
| 元器件参数 | 类型、必填、min/max | `E-Y5001` `E-Y5002` |
| 能力可用性 | 型号声明的 `capabilities_used` 是否有 Provider | `E-Y3701` |
| 期望 trace 自洽 | 期望 trace 的 `run_stop` 时刻必须与 `virtual_time_limit` 一致 | `E-Y5001`（配置自相矛盾） |
| 依赖与锁 | `zs.lock` 存在时依赖必须可复现 | `E-Y4003` |

`zs check` 的门槛是「**能在不执行任何一条指令的前提下发现的问题，都不该等到运行才发现**」。
反例：把 `TIM3` 两个通道配成不同频率（`E-Y2003`）一直到跑了两秒才报错，CI 时间被白烧。

> 该门禁在仓库内已被实际用上一次：设计期 `tests/circuit/led-blink.trace.jsonl` 的 `run_stop` 曾落在
> `t_us=2000000`（2 s），而 `led-blink.zs.yaml` 的 `run.virtual_time_limit` 是 `250ms`，两者矛盾；
> 现已把期望 trace 的时间轴改为与清单自洽（`run_stop` 落在 `t_us=250000`）。
> 期望 trace 与清单必须同源同时间，否则「回归通过」本身没有意义。

### 3.3 `zs test`

```console
$ zs test                                   # 跑 components/**/tests/*.yaml + tests/circuit/*.zs.yaml
$ zs test components/capacitor/tests/rc-charge.yaml --json
$ zs test --level time_behavior --component passive.capacitor
```

| 选项 | 语义 | 默认 |
| --- | --- | --- |
| `--level <层>` | 只跑 `definition` / `model_unit` / `time_behavior` / `circuit_integration` | 全部 |
| `--component <id>` | 只跑某个元器件的用例 | 全部 |
| `--device-only` | 只跑 `required_on_device: true` 的用例（HIL 阶段用） | 关 |
| `--jobs <n>` | 并行用例数 | 逻辑核数 |
| `--report <path>` | 结构化报告落盘（默认 `out/test-report.json`） | — |

| 情况 | 行为 | 退出码 |
| --- | --- | --- |
| 数值断言缺 `tolerance` | 报 `E-Y3602`（[15§4](15-元器件与仿真测试规范.md)） | 1 |
| 诚实边界范围内的断言没标 `required_on_device` | 报 `E-Y7003` | 1 |
| 标了 `required_on_device` 的用例 | **跳过**并计入 `skipped_on_device`，不算失败 | 0 |
| 断言失败 | `E-Y7001`，报告给出用例 id + 断言序号 | 1 |
| 墙钟/指令预算超限 | `E-Y3603` | 3 |

### 3.4 `zs trace`

| 子命令 | 语义 | 输出 |
| --- | --- | --- |
| `zs trace show <f.jsonl>` | 按信号/时间窗/事件类型过滤打印 | 文本给人 / `--json` 给机器 |
| `zs trace stats <f.jsonl>` | 事件计数、时间跨度、各 `kind` 直方图 | 文本 / JSON |
| `zs trace diff <a.jsonl> <b.jsonl>` | **回归比对**：首个不同事件 + 字段级差异 | 见 §7 |
| `zs trace export <f.jsonl> --format vcd\|csv` | 转波形/表格，供外部工具 | 文件 |

`zs trace diff` 只做**结构化**比较，不做文本 diff。理由：文本行序可变（键序、浮点格式），
文本 diff 会把「同一份结果」报成差异，也会把真正的语义差异淹没在格式噪声里
（`0.55` 与 `0.55000000000000004` 在文本 diff 里是两行不同，结构化比较里是同一个值）。

### 3.5 `zs report`

| 段 | 内容 | 不可用时的行为 |
| --- | --- | --- |
| `run` | 虚拟时间、墙钟、步数、退出原因 | — |
| `coverage` | 指令 / 外设寄存器 / 网络节点覆盖率 | 未开启 → `null`，不填 0 |
| `energy` | 功耗估算 | **明确说不可用**并给原因（见下） |
| `peripherals` | 用到的外设实例与寄存器访问次数 | — |
| `nets` | 网络节点、解算次数、不收敛次数 | — |
| `assertions` | 总数 / 通过 / 失败 / 跳过 | — |

能耗规则：**只有模型声明了功耗参数才算**；否则输出
`{"available": false, "reason": "没有任何元器件声明功耗参数"}`，**不允许**用「电流 × 电压 × 时间」
这种看似合理的东西糊一个数——假数会进报告、进决策，而它没有模型依据（对应 `E-Y7002` 的诚实口径）。

### 3.6 `zs component` 与 `zs svd`

`zs component list|inspect|validate|test|pack|install` 的输入、输出、退出码与典型错误
在 [14 元器件注册与分发](14-元器件注册与分发.md)§7 定义，**命令名与此处完全一致**（单一事实来源）。

`zs svd <file.svd> --out <dir> [--name <id>] [--check]`：把厂商 SVD 转成 MCU 型号描述。两点说明：

1. zhul侧已有 `zl svd`（[07-包与构建系统](../../zhul/docs/07-包与构建系统.md)§「SVD 芯片包」），
   产出的是**编译器需要的芯片包**（寄存器映射、中断向量、时钟使能位）；zhul-simulation要的是**仿真器需要的型号描述**
   （外设区间、周期口径、引脚电学等效、默认时钟树）。两者消费同一份厂商事实，但**各自独立实现**。
2. `--check` 做一致性回归：生成物必须与原始 SVD 对得上，防止「生成后手改」。
   本命令属**可选阶段**（[17 路线图](17-路线图与成熟度模型.md)），首个目标型号允许手写型号描述。

### 3.1 `zs test` 与 `zs report`

| 项 | 约定 |
| --- | --- |
| 参数 | 一个或多个路径：用例目录（含 `case.yaml`）、`case.yaml` 本身，或**含子用例的父目录**（如 `tests/e2e`）。不带参数时默认 `tests/e2e/*/case.yaml`（相对当前工作目录） |
| 选项 | `--json`（机器可读）、`--trace-dir <目录>`（把每次运行的实际 trace 落盘） |
| 输入 | **只读产物**：`case.yaml` + `assert.zs.yaml` + 固件镜像。不读源码、不调工具链 |
| 输出 | `test`：逐条断言的通过/失败 + 结论；`report`：汇总表 + 失败证据 + 「仅真机可验收」清单 |
| 退出码 | `0` 全过 ｜ `1` 有断言失败 ｜ `2` 用法或配置错误（路径不存在、缺必填字段、指纹不符）｜ `3` 挂死保护 |
| 指纹 | 用例声明了 `firmware.sha256` 就必须一致；**产物换了而用例没更新要被拦住**（否则断言的是另一个固件） |
| 固化 trace | 用例给了 `expect.trace` 就逐字节比对：**同输入双跑必须一致**，差异定位到第一处不同行 |

**三条判定约定**（实现见 `crates/zs-cli/src/case.rs` 的模块头）：

1. **未实现的断言类型算失败，不算跳过**。用例写了引擎不支持的断言，结论是"未通过"，
   并说明"不静默跳过"——否则用例会变成一张空头支票。
2. **求值时机必须写在用例里**。`pin_state` 的"高阻"在复位后与运行结束时含义完全不同，
   用例要用 `through: "<事件>"` 或 `within: "<时长>"` 说清楚；不写就按"运行结束"求值，
   并把这个时机**打印在报告里**，让读报告的人能看出差别。
3. **负向用例是一等公民**。镜像在装载阶段被拒时没有一次运行，但"必须报错且不得继续执行"
   同样要被断言，所以断言事实层与 `RunReport` 解耦。

## 4. 退出码约定

| 码 | 含义 | 触发 |
| --- | --- | --- |
| `0` | 通过 | 运行到底、断言全过；`skip` 不计失败 |
| `1` | 断言或诊断失败 | `E-Y7001`、任何 `E-Yxxxx` 错误级诊断 |
| `2` | 用法或配置错误 | 未知子命令/选项、互斥选项同时给出、清单不符合 schema |
| `3` | 挂死保护中止 | `E-Y3603`（墙钟预算或指令预算超限） |

与zhul CLI 的习惯刻意对齐：`0` 成功 / `1` 语义错误 / `2` 用法错误。**一处不同**：zhul的 `3` 是
「工具链缺失或失败」，zhul-simulation**没有工具链依赖**（它不吃源码、不调编译器），因此把 `3` 让给「挂死保护」。
反例（必须避免）：把 `E-Y3603` 也返回 1——那会让人以为电路错了，实际是预算太小或固件死循环。

## 5. 输出契约：机器可读优先

**规则 3：人不应解析人类可读文本，机器不应解析颜色码。** 同一份结果两种渲染：

| 渲染 | 消费者 | 要求 |
| --- | --- | --- |
| 文本 | 人 | 表格式摘要、可读单位、颜色（`--color auto`） |
| JSON | CI / agent / GUI | 字段顺序固定、无颜色、无进度条；**唯一权威** |

理由：文本会被「顺手美化」——加个 emoji、改个单位，脚本就悄悄坏掉。把 JSON 定为唯一权威，
文本只是它的一个渲染器，则改措辞不会破坏自动化。

### 5.1 JSON 诊断 schema

```json
{
  "schema_version": "1.0", "tool": "zs 0.1.0", "command": "check",
  "project": "led-blink-headless", "target": "stm32f103c8t6",
  "diagnostics": [{
    "code": "E-Y3501", "severity": "error",
    "message": "模型 indicator.led 声明 fidelity=continuous_time，当前档位 simplified_electrical",
    "spans": [{ "file": "zs.toml", "line": 28, "col": 5, "byte_start": 610, "byte_end": 640 }],
    "notes": ["把 circuit.solver.fidelity 提到 continuous_time，或改用简化模型"],
    "fixes": [{ "title": "改为 simplified_electrical",
                "edits": [{ "byte_start": 610, "byte_end": 640, "text": "fidelity = \"simplified_electrical\"" }] }],
    "related": ["components/led/component.yaml"]
  }],
  "summary": { "errors": 1, "warnings": 0, "exit_code": 1 }
}
```

| 字段 | 稳定性 | 说明 |
| --- | --- | --- |
| `code` | 冻结 | 只能来自 [00§6](00-术语与错误码表.md)；**消费者按码分支，不按文本** |
| `severity` | 冻结 | `error` / `warning` |
| `spans` | 冻结 | 字节偏移 + 行列，便于编辑器与 agent 直接应用修复 |
| `fixes[].edits` | 冻结 | 可机读的字节编辑；这是「agent 可自助修错」的前提 |
| `notes` / `summary` | 冻结 | 人类可读建议；计数与退出码冗余一份，便于管道消费 |

字段命名一律 `snake_case`。理由：zhul-simulation的数据契约（trace JSONL、`spec/schema/*.json`）全部是 `snake_case`，
机器可读输出必须能用**同一套** JSON Schema 与解析器校验；与zhul `zl check --json` 的 `camelCase`
在**语义**上对齐（`schema_version` ↔ `schemaVersion`、`exit_code` ↔ `exitCode`），拼写不共享。

### 5.2 trace 契约

- 一行一个 JSON 事件；必须有 `t_us`（虚拟时间戳，整数 µs，**单调不减**）与 `kind`。
- 关键事件类型（示例见 `tests/circuit/led-blink.trace.jsonl`）：`image_loaded`、`mcu_reset`、`solver_init`、
  `net_solved`、`component_current`、`gpio_write`、`component_event`、`capability_sink`、`user_input`、
  `run_stop`、`summary`；其中 `run_stop` 与 `summary` **必须始终出现**（哪怕提前失败），
  否则「这份 trace 跑完了吗」无法判断。
- 版本化：首事件可带 `schema_version`；MINOR 只增字段，消费者必须忽略未知字段。

## 6. 配置与优先级

优先级：**命令行 > `zs.toml` > 型号默认值**，理由「最近的人最清楚」：型号默认值说「这颗芯片典型怎么配」，
清单说「这个工程怎么配」，命令行说「这一次怎么跑」。

| 情况 | 行为 | 码 | 退出码 |
| --- | --- | --- | --- |
| 命令行显式给值 | 覆盖清单，并记录到报告 `overrides` | — | 0 |
| 清单内部自相矛盾（`format` 与实际格式不符） | 报错，不猜 | `E-Y1002` | 2 |
| `load_address` 与产物地址不符 | 报错，给出两个地址 | `E-Y1003` | 2 |
| 保真度档位低于模型声明 | 拒绝加载并给提升建议 | `E-Y3501` | 2 |
| 时钟超出型号可达范围 | 报错，给可达区间 | `E-Y2004` | 2 |
| 同一外设资源被两处冲突占用 | 报错，指出两个占用者 | `E-Y2003` | 2 |
| `realtime: true` 出现在 headless | 报错（虚拟时间不得等墙钟） | `E-Y3702` | 2 |
| 命令行给出互斥选项（`--headless` 与交互模式） | 用法错误 | `E-Y3702` | 2 |

**纪律**：需要「同名配置项跨来源冲突」这类新码时，先把它加到 [00§6](00-术语与错误码表.md) 再引用；
不得用未登记的码，也不得为了省事复用一个语义不符的码。

## 7. 端到端测试的形态

组织方式（与 `tools/check-spec.py` 的现有约定一致）：

```text
tests/circuit/
├─ led-blink.zs.yaml         # 工程清单：镜像 + MCU + 电路 + 元器件 + 能力 + run/report
├─ circuit.net.yaml          # 网表：nets[] + elements[]
└─ led-blink.trace.jsonl     # 期望 trace（golden）
```

一条命令跑一个工程并比对期望 trace：

```console
$ zs run tests/circuit/led-blink.zs.yaml --headless --trace out/led-blink.trace.jsonl
$ zs trace diff tests/circuit/led-blink.trace.jsonl out/led-blink.trace.jsonl --json
```

失败报告必须回答「**第几条事件开始不同**」，而不是「两个文件不一样」：

```json
{
  "schema_version": "1.0", "a": "tests/circuit/led-blink.trace.jsonl", "b": "out/led-blink.trace.jsonl",
  "identical": false,
  "first_diff": { "line": 8, "t_us": 1010, "kind": "component_current", "path": "$.brightness", "a": 0.55, "b": 0.41 },
  "stats": { "a_events": 18, "b_events": 18, "differing_fields": 1 }
}
```

文本渲染（同一份数据）：`第 8 条事件（t_us=1010, kind=component_current）起不同：$.brightness 0.55 → 0.41`。

比对规则：

| 项 | 规则 | 理由 |
| --- | --- | --- |
| 事件序列 | 逐条比对 `kind` 与顺序 | 顺序错说明调度或钩子派发顺序错（[12](12-运行时钩子与事件流.md)） |
| 数值字段 | 用**字段级容差**（`tolerance`）比对，不用 `==` | 浮点格式与积分法差异不应报假红 |
| `wall_ms` | **不计入**比对 | 它是挂死保护的量，不是仿真语义（[01§5](01-定位与原则.md)） |
| `summary` | 计数必须一致 | 覆盖率/解算次数是回归的有效信号 |
| 缺失/多出事件 | 一律失败 | 「少了一条事件」永远是真问题 |
| 更新 golden | 只允许显式 `--bless`，CI 禁止 | 与zhul [09§2](../../zhul/docs/09-测试与质量.md) 同一纪律 |

## 8. 交互式客户端（GUI）契约

| 项 | 契约 | 依据 |
| --- | --- | --- |
| 接入方式 | 进程内库调用（`Session`）+ 事件订阅 + 命令 RPC；**不共享可写状态** | §2 |
| 时间轴 / 回拖 | 回拖 = 恢复最近快照 + 从该点重跑到目标时刻 | [03§8](03-执行内核与镜像加载.md)：快照含寄存器、内存脏页、外设寄存器、NVIC、虚拟时间、**求解器状态** |
| 观察窗口 | 设备能力的 **Interactive Provider**（`display.pixel` / `audio.output` / `input.button` 等） | [11](11-设备能力接口.md)§5 能力名单 |
| 电路编辑器 | 只写**网表与元器件引用**（`ref` / `version` / `parameters` / `pin_map`） | [02§1](02-总体架构与子系统.md)：GUI 不含仿真逻辑 |
| 诊断显示 | 消费 §5.1 的 JSON 诊断（含 `spans` 与 `fixes`） | 编辑器与 CLI 措辞一致 |
| 输入注入 | 走 `on_user_input` 钩子 → 元器件状态 → 引脚电气状态 → 网络 | [02§2](02-总体架构与子系统.md) 反向路径 |
| 背压 | 交互 Provider 允许丢帧/滞后；**绝不允许**拽住虚拟时间 | [01§5](01-定位与原则.md) |

三条必须写进实现的规则：① **回拖不清空电气历史**——快照必须含求解器状态（电容电压、电感电流、
非线性元件状态），否则回拖会得到与第一次不同的曲线；② **关窗口不等于改行为**——交互 Provider 换成 `null`
时按 [11§4](11-设备能力接口.md) 降级或报 `E-Y3701`，**电气结果不得因有没有窗口而不同**；
③ **编辑器不越权**——GUI 不得改 `models/*.yaml`、内核参数，要改模型就走 [14](14-元器件注册与分发.md) 的校验路径。

## 9. 确定性、离线与缓存

| 项 | 规则 | 理由 |
| --- | --- | --- |
| 同 seed 同 trace | 同输入 + 同 seed → 逐事件一致；双跑比对进 CI | 原则 6；`E-Y3601` 兜底「随机没给 seed」 |
| 时间 / 并行 | 只用虚拟时间，墙钟仅做挂死保护；`--jobs` 只并行独立实例 | [01§5](01-定位与原则.md)；单实例内顺序不受并行度影响 |
| `--offline` | 禁止网络；缺包即 `E-Y4003`，**不静默降级到别的版本** | 原则 5「显式优于猜测」 |
| 缓存 | 默认 `$XDG_CACHE_HOME/zhul-simulation`（Windows `%LOCALAPPDATA%\zhul-simulation\cache`），`--cache-dir` 覆盖 | 缓存必须可清、可迁移、可禁 |
| 缓存键 / 失效 | 键 = `(包 sha256, runtime_api 版本, 内核版本, 宿主 ABI)`；任一键变化即未命中，`validate` 不读缓存 | 少一项就有「换内核后仍用旧缓存」的幽灵 bug；校验必须看真实字节 |

## 10. 实现顺序与验收

| # | 交付 | 验收（可执行） |
| --- | --- | --- |
| 1 | `zs check`（清单 + 镜像 + 型号 + 网表拓扑） | 镜像路径改错 → `E-Y1001` 退出码 2；`TIM3` 双频冲突 → `E-Y2003` |
| 2 | JSON 诊断渲染器 + 文本渲染器 + 退出码四档 | 同一份诊断两种渲染，`--json` 可被 JSON Schema 校验通过；四个工程分别命中 0/1/2/3 |
| 3 | `zs run` + `--trace` + 文本摘要 | 对 `tests/circuit/led-blink.zs.yaml` 产出的 trace 形态与期望一致 |
| 4 | `zs trace diff` + `zs report` | 改一个亮度值 → `first_diff.line` 精确指向该事件；`report.energy` 输出 `available: false` + 原因 |
| 5 | `zs test` + 结构化报告 | 跑通 `components/*/tests/*.yaml`；缺 `tolerance` 的用例报 `E-Y3602` |
| 6 | GUI 契约的第一版 RPC | GUI 与 CLI 跑同一工程得到**逐事件一致**的 trace（§1 规则 2） |

验收总口径：**任何一条经 GUI 能完成的验收，都能用一条 `zs` 命令完成；否则不算通过。**

## `zs mcs51`（8051 / STC8H）

```
zs mcs51 <hex> [--steps N] [--cycles N] [--clock-hz N] [--trace-out PATH] [--json] [--idle-loop]
```

吃 zhul 自研 8051 后端（`zl-cgen-8051`）产物，输出与其它核一致的 trace JSONL：
`{"kind":"pin","port":3,"pin":4,"level":"high"}`（8051 的 `Pn.m`，断言写 `pin:P3.4=high`）、
`{"kind":"uart_line",...}`、`{"kind":"pwm_duty",...}`、末尾 `run_stop` + `summary`。
`--uart-rx` 是往 UART1 注入的接收字节（固件轮询 `match console.read()` 能读到）；`--json` 输出单个 JSON 对象（summary + trace 数组）；`--idle-loop` 把 `SJMP $` 当"空转等中断"
（中断驱动固件必须加，否则会按停机收尾）。退出码：0 正常 / 1 故障 / 2 参数错误。

## `zs avr`（ATmega328P）

```
zs avr <hex> [--steps N] [--cycles N] [--clock-hz N] [--trace-out PATH] [--json] [--idle-loop] [--uart-rx <文本>]
```

吃 zhul 自研 AVR 后端（`zl-cgen-avr`）产物，输出统一 trace JSONL：
`{"kind":"gpio","port":"B","pin":5,"level":"high"}`（`PB5` = Arduino UNO 的 D13）、
`{"kind":"uart_line","port":"USART0",...}`、末尾 `run_stop` + `summary`。
缺省 `clock_hz = 16_000_000`（UNO 板载晶振）；`--idle-loop` 让 `RJMP .-2` 空转继续烧周期。

## `zs xtensa`（ESP8266 / LX106）

```
zs xtensa <hex> [--steps N] [--cycles N] [--clock-hz N] [--entry ADDR] [--trace-out PATH] [--json]
```

吃 zhul 自研 Xtensa 产物（第一批是 `zl-cgen-xtensa::alive` 的 ESP8266 自证程序），输出统一 trace JSONL：
`{"kind":"uart_line","port":"UART0","text":"ZL8266-ALIVE"}`、`{"kind":"gpio",...}`、末尾 `run_stop` + `summary`。
缺省 `clock_hz = 80_000_000`（ESP8266 缺省主频）；入口缺省 = 最低分段 + 8（alive 程序的常量池占前 8 字节），可用 `--entry` 覆盖；`case.yaml` 里对应写 `run.entry: "0x40100010"`（读回程序常量池 4 个字）。

## `zs wave`（trace → 可视化 / 标准格式）

```
zs wave <trace.jsonl>… [--html out.html] [--vcd out.vcd] [--gif out.gif] [--svg out.svg]
                       [--assets assets/viz] [--titles "A|B|C"]
                       [--from 0ms] [--to 5ms] [--title "…"] [--width N] [--height N]
```

* **`--html`（主推）**：生成交互式仿真回放页（**Apache ECharts 6.1**，本仓 `assets/viz/` 本地 vendor）；
  多路 trace 各成一个 section；`?reveal=0..1` 用于回放动画；
* **`--vcd`**：输出 **VCD**（GTKWave / Surfer / sigrok 直接打开）——不自己造查看器；
* **`--gif` / `--svg`**：旧的 Rust 手绘渲染，保留作**无网/无 Chrome 兜底**；
* PNG/GIF **直出**用可选开发工具：`python3 tools/viz/render_web.py out.html --png a.png --gif a.gif`
  （依赖 Chromium + Pillow，不进运行时依赖；`ZS_CHROME` 可指定浏览器路径）。

样例（多路：AVR PWM 方波 / 8051 PWM 呼吸 / 8051 UART 发送中断 / Xtensa S3 回显）：

```bash
zs wave /tmp/pwm.jsonl /tmp/breath.jsonl /tmp/uart.jsonl /tmp/s3.jsonl \
        --html target/demo/web/report.html --titles "AVR PWM|8051 PWM|8051 UART|Xtensa S3"
python3 tools/viz/render_web.py target/demo/web/report.html \
        --png target/demo/web/report.png --gif target/demo/web/replay.gif
```

## `zs test --html-report <目录>`（失败证据落图，2026-11-17 加）

`zs test` 失败时，把**失败用例的 trace** 落成 ECharts 报告页（与 `zs wave --html` 同一模板）：

```bash
zs test --html-report out/fail-reports          # 只给失败用例写 HTML
python3 tools/viz/render_web.py out/fail-reports/<case>.html --png out/fail.png
```

* 页面标题带 `失败证据 · <case id>`；窗口自动取 `0 ..= 最后事件`（事件全在 t=0 时退回整段窗口）；
* ECharts 资产目录：`ZS_WAVE_ASSETS` 环境变量 → 否则当前目录 `assets/viz`；找不到只提示、不静默降级；
* 需要 `--html-report` 才会写；与 `--trace-dir` 可同时用（前者 HTML、后者 JSONL）。

## `zs wave --data / --expect`（数据文件 + 预期核对）

```bash
zs wave <trace.jsonl> --data out/wave.json                # 写 zs.wave/1 指标（JSON）
zs wave <trace.jsonl> --expect tests/wave/xxx.zs.yaml     # 按预期文件核对，退出码 0/1/2
```

* `zs.wave/1` 字段：`pins[].{edges,high_us,duty_pct,rising_period_us}`、
  `pwm[].{samples,min_pct,max_pct,last_pct}`、`uart[].{lines,bytes,text}`（全部由 trace 事件算出）；
* `--expect` 支持 `pin/pwm/uart` 三段与 `{min,max}` 区间、`min_bytes`、`text_contains`；
* 格式与样例见 [《30-仿真数据产物与预期核对》](30-仿真数据产物与预期核对.md)，仓库样例在 `tests/wave/`。

## `zs schematic`（原理图模式，2026-11-17）

```bash
zs test <case.yaml> --circuit-trace /tmp/ct.jsonl      # 落电路求解快照（JSONL）
zs schematic <case.yaml> --circuit-trace /tmp/ct.jsonl --at 3us --svg out/schematic.svg
```

* 画电路结构（电源/电阻/LED/MCU 引脚/网表连线）+ 某次求解的电压/电流/LED 亮度；
* 不给 `--circuit-trace` 画结构图（明确提示"没有电气量"）；`--at` 取该时刻前最近快照；
* 格式、读图口径与边界见 [《31-原理图模式仿真》](31-原理图模式仿真.md)。
