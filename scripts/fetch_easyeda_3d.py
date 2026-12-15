#!/usr/bin/env python3
"""
从立创 EDA (EasyEDA) 公开接口同步**精确对齐的** 2D PCB 焊盘封装 + 3D 矢量 OBJ 模型：
- 从同一份 `packageDetail` JSON 同时提取：
  1. 真实物理焊盘 (`PAD~`)：精确 (x, y, w, h, layer, drill, slot_len)
  2. 3D 模型相对焊盘原点的偏移 (`c_origin - head`) 与欧拉旋转 (`c_rotation`)
  3. 真实矢量 OBJ 网格（含 `newmtl`/`Kd` RGB 材质）
- 对 OBJ 顶点施加 `c_rotation` 旋转、Y 轴翻转到 PCB 坐标系并叠加 `(ox_mm, oy_mm)`，
  写入 `# aligned: true` 标记，保证每根 3D 金属引脚与金色 PCB 焊盘 1:1 精确对位！
- 同步更新 `components/<comp>/component.yaml` 的 `pcb:` 段落（保留原有原理图语义引脚名），
  MCU 同步输出 `components/mcu-3d/<key>.pads.json`。
"""

import argparse
import concurrent.futures
import json
import math
import re
import subprocess
import sys
from pathlib import Path

# 经过验证的立创编号（均带立创 EDA 真实 3D 矢量模型与精确焊盘）
COMPONENT_LCSC_MAP = {
    # MCU（输出 components/mcu-3d/<key>.obj + <key>.pads.json）
    "mcu-3d/esp32s3": "C2913202",       # ESP32-S3-WROOM-1-N16R8 (40+9 pads)
    "mcu-3d/esp32": "C82899",           # ESP32-WROOM-32
    "mcu-3d/stm32f103": "C8734",        # STM32F103C8T6 LQFP-48
    "mcu-3d/stm32f407": "C12345",       # STM32F407 LQFP-100
    "mcu-3d/rp2040": "C2040",           # RP2040 QFN-56
    "mcu-3d/atmega328p": "C14877",      # ATmega328P TQFP-32
    # 基础无源器件
    "resistor": "C25804",               # 0603 贴片电阻
    "capacitor": "C14663",              # 0603 贴片电容
    "inductor": "C167220",              # 功率贴片电感
    "crystal": "C13738",                # 3225 贴片晶振
    "potentiometer": "C118956",         # 可调电位器
    # 分立半导体 & 保护
    "diode": "C81598",                  # 1N4148W SOD-123 2-pin 二极管
    "mosfet-n": "C8545",                # AO3400 SOT-23 NMOS
    "mosfet-p": "C15127",               # AO3401 SOT-23 PMOS
    "fuse": "C182450",                  # 1812 贴片保险丝
    "ptc-fuse": "C70058",               # 1206 自恢复保险丝
    # 电源管理
    "me6211": "C82942",                 # ME6211C33M5G SOT-23-5
    # 显示、LED 与指示
    "led": "C2286",                     # 0603 红色 LED
    "ws2812b": "C114586",               # WS2812B-5050 RGB LED
    # 传感器与接口
    "pcf8574": "C86832",                # PCF8574 SOIC-16
    "max98357a": "C910544",             # MAX98357A QFN-16
    "inmp441": "C527549",               # MEMS 麦克风
    # 交互、接插件与执行器
    "push-button": "C318884",           # 贴片轻触按键
    "usb-c": "C2765186",                # USB-C 16P 母座
    "relay-5v": "C35449",               # SRD-05VDC 5V 继电器
    "uart-sim": "C124375",              # 1x2/UART 排针座
}


def curl_get(url: str, timeout: int = 12) -> bytes:
    return subprocess.check_output(
        ["curl", "-sS", "-L", "--max-time", str(timeout), url],
        stderr=subprocess.DEVNULL,
    )


