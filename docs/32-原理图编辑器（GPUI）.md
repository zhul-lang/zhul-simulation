# 32 原理图编辑器（GPUI 原生壳）

> zhul-simulation（Youzhu）设计文档 · 模块 32 · 版本 v1.4 · 2026-11-17 · 状态：**P0–P8（内联网名编辑/渲染性能 10×/应用图标）完成**
>
> 索引：[README.md](README.md) ｜ 相关：[《10-封装符号与外观》](10-封装符号与外观.md) ｜ [《22-轻量原理图标准》](22-轻量原理图标准（草案）.md) ｜ [《31-原理图模式仿真》](31-原理图模式仿真.md) ｜ [《29-可视化方案》](29-可视化方案.md)

## 1 选型（用户拍板：all-in GPUI）

| 层 | 选型 | 说明 |
| --- | --- | --- |
| GUI 框架 | **gpui-kit 0.11**（Apache-2.0；配套 GPUI 0.3.14 快照 `gpui-pre`，Zed 的 GPU UI 框架） | 原生 Rust、GPU 渲染、单二进制；Lucide 图标 + 75+ 组件（按 docs/33 决策引入） |
| 画布 | GPUI `canvas(...)` + 自绘 `Prim` 列表 | 布局/绘制与框架解耦（`build_prims` 可被 `--svg` 预览复用） |
| 文本 | M1 用绝对定位 `div` 叠加 | 后续可换 GPUI 文本系统做 GPU 字形缓存 |
| 数据 | **组件包**（`components/*`）+ **ZSCH/1** 场景 JSON | 符号/引脚来自我们的包，不是 KiCad 库 |
| 仓库位置 | `gui/`（**独立 Cargo workspace**） | 第三方依赖不污染 `crates/*`（仿真内核仍零外部依赖） |

依赖政策：`zhul-simulation/Cargo.toml` 里 `exclude = ["gui"]`；`gui/` 自带 `Cargo.lock`。

## 1.5 P0 壳层（2026-11-17 晚完成）

Zed 式深色高密度布局（token 见 `gui/src/theme.rs`）：

* **菜单栏**：应用标 + 菜单（文件/编辑/视图/帮助）+ 右侧保存状态 / 引擎徽章 / 场景路径；
* **工具栏**：选择 V / 放置 P / 连线 W（M2 开放）/ 旋转 R / 删除 Del / 保存 Cmd+S；右侧缩放 − 100% + / 适合；
* **器件库**：搜索框 + 组件包列表（Lucide 图标 + id）+ `+` 放置 + 底部提示；
* **画布**：**标尺（上/左）+ 主次网格 + 原点**、符号/引脚/按网表连线（两种 L 形择优，穿元件时走底部走廊）、LED 光晕、选中虚线框、图例（叠加层）；
* **属性面板**：选中元件 id/型号/位置/旋转/镜像、引脚→网表、电气量（V/mA/亮度）；未选中显示场景摘要；
* **状态栏**：光标坐标 / 缩放 / 网格 / 选中 / 保存状态；
* **真实界面截图**：GPUI `HeadlessAppContext` + Metal 离屏渲染 → `--shot out.png`（设计评审/CI 视觉基线）。

样例：`target/demo/web/gui-p0.png`。

## 1.6 P1 交互（2026-11-17 深夜完成）

* **选择**：点选 / Shift 点选多选 / 框选（空白处拖出橡皮筋）/ Cmd+A 全选 / Esc 取消；
* **拖拽**：多选整体拖动、网格吸附、拖动时显示**原位置 ghost 虚线框**；
* **撤销/重做**：命令栈（Move/Add/Delete/Rotate，上限 200 步），Cmd+Z / Cmd+Shift+Z，工具栏与属性面板都有按钮；
* **快捷键**：Cmd+S 保存、Delete 删除、R 旋转、F 适合窗口、V/W 工具切换、方向键微调（Shift ×5）；
* **工具栏图标**：选择/放置/连线/撤销/重做/旋转/删除/保存/缩放（Lucide 图标）；
* **菜单**：文件（保存/适合窗口/重新加载占位）、编辑（撤销/重做/全选/删除/旋转）、视图（放大/缩小/100%）、帮助；
  下拉菜单带快捷键提示；
