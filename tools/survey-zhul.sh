#!/bin/bash
# zhul产物受测矩阵：批量构建 → 逐个丢进zhul-simulation → 汇总"跑通/卡在哪"。
#
# 用途：每次zhul产物或zhul-simulation外设模型有变化，跑一遍就知道"现在能吃下多少"。
# 用法：tools/survey-zhul.sh [示例名…]（不给参数则跑内置清单）
set -u
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
YZ="$ROOT/target/release/yz"
ZL="${ZHUL_DIR:-$ROOT/../zhul}/target/release/zl"
ZL_ROOT="${ZHUL_DIR:-$ROOT/../zhul}"

DEFAULT="blink running-light street-light wokwi-bluepill servo-sweep ws2812-rgb \
record-point interrupt-counter bench-kernel stall-watchdog uart-event uart-line \
dht22-read hc-sr04-read mpu6050-tilt nfc-mfrc522 ssd1306-hello w25q64-jedec \
ds3231-clock gps-uart esp8266-at bme280-weather multi-file two-packages str-demo test-double"

LIST="${*:-$DEFAULT}"
cd "$ZL_ROOT" || exit 2
printf "%-18s %-11s %-9s %-18s %s\n" "示例" "指令数" "虚拟µs" "停止" "事件"
for e in $LIST; do
  f="examples/$e/main.zl"; [ -f "$f" ] || f="examples/$e/src/main.zl"
  [ -f "$f" ] || { printf "%-18s %s\n" "$e" "（无 .zl）"; continue; }
  out=$("$ZL" build --target thumbv7m-none-eabi --release "$f" 2>&1)
  [ $? -eq 0 ] || { printf "%-18s %s\n" "$e" "构建失败"; continue; }
  art=$(echo "$out" | grep -oE 'target/zl-build/[^ ]+/app.elf' | head -1)
  [ -n "$art" ] || { printf "%-18s %s\n" "$e" "无产物"; continue; }
  rm -f /tmp/survey-ev.jsonl
  res=$("$YZ" run "$art" --ticks-us 200000 --budget 8000000 --trace /tmp/survey-ev.jsonl 2>&1)
  instr=$(echo "$res" | grep -oE '[0-9]+ 条指令' | grep -oE '[0-9]+')
  vus=$(echo "$res" | grep -oE '/ [0-9]+ µs' | grep -oE '[0-9]+')
  stop=$(echo "$res" | sed -n 's/.*停止原因    \([a-z_]*\).*/\1/p' | head -1)
  ev=$(grep -oE '"kind":"[a-z_]+"' /tmp/survey-ev.jsonl 2>/dev/null | sed 's/"kind":"//;s/"//' \
       | grep -vE 'image_loaded|mcu_reset|run_stop|summary' | sort | uniq -c \
       | awk '{printf "%s×%s ", $2, $1}' | sed 's/ $//')
  printf "%-18s %-11s %-9s %-18s %s\n" "$e" "${instr:-?}" "${vus:-?}" "${stop:-?}" "${ev:-（无外设事件）}"
done
