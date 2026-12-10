#!/usr/bin/env python3
"""zhul-simulation文档门禁：检查 docs/ 与 spec/README 的链接、错误码与基本体例。

为什么需要它：设计文档树最容易腐化的地方不是内容，而是**引用**——指向不存在的文件、
用了没登记的错误码、把 `yz` 写成旧名。这类问题人眼审不出来，脚本一秒就能查。

检查项：
  1 相对链接：所有 markdown 相对链接的**目标文件必须存在**（含 #锚点外的路径部分）；
  2 错误码：文档里出现的 E-Y/W-Y 码必须在 00-术语与错误码表.md 里登记过；
  3 旧名：不得再出现 mcutest / mcpkg（历史 PRD 名）；
  4 体例：每篇正文文档必须有「zhul-simulation（Youzhu）设计文档 · 模块」版本行与索引行；
  5 目录引用：文档里以 `youzhu/` 开头的路径不得再出现（本仓库自身就是 youzhu/）。

用法：
  python3 tools/check-docs.py
  python3 tools/check-docs.py -v
"""

from __future__ import annotations

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DOCS = ROOT / "docs"
VERBOSE = "-v" in sys.argv or "--verbose" in sys.argv

errors: list[str] = []
checked = 0


def rel(p: Path) -> str:
    try:
        return str(p.relative_to(ROOT))
    except ValueError:
        return str(p)


def ok(msg: str) -> None:
    if VERBOSE:
        print(f"  ok  {msg}")


LINK_RE = re.compile(r"\[[^\]]*\]\(([^)\s]+)\)")
CODE_RE = re.compile(r"\b([EW])-(Y\d{4})\b")

# 允许出现的「非本仓库」链接前缀
EXTERNAL_PREFIXES = ("http://", "https://", "mailto:")


def main() -> int:
    global checked
    doc_files = sorted(DOCS.glob("*.md"))
    if not doc_files:
        print("docs/ 下没有 markdown 文件")
        return 1

    # ① 收集已登记的错误码
    code_table = DOCS / "00-术语与错误码表.md"
    registered: set[str] = set()
    if code_table.exists():
        text = code_table.read_text(encoding="utf-8")
        registered = {f"{m[0]}-{m[1]}" for m in CODE_RE.findall(text)}
    if not registered:
        errors.append(f"{rel(code_table)}: 没有解析到任何 E-Y/W-Y 错误码")

    for path in doc_files:
        checked += 1
        text = path.read_text(encoding="utf-8")
        lines = text.splitlines()

        # ② 相对链接必须存在
        for m in LINK_RE.finditer(text):
            target = m.group(1)
            if target.startswith(EXTERNAL_PREFIXES) or target.startswith("#"):
                continue
            target_path = target.split("#")[0]
            if not target_path:
                continue
            resolved = (path.parent / target_path).resolve()
            if not resolved.exists():
                errors.append(f"{rel(path)}: 链接目标不存在 → {target}")
        ok(f"{rel(path)} 链接检查")

        # ③ 错误码必须登记
        for kind, num in CODE_RE.findall(text):
            code = f"{kind}-{num}"
            if code not in registered:
                errors.append(f"{rel(path)}: 引用了未登记的错误码 {code}")

        # ④ 旧名检查（术语表里作为「不再使用」的说明行除外）
        for i, line in enumerate(lines, 1):
            if "mcutest" in line or "mcpkg" in line:
                if "不再使用" in line or "历史 PRD" in line:
                    continue
                errors.append(f"{rel(path)}:{i}: 出现旧名 mcutest/mcpkg → {line.strip()[:60]}")

        # ⑤ 体例：正文文档（不含 _brief 与 README）必须有版本行与索引行
        if path.name not in ("_brief.md", "README.md") and path.name[:2].isdigit():
            if "zhul-simulation（Youzhu）设计文档 · 模块" not in text:
                errors.append(f"{rel(path)}: 缺少「zhul-simulation（Youzhu）设计文档 · 模块」版本行")
            if "索引：" not in text:
                errors.append(f"{rel(path)}: 缺少「索引：」行")
            if not re.search(r"^# ", text, re.M):
                errors.append(f"{rel(path)}: 缺少一级标题")

        # ⑥ 不应把带 youzhu/ 前缀的路径当成文件引用（本仓库自身就是 youzhu/）。
        #    只在行内代码里出现才算引用；散文里说「本仓库目录 youzhu/」是合法的。
        #    _brief.md 描述自己的位置，是唯一允许的例外。
        if path.name != "_brief.md":
            for i, line in enumerate(lines, 1):
                for code in re.findall(r"`([^`]+)`", line):
                    if code.startswith(("youzhu/docs/", "youzhu/spec/", "youzhu/components/")):
                        errors.append(f"{rel(path)}:{i}: 行内代码引用了带 youzhu/ 前缀的路径 → {code}")

    print(f"zhul-simulation文档门禁：检查了 {checked} 篇文档，登记错误码 {len(registered)} 个")
    if errors:
        print(f"失败 {len(errors)} 项：")
        for e in errors:
            print(f"  ✗ {e}")
        return 1
    print("全部通过")
    return 0


if __name__ == "__main__":
    sys.exit(main())