* **搜索**：器件库搜索框接 `gpui-kit` 的 `InputState/Input`（实时过滤名称与 id）；
* **属性面板**：X/Y/旋转步进器（−/+ 按钮，改完置脏）、撤销/重做、引脚→网表、电气量；
* **辅助线**：标尺刻度（随缩放选步长）、图例（电源/地/信号/LED）、MCU 引脚名（P3.4）；
* **设计评审预设**：`ZS_GUI_MENU=file|edit|view|help`、`ZS_GUI_SELECT=0,1` 环境变量，
  配合 `--shot` 可截"菜单打开/多选"等状态（`target/demo/web/gui-p1*.png`）。
* GUI 单测：`cargo test`（旋转/包围盒/符号加载 3 个用例）。

## 1.7 P2 连线编辑 + znet 导出 + ERC（2026-11-17）

* **连线工具（W）**：点引脚 → 点另一个引脚即连线（跨元件）；光标附近 12px 内自动吸附引脚，
  连线过程有虚线预览；`Esc` 取消；同一元件内两引脚暂不支持（M3 再做）。
* **并网语义**：两端点已有网则复用；全新连接建 `N1/N2/...`；跨网连接会**合并**并把空网清掉；
  整张网表替换入撤销栈（`UndoCmd::Nets`），可撤销/重做。
* **导出 `znet/1`**：工具栏「导出网表」/ 文件菜单 → 场景同目录 `<stem>.znet.json`；
  映射：resistor→`resistance_ohm`、capacitor→`capacitance_f`、vsource→`voltage_v`、led→`forward_voltage_v`；
  值优先级：实例 `params` > 组件包 `parameters.*.default`；MCU 引脚按 `pin_drives`（默认 `highz`）导出。
  CLI/CI 直出：`zs-gui --export-znet out.json`。
* **ERC（基础）**：悬空引脚、单端网（接地网除外）、引用不存在的元件、不能导出网表的组件包；
  属性面板（未选中时）列出问题、状态栏显示 `ERC N 项`（错误红/告警黄/通过绿）。
* **端到端验证**：GUI 场景 → 导出 → `zs net --json` 解得 LED `brightness=0.2988`、`I=3.5616 mA`、
  `P3.4=0.089 V low`，与 `t1-mcs51-schematic-led` 用例一致（见 `gui/src/model.rs` 的 3 个新测试）。
* 样例：`target/demo/web/gui-p2.png`、`target/demo/web/led.znet.json`。

## 1.13 P8 内联网名编辑 + 渲染性能 + 应用图标（2026-11-17）

* **内联网名编辑**：双击画布上的网名标签 → 编辑框**锚定在标签位置**（`rename_anchor`），不再弹居中面板；
  回车/确认应用、Esc 取消；双击线仍用居中面板（线本身没有稳定的标签锚点）；
* **渲染性能（10×+）**：定位到三个热点并修掉 ——
  ① `Library::symbol_ref` 借用符号（原来每帧对每个元件 clone Symbol）；
  ② junction / 网名标签循环改用预构建的 `pin_positions` 查表（原来每个引用 O(n) 扫 elements）；
  ③ 连线路由走 `ObstacleIndex`（x 分桶）+ 零分配命中判断；
  结果：1000 元件 **2.0 ms**（原 26 ms）、5000 元件 **12.7 ms**（原 505 ms）；
* **应用图标**：`assets/app-icon-1024.png` → `assets/AppIcon.icns`（iconutil），打包脚本嵌入
  `Contents/Resources/AppIcon.icns` + `CFBundleIconFile`，门禁第 7 步校验图标存在；
* **测试**：`cargo test --release` **27/27**（内联锚点断言加入网名标签测试）。
* 截图：`gui-inline-rename.png`（标签处内联编辑框）、`app-icon.png`。

## 1.12 P7 多选连线 + 网名标签交互 + .app 打包（2026-11-17）

