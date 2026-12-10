# 代码型元器件 API

> zhul-simulation（Youzhu）设计文档 · 模块 08 · 版本 v0.1 · 2026-10-13 · 状态：草案（可评审）
>
> 索引：[README.md](README.md) ｜ 相关模块：[00 术语与错误码](00-术语与错误码表.md) ｜ [01 定位](01-定位与原则.md) ｜ [02 架构](02-总体架构与子系统.md) ｜ [05 求解器](05-电气网络与求解器.md) ｜ [07 元器件规范](07-元器件规范与开发方式.md) ｜ [11 设备能力](11-设备能力接口.md) ｜ [12 运行时钩子](12-运行时钩子与事件流.md) ｜ [15 测试规范](15-元器件与仿真测试规范.md)

---

## 1. 范围与参考实现

**职责**：把 [00§3](00-术语与错误码表.md) 的四接口分层落到 Rust trait、宿主 ABI 与沙箱上，并说明代码型元器件「能做什么、不能做什么、做错了报什么」。

| 做 | 不做 |
| --- | --- |
| 四个 trait 与四类 `ctx` 的签名方向 | 冻结 ABI（冻结后另立版本号，见 §5） |
| 权限边界与越权诊断 | 真实设备驱动、操作系统 API 封装 |
| WASM 宿主函数表、内存与时间预算 | JIT/优化策略（不影响语义） |
| 快照、错误、事件排序契约 | 求解器数值行为（[05](05-电气网络与求解器.md)） |

参考实现是 `components/ssd1306/`：它是**示范件**，只提供结构与契约，**刻意不实现命令表**。为固定接口形状，`components/ssd1306/model/src/lib.rs` 已经写了 `initialize` / `on_logic_event` / `on_analog_step` / `on_timer` / `snapshot` / `restore` / `capabilities` 七个方法的骨架，并在注释里标出「P2.4 实现」的位置。读本文时请把它当留白清单：**留白处就是本文定义了接口、但首期不填实现的地方**。

## 2. 四接口分层在 Rust 里的表达

四层各自一个 trait、各自一个版本键，与 `component.yaml` 的 `model.interfaces`、`runtime_api` 一一对应：

| 接口层 | trait | 版本键 | 声明方式 | 典型实现者 |
| --- | --- | --- | --- | --- |
| 电气模型 API | `ElectricalModel` | `electrical` | `model.interfaces: ["electrical"]` | RLC、二极管、三极管 |
| 逻辑与协议 API | `LogicProtocol` | `logic_protocol` | `model.interfaces: ["logic_protocol"]` | 显示屏、传感器、存储芯片 |
| 运行时事件 API | `RuntimeEvents` | `runtime_event` | `model.interfaces: ["runtime_event"]` | 所有需要时间或状态的模型 |
| 设备能力 API | `CapabilityConsumer` | `device_capability` | `model.capabilities_used` + `runtime_api.device_capability` | LED、蜂鸣器、按键 |

**一个必须记住的 schema 事实**：`spec/schema/component.schema.json` 的 `model.interfaces` 只接受 `electrical` / `logic_protocol` / `runtime_event` 三个值。设备能力不算「实现的接口」，而算「消费的能力」，因此用 `capabilities_used` 声明，`CapabilityConsumer` 由内核在加载期按清单装配。写包时若把 `device_capability` 塞进 `interfaces`，门禁会直接失败。

四条规则：

1. **只实现自己声明的层**：`interfaces` 里没写的层，内核给默认空实现（Rust trait 的默认方法），模型不得依赖它被调用。
2. **调用未声明的层是内核的 bug**，不是模型的兜底责任。反例：模型把 `on_timer` 当主循环用（「反正会被调」），但它在清单里只声明了 `electrical` → 永不触发，表现为「偶发不工作」这类最难查的缺陷。
3. **版本独立递增**：任一层的 major 不兼容即 `E-Y4011`，拒绝加载不降级（[01§4](01-定位与原则.md)）。示范件声明的四个版本键（`electrical` / `logic_protocol` / `runtime_event` / `device_capability`）都是 `1.0`。
4. **依赖单向**：元器件 → 能力；能力实现不得回调元器件内部控制流。

