# zs-gui（GPUI 原理图编辑器，实验）

> 独立的 Cargo workspace（不并进 `crates/*`，保证仿真内核零外部依赖）。
> 依赖：**gpui-kit 0.11**（Apache-2.0，配套 GPUI 0.3.14 快照）+ Lucide 图标；见 docs/32、docs/33。

## 代码结构

`engine/`（布线引擎：曼哈顿 A*/空间索引/并查集/线段编辑，纯算法）· `model/`（数据，不依赖 GPUI）· `render/`（Prim 指令 + SVG 预览）· `app/`（状态/命令/事件总线/输入/根视图）·
`ui/`（菜单/工具栏/器件库/画布/属性/时间轴/状态栏/小部件）。详见 [docs/34](../docs/34-编辑器代码结构与事件总线.md)。

## 打包 macOS .app

```bash
./scripts/bundle-macos.sh          # → target/dist/Zhul Schematic.app（含 AppIcon.icns）
open "target/dist/Zhul Schematic.app" --args scenes/led.zsch.json
```

## 构建 / 运行

```bash
cd gui
cargo run --release                      # 默认加载 scenes/led.zsch.json + components/
cargo run --release -- scenes/led.zsch.json   # 指定场景
cargo run --release -- --shot out.png    # headless 真实界面截图（设计评审/CI）
cargo run --release -- --svg out.svg     # 无窗口 SVG 预览
ZS_GUI_MENU=edit ZS_GUI_SELECT=0,1 cargo run --release -- --shot menu.png  # 预设菜单/多选状态截图

## 接线与鼠标交互（P5/P6）

* **连线**：W 工具，点引脚→点引脚（或按住拖到另一个引脚）；点中线段=选中（高亮，状态栏显示）；
* **拖线**：拖动选中的线改走线（记录手动中点，Cmd+Z 可撤销）；
* **多选连线**：Shift+点击线 增/减选，状态栏显示"选中 N 条连线"，`Delete` 一次断开全部（Cmd+Z 一次恢复）；
* **网名标签**：画布上的网名（如 LED_A）单击选中、双击重命名；
* **断开**：选中线后 `Delete`；
* **交叉**：不同网正交交叉画半圆跳线；≥3 端点画 junction 圆点；
* **避让**：自动路由在两个 L 形里选不穿元件的；都穿则走元件下方走廊；
* **重命名**：双击线或右键"重命名连线"；双击画布上的网名标签时编辑框**内联在标签位置**；
  回车确认 / Esc 取消（重名会被拒绝，可 Cmd+Z 撤销）；
* **右键**：元素（旋转/复制/删除）、线段（删除连线）、空白（全选/帮助）；
* **光标**：连线=十字、平移/空格/中键=手形、悬停可点对象=指点；
* **快捷键面板**：`?` 或 F1（分组两列）；完整列表见 `src/model/shortcuts.rs`。

## P1 快捷键

选择 V / 放置 P / 连线 W / 旋转 R / 删除 Del / 适合窗口 F /
撤销 Cmd+Z / 重做 Cmd+Shift+Z / 保存 Cmd+S / 全选 Cmd+A / 方向键微调（Shift ×5）/ Esc 取消

```

国内网络（crates.io 慢）可先把 `CARGO_HOME` 指到本地缓存并配镜像：
`~/.cargo/config.toml` 里加 `[source.crates-io] replace-with = "rsproxy-sparse"`。

## 现在能做什么（M1）

* 读 **组件包**（`components/*/component.yaml` + `symbols/*.yaml`）→ 符号几何/引脚；
* 读 **ZSCH/1 场景**（`scenes/*.zsch.json`）：元件实例（位置/旋转/引脚→网）+ 网表 + 电气量；
* 画布：网格、符号（polyline/rect/circle）、引脚、按网表连线、选中高亮；
* 交互：**拖拽元件**、**滚轮缩放**（以光标为中心）、**空白处拖拽平移**、点选显示属性；
* 保存：`Cmd/Ctrl+S` 或工具栏「保存」→ 写回场景 JSON（位置就是 ZSCH 的证据）；
* 左侧：从组件包点「+」放置实例；右侧：选中元件的属性/电气量（有 `values` 时）。

## 仿真联动（P3）

```bash
../target/debug/zs test ../tests/e2e/t1-mcs51-schematic-led/case.yaml --circuit-trace scenes/led.circuit.jsonl
ZS_GUI_T=3 cargo run --release -- --shot on.png     # 时间轴定位 t=3 µs
```

编辑器自动加载场景同目录的 `<stem>.circuit.jsonl`（或 `ZS_GUI_TRACE`）；
时间轴：播放/暂停、上一步/下一步、分段进度条；LED 亮度、元件 V/mA、MCU 引脚电压/电平、连线透明度随快照更新。

## 网表导出（P2）

```bash
cargo run --release -- --export-znet ../target/demo/web/led.znet.json   # 场景 → znet/1
../target/debug/zs net ../target/demo/web/led.znet.json --json          # 用求解器验证
```

工具栏「导出网表」或 文件菜单 → 导出网表：场景同目录生成 `<stem>.znet.json`；
映射见 `docs/32 §1.7`（实例 params > 组件包默认值）。

## 明确边界（M1 不做）

* 没有连线编辑（引脚↔引脚拖线）——先只读网表；
* 没有 ERC / 撤销 / 多页 / 封装与 PCB；
* 符号为简化矢量画法，不是 EDA 精度；文本用 DOM 叠加（不是 GPU 字形缓存）。
