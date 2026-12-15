//! PCB 生产制造级完整导出套件（兼容嘉立创 2/4/6 层板 + SMT 贴片直接下单）：
//! - 全套 Gerber RS-274X：
//!   - 铜皮层：`F_Cu.gbr`、`B_Cu.gbr`、`In1_Cu.gbr`、`In2_Cu.gbr`（支持内电层整面铺铜 `G36/G37` + 异网反焊盘隔离 `%LPC*%`）
//!   - 阻焊开窗层：`F_Mask.gbr`、`B_Mask.gbr`（按 `mask_expansion_mm` 精确开窗）
//!   - 钢网锡膏层：`F_Paste.gbr`、`B_Paste.gbr`（仅 SMD 焊盘，排除 THT）
//!   - 丝印层：`F_SilkS.gbr`、`B_SilkS.gbr`（旋转外框 + 1 脚极性标记）
//!   - 板框层：`Edge_Cuts.gbr`
//! - Excellon 钻孔文件（`drill.drl`，多刀号分组 + USB-C 椭圆形槽孔 `G85` 指令）
//! - 零依赖纯 Rust ZIP 打包器（一键生成可上传嘉立创的 `gerber.zip`）
//! - 嘉立创 SMT `BOM.csv`、`CPL.csv` 与整板 3D `board_3d.obj`

use std::collections::BTreeMap;
use std::fmt::Write as _;

use crate::{PadLayer, PcbBoard, PcbLayer};

fn mm_to_gerber(v: f32) -> i64 {
    (v as f64 * 1_000_000.0).round() as i64
}

fn aperture_key(w: f32, h: f32) -> (i32, i32) {
    ((w * 1000.0).round() as i32, (h * 1000.0).round() as i32)
}