## 3. 设计方向签名

以下是**方向签名，不是最终签名**：参数的所有权形式、`ctx` 的拆分粒度会在接口冻结评审（P2.1）时重新确认。所有可失败的钩子统一返回 `Result<(), ComponentError>`，因为「模型内部错误」必须可上报，而不是 panic 或静默返回。

```rust
/// 电气模型 API（版本键 electrical）
pub trait ElectricalModel {
    /// 把自身方程转成印记（stamp）交给求解器。求解器不认识元器件类型，只认识印记 ——
    /// 这是它能对新元件保持闭集的原因（02§4、05§2.1）。
    fn stamp(&mut self, ctx: &mut StampContext) -> Result<(), ComponentError> { Ok(()) }

    /// 引脚电气状态变化（含模式切换、上下拉切换、AF 复用）。
    /// 时机由内核决定（12 运行时钩子）；这里读的是节点电压，不是逻辑电平。
    fn on_pin_change(&mut self, ev: PinChange, ctx: &mut AnalogContext) -> Result<(), ComponentError> { Ok(()) }

    /// 模拟求解步：读求解器解出的电压/电流，更新自身状态（亮度、频率、显存计数）。
    fn on_analog_step(&mut self, ctx: &mut AnalogContext) -> Result<(), ComponentError> { Ok(()) }
}

/// 逻辑与协议 API（版本键 logic_protocol）
pub trait LogicProtocol {
    /// 起始/停止/地址匹配/ACK 由本层负责；模型只处理「确认是发给我的数据」，
    /// 因此同一个模型能同时支持 I²C 与 SPI 两种接线（见示范件的 on_logic_event）。
    fn on_logic_event(&mut self, ev: LogicEvent, ctx: &mut RuntimeContext) -> Result<(), ComponentError> { Ok(()) }

    /// 一次完整总线事务（帧边界），用于流式协议与统计。
    fn on_bus_transfer(&mut self, tx: BusTransfer, ctx: &mut RuntimeContext) -> Result<(), ComponentError> { Ok(()) }
}

/// 运行时事件 API（版本键 runtime_event）
pub trait RuntimeEvents {
    /// 初始化：只做参数校验与静态分配，不得产生外部副作用。
    /// 参数校验失败要在**加载期**失败，而不是跑到一半。
    fn initialize(&mut self, ctx: &mut InitContext) -> Result<(), ComponentError> { Ok(()) }

    /// 虚拟定时器到期。id 由模型在 initialize 中用 ctx.timers() 注册时返回。
    fn on_timer(&mut self, id: TimerId, ctx: &mut RuntimeContext) -> Result<(), ComponentError> { Ok(()) }

    /// 复位：状态回到确定初值（不是「保留当前值」）。
    fn on_reset(&mut self, ctx: &mut RuntimeContext) -> Result<(), ComponentError> { Ok(()) }

    /// 用户输入：只经由能力层到达，且必须回到电气层（02§2 的唯一反向路径）。
    fn on_user_input(&mut self, ev: UserInput, ctx: &mut RuntimeContext) -> Result<(), ComponentError> { Ok(()) }

    /// 保存/恢复：必须覆盖**全部**状态变量（§7），否则 restore 后行为漂移。
    fn snapshot(&self) -> ComponentState;
    fn restore(&mut self, state: &ComponentState) -> Result<(), ComponentError> { Ok(()) }
}

/// 设备能力 API（版本键 device_capability）：只声明「我需要什么」，不声明「怎么呈现」。
pub trait CapabilityConsumer {
    fn capabilities(&self) -> CapabilitySet;
}
```

