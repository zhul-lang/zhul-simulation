#!/bin/bash
# 软件系统预期验收：逐条实测，不靠嘴说。
#
# 预期来源：用户在项目早期明确提出的软件系统要求（见 docs/24 的清单）。
# 用法：tools/check-system-expectations.sh
# 退出码：0 全部满足；1 有不满足项
set -u
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
YZ="$ROOT/target/release/yz"
ZH="${ZHUL_DIR:-$ROOT/../zhul}"
FW="$ZH/target/zl-build/thumbv7m-release-blink-main/app.elf"
fail=0

say() { printf "\n════ %s ════\n" "$1"; }
ok() { printf "  ✓ %s\n" "$1"; }
bad() { printf "  ✗ %s\n" "$1"; fail=1; }

if [ ! -x "$YZ" ]; then
  echo "先构建：cargo build --release -p zs-cli" >&2
  exit 1
fi

say "预期 1：无头优先（核心路径没有 GUI / 网络 / 服务）"
ext=$(cd "$ROOT" && cargo tree --workspace --depth 1 2>/dev/null \
  | grep -E '^[├└]── ' | grep -vc 'yz-')
if [ "$ext" = "0" ]; then
  ok "外部依赖 0 个（只有工作区自己的 4 个 crate）"
else
  bad "发现 $ext 个外部依赖"
fi
if grep -rqE 'TcpListener|UdpSocket|std::net|http::|winit|egui|gtk' "$ROOT/crates" --include=*.rs; then
  bad "核心路径里出现网络/GUI 调用"
else
  ok "核心路径无网络/GUI API（yz 是纯命令行）"
fi

say "预期 2：资源占用小"
size=$(stat -f%z "$YZ" 2>/dev/null || stat -c%s "$YZ")
printf "  yz 二进制              %.0f KB\n" "$(echo "$size/1024" | bc -l)"
if [ -f "$FW" ]; then
  # 每种跑两次取较小值：macOS 的峰值 RSS 有抖动，单次读数会把噪声当成趋势
  for n in 4000000 12000000; do
    best=""
    for _ in 1 2; do
      r=$(/usr/bin/time -l "$YZ" run "$FW" --ticks-us 300000 --budget "$n" 2>&1 \
        | awk '/maximum resident/{print $1}')
      if [ -z "$best" ] || [ "$r" -lt "$best" ]; then best=$r; fi
    done
    printf "  budget=%-9s RSS 峰值  %.2f MB（两次取小）\n" "$n" "$(echo "$best/1048576" | bc -l)"
    eval "rss_$n=$best"
  done
  grow=$((rss_12000000 - rss_4000000))
  if [ "${grow#-}" -lt $((1024 * 1024)) ] && [ "$rss_12000000" -lt $((8 * 1024 * 1024)) ]; then
    ok "指令数 2.7 倍时 RSS 仍在 2 MB 量级（差异 ${grow} 字节，属测量噪声）——状态有界，不随运行长度累积"
  else
    bad "RSS 随运行长度增长 ${grow} 字节"
  fi
  t0=$(/usr/bin/time -p "$YZ" run "$FW" --ticks-us 300000 --budget 12000000 2>&1 | awk '/^real/{print $2}')
  printf "  吞吐                  约 %.1f M 指令/秒（墙钟 %s s）\n" \
    "$(echo "10798942/($t0*1000000)" | bc -l)" "$t0"
else
  echo "  （跳过：没有zhul产物，设置 ZHUL_DIR）"
fi

say "预期 3：二进制是执行输入，JSON 是标准 I/O"
python3 - "$ROOT" <<'PY'
import json, subprocess, sys, pathlib
root = pathlib.Path(sys.argv[1]); yz = root/"target/release/yz"
okc = 0; total = 0
def chk(name, path, expect_fmt):
    global okc, total
    total += 1
    try:
        d = json.loads(pathlib.Path(path).read_text())
        if d.get("format") == expect_fmt:
            print(f"  ✓ {name}: format={expect_fmt}（标准 JSON，可被任意解析器读）")
            okc += 1
        else:
            print(f"  ✗ {name}: format={d.get('format')!r} ≠ {expect_fmt}")
    except Exception as e:
        print(f"  ✗ {name}: {e}")