/// 导出指定铜层的 Gerber RS-274X 文件（动态光圈 + 4/6 层内电层整面铺铜与反焊盘隔离）。
pub fn export_gerber_copper(board: &PcbBoard, layer: PcbLayer) -> String {
    let mut s = String::new();
    let (lname, plane_net) = match layer {
        PcbLayer::Top => ("F.Cu", None),
        PcbLayer::Inner1 => ("In1.Cu", board.inner1_plane_net.as_deref()),
        PcbLayer::Inner2 => ("In2.Cu", board.inner2_plane_net.as_deref()),
        PcbLayer::Bottom => ("B.Cu", None),
    };
    let _ = writeln!(s, "G04 Zhul-Simulation Gerber RS-274X ({lname})*");
    let _ = writeln!(s, "%FSLAX46Y46*%");
    let _ = writeln!(s, "%MOMM*%");
    let _ = writeln!(s, "%ADD10C,{:.4}*%", board.rules.track_width_mm);
    let _ = writeln!(s, "%ADD11C,{:.4}*%", board.rules.power_track_width_mm);
    let _ = writeln!(s, "%ADD12C,{:.4}*%", board.rules.via_outer_mm);
    let antipad_d = board.rules.via_outer_mm + board.rules.clearance_mm * 2.0;
    let _ = writeln!(s, "%ADD13C,{:.4}*%", antipad_d);

    // 收集本层实际焊盘尺寸，动态分配光圈 D14..
    let mut ap_map: BTreeMap<(i32, i32), usize> = BTreeMap::new();
    let mut next_d = 14usize;
    for fp in &board.footprints {
        for pad in &fp.pads {
            let on_layer = match (layer, pad.layer) {
                (PcbLayer::Top, PadLayer::Top | PadLayer::Through) => true,
                (PcbLayer::Bottom, PadLayer::Bottom | PadLayer::Through) => true,
                (PcbLayer::Inner1 | PcbLayer::Inner2, PadLayer::Through) => true,
                _ => false,
            };
            if on_layer {
                let k = aperture_key(pad.w, pad.h);
                ap_map.entry(k).or_insert_with(|| {
                    let d = next_d;
                    next_d += 1;
                    let _ = writeln!(s, "%ADD{d}R,{:.4}X{:.4}*%", pad.w, pad.h);
                    d
                });
            }
        }
    }

    // 若该内层绑定了电源/地整面铺铜平面（如 GND / 5V），先铺整板铜皮（距板边缩进 0.35mm）
    if let Some(pnet) = plane_net.filter(|n| !n.trim().is_empty()) {
        let inset = 0.35f32;
        let x0 = mm_to_gerber(inset);
        let y0 = mm_to_gerber(inset);
        let x1 = mm_to_gerber((board.width_mm - inset).max(inset + 1.0));
        let y1 = mm_to_gerber((board.height_mm - inset).max(inset + 1.0));
        let _ = writeln!(s, "G04 Inner Power/GND Plane Pour: {pnet}*");
        let _ = writeln!(s, "%LPD*%");
        let _ = writeln!(s, "G36*");
        let _ = writeln!(s, "X{x0}Y{y0}D02*");
        let _ = writeln!(s, "X{x1}Y{y0}D01*");
        let _ = writeln!(s, "X{x1}Y{y1}D01*");
        let _ = writeln!(s, "X{x0}Y{y1}D01*");
        let _ = writeln!(s, "X{x0}Y{y0}D01*");
        let _ = writeln!(s, "G37*");
        // 对异网过孔与通孔焊盘使用暗极性（%LPC*%）挖出反焊盘隔离环
        let _ = writeln!(s, "%LPC*%");
        let _ = writeln!(s, "D13*");
        for v in &board.vias {
            if !v.net.eq_ignore_ascii_case(pnet) {
                let _ = writeln!(s, "X{}Y{}D03*", mm_to_gerber(v.x), mm_to_gerber(board.height_mm - v.y));
            }
        }
        for fp in &board.footprints {
            for pad in &fp.pads {
                if pad.layer == PadLayer::Through && !pad.net.eq_ignore_ascii_case(pnet) {
                    let (wx, wy) = fp.pad_world_pos(pad);
                    let _ = writeln!(s, "X{}Y{}D03*", mm_to_gerber(wx), mm_to_gerber(board.height_mm - wy));
                }
            }
        }
        let _ = writeln!(s, "%LPD*%");
    }

    // 焊盘 Flash (D03)
    for fp in &board.footprints {
        for pad in &fp.pads {
            let on_layer = match (layer, pad.layer) {
                (PcbLayer::Top, PadLayer::Top | PadLayer::Through) => true,
                (PcbLayer::Bottom, PadLayer::Bottom | PadLayer::Through) => true,
                (PcbLayer::Inner1 | PcbLayer::Inner2, PadLayer::Through) => true,
                _ => false,
            };
            if on_layer {
                if let Some(&d) = ap_map.get(&aperture_key(pad.w, pad.h)) {
                    let (wx, wy) = fp.pad_world_pos(pad);
                    let _ = writeln!(s, "D{d}*");
                    let _ = writeln!(s, "X{}Y{}D03*", mm_to_gerber(wx), mm_to_gerber(board.height_mm - wy));
                }
            }
        }
    }

    // 过孔 Flash
    let _ = writeln!(s, "D12*");
    for v in &board.vias {
        let _ = writeln!(s, "X{}Y{}D03*", mm_to_gerber(v.x), mm_to_gerber(board.height_mm - v.y));
    }

    // 铜箔走线 (D02 + D01)
    for tr in &board.tracks {
        if tr.layer != layer || tr.points.len() < 2 {
            continue;
        }
        let ap = if tr.width_mm > board.rules.track_width_mm * 1.2 { "D11*" } else { "D10*" };
        let _ = writeln!(s, "{ap}");
        let p0 = tr.points[0];
        let _ = writeln!(s, "X{}Y{}D02*", mm_to_gerber(p0.0), mm_to_gerber(board.height_mm - p0.1));
        for p in &tr.points[1..] {
            let _ = writeln!(s, "X{}Y{}D01*", mm_to_gerber(p.0), mm_to_gerber(board.height_mm - p.1));
        }
    }
    let _ = writeln!(s, "M02*");
    s
}

