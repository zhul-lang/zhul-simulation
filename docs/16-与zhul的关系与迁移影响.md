# 与zhul的关系与迁移影响

> zhul-simulation（Youzhu）设计文档 · 模块 16 · 版本 v0.1 · 2026-10-13 · 状态：草案（可评审）
>
> 索引：[README.md](README.md) ｜ 相关模块：[01 定位](01-定位与原则.md) ｜ [02 架构](02-总体架构与子系统.md) ｜ [03 执行内核](03-执行内核与镜像加载.md) ｜ [17 路线图](17-路线图与成熟度模型.md)

---

## 1. 这份文档回答什么

zhul-simulation原设计（zhul文档树里的 [`12-仿真与设备模型`](../../zhul/docs/12-仿真与设备模型.md)）把仿真定义为
**「源码 → 仿真」**：L1 宿主档（同一份源码编译到宿主）、L2 Renode、L3 QEMU、L4 真机。

本设计把输入契约改成**「镜像 → 仿真」**。这不是措辞变化，它改变了三件事：

1. zhul-simulation不再依赖任何编译前端，因此**不是一个语言特性，而是一个独立产品**；
2. 原来的 L1「宿主档业务逻辑测试」**不再属于zhul-simulation**，它是zhul `zl test --target host` 的职责；
3. 原来的「元器件模型」被提升为核心系统，因为要谈电路就得先有元器件与电气网络。

本文件把这三件事的**迁移后果、需要冻结的接口、以及对zhul的具体影响**一次说清。

## 2. 职责重新划界

| 能力 | 原来在哪 | 现在在哪 | 说明 |
| --- | --- | --- | --- |
| 同一份业务源码在宿主上跑测试 | zhul-simulation L1 | **zhul `zl test --target host`** | 保留，不动；那是「语言级」测试 |
| `bind` 测试替身 / `step(dt)` | zhul-simulation L1 | **zhul**（语言里的测试块） | 见zhul `spec/capabilities.json` 的 `lang.test-bind` |
| 任意工具链产物的二进制执行 | 无（Renode/QEMU 承担） | **zhul-simulation `zs-core`** | zhul-simulation的最大增量 |
| 外设寄存器行为 | Renode 设备模型 | **zhul-simulation `zs-model`** | 自研，可脱离 Renode |
| 电气网络与元器件模型 | 只在 L2 隐含 | **zhul-simulation `zs-net` + `zs-comp`** | 本设计的核心增量 |
| 启动冒烟（QEMU） | zhul-simulation L2/L3 | zhul-simulation（降级为可选引擎） | 不再作为主要路径 |
| 真机 HIL | zhul-simulation L4 | zhul-hardware（真机与硬件产出） | 归属更清楚 |

### 2.1 Renode / QEMU 的新位置

原设计把 Renode 当主引擎、QEMU 当冒烟引擎。新设计下：

- **主引擎是zhul-simulation自研**。理由：要表达电气行为、元器件与设备能力，必须在自己的时间轴与求解器上做；
  在 Renode 之上做电气网络求解只能得到「两套时间、两套状态」的分裂结果。
- **Renode / QEMU 降为可选的外部引擎后端**（`engine = "renode" | "qemu" | "native"`），
  用途是「某些芯片型号的行为参照系」与「启动冒烟」，而不是功能验收通道。
- 这条也解决了原设计的一个隐患：原设计 L3 说「QEMU 外设保真度极低，不作为功能验收」，
  但又把它放在 CI 的必跑项里——**一个不作为验收的必跑门禁**在工程上是矛盾的要求。

## 3. zhul侧需要做的事（按优先级）

| # | 事项 | 为什么需要 | 验收 |
| --- | --- | --- | --- |
| 1 | 冻结产物契约：`app.hex` / `app.bin` / `app.elf` 的命名与位置、加载地址、向量表位置、可选符号表 | zhul-simulation的输入契约完全依赖它；不冻结就会随zhul迭代而漂移 | 一份 `docs`/`spec` 段落 + zhul-simulation装载器对三个格式各跑通一次 |
| 2 | 产出可选符号表（ELF 已足够；裸 BIN 场景给 `.sym`） | 故障报文与 trace 要能回显函数名 | 断点/故障报文出现 `函数名+偏移` |
| 3 | 与zhul-simulation共用「元器件/引脚/极性」的事实来源 | 板级包的 `active_low`、引脚绑定、时钟配置属于同一套事实 | 同一块 Blue Pill 在zhul与zhul-simulation的引脚极性判定一致 |
| 4 | 明确 `spec/stdlib.json` 里 `test-double` 类（`FakeGpio` 等）只用于zhul侧 | 避免两套替身语义 | capability 矩阵里该条目的 `doc` 指向zhul |
| 5 | 把「仿真通过 ≠ 真机通过」的差异清单在两边共享 | 闭环反馈 | 差异清单条目同时引用zhul真机用例与zhul-simulation电路用例 |

第 3 条最容易被低估。zhul已经把「极性沿绑定链继承（应用 → 板级包 → 芯片引脚）」做成了设计
（[zhul 05§2.1](../../zhul/docs/05-外设与协议.md)）。zhul-simulation必须继承同一语义，而不是自己发明一套
「高电平点亮」的约定——否则同一个 LED 在两边的行为会不一致，而这种不一致极难排查。

## 4. zhul-simulation需要从zhul借的东西（只借「事实」，不借「代码」）

