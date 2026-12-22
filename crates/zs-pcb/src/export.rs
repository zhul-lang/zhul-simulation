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
    let poly = board.outline_polygon();
    if let Some(&(x0, y0)) = poly.first() {
        let _ = writeln!(s, "X{}Y{}D02*", mm_to_gerber(x0), mm_to_gerber(y0));
        for &(x, y) in poly.iter().skip(1) {
            let _ = writeln!(s, "X{}Y{}D01*", mm_to_gerber(x), mm_to_gerber(y));
        }
        let _ = writeln!(s, "X{}Y{}D01*", mm_to_gerber(x0), mm_to_gerber(y0));
    }
    for hole in &board.cutouts {
        if let Some(&(x0, y0)) = hole.first() {
            let _ = writeln!(s, "X{}Y{}D02*", mm_to_gerber(x0), mm_to_gerber(y0));
            for &(x, y) in hole.iter().skip(1) {
                let _ = writeln!(s, "X{}Y{}D01*", mm_to_gerber(x), mm_to_gerber(y));
            }
            let _ = writeln!(s, "X{}Y{}D01*", mm_to_gerber(x0), mm_to_gerber(y0));
        }
    }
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

/// 导出整块 PCB 3D 模型的配套 Wavefront `.mtl` 材质文件（含绿油基板、芯片封装与金属色）。
pub fn export_board_mtl(board: &PcbBoard) -> String {
    let mut s = format!("# Zhul-Simulation 3D Board Material Library: {}\n", board.name);
    let _ = writeln!(s, "newmtl pcb_substrate\nKd 0.08 0.33 0.18\nKs 0.15 0.15 0.15\nNs 32\n");
    let _ = writeln!(s, "newmtl ic_body\nKd 0.12 0.14 0.18\nKs 0.22 0.22 0.22\nNs 48\n");
    let _ = writeln!(s, "newmtl led_red\nKd 0.90 0.22 0.22\nKs 0.30 0.30 0.30\nNs 64\n");
    let _ = writeln!(s, "newmtl metal_gold\nKd 0.85 0.68 0.18\nKs 0.60 0.55 0.30\nNs 96\n");
    s
}

