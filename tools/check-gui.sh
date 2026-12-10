#!/usr/bin/env bash
# zhul-simulation 全量门禁（主仓 + GPUI 编辑器）。CI/本地都能跑。
set -euo pipefail
cd "$(dirname "$0")/.."

echo "[1/7] 主仓 cargo test --workspace"
cargo test --workspace

echo "[2/7] 主仓 clippy -D warnings"
cargo clippy --workspace --all-targets -- -D warnings

echo "[3/7] 文档/规范门禁"
python3 tools/check-docs.py
python3 tools/check-spec.py

echo "[4/7] E2E 用例（zs test 29 条）"
./target/debug/zs test

echo "[5/7] 编辑器构建 + clippy -D warnings + 测试（独立 workspace）"
( cd gui && cargo build --release && cargo clippy --release --all-targets -- -D warnings && cargo test --release )

echo "[6/7] 编辑器冒烟：真实界面截图 + 截图基线对比 + 性能基准"
( cd gui \
  && ZS_GUI_CONFIG=/tmp/zs-gui-ci-noconfig.json ./target/release/zs-gui --shot /tmp/zs-gui-ci.png \
  && if [ "${ZS_GUI_UPDATE_BASELINE:-}" = "1" ] || [ ! -f baselines/led-dark.png ]; then \
       mkdir -p baselines && cp /tmp/zs-gui-ci.png baselines/led-dark.png && echo "截图基线已写入 gui/baselines/led-dark.png"; \
     else ./target/release/zs-gui --compare-png baselines/led-dark.png /tmp/zs-gui-ci.png 0.005; fi \
  && ./target/release/zs-gui --perf 1000 )

echo "[7/7] macOS .app 打包校验（其他平台跳过）"
if [ "$(uname -s)" = "Darwin" ]; then
  ./gui/scripts/bundle-macos.sh >/dev/null
  plutil -lint "gui/target/dist/Zhul Schematic.app/Contents/Info.plist" >/dev/null
  test -x "gui/target/dist/Zhul Schematic.app/Contents/MacOS/zs-gui"
  test -f "gui/target/dist/Zhul Schematic.app/Contents/Resources/AppIcon.icns"
  echo "  .app 生成/Info.plist/可执行文件 OK：gui/target/dist/Zhul Schematic.app"
else
  echo "  非 macOS，跳过"
fi

echo "全部通过：主仓门禁 + 编辑器构建/测试/截图/性能/.app 打包"