示范件是这份签名的第一个使用者：它声明 `electrical` / `logic_protocol` / `runtime_event` 三层，于是必须实现 `initialize` / `on_logic_event` / `on_analog_step` / `on_timer` / `snapshot` / `restore`；而 `capabilities()` 返回 `CapabilitySet::new().require("display.pixel").optional("trace.output")`，与 `component.yaml` 的 `capabilities_used` 必须一致（不一致 → `E-Y3701` 或 `E-Y4012`）。它**刻意留白**的三处也说明边界：命令表（器件事实的体力活）、`dirty_pages` 的推送（能力层的活）、以及「未实现命令」的完整清单（只留了注释与记账调用）。

**签名还要处理的六件事**（每一项都可能在评审中改变形状）：

| # | 待定项 | 现状与倾向 |
| --- | --- | --- |
| 1 | 初始化失败 | `initialize` 返回 `Result`；失败必须让用例在加载期失败 |
| 2 | 模型内部错误 | 需要表内码（§6.3）；在此之前不得用别的码冒充 |
| 3 | 参数校验 | 集中在 `initialize`（`ctx.parameters()`），不在每个事件里重复校验 |
| 4 | 步长 | `AnalogContext` 必须给出本步 `h` 与实际积分法，模型不得自己猜时间 |
| 5 | 事件排序 | 由内核保证（§8），模型不得依赖「同一时刻事件的相对顺序」 |
| 6 | 状态兼容性 | `ComponentState` 必须带字段集合信息，`restore` 遇到未知或缺失键要报错而不是忽略 |

## 4. `ctx` 的权限边界

四类 `ctx`（`InitContext` / `RuntimeContext` / `AnalogContext` / `StampContext`）是模型与内核之间的**唯一通道**。模型拿到的是作用域受限的借用，不是内核句柄。

| 允许（通过 `ctx`） | 禁止 | 越权码 |
| --- | --- | --- |
| 读节点电压/支路电流：`ctx.node_voltage("vcc")` | 持有 `&mut Kernel` 或克隆内核内部状态 | `E-Y4010` |
| 注入激励、改自身状态：`ctx.inject(..)` / `ctx.set_analog(..)` | 直接写求解器矩阵，或去改别的元器件 | `E-Y4010` |
| 注册/取消虚拟定时器：`ctx.timers()` | `sleep`、`Instant::now()`、任何真实时钟 | `E-Y4010` |
| 写 trace：`ctx.trace().unsupported_command(..)` | 打开文件、写 stdout、发网络请求 | `E-Y4010` |
| 请求已声明能力：`ctx.capability("display.pixel")` | 使用**未在 `capabilities_used` 声明**的宿主设备 | `E-Y4012` |
| 随机（若确需）：`ctx.random(seed)` | 未播种随机 | `E-Y3601` |

**为什么这么严**：沙箱边界必须与 `component.yaml` 的声明一一对应，否则「声明了什么」在评审里就没有意义。反例：模型在 `initialize` 里读 `/dev/urandom` 取抖动种子——本地跑看起来没问题，进了 CI 或换机器 trace 就不再可复现；`E-Y3601` 想拦的正是这类行为，而沙箱让它根本执行不到。

补充两条容易忽略的边界：

- **不得访问文件系统/网络/真实时钟**，包括「只读」和「只想打日志」；日志走 `ctx.trace()`。
- **不得持有跨调用的内核借用**：模型不得把 `ctx` 或其中任何引用存进自己的字段。这是 `ctx` 用生命周期参数而不是 `'static` 的原因。

## 5. 运行形态：默认 WASM 沙箱

```
component.yaml (model_type: code, model.file: model/, model.entry: ...)
      │  zs-comp 加载 → zs-wasm 实例化（wasmtime）
      ▼
┌──────────────────────────────────────────────────────────┐
│ WASM 线性内存（有上限）                                  │
│   模型状态（Rust struct 编译而成）                       │
├──────────────────────────────────────────────────────────┤
│ 宿主函数表（只暴露 ctx 允许的动作，带 ABI 版本号）        │
│   zs.node_voltage · zs.inject · zs.timer_set ·           │
│   zs.trace_write · zs.capability_request · zs.random     │
├──────────────────────────────────────────────────────────┤
│ 预算：线性内存上限 · 单步燃料/指令上限 · 墙钟预算         │
└──────────────────────────────────────────────────────────┘
```

