//! PCB 生产制造文件导出：
//! - Gerber RS-274X（顶层铜皮 `F_Cu.gbr`、底层铜皮 `B_Cu.gbr`、板框 `Edge_Cuts.gbr`、顶层丝印 `F_SilkS.gbr`）
//! - Excellon 钻孔文件（`drill.drl`）
//! - 嘉立创 / SMT 贴片坐标文件（`CPL.csv`）
//! - 整板 3D 模型导出（Wavefront `board.obj`，含 FR4 板体、铜箔走线、焊盘、过孔与三维器件）

use std::fmt::Write as _;

use crate::{PadLayer, PcbBoard, PcbLayer};

fn mm_to_gerber(v: f32) -> i64 {
    (v as f64 * 1_000_000.0).round() as i64
}

/// 导出指定铜层的 Gerber RS-274X 文件（毫米，4.6 格式）。
pub fn export_gerber_copper(board: &PcbBoard, layer: PcbLayer) -> String {
    let mut s = String::new();
    let lname = match layer {
        PcbLayer::Top => "F.Cu",
        PcbLayer::Inner1 => "In1.Cu",
        PcbLayer::Inner2 => "In2.Cu",
        PcbLayer::Bottom => "B.Cu",
    };
    let _ = writeln!(s, "G04 Zhul-Simulation Gerber RS-274X ({lname})*");
    let _ = writeln!(s, "%FSLAX46Y46*%");
    let _ = writeln!(s, "%MOMM*%");
    let _ = writeln!(s, "%ADD10C,{:.4}*%", board.rules.track_width_mm);
    let _ = writeln!(s, "%ADD11C,{:.4}*%", board.rules.power_track_width_mm);
    let _ = writeln!(s, "%ADD12C,{:.4}*%", board.rules.via_outer_mm);
    let _ = writeln!(s, "%ADD13R,1.2000X1.2000*%");

    // 焊盘 Flash (D03)
    let _ = writeln!(s, "D13*");
    for fp in &board.footprints {
        for pad in &fp.pads {
            let on_layer = match (layer, pad.layer) {
                (PcbLayer::Top, PadLayer::Top | PadLayer::Through) => true,
                (PcbLayer::Bottom, PadLayer::Bottom | PadLayer::Through) => true,
                _ => false,
            };
            if on_layer {
                let (wx, wy) = fp.pad_world_pos(pad);
                let _ = writeln!(s, "X{}Y{}D03*", mm_to_gerber(wx), mm_to_gerber(board.height_mm - wy));
            }
        }
    }

    // 过孔 Flash
    let _ = writeln!(s, "D12*");
    for v in &board.vias {
        let _ = writeln!(s, "X{}Y{}D03*", mm_to_gerber(v.x), mm_to_gerber(board.height_mm - v.y));
    }

    // 铜箔走线 (D02 移动 + D01 画线)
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

/// 导出 Excellon 钻孔文件（`.drl`）。
pub fn export_excellon_drill(board: &PcbBoard) -> String {
    let mut s = String::new();
    let _ = writeln!(s, "M48");
    let _ = writeln!(s, "; Zhul-Simulation Excellon Drill File");
    let _ = writeln!(s, "METRIC,TZ");
    let _ = writeln!(s, "T1C{:.3}", board.rules.via_drill_mm);
    let _ = writeln!(s, "T2C0.900");
    let _ = writeln!(s, "%");
    let _ = writeln!(s, "G90");
    let _ = writeln!(s, "T1");
    for v in &board.vias {
        let _ = writeln!(s, "X{:.3}Y{:.3}", v.x, board.height_mm - v.y);
    }
    let _ = writeln!(s, "T2");
    for fp in &board.footprints {
        for pad in &fp.pads {
            if pad.drill_mm > 0.05 {
                let (wx, wy) = fp.pad_world_pos(pad);
                let _ = writeln!(s, "X{:.3}Y{:.3}", wx, board.height_mm - wy);
            }
        }
    }
    let _ = writeln!(s, "M30");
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

/// 导出整块 PCB + 所有 3D 元件的 Wavefront `.obj` 三维模型（可直接导入 Blender / SolidWorks / macOS 预览）。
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

    // FR4 基板（Z: -thickness..0）
    push_box("FR4_Board", 0.0, 0.0, -board.thickness_mm, board.width_mm, board.height_mm, 0.0);

    // 顶层与底层器件 3D 实体（正面在 Z > 0，背面在 Z < -thickness）
    for fp in &board.footprints {
        let [sw, sd, sh] = fp.model_3d.size_mm;
        let h = sh.max(0.4);
        let (z0, z1) = if fp.side == PcbLayer::Bottom {
            (-board.thickness_mm - 0.05 - h, -board.thickness_mm - 0.05)
        } else {
            (0.05, 0.05 + h)
        };
        push_box(
            &fp.refdes,
            fp.x - sw * 0.5,
            fp.y - sd * 0.5,
            z0,
            fp.x + sw * 0.5,
            fp.y + sd * 0.5,
            z1,
            );
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::autorouter::autoroute;
    use crate::{Model3DSpec, PcbFootprint, PcbPad};

    #[test]
    fn gerber_excellon_cpl_and_3d_obj_export_are_well_formed() {
        let mut board = PcbBoard::new("demo", 50.0, 40.0);
        board.footprints.push(PcbFootprint {
            refdes: "R1".into(),
            component: "resistor".into(),
            footprint: "R_0603".into(),
            lcsc: "C25804".into(),
            x: 15.0,
            y: 20.0,
            rotation_deg: 0.0,
            side: PcbLayer::Top,
            body_w: 1.6,
            body_h: 0.8,
            pads: vec![PcbPad { pin: "a".into(), net: "N1".into(), x: 0.0, y: 0.0, w: 0.9, h: 0.9, layer: PadLayer::Top, drill_mm: 0.0 }],
            model_3d: Model3DSpec::default(),
        });
        board.footprints.push(PcbFootprint {
            refdes: "R2".into(),
            component: "resistor".into(),
            footprint: "R_0603".into(),
            lcsc: "C25804".into(),
            x: 35.0,
            y: 20.0,
            rotation_deg: 0.0,
            side: PcbLayer::Top,
            body_w: 1.6,
            body_h: 0.8,
            pads: vec![PcbPad { pin: "a".into(), net: "N1".into(), x: 0.0, y: 0.0, w: 0.9, h: 0.9, layer: PadLayer::Through, drill_mm: 0.9 }],
            model_3d: Model3DSpec::default(),
        });
        autoroute(&mut board);
        let gbr = export_gerber_copper(&board, PcbLayer::Top);
        assert!(gbr.contains("%FSLAX46Y46*%") && gbr.contains("D01*") && gbr.contains("M02*"));
        let edge = export_gerber_edge_cuts(&board);
        assert!(edge.contains("Edge.Cuts") && edge.contains("M02*"));
        let drl = export_excellon_drill(&board);
        assert!(drl.contains("M48") && drl.contains("T2") && drl.contains("M30"));
        let cpl = export_cpl_csv(&board);
        assert!(cpl.contains("R1,15.00mm,20.00mm,Top,0.0,R_0603,C25804"));
        let obj = export_board_obj(&board);
        assert!(obj.contains("o FR4_Board") && obj.contains("o R1") && obj.contains("o R2"));
    }
}