* **多选连线**：`selected_nets: Vec<String>`；Shift+点击线 增/减选；状态栏"选中 N 条连线"；多条同时高亮；
  `Delete` **一次断开全部选中网**（单个 `UndoCmd::Nets`，一次 Cmd+Z 全部恢复，有 UI 测试）；
* **网名标签可点**：画布叠加层的网名标签（如 LED_A）支持单击选中、双击进入重命名（与点线操作一致）；
* **macOS .app 打包**：`gui/scripts/bundle-macos.sh` 产出 `target/dist/Zhul Schematic.app`
  （Info.plist 元数据 + ad-hoc 签名 + arm64 可执行文件），已实测 `plutil -lint` OK、codesign adhoc；
  已并入 `tools/check-gui.sh` 第 7 步（仅 macOS）；
* **测试**：`cargo test --release` **27/27**（+2：Shift 多选两条线 + 批量删除/批量撤销、网名标签单击选中+双击重命名）；
* 截图：`gui-multinet.png`（两条线同时高亮，状态栏"选中 2 条连线"）。

## 1.11 P6 路由避让 + 网名重命名 + 焦点守卫（2026-11-17）

* **连线路由避让元件**：`model/routing.rs::route_pair` 在"先竖后横/先横后竖"两个 L 里选不穿元件包围盒的那个；
  两个都穿时走元件下方走廊（底边 +30）；**排除两端引脚所属元件**（引脚在自身边界上，不能算障碍）；
  引脚坐标表与障碍表一次构建（`route_pair` 零分配），性能回到 **1000 元件 9.3 ms / 5000 元件 155 ms**（此前 505 ms）；
* **交叉跳线分桶**：`crossing_hops` 按 x 分桶（桶宽 50）只查候选竖直段，与暴力结果一致（有对照测试）；
* **网名重命名**：双击线（或右键"重命名连线"）打开重命名面板 → 输入新名，**回车确认 / Esc 取消**；
  空名/重名被拒绝（状态栏提示）；改名同时迁移 `net_routes`，`UndoCmd::RenameNet` 可撤销；输入缓冲自管（不依赖输入法焦点）；
* **快捷键焦点守卫**：焦点不在画布（搜索/重命名输入）时不吃单键快捷键，只放行 Cmd+S/Cmd+Z；
* **测试**：`cargo test --release` **25/25**（+4：路由避让、分桶等价、双击重命名+撤销、重命名模式快捷键不穿透）。
* 截图：`gui-rename.png`（重命名面板）、`gui-routing.png`（连线绕开 MCU 的走廊路由）。

## 1.10 P5 接线与鼠标交互细节（2026-11-17）

* **连线选中**：元素没命中时按 7px 容差命中线段 → 选中网（高亮加粗、状态栏显示"选中连线 X"）；
  `Delete` 断开整张网（入撤销栈）；
* **拖线改走线**：拖动选中的线 → 记录手动中点 `net_routes`（3 段正交），可撤销（`UndoCmd::Route`）；
* **交叉跳线（crossing hop）**：不同网的正交线段在内部相交时，在水平段画半圆跳线（先以背景色打断再画弧），
  端点相接不画（那是连接，不是交叉）；≥3 端点或含多点路由的网画 junction 实心点；
* **吸附与光标**：连线工具十字光标、悬停引脚画吸附环、悬停网预高亮、平移工具/空格/中键为手形（OpenHand/ClosedHand）、
  悬停可点对象为 PointingHand；
* **右键菜单**：元素 → 旋转/复制/删除；线段 → 删除连线；空白 → 全选/快捷键帮助；点击外部或 Esc 关闭；
* **快捷键**：`?`/F1 帮助面板（两列分组，见 `model/shortcuts.rs` 单一真源）、`=`/`-`/`0` 缩放、`Cmd+E` 导出、`Cmd+D` 复制、
  空格临时平移、中键平移、方向键微调；
* **组件结构**：新增 `model/routing.rs`（正交路由/线段命中/交叉跳线，纯函数 + 单测）、`model/shortcuts.rs`、
  `ui/overlays.rs`（右键菜单/帮助面板）；