/// 导出整块 PCB + 所有 3D 元件的 Wavefront `.obj` 三维模型（引用 `board_3d.mtl` 材质库）。
pub fn export_board_obj(board: &PcbBoard) -> String {
    let mut s = format!(
        "# Zhul-Simulation 3D Board Export: {} ({:.1}x{:.1}x{:.1}mm)\nmtllib board_3d.mtl\n",
        board.name, board.width_mm, board.height_mm, board.thickness_mm
    );
    let mut v_off = 0usize;
    let mut push_box = |name: &str, mat: &str, x0: f32, y0: f32, z0: f32, x1: f32, y1: f32, z1: f32| {
        let _ = writeln!(s, "o {name}");
        let _ = writeln!(s, "usemtl {mat}");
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

    push_box("FR4_Board", "pcb_substrate", 0.0, 0.0, -board.thickness_mm, board.width_mm, board.height_mm, 0.0);
    for fp in &board.footprints {
        let [sw, sd, sh] = fp.model_3d.size_mm;
        let h = sh.max(0.4);
        let (z0, z1) = if fp.side == PcbLayer::Bottom {
            (-board.thickness_mm - 0.05 - h, -board.thickness_mm - 0.05)
        } else {
            (0.05, 0.05 + h)
        };
        let mat = if fp.component.to_ascii_lowercase().contains("led") { "led_red" } else { "ic_body" };
        push_box(&fp.refdes, mat, fp.x - sw * 0.5, fp.y - sd * 0.5, z0, fp.x + sw * 0.5, fp.y + sd * 0.5, z1);
    }
    s
}

/// 生成整板（异形基板 + 所有旋转元器件 + 顶/底焊盘）的通用彩色三角面列表，供 STL / glTF 2.0 / PLY 复用。
fn build_board_export_tris(board: &PcbBoard) -> Vec<([f32; 3], [f32; 3], [f32; 3], [u8; 3])> {
    let mut tris = Vec::new();
    let push_quad = |tris: &mut Vec<([f32; 3], [f32; 3], [f32; 3], [u8; 3])>, a: [f32; 3], b: [f32; 3], c: [f32; 3], d: [f32; 3], rgb: [u8; 3]| {
        tris.push((a, b, c, rgb));
        tris.push((a, c, d, rgb));
    };
    let push_rot_box = |tris: &mut Vec<([f32; 3], [f32; 3], [f32; 3], [u8; 3])>,
                        cx: f32,
                        cy: f32,
                        rot_deg: f32,
                        hw: f32,
                        hd: f32,
                        z0: f32,
                        z1: f32,
                        rgb: [u8; 3]| {
        let (sr, cr) = rot_deg.to_radians().sin_cos();
        let pt = |lx: f32, ly: f32, z: f32| [cx + lx * cr - ly * sr, cy + lx * sr + ly * cr, z];
        let b0 = pt(-hw, -hd, z0);
        let b1 = pt(hw, -hd, z0);
        let b2 = pt(hw, hd, z0);
        let b3 = pt(-hw, hd, z0);
        let t0 = pt(-hw, -hd, z1);
        let t1 = pt(hw, -hd, z1);
        let t2 = pt(hw, hd, z1);
        let t3 = pt(-hw, hd, z1);
        push_quad(tris, t0, t1, t2, t3, rgb);
        push_quad(tris, b0, b3, b2, b1, rgb);
        push_quad(tris, b0, b1, t1, t0, rgb);
        push_quad(tris, b1, b2, t2, t1, rgb);
        push_quad(tris, b2, b3, t3, t2, rgb);
        push_quad(tris, b3, b0, t0, t3, rgb);
    };

    // 1. 基板（支持异形轮廓扇形三角化 + 侧壁拉伸）
    let poly = board.outline_polygon();
    let th = board.thickness_mm.max(0.4);
    let board_rgb = [20u8, 83, 45];
    let edge_rgb = [163u8, 168, 107];
    if poly.len() >= 3 {
        let cx = poly.iter().map(|p| p.0).sum::<f32>() / poly.len() as f32;
        let cy = poly.iter().map(|p| p.1).sum::<f32>() / poly.len() as f32;
        let n = poly.len();
        for i in 0..n {
            let a = poly[i];
            let b = poly[(i + 1) % n];
            // 顶面 (+Z)
            tris.push(([cx, cy, 0.0], [a.0, a.1, 0.0], [b.0, b.1, 0.0], board_rgb));
            // 底面 (-Z)
            tris.push(([cx, cy, -th], [b.0, b.1, -th], [a.0, a.1, -th], board_rgb));
            // 侧壁
            push_quad(&mut tris, [a.0, a.1, -th], [b.0, b.1, -th], [b.0, b.1, 0.0], [a.0, a.1, 0.0], edge_rgb);
        }
    }

    // 2. 所有元器件 3D 实体与焊盘
    let pad_rgb = [217u8, 173, 46];
    for fp in &board.footprints {
        let [sw, sd, sh] = fp.model_3d.size_mm;
        let h = sh.max(0.4);
        let (z0, z1) = if fp.side == PcbLayer::Bottom {
            (-th - 0.05 - h, -th - 0.05)
        } else {
            (0.05, 0.05 + h)
        };
        let col = if fp.component.to_ascii_lowercase().contains("led") {
            [230u8, 56, 56]
        } else {
            let c = fp.model_3d.color_rgb;
            [((c >> 16) & 0xFF) as u8, ((c >> 8) & 0xFF) as u8, (c & 0xFF) as u8]
        };
        push_rot_box(&mut tris, fp.x, fp.y, fp.rotation_deg, sw * 0.5, sd * 0.5, z0, z1, col);
        for pad in &fp.pads {
            let (wx, wy) = fp.pad_world_pos(pad);
            let pz = if pad.layer == PadLayer::Bottom { -th - 0.04 } else { 0.01 };
            push_rot_box(&mut tris, wx, wy, fp.rotation_deg, pad.w * 0.5, pad.h * 0.5, pz, pz + 0.04, pad_rgb);
        }
    }
    tris
}

fn tri_normal(a: [f32; 3], b: [f32; 3], c: [f32; 3]) -> [f32; 3] {
    let ux = b[0] - a[0];
    let uy = b[1] - a[1];
    let uz = b[2] - a[2];
    let vx = c[0] - a[0];
    let vy = c[1] - a[1];
    let vz = c[2] - a[2];
    let nx = uy * vz - uz * vy;
    let ny = uz * vx - ux * vz;
    let nz = ux * vy - uy * vx;
    let len = (nx * nx + ny * ny + nz * nz).sqrt().max(1e-6);
    [nx / len, ny / len, nz / len]
}

/// 导出标准二进制 STL 三维模型（`.stl`，兼容 Bambu Studio / Cura / PrusaSlicer / SolidWorks / Fusion 360）。
pub fn export_board_stl(board: &PcbBoard) -> Vec<u8> {
    let tris = build_board_export_tris(board);
    let mut out = Vec::with_capacity(84 + tris.len() * 50);
    let mut header = [0u8; 80];
    let title = format!("Zhul-EDA PCB STL: {} ({:.1}x{:.1}mm)", board.name, board.width_mm, board.height_mm);
    let tb = title.as_bytes();
    let n = tb.len().min(80);
    header[..n].copy_from_slice(&tb[..n]);
    out.extend_from_slice(&header);
    out.extend_from_slice(&(tris.len() as u32).to_le_bytes());
    for (a, b, c, _) in tris {
        let norm = tri_normal(a, b, c);
        for v in [norm, a, b, c] {
            out.extend_from_slice(&v[0].to_le_bytes());
            out.extend_from_slice(&v[1].to_le_bytes());
            out.extend_from_slice(&v[2].to_le_bytes());
        }
        out.extend_from_slice(&0u16.to_le_bytes());
    }
    out
}

/// 导出 Stanford PLY 彩色三角网格（`.ply`，带每顶点 RGB 颜色，兼容 MeshLab / Blender / CloudCompare）。
pub fn export_board_ply(board: &PcbBoard) -> String {
    let tris = build_board_export_tris(board);
    let v_cnt = tris.len() * 3;
    let f_cnt = tris.len();
    let mut s = format!(
        "ply\nformat ascii 1.0\ncomment Zhul-EDA 3D PCB Export: {}\nelement vertex {v_cnt}\nproperty float x\nproperty float y\nproperty float z\nproperty uchar red\nproperty uchar green\nproperty uchar blue\nelement face {f_cnt}\nproperty list uchar int vertex_indices\nend_header\n",
        board.name
    );
    for (a, b, c, rgb) in &tris {
        for p in [a, b, c] {
            let _ = writeln!(s, "{:.3} {:.3} {:.3} {} {} {}", p[0], p[1], p[2], rgb[0], rgb[1], rgb[2]);
        }
    }
    for i in 0..f_cnt {
        let b = i * 3;
        let _ = writeln!(s, "3 {} {} {}", b, b + 1, b + 2);
    }
    s
}

/// 零依赖 Base64 编码器（用于生成单文件自包含 glTF 2.0 `.gltf`）。
fn base64_encode(data: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((data.len() + 2) / 3 * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 { TABLE[((n >> 6) & 63) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { TABLE[(n & 63) as usize] as char } else { '=' });
    }
    out
}

/// 导出单文件自包含 glTF 2.0 三维模型（`.gltf`，内嵌 POSITION + NORMAL + COLOR_0 顶点色缓冲，兼容 Blender / Three.js / Unity / macOS 预览）。
pub fn export_board_gltf(board: &PcbBoard) -> String {
    let tris = build_board_export_tris(board);
    let v_cnt = tris.len() * 3;
    let mut pos_bytes = Vec::with_capacity(v_cnt * 12);
    let mut norm_bytes = Vec::with_capacity(v_cnt * 12);
    let mut col_bytes = Vec::with_capacity(v_cnt * 12);
    let mut min_p = [f32::INFINITY; 3];
    let mut max_p = [f32::NEG_INFINITY; 3];

    for (a, b, c, rgb) in &tris {
        let n = tri_normal(*a, *b, *c);
        let cf = [rgb[0] as f32 / 255.0, rgb[1] as f32 / 255.0, rgb[2] as f32 / 255.0];
        for p in [a, b, c] {
            for k in 0..3 {
                min_p[k] = min_p[k].min(p[k]);
                max_p[k] = max_p[k].max(p[k]);
                pos_bytes.extend_from_slice(&p[k].to_le_bytes());
                norm_bytes.extend_from_slice(&n[k].to_le_bytes());
                col_bytes.extend_from_slice(&cf[k].to_le_bytes());
            }
        }
    }
    if v_cnt == 0 {
        min_p = [0.0; 3];
        max_p = [0.0; 3];
    }
    let pos_len = pos_bytes.len();
    let norm_len = norm_bytes.len();
    let col_len = col_bytes.len();
    let mut bin = Vec::with_capacity(pos_len + norm_len + col_len);
    bin.extend_from_slice(&pos_bytes);
    bin.extend_from_slice(&norm_bytes);
    bin.extend_from_slice(&col_bytes);
    let b64 = base64_encode(&bin);

    format!(
        r#"{{
  "asset": {{"version": "2.0", "generator": "Zhul-EDA PCB 3D Exporter"}},
  "scene": 0,
  "scenes": [{{"nodes": [0]}}],
  "nodes": [{{"mesh": 0, "name": "{}"}}],
  "meshes": [{{
    "name": "PCB_Assembly",
    "primitives": [{{
      "attributes": {{"POSITION": 0, "NORMAL": 1, "COLOR_0": 2}},
      "material": 0
    }}]
  }}],
  "materials": [{{
    "name": "PCB_VertexColor",
    "pbrMetallicRoughness": {{"baseColorFactor": [1.0, 1.0, 1.0, 1.0], "metallicFactor": 0.15, "roughnessFactor": 0.55}},
    "doubleSided": true
  }}],
  "buffers": [{{"byteLength": {}, "uri": "data:application/octet-stream;base64,{}"}}],
  "bufferViews": [
    {{"buffer": 0, "byteOffset": 0, "byteLength": {}, "target": 34962}},
    {{"buffer": 0, "byteOffset": {}, "byteLength": {}, "target": 34962}},
    {{"buffer": 0, "byteOffset": {}, "byteLength": {}, "target": 34962}}
  ],
  "accessors": [
    {{"bufferView": 0, "componentType": 5126, "count": {}, "type": "VEC3", "min": [{:.3},{:.3},{:.3}], "max": [{:.3},{:.3},{:.3}]}},
    {{"bufferView": 1, "componentType": 5126, "count": {}, "type": "VEC3"}},
    {{"bufferView": 2, "componentType": 5126, "count": {}, "type": "VEC3"}}
  ]
}}"#,
        board.name.replace('"', "'"),
        bin.len(),
        b64,
        pos_len,
        pos_len,
        norm_len,
        pos_len + norm_len,
        col_len,
        v_cnt,
        min_p[0], min_p[1], min_p[2],
        max_p[0], max_p[1], max_p[2],
        v_cnt,
        v_cnt
    )
}

