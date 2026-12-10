#!/usr/bin/env python3
"""把 `zs wave --html` 生成的报告页直出成 PNG / GIF（可选开发工具，不进运行依赖）。

依赖：
  * 一个 Chromium 浏览器（Chrome / Chromium / Edge；macOS 默认 /Applications/Google Chrome.app），
    可用环境变量 `ZS_CHROME` 指定可执行文件路径；
  * Pillow（仅 --gif 需要，用于合成动图）。

用法：
  python3 tools/viz/render_web.py report.html --png report.png
  python3 tools/viz/render_web.py report.html --gif replay.gif --frames 16
"""
import argparse
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path
from typing import Optional

CHROME_CANDIDATES = [
    os.environ.get("ZS_CHROME", ""),
    "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
    "/Applications/Chromium.app/Contents/MacOS/Chromium",
    "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
    shutil.which("google-chrome") or "",
    shutil.which("chromium") or "",
    shutil.which("chromium-browser") or "",
    shutil.which("msedge") or "",
]


def find_chrome() -> str:
    for p in CHROME_CANDIDATES:
        if p and Path(p).is_file():
            return p
    sys.exit("找不到 Chromium 浏览器：设置 ZS_CHROME 指向 Chrome/Chromium/Edge 可执行文件")


def screenshot(chrome: str, html: Path, out: Path, width: int, height: int,
               reveal: Optional[float], profile: Path) -> None:
    url = html.resolve().as_uri()
    if reveal is not None:
        url += f"?reveal={reveal:.4f}"
    cmd = [
        chrome,
        "--headless=new",
        "--disable-gpu",
        "--hide-scrollbars",
        "--no-sandbox",
        f"--user-data-dir={profile}",
        "--virtual-time-budget=6000",
        f"--window-size={width},{height}",
        f"--screenshot={out}",
        url,
    ]
    subprocess.run(cmd, check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)


def main() -> None:
    ap = argparse.ArgumentParser(description="zs wave HTML → PNG/GIF")
    ap.add_argument("html")
    ap.add_argument("--png")
    ap.add_argument("--gif")
    ap.add_argument("--frames", type=int, default=16)
    ap.add_argument("--width", type=int, default=1460)
    ap.add_argument("--height", type=int, default=1120)
    args = ap.parse_args()

    chrome = find_chrome()
    html = Path(args.html)
    if not html.is_file():
        sys.exit(f"读不到 HTML：{html}")
    with tempfile.TemporaryDirectory(prefix="zs-viz-") as tmp:
        tmpdir = Path(tmp)
        profile = tmpdir / "profile"
        profile.mkdir()
        if args.png:
            screenshot(chrome, html, Path(args.png), args.width, args.height, None, profile)
            print(f"已写出 PNG：{args.png}")
        if args.gif:
            try:
                from PIL import Image
            except ImportError:
                sys.exit("--gif 需要 Pillow：python3 -m pip install pillow")
            frames = []
            for i in range(args.frames):
                reveal = (i + 1) / args.frames
                frame = tmpdir / f"f{i:02d}.png"
                screenshot(chrome, html, frame, args.width, args.height, reveal, profile)
                im = Image.open(frame).convert("RGB")
                frames.append(im.quantize(colors=200, method=Image.MEDIANCUT, dither=Image.NONE))
            frames[0].save(args.gif, save_all=True, append_images=frames[1:], duration=150,
                           loop=0, optimize=True, disposal=1)
            print(f"已写出 GIF：{args.gif}（{args.frames} 帧）")


if __name__ == "__main__":
    main()