| 项 | 约定 | 理由 |
| --- | --- | --- |
| 默认运行形态 | **WASM 沙箱（`wasmtime`，`zs-wasm` crate）** | 原生动态库要自己设计 ABI、版本兼容与进程隔离；把它当默认方案等于把安全性交给第三方模型的自觉（[01§8](01-定位与原则.md)） |
| 原生 Rust | 仅 `trust: builtin` 的内置元器件，且与内核**同版本发布** | `components/ssd1306/model/src/lib.rs` 属此列；内核升级必须同步重建，否则 `E-Y4011` |
| ABI 版本 | 宿主函数表带版本；包在 `runtime_api` 里声明各层版本 | 不兼容 → `E-Y4011`，拒绝加载 |
| 内存预算 | 单实例线性内存上限（首期 16 MiB），超出即 trap 并转诊断 | 与 [05§8](05-电气网络与求解器.md) 的矩阵上限同精神：不让一个用例吃掉全部内存 |
| 时间预算 | 虚拟时间由内核给；墙钟预算只做挂死保护 | 超限 → `E-Y3603`，**不影响任何仿真语义**（[01§5](01-定位与原则.md)） |
| 确定性 | 随机必须走 `ctx.random(seed)`；禁止 WASI 的时钟/文件/网络导入 | 同输入 + 同 seed → 同 trace |
| 宿主函数表 | 只包含模型声明过的能力与四类 `ctx` 的动作 | 表要小到能被评审逐条看过 |

**trap 如何转成诊断**：WASM 陷阱（越界访问、除零、`unreachable`、燃料耗尽、宿主函数拒绝）不允许让进程崩溃，必须转成 `ComponentError` 并由运行时报出。报文必须包含：模型 id、宿主函数名（若是宿主拒绝）、trap 类别、当时的虚拟时间戳。

| 陷阱来源 | 诊断 |
| --- | --- |
| 宿主函数因越权而拒绝 | `E-Y4010`（沙箱越权） |
| 使用未声明能力 | `E-Y4012`（权限未声明却使用宿主设备） |
| 能力在配置里被禁用 | `E-Y3701`（请求了不可用能力）/ `E-Y3702`（Provider 配置非法） |
| ABI 或 `runtime_api` 不匹配 | `E-Y4011` |
| 燃料/内存预算耗尽 | 按挂死保护语义记为 `E-Y3603` |
| 模型自身缺陷（除零、越界、`unreachable`） | **表中暂无专码** → 见 §6.3 |

## 6. 参数校验与错误处理

### 6.1 `ComponentError` 的分类

| 分类 | 语义 | 表内码 | 发生时机 |
| --- | --- | --- | --- |
| 参数错误 | 缺失、类型不符、`quantity` 缺 `unit` | `E-Y5001` | `initialize`（加载期） |
| 参数越界 | 超出 `min`/`max` | `E-Y5002` | `initialize` |
| 不支持 | 命令/尺寸超出实现范围 | `E-Y7002`（声明了未实现，告警级）；能力维度用 `E-Y3701` | 加载期 / 运行期 |
| 越权 | 文件、网络、真实时钟、未声明宿主设备 | `E-Y4010` / `E-Y4012` | 任意时刻 |
| 版本 | ABI / `runtime_api` 不兼容 | `E-Y4011` | 加载期 |
| 模型内部错误 | trap、状态损坏、不可达 | 待补（§6.3） | 运行期 |

### 6.2 禁止静默降级

三条硬规则：

1. **校验失败不取默认值**。示范件对 `width` / `height` 的处理就是这个态度：只支持 128×64，其它尺寸**明确拒绝**（而不是取默认值继续跑）。「用默认值继续」等于给出一个错的答案。
2. **未实现的命令必须记账**。`on_logic_event` 收到未知命令时，先 `ctx.trace().unsupported_command("display.ssd1306", value)` 再返回不支持。示范件注释写得很清楚：*「不允许『没实现就当没发生』——那会让上层固件在仿真里看起来正常、真机上黑屏。」*
3. **降级只能由清单显式允许**。能力不可用时的降级策略写在工程清单的 `capabilities` 节里（如 `provider: "headless"`），不是模型自己决定。