| 需要 | 来源 | 借用方式 |
| --- | --- | --- |
| 外设 `kind` 闭集与能力方法 | zhul [05-外设与协议](../../zhul/docs/05-外设与协议.md)§2–§3 | **名字必须一致**（[00§7](00-术语与错误码表.md)）；zhul-simulation不新增 kind |
| 芯片包 / 板级包里的器件事实 | zhul [07-包与构建系统](../../zhul/docs/07-包与构建系统.md) | 读取其数据（引脚、时钟、极性、容量），不调用其编译器 |
| SVD → 芯片包的经验 | zhul `zl svd` / `crates/zl-svd` | 复用**方法**（SVD 解析、寄存器映射生成、抽样核对），zhul-simulation侧独立实现自己的型号描述 |
| 周期估算口径 | zhul `crates/zl-arm/src/sim.rs::cycle_cost` | 复用**口径**（访存 2/分支 3/ALU 1），不是复用代码 |
| 门禁风格 | zhul `tools/` 与 CI | 同一套纪律：文档自校验、示例必须能跑、能力矩阵由脚本实测 |

**不借的东西**：编译前端、语法与类型系统、HIR/MIR、诊断码表（zhul-simulation用 `E-Yxxxx` 自有码段，避免冲突）。

## 5. 两套测试语法并存，不要合并

| | zhul `test` 块 | zhul-simulation电路级用例 |
| --- | --- | --- |
| 位置 | 源码内（`.zl`） | 独立文件（`*.zs.yaml`） |
| 验证对象 | 业务逻辑（同一份源码） | 这一版二进制 + 这张电路 |
| 时间 | 虚拟 `step(dt)`（宿主档调度器） | 虚拟 µs + 电气求解 |
| 替身 | `bind` 语言级替身 | 元器件模型 + 网表接线 |
| 失败含义 | 源码逻辑错了 | 二进制或电路错了 |

**结论**：两者并存、各自闭环，**不要**试图让一套语法同时表达两者。
如果未来要统一，统一的应该是**报告格式与 CI 入口**（都由 `zs`/`zl` 各自产出可比的 JSON），
而不是语法。理由：语法统一会迫使两边在类型系统、时间模型、绑定语义上互相将就，代价大于收益。

## 6. zhul原文档需要同步的改动（清单）

| 文件 | 现状 | 建议改动 |
| --- | --- | --- |
| [`zhul-simulation/docs/12-仿真与设备模型.md`](../../zhul/docs/12-仿真与设备模型.md) | 定义 L1–L4 与设备模型 | 改为「指向zhul-simulation」的简短说明：输入契约是镜像，引擎归属zhul-simulation；保留「诚实边界」与「行为用例」两节（它们被zhul-simulation继承） |
| [`zhul-simulation/docs/10-路线图与里程碑.md`](../../zhul/docs/10-路线图与里程碑.md) | zhul-simulation P3–P4 | zhul-simulation的里程碑移入本仓库 [17](17-路线图与成熟度模型.md)，zhul只保留依赖关系 |
| [`zhul-simulation/spec/abi-and-targets.md`](../../zhul/spec/abi-and-targets.md)§1 | 「仿真（Renode/QEMU）产物仍是 thumbv7m ELF」 | 补一句：zhul-simulation以 ELF / HEX / BIN 三者之一为输入，ELF 可带符号表 |
| [`zhul-simulation/README.md`](../../zhul/README.md) 产品表 | zhul-simulation = 仿真平台（未开始） | 状态改「设计完成（`zhul-simulation/`）」并给路径 |
| [`zhul-simulation/docs/09-测试与质量.md`](../../zhul/docs/09-测试与质量.md)§4 | 「与仿真模块的分工」按旧定义 | 改为一句话指向zhul-simulation，避免两处维护 |

**注意**：这些改动在zhul仓库里属于「跨产品引用」，需要zhul侧的 `tools/check-docs.py` 仍能通过
（它校验码表、文法、链接与 JSON）。改完必须跑一遍zhul门禁。

## 7. 迁移风险

| 风险 | 影响 | 缓解 |
| --- | --- | --- |
| 两处维护「仿真边界」导致说法不一致 | 评审与用户困惑 | zhul侧只留指针，正文唯一来源是zhul-simulation 15§5 |
| 引脚极性/时钟事实出现两个来源 | 同一个 LED 两边行为不同 | zhul 05§2.1 是唯一权威，zhul-simulation读它的数据（§3 第 3 条） |
| zhul-simulation实现野心过大（既要内核又要电路求解） | 迟迟不能交付 | 17 的分阶段：P0 只做「装载 + 执行 + SysTick + 一个 GPIO」，电路求解在 P1 之后 |
| Renode/QEMU 后端被提前实现 | 时间被外部依赖吃掉 | 列为可选引擎，**不进 L1 验收** |
| 与zhul耦合过深变成「zhul的仿真插件」 | 丢掉「支持任意工具链」这一核心价值 | zhul-simulation的 CI 必须包含一个**非zhul**固件（例如 GCC 编译的裸机 blinky）作为冒烟 |

最后一条是这套设计的**存在理由**：如果zhul-simulation只能跑zhul的产物，那它就不该独立成产品。
因此从第一天起，CI 里就该有一份 GCC（或第三方 SDK）编译出的 hex。这是设计级的约束，不是测试细节。