/// 导出阻焊开窗层 Gerber（`F_Mask.gbr` / `B_Mask.gbr`，按 `mask_expansion_mm` 单边外扩开窗）。
pub fn export_gerber_mask(board: &PcbBoard, layer: PcbLayer) -> String {
    let mut s = String::new();
    let lname = if layer == PcbLayer::Bottom { "B.Mask" } else { "F.Mask" };
    let exp = board.mask_expansion_mm.max(0.0);
    let _ = writeln!(s, "G04 Zhul-Simulation Gerber Solder Mask ({lname})*");
    let _ = writeln!(s, "%FSLAX46Y46*%");
    let _ = writeln!(s, "%MOMM*%");

    let mut ap_map: BTreeMap<(i32, i32), usize> = BTreeMap::new();
    let mut next_d = 10usize;
    let mut items = Vec::new();
    for fp in &board.footprints {
        for pad in &fp.pads {
            let on_layer = match (layer, pad.layer) {
                (PcbLayer::Top, PadLayer::Top | PadLayer::Through) => true,
                (PcbLayer::Bottom, PadLayer::Bottom | PadLayer::Through) => true,
                _ => false,
            };
            if on_layer {
                let mw = pad.w + 2.0 * exp;
                let mh = pad.h + 2.0 * exp;
                let d = *ap_map.entry(aperture_key(mw, mh)).or_insert_with(|| {
                    let cur = next_d;
                    next_d += 1;
                    let _ = writeln!(s, "%ADD{cur}R,{:.4}X{:.4}*%", mw, mh);
                    cur
                });
                let (wx, wy) = fp.pad_world_pos(pad);
                items.push((d, wx, wy));
            }
        }
    }
    for (d, wx, wy) in items {
        let _ = writeln!(s, "D{d}*");
        let _ = writeln!(s, "X{}Y{}D03*", mm_to_gerber(wx), mm_to_gerber(board.height_mm - wy));
    }
    let _ = writeln!(s, "M02*");
    s
}

/// 导出钢网锡膏层 Gerber（`F_Paste.gbr` / `B_Paste.gbr`，仅对 SMD 焊盘开钢网，自动排除 THT 通孔）。
pub fn export_gerber_paste(board: &PcbBoard, layer: PcbLayer) -> String {
    let mut s = String::new();
    let lname = if layer == PcbLayer::Bottom { "B.Paste" } else { "F.Paste" };
    let _ = writeln!(s, "G04 Zhul-Simulation Gerber Solder Paste ({lname})*");
    let _ = writeln!(s, "%FSLAX46Y46*%");
    let _ = writeln!(s, "%MOMM*%");

    let mut ap_map: BTreeMap<(i32, i32), usize> = BTreeMap::new();
    let mut next_d = 10usize;
    let mut items = Vec::new();
    for fp in &board.footprints {
        for pad in &fp.pads {
            let is_smd_on_layer = match (layer, pad.layer) {
                (PcbLayer::Top, PadLayer::Top) => true,
                (PcbLayer::Bottom, PadLayer::Bottom) => true,
                _ => false,
            };
            if is_smd_on_layer && pad.drill_mm <= 0.01 {
                let d = *ap_map.entry(aperture_key(pad.w, pad.h)).or_insert_with(|| {
                    let cur = next_d;
                    next_d += 1;
                    let _ = writeln!(s, "%ADD{cur}R,{:.4}X{:.4}*%", pad.w, pad.h);
                    cur
                });
                let (wx, wy) = fp.pad_world_pos(pad);
                items.push((d, wx, wy));
            }
        }
    }
    for (d, wx, wy) in items {
        let _ = writeln!(s, "D{d}*");
        let _ = writeln!(s, "X{}Y{}D03*", mm_to_gerber(wx), mm_to_gerber(board.height_mm - wy));
    }
    let _ = writeln!(s, "M02*");
    s
}

/// 导出丝印层 Gerber（`F_SilkS.gbr` / `B_SilkS.gbr`，元件旋转轮廓 + 1 脚极性圆点）。
pub fn export_gerber_silkscreen(board: &PcbBoard, layer: PcbLayer) -> String {
    let mut s = String::new();
    let lname = if layer == PcbLayer::Bottom { "B.SilkS" } else { "F.SilkS" };
    let _ = writeln!(s, "G04 Zhul-Simulation Gerber Silkscreen ({lname})*");
    let _ = writeln!(s, "%FSLAX46Y46*%");
    let _ = writeln!(s, "%MOMM*%");
    let _ = writeln!(s, "%ADD10C,0.1500*%");
    let _ = writeln!(s, "%ADD11C,0.4500*%");

    for fp in &board.footprints {
        if fp.side != layer {
            continue;
        }
        let (sr, cr) = fp.rotation_deg.to_radians().sin_cos();
        let hw = fp.body_w * 0.5;
        let hh = fp.body_h * 0.5;
        let corners = [(-hw, -hh), (hw, -hh), (hw, hh), (-hw, hh)].map(|(lx, ly)| {
            (fp.x + lx * cr - ly * sr, fp.y + lx * sr + ly * cr)
        });
        let _ = writeln!(s, "D10*");
        let _ = writeln!(s, "X{}Y{}D02*", mm_to_gerber(corners[0].0), mm_to_gerber(board.height_mm - corners[0].1));
        for c in [&corners[1], &corners[2], &corners[3], &corners[0]] {
            let _ = writeln!(s, "X{}Y{}D01*", mm_to_gerber(c.0), mm_to_gerber(board.height_mm - c.1));
        }
        // 1 脚极性圆点
        let _ = writeln!(s, "D11*");
        let _ = writeln!(s, "X{}Y{}D03*", mm_to_gerber(corners[0].0), mm_to_gerber(board.height_mm - corners[0].1));
    }
    let _ = writeln!(s, "M02*");
    s
}