* 测试：`cargo test --release` **21/21**（+9：路由 4、快捷键 1、UI 事件：线选中/删除、拖线撤销、右键+帮助、Cmd+D）。
* 截图：`gui-wiring-crossing.png`（交叉跳线）、`gui-wiring-selected.png`（选中线高亮）、
  `gui-shortcuts.png`（快捷键面板）、`gui-context-menu.png`（右键菜单）。

## 1.9 P4 工程化 + 组件化重构（2026-11-17）

* **组件化拆层**：`model/`（数据，不依赖 GPUI）· `render/`（Prim 指令/SVG）· `app/`（状态/命令/事件/输入/根视图）·
  `ui/`（菜单/工具栏/器件库/画布/属性/时间轴/状态栏/小部件），详见 [docs/34](34-编辑器代码结构与事件总线.md)；
* **事件总线**：`EditorEvent`（SceneEdited/SelectionChanged/ToolChanged/Saved/Exported/TraceSample/Status），
  `Editor` 实现 `EventEmitter` 并订阅自己写日志（状态栏显示"最后事件"）；
* **EditorContext**：焦点/搜索输入/菜单/事件日志集中共享，UI 组件不再各自塞字段；
* **GUI 事件测试（4 个）**：headless 窗口里驱动真实指针/键盘 —— 拖拽+网格吸附+Cmd+Z 撤销、
  连线工具并网+撤销、Shift 多选+R 旋转、Esc 取消选择；
* **性能基准**：`--perf N`：1000 元件 → 6082 prims / **约 8 ms**；5000 元件 → 30082 prims / 约 191 ms；
* **全量门禁脚本**：`tools/check-gui.sh`（主仓 test/clippy/docs/spec/zs test + 编辑器 build/test/截图/性能）；
* **平移**：平移工具 + 中键拖拽（CAD/EDA 习惯）；
* **junction**：三点以上的网在端点画实心节点；
* 保留：文本由 GPUI 文本元素叠加（GPUI 文本本身 GPU 渲染）；net label 重命名编辑列为后续小项。

## 1.8 P3 仿真联动（时间轴 + 电气量随时刻）（2026-11-17）

* **数据源**：`zs test <case> --circuit-trace <file>` 的 JSONL 快照（新增 `nodes` 节点电压字段）；
  编辑器按 `ZS_GUI_TRACE` 或场景同目录 `<stem>.circuit.jsonl` 自动加载；
* **时间轴**（画布下方）：播放/暂停、上一步/下一步、按样本分段的进度条（点击跳转）、
  `t = N µs`、`样本 i/n · 事件驱动`、窗口上限；
* **联动渲染**：LED 亮度光晕、元件 V/mA/% 标签、MCU 引脚电压+电平（high/low/unknown）、
  连线按节点电压调透明度（V33 亮、LED_K 拉低变暗）——全部来自当前快照；
* **属性面板**"电气量（求解快照）"随样本更新（示例：t=1 µs → LED 1.65 V/0 mA/0%、
  P3.4 1.650 V **unknown**；t=3 µs → 2.04 V/3.56 mA/30%、P3.4 0.089 V **low**）；
* **截图预设**：`ZS_GUI_T=1|3` 与 `--shot` 组合得到"拉低前/后"两张证据图：
  `target/demo/web/gui-p3-off.png` / `gui-p3-on.png`；快照样例 `led.circuit.jsonl`。

## 2 现在能做什么（M1 + P0 + P1 + P2 + P3）

```bash
cd gui
cargo run --release                        # 打开窗口（加载 scenes/led.zsch.json + ../components）
cargo run --release -- --shot out.png      # headless 真实 GPUI 截图（Metal 离屏，设计评审用）
cargo run --release -- --svg out.svg       # 无窗口 SVG 预览（同一套 Prim 管线）
ZS_GUI_MENU=edit ZS_GUI_SELECT=0,1 cargo run --release -- --shot out.png  # 设计评审预设
cargo run --release -- --export-znet ../../target/demo/web/led.znet.json  # 场景 → znet/1
ZS_GUI_T=3 cargo run --release -- --shot on.png   # 时间轴定位到 t=3 µs 再截图
```