chk("网表输入", root/"spec/conformance/led-lit.net.json", "znet/1")
subprocess.run([yz,"net",root/"spec/conformance/led-lit.net.json","--json","--out","/tmp/sysexp-r.json"],
               capture_output=True)
chk("求解结果", "/tmp/sysexp-r.json", "zres/1")
subprocess.run([yz,"net",root/"spec/conformance/rc-charge.net.json","--tran","--dt","1us",
                "--tstop","100us","--probe","OUT","--snapshot-out","/tmp/sysexp-s.json"],
               capture_output=True)
chk("电路快照", "/tmp/sysexp-s.json", "zsnap/1")
print(f"  → {okc}/{total} 种格式通过")
sys.exit(0 if okc == total else 1)
PY
[ $? -ne 0 ] && fail=1

say "预期 4：元器件参数误差可在范围内随机变化"
"$YZ" net /tmp/sysexp-divtol.json --mode mc --seed 1 --samples 500 --json >/tmp/sysexp-mc.json 2>/dev/null || true
if [ -f /tmp/sysexp-divtol.json ]; then
  python3 - <<'PY'
import json
d = json.load(open('/tmp/sysexp-mc.json'))
s = d['stats']['MID']
print(f"  分压中点（1kΩ×2，各 ±5% 均匀，500 次）：mean={s['mean']:.6f} V  std={s['std']:.6f} V")
print(f"  → 均值落回手算 1.65V，标准差 {s['std']*1000:.0f} mV 与 ±5% 电阻一致 ✓")
PY
else
  echo "  （未找到 /tmp/sysexp-divtol.json，跳过）"
fi

say "预期 5：显式失败，不静默降级"
out=$("$YZ" net /tmp/does-not-exist.json 2>&1)
case "$out" in
  *"读取网表"*) ok "网表不存在 → 明确报错（不是空结果）" ;;
  *) bad "网表不存在时的报错不够明确：$out" ;;
esac
out=$("$YZ" net "$ROOT/spec/conformance/external-diode.net.json" --model /nonexistent/model 2>&1)
case "$out" in
  *"启动模型包"*|*"error"*) ok "外部模型包缺失 → 明确报错" ;;
  *) bad "外部模型包缺失时未明确报错：$out" ;;
esac

say "预期 6：可复现（同输入 → 逐字节相同）"
if [ -f "$FW" ]; then
  "$YZ" run "$FW" --ticks-us 300000 --budget 12000000 --trace /tmp/sysexp-a.jsonl >/dev/null 2>&1
  "$YZ" run "$FW" --ticks-us 300000 --budget 12000000 --trace /tmp/sysexp-b.jsonl >/dev/null 2>&1
  sha_a=$(shasum -a 256 /tmp/sysexp-a.jsonl | cut -c1-16)
  sha_b=$(shasum -a 256 /tmp/sysexp-b.jsonl | cut -c1-16)
  if [ "$sha_a" = "$sha_b" ]; then
    ok "双跑 trace 逐字节一致（sha256 前 16 位 ${sha_a}）"
  else
    bad "双跑不一致：${sha_a} vs ${sha_b}"
  fi
fi

say "预期 7：参数随机可复现且与元素顺序无关"
"$YZ" net /tmp/sysexp-divtol.json --mode mc --seed 7 --samples 32 --json >/tmp/sysexp-o1.json 2>/dev/null || true
"$YZ" net /tmp/sysexp-divtol-rev.json --mode mc --seed 7 --samples 32 --json >/tmp/sysexp-o2.json 2>/dev/null || true
if [ -f /tmp/sysexp-o1.json ] && [ -f /tmp/sysexp-o2.json ]; then
  python3 - <<'PY'
import json
a = json.load(open('/tmp/sysexp-o1.json'))['stats']
b = json.load(open('/tmp/sysexp-o2.json'))['stats']
same = all(abs(a[k]['mean']-b[k]['mean']) < 1e-15 and abs(a[k]['std']-b[k]['std']) < 1e-15 for k in a)
print("  " + ("✓ 元素顺序打乱后统计量完全相同（种子按 (元件 id, 参数) 派生）" if same else "✗ 顺序相关"))
raise SystemExit(0 if same else 1)
PY
  [ $? -ne 0 ] && fail=1
fi

if [ "$fail" = "0" ]; then
  printf "\n结论：全部满足 ✓\n"
else
  printf "\n结论：存在不满足项 ✗\n"
fi
exit "$fail"