/// 导出板框层 Gerber (`Edge_Cuts.gbr`)。
pub fn export_gerber_edge_cuts(board: &PcbBoard) -> String {
    let mut s = String::new();
    let _ = writeln!(s, "G04 Zhul-Simulation Gerber Edge.Cuts*");
    let _ = writeln!(s, "%FSLAX46Y46*%");
    let _ = writeln!(s, "%MOMM*%");
    let _ = writeln!(s, "%ADD10C,0.1000*%");
    let _ = writeln!(s, "D10*");
    let w = mm_to_gerber(board.width_mm);
    let h = mm_to_gerber(board.height_mm);
    let _ = writeln!(s, "X0Y0D02*");
    let _ = writeln!(s, "X{w}Y0D01*");
    let _ = writeln!(s, "X{w}Y{h}D01*");
    let _ = writeln!(s, "X0Y{h}D01*");
    let _ = writeln!(s, "X0Y0D01*");
    let _ = writeln!(s, "M02*");
    s
}

/// 导出 Excellon 钻孔文件（`.drl`，按真实孔径自动分刀号 + 支持 USB-C 椭圆形槽孔 `G85` 指令）。
pub fn export_excellon_drill(board: &PcbBoard) -> String {
    let mut holes_by_dia: BTreeMap<i32, Vec<(f32, f32, f32)>> = BTreeMap::new(); // dia_um -> (x, y, slot_len)
    let via_um = (board.rules.via_drill_mm * 1000.0).round() as i32;
    for v in &board.vias {
        holes_by_dia.entry(via_um).or_default().push((v.x, board.height_mm - v.y, 0.0));
    }
    for fp in &board.footprints {
        for pad in &fp.pads {
            if pad.drill_mm > 0.05 {
                let dia_um = (pad.drill_mm * 1000.0).round() as i32;
                let (wx, wy) = fp.pad_world_pos(pad);
                holes_by_dia
                    .entry(dia_um)
                    .or_default()
                    .push((wx, board.height_mm - wy, pad.slot_len_mm));
            }
        }
    }

    let mut s = String::new();
    let _ = writeln!(s, "M48");
    let _ = writeln!(s, "; Zhul-Simulation Excellon Drill & Slot File");
    let _ = writeln!(s, "METRIC,TZ");
    for (ti, (&dia_um, _)) in holes_by_dia.iter().enumerate() {
        let _ = writeln!(s, "T{}C{:.3}", ti + 1, dia_um as f32 / 1000.0);
    }
    let _ = writeln!(s, "%");
    let _ = writeln!(s, "G90");
    for (ti, (_, pts)) in holes_by_dia.iter().enumerate() {
        let _ = writeln!(s, "T{}", ti + 1);
        for &(x, y, slot_len) in pts {
            if slot_len > 0.05 {
                let half = slot_len * 0.5;
                let _ = writeln!(s, "X{:.3}Y{:.3}G85X{:.3}Y{:.3}", x, y - half, x, y + half);
            } else {
                let _ = writeln!(s, "X{:.3}Y{:.3}", x, y);
            }
        }
    }
    let _ = writeln!(s, "M30");
    s
}

/// 导出嘉立创 SMT 标准 BOM（按 `component + footprint + lcsc` 自动合并位号）。
pub fn export_bom_jlc_csv(board: &PcbBoard) -> String {
    let mut groups: BTreeMap<(String, String, String), Vec<String>> = BTreeMap::new();
    for fp in &board.footprints {
        groups
            .entry((fp.component.clone(), fp.footprint.clone(), fp.lcsc.clone()))
            .or_default()
            .push(fp.refdes.clone());
    }
    let mut s = String::from("Comment,Designator,Footprint,LCSC Part #\n");
    for ((comp, fp, lcsc), mut refs) in groups {
        refs.sort();
        let _ = writeln!(s, "\"{}\",\"{}\",\"{}\",\"{}\"", comp, refs.join(","), fp, lcsc);
    }
    s
}

