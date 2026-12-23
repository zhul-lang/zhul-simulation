## 变更摘要 / Summary

简要说明本次 PR 的目标、核心修改与解决的 Issue（如 `Closes #123`）。

## 变更类型 / Type of Change

- [ ] Bug 修复 (`fix`)
- [ ] 新功能 (`feat`)
- [ ] 器件库 / 封装 / 3D 模型 (`component`)
- [ ] 文档与社区维护 (`docs`)
- [ ] 重构或性能优化 (`refactor` / `perf`)

## 提交前自检 / Checklist

- [ ] `crates/*` 保持零外部依赖且无 `unsafe` 代码
- [ ] `cargo test --workspace --release` 全部通过
- [ ] `cargo test --manifest-path gui/Cargo.toml --release` 全部通过（含 8 语种 `i18n` 审计）
- [ ] `cargo build --manifest-path gui/Cargo.toml --release` 零编译器警告
- [ ] 如涉及 UI/PCB/3D 改动，已在下方附上截图或说明验证方式