| 反例 | 后果 |
| --- | --- |
| 未实现的命令返回 `Ok(())` | 固件在仿真里跑通、真机黑屏；用户拿到的绿灯是假的 |
| 参数越界截断到 `max` | 电阻 0 Ω 被悄悄当成 0.001 Ω，分压结果全错且无人告警（`E-Y5002` 想拦的正是这个） |
| 缺能力时静默不显示 | 「显示类元器件无头跑不了」，违反 [01§9](01-定位与原则.md) 无头优先 |

### 6.3 需要但表中暂缺的码（实现前必须先补进 [00§6](00-术语与错误码表.md)）

`E-Y` / `W-Y` 是**冻结名单**：需要新码时先加到 [00§6](00-术语与错误码表.md) 再引用。本模块需要两个语义，目前表里没有：

| 需求 | 建议码段 | 说明 |
| --- | --- | --- |
| 代码型模型的运行期内部错误（trap、状态损坏） | 按最接近的表内码归类（越权 `E-Y4010`、API 不兼容 `E-Y4011`、其余按模型错误上抛） | 与「沙箱 / ABI」同段 |
| 快照与恢复不一致 | 以行为用例断言失败 `E-Y7001` 表述（同一段输入两路 trace 不一致） | 见 §7 的检测手段 |

本文与实现**一律只使用 [00§6](00-术语与错误码表.md) 表内已登记的码**。设计期草稿里出现过三个越表码（一个自造的参数码、一个自造的快照码、一个自造的奇异矩阵码），现已全部消除：参数越界统一用 `E-Y5002`，快照/行为不一致统一以断言失败 `E-Y7001` 表述，奇异矩阵统一用 `E-Y3403`。若将来确实需要新语义，先登记 00§6 的码表再引用（`tools/check-docs.py` 会拒绝未登记的码）。

## 7. 状态快照契约

`snapshot` / `restore` 是断点续跑、GUI 时间轴回拖与「同一用例两路对照」的基础。

| 规则 | 理由 | 违反表现 |
| --- | --- | --- |
| `snapshot` 必须包含**全部**状态变量 | 漏一个变量，`restore` 后行为漂移 | 见下方检测手段 |
| 派生态可以不存，但 `restore` 后必须保守重建 | 例如示范件 `restore` 后把 `dirty_pages` 置为全 1，宁可多传一帧 | 不重建 → 少一帧、脏区域丢失 |
| `restore` 遇到未知或缺失键必须报错 | 忽略等于静默用默认值继续跑 | 行为漂移且无告警 |
| 快照必须可序列化、与运行形态无关 | 原生与 WASM 实例要能在同一 ABI 版本内互相恢复 | 换形态后状态丢失 |

**检测手段（写成元器件用例，不靠人工 review）**：

```
A 路：跑到 t1 → snapshot → 继续跑到 t2          → trace_A
B 路：载入 A 在 t1 的快照 → 从 t1 跑到 t2        → trace_B
断言：trace_A 与 trace_B 逐事件一致（时间戳、事件类型、数值）
```

不一致即**断言失败**（`E-Y7001`）。若 §6.3 的「快照不一致」专码补进表内，再把这条断言升级为专码。这条检测的价值在于：它把「快照写全了没有」从主观判断变成可回归的事实。

反例：模型只存了 `gddram`（显存）却漏了 `page` / `column` 指针。A 路继续写入落在第 3 页，B 路落在第 0 页——`framebuffer_match` 会给出两个答案；若没有人做 A/B 对照，这个缺陷只会在用户「回拖时间轴」时偶发出现。示范件的 `snapshot` 明确存了 `gddram` / `page` / `column` / `expecting_data` 四项，正是这条规则的示范。

## 8. 生命周期、钩子与事件排序

**钩子是时机，接口是能力边界**（[00§2](00-术语与错误码表.md)、[01§4](01-定位与原则.md)）：