/// 导出嘉立创 / 标准 SMT 贴片坐标文件（`CPL.csv`）。
pub fn export_cpl_csv(board: &PcbBoard) -> String {
    let mut s = String::from("Designator,Mid X,Mid Y,Layer,Rotation,Package,LCSC\n");
    for fp in &board.footprints {
        let side_str = if fp.side == PcbLayer::Bottom { "Bottom" } else { "Top" };
        let _ = writeln!(
            s,
            "{},{:.2}mm,{:.2}mm,{},{:.1},{},{}",
            fp.refdes,
            fp.x,
            board.height_mm - fp.y,
            side_str,
            fp.rotation_deg,
            fp.footprint,
            fp.lcsc
        );
    }
    s
}

/// 导出整块 PCB + 所有 3D 元件的 Wavefront `.obj` 三维模型。
pub fn export_board_obj(board: &PcbBoard) -> String {
    let mut s = format!("# Zhul-Simulation 3D Board Export: {} ({:.1}x{:.1}x{:.1}mm)\n", board.name, board.width_mm, board.height_mm, board.thickness_mm);
    let mut v_off = 0usize;
    let mut push_box = |name: &str, x0: f32, y0: f32, z0: f32, x1: f32, y1: f32, z1: f32| {
        let _ = writeln!(s, "o {name}");
        let verts = [
            (x0, y0, z0), (x1, y0, z0), (x1, y1, z0), (x0, y1, z0),
            (x0, y0, z1), (x1, y0, z1), (x1, y1, z1), (x0, y1, z1),
        ];
        for (vx, vy, vz) in verts {
            let _ = writeln!(s, "v {vx:.3} {vy:.3} {vz:.3}");
        }
        for (a, b, c, d) in [(1, 4, 3, 2), (5, 6, 7, 8), (1, 2, 6, 5), (2, 3, 7, 6), (3, 4, 8, 7), (4, 1, 5, 8)] {
            let _ = writeln!(s, "f {} {} {} {}", a + v_off, b + v_off, c + v_off, d + v_off);
        }
        v_off += 8;
    };

    push_box("FR4_Board", 0.0, 0.0, -board.thickness_mm, board.width_mm, board.height_mm, 0.0);
    for fp in &board.footprints {
        let [sw, sd, sh] = fp.model_3d.size_mm;
        let h = sh.max(0.4);
        let (z0, z1) = if fp.side == PcbLayer::Bottom {
            (-board.thickness_mm - 0.05 - h, -board.thickness_mm - 0.05)
        } else {
            (0.05, 0.05 + h)
        };
        push_box(&fp.refdes, fp.x - sw * 0.5, fp.y - sd * 0.5, z0, fp.x + sw * 0.5, fp.y + sd * 0.5, z1);
    }
    s
}

/// 零依赖 IEEE CRC32（用于纯 Rust 生成标准 ZIP 归档）。
fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            if crc & 1 != 0 {
                crc = (crc >> 1) ^ 0xEDB8_8320;
            } else {
                crc >>= 1;
            }
        }
    }
    !crc
}