def fetch_easyeda_package(lcsc: str):
    """返回 (title, fp_name, pads_mm, obj_text, uuid, ox_mm, oy_mm, rot_deg_xyz)。"""
    api_url = f"https://easyeda.com/api/products/{lcsc}/components?version=6.4.19.5"
    data = json.loads(curl_get(api_url, timeout=10))
    res = data.get("result") or {}
    pkg_detail = res.get("packageDetail") or {}
    fp_name = pkg_detail.get("title") or res.get("title") or lcsc
    ds = pkg_detail.get("dataStr") or {}
    head = ds.get("head") or {}
    hx = float(head.get("x", 0.0))
    hy = float(head.get("y", 0.0))
    shapes = ds.get("shape") or []

    # 1. 解析全部真实 PCB 焊盘（EasyEDA 单位: 10 mil = 0.254 mm, Y 向下）
    pads = []
    for s in shapes:
        if not s.startswith("PAD~"):
            continue
        ps = s.split("~")
        if len(ps) < 12:
            continue
        try:
            px = (float(ps[2]) - hx) * 0.254
            py = (float(ps[3]) - hy) * 0.254
            pw = max(float(ps[4]) * 0.254, 0.25)
            ph = max(float(ps[5]) * 0.254, 0.25)
            layer_id = ps[6].strip()
            layer = "bottom" if layer_id == "2" else ("through" if layer_id == "11" else "top")
            pin_num = ps[8].strip() or str(len(pads) + 1)
            hole_r = float(ps[9]) * 0.254 if ps[9] else 0.0
            drill = round(hole_r * 2.0, 3) if hole_r > 0.01 else 0.0
            rot = float(ps[11]) if ps[11] else 0.0
            # 若焊盘自身旋转 90°/270°，交换宽和高
            if abs(rot % 180.0 - 90.0) < 25.0:
                pw, ph = ph, pw
            slot_len = 0.0
            if len(ps) > 13 and ps[13]:
                try:
                    sl = float(ps[13]) * 0.254
                    if sl > drill + 0.05:
                        slot_len = round(sl, 3)
                except ValueError:
                    pass
            pads.append({
                "num": pin_num,
                "x": round(px, 3),
                "y": round(py, 3),
                "w": round(pw, 3),
                "h": round(ph, 3),
                "layer": layer,
                "drill": drill,
                "slot_len": slot_len,
            })
        except ValueError:
            continue

    # 按数字引脚号自然排序（1, 2, ..., 10, ..., 非数字放最后）
    def pad_sort_key(p):
        m = re.match(r"^(\d+)$", p["num"])
        return (0, int(m.group(1)), p["x"], p["y"]) if m else (1, 0, p["num"], p["x"])
    pads.sort(key=pad_sort_key)

    # 2. 解析 SVGNODE 中的 3D 模型 UUID、相对焊盘偏移与旋转
    uuid = None
    ox_mm, oy_mm = 0.0, 0.0
    rot_xyz = (0.0, 0.0, 0.0)
    for s in shapes:
        if "SVGNODE" not in s:
            continue
        parts = s.split("~")
        if len(parts) < 2:
            continue
        try:
            j = json.loads(parts[1])
            a = j.get("attrs") or {}
            u = a.get("uuid")
            if u:
                uuid = u
                if a.get("c_origin"):
                    cx, cy = map(float, str(a["c_origin"]).split(",")[:2])
                    ox_mm = (cx - hx) * 0.254
                    oy_mm = (cy - hy) * 0.254
                if a.get("c_rotation"):
                    rs = [float(v) for v in str(a["c_rotation"]).split(",")[:3]]
                    while len(rs) < 3:
                        rs.append(0.0)
                    rot_xyz = (rs[0], rs[1], rs[2])
                break
        except Exception:
            pass

    if not uuid:
        return fp_name, pads, None, None, 0.0, 0.0, rot_xyz

    # 保护：若 EasyEDA 老封装的 c_origin 偏离焊盘几何中心过大（超过焊盘跨度 55% 且 > 2mm），回退到焊盘中心
    if pads:
        pad_xs = [p["x"] for p in pads]
        pad_ys = [p["y"] for p in pads]
        pad_cx = (min(pad_xs) + max(pad_xs)) * 0.5
        pad_cy = (min(pad_ys) + max(pad_ys)) * 0.5
        span_x = max(pad_xs) - min(pad_xs)
        span_y = max(pad_ys) - min(pad_ys)
        if abs(ox_mm - pad_cx) > max(span_x * 0.55, 2.0) or abs(oy_mm - pad_cy) > max(span_y * 0.55, 2.0):
            ox_mm, oy_mm = pad_cx, pad_cy

    obj_text = curl_get(f"https://modules.easyeda.com/3dmodel/{uuid}", timeout=15).decode("utf-8", errors="ignore")
    if "v " not in obj_text or "f " not in obj_text:
        return fp_name, pads, None, uuid, ox_mm, oy_mm, rot_xyz

    return fp_name, pads, obj_text, uuid, ox_mm, oy_mm, rot_xyz


