#!/usr/bin/env python3
"""
从立创 EDA (EasyEDA) 公开接口批量拉取真实 3D 矢量 OBJ 模型（含材质颜色 Kd），
自动归一化到局部毫米坐标系（XY 居中、底面 Z=0）并做轻量矢量保形简化，
写入 components/<component>/3d/model.obj（MCU 写入 components/mcu-3d/<mcu>.obj）。

用法:
  python3 scripts/fetch_easyeda_3d.py
  python3 scripts/fetch_easyeda_3d.py --lcsc C2913202 --out components/mcu-3d/esp32s3.obj
"""

import argparse
import concurrent.futures
import json
import math
import os
import subprocess
import sys
from pathlib import Path

# 经过验证的立创编号（均带立创 EDA 真实 3D 矢量模型）
COMPONENT_LCSC_MAP = {
    # MCU（存放在 components/mcu-3d/<name>.obj）
    "mcu-3d/esp32s3": "C2913202",       # ESP32-S3-WROOM-1-N16R8
    "mcu-3d/esp32": "C82899",           # ESP32-WROOM-32
    "mcu-3d/ch32v203": "C3029601",      # CH32V203C8T6 LQFP-48
    "mcu-3d/stm32f103": "C8734",        # STM32F103C8T6 LQFP-48
    "mcu-3d/stm32f407": "C12345",       # STM32F407 LQFP-100
    "mcu-3d/rp2040": "C2040",           # RP2040 QFN-56
    "mcu-3d/atmega328p": "C14877",      # ATmega328P TQFP-32
    # 基础无源器件
    "resistor": "C25804",               # 0603 贴片电阻
    "capacitor": "C14663",              # 0603 贴片电容
    "capacitor-elec": "C134793",        # 贴片铝电解电容
    "inductor": "C167220",              # 功率贴片电感
    "crystal": "C13738",                # 3225 贴片晶振
    "potentiometer": "C118956",         # 蓝白可调电位器
    # 分立半导体 & 保护
    "diode": "C85097",                  # SMA / SOD-123 二极管
    "schottky": "C22452",               # SS34 SMA 肖特基二极管
    "zener": "C8062",                   # 稳压二极管
    "tvs": "C113367",                   # SMBJ5.0A TVS
    "bjt-npn": "C2149",                 # S8050 SOT-23 NPN
    "bjt-pnp": "C2146",                 # S8550 SOT-23 PNP
    "mosfet-n": "C8545",                # AO3400 SOT-23 NMOS
    "mosfet-p": "C15127",               # AO3401 SOT-23 PMOS
    "fuse": "C182450",                  # 1812 贴片保险丝
    "ptc-fuse": "C70058",               # 1206 自恢复保险丝
    # 电源管理
    "ams1117": "C6186",                 # AMS1117-3.3 SOT-223
    "me6211": "C82942",                 # ME6211C33M5G SOT-23-5
    "tps563201": "C155013",             # TPS563201 SOT-23-6 Buck
    "dc-source": "C319146",             # DC-005 电源插座
    # 显示、LED 与指示
    "led": "C2286",                     # 0603 红色 LED
    "ws2812b": "C114586",               # WS2812B-5050 RGB LED
    "ht16k33a": "C510346",              # HT16K33A SOP-28
    # 传感器与接口
    "lsm6ds3tr-c": "C189623",           # LSM6DS3TR-C LGA-14
    "pc817": "C6640",                   # PC817 光耦 SOP-4
    "pcf8574": "C86832",                # PCF8574 SOIC-16
    "max98357a": "C910544",             # MAX98357A QFN-16
    "inmp441": "C527549",               # MEMS 麦克风
    "ov2640": "C2687402",               # FPC 24P 摄像头座/模组
    # 交互、接插件与执行器
    "push-button": "C318884",           # 贴片轻触按键
    "usb-c": "C2765186",                # USB-C 16P 母座
    "relay-5v": "C35449",               # SRD-05VDC 5V 继电器
    "buzzer": "C96444",                 # 贴片蜂鸣器
    "speaker": "C2763638",              # 扬声器/端子
    "pin-header-4": "C492401",          # 1x4 2.54mm 排针
    "uart-sim": "C124375",              # 1x4 UART 排针座
}


def curl_get(url: str, timeout: int = 12) -> bytes:
    return subprocess.check_output(
        ["curl", "-sS", "-L", "--max-time", str(timeout), url],
        stderr=subprocess.DEVNULL,
    )