/// 导出 ISO 10303-21 STEP AP214 机械结构模型（`.step`，含基板实体与全部元器件三维包络体，供 SolidWorks / Fusion 360 / FreeCAD 外壳设计）。
pub fn export_board_step(board: &PcbBoard) -> String {
    let mut s = String::new();
    let _ = writeln!(s, "ISO-10303-21;");
    let _ = writeln!(s, "HEADER;");
    let _ = writeln!(s, "FILE_DESCRIPTION(('Zhul-EDA PCB 3D STEP AP214 Export'),'2;1');");
    let _ = writeln!(s, "FILE_NAME('{}.step','2026-12-21T00:00:00',('Zhul-EDA'),('Zhul-EDA'),'Zhul-EDA','Zhul-EDA','');", board.name);
    let _ = writeln!(s, "FILE_SCHEMA(('AUTOMOTIVE_DESIGN {{ 1 0 10303 214 1 1 1 1 }}'));");
    let _ = writeln!(s, "ENDSEC;");
    let _ = writeln!(s, "DATA;");
    let _ = writeln!(s, "#1=APPLICATION_CONTEXT('automotive design');");
    let _ = writeln!(s, "#2=APPLICATION_PROTOCOL_DEFINITION('international standard','automotive_design',2000,#1);");
    let _ = writeln!(s, "#3=PRODUCT_CONTEXT('',#1,'mechanical');");
    let _ = writeln!(s, "#4=PRODUCT('{}','{}','',(#3));", board.name, board.name);
    let _ = writeln!(s, "#5=PRODUCT_DEFINITION_FORMATION('1.0','',#4);");
    let _ = writeln!(s, "#6=PRODUCT_DEFINITION_CONTEXT('part definition',#1,'design');");
    let _ = writeln!(s, "#7=PRODUCT_DEFINITION('design','',#5,#6);");
    let _ = writeln!(s, "#8=PRODUCT_DEFINITION_SHAPE('','',#7);");
    let _ = writeln!(s, "#9=(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.,.METRE.));");
    let _ = writeln!(s, "#10=(NAMED_UNIT(*)PLANE_ANGLE_UNIT()SI_UNIT($,.RADIAN.));");
    let _ = writeln!(s, "#11=(GEOMETRIC_REPRESENTATION_CONTEXT(3)GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT((#12))GLOBAL_UNIT_ASSIGNED_CONTEXT((#9,#10))REPRESENTATION_CONTEXT('Context3D','3D Context'));");
    let _ = writeln!(s, "#12=UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE(0.01),#9,'distance_accuracy_value','');");

    let mut eid = 20usize;
    let mut block_ids = Vec::new();
    let add_block = |s: &mut String,
                     eid: &mut usize,
                     block_ids: &mut Vec<usize>,
                     name: &str,
                     x0: f32,
                     y0: f32,
                     z0: f32,
                     dx: f32,
                     dy: f32,
                     dz: f32| {
        let p_id = *eid; *eid += 1;
        let dz_id = *eid; *eid += 1;
        let dx_id = *eid; *eid += 1;
        let ax_id = *eid; *eid += 1;
        let blk_id = *eid; *eid += 1;
        let _ = writeln!(s, "#{p_id}=CARTESIAN_POINT('',({x0:.3},{y0:.3},{z0:.3}));");
        let _ = writeln!(s, "#{dz_id}=DIRECTION('',(0.0,0.0,1.0));");
        let _ = writeln!(s, "#{dx_id}=DIRECTION('',(1.0,0.0,0.0));");
        let _ = writeln!(s, "#{ax_id}=AXIS2_PLACEMENT_3D('',#{p_id},#{dz_id},#{dx_id});");
        let _ = writeln!(s, "#{blk_id}=BLOCK('{}',#{ax_id},{:.3},{:.3},{:.3});", name.replace('\'', ""), dx.max(0.2), dy.max(0.2), dz.max(0.2));
        block_ids.push(blk_id);
    };

    // 1. PCB 异形基板（使用真实 outline_polygon 导出 FACETED_BREP 轮廓多边形面）
    let poly = board.outline_polygon();
    if poly.len() >= 3 {
        let mut top_pts = Vec::with_capacity(poly.len());
        let mut bot_pts = Vec::with_capacity(poly.len());
        for &(x, y) in &poly {
            let tp = eid; eid += 1;
            let _ = writeln!(s, "#{tp}=CARTESIAN_POINT('',({x:.3},{y:.3},0.000));");
            top_pts.push(tp);
            let bp = eid; eid += 1;
            let _ = writeln!(s, "#{bp}=CARTESIAN_POINT('',({x:.3},{y:.3},{:.3}));", -board.thickness_mm);
            bot_pts.push(bp);
        }
        let mut face_ids = Vec::new();
        let mut emit_poly_face = |s: &mut String, pts: &[usize], eid: &mut usize| {
            let loop_id = *eid; *eid += 1;
            let bound_id = *eid; *eid += 1;
            let face_id = *eid; *eid += 1;
            let plist: Vec<String> = pts.iter().map(|p| format!("#{p}")).collect();
            let _ = writeln!(s, "#{loop_id}=POLY_LOOP('',({}));", plist.join(","));
            let _ = writeln!(s, "#{bound_id}=FACE_OUTER_BOUND('',#{loop_id},.T.);");
            let _ = writeln!(s, "#{face_id}=FACE_SURFACE('',(#{bound_id}),#11,.T.);");
            face_ids.push(face_id);
        };
        emit_poly_face(&mut s, &top_pts, &mut eid);
        let rev_bot: Vec<usize> = bot_pts.iter().rev().copied().collect();
        emit_poly_face(&mut s, &rev_bot, &mut eid);
        for i in 0..poly.len() {
            let j = (i + 1) % poly.len();
            emit_poly_face(&mut s, &[bot_pts[i], bot_pts[j], top_pts[j], top_pts[i]], &mut eid);
        }
        let shell_id = eid; eid += 1;
        let brep_id = eid; eid += 1;
        let flist: Vec<String> = face_ids.iter().map(|f| format!("#{f}")).collect();
        let _ = writeln!(s, "#{shell_id}=CLOSED_SHELL('PCB_SUBSTRATE',({}));", flist.join(","));
        let _ = writeln!(s, "#{brep_id}=FACETED_BREP('PCB_SUBSTRATE',#{shell_id});");
        block_ids.push(brep_id);
    } else {
        add_block(&mut s, &mut eid, &mut block_ids, "PCB_SUBSTRATE", 0.0, 0.0, -board.thickness_mm, board.width_mm, board.height_mm, board.thickness_mm);
    }
    // 所有元器件包络实体
    for fp in &board.footprints {
        let [sw, sd, sh] = fp.model_3d.size_mm;
        let h = sh.max(0.4);
        let z0 = if fp.side == PcbLayer::Bottom { -board.thickness_mm - 0.05 - h } else { 0.05 };
        add_block(&mut s, &mut eid, &mut block_ids, &fp.refdes, fp.x - sw * 0.5, fp.y - sd * 0.5, z0, sw, sd, h);
    }

    let list_str: Vec<String> = block_ids.iter().map(|id| format!("#{id}")).collect();
    let rep_id = eid; eid += 1;
    let _ = writeln!(s, "#{rep_id}=MANIFOLD_SURFACE_SHAPE_REPRESENTATION('{}',({}),#11);", board.name, list_str.join(","));
    let _ = writeln!(s, "#{eid}=SHAPE_DEFINITION_REPRESENTATION(#8,#{rep_id});");
    let _ = writeln!(s, "ENDSEC;");
    let _ = writeln!(s, "END-ISO-10303-21;");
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

    #[test]
    fn prompt_badge_4layer_96x49_end_to_end_export() {
        use crate::autoplace::autoplace;
        use crate::autorouter::autoroute;
        use crate::connectors::{build_connector_footprint, ConnectorKind};

        // 完整压测：四层板 96.5 × 49.5 mm（L1 信号 / In1 GND / In2 5V / L4 信号）
        let mut board = PcbBoard::new("prompt-badge", 96.5, 49.5);
        board.layer_count = 4;
        board.inner1_plane_net = Some("GND".into());
        board.inner2_plane_net = Some("5V".into());
        board.rules.track_width_mm = 0.15;
        board.rules.power_track_width_mm = 0.30;
        board.rules.clearance_mm = 0.12;
        board.rules.via_outer_mm = 0.45;
        board.rules.via_drill_mm = 0.20;
        board.rules.grid_mm = 0.25;

        // 1) 256 颗 0402 红色 LED（32×8 点阵，C84256）
        for r in 0..8usize {
            for c in 0..32usize {
                let (row_net, col_net) = if c < 16 {
                    (format!("L_ROW{r}"), format!("L_COL{c}"))
                } else {
                    (format!("R_ROW{r}"), format!("R_COL{}", c - 16))
                };
                board.footprints.push(PcbFootprint {
                    refdes: format!("D_R{r}_C{c}"),
                    component: "led".into(),
                    footprint: "LED_0402".into(),
                    lcsc: "C84256".into(),
                    x: 10.0,
                    y: 10.0,
                    rotation_deg: 0.0,
                    side: PcbLayer::Top,
                    body_w: 1.0,
                    body_h: 0.5,
                    pads: vec![
                        PcbPad { pin: "anode".into(), net: row_net, x: -0.50, y: 0.0, w: 0.50, h: 0.55, layer: PadLayer::Top, drill_mm: 0.0, slot_len_mm: 0.0 },
                        PcbPad { pin: "cathode".into(), net: col_net, x: 0.50, y: 0.0, w: 0.50, h: 0.55, layer: PadLayer::Top, drill_mm: 0.0, slot_len_mm: 0.0 },
                    ],
                    model_3d: Model3DSpec { shape: "smd_chip".into(), size_mm: [1.0, 0.5, 0.45], color_rgb: 0xdc2626, obj_rel_path: None },
                });
            }
        }

        // 2) 两颗 HT16K33A (SOP-28, C5145368) 各管半屏，各走一路 I2C
        for (refdes, prefix, scl, sda) in [("U2", "L", "I2C1_SCL", "I2C1_SDA"), ("U3", "R", "I2C2_SCL", "I2C2_SDA")] {
            let mut pads = Vec::new();
            let mut nets: Vec<String> = vec!["5V".into(), "GND".into(), scl.into(), sda.into()];
            for r in 0..8 { nets.push(format!("{prefix}_ROW{r}")); }
            for c in 0..16 { nets.push(format!("{prefix}_COL{c}")); }
            for (i, net) in nets.into_iter().enumerate() {
                let (px, py) = if i < 14 {
                    (-8.255 + i as f32 * 1.27, 4.75)
                } else {
                    (8.255 - (i - 14) as f32 * 1.27, -4.75)
                };
                pads.push(PcbPad { pin: format!("{}", i + 1), net, x: px, y: py, w: 0.60, h: 1.80, layer: PadLayer::Top, drill_mm: 0.0, slot_len_mm: 0.0 });
            }
            board.footprints.push(PcbFootprint {
                refdes: refdes.into(),
                component: "ht16k33a".into(),
                footprint: "SOP-28".into(),
                lcsc: "C5145368".into(),
                x: 20.0,
                y: 25.0,
                rotation_deg: 0.0,
                side: PcbLayer::Top,
                body_w: 17.9,
                body_h: 7.5,
                pads,
                model_3d: Model3DSpec { shape: "ic_soic".into(), size_mm: [17.9, 7.5, 2.3], color_rgb: 0x1e293b, obj_rel_path: None },
            });
        }

        // 3) 主控 CH32V203C8T6 (LQFP-48, C3029601)
        let mcu_nets = [
            "3V3", "GND", "XTAL_IN", "XTAL_OUT", "NRST", "BOOT0", "KEY_MODE",
            "IMU_CS", "SPI_SCK", "SPI_MISO", "SPI_MOSI", "USB_DM", "USB_DP",
            "SWDIO", "SWCLK", "I2C1_SCL", "I2C1_SDA", "I2C2_SCL", "I2C2_SDA",
        ];
        let mcu_pads: Vec<PcbPad> = mcu_nets
            .iter()
            .enumerate()
            .map(|(i, &net)| {
                let side = i / 5;
                let k = (i % 5) as f32 - 2.0;
                let (px, py) = match side {
                    0 => (-4.2, k * 1.0),
                    1 => (k * 1.0, 4.2),
                    2 => (4.2, -k * 1.0),
                    _ => (-k * 1.0, -4.2),
                };
                PcbPad { pin: format!("P{i}"), net: net.into(), x: px, y: py, w: 0.45, h: 0.90, layer: PadLayer::Top, drill_mm: 0.0, slot_len_mm: 0.0 }
            })
            .collect();
        board.footprints.push(PcbFootprint {
            refdes: "U1".into(),
            component: "mcu.ch32v203c8t6".into(),
            footprint: "LQFP-48".into(),
            lcsc: "C3029601".into(),
            x: 48.0,
            y: 25.0,
            rotation_deg: 0.0,
            side: PcbLayer::Top,
            body_w: 7.0,
            body_h: 7.0,
            pads: mcu_pads,
            model_3d: Model3DSpec { shape: "ic_qfp".into(), size_mm: [7.0, 7.0, 1.4], color_rgb: 0x0f172a, obj_rel_path: None },
        });

        // 4) USB-C (C2765186, 含 G85 槽孔) + 0.75A PTC (C70058) + ME6211 (C82942) + 12MHz 晶振 (C13738) + LSM6DS3TR-C (C365732)
        board.footprints.push(PcbFootprint {
            refdes: "J1".into(),
            component: "usb-c".into(),
            footprint: "USB-C-16P".into(),
            lcsc: "C2765186".into(),
            x: 48.0,
            y: 6.0,
            rotation_deg: 0.0,
            side: PcbLayer::Top,
            body_w: 9.0,
            body_h: 7.3,
            pads: vec![
                PcbPad { pin: "VBUS".into(), net: "VBUS".into(), x: -2.5, y: 2.0, w: 0.6, h: 1.2, layer: PadLayer::Top, drill_mm: 0.0, slot_len_mm: 0.0 },
                PcbPad { pin: "DM".into(), net: "USB_DM".into(), x: -0.5, y: 2.0, w: 0.4, h: 1.2, layer: PadLayer::Top, drill_mm: 0.0, slot_len_mm: 0.0 },
                PcbPad { pin: "DP".into(), net: "USB_DP".into(), x: 0.5, y: 2.0, w: 0.4, h: 1.2, layer: PadLayer::Top, drill_mm: 0.0, slot_len_mm: 0.0 },
                PcbPad { pin: "GND".into(), net: "GND".into(), x: 2.5, y: 2.0, w: 0.6, h: 1.2, layer: PadLayer::Top, drill_mm: 0.0, slot_len_mm: 0.0 },
                PcbPad { pin: "SH1".into(), net: "GND".into(), x: -4.32, y: 0.0, w: 1.0, h: 2.0, layer: PadLayer::Through, drill_mm: 0.6, slot_len_mm: 1.6 },
                PcbPad { pin: "SH2".into(), net: "GND".into(), x: 4.32, y: 0.0, w: 1.0, h: 2.0, layer: PadLayer::Through, drill_mm: 0.6, slot_len_mm: 1.6 },
            ],
            model_3d: Model3DSpec { shape: "connector".into(), size_mm: [9.0, 7.3, 3.2], color_rgb: 0x94a3b8, obj_rel_path: None },
        });
        let mk_2p = |refdes: &str, comp: &str, fp: &str, lcsc: &str, na: &str, nb: &str| PcbFootprint {
            refdes: refdes.into(),
            component: comp.into(),
            footprint: fp.into(),
            lcsc: lcsc.into(),
            x: 30.0,
            y: 10.0,
            rotation_deg: 0.0,
            side: PcbLayer::Top,
            body_w: 1.6,
            body_h: 0.8,
            pads: vec![
                PcbPad { pin: "1".into(), net: na.into(), x: -0.75, y: 0.0, w: 0.6, h: 0.8, layer: PadLayer::Top, drill_mm: 0.0, slot_len_mm: 0.0 },
                PcbPad { pin: "2".into(), net: nb.into(), x: 0.75, y: 0.0, w: 0.6, h: 0.8, layer: PadLayer::Top, drill_mm: 0.0, slot_len_mm: 0.0 },
            ],
            model_3d: Model3DSpec::default(),
        };
        board.footprints.push(mk_2p("F1", "ptc-fuse", "PTC_1206", "C70058", "VBUS", "5V"));
        board.footprints.push(mk_2p("R_I2C1_SCL", "resistor", "R_0402", "C25900", "5V", "I2C1_SCL"));
        board.footprints.push(mk_2p("R_I2C1_SDA", "resistor", "R_0402", "C25900", "5V", "I2C1_SDA"));
        board.footprints.push(mk_2p("R_I2C2_SCL", "resistor", "R_0402", "C25900", "5V", "I2C2_SCL"));
        board.footprints.push(mk_2p("R_I2C2_SDA", "resistor", "R_0402", "C25900", "5V", "I2C2_SDA"));
        board.footprints.push(mk_2p("Y1", "crystal", "SMD-3225", "C13738", "XTAL_IN", "XTAL_OUT"));
        board.footprints.push(mk_2p("SW_RST", "push-button", "SW-SMD-4P", "C318884", "NRST", "GND"));
        board.footprints.push(mk_2p("SW_BOOT", "push-button", "SW-SMD-4P", "C318884", "BOOT0", "3V3"));
        board.footprints.push(mk_2p("SW_MODE", "push-button", "SW-SMD-4P", "C318884", "KEY_MODE", "GND"));
        board.footprints.push(PcbFootprint {
            refdes: "U4".into(),
            component: "me6211".into(),
            footprint: "SOT-23-5".into(),
            lcsc: "C82942".into(),
            x: 35.0,
            y: 12.0,
            rotation_deg: 0.0,
            side: PcbLayer::Top,
            body_w: 2.9,
            body_h: 2.8,
            pads: vec![
                PcbPad { pin: "VIN".into(), net: "5V".into(), x: -0.95, y: 1.1, w: 0.6, h: 0.9, layer: PadLayer::Top, drill_mm: 0.0, slot_len_mm: 0.0 },
                PcbPad { pin: "GND".into(), net: "GND".into(), x: 0.0, y: 1.1, w: 0.6, h: 0.9, layer: PadLayer::Top, drill_mm: 0.0, slot_len_mm: 0.0 },
                PcbPad { pin: "VOUT".into(), net: "3V3".into(), x: 0.95, y: -1.1, w: 0.6, h: 0.9, layer: PadLayer::Top, drill_mm: 0.0, slot_len_mm: 0.0 },
            ],
            model_3d: Model3DSpec::default(),
        });
        board.footprints.push(PcbFootprint {
            refdes: "U5".into(),
            component: "lsm6ds3tr-c".into(),
            footprint: "LGA-14".into(),
            lcsc: "C365732".into(),
            x: 60.0,
            y: 36.0,
            rotation_deg: 0.0,
            side: PcbLayer::Top,
            body_w: 2.5,
            body_h: 3.0,
            pads: vec![
                PcbPad { pin: "VDD".into(), net: "3V3".into(), x: -1.0, y: -1.0, w: 0.35, h: 0.45, layer: PadLayer::Top, drill_mm: 0.0, slot_len_mm: 0.0 },
                PcbPad { pin: "GND".into(), net: "GND".into(), x: -1.0, y: 0.0, w: 0.35, h: 0.45, layer: PadLayer::Top, drill_mm: 0.0, slot_len_mm: 0.0 },
                PcbPad { pin: "CS".into(), net: "IMU_CS".into(), x: -1.0, y: 1.0, w: 0.35, h: 0.45, layer: PadLayer::Top, drill_mm: 0.0, slot_len_mm: 0.0 },
                PcbPad { pin: "SCK".into(), net: "SPI_SCK".into(), x: 1.0, y: -1.0, w: 0.35, h: 0.45, layer: PadLayer::Top, drill_mm: 0.0, slot_len_mm: 0.0 },
                PcbPad { pin: "MOSI".into(), net: "SPI_MOSI".into(), x: 1.0, y: 0.0, w: 0.35, h: 0.45, layer: PadLayer::Top, drill_mm: 0.0, slot_len_mm: 0.0 },
                PcbPad { pin: "MISO".into(), net: "SPI_MISO".into(), x: 1.0, y: 1.0, w: 0.35, h: 0.45, layer: PadLayer::Top, drill_mm: 0.0, slot_len_mm: 0.0 },
            ],
            model_3d: Model3DSpec::default(),
        });
        let (swd_fp, swd_b, swd_sz, swd_pads) = build_connector_footprint(
            ConnectorKind::PinHeader1x,
            &[("1".into(), "3V3".into()), ("2".into(), "SWDIO".into()), ("3".into(), "SWCLK".into()), ("4".into(), "GND".into())],
        );
        board.footprints.push(PcbFootprint {
            refdes: "J_SWD".into(),
            component: "pin-header-4".into(),
            footprint: swd_fp,
            lcsc: "C492401".into(),
            x: 78.0,
            y: 42.0,
            rotation_deg: 0.0,
            side: PcbLayer::Top,
            body_w: swd_b[0],
            body_h: swd_b[1],
            pads: swd_pads,
            model_3d: Model3DSpec { shape: "connector".into(), size_mm: swd_sz, color_rgb: 0x1e2430, obj_rel_path: None },
        });

        // 执行双面自动排版 + 四层板自动布线
        autoplace(&mut board, false);
        let stats = autoroute(&mut board);
        let drc = board.check_drc();
        eprintln!(
            "Prompt Badge 4L 96.5x49.5mm: routed {}/{} links, {} tracks, {} vias, {} DRC issues",
            stats.routed_links, stats.total_links, stats.track_count, stats.via_count, drc.len()
        );
        for iss in drc.iter().take(10) {
            eprintln!("  DRC: {}", iss.msg);
        }

        // 导出真实嘉立创下单文件到 examples/prompt-badge/manufacturing/
        let out_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("examples/prompt-badge/manufacturing");
        let _ = std::fs::create_dir_all(&out_dir);
        let _ = std::fs::write(out_dir.join("gerber.zip"), export_gerber_zip(&board));
        let _ = std::fs::write(out_dir.join("BOM_JLC.csv"), export_bom_jlc_csv(&board));
        let _ = std::fs::write(out_dir.join("CPL.csv"), export_cpl_csv(&board));
        let _ = std::fs::write(out_dir.join("board_3d.obj"), export_board_obj(&board));

        assert_eq!(stats.routed_links, stats.total_links, "应 100% 布通全部 555 条连接: {:?}", stats);
        assert!(drc.is_empty(), "提示符徽章四层板 DRC 必须清零，实际: {:?}", drc);
        assert!(export_bom_jlc_csv(&board).contains("C84256"));
        assert!(export_bom_jlc_csv(&board).contains("C5145368"));
        assert!(export_bom_jlc_csv(&board).contains("C3029601"));
        assert!(export_excellon_drill(&board).contains("G85"));
    }
}
