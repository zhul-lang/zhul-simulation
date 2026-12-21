#!/usr/bin/env bash
set -euo pipefail

# Build & bundle Zhul-EDA (zs-gui + zs + zl + components + examples) into a standalone macOS .app (and optional .dmg).
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
DIST="$ROOT/dist"
APP="$DIST/Zhul-EDA.app"
CONTENTS="$APP/Contents"
MACOS="$CONTENTS/MacOS"
RES="$CONTENTS/Resources"

echo "[1/4] Building zs-gui (release)..."
cargo build --manifest-path "$ROOT/gui/Cargo.toml" --release --offline

echo "[2/4] Assembling $APP ..."
rm -rf "$APP"
mkdir -p "$MACOS" "$RES"

cp "$ROOT/gui/target/release/zs-gui" "$MACOS/zs-gui-bin"
cat > "$MACOS/zs-gui" <<'SH'
#!/usr/bin/env bash
DIR="$(cd "$(dirname "$0")" && pwd)"
RES="$DIR/../Resources"
exec "$DIR/zs-gui-bin" "${1:-$RES/examples/prompt-badge/badge.zsch.json}" "$RES"
SH
chmod +x "$MACOS/zs-gui" "$MACOS/zs-gui-bin"

# Include headless CLI binaries if built
for bin in zs zl; do
  if [ -f "$ROOT/target/release/$bin" ]; then
    cp "$ROOT/target/release/$bin" "$MACOS/$bin"
  fi
done

cp -R "$ROOT/components" "$RES/components"
cp -R "$ROOT/examples" "$RES/examples"

echo "[3/4] Writing Info.plist..."
cat > "$CONTENTS/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>Zhul-EDA</string>
  <key>CFBundleDisplayName</key><string>Zhul-EDA</string>
  <key>CFBundleIdentifier</key><string>org.zhul-lang.zhul-eda</string>
  <key>CFBundleVersion</key><string>1.0.0</string>
  <key>CFBundleShortVersionString</key><string>1.0.0</string>
  <key>CFBundleExecutable</key><string>zs-gui</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>LSMinimumSystemVersion</key><string>12.0</string>
</dict>
</plist>
PLIST

if command -v hdiutil >/dev/null 2>&1; then
  echo "[4/4] Creating $DIST/Zhul-EDA-macOS.dmg ..."
  rm -f "$DIST/Zhul-EDA-macOS.dmg"
  hdiutil create -volname "Zhul-EDA" -srcfolder "$APP" -ov -format UDZO "$DIST/Zhul-EDA-macOS.dmg"
  echo "Done: $APP and $DIST/Zhul-EDA-macOS.dmg"
else
  echo "Done: $APP (hdiutil not found, skipped .dmg)"
fi
