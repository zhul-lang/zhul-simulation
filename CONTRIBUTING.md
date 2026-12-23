# 贡献指南 / Contributing to zhul-simulation (Zhul-EDA)

感谢你对 **zhul-simulation (Zhul-EDA)** 开源社区的支持！无论是提交 Bug、补充器件包与 3D 封装、改进 PCB 布线/仿真内核，还是完善多语言翻译与文档，都非常欢迎。

---

## 1. 社区维护与反馈渠道

- **Bug 报告**：使用 [Bug Report 模板](.github/ISSUE_TEMPLATE/bug_report.yml)，附上复现步骤、操作系统、截图或最小 `.zsch.json` / `.zpcb.json` 示例。
- **新功能建议**：使用 [Feature Request 模板](.github/ISSUE_TEMPLATE/feature_request.yml)，说明你的硬件设计场景与预期体验。
- **新器件 / 封装 / 3D 模型需求**：使用 [Component Request 模板](.github/ISSUE_TEMPLATE/component_request.yml)，提供器件型号、LCSC 料号与数据手册链接。
- **安全漏洞**：请勿公开提 Issue，请参阅 [SECURITY.md](SECURITY.md)。

---

## 2. 开发原则与架构约束

1. **核心层零外部依赖（`crates/*`）**：
   - `crates/zs-core`、`zs-riscv`、`zs-xtensa`、`zs-avr`、`zs-mcs51`、`zs-net`、`zs-pcb`、`zs-spec`、`zs-cli` 仅使用 Rust 标准库（`std`），严禁引入第三方 crate。
   - `crates/*` 禁止 `unsafe` 代码（`unsafe_code = "deny"`）。
2. **8 种语言 100% 国际化覆盖（`gui/src/i18n.rs`）**：
   - 凡在 `gui/src/` 中新增面向用户的中文 UI 文案，必须同步补充 8 语种词条（简体中文 / 繁體中文 / EN / JA / KO / DE / FR / ES），并通过 `i18n_audit_tests`。
3. **不内置代码编辑器**：
   - 保持纯硬件设计与二进制固件仿真定位，直接加载 `.hex` / `.bin` / `.elf`。

---

## 3. 提交 PR 前的本地校验

```bash
# 1. 运行底层零依赖 workspace 全部测试
cargo test --workspace --release

# 2. 运行 GUI 全部单元测试（含 8 语种 i18n 审计）
cargo test --manifest-path gui/Cargo.toml --release

# 3. 确认 Release 构建零警告
cargo build --workspace --release
cargo build --manifest-path gui/Cargo.toml --release
```

## 4. 贡献器件包与 3D 模型（`components/<name>/`）

每个标准器件包目录包含：
- `component.yaml`：器件元信息、引脚定义、原理图图形、LCSC 编号、PCB 封装变体与 3D 模型路径。
- `behavior.yaml`（可选）：L1 实时仿真行为表达式（或提供 L2 WASM 模块）。
- `models/*.obj`（可选）：归一化到 mm 单位、底面 `Z = 0` 的 3D 矢量模型。

提交 PR 时请参考 [PULL_REQUEST_TEMPLATE.md](.github/PULL_REQUEST_TEMPLATE.md) 勾选自检项。