def fetch_easyeda_obj_text(lcsc: str):
    api_url = f"https://easyeda.com/api/products/{lcsc}/components?version=6.4.19.5"
    data = json.loads(curl_get(api_url, timeout=10))
    pkg = data.get("result", {}).get("packageDetail", {}).get("dataStr", {}).get("shape", [])
    uuid = None
    for s in pkg:
        if "SVGNODE" in s:
            parts = s.split("~")
            if len(parts) > 1:
                try:
                    j = json.loads(parts[1])
                    u = j.get("attrs", {}).get("uuid")
                    if u:
                        uuid = u
                        break
                except Exception:
                    pass
    if not uuid:
        return None, None
    obj_text = curl_get(f"https://modules.easyeda.com/3dmodel/{uuid}", timeout=15).decode("utf-8", errors="ignore")
    if "v " not in obj_text or "f " not in obj_text:
        return None, uuid
    return obj_text, uuid


def parse_and_optimize_obj(obj_text: str, lcsc: str, uuid: str, max_tris: int = 650) -> str:
    """解析 EasyEDA OBJ（含 inline newmtl/Kd），归一化到局部 mm 坐标（XY 居中、Z_min=0），并按预算做保形顶点聚类简化。"""
    verts = []
    materials = {}  # name -> (r, g, b)
    tris = []       # (i0, i1, i2, mat_name)

    cur_mtl_def = None
    cur_mtl_use = "default"
    materials["default"] = (0.35, 0.38, 0.44)

    for raw in obj_text.splitlines():
        line = raw.strip()
        if not line or line.startswith("#"):
            continue
        if line.startswith("newmtl "):
            cur_mtl_def = line.split(None, 1)[1].strip()
            materials.setdefault(cur_mtl_def, (0.5, 0.5, 0.5))
        elif line.startswith("endmtl"):
            cur_mtl_def = None
        elif cur_mtl_def is not None and line.startswith("Kd "):
            ps = line.split()
            if len(ps) >= 4:
                try:
                    materials[cur_mtl_def] = (float(ps[1]), float(ps[2]), float(ps[3]))
                except ValueError:
                    pass
        elif line.startswith("usemtl "):
            cur_mtl_use = line.split(None, 1)[1].strip()
            materials.setdefault(cur_mtl_use, (0.5, 0.5, 0.5))
        elif line.startswith("v "):
            ps = line.split()
            if len(ps) >= 4:
                try:
                    verts.append((float(ps[1]), float(ps[2]), float(ps[3])))
                except ValueError:
                    pass
        elif line.startswith("f "):
            ps = line.split()[1:]
            idxs = []
            for tok in ps:
                v_str = tok.split("/")[0]
                if not v_str:
                    continue
                vi = int(v_str)
                if vi < 0:
                    vi = len(verts) + vi
                else:
                    vi -= 1
                if 0 <= vi < len(verts):
                    idxs.append(vi)
            for k in range(1, len(idxs) - 1):
                tris.append((idxs[0], idxs[k], idxs[k + 1], cur_mtl_use))

    if not verts or not tris:
        return ""

    # 归一化：XY 居中，底面 Z 贴齐 0.0
    xs = [v[0] for v in verts]
    ys = [v[1] for v in verts]
    zs = [v[2] for v in verts]
    cx = (min(xs) + max(xs)) * 0.5
    cy = (min(ys) + max(ys)) * 0.5
    zmin = min(zs)
    sx = max(xs) - min(xs)
    sy = max(ys) - min(ys)
    sz = max(zs) - min(zs)
    # EasyEDA 极少数老模型单位是 0.1 inch (2.54mm)，绝大多数已是 mm；保留原始 mm
    verts = [(x - cx, y - cy, z - zmin) for (x, y, z) in verts]

    # 如果三角面超出渲染预算，使用自适应体素聚类保形简化（保留所有材质与外形轮廓）
    diag = math.sqrt(sx * sx + sy * sy + sz * sz)
    if len(tris) > max_tris and diag > 1e-4:
        q = diag / 36.0
        for _ in range(8):
            grid_map = {}
            new_verts = []
            v_remap = [0] * len(verts)
            for i, (x, y, z) in enumerate(verts):
                key = (round(x / q), round(y / q), round(z / q))
                ni = grid_map.get(key)
                if ni is None:
                    ni = len(new_verts)
                    grid_map[key] = ni
                    new_verts.append((key[0] * q, key[1] * q, key[2] * q))
                v_remap[i] = ni
            seen = set()
            new_tris = []
            for a, b, c, m in tris:
                na, nb, nc = v_remap[a], v_remap[b], v_remap[c]
                if na == nb or nb == nc or nc == na:
                    continue
                tkey = (min(na, nb, nc), max(na, nb, nc), na + nb + nc, m)
                if tkey in seen:
                    continue
                seen.add(tkey)
                new_tris.append((na, nb, nc, m))
            if len(new_tris) <= max_tris or len(new_tris) < 60:
                verts, tris = new_verts, new_tris
                break
            q *= 1.32
        else:
            verts, tris = new_verts, new_tris

    # 仅保留用到的顶点与材质
    used_v = {}
    compact_v = []
    compact_t = []
    used_m = set()
    for a, b, c, m in tris:
        used_m.add(m)
        out_idx = []
        for idx in (a, b, c):
            ni = used_v.get(idx)
            if ni is None:
                ni = len(compact_v) + 1
                used_v[idx] = ni
                compact_v.append(verts[idx])
            out_idx.append(ni)
        compact_t.append((out_idx[0], out_idx[1], out_idx[2], m))

    lines = [
        f"# EasyEDA/LCSC Real 3D Vector Model ({lcsc} / uuid={uuid})",
        f"# Size: {sx:.2f} x {sy:.2f} x {sz:.2f} mm | Verts: {len(compact_v)} | Tris: {len(compact_t)}",
    ]
    for m in sorted(used_m):
        r, g, b = materials.get(m, (0.4, 0.45, 0.5))
        lines.append(f"newmtl {m}")
        lines.append(f"Kd {r:.4f} {g:.4f} {b:.4f}")
        lines.append("endmtl")
    for x, y, z in compact_v:
        lines.append(f"v {x:.3f} {y:.3f} {z:.3f}")
    last_m = None
    for a, b, c, m in compact_t:
        if m != last_m:
            lines.append(f"usemtl {m}")
            last_m = m
        lines.append(f"f {a} {b} {c}")
    return "\n".join(lines) + "\n"


