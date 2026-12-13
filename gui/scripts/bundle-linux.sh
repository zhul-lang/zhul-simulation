#!/usr/bin/env bash
# Package zs-gui for Linux (AppDir / .AppImage + .deb).
set -euo pipefail
cd "$(dirname "$0")/.."
export CARGO_HOME="${CARGO_HOME:-$HOME/.cargo}"

VERSION="${ZS_GUI_VERSION:-0.6.0}"
ARCH="${ZS_LINUX_ARCH:-$(uname -m)}"
DEB_ARCH="${ZS_DEB_ARCH:-$(case "$ARCH" in x86_64) echo amd64 ;; aarch64|arm64) echo arm64 ;; *) echo "$ARCH" ;; esac)}"

cargo build --release --offline
BIN="target/release/zs-gui"
DIST="target/dist"
APPDIR="${DIST}/ZhulSchematic.AppDir"
APPIMAGE="${DIST}/zhul-schematic-${VERSION}-linux-${ARCH}.AppImage"
TARBALL="${DIST}/zhul-schematic-${VERSION}-linux-${ARCH}.tar.gz"
DEB_ROOT="${DIST}/deb-pkg"
DEB_OUT="${DIST}/zhul-schematic_${VERSION}_${DEB_ARCH}.deb"

rm -rf "$APPDIR" "$DEB_ROOT"
mkdir -p \
  "$APPDIR/usr/bin" \
  "$APPDIR/usr/share/zhul-schematic/components" \
  "$APPDIR/usr/share/zhul-schematic/scenes" \
  "$APPDIR/usr/share/applications" \
  "$APPDIR/usr/share/icons/hicolor/1024x1024/apps"

cp "$BIN" "$APPDIR/usr/bin/zs-gui"
chmod +x "$APPDIR/usr/bin/zs-gui"
cp -R ../components/. "$APPDIR/usr/share/zhul-schematic/components/"
cp -R scenes/. "$APPDIR/usr/share/zhul-schematic/scenes/"

if [ -d ../assets/viz ]; then
  mkdir -p "$APPDIR/usr/share/zhul-schematic/assets/viz"
  cp -R ../assets/viz/. "$APPDIR/usr/share/zhul-schematic/assets/viz/"
fi

if [ -f assets/app-icon-1024.png ]; then
  cp assets/app-icon-1024.png "$APPDIR/zhul-schematic.png"
  cp assets/app-icon-1024.png "$APPDIR/usr/share/icons/hicolor/1024x1024/apps/zhul-schematic.png"
fi

cat > "$APPDIR/zs-gui.desktop" <<'DESKTOP'
[Desktop Entry]
Type=Application
Name=Zhul Schematic
Comment=Electronic Schematic Editor and MCU/Circuit Simulator
Exec=zs-gui
Icon=zhul-schematic
Categories=Science;Electronics;Engineering;
Terminal=false
DESKTOP
cp "$APPDIR/zs-gui.desktop" "$APPDIR/usr/share/applications/zs-gui.desktop"

cat > "$APPDIR/AppRun" <<'APPRUN'
#!/usr/bin/env sh
set -eu
HERE="$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)"
export ZS_REPO_ROOT="${HERE}/usr/share/zhul-schematic"
exec "${HERE}/usr/bin/zs-gui" "$@"
APPRUN
chmod +x "$APPDIR/AppRun"

if command -v appimagetool >/dev/null 2>&1; then
  rm -f "$APPIMAGE"
  ARCH="$ARCH" appimagetool "$APPDIR" "$APPIMAGE"
  echo "已生成：$APPIMAGE"
else
  rm -f "$TARBALL"
  tar -C "$DIST" -czf "$TARBALL" "ZhulSchematic.AppDir"
  echo "未检测到 appimagetool，已生成便携归档：$TARBALL"
fi

# ── .deb 包构建 ───────────────────────────────────────────────────────
mkdir -p \
  "$DEB_ROOT/DEBIAN" \
  "$DEB_ROOT/usr/bin" \
  "$DEB_ROOT/usr/lib/zhul-schematic" \
  "$DEB_ROOT/usr/share/zhul-schematic/components" \
  "$DEB_ROOT/usr/share/zhul-schematic/scenes" \
  "$DEB_ROOT/usr/share/applications" \
  "$DEB_ROOT/usr/share/icons/hicolor/1024x1024/apps"

cp "$BIN" "$DEB_ROOT/usr/lib/zhul-schematic/zs-gui"
chmod +x "$DEB_ROOT/usr/lib/zhul-schematic/zs-gui"

cat > "$DEB_ROOT/usr/bin/zs-gui" <<'WRAPPER'
#!/usr/bin/env sh
set -eu
export ZS_REPO_ROOT="${ZS_REPO_ROOT:-/usr/share/zhul-schematic}"
exec /usr/lib/zhul-schematic/zs-gui "$@"
WRAPPER
chmod +x "$DEB_ROOT/usr/bin/zs-gui"

cp -R ../components/. "$DEB_ROOT/usr/share/zhul-schematic/components/"
cp -R scenes/. "$DEB_ROOT/usr/share/zhul-schematic/scenes/"
if [ -d ../assets/viz ]; then
  mkdir -p "$DEB_ROOT/usr/share/zhul-schematic/assets/viz"
  cp -R ../assets/viz/. "$DEB_ROOT/usr/share/zhul-schematic/assets/viz/"
fi
cp "$APPDIR/zs-gui.desktop" "$DEB_ROOT/usr/share/applications/zs-gui.desktop"
if [ -f assets/app-icon-1024.png ]; then
  cp assets/app-icon-1024.png "$DEB_ROOT/usr/share/icons/hicolor/1024x1024/apps/zhul-schematic.png"
fi

cat > "$DEB_ROOT/DEBIAN/control" <<CONTROL
Package: zhul-schematic
Version: ${VERSION}
Section: electronics
Priority: optional
Architecture: ${DEB_ARCH}
Maintainer: zhul-simulation <noreply@zhul.dev>
Description: Zhul Schematic Editor and Mixed-Signal MCU Simulator
 Native GPUI schematic editor and mixed-signal simulator for STM32, AVR,
 8051, ESP32, and RISC-V microcontrollers.
CONTROL

if command -v dpkg-deb >/dev/null 2>&1; then
  rm -f "$DEB_OUT"
  dpkg-deb --build "$DEB_ROOT" "$DEB_OUT"
  echo "已生成：$DEB_OUT"
else
  echo "未检测到 dpkg-deb，已就绪 Debian 打包目录：$DEB_ROOT"
fi