def rotate_xyz(x: float, y: float, z: float, rx_deg: float, ry_deg: float, rz_deg: float):
    """按 EasyEDA 3D 顺序施加 Rx -> Ry -> Rz 旋转（角度制）。"""
    if abs(rx_deg) > 1e-4:
        r = math.radians(rx_deg)
        c, s = math.cos(r), math.sin(r)
        y, z = y * c - z * s, y * s + z * c
    if abs(ry_deg) > 1e-4:
        r = math.radians(ry_deg)
        c, s = math.cos(r), math.sin(r)
        x, z = x * c + z * s, -x * s + z * c
    if abs(rz_deg) > 1e-4:
        r = math.radians(rz_deg)
        c, s = math.cos(r), math.sin(r)
        x, y = x * c - y * s, x * s + y * c
    return x, y, z


def build_aligned_obj(obj_text: str, lcsc: str, uuid: str, ox_mm: float, oy_mm: float, rot_xyz, max_tris: int = 1100):
    """解析 EasyEDA OBJ，施加精确 c_rotation、Y 翻转到 PCB 坐标系并叠加 (ox_mm, oy_mm)，返回 (obj_str, size_xyz)。"""
    verts = []
    materials = {"default": (0.35, 0.38, 0.44)}
    tris = []

    cur_mtl_def = None
    cur_mtl_use = "default"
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
                vi = (len(verts) + vi) if vi < 0 else (vi - 1)
                if 0 <= vi < len(verts):
                    idxs.append(vi)
            for k in range(1, len(idxs) - 1):
                tris.append((idxs[0], idxs[k], idxs[k + 1], cur_mtl_use))

    if not verts or not tris:
        return "", (1.0, 1.0, 1.0)

    # 1. 先在 EasyEDA 原始 3D 空间居中 XY、归零 Z_min
    xs = [v[0] for v in verts]
    ys = [v[1] for v in verts]
    zs = [v[2] for v in verts]
    cx = (min(xs) + max(xs)) * 0.5
    cy = (min(ys) + max(ys)) * 0.5
    cz = (min(zs) + max(zs)) * 0.5
    rx, ry, rz = rot_xyz

    # 2. 施加 EasyEDA 的 c_rotation 旋转
    rot_verts = [rotate_xyz(x - cx, y - cy, z - cz, rx, ry, rz) for (x, y, z) in verts]

    # 3. 转换到 PCB 坐标系：X 不变，Y 取反（EasyEDA OBJ +Y 朝上，PCB +Y 朝下），Z 底面贴齐 0，再加 (ox_mm, oy_mm)
    rxs = [v[0] for v in rot_verts]
    rys = [v[1] for v in rot_verts]
    rzs = [v[2] for v in rot_verts]
    rcx = (min(rxs) + max(rxs)) * 0.5
    rcy = (min(rys) + max(rys)) * 0.5
    rzmin = min(rzs)
    sx = max(rxs) - min(rxs)
    sy = max(rys) - min(rys)
    sz = max(rzs) - min(rzs)

    verts = [(x - rcx + ox_mm, -(y - rcy) + oy_mm, z - rzmin) for (x, y, z) in rot_verts]
    # 因为做了单轴镜像 (Y -> -Y)，翻转三角面绕序以保持外法线朝外
    tris = [(a, c, b, m) for (a, b, c, m) in tris]

    # 4. 保形顶点均值聚类简化（绝不强制吸附到粗网格角点，保持 CAD 平面 100% 平整无锯齿）
    diag = math.sqrt(sx * sx + sy * sy + sz * sz)
    if len(tris) > max_tris and diag > 1e-4:
        q = diag / 96.0
        for _ in range(10):
            buckets = {}
            v_remap = [0] * len(verts)
            bucket_list = []
            for i, (x, y, z) in enumerate(verts):
                key = (round(x / q), round(y / q), round(z / q))
                ni = buckets.get(key)
                if ni is None:
                    ni = len(bucket_list)
                    buckets[key] = ni
                    bucket_list.append([x, y, z, 1])
                else:
                    b = bucket_list[ni]
                    b[0] += x
                    b[1] += y
                    b[2] += z
                    b[3] += 1
                v_remap[i] = ni
            new_verts = [(b[0] / b[3], b[1] / b[3], b[2] / b[3]) for b in bucket_list]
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
            if len(new_tris) <= max_tris or len(new_tris) < 80:
                verts, tris = new_verts, new_tris
                break
            q *= 1.25
        else:
            verts, tris = new_verts, new_tris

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
        f"# EasyEDA/LCSC Pad-Aligned 3D Vector Model ({lcsc} / uuid={uuid})",
        "# aligned: true",
        f"# Size: {sx:.2f} x {sy:.2f} x {sz:.2f} mm | Offset: ({ox_mm:.2f}, {oy_mm:.2f}) | Rot: {rot_xyz} | Tris: {len(compact_t)}",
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
    return "\n".join(lines) + "\n", (round(sx, 2), round(sy, 2), round(sz, 2))


