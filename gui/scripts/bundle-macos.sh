#!/usr/bin/env bash
# 把 zs-gui 打成 macOS .app 与 .dmg（本地验证/分发用；不含签名证书，默认 ad-hoc 签名）。
set -euo pipefail
cd "$(dirname "$0")/.."
export CARGO_HOME="${CARGO_HOME:-$HOME/.cargo}"

VERSION="${ZS_GUI_VERSION:-0.1.0}"
ARCH="${ZS_MACOS_ARCH:-$(uname -m)}"
cargo build --release --offline
cargo build --manifest-path ../Cargo.toml -p zs-cli --release --offline
BIN=target/release/zs-gui
ZS_CLI=../target/release/zs
APP="target/dist/Zhul Schematic.app"
DMG="target/dist/zhul-schematic-${VERSION}-macos-${ARCH}.dmg"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources" "$APP/Contents/Frameworks"

cp "$BIN" "$APP/Contents/MacOS/zs-gui"
chmod +x "$APP/Contents/MacOS/zs-gui"
if [ -f "$ZS_CLI" ]; then
  cp "$ZS_CLI" "$APP/Contents/MacOS/zs"
  chmod +x "$APP/Contents/MacOS/zs"
fi
# 组件包 + 场景随包分发（.app 运行时不依赖源码目录）
mkdir -p "$APP/Contents/Resources/components" "$APP/Contents/Resources/scenes"
cp -R ../components/. "$APP/Contents/Resources/components/"
cp -R scenes/. "$APP/Contents/Resources/scenes/"

# 静态资源（ECharts 等）
if [ -d ../assets/viz ]; then
  mkdir -p "$APP/Contents/Resources/assets/viz"
  cp -R ../assets/viz/. "$APP/Contents/Resources/assets/viz/"
fi

# 应用图标（assets/AppIcon.icns 由 assets/app-icon-1024.png 生成）
if [ -f assets/AppIcon.icns ]; then
  cp assets/AppIcon.icns "$APP/Contents/Resources/AppIcon.icns"
fi

cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>Zhul Schematic</string>
  <key>CFBundleDisplayName</key><string>Zhul 原理图</string>
  <key>CFBundleIdentifier</key><string>com.zhul.zs-gui</string>
  <key>CFBundleVersion</key><string>${VERSION}</string>
  <key>CFBundleShortVersionString</key><string>${VERSION}</string>
  <key>CFBundleExecutable</key><string>zs-gui</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleIconFile</key><string>AppIcon</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSPrincipalClass</key><string>NSApplication</string>
</dict>
</plist>
PLIST

plutil -lint "$APP/Contents/Info.plist" >/dev/null
# ad-hoc 签名（未公证；本机运行足够）
if command -v codesign >/dev/null 2>&1; then
  codesign --force --deep --sign - "$APP" >/dev/null 2>&1 || true
fi
echo "已生成：$APP"

if [ "${ZS_SKIP_DMG:-0}" != "1" ] && command -v hdiutil >/dev/null 2>&1; then
  rm -f "$DMG"
  hdiutil create -volname "Zhul Schematic" -srcfolder "$APP" -ov -format UDZO "$DMG"
  echo "已生成：$DMG"
else
  echo "已跳过 DMG 生成（ZS_SKIP_DMG=${ZS_SKIP_DMG:-0}）"
fi

echo "启动：open \"$APP\" --args scenes/led.zsch.json"