* **读组件包**：`component.yaml`（id/name/pins）+ `symbols/*.yaml`（图元 polyline/rect/circle/text + 引脚 at/rotation/length）；
* **读 ZSCH/1 场景**：元件实例（位置/旋转/镜像/引脚→网）+ 网表 + 电气量；
* **画**：深色网格、符号、引脚、按网表连线（正交 L 形，电源红/地灰/信号青）、LED 亮度光晕、选中虚线框；
* **交互**：拖拽元件（网格吸附）、滚轮以光标为中心缩放、空白处拖拽平移、点选、`Cmd+S`/按钮保存场景 JSON；
* **左侧面板**：列出组件包，`+` 放置实例（M1 不带连线）；
* 文本标签：元件 id、电气量（V/mA/亮度）、网名（标在连线中点）。

预览（`--svg` 渲染后截图）：`target/demo/web/gui-preview.png`。

## 3 架构

```
gui/src/model.rs   场景/组件包加载（serde_yaml + serde_json，纯数据）
gui/src/view.rs    GPUI 视图 + 交互 + Prim 编译 + SVG 预览（同一管线）
gui/src/main.rs    窗口/命令行（--svg 无窗口模式）
gui/scenes/*.json  ZSCH/1 场景（可手写、可 diff、可进版本库）
```

`build_prims(lib, scene, cam, zoom, selected) -> Vec<Prim>` 是**框架无关**的绘制指令：
GPUI 用 `paint_quad/paint_path` 执行；`--svg` 直接序列化成 SVG；以后换后端（egui/Tauri）只换执行器。

## 3.1 全量门禁

```bash
tools/check-gui.sh        # 主仓门禁 + 编辑器 build/test/截图/性能，一条命令
```

结构/事件总线/性能数据见 [docs/34](34-编辑器代码结构与事件总线.md)。

## 4 环境要求（实测）

* **gpui-kit 0.11 自带 GPUI 0.3.14**（`gpui-pre` 快照）；`test-support` 用于 headless 截图；
* macOS 截图走 Metal 离屏渲染，无需窗口服务器（`--shot` 可在 CI/无头环境跑）。

* **macOS：需要 Metal Toolchain**（Xcode 16.3+ 起是可下载组件）：

  ```bash
  xcodebuild -downloadComponent MetalToolchain
  xcrun metal --version        # 验证
  ```

  缺它会报 `cannot execute tool 'metal' due to missing Metal Toolchain`（GPUI 的 blade/Metal 后端要编译 shader）。
* crates.io 慢时可用镜像（`$CARGO_HOME/config.toml`）：

  ```toml
  [source.crates-io]
  replace-with = "rsproxy-sparse"
  [source.rsproxy-sparse]
  registry = "sparse+https://rsproxy.cn/index/"
  ```

## 5 如实边界（M1 不做）

* **没有连线编辑**：网表来自场景 JSON（只读）；拖线连 pin、增删网、junction 都在 M2；
* 没有撤销/重做、多页/层次图、ERC、封装与 PCB 视图；
* 符号是简化画法（`components/*/symbols/*.yaml`），非 EDA 精度；文本未做 GPU 字形缓存；
* 电气量来自场景 `values`（未来接 `zs test --circuit-trace` 的求解快照，做成时间轴）；
* 退出/文件对话框未接（路径固定，M2 用 `rfd`）。

## 6 里程碑

| 阶段 | 内容 |
| --- | --- |
| **M1（已完成）** | 窗口 + 组件包符号渲染 + ZSCH 场景 + 拖拽/缩放/平移 + 保存 + 无窗口 SVG 预览 |
| M2 | 连线编辑（pin↔pin、junction、net label）、撤销/重做、文件对话框、场景校验 |
| M3 | 仿真联动：`zs test --circuit-trace` → 时间轴拖动，图上电压/电流/LED 亮度随时刻变化 |
| M4 | 画板视图（footprints + 板框 + 网络高亮）；可选 KiCad 导入/导出适配器 |
