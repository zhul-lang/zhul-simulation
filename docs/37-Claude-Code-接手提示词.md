# 37 Claude Code 接手提示词（原理图画布工程）

> zhul-simulation（Youzhu）设计文档 · 模块 37 · v1.0 · 2026-11-26 · 状态：交接文档

> 索引：[README.md](README.md) ｜ 相关：[《36-原理图画布能力评估》](36-原理图画布能力评估.md) ｜ [《35-布线引擎》](35-布线引擎.md) ｜ [《34-编辑器代码结构与事件总线》](34-编辑器代码结构与事件总线.md)
>
> 用途：把下面整段提示词交给 Claude Code（或同类编码 Agent），由它接手继续做 GPUI 原理图编辑器。
> 当前状态（2026-11-26）：`gui` 独立 workspace，`cargo test --release` **93/93**、0 warning、
> `tools/check-gui.sh` 退出码 0；主仓 323 测试/clippy 0/check-docs 37/check-spec ✓/`zs test` 29/29。

---

## 提示词正文（复制以下全部内容）

```
你接手一个已有工程：zhul-simulation 的 GPUI 原理图编辑器（Rust 原生 GUI）。目标是把
"原理图操作画布"做到专业可用、手感正确、组件化清晰。请严格按下面的环境、约束、验收方式工作。

# 0. 仓库与环境

- 仓库根：/Users/zhouqiyu/Documents/InteElectron/zhul-simulation
- 编辑器 workspace：zhul-simulation/gui （独立 Cargo workspace；主仓 Cargo.toml 里 exclude = ["gui"]）
- 技术栈：Rust + gpui-kit 0.11（固定 GPUI 0.3.14 快照，gpui-pre）；macOS / Metal。
- 构建必须带镜像（crates.io 很慢）：
    export CARGO_HOME=/tmp/zs-cargo-home
- 构建/测试目录：cd zhul-simulation/gui
    cargo build --release
    cargo test --release       # 当前 93 个测试必须保持全绿
    cargo run --release -- --shot /tmp/a.png            # 真实 GPUI 离屏截图
    cargo run --release -- --perf 1000                  # 渲染性能基准
- 全量门禁（必须退出码 0）：
    cd zhul-simulation && tools/check-gui.sh
  它依次跑：主仓 cargo test --workspace / clippy -D warnings / check-docs / check-spec /
  zs test（29/29）/ gui build+test / 真实截图 / --perf / macOS .app 打包校验。
- 打包运行：
    cd gui && ./scripts/bundle-macos.sh
    open "target/dist/Zhul Schematic.app" --args scenes/led.zsch.json
- 主仓门禁基线：323 个测试、clippy 0、文档 37 篇、spec 100 文件/7 包/29 E2E、zs test 29/29。
  任何改动都不允许把这些弄红。

# 1. 动手前先读（按顺序，不要跳）

1) docs/36-原理图画布能力评估.md —— 权威需求：12 个能力域、✅/🟡/❌ 现状、P0–P3 路线图、验收清单。
2) docs/34-编辑器代码结构与事件总线.md —— 四层结构（engine/model/render/app/ui）、事件总线、EditorContext。
3) docs/35-布线引擎.md —— Schematic Routing Engine 的设计与不变量。
4) docs/32、docs/33、docs/31 —— 历史演进、已完成项、仿真数据产物约定。
5) gui/src 全部模块 + gui/README.md + gui/src/ui_tests.rs（90+ 个真实事件测试就是你的脚手架）。
6) 先跑一遍 tools/check-gui.sh 和 `--shot`，确认基线后再改任何代码。

# 2. 用户最在意的痛点（必须根治，不许再打零散补丁）

A. 拖拽手感（最高优先）
   - "一按下就飞"：历史上已加过 5px 死区、相对位移、线优先、端点手柄，但仍有边缘 case。
     要求：统一拖拽状态机（Move/Rubber/Pan/Segment/Corner/Endpoint/Wire 七种 intent），
     过程只改"预览态"，鼠标释放才提交；所有编辑走统一 UndoCmd，一步一撤销。
   - 点一下必须只选中、几何零变化；拖动 ≥阈值才产生预览与提交；Esc 取消恢复快照。

B. 线的编辑能力
   - 拖段（垂直方向平移）、拖拐点（两轴自由 + 自动正交化）、插入/删除拐点、
     端点拖离引脚=脱线、拖到另一引脚=改接、Alt+点击引脚=断开。
   - 走线存储：Scene.net_routes: 网名 → 折线点；Scene.wire_45: 保留斜段的网。
   - 已知坑（已修但需守护）：model/routing.rs::all_segments 必须按存储折线渲染，
     不能只取第一个中点；正交化统一走 engine::geom::orthogonalize，不许再分叉实现。

C. 布线"不够智能"
   - engine/router.rs 已有曼哈顿 A*（网格 + 转弯惩罚 + 障碍膨胀 + 节点上限）。
   - 下一步：交互时的实时避让预览、推挤布线（push/shove：移线时推开邻居）、
     多端网（>2 引脚）的主干-分支/Steiner 近似、交叉跳线从渲染期搬进引擎。
   - 参考算法：Grid Snap / Manhattan Routing / A* / Connection Graph / Segment Editing /
     Spatial Index（已有 engine/index.rs RectIndex）/ Union-Find（已有 engine/dsu.rs）。

D. 组件化/模块化（硬要求）
   - 一个文件一件事；engine/model/render/app/ui 分层，不许把逻辑堆回某个大文件。
   - 所有编辑统一命令系统（UndoCmd/Command），UI 只负责"取命中 → 分类 intent → 执行命令"。
   - 新功能必须落对应层；单文件超过 ~600 行就拆模块。

E. 个性化/主题/多语言/无障碍（已打基础，需补全）
   - 已有：3 套运行时主题（深色/浅色/高对比）、字号缩放、中英双语字典、设置面板（Cmd+,）、
     role/aria 语义（Role::Button / Role::Canvas）、高对比色、全快捷键。
   - 待补：i18n 状态栏/提示文案全覆盖；无障碍迁移到 gpui-kit 组件层 Button（原生可聚焦/Tab 导航）；
     探针↔画布联动、波形↔ECharts 报表互通。

F. 视觉（历史反馈"看不清、太丑"）
   - 风格已定：Zed 式深色高密度（docs/33 §2 A）。颜色/字号/间距一律取 theme.rs 设计令牌，
     禁止组件里散落魔法数字。每次视觉改动必须给真实 --shot 截图对比。

# 3. 分阶段目标与验收（按 docs/36）

P0（手感正确，最高优先）
  - 点选不飞 / 拖段 / 拖拐点 / 端点脱线改接 / 命中优先级 / 5px 死区 / Esc 取消 / 一步一撤销
  - 验收：headless UI 测试覆盖上述每个行为；点选后 segs 完全不变；拖动 2px 不动、40px 才动并可撤销。

P1（专业编辑）
  - 连续布线、45° 模式（已有）、网络标签 local/global（已有）、总线（已有）、框选方向语义（已有）、
    对齐/分布（已有）、镜像（已有）、实时 ERC（悬空/单端/驱动冲突已有）、查找（已有）。
  - 待补：推挤布线、多端网拓扑、连线实时避让预览、网络高亮联动、查找增强（引脚/标签跳转）。

P2（工程化）
  - 层级图纸（已有）、SVG 导出（已有）、波形 HTML 导出（已有）、自动保存/恢复（已有）、
    图纸属性编辑（网格/尺寸可改可撤销，已有）。
  - 待补：PDF/打印导出（可自己做最小 PDF 写出器：线条/矩形/文字/xref，不引重依赖）、
    真正脏区重绘（当前是"底图 Prim 缓存 + 叠加层每帧重建"，可继续做区域裁剪）。

P3（差异化与收尾）
  - 仿真探针 + 波形面板（已有，canvas 折线）、波形导出 ECharts HTML（已有）。
  - 待补：无障碍组件迁移、i18n 全量、ECharts 报表与画布联动、设置面板扩展。

# 4. 工程约束（违反视为事故）

- 主仓 crates/* 必须保持零外部依赖；GUI 依赖只能加在 gui/Cargo.toml。
- 不许删测试、不许放宽断言、不许把失败测试标记 ignored 来"变绿"。
- 不许自研图形库、不许换 GUI 框架；路由/几何算法写进 engine/，与渲染解耦。
- 不许为单个 bug 堆特例；先写 failing 测试复现，再改代码，再跑全量门禁。
- 不绑定 KiCad；KiCad/Horizon/OpenPCB 只作为算法参考（可选导入导出）。
- 不改主仓其它模块行为，除非是明确的跨模块修复（需在报告里说明）。

# 5. 已知 GPUI 坑（照做，别踩）

- 鼠标事件 position 是窗口逻辑坐标（Pixels）：f32::from(ev.position.x) 取数值。
- canvas paint 回调里的坐标要加 bounds.origin，否则会画到窗口左上角（踩过）。
- canvas 不能画文字；文字必须用 overlay div（GPUI 文本本身是 GPU 图集渲染）。
- 滚轮事件用 ScrollEvent（ScrollWheelEvent 已 deprecated）；CursorStyle 用
  OpenHand / ClosedHand / PointingHand / Crosshair / Resize* 等变体。
- 要给 div 加 role/aria_label 必须先 .id(ElementId::Name(SharedString::from(...)))，
  然后用 StatefulInteractiveElement 的 .role()/.aria_label()。
- 输入法/焦点：搜索框/重命名输入聚焦时，全局单键快捷键必须让路（已有 focus 守卫）；
  输入框不要和 canvas 抢 key 事件。
- 画布区域在窗口内的绝对原点是 (CANVAS_X+? , CANVAS_Y+?)：w2s/s2w 已封装在 state.rs，
  不要自己手算；overlay 坐标要扣掉画布原点（现有代码 rel() 已处理）。

# 6. 测试与验证方式（必须照此做）

- UI 测试模板：gui/src/ui_tests.rs，使用 #[gpui_kit::test] + TestAppContext + VisualTestContext，
  在 headless 窗口驱动真实鼠标/键盘事件（simulate_mouse_down/move/up/click、simulate_keystrokes）。
  已有 93 个测试可参考（拖拽、连线、脱线、撤销、查找、探针、层级、导出等）。
- 引擎测试：gui/src/engine/tests.rs（A*、几何、并查集、空间索引、拖拽不变量）。
- 视觉验证：--shot 输出 2640×1720 真实 GPUI 截图（Metal 离屏），改动前后对比；
  ZS_GUI_MENU=file|edit|view|help、ZS_GUI_THEME=light|hc、ZS_GUI_LANG=en 可组合截图。
- 性能：--perf 1000/5000；ZS_GUI_PERF_CACHE=1 打印 Prim 缓存命中；渲染/几何改动必须报数字。
- 每个里程碑报告格式：改了什么/测试结果/截图路径/门禁退出码/遗留问题。

# 7. 常用环境变量（截图/演示）

ZS_GUI_MENU=file|edit|view|help    打开指定菜单
ZS_GUI_SELECT=0,1                 预选元件（逗号分隔下标）
ZS_GUI_NETS=V33,LED_K             预选网络
ZS_GUI_T=1|3                      时间轴样本
ZS_GUI_TRACE=<path>               指定 circuit-trace JSONL
ZS_GUI_EXPORT=<path>              启动即导出 znet
ZS_GUI_AUTOROUTE=1                启动即 A* 自动布线
ZS_GUI_GRID=0                     隐藏网格
ZS_GUI_PROBES=V33,LED_K           预置仿真探针
ZS_GUI_WAVES=0|1                  波形面板开关
ZS_GUI_STYLE=45                   45° 布线模式
ZS_GUI_HELP=1 / ZS_GUI_SETTINGS=1 打开快捷键/设置面板
ZS_GUI_THEME=dark|light|hc、ZS_GUI_LANG=zh|en、ZS_GUI_FONT=1.15
ZS_GUI_REPO_ROOT / ZS_REPO_ROOT、ZS_GUI_CONFIG 路径覆盖（测试用）

# 8. 明确不要做的事

- 不要"读一遍就开始大改"；先跑基线、先写 failing test。
- 不要新增重型依赖（GUI/图形/PDF 等尽量自己写小实现）。
- 不要破坏 .app 打包与资源路径解析（gui/src/paths.rs 处理仓库运行与 .app/Contents/Resources 两种模式）。
- 不要把状态塞进 UI 组件里；共享服务放 app/context.rs，事件走 app/events.rs 总线。
- 不要在没跑 tools/check-gui.sh 的情况下声称"完成"。

# 9. 第一个任务（从这里开始）

1) 跑基线：tools/check-gui.sh、cargo test --release、--shot，记录结果。
2) 复现并写 failing UI test："在已选中的线上按下鼠标并移动 60px，线应跟手移动且可 Cmd+Z 撤销"、
   "拖端点离开引脚再释放 → 该引脚从网中移除（脱线）；拖到另一引脚 → 改接"。
   若测试通过但实际手感仍不对，改用真实事件序列（down → 多次 move → up）并检查坐标/死区/吸附。
3) 按 docs/36 P0 清单逐条收口；然后 P1 的推挤/多端网；再 P2/P3。
4) 每完成一个能力域：更新 docs/36 进度、写 zhul/PROGRESS.md（批次号顺延）、
   给截图、跑全量门禁，再进入下一项。
```

---

## 交接备注（给人类看）

- 如果 Claude Code 需要"该做到什么程度"的参照，以 `docs/36` 的 12 域清单与 P0–P3 为准；
- 当前代码里已实现的能力不要重做，先读 `docs/36` §6 的"实施进度"与 `zhul/PROGRESS.md` §240–255；
- 最脆弱的地方是 `app/input.rs` 的拖拽分支与 `model/routing.rs` 的 all_segments 折线渲染，
  任何改动都要有 UI 测试守护。
