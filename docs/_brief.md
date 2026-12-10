# 协作简报：zhul-simulation设计文档树

> 本文件是**写作约定**，不是产品文档。给参与撰写zhul-simulation设计文档的人与 agent 看。
> 位置：`zhul-simulation/docs/_brief.md`。

## 1. 产品一句话

**zhul-simulation（Youzhu）** 是 MCUTest 项目的**仿真运行时与元器件系统**，Rust 实现，命令行入口 **`zs`**。

- 输入：**编译产物**（Intel HEX / SREC / 裸 BIN / ELF）+ 工程清单 `zs.toml` + 网表 + 元器件包。
- **不解析源码**（这是相对「源码级仿真」的核心决策）。
- 输出：虚拟时间上的可断言观测（Node 事件 trace JSONL、断言结果、报告、帧/音频导出）。

## 2. 命名（不得改动）

| 概念 | 名字 |
| --- | --- |
| 产品 | zhul-simulation / Youzhu |
| 命令行 | `zs` |
| 工程清单 / 锁 | `zs.toml` / `zs.lock` |
| 元器件包 | `<name>.zspkg`，包内清单 `component-package.yaml` |
| 元器件定义 / 模型 / 符号 / 封装 / 外观 | `component.yaml` / `models/*.yaml` / `symbols/*.yaml` / `footprints/*.yaml` / `views/*.yaml` |
| 电路级用例 | `*.zs.yaml`（元器件自带用例放该包 `tests/`） |
| crate 前缀 | `zs-`（`zs-spec` `zs-core` `zs-model` `zs-net` `zs-time` `zs-comp` `zs-cap` `zs-sim` `zs-wasm` `zs-cli`） |
| 诊断码 | zhul-simulation自有：`E-Yxxxx` / `W-Yxxxx` |

## 3. 十条设计原则（写作时不要与之矛盾）

1. **二进制优先**：输入是产物，不是源码；清单里出现源码字段即报错。
2. **电气先行**：展示只读电气求解结果，**不得**读 GPIO 逻辑电平。
3. **四接口分层**：电气模型 API / 逻辑与协议 API / 运行时事件 API / 设备能力 API，各自版本化，模型只实现自己声明的层。
4. **虚拟时间唯一**：真实时钟只允许用于挂死保护（`E-Y3603`），不参与任何语义。
5. **显式优于猜测**：缺能力、缺参数、缺地址一律报错，不静默降级。
6. **可复现**：同输入 + 同 seed → 同 trace；随机必须给 seed（`E-Y3601`）。
7. **契约可执行**：能写成 schema 或校验脚本的规则不写成散文。
8. **诚实边界**：主动说明算不准的东西；微秒级时序断言必须标 `required_on_device: true`。
9. **无头优先**：任何元器件模型不得依赖 GUI 才能被验证。
10. **接口先于数量**：先把规范与契约稳定下来，再扩元器件库。

## 4. 文档体例（与 `zhul-simulation/docs/` 一致）

```markdown
# 标题

> zhul-simulation（Youzhu）设计文档 · 模块 NN · 版本 v0.1 · 2026-10-13 · 状态：草案（可评审）
>
> 索引：[README.md](README.md) ｜ 相关模块：[02 总体架构](02-总体架构与子系统.md) ｜ …

---

## 1. …
```

写作要求：

- **中文**，术语用 [00-术语与错误码表.md](00-术语与错误码表.md) 里的词，不要另造同义词。
- 大量使用**表格**表达取值域、规则、对照（比长段落好读，也更好评审）。
- **给理由**：不只说「这样设计」，要说「为什么」和「不这样会怎样」。这是 `docs/` 与 `spec/` 的分工。
- **给反例**：每条重要规则尽量配一个「做错了会怎样」。
- 引用其他文档用相对链接；引用zhul用 `../../zhul/docs/xxx.md`
  （本仓库是 `<workspace>/zhul-simulation/`、zhul是 `<workspace>/zhul-simulation/`，跨仓库要上两级）。
- 错误码必须来自 [00](00-术语与错误码表.md)§6 的表；需要新码时**先加到那张表**再引用。
- 涉及数据格式时引用 `spec/schema/*.json`，不要在本文件里重新定义字段。
- 单篇长度约 150–300 行；宁可密，不要凑。
- 结尾通常给「实现顺序」或「验收」小节——每篇都要能被验收，不能只是愿景。

## 5. 已有的可引用锚点

| 内容 | 位置 |
| --- | --- |
| 术语、四接口、钩子名单、设备能力名单、错误码表 | `docs/00-术语与错误码表.md` |
| 定位、二进制输入决策、电气先行、四接口、虚拟时间、分级模型、不做清单 | `docs/01-定位与原则.md` |
| 六子系统、数据流、主循环、工程结构、扩展点、与zhul边界 | `docs/02-总体架构与子系统.md` |
| 镜像装载、指令执行、周期→虚拟时间、异常、MMIO 分发 | `docs/03-执行内核与镜像加载.md` |
| MNA、元件印记、PWL+牛顿、步长、引脚↔节点桥接、地/悬浮网 | `docs/05-电气网络与求解器.md` |
| 机器可校验契约 | `spec/schema/*.json`、`spec/schema/pin-type.json` |
| 参考元器件包（6 个） | `components/resistor` `capacitor` `led` `push-button` `dc-source` `ssd1306` |
| 电路级示例与期望 trace | `tests/circuit/led-blink.zs.yaml`、`led-blink.trace.jsonl`、`circuit.net.yaml` |
| 门禁脚本 | `tools/check-spec.py`（`python3 tools/check-spec.py` 必须全绿） |

## 6. 自检清单（提交前）

- [ ] 标题/版本/索引行齐全，链接指向的文件真实存在。
- [ ] 用到的错误码都在 00 的表里。
- [ ] 没有把「电气→展示」的顺序写反。
- [ ] 没有引入真实时钟、未播种随机、文件/网络访问作为语义的一部分。
- [ ] 新引入的数据结构能在 `spec/schema/` 找到对应，或明确说明「尚未定稿」。
- [ ] `python3 tools/check-spec.py` 仍然通过（改了 schema/示例时）。