def process_one(repo: Path, target: str, lcsc: str):
    try:
        obj_text, uuid = fetch_easyeda_obj_text(lcsc)
        if not obj_text:
            return target, lcsc, False, f"no 3D model (uuid={uuid})"
        optimized = parse_and_optimize_obj(obj_text, lcsc, uuid)
        if not optimized:
            return target, lcsc, False, "empty mesh"
        if target.startswith("mcu-3d/"):
            out_path = repo / "components" / f"{target}.obj"
        else:
            comp_dir = repo / "components" / target
            if not comp_dir.is_dir():
                return target, lcsc, False, f"component dir missing: {target}"
            out_path = comp_dir / "3d" / "model.obj"
        out_path.parent.mkdir(parents=True, exist_ok=True)
        out_path.write_text(optimized, encoding="utf-8")
        tris = sum(1 for l in optimized.splitlines() if l.startswith("f "))
        return target, lcsc, True, f"{tris} tris ({len(optimized)//1024} KB)"
    except Exception as e:
        return target, lcsc, False, str(e)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--lcsc", help="单个立创编号（如 C2913202）")
    ap.add_argument("--out", help="单个输出路径（与 --lcsc 配合使用）")
    args = ap.parse_args()

    repo = Path(__file__).resolve().parent.parent
    if args.lcsc and args.out:
        obj_text, uuid = fetch_easyeda_obj_text(args.lcsc)
        if not obj_text:
            print(f"ERROR: {args.lcsc} has no 3D model on EasyEDA", file=sys.stderr)
            sys.exit(1)
        out = Path(args.out)
        out.parent.mkdir(parents=True, exist_ok=True)
        opt = parse_and_optimize_obj(obj_text, args.lcsc, uuid)
        out.write_text(opt, encoding="utf-8")
        print(f"OK: {args.lcsc} -> {out} ({len(opt)//1024} KB)")
        return

    ok = 0
    with concurrent.futures.ThreadPoolExecutor(max_workers=8) as ex:
        futs = [ex.submit(process_one, repo, t, l) for t, l in COMPONENT_LCSC_MAP.items()]
        for fut in concurrent.futures.as_completed(futs):
            t, l, success, msg = fut.result()
            tag = "OK  " if success else "SKIP"
            print(f"[{tag}] {t:22s} ({l:9s}) -> {msg}")
            if success:
                ok += 1
    print(f"\nCompleted: {ok}/{len(COMPONENT_LCSC_MAP)} real EasyEDA 3D vector models fetched.")


if __name__ == "__main__":
    main()