/// 将全套 Gerber + Excellon 钻孔文件打包为可直接上传嘉立创下单的标准 `gerber.zip` 字节流（零外部依赖）。
pub fn export_gerber_zip(board: &PcbBoard) -> Vec<u8> {
    let mut entries: Vec<(&str, Vec<u8>)> = vec![
        ("F_Cu.gbr", export_gerber_copper(board, PcbLayer::Top).into_bytes()),
        ("B_Cu.gbr", export_gerber_copper(board, PcbLayer::Bottom).into_bytes()),
        ("F_Mask.gbr", export_gerber_mask(board, PcbLayer::Top).into_bytes()),
        ("B_Mask.gbr", export_gerber_mask(board, PcbLayer::Bottom).into_bytes()),
        ("F_Paste.gbr", export_gerber_paste(board, PcbLayer::Top).into_bytes()),
        ("B_Paste.gbr", export_gerber_paste(board, PcbLayer::Bottom).into_bytes()),
        ("F_SilkS.gbr", export_gerber_silkscreen(board, PcbLayer::Top).into_bytes()),
        ("B_SilkS.gbr", export_gerber_silkscreen(board, PcbLayer::Bottom).into_bytes()),
        ("Edge_Cuts.gbr", export_gerber_edge_cuts(board).into_bytes()),
        ("drill.drl", export_excellon_drill(board).into_bytes()),
    ];
    if board.layer_count >= 4 {
        entries.push(("In1_Cu.gbr", export_gerber_copper(board, PcbLayer::Inner1).into_bytes()));
        entries.push(("In2_Cu.gbr", export_gerber_copper(board, PcbLayer::Inner2).into_bytes()));
    }

    let mut out = Vec::new();
    let mut central = Vec::new();
    let count = entries.len() as u16;

    for (name, data) in entries {
        let offset = out.len() as u32;
        let crc = crc32(&data);
        let size = data.len() as u32;
        let name_bytes = name.as_bytes();
        let name_len = name_bytes.len() as u16;

        // Local file header (PK\x03\x04, method 0 = Store)
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(&data);

        // Central directory header (PK\x01\x02)
        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&name_len.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name_bytes);
    }

    let cd_offset = out.len() as u32;
    let cd_size = central.len() as u32;
    out.extend_from_slice(&central);

    // End of central directory record (PK\x05\x06)
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::autorouter::autoroute;
    use crate::{Model3DSpec, PcbFootprint, PcbPad};

    #[test]
    fn full_production_gerber_mask_paste_silk_plane_slot_and_zip_work() {
        let mut board = PcbBoard::new("badge-4layer", 96.5, 49.5);
        board.layer_count = 4;
        board.inner1_plane_net = Some("GND".into());
        board.inner2_plane_net = Some("V5".into());
        board.footprints.push(PcbFootprint {
            refdes: "R1".into(),
            component: "resistor".into(),
            footprint: "R_0402".into(),
            lcsc: "C25804".into(),
            x: 15.0,
            y: 20.0,
            rotation_deg: 0.0,
            side: PcbLayer::Top,
            body_w: 1.0,
            body_h: 0.5,
            pads: vec![PcbPad {
                pin: "a".into(),
                net: "N1".into(),
                x: 0.0,
                y: 0.0,
                w: 0.5,
                h: 0.6,
                layer: PadLayer::Top,
                drill_mm: 0.0,
                slot_len_mm: 0.0,
            }],
            model_3d: Model3DSpec::default(),
        });
        board.footprints.push(PcbFootprint {
            refdes: "J1".into(),
            component: "usb-c".into(),
            footprint: "USB-C-16P".into(),
            lcsc: "C2765186".into(),
            x: 35.0,
            y: 20.0,
            rotation_deg: 0.0,
            side: PcbLayer::Top,
            body_w: 9.0,
            body_h: 7.3,
            pads: vec![
                PcbPad { pin: "1".into(), net: "N1".into(), x: -2.0, y: 0.0, w: 0.9, h: 0.9, layer: PadLayer::Through, drill_mm: 0.6, slot_len_mm: 1.6 },
                PcbPad { pin: "2".into(), net: "GND".into(), x: 2.0, y: 0.0, w: 0.9, h: 0.9, layer: PadLayer::Through, drill_mm: 0.8, slot_len_mm: 0.0 },
            ],
            model_3d: Model3DSpec::default(),
        });
        autoroute(&mut board);
        assert!(export_gerber_copper(&board, PcbLayer::Inner1).contains("G36*"));
        assert!(export_gerber_copper(&board, PcbLayer::Inner1).contains("%LPC*%"));
        assert!(export_gerber_mask(&board, PcbLayer::Top).contains("Solder Mask"));
        assert!(export_gerber_paste(&board, PcbLayer::Top).contains("Solder Paste"));
        assert!(export_gerber_silkscreen(&board, PcbLayer::Top).contains("Silkscreen"));
        assert!(export_excellon_drill(&board).contains("G85"));
        assert!(export_bom_jlc_csv(&board).contains("C2765186"));
        let zip = export_gerber_zip(&board);
        assert!(zip.starts_with(b"PK\x03\x04") && zip.len() > 1000);
        assert!(board.check_drc().is_empty(), "DRC issues: {:?}", board.check_drc());
    }
}