| 钩子 | 所属接口层 | 时机 | 边界 |
| --- | --- | --- | --- |
| `on_init` | `RuntimeEvents` | 实例化后一次 | 只分配与校验，无外部副作用 |
| `on_pin_change` | `ElectricalModel` + `LogicProtocol` | 引脚电气状态变化 | 读节点电压，不读逻辑电平 |
| `on_logic_event` | `LogicProtocol` | 字节/帧到达 | 只处理属于自己的数据 |
| `on_analog_step` | `ElectricalModel` | 求解步 | 读电气解，更新自身状态并产出 `component.*` 事件 |
| `on_timer` | `RuntimeEvents` | 虚拟定时器到期 | 只依赖虚拟时间 |
| `on_bus_transfer` | `LogicProtocol` | 总线事务完成 | |
| `on_user_input` | `CapabilityConsumer` → `RuntimeEvents` | 输入到达 | 必须回到电气层（[02§2](02-总体架构与子系统.md) 的反向路径） |
| `on_reset` | `RuntimeEvents` | 复位 | 状态回确定初值 |
| `on_snapshot` | `RuntimeEvents` | 存/取状态 | 见 §7 |
| `on_destroy` | `RuntimeEvents` | 卸载 | 不得产生仿真语义 |

并发模型（首期明确）：

| 约束 | 说明 | 理由 |
| --- | --- | --- |
| 单线程 | 所有钩子在同一线程内调用，模型不需要内部并行 | 可复现优先：并行会让事件顺序依赖调度 |
| 非重入 | 同一实例的钩子不嵌套调用；模型不得在钩子里回调内核触发自己 | 避免递归与状态撕裂 |
| 事件排序由内核保证 | 同一虚拟时间戳内按固定优先级派发（[06§4](06-虚拟时间与事件总线.md)） | trace 逐字节可复现 |
| 不得阻塞 | 长任务拆成定时器分段 | 阻塞会拽住虚拟时间，违反 [01§5](01-定位与原则.md) |

反例：模型在 `on_analog_step` 里用「每 10 步算一次」的计数器替代定时器。步长会随电路与收敛情况变化，这个「10 步」在另一张电路上等价于别的时间——行为不可复现。**时间只能来自虚拟时间。**

## 9. 实现顺序与验收

| # | 切片 | 验收（必须能失败） |
| --- | --- | --- |
| 1 | 四个 trait + 默认空实现 + 版本键 | 声明 `electrical` 的模型不再被要求实现 `on_timer`；声明 2.0 的包报 `E-Y4011` |
| 2 | `InitContext` + 参数校验 | 越界参数报 `E-Y5002`；缺参数/缺单位报 `E-Y5001`；未实现字段告警 `W-Y7002` |
| 3 | 内置原生形态（`trust: builtin`）跑通示范件 | 写入一页数据 → `snapshot` → `restore` → 继续写，A/B 两路 trace 一致（§7） |
| 4 | `zs-wasm` 宿主 + 宿主函数表 | 同一份代码模型在原生与 WASM 下跑同一用例，电气结果与 trace 一致 |
| 5 | 权限与 trap 转诊断 | 模型尝试开文件 → `E-Y4010`；使用未声明能力 → `E-Y4012`；越界 trap 不让进程崩 |
| 6 | 无头 / 交互双 Provider（**核心验收**） | **同一份代码模型在无头与交互 Provider 下电气行为一致**：`display.pixel` 一个写 JSONL/PNG、一个开窗口，`net_solved` 与 `component_current` 必须逐事件相同 |
| 7 | 命令记账 | 未知 I²C 命令必须在 trace 里出现 `unsupported_command` 记录，且用例仍可继续 |

第 6 项是本模块的核心验收：**如果换 Provider 会改变电气结果，就说明展示逻辑泄漏进了模型**——那正是 [01§3](01-定位与原则.md) 要守住的红线。第 7 项守的是另一条：模型可以「暂时不实现」，但不可以「假装实现了」。
