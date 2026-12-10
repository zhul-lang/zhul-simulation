# zhul-simulation规范（spec/）

> zhul-simulation（Youzhu）· 规范（规范性文本） · 版本 v0.1 · 2026-10-13 · 状态：草案（可评审）
>
> 设计动机与取舍见 [`../docs/`](../docs/README.md)。本目录只回答「**到底是什么**」。

---

## 1. 分工

| 位置 | 回答 | 变更纪律 |
| --- | --- | --- |
| `docs/` | 为什么这样设计 | 评审即可改 |
| `spec/`（本目录） | 字段、取值域、约束是什么 | **向后兼容优先**；破坏性变更必须升版本并在 docs 里记录迁移 |
| `components/`、`tests/` | 长什么样（参考实现与期望输出） | 必须能通过 `tools/check-spec.py` |

实现与 agent 的唯一依据是 `spec/`；文档里的示例只能作为说明。两者冲突时以 `spec/` 为准，
并把文档改对（与zhul `spec/` 的纪律相同）。

## 2. 文件清单

| 文件 | 约束对象 | 对应文档 |
| --- | --- | --- |
| `schema/component.schema.json` | `component.yaml`：身份、参数、引脚、模型/封装/符号/外观引用、运行时 API 版本 | [07](../docs/07-元器件规范与开发方式.md) [09](../docs/09-引脚系统.md) |
| `schema/model.schema.json` | `models/*.yaml`：声明式电气模型的 kind 闭集与每种 kind 的字段、保真度 | [05](../docs/05-电气网络与求解器.md) [07](../docs/07-元器件规范与开发方式.md) |
| `schema/pin-type.json` | 引脚电气类型与 drive_mode 的**电气语义**、连接规则、冲突解决顺序 | [09](../docs/09-引脚系统.md) |
| `schema/symbol.schema.json` | `symbols/*.yaml`：原理图图形与引脚显示位置 | [10](../docs/10-封装符号与外观.md) |
| `schema/footprint.schema.json` | `footprints/*.yaml`：焊盘、外形、引脚编号、制造层 | [10](../docs/10-封装符号与外观.md) |
| `schema/view.schema.json` | `views/*.yaml`：物理量 → 可视量的映射与无头 fallback | [10](../docs/10-封装符号与外观.md) [11](../docs/11-设备能力接口.md) |
| `schema/circuit-test.schema.json` | `*.zs.yaml`：用例的结构、动作、断言类型；`level` 取值域含前四层与第 5 层 `firmware_e2e` | [15](../docs/15-元器件与仿真测试规范.md) [19](../docs/19-固件E2E测试分类.md) |
| `schema/zs-project.schema.json` | 工程清单 `zs.toml`：镜像、MCU、电路、元器件实例、能力、运行与报告 | [13](../docs/13-CLI与GUI客户端契约.md) |
| `schema/component-package.schema.json` | 元器件包清单：版本、依赖、运行时 API、权限、校验和、签名、信任档 | [14](../docs/14-元器件注册与分发.md) |
| `schema/device-capability.schema.json` | 设备能力声明与 Provider 配置（headless / interactive / null） | [11](../docs/11-设备能力接口.md) |
| `schema/mcu-model.schema.json` | MCU 型号专属字段（`models/mcu/*/model/mcu.yaml`）：CPU、地址空间、寄存器 `access`/`readback`、时钟树、引脚复用、中断 | [04](../docs/04-MCU与外设模型.md) |

## 3. 命名与版本约定

| 项 | 约定 |
| --- | --- |
| 元器件 id | `namespace.name`，小写 + 下划线，至少两段：`passive.resistor`、`indicator.led` |
| MCU 型号 id / 落位 | 同为点分 id（`st.stm32f103c8t6`）；包放 `models/mcu/<id>/`，**不**放 `components/`；不得被网表实例化（`E-Y3003`） |
| 包版本 / 模型版本 | `x.y.z`；模型接口变更按 major 走（模型与所属包同版本发布） |
| 接口版本 | `x.y`；四接口各自独立：`electrical` / `logic_protocol` / `runtime_event` / `device_capability` |
| schema 版本 | 每份描述文件的 `schema_version: "1.0"`（描述文件自己的版本，不等于包版本） |
| 单位 | `quantity` 参数必须带 `unit`；SI 基单位（`ohm` `F` `H` `V` `A` `Hz` `s` `%` `W`） |
| 引脚 id | 字母开头，`[A-Za-z][A-Za-z0-9_]*`；模型**只能用 id 引用引脚** |
| 网表节点 | `UPPER_SNAKE` 约定（非强制）；`ground_net` 默认 `GND` |