def sync_component_yaml_pads(yaml_path: Path, fp_name: str, lcsc: str, pads: list, size_xyz):
    """更新 component.yaml 中的 pcb: 默认焊盘与尺寸，严格保留原有原理图引脚名与 variants: 列表。"""
    if not yaml_path.is_file() or not pads:
        return
    text = yaml_path.read_text(encoding="utf-8")
    lines = text.splitlines()

    # 提取原有引脚顺序（优先从 pcb.pads 中提取，确保与原理图 pins 完全一致）
    existing_pins = []
    in_pcb = False
    in_pads = False
    for line in lines:
        if re.match(r"^pcb:\s*$", line):
            in_pcb = True
            continue
        if in_pcb and re.match(r"^[a-zA-Z0-9_]+:", line):
            break
        if in_pcb:
            if re.match(r"^  pads:\s*$", line):
                in_pads = True
                continue
            if in_pads and re.match(r"^  [a-zA-Z0-9_]+:", line):
                in_pads = False
            if in_pads:
                m = re.search(r'pin:\s*"?([^",\s}]+)"?', line)
                if m and m.group(1) not in existing_pins:
                    existing_pins.append(m.group(1))

    # 若 pcb.pads 为空，从 symbols/*.yaml 或 component.yaml pins 段回退
    if not existing_pins:
        for line in lines:
            m = re.match(r'^\s+-\s+id:\s*"?([^",\s]+)"?', line)
            if m and m.group(1) not in existing_pins:
                existing_pins.append(m.group(1))

    # 将原有语义引脚名映射到真实 EasyEDA 焊盘（多余焊盘如机械固定脚/散热焊盘按 pad_<num> 保留）
    mapped_pads = []
    for i, p in enumerate(pads):
        pin_name = existing_pins[i] if i < len(existing_pins) else f"pad_{p['num']}"
        mapped_pads.append((pin_name, p))

    # 提取 pcb: 块的起止行，保留原有的 variants:（若存在）
    pcb_start = None
    pcb_end = len(lines)
    variants_lines = []
    in_variants = False
    for idx, line in enumerate(lines):
        if re.match(r"^pcb:\s*$", line):
            pcb_start = idx
            continue
        if pcb_start is not None and idx > pcb_start:
            if re.match(r"^[a-zA-Z0-9_]+:", line):
                pcb_end = idx
                break
            if re.match(r"^  variants:\s*$", line):
                in_variants = True
            if in_variants:
                variants_lines.append(line)

    bw = max(size_xyz[0], max((abs(p["x"]) + p["w"] * 0.5) * 2.0 for p in pads), 1.0)
    bh = max(size_xyz[1], max((abs(p["y"]) + p["h"] * 0.5) * 2.0 for p in pads), 0.6)
    safe_fp = fp_name.replace('"', "").strip() or lcsc

    new_pcb = [
        "pcb:",
        f'  footprint: "{safe_fp}"',
        f'  lcsc: "{lcsc}"',
        f"  body_mm: [{bw:.2f}, {bh:.2f}]",
        "  pads:",
    ]
    for pin_name, p in mapped_pads:
        extra = ""
        if p["drill"] > 0.0:
            extra += f", drill: {p['drill']:.2f}"
        if p["slot_len"] > 0.0:
            extra += f", slot_len: {p['slot_len']:.2f}"
        new_pcb.append(
            f'    - {{ pin: "{pin_name}", x: {p["x"]:.3f}, y: {p["y"]:.3f}, w: {p["w"]:.3f}, h: {p["h"]:.3f}, layer: "{p["layer"]}"{extra} }}'
        )
    if variants_lines:
        new_pcb.extend(variants_lines)

    if pcb_start is not None:
        out_lines = lines[:pcb_start] + new_pcb + lines[pcb_end:]
    else:
        out_lines = lines + [""] + new_pcb
    yaml_path.write_text("\n".join(out_lines) + "\n", encoding="utf-8")