## 4. 校验

```console
$ python3 tools/check-spec.py        # 结构 / 交叉引用 / 引脚一致性 / 覆盖率 / schema 自检
$ python3 tools/check-spec.py -v     # 逐项打印通过情况
$ python3 tools/check-docs.py        # docs/ 的链接、错误码登记、旧名与体例
```

E2E 用例（`tests/e2e/*/case.yaml`）的结构另有约束，见 [19§5](../docs/19-固件E2E测试分类.md)：
镜像哈希必须与 `firmware.sha256` 一致、`inject[].kind` 必须是闭集、`expect.assert` 的 `level` 必须是
`firmware_e2e`、期望 trace 的 `run_stop` 必须落在 `run.virtual_time_limit` 上（装载即失败的情形豁免）。
`case.yaml` 的 schema（`spec/schema/e2e-case.schema.json`）**尚未产出**，实现期落地前不得依赖未写入 schema 的字段名。

现有门禁做的事：

1. **结构**：各描述文件的必填字段、取值域、类型；
2. **交叉引用**：`component.yaml` 引用的 model / symbol / footprint / view 文件必须真实存在；
3. **引脚一致性**：符号引脚集合与封装 `pin_map` 必须与 `component.pins` **恰好相等**——
   多了是错，少了也是错（不画的引脚必须显式写 `hidden: true`，见 [10§4](../docs/10-封装符号与外观.md)）；
4. **覆盖率**：每个元器件至少一条测试用例；代码型元器件必须有 `model/` 目录；
5. **schema 自检**：`spec/schema/*.json` 可解析、每个 `$ref` 都能解析到已定义的 `$defs`；
6. **红线检查**：`view.bindings[].source` 必须来自模型物理量（`component.*`），不得引用引脚电平；
   数值断言必须显式给出 `tolerance`；用例里不得出现「按配置回填期望值」的字段；
7. **E2E 用例**：`tests/e2e/*/case.yaml` 的字段齐备、镜像哈希匹配、注入点闭集、
   断言层为 `firmware_e2e`、`run_stop` 与运行上限自洽、目录内不得放源码；
   并且**夹具本身是好的**——Intel HEX 每一行的校验和必须自洽
   （设计期真的写出过一个校验和算错的 hex，而当时所有门禁都是绿的：门禁不认识夹具内容，就等于没检查夹具）；
8. **文档一致性**（`check-docs.py`）：相对链接必须可解析（含跨仓库的 `../../zhul-simulation/`）、
   引用的 `E-Y`/`W-Y` 码必须在 [00§6](../docs/00-术语与错误码表.md) 登记过、不得出现旧名
   `mcutest`/`mcpkg`、正文文档必须有版本行与索引行。

**尚未纳入脚本、待实现侧补齐的校验**（属于 [15](../docs/15-元器件与仿真测试规范.md) 的实现期门禁）：

- 用标准 JSON Schema 校验器复核本目录的 schema（脚本只做自检，不做完整子集校验）；
- 行为用例与真机结果对账；
- trace 逐字节回归比对与确定性双跑比对。

## 5. 变更流程

1. 改 schema 前先确认这是**规范变更**还是**示例写错**；前者必须同步 `docs/` 对应章节。
2. 破坏性变更（删字段、改语义、改取值域）必须：升 `schema_version`、在 `docs/` 记录迁移说明、
   更新 `components/` 下的全部参考包。
3. 新增声明式模型 kind 是**规范变更**：先改 `model.schema.json` 与求解器，再允许元器件使用
   （与zhul「外设 kind 是闭集」同一条纪律）。
4. 任何改动后必须 `python3 tools/check-spec.py` 全绿。