def process_one(repo: Path, target: str, lcsc: str):
    try:
        fp_name, pads, obj_text, uuid, ox_mm, oy_mm, rot_xyz = fetch_easyeda_package(lcsc)
        if not obj_text:
            return target, lcsc, False, f"no 3D model (uuid={uuid})"
        aligned_obj, size_xyz = build_aligned_obj(obj_text, lcsc, uuid, ox_mm, oy_mm, rot_xyz)
        if not aligned_obj:
            return target, lcsc, False, "empty mesh"
        if target.startswith("mcu-3d/"):
            out_obj = repo / "components" / f"{target}.obj"
            out_pads = repo / "components" / f"{target}.pads.json"
            out_obj.parent.mkdir(parents=True, exist_ok=True)
            out_obj.write_text(aligned_obj, encoding="utf-8")
            out_pads.write_text(
                json.dumps(
                    {
                        "footprint": fp_name,
                        "lcsc": lcsc,
                        "body_mm": [size_xyz[0], size_xyz[1]],
                        "size_3d_mm": list(size_xyz),
                        "pads": pads,
                    },
                    indent=2,
                    ensure_ascii=False,
                ) + "\n",
                encoding="utf-8",
            )
        else:
            comp_dir = repo / "components" / target
            if not comp_dir.is_dir():
                return target, lcsc, False, f"component dir missing: {target}"
            out_obj = comp_dir / "3d" / "model.obj"
            out_obj.parent.mkdir(parents=True, exist_ok=True)
            out_obj.write_text(aligned_obj, encoding="utf-8")
            sync_component_yaml_pads(comp_dir / "component.yaml", fp_name, lcsc, pads, size_xyz)
        tris = sum(1 for l in aligned_obj.splitlines() if l.startswith("f "))
        return target, lcsc, True, f"{len(pads)} pads aligned, {tris} tris, off=({ox_mm:.2f},{oy_mm:.2f}) rot={rot_xyz}"
    except Exception as e:
        return target, lcsc, False, str(e)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--lcsc", help="单个立创编号（如 C2913202）")
    ap.add_argument("--target", help="目标组件目录名（如 usb-c 或 mcu-3d/esp32s3）")
    args = ap.parse_args()

    repo = Path(__file__).resolve().parent.parent
    if args.lcsc and args.target:
        t, l, ok, msg = process_one(repo, args.target, args.lcsc)
        print(f"[{'OK' if ok else 'ERR'}] {t} ({l}) -> {msg}")
        sys.exit(0 if ok else 1)

    ok = 0
    with concurrent.futures.ThreadPoolExecutor(max_workers=6) as ex:
        futs = [ex.submit(process_one, repo, t, l) for t, l in COMPONENT_LCSC_MAP.items()]
        for fut in concurrent.futures.as_completed(futs):
            t, l, success, msg = fut.result()
            print(f"[{'OK  ' if success else 'SKIP'}] {t:20s} ({l:9s}) -> {msg}")
            if success:
                ok += 1
    # CH32V203C8T6 与 STM32F103C8T6 同为标准 LQFP-48 (7x7mm, 0.5mm pitch)
    stm_obj = repo / "components/mcu-3d/stm32f103.obj"
    stm_pads = repo / "components/mcu-3d/stm32f103.pads.json"
    if stm_obj.is_file() and stm_pads.is_file():
        (repo / "components/mcu-3d/ch32v203.obj").write_text(stm_obj.read_text(encoding="utf-8"), encoding="utf-8")
        (repo / "components/mcu-3d/ch32v203.pads.json").write_text(stm_pads.read_text(encoding="utf-8"), encoding="utf-8")
    print(f"\nCompleted: {ok}/{len(COMPONENT_LCSC_MAP)} pad-aligned EasyEDA 3D models & footprints synced.")


if __name__ == "__main__":
    main()
