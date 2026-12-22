//! PCB 布局布线与 3D 视图状态管理：
//! - 原理图 → PCB 一键同步（按每个元件实例的 `footprint` 自动匹配多封装变体与 3D 尺寸）
//! - 支持 2/4/6 层叠层、FR-4/铝基板/罗杰斯/柔性板材质、沉金/喷锡/OSP 工艺编辑
//! - 封装旋转（R）、正背面翻转（F）、多封装变体切换与实时飞线更新
//! - 调用 `zs_pcb::autorouter::autoroute` 执行 2/4 层过孔自动布线
//! - PCB DRC 检查与生产制造文件导出（Gerber RS-274X / Excellon 钻孔 / 嘉立创 CPL / 整板 3D OBJ）

use std::cell::Cell;
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;

use zs_pcb::connectors::{build_connector_footprint, ConnectorKind};
use zs_pcb::{Model3DSpec, PadLayer, PcbBoard, PcbDrcIssue, PcbFootprint, PcbLayer, PcbPad};

use crate::prelude::*;

/// 缓存的 3D 矢量三角网格（来源于立创 EDA / Wavefront `.obj`，局部单位 mm，底面 Z=0）。
#[derive(Clone)]
pub struct Mesh3D {
    pub verts: Vec<[f32; 3]>,
    /// `(顶点索引 [i0, i1, i2], 材质基色 RGB, 单位法向量, 分层优先级 z_tier: 0=底座 1=主体 2=顶面细节/针脚/螺丝)`
    pub tris: Vec<([u32; 3], u32, [f32; 3], u8)>,
    pub size_mm: [f32; 3],
    /// 局部 XY 外包框 `[min_x, max_x, min_y, max_y]`（用于非对称天线模组如 ESP32-S3 的丝印框精确贴合）。
    pub bounds_xy: [f32; 4],
    /// 为 true 表示已按立创 EDA 真实焊盘原点与 `c_rotation` 精确对齐，渲染时保持 1:1 绝对偏移不重居中。
    pub aligned: bool,
}

/// 解析 Wavefront `.obj`（兼容立创 EDA 内联 `newmtl` / `Kd` / `endmtl` 与标准 `o` 分组）。
pub fn load_obj_mesh(path: &Path, fallback_rgb: u32) -> Option<Mesh3D> {
    let text = std::fs::read_to_string(path).ok()?;
    let mut verts: Vec<[f32; 3]> = Vec::new();
    let mut materials: HashMap<String, u32> = HashMap::new();
    let mut raw_tris: Vec<([u32; 3], u32)> = Vec::new();

    let mut cur_mtl_def: Option<String> = None;
    let mut cur_color: u32 = fallback_rgb;
    let mut has_explicit_mtl = false;
    let mut aligned = false;

    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('#') {
            if line.contains("aligned: true") {
                aligned = true;
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("newmtl ") {
            let name = rest.trim().to_string();
            materials.entry(name.clone()).or_insert(fallback_rgb);
            cur_mtl_def = Some(name);
            has_explicit_mtl = true;
        } else if line.starts_with("endmtl") {
            cur_mtl_def = None;
        } else if let (Some(mtl), Some(rest)) = (&cur_mtl_def, line.strip_prefix("Kd ")) {
            let mut it = rest.split_whitespace();
            if let (Some(r), Some(g), Some(b)) = (it.next(), it.next(), it.next()) {
                if let (Ok(rf), Ok(gf), Ok(bf)) = (r.parse::<f32>(), g.parse::<f32>(), b.parse::<f32>()) {
                    let ri = (rf.clamp(0.0, 1.0) * 255.0).round() as u32;
                    let gi = (gf.clamp(0.0, 1.0) * 255.0).round() as u32;
                    let bi = (bf.clamp(0.0, 1.0) * 255.0).round() as u32;
                    materials.insert(mtl.clone(), (ri << 16) | (gi << 8) | bi);
                }
            }
        } else if let Some(rest) = line.strip_prefix("usemtl ") {
            let name = rest.trim();
            cur_color = materials.get(name).copied().unwrap_or(fallback_rgb);
        } else if !has_explicit_mtl && line.starts_with("o ") {
            let name = line[2..].trim().to_ascii_lowercase();
            cur_color = if name.contains("pin") || name.contains("lead") || name.contains("pad") || name.contains("shield") {
                0xd4d4d8
            } else {
                fallback_rgb
            };
        } else if let Some(rest) = line.strip_prefix("v ") {
            let mut it = rest.split_whitespace();
            if let (Some(x), Some(y), Some(z)) = (it.next(), it.next(), it.next()) {
                if let (Ok(xf), Ok(yf), Ok(zf)) = (x.parse::<f32>(), y.parse::<f32>(), z.parse::<f32>()) {
                    verts.push([xf, yf, zf]);
                }
            }
        } else if let Some(rest) = line.strip_prefix("f ") {
            let mut idxs: Vec<u32> = Vec::with_capacity(4);
            for tok in rest.split_whitespace() {
                let v_str = tok.split('/').next().unwrap_or("");
                if let Ok(vi) = v_str.parse::<isize>() {
                    let resolved = if vi < 0 {
                        (verts.len() as isize + vi) as usize
                    } else {
                        (vi - 1) as usize
                    };
                    if resolved < verts.len() {
                        idxs.push(resolved as u32);
                    }
                }
            }
            for k in 1..idxs.len().saturating_sub(1) {
                raw_tris.push(([idxs[0], idxs[k], idxs[k + 1]], cur_color));
            }
        }
    }

    if verts.is_empty() || raw_tris.is_empty() {
        return None;
    }

    // 归一化到 XY 居中、Z_min = 0.0
    let (mut min_x, mut max_x) = (f32::INFINITY, f32::NEG_INFINITY);
    let (mut min_y, mut max_y) = (f32::INFINITY, f32::NEG_INFINITY);
    let (mut min_z, mut max_z) = (f32::INFINITY, f32::NEG_INFINITY);
    for &[x, y, z] in &verts {
        min_x = min_x.min(x);
        max_x = max_x.max(x);
        min_y = min_y.min(y);
        max_y = max_y.max(y);
        min_z = min_z.min(z);
        max_z = max_z.max(z);
    }
    let cx = (min_x + max_x) * 0.5;
    let cy = (min_y + max_y) * 0.5;
    for v in &mut verts {
        if !aligned {
            v[0] -= cx;
            v[1] -= cy;
        }
        v[2] -= min_z;
    }
    let bounds_xy = if aligned {
        [min_x, max_x, min_y, max_y]
    } else {
        [-(max_x - min_x) * 0.5, (max_x - min_x) * 0.5, -(max_y - min_y) * 0.5, (max_y - min_y) * 0.5]
    };
    let size_mm = [(max_x - min_x).max(0.2), (max_y - min_y).max(0.2), (max_z - min_z).max(0.2)];

    let mut tris = Vec::with_capacity(raw_tris.len());
    let should_subdiv = raw_tris.len() >= 24 && raw_tris.len() <= 2400;
    for ([i0, i1, i2], col) in raw_tris {
        let a = verts[i0 as usize];
        let b = verts[i1 as usize];
        let c = verts[i2 as usize];
        let ux = b[0] - a[0];
        let uy = b[1] - a[1];
        let uz = b[2] - a[2];
        let vx = c[0] - a[0];
        let vy = c[1] - a[1];
        let vz = c[2] - a[2];
        let nx = uy * vz - uz * vy;
        let ny = uz * vx - ux * vz;
        let nz = ux * vy - uy * vx;
        let len = (nx * nx + ny * ny + nz * nz).sqrt();
        if len < 1e-6 {
            continue;
        }
        let norm = [nx / len, ny / len, nz / len];
        if should_subdiv {
            push_subdivided_tri(&mut verts, &mut tris, [i0, i1, i2], col, norm, 0, 1.4, 0);
        } else {
            tris.push(([i0, i1, i2], col, norm, 0));
        }
    }
    if tris.is_empty() {
        return None;
    }
    Some(Mesh3D { verts, tris, size_mm, bounds_xy, aligned })
}

#[derive(serde::Deserialize)]
struct McuPadJson {
    num: String,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    layer: String,
    #[serde(default)]
    drill: f32,
    #[serde(default)]
    slot_len: f32,
}

#[derive(serde::Deserialize)]
struct McuFootprintJson {
    footprint: String,
    body_mm: [f32; 2],
    size_3d_mm: [f32; 3],
    pads: Vec<McuPadJson>,
}

pub(crate) fn load_mcu_real_footprint(
    root: &Path,
    component: &str,
    el_pins: &std::collections::BTreeMap<String, String>,
) -> Option<(String, f32, f32, Vec<PcbPad>, [f32; 3])> {
    let obj_path = resolve_component_obj_path(std::slice::from_ref(&root.to_path_buf()), component, None)?;
    let pads_path = obj_path.with_extension("pads.json");
    let raw = std::fs::read_to_string(&pads_path).ok()?;
    let fp: McuFootprintJson = serde_json::from_str(&raw).ok()?;
    let pin_entries: Vec<(&String, &String)> = el_pins.iter().collect();
    let gnd_net = el_pins
        .values()
        .find(|n| n.eq_ignore_ascii_case("GND"))
        .cloned()
        .unwrap_or_default();
    let mut out_pads = Vec::with_capacity(fp.pads.len());
    for (idx, p) in fp.pads.iter().enumerate() {
        let (pin_name, net_name) = if let Some((k, v)) = pin_entries.get(idx) {
            ((*k).clone(), (*v).clone())
        } else {
            (format!("EP_{}", p.num), gnd_net.clone())
        };
        out_pads.push(PcbPad {
            pin: pin_name,
            net: net_name,
            x: p.x,
            y: p.y,
            w: p.w.max(0.25),
            h: p.h.max(0.25),
            layer: parse_pad_layer(&p.layer),
            drill_mm: p.drill,
            slot_len_mm: p.slot_len,
        });
    }
    Some((fp.footprint, fp.body_mm[0].max(4.0), fp.body_mm[1].max(4.0), out_pads, fp.size_3d_mm))
}

/// 为标准板载接插件（排针/排母/双排针/FPC 软排线座/JST-PH/KF301 接线端子）生成高保真多材质分层 3D 矢量网格（杜绝穿模与剪裁）。
pub(crate) fn build_connector_mesh_3d(kind: ConnectorKind, body_mm: [f32; 2], pads: &[PcbPad]) -> Mesh3D {
    let mut verts: Vec<[f32; 3]> = Vec::new();
    let mut tris: Vec<([u32; 3], u32, [f32; 3], u8)> = Vec::new();

    let push_box = |verts: &mut Vec<[f32; 3]>,
                    tris: &mut Vec<([u32; 3], u32, [f32; 3], u8)>,
                    x0: f32,
                    x1: f32,
                    y0: f32,
                    y1: f32,
                    z0: f32,
                    z1: f32,
                    col: u32,
                    tier: u8| {
        let b = verts.len() as u32;
        verts.extend_from_slice(&[
            [x0, y0, z0], [x1, y0, z0], [x1, y1, z0], [x0, y1, z0],
            [x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1],
        ]);
        let faces: [([u32; 4], [f32; 3]); 6] = [
            ([b + 4, b + 5, b + 6, b + 7], [0.0, 0.0, 1.0]),  // +Z
            ([b, b + 3, b + 2, b + 1], [0.0, 0.0, -1.0]),     // -Z
            ([b, b + 1, b + 5, b + 4], [0.0, -1.0, 0.0]),     // -Y
            ([b + 1, b + 2, b + 6, b + 5], [1.0, 0.0, 0.0]),  // +X
            ([b + 2, b + 3, b + 7, b + 6], [0.0, 1.0, 0.0]),  // +Y
            ([b + 3, b, b + 4, b + 7], [-1.0, 0.0, 0.0]),     // -X
        ];
        for ([i0, i1, i2, i3], n) in faces {
            tris.push(([i0, i1, i2], col, n, tier));
            tris.push(([i0, i2, i3], col, n, tier));
        }
    };

    let push_cyl = |verts: &mut Vec<[f32; 3]>,
                    tris: &mut Vec<([u32; 3], u32, [f32; 3], u8)>,
                    cx: f32,
                    cy: f32,
                    r: f32,
                    z0: f32,
                    z1: f32,
                    segs: usize,
                    col: u32,
                    tier: u8| {
        let top_c = verts.len() as u32;
        verts.push([cx, cy, z1]);
        let base_idx = verts.len() as u32;
        for i in 0..segs {
            let ang = (i as f32) * std::f32::consts::TAU / (segs as f32);
            let (s, c) = ang.sin_cos();
            verts.push([cx + r * c, cy + r * s, z0]);
            verts.push([cx + r * c, cy + r * s, z1]);
        }
        for i in 0..segs {
            let next = (i + 1) % segs;
            let b0 = base_idx + (i * 2) as u32;
            let t0 = b0 + 1;
            let b1 = base_idx + (next * 2) as u32;
            let t1 = b1 + 1;
            let ang = ((i as f32) + 0.5) * std::f32::consts::TAU / (segs as f32);
            let (sn, cn) = ang.sin_cos();
            // 顶面扇形
            tris.push(([top_c, t0, t1], col, [0.0, 0.0, 1.0], tier));
            // 侧面矩形
            tris.push(([b0, b1, t1], col, [cn, sn, 0.0], tier));
            tris.push(([b0, t1, t0], col, [cn, sn, 0.0], tier));
        }
    };

    let hw = body_mm[0] * 0.5;
    let hh = body_mm[1] * 0.5;
    let max_z: f32;

    match kind {
        ConnectorKind::PinHeader1x | ConnectorKind::PinHeader2x => {
            // Tier 0: 黑色绝缘塑胶底座（分节导角质感）
            push_box(&mut verts, &mut tris, -hw, hw, -hh, hh, 0.04, 2.50, 0x1e2430, 0);
            // Tier 1: 高精度金色方形排针（从胶座顶面垂直拔起，绝不被胶座遮挡穿模）
            for p in pads {
                push_box(&mut verts, &mut tris, p.x - 0.32, p.x + 0.32, p.y - 0.32, p.y + 0.32, 2.50, 8.20, 0xeab308, 1);
                // 针尖倒角金帽
                push_box(&mut verts, &mut tris, p.x - 0.22, p.x + 0.22, p.y - 0.22, p.y + 0.22, 8.20, 8.55, 0xfacc15, 2);
            }
            max_z = 8.55;
        }
        ConnectorKind::PinSocket1x => {
            // Tier 0: 黑色 2.54mm 母座本体
            push_box(&mut verts, &mut tris, -hw, hw, -hh, hh, 0.04, 8.30, 0x1a202c, 0);
            // Tier 1/2: 顶面深黑插孔凹槽 + 内部金色簧片
            for p in pads {
                push_box(&mut verts, &mut tris, p.x - 0.48, p.x + 0.48, p.y - 0.48, p.y + 0.48, 8.30, 8.42, 0x090d14, 1);
                push_box(&mut verts, &mut tris, p.x - 0.24, p.x + 0.24, p.y - 0.24, p.y + 0.24, 8.42, 8.52, 0xeab308, 2);
            }
            max_z = 8.52;
        }
        ConnectorKind::FpcZif => {
            // Tier 0: 奶白色 FPC 翻盖座本体 + 细间距金色贴片脚 + 左右银色固定耳
            push_box(&mut verts, &mut tris, -hw + 0.3, hw - 0.3, -1.35, 1.85, 0.05, 1.55, 0xf1f5f9, 0);
            for p in pads {
                if p.pin.starts_with("MP") {
                    push_box(&mut verts, &mut tris, p.x - 0.75, p.x + 0.75, p.y - 0.95, p.y + 0.95, 0.02, 0.95, 0xcbd5e1, 1);
                } else {
                    push_box(&mut verts, &mut tris, p.x - 0.13, p.x + 0.13, p.y - 0.65, p.y + 0.45, 0.02, 0.36, 0xeab308, 1);
                }
            }
            // Tier 2: 深棕色翻盖锁扣条（位于顶面之上，绝不与白壳穿模）
            push_box(&mut verts, &mut tris, -hw + 1.1, hw - 1.1, 0.65, 2.10, 1.55, 2.08, 0x292524, 2);
            max_z = 2.08;
        }
        ConnectorKind::JstPh => {
            // Tier 0: 奶白色 JST-PH 2.0mm 底板
            let t = 0.62f32;
            push_box(&mut verts, &mut tris, -hw, hw, -hh, hh, 0.04, 1.25, 0xf8fafc, 0);
            // Tier 1: 内部金色针脚
            for p in pads {
                push_box(&mut verts, &mut tris, p.x - 0.25, p.x + 0.25, p.y - 0.25, p.y + 0.25, 1.25, 5.10, 0xeab308, 1);
            }
            // Tier 2: 四周奶白色防呆围壁
            push_box(&mut verts, &mut tris, -hw, hw, -hh, -hh + t, 1.25, 6.00, 0xf1f5f9, 2);
            push_box(&mut verts, &mut tris, -hw, hw, hh - t, hh, 1.25, 6.00, 0xf1f5f9, 2);
            push_box(&mut verts, &mut tris, -hw, -hw + t, -hh + t, hh - t, 1.25, 6.00, 0xe2e8f0, 2);
            push_box(&mut verts, &mut tris, hw - t, hw, -hh + t, hh - t, 1.25, 6.00, 0xe2e8f0, 2);
            max_z = 6.00;
        }
        ConnectorKind::ScrewTerminal => {
            // Tier 0: 经典翠绿 KF301-5.08mm 接线端子外壳
            push_box(&mut verts, &mut tris, -hw, hw, -hh, hh, 0.06, 9.60, 0x15803d, 0);
            // Tier 1: 顶部深绿凹坑 + 12 边形银色金属圆头螺丝
            // Tier 2: 螺丝十字/一字槽（严格置于螺丝顶面之上，零穿模！）
            for p in pads {
                push_cyl(&mut verts, &mut tris, p.x, p.y, 1.75, 9.60, 9.75, 12, 0x0f5132, 1);
                push_cyl(&mut verts, &mut tris, p.x, p.y, 1.42, 9.75, 10.35, 12, 0xd4d4d8, 2);
                push_box(&mut verts, &mut tris, p.x - 1.15, p.x + 1.15, p.y - 0.20, p.y + 0.20, 10.35, 10.45, 0x475569, 3);
                push_box(&mut verts, &mut tris, p.x - 0.20, p.x + 0.20, p.y - 1.15, p.y + 1.15, 10.35, 10.45, 0x475569, 3);
            }
            max_z = 10.45;
        }
    }

    Mesh3D {
        verts,
        tris,
        size_mm: [body_mm[0], body_mm[1], max_z],
        bounds_xy: [-hw, hw, -hh, hh],
        aligned: true,
    }
}

/// 根据封装变体名称生成专属 3D 矢量模型（如圆柱形直插电解电容 `CP_Radial_D5mm`、轴向圆柱 `Axial`/`DO-41`、或按尺寸比例缩放的 0402/0603/0805/1206 贴片阻容）。
pub(crate) fn build_variant_mesh_3d(
    fp_name: &str,
    body_mm: [f32; 2],
    size_3d: [f32; 3],
    pad_xys: &[(f32, f32)],
    base_mesh: Option<&Mesh3D>,
) -> Option<Mesh3D> {
    let u = fp_name.to_ascii_uppercase();

    // 1. 圆柱形直插电解电容（CP_Radial_* / Radial / Elec）
    if u.contains("RADIAL") || u.contains("CP_") || u.contains("ELEC") {
        let mut verts: Vec<[f32; 3]> = Vec::new();
        let mut tris: Vec<([u32; 3], u32, [f32; 3], u8)> = Vec::new();
        let r = (body_mm[0].min(body_mm[1]) * 0.5).clamp(1.8, 12.0);
        let h = size_3d[2].max(r * 2.1).clamp(5.0, 22.0);
        let segs = 16usize;

        // Tier 0: 底部 2 根银色引脚 + 黑色橡胶底塞
        for &(px, py) in pad_xys.iter().take(2) {
            let b = verts.len() as u32;
            let lr = 0.28f32;
            verts.extend_from_slice(&[
                [px - lr, py - lr, 0.0], [px + lr, py - lr, 0.0], [px + lr, py + lr, 0.0], [px - lr, py + lr, 0.0],
                [px - lr, py - lr, 0.9], [px + lr, py - lr, 0.9], [px + lr, py + lr, 0.9], [px - lr, py + lr, 0.9],
            ]);
            for ([i0, i1, i2, i3], n) in [
                ([b, b + 1, b + 5, b + 4], [0.0, -1.0, 0.0]),
                ([b + 1, b + 2, b + 6, b + 5], [1.0, 0.0, 0.0]),
                ([b + 2, b + 3, b + 7, b + 6], [0.0, 1.0, 0.0]),
                ([b + 3, b, b + 4, b + 7], [-1.0, 0.0, 0.0]),
            ] {
                tris.push(([i0, i1, i2], 0xd4d4d8, n, 0));
                tris.push(([i0, i2, i3], 0xd4d4d8, n, 0));
            }
        }

        // Tier 1: 深蓝/黑 PVC 绝缘圆柱体 + 右侧白色负极极性条纹
        let z0 = 0.45f32;
        let z1 = h - 0.25;
        let base_idx = verts.len() as u32;
        for i in 0..segs {
            let ang = (i as f32) * std::f32::consts::TAU / (segs as f32);
            let (s, c) = ang.sin_cos();
            verts.push([r * c, r * s, z0]);
            verts.push([r * c, r * s, z1]);
        }
        for i in 0..segs {
            let next = (i + 1) % segs;
            let b0 = base_idx + (i * 2) as u32;
            let t0 = b0 + 1;
            let b1 = base_idx + (next * 2) as u32;
            let t1 = b1 + 1;
            let mid_ang = ((i as f32) + 0.5) * std::f32::consts::TAU / (segs as f32);
            let (sn, cn) = mid_ang.sin_cos();
            // 负极极性白色竖条（+X 侧约 45° 弧段）
            let is_stripe = cn > 0.88;
            let col = if is_stripe { 0xe2e8f0 } else { 0x172554 };
            tris.push(([b0, b1, t1], col, [cn, sn, 0.0], 1));
            tris.push(([b0, t1, t0], col, [cn, sn, 0.0], 1));
        }

        // Tier 2: 顶部拉丝银铝防爆盖板 + 十字防爆刻痕
        let top_c = verts.len() as u32;
        verts.push([0.0, 0.0, h]);
        let rim_idx = verts.len() as u32;
        let r_top = r * 0.90;
        for i in 0..segs {
            let ang = (i as f32) * std::f32::consts::TAU / (segs as f32);
            let (s, c) = ang.sin_cos();
            verts.push([r_top * c, r_top * s, h]);
        }
        for i in 0..segs {
            let next = (i + 1) % segs;
            tris.push(([top_c, rim_idx + i as u32, rim_idx + next as u32], 0xd4d4d8, [0.0, 0.0, 1.0], 2));
        }
        // Tier 3: 顶盖十字防爆刻痕线
        let vl = r_top * 0.72;
        let vw = (r * 0.06).max(0.12);
        for (x0, x1, y0, y1) in [(-vl, vl, -vw, vw), (-vw, vw, -vl, vl)] {
            let b = verts.len() as u32;
            verts.extend_from_slice(&[
                [x0, y0, h + 0.04], [x1, y0, h + 0.04], [x1, y1, h + 0.04], [x0, y1, h + 0.04],
            ]);
            tris.push(([b, b + 1, b + 2], 0x64748b, [0.0, 0.0, 1.0], 3));
            tris.push(([b, b + 2, b + 3], 0x64748b, [0.0, 0.0, 1.0], 3));
        }

        return Some(Mesh3D {
            verts,
            tris,
            size_mm: [r * 2.0, r * 2.0, h + 0.04],
            bounds_xy: [-r, r, -r, r],
            aligned: true,
        });
    }

    // 2. 轴向卧式圆柱封装（Axial / DO-41）
    if u.contains("AXIAL") || u.contains("DO-41") {
        let mut verts: Vec<[f32; 3]> = Vec::new();
        let mut tris: Vec<([u32; 3], u32, [f32; 3], u8)> = Vec::new();
        let r = (body_mm[1] * 0.48).clamp(0.9, 3.0);
        let hl = (body_mm[0] * 0.36).clamp(1.8, 6.0);
        let zc = r + 0.25;
        let segs = 12usize;
        let body_col = if u.contains("DO-") { 0x1e293b } else { 0xd97706 };

        // 水平圆柱本体
        let base_idx = verts.len() as u32;
        for i in 0..segs {
            let ang = (i as f32) * std::f32::consts::TAU / (segs as f32);
            let (s, c) = ang.sin_cos();
            verts.push([-hl, r * c, zc + r * s]);
            verts.push([hl, r * c, zc + r * s]);
        }
        for i in 0..segs {
            let next = (i + 1) % segs;
            let l0 = base_idx + (i * 2) as u32;
            let r0 = l0 + 1;
            let l1 = base_idx + (next * 2) as u32;
            let r1 = l1 + 1;
            let mid = ((i as f32) + 0.5) * std::f32::consts::TAU / (segs as f32);
            let (sn, cn) = mid.sin_cos();
            tris.push(([l0, r0, r1], body_col, [0.0, cn, sn], 1));
            tris.push(([l0, r1, l1], body_col, [0.0, cn, sn], 1));
        }
        // 左右银色引线落入焊盘
        for &(px, py) in pad_xys.iter().take(2) {
            let b = verts.len() as u32;
            let lr = 0.28f32;
            verts.extend_from_slice(&[
                [px - lr, py - lr, 0.0], [px + lr, py - lr, 0.0], [px + lr, py + lr, 0.0], [px - lr, py + lr, 0.0],
                [px - lr, py - lr, zc], [px + lr, py - lr, zc], [px + lr, py + lr, zc], [px - lr, py + lr, zc],
            ]);
            for ([i0, i1, i2, i3], n) in [
                ([b, b + 1, b + 5, b + 4], [0.0, -1.0, 0.0]),
                ([b + 1, b + 2, b + 6, b + 5], [1.0, 0.0, 0.0]),
                ([b + 2, b + 3, b + 7, b + 6], [0.0, 1.0, 0.0]),
                ([b + 3, b, b + 4, b + 7], [-1.0, 0.0, 0.0]),
            ] {
                tris.push(([i0, i1, i2], 0xd4d4d8, n, 0));
                tris.push(([i0, i2, i3], 0xd4d4d8, n, 0));
            }
        }
        return Some(Mesh3D {
            verts,
            tris,
            size_mm: [body_mm[0], r * 2.0, zc + r],
            bounds_xy: [-body_mm[0] * 0.5, body_mm[0] * 0.5, -r, r],
            aligned: true,
        });
    }

    // 3. 标准贴片尺寸变体（0201 / 0402 / 0603 / 0805 / 1206 / 1210）：按变体真实尺寸等比缩放原厂 3D 模型并严格居中
    if let Some(m) = base_mesh {
        if u.contains("0201") || u.contains("0402") || u.contains("0603") || u.contains("0805") || u.contains("1206") || u.contains("1210") {
            let sx = (size_3d[0] / m.size_mm[0].max(0.2)).clamp(0.35, 3.5);
            let sy = (size_3d[1] / m.size_mm[1].max(0.2)).clamp(0.35, 3.5);
            let sz = (size_3d[2] / m.size_mm[2].max(0.2)).clamp(0.45, 3.0);
            let scaled_v: Vec<[f32; 3]> = m.verts.iter().map(|&[x, y, z]| [x * sx, y * sy, z * sz]).collect();
            return Some(Mesh3D {
                verts: scaled_v,
                tris: m.tris.clone(),
                size_mm: [m.size_mm[0] * sx, m.size_mm[1] * sy, m.size_mm[2] * sz],
                bounds_xy: [m.bounds_xy[0] * sx, m.bounds_xy[1] * sx, m.bounds_xy[2] * sy, m.bounds_xy[3] * sy],
                aligned: true,
            });
        }
    }
    None
}

/// 根据元件标识在所有根目录下解析对应的 3D `.obj` 文件路径（优先匹配 `components/mcu-3d/*.obj` 与 `components/<comp>/3d/model.obj`）。
pub fn resolve_component_obj_path(roots: &[std::path::PathBuf], component: &str, obj_rel: Option<&str>) -> Option<std::path::PathBuf> {
    let lower = component.to_ascii_lowercase();
    for root in roots {
        if let Some(rel) = obj_rel {
            let p = root.join(rel);
            if p.is_file() {
                return Some(p);
            }
        }
        if lower.starts_with("mcu.") {
            let mcu_dir = root.join("components/mcu-3d");
            let key = if lower.contains("esp32s3") {
                "esp32s3"
            } else if lower.contains("esp32") {
                "esp32"
            } else if lower.contains("ch32v203") {
                "ch32v203"
            } else if lower.contains("stm32f4") || lower.contains("stm32h7") {
                "stm32f407"
            } else if lower.contains("rp2040") {
                "rp2040"
            } else if lower.contains("atmega") || lower.contains("avr") {
                "atmega328p"
            } else {
                "stm32f103"
            };
            let p = mcu_dir.join(format!("{key}.obj"));
            if p.is_file() {
                return Some(p);
            }
        }
        let p = root.join("components").join(component).join("3d/model.obj");
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

/// 预烘焙的单个器件三角面切片（用于 3D 渲染时按器件整体深度先排序、再排内部三角面，彻底杜绝远器件高 tier 穿模遮挡近器件）。
#[derive(Clone, Copy)]
pub struct BakedPart {
    pub center: [f32; 3],
    pub tri_start: usize,
    pub tri_end: usize,
}

/// 预烘焙的整面聚合 3D 单模型（全部器件已变换到板卡世界坐标，旋转缩放零三角函数与零哈希查找开销）。
#[derive(Clone, Default)]
pub struct BakedSideMesh {
    pub verts: Vec<[f32; 3]>,
    pub tris: Vec<([u32; 3], u32, [f32; 3], u8)>,
    pub parts: Vec<BakedPart>,
}

/// 将过大的三角面按中点细分（最长边 > max_edge_mm 时 1 分为 4，最多 2 级），
/// 彻底消除画家算法中“大外框三角面质心深度落后于内部小零件”导致的自穿模（如 USB-C 外壳与轻触开关帽盖）。
#[allow(clippy::too_many_arguments)]
fn push_subdivided_tri(
    verts: &mut Vec<[f32; 3]>,
    tris: &mut Vec<([u32; 3], u32, [f32; 3], u8)>,
    tri: [u32; 3],
    col: u32,
    norm: [f32; 3],
    tier: u8,
    max_edge_mm: f32,
    depth: u8,
) {
    if depth < 2 && verts.len() < 120_000 {
        let a = verts[tri[0] as usize];
        let b = verts[tri[1] as usize];
        let c = verts[tri[2] as usize];
        let d2 = |p: [f32; 3], q: [f32; 3]| {
            let dx = p[0] - q[0];
            let dy = p[1] - q[1];
            let dz = p[2] - q[2];
            dx * dx + dy * dy + dz * dz
        };
        let lim2 = max_edge_mm * max_edge_mm;
        if d2(a, b) > lim2 || d2(b, c) > lim2 || d2(c, a) > lim2 {
            let mid = |p: [f32; 3], q: [f32; 3]| [(p[0] + q[0]) * 0.5, (p[1] + q[1]) * 0.5, (p[2] + q[2]) * 0.5];
            let m01 = verts.len() as u32;
            verts.push(mid(a, b));
            let m12 = verts.len() as u32;
            verts.push(mid(b, c));
            let m20 = verts.len() as u32;
            verts.push(mid(c, a));
            push_subdivided_tri(verts, tris, [tri[0], m01, m20], col, norm, tier, max_edge_mm, depth + 1);
            push_subdivided_tri(verts, tris, [m01, tri[1], m12], col, norm, tier, max_edge_mm, depth + 1);
            push_subdivided_tri(verts, tris, [m20, m12, tri[2]], col, norm, tier, max_edge_mm, depth + 1);
            push_subdivided_tri(verts, tris, [m01, m12, m20], col, norm, tier, max_edge_mm, depth + 1);
            return;
        }
    }
    tris.push((tri, col, norm, tier));
}

/// 整板预烘焙聚合 3D 场景（正面 Top + 背面 Bottom 各合并为一个单模型，大幅提升 200+ 器件板卡帧率）。
#[derive(Clone, Default)]
pub struct BakedBoardMesh3D {
    pub top: BakedSideMesh,
    pub bottom: BakedSideMesh,
    #[allow(dead_code)]
    pub total_tris: usize,
}

/// 将整板所有封装预烘焙聚合为正面/背面两个世界坐标单模型（密集小封装自动启用微贴片 LOD，英雄器件保留完整精模）。
pub fn bake_board_mesh_3d(board: &PcbBoard, mesh_cache: &HashMap<String, Rc<Mesh3D>>) -> BakedBoardMesh3D {
    let mut top = BakedSideMesh::default();
    let mut bottom = BakedSideMesh::default();
    let th = board.thickness_mm;
    let dense_board = board.footprints.len() >= 48;

    let push_world_box = |side_mesh: &mut BakedSideMesh,
                          fp: &PcbFootprint,
                          lx0: f32,
                          lx1: f32,
                          ly0: f32,
                          ly1: f32,
                          lz0: f32,
                          lz1: f32,
                          col: u32,
                          tier: u8,
                          is_bot: bool| {
        let (sr, cr) = fp.rotation_deg.to_radians().sin_cos();
        let b = side_mesh.verts.len() as u32;
        let to_w = |x: f32, y: f32, z: f32| -> [f32; 3] {
            let wx = fp.x + x * cr - y * sr;
            let wy = fp.y + x * sr + y * cr;
            let wz = if is_bot { -th - 0.04 - z } else { 0.04 + z };
            [wx, wy, wz]
        };
        side_mesh.verts.extend_from_slice(&[
            to_w(lx0, ly0, lz0), to_w(lx1, ly0, lz0), to_w(lx1, ly1, lz0), to_w(lx0, ly1, lz0),
            to_w(lx0, ly0, lz1), to_w(lx1, ly0, lz1), to_w(lx1, ly1, lz1), to_w(lx0, ly1, lz1),
        ]);
        let faces: [([u32; 4], [f32; 3]); 6] = [
            ([b + 4, b + 5, b + 6, b + 7], [0.0, 0.0, 1.0]),
            ([b, b + 3, b + 2, b + 1], [0.0, 0.0, -1.0]),
            ([b, b + 1, b + 5, b + 4], [0.0, -1.0, 0.0]),
            ([b + 1, b + 2, b + 6, b + 5], [1.0, 0.0, 0.0]),
            ([b + 2, b + 3, b + 7, b + 6], [0.0, 1.0, 0.0]),
            ([b + 3, b, b + 4, b + 7], [-1.0, 0.0, 0.0]),
        ];
        for ([i0, i1, i2, i3], [nx, ny, nz]) in faces {
            let rnx = nx * cr - ny * sr;
            let rny = nx * sr + ny * cr;
            let rnz = if is_bot { -nz } else { nz };
            if is_bot {
                side_mesh.tris.push(([i0, i2, i1], col, [rnx, rny, rnz], tier));
                side_mesh.tris.push(([i0, i3, i2], col, [rnx, rny, rnz], tier));
            } else {
                side_mesh.tris.push(([i0, i1, i2], col, [rnx, rny, rnz], tier));
                side_mesh.tris.push(([i0, i2, i3], col, [rnx, rny, rnz], tier));
            }
        }
    };

    for fp in &board.footprints {
        let is_bot = fp.side == PcbLayer::Bottom;
        let target = if is_bot { &mut bottom } else { &mut top };
        let tri_start = target.tris.len();
        let c_low = fp.component.to_ascii_lowercase();
        let is_micro_smd = dense_board
            && fp.body_w.max(fp.body_h) <= 2.2
            && fp.pads.len() == 2
            && (c_low.contains("led") || c_low.contains("resistor") || c_low.contains("capacitor"));

        let part_h;
        if is_micro_smd {
            // 密集 0402/0603 微贴片 LOD：三段式高精度实体（左锡帽 + 本体/红色 LED 晶粒 + 右锡帽），单颗仅 36 三角面！
            let hw = fp.body_w * 0.5;
            let hh = fp.body_h * 0.5;
            let h = fp.model_3d.size_mm[2].clamp(0.35, 0.75);
            part_h = h;
            let cap_w = (fp.body_w * 0.24).max(0.18);
            let body_col = if c_low.contains("led") {
                0xef4444
            } else if c_low.contains("capacitor") {
                0xb45309
            } else {
                0x1e293b
            };
            push_world_box(target, fp, -hw, -hw + cap_w, -hh, hh, 0.0, h, 0xd4d4d8, 0, is_bot);
            push_world_box(target, fp, hw - cap_w, hw, -hh, hh, 0.0, h, 0xd4d4d8, 0, is_bot);
            push_world_box(target, fp, -hw + cap_w, hw - cap_w, -hh * 0.94, hh * 0.94, 0.02, h * 0.96, body_col, 0, is_bot);
            if c_low.contains("led") {
                // 0402 红色 LED 顶部发光透镜
                push_world_box(target, fp, -hw * 0.36, hw * 0.36, -hh * 0.65, hh * 0.65, h * 0.96, h + 0.18, 0xf87171, 1, is_bot);
            }
        } else if let Some(mesh) = mesh_cache.get(&fp.footprint).or_else(|| mesh_cache.get(&fp.component)) {
            let (sr, cr) = fp.rotation_deg.to_radians().sin_cos();
            let (sx, sy, sz) = if mesh.aligned {
                (1.0f32, 1.0f32, 1.0f32)
            } else {
                let rx = fp.body_w / mesh.size_mm[0].max(0.2);
                let ry = fp.body_h / mesh.size_mm[1].max(0.2);
                if (0.55..=1.65).contains(&rx) && (0.55..=1.65).contains(&ry) {
                    (1.0, 1.0, 1.0)
                } else {
                    let u = rx.min(ry).clamp(0.45, 2.2);
                    (u, u, u.clamp(0.65, 1.6))
                }
            };
            part_h = (mesh.size_mm[2] * sz).max(0.5);
            let v_off = target.verts.len() as u32;
            target.verts.reserve(mesh.verts.len());
            for &[vx, vy, vz] in &mesh.verts {
                let lx0 = vx * sx;
                let ly0 = vy * sy;
                let wx = fp.x + lx0 * cr - ly0 * sr;
                let wy = fp.y + lx0 * sr + ly0 * cr;
                let wz = if is_bot { -th - 0.04 - vz * sz } else { 0.04 + vz * sz };
                target.verts.push([wx, wy, wz]);
            }
            target.tris.reserve(mesh.tris.len());
            for &([i0, i1, i2], col, [nx, ny, nz], tier) in &mesh.tris {
                let rnx = nx * cr - ny * sr;
                let rny = nx * sr + ny * cr;
                let rnz = if is_bot { -nz } else { nz };
                let tri = if is_bot {
                    [v_off + i0, v_off + i2, v_off + i1]
                } else {
                    [v_off + i0, v_off + i1, v_off + i2]
                };
                target.tris.push((tri, col, [rnx, rny, rnz], tier));
            }
        } else {
            let [sw, sd, sh] = fp.model_3d.size_mm;
            part_h = sh.max(0.45);
            push_world_box(target, fp, -sw * 0.5, sw * 0.5, -sd * 0.5, sd * 0.5, 0.04, 0.04 + part_h, fp.model_3d.color_rgb, 0, is_bot);
        }
        let tri_end = target.tris.len();
        if tri_end > tri_start {
            let cz = if is_bot { -th - 0.04 - part_h * 0.5 } else { 0.04 + part_h * 0.5 };
            target.parts.push(BakedPart { center: [fp.x, fp.y, cz], tri_start, tri_end });
        }
    }

    let total_tris = top.tris.len() + bottom.tris.len();
    BakedBoardMesh3D { top, bottom, total_tris }
}

/// PCB 2D 与 3D 视图共享状态。
pub struct PcbViewState {
    pub board: PcbBoard,
    pub zoom: f32,
    pub pan: (f32, f32),
    pub show_top: bool,
    pub show_inner1: bool,
    pub show_inner2: bool,
    pub show_bottom: bool,
    pub show_silk: bool,
    pub show_ratsnest: bool,
    /// 单层独显模式（Altium/嘉立创 Shift+S：高亮当前激活铜层，其余铜层降暗至 10% 透明度）
    pub solo_layer: bool,
    /// 2D 背面翻转视角（KiCad Shift+F：水平镜像翻转板卡，正面直视 B.Cu 底层布局布线）
    pub flip_view: bool,
    /// 交互式板框外形编辑模式（显示所有顶点手柄 + 边中点 `+` 加点手柄 + 右键删点）
    pub outline_edit_mode: bool,
    /// 手绘板内镂空槽模式（在画布上左键拖拽直接开矩形槽）
    pub cutout_draw_mode: bool,
    pub cutout_drag: Option<((f32, f32), (f32, f32))>,
    pub dragging_cutout: Option<(usize, (f32, f32))>,
    pub selected_fp: Option<usize>,
    pub selected_fps: Vec<usize>,
    pub selected_track: Option<usize>,
    pub dragging_fp: Option<(usize, (f32, f32))>,
    pub box_select: Option<((f32, f32), (f32, f32))>,
    pub highlighted_net: Option<String>,
    pub measure_mode: bool,
    pub measure_pts: Option<((f32, f32), (f32, f32))>,
    pub dragging_vertex: Option<usize>,
    pub resizing_board: bool,
    pub panning: Option<(f32, f32)>,
    pub bounds: Rc<Cell<(f32, f32, f32, f32)>>,
    pub drc_issues: Vec<PcbDrcIssue>,
    // 交互式布线、栅格吸附与 PCB 撤销/重做栈
    pub active_layer: PcbLayer,
    pub routing_mode: bool,
    /// 45° 斜角自动拐角走线（Shift+W 切换 45° / 自由直连）
    pub route_45: bool,
    /// 推挤布线模式（拖拽走线拐点时自动推开邻近异网走线以维持安全间距）
    pub push_shove: bool,
    pub active_trace: Option<(String, Vec<(f32, f32)>)>,
    pub dragging_track_vtx: Option<(usize, usize)>,
    pub dragging_silk: Option<(usize, (f32, f32))>,
    pub hover_mm: Option<(f32, f32)>,
    pub grid_mm: f32,
    pub undo_stack: Vec<PcbBoard>,
    pub redo_stack: Vec<PcbBoard>,
    // 3D 视图参数（pitch: 0 = 正面俯视, π/2 = 侧视, π = 背面仰视，支持 360° 自由翻转）
    pub yaw: f32,
    pub pitch: f32,
    pub zoom_3d: f32,
    pub solder_mask: u32,
    /// 3D 透明透视基板模式（X 键：半透明基板直接透视内层走线与贯穿式过孔铜柱）
    pub xray_3d: bool,
    /// 3D 剖切截面滑块（0.15..=1.0，沿 X 轴实时切开 PCB 与器件内部结构）
    pub slice_3d: f32,
    /// 最近一次 Git 变更对比摘要（原理图 / PCB 与 HEAD 对比）
    pub git_diff_summary: Option<String>,
    pub orbit_drag: Option<(f32, f32)>,
    /// 已解析缓存的 3D 矢量网格（按 component 键索引，避免每帧重复读盘）。
    pub mesh_cache: Rc<HashMap<String, Rc<Mesh3D>>>,
    /// 整板预烘焙聚合 3D 单模型（仅在布局/封装变更时重建，旋转缩放零开销）。
    pub baked_3d: Rc<BakedBoardMesh3D>,
}

impl Default for PcbViewState {
    fn default() -> Self {
        Self {
            board: PcbBoard::new("zhul-board", 100.0, 80.0),
            zoom: 6.0,
            pan: (48.0, 40.0),
            show_top: true,
            show_inner1: true,
            show_inner2: true,
            show_bottom: true,
            show_silk: true,
            show_ratsnest: true,
            solo_layer: false,
            flip_view: false,
            outline_edit_mode: false,
            cutout_draw_mode: false,
            cutout_drag: None,
            dragging_cutout: None,
            selected_fp: None,
            selected_fps: Vec::new(),
            selected_track: None,
            dragging_fp: None,
            box_select: None,
            highlighted_net: None,
            measure_mode: false,
            measure_pts: None,
            dragging_vertex: None,
            resizing_board: false,
            panning: None,
            bounds: Rc::new(Cell::new((0.0, 0.0, 800.0, 600.0))),
            drc_issues: Vec::new(),
            active_layer: PcbLayer::Top,
            routing_mode: false,
            route_45: true,
            push_shove: true,
            active_trace: None,
            dragging_track_vtx: None,
            dragging_silk: None,
            hover_mm: None,
            grid_mm: 0.5,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            yaw: -0.55,
            pitch: 0.72,
            zoom_3d: 4.8,
            solder_mask: 0x14532d, // 经典嘉立创绿油
            xray_3d: false,
            slice_3d: 1.0,
            git_diff_summary: None,
            orbit_drag: None,
            mesh_cache: Rc::new(HashMap::new()),
            baked_3d: Rc::new(BakedBoardMesh3D::default()),
        }
    }
}

fn parse_hex_color(s: &str, fallback: u32) -> u32 {
    let trimmed = s.trim().trim_start_matches('#');
    u32::from_str_radix(trimmed, 16).unwrap_or(fallback)
}

fn parse_pad_layer(s: &str) -> PadLayer {
    match s.to_ascii_lowercase().as_str() {
        "bottom" | "b.cu" => PadLayer::Bottom,
        "through" | "tht" => PadLayer::Through,
        _ => PadLayer::Top,
    }
}

impl Editor {
    /// 重新烘焙整板 3D 聚合单模型（仅在同步/排版/旋转/翻面/换封装后调用一次）。
    pub(crate) fn rebake_pcb_3d(&mut self) {
        self.pcb.baked_3d = Rc::new(bake_board_mesh_3d(&self.pcb.board, &self.pcb.mesh_cache));
    }

    /// 按需加载并缓存单个器件的真实 3D 矢量 OBJ 网格（供器件库 3D 预览与 3D 视图共享）。
    pub(crate) fn ensure_mesh_cached(&mut self, comp_dir: &str, obj_rel: Option<&str>, fallback_rgb: u32) {
        if self.pcb.mesh_cache.contains_key(comp_dir) {
            return;
        }
        if let Some(p) = resolve_component_obj_path(std::slice::from_ref(&self.roots), comp_dir, obj_rel) {
            if let Some(mesh) = load_obj_mesh(&p, fallback_rgb) {
                let mut cache = (*self.pcb.mesh_cache).clone();
                cache.insert(comp_dir.to_string(), Rc::new(mesh));
                self.pcb.mesh_cache = Rc::new(cache);
            }
        }
    }

    /// 从当前原理图（自动展平层级子图 + 合并所有多页原理图）同步生成 PCB 板卡封装与飞线。
    pub(crate) fn sync_pcb_from_schematic(&mut self, cx: &mut Context<Self>) {
        let base = self.scene_path.parent().unwrap_or_else(|| std::path::Path::new("."));
        let mut flat = crate::model::sheet::flatten_hierarchy(&self.scene, base).unwrap_or_else(|_| self.scene.clone());
        // 合并多页原理图（extra_pages）中的全部元件，保证分页原理图（如第 2 页 256 颗 LED）完整同步到同一块 PCB
        for pg in &self.scene.extra_pages {
            flat.elements.extend(pg.elements.iter().cloned());
        }

        let name = self
            .scene_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("zhul-board")
            .to_string();

        // 判断是否为同一工程的增量同步（ECO）：保留现有板框尺寸/异形/定位孔/叠层/走线/已摆好的器件坐标与翻面状态！
        let is_incremental = !self.pcb.board.footprints.is_empty() && self.pcb.board.name == name;
        let existing_by_ref: HashMap<String, PcbFootprint> = if is_incremental {
            self.pcb_push_undo();
            self.pcb.board.footprints.iter().map(|f| (f.refdes.clone(), f.clone())).collect()
        } else {
            HashMap::new()
        };

        // 保留用户已设置的板卡尺寸、外形、安装孔、层数、内电层、材质、工艺与规则
        let prev_layers = self.pcb.board.layer_count;
        let prev_mat = self.pcb.board.material;
        let prev_finish = self.pcb.board.finish;
        let prev_th = self.pcb.board.thickness_mm;
        let prev_rules = self.pcb.board.rules.clone();
        let prev_shape = self.pcb.board.shape;
        let prev_corner_r = self.pcb.board.corner_radius_mm;
        let prev_mh = self.pcb.board.mounting_holes;
        let prev_mh_drill = self.pcb.board.mounting_hole_drill_mm;
        let prev_in1 = self.pcb.board.inner1_plane_net.clone();
        let prev_in2 = self.pcb.board.inner2_plane_net.clone();
        let prev_tracks = if is_incremental { self.pcb.board.tracks.clone() } else { Vec::new() };
        let prev_vias = if is_incremental { self.pcb.board.vias.clone() } else { Vec::new() };
        let prev_stats = if is_incremental { self.pcb.board.last_route_stats.clone() } else { None };

        let (mut min_x, mut min_y, mut max_x, mut max_y) = (f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY);
        for el in &flat.elements {
            min_x = min_x.min(el.x);
            min_y = min_y.min(el.y);
            max_x = max_x.max(el.x);
            max_y = max_y.max(el.y);
        }
        let span_x = (max_x - min_x).max(1.0);
        let span_y = (max_y - min_y).max(1.0);
        let count = flat.elements.len().max(1);
        let board_w = if is_incremental {
            self.pcb.board.width_mm
        } else {
            (60.0 + (count as f32).sqrt() * 24.0).clamp(80.0, 200.0)
        };
        let board_h = if is_incremental {
            self.pcb.board.height_mm
        } else {
            (50.0 + (count as f32).sqrt() * 18.0).clamp(64.0, 150.0)
        };
        let margin = 12.0;

        let mut board = PcbBoard::new(name, board_w, board_h);
        board.layer_count = prev_layers;
        board.material = prev_mat;
        board.finish = prev_finish;
        board.thickness_mm = prev_th;
        board.rules = prev_rules;
        board.shape = prev_shape;
        board.corner_radius_mm = prev_corner_r;
        board.mounting_holes = prev_mh;
        board.mounting_hole_drill_mm = prev_mh_drill;
        board.inner1_plane_net = prev_in1;
        board.inner2_plane_net = prev_in2;
        board.tracks = prev_tracks;
        board.vias = prev_vias;
        board.last_route_stats = prev_stats;
        let mut added_cnt = 0usize;

        for (idx, el) in flat.elements.iter().enumerate() {
            let pkg = self.lib.get(&el.component);
            let desired_fp = el.footprint.as_deref().unwrap_or("").trim();
            let ordered_pins: Vec<(String, String)> = el
                .pins
                .iter()
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();

            // 嘉立创 / KiCad 封装映射策略：
            // 1. 用户显式指定了标准接插件（如 FPC-24P-0.5mm / PinHeader_1x8 / KF301-2P）
            // 2. 板外模组（OV2640 / RC522 / Keypad-4x4 / Speaker / Solenoid-Lock / DC-Source）自动映射为真实板载接插件（绝不放黑砖块！）
            let forced_conn = ConnectorKind::detect_from_name(desired_fp)
                .or_else(|| ConnectorKind::recommend_for_component(&el.component, ordered_pins.len()));

            let (fp_name, body_w, body_h, mut pads, model_3d) = if let Some(kind) = forced_conn {
                let (fn_name, b_mm, sz3, c_pads) = build_connector_footprint(kind, &ordered_pins);
                (
                    fn_name,
                    b_mm[0],
                    b_mm[1],
                    c_pads,
                    Model3DSpec {
                        shape: "connector".into(),
                        size_mm: sz3,
                        color_rgb: 0x1e2430,
                        obj_rel_path: None,
                    },
                )
            } else if let Some((p, pcb_spec)) = pkg.and_then(|p| p.pcb.as_ref().map(|spec| (p, spec))) {
                let color_rgb = p
                    .model_3d
                    .as_ref()
                    .map(|m| parse_hex_color(&m.color, 0x1e293b))
                    .unwrap_or(0x1e293b);
                let shape = p
                    .model_3d
                    .as_ref()
                    .map(|m| m.shape.clone())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| "ic_soic".into());
                let obj_rel = p.model_3d.as_ref().map(|m| m.file.clone()).filter(|s| !s.is_empty());

                if let Some(var) = pcb_spec
                    .variants
                    .iter()
                    .find(|v| !desired_fp.is_empty() && v.footprint.eq_ignore_ascii_case(desired_fp))
                {
                    let pads: Vec<PcbPad> = var
                        .pads
                        .iter()
                        .map(|pd| PcbPad {
                            pin: pd.pin.clone(),
                            net: el.pins.get(&pd.pin).cloned().unwrap_or_default(),
                            x: pd.x,
                            y: pd.y,
                            w: pd.w.max(0.5),
                            h: pd.h.max(0.5),
                            layer: parse_pad_layer(&pd.layer),
                            drill_mm: pd.drill,
                            slot_len_mm: pd.slot_len,
                        })
                        .collect();
                    let bw = var.body_mm[0].max(1.0);
                    let bh = var.body_mm[1].max(0.5);
                    let sz3 = var.size_3d_mm.unwrap_or([bw, bh, 1.2]);
                    (
                        var.footprint.clone(),
                        bw,
                        bh,
                        pads,
                        Model3DSpec { shape, size_mm: sz3, color_rgb, obj_rel_path: obj_rel },
                    )
                } else {
                    let pads: Vec<PcbPad> = pcb_spec
                        .pads
                        .iter()
                        .map(|pd| PcbPad {
                            pin: pd.pin.clone(),
                            net: el.pins.get(&pd.pin).cloned().unwrap_or_default(),
                            x: pd.x,
                            y: pd.y,
                            w: pd.w.max(0.5),
                            h: pd.h.max(0.5),
                            layer: parse_pad_layer(&pd.layer),
                            drill_mm: pd.drill,
                            slot_len_mm: pd.slot_len,
                        })
                        .collect();
                    let bw = pcb_spec.body_mm[0].max(1.0);
                    let bh = pcb_spec.body_mm[1].max(0.5);
                    let sz3 = p.model_3d.as_ref().map(|m| m.size_mm).unwrap_or([bw, bh, 1.4]);
                    let fp_label = if desired_fp.is_empty() {
                        pcb_spec.footprint.clone()
                    } else {
                        desired_fp.to_string()
                    };
                    (
                        fp_label,
                        bw,
                        bh,
                        pads,
                        Model3DSpec { shape, size_mm: sz3, color_rgb, obj_rel_path: obj_rel },
                    )
                }
            } else if let Some((fp_real, bw, bh, mcu_pads, sz3)) =
                load_mcu_real_footprint(&self.roots, &el.component, &el.pins)
            {
                let fp_label = if desired_fp.is_empty() { fp_real } else { desired_fp.to_string() };
                (
                    fp_label,
                    bw,
                    bh,
                    mcu_pads,
                    Model3DSpec {
                        shape: "ic_module".into(),
                        size_mm: sz3,
                        color_rgb: if el.component.contains("esp32") { 0x94a3b8 } else { 0x0f172a },
                        obj_rel_path: None,
                    },
                )
            } else {
                let pin_keys: Vec<String> = el.pins.keys().cloned().collect();
                let n = pin_keys.len().max(4);
                let half = (n + 1) / 2;
                let pitch = 1.27f32;
                let bw = 18.0f32.max(if el.component.contains("esp32") { 18.0 } else { 10.0 });
                let bh = (half as f32 * pitch + 4.0).clamp(10.0, 32.0);
                let mut mcu_pads = Vec::with_capacity(pin_keys.len());
                for (i, pin_id) in pin_keys.iter().enumerate() {
                    let (px, py) = if i < half {
                        (-bw * 0.5 - 0.6, -((half as f32 - 1.0) * pitch * 0.5) + i as f32 * pitch)
                    } else {
                        let j = i - half;
                        let rem = (n - half).max(1);
                        (bw * 0.5 + 0.6, -((rem as f32 - 1.0) * pitch * 0.5) + j as f32 * pitch)
                    };
                    mcu_pads.push(PcbPad {
                        pin: pin_id.clone(),
                        net: el.pins.get(pin_id).cloned().unwrap_or_default(),
                        x: px,
                        y: py,
                        w: 1.2,
                        h: 0.75,
                        layer: PadLayer::Top,
                        drill_mm: 0.0,
                        slot_len_mm: 0.0,
                    });
                }
                let fp_label = if !desired_fp.is_empty() {
                    desired_fp.to_string()
                } else if el.component.contains("esp32s3") {
                    "ESP32-S3-WROOM-1".into()
                } else {
                    format!("LQFP-{n}")
                };
                (
                    fp_label,
                    bw,
                    bh,
                    mcu_pads,
                    Model3DSpec {
                        shape: "ic_module".into(),
                        size_mm: [bw, bh, 3.2],
                        color_rgb: if el.component.contains("esp32") { 0x94a3b8 } else { 0x0f172a },
                        obj_rel_path: None,
                    },
                )
            };

            if pads.is_empty() {
                for (pi, (pin_id, net_name)) in el.pins.iter().enumerate() {
                    pads.push(PcbPad {
                        pin: pin_id.clone(),
                        net: net_name.clone(),
                        x: -2.0 + (pi as f32) * 2.54,
                        y: 0.0,
                        w: 1.4,
                        h: 1.4,
                        layer: PadLayer::Through,
                        drill_mm: 0.8,
                        slot_len_mm: 0.0,
                    });
                }
            }

            let mut px = margin + ((el.x - min_x) / span_x) * (board_w - 2.0 * margin);
            let mut py = margin + ((el.y - min_y) / span_y) * (board_h - 2.0 * margin);
            px = px.clamp(margin + body_w * 0.5, (board_w - margin - body_w * 0.5).max(margin));
            py = py.clamp(margin + body_h * 0.5, (board_h - margin - body_h * 0.5).max(margin));
            // 严格外包框防重叠避让（避免如 D6 与 K1 焊盘重叠导致 0.00mm DRC 报错）
            let overlaps = |x: f32, y: f32, fps: &[PcbFootprint]| -> bool {
                fps.iter().any(|o| {
                    (x - o.x).abs() < (body_w + o.body_w) * 0.5 + 2.0
                        && (y - o.y).abs() < (body_h + o.body_h) * 0.5 + 2.0
                })
            };
            if overlaps(px, py, &board.footprints) {
                let mut found = false;
                'spiral: for ring in 1..=14 {
                    let r = ring as f32 * 3.5;
                    for dir in 0..8 {
                        let ang = (dir as f32) * std::f32::consts::FRAC_PI_4;
                        let cx_try = (px + ang.cos() * r)
                            .clamp(margin + body_w * 0.5, (board_w - margin - body_w * 0.5).max(margin));
                        let cy_try = (py + ang.sin() * r)
                            .clamp(margin + body_h * 0.5, (board_h - margin - body_h * 0.5).max(margin));
                        if !overlaps(cx_try, cy_try, &board.footprints) {
                            px = cx_try;
                            py = cy_try;
                            found = true;
                            break 'spiral;
                        }
                    }
                }
                if !found {
                    px = (px + (idx as f32 % 4.0) * 6.0).min(board_w - margin - body_w * 0.5);
                    py = (py + ((idx / 4) as f32 % 4.0) * 6.0).min(board_h - margin - body_h * 0.5);
                }
            }

            // 增量 ECO：若该位号已存在于当前 PCB 且未更换封装，则完整保留其坐标/旋转/正背面/焊盘，仅同步网络名与 LCSC！
            if let Some(prev_fp) = existing_by_ref.get(&el.id) {
                let fp_unchanged = prev_fp.component == el.component
                    && (desired_fp.is_empty() || prev_fp.footprint.eq_ignore_ascii_case(desired_fp));
                if fp_unchanged {
                    let mut kept = prev_fp.clone();
                    kept.lcsc = el.lcsc.clone().unwrap_or_else(|| kept.lcsc.clone());
                    for pad in &mut kept.pads {
                        if let Some(net) = el.pins.get(&pad.pin) {
                            pad.net = net.clone();
                        }
                    }
                    board.footprints.push(kept);
                    continue;
                }
            }
            added_cnt += 1;

            // 保持原坐标（若同位号仅更换封装）或螺旋防重叠放置新器件
            let (mut final_x, mut final_y, final_rot, final_side) = if let Some(prev_fp) = existing_by_ref.get(&el.id) {
                (prev_fp.x, prev_fp.y, prev_fp.rotation_deg, prev_fp.side)
            } else {
                ((px * 2.0).round() * 0.5, (py * 2.0).round() * 0.5, el.rotation as f32, PcbLayer::Top)
            };
            if final_side == PcbLayer::Bottom {
                for pad in &mut pads {
                    pad.layer = match pad.layer {
                        PadLayer::Top => PadLayer::Bottom,
                        PadLayer::Bottom => PadLayer::Top,
                        PadLayer::Through => PadLayer::Through,
                    };
                }
            }
            final_x = final_x.clamp(2.0, (board_w - 2.0).max(2.0));
            final_y = final_y.clamp(2.0, (board_h - 2.0).max(2.0));

            board.footprints.push(PcbFootprint {
                refdes: el.id.clone(),
                component: el.component.clone(),
                footprint: fp_name,
                lcsc: el.lcsc.clone().unwrap_or_default(),
                x: final_x,
                y: final_y,
                rotation_deg: final_rot,
                side: final_side,
                body_w,
                body_h,
                pads,
                model_3d,
            });
        }

        // 首次从原理图转 PCB 时，自动执行一次嘉立创模块化紧凑排版（避免满屏散落）；增量 ECO 同步绝不破坏用户现有布局与走线！
        if !is_incremental && !board.footprints.is_empty() {
            let led_cnt = board.footprints.iter().filter(|f| f.component.eq_ignore_ascii_case("led")).count();
            if led_cnt >= 64 {
                // 32×8 提示符徽章类高密度点阵板：自动配置 96.5×49.5mm 四层板（L1 信号 / In1 GND / In2 5V / L4 信号）
                board.width_mm = 96.5;
                board.height_mm = 49.5;
                board.layer_count = 4;
                board.inner1_plane_net = Some("GND".into());
                board.inner2_plane_net = Some("5V".into());
                board.rules.track_width_mm = 0.15;
                board.rules.power_track_width_mm = 0.30;
                board.rules.clearance_mm = 0.12;
                board.rules.via_outer_mm = 0.45;
                board.rules.via_drill_mm = 0.20;
                zs_pcb::autoplace::autoplace(&mut board, false);
            } else {
                zs_pcb::autoplace::autoplace(&mut board, true);
            }
        } else {
            board.rebuild_ratsnest();
        }
        let fp_cnt = board.footprints.len();
        let rat_cnt = board.ratsnest.len();
        // 预加载所有已出现元器件的真实 3D 矢量模型并缓存（标准接插件与圆柱/尺寸变体按 footprint 精确生成）
        let mut cache = (*self.pcb.mesh_cache).clone();
        for fp in &board.footprints {
            if let Some(kind) = ConnectorKind::detect_from_name(&fp.footprint) {
                let mesh = build_connector_mesh_3d(kind, [fp.body_w, fp.body_h], &fp.pads);
                cache.insert(fp.footprint.clone(), Rc::new(mesh));
            } else {
                if !cache.contains_key(&fp.component) {
                    if let Some(p) = resolve_component_obj_path(
                        std::slice::from_ref(&self.roots),
                        &fp.component,
                        fp.model_3d.obj_rel_path.as_deref(),
                    ) {
                        if let Some(mesh) = load_obj_mesh(&p, fp.model_3d.color_rgb) {
                            cache.insert(fp.component.clone(), Rc::new(mesh));
                        }
                    }
                }
                if !cache.contains_key(&fp.footprint) {
                    let pad_xys: Vec<(f32, f32)> = fp.pads.iter().map(|p| (p.x, p.y)).collect();
                    let base = cache.get(&fp.component).map(|m| m.as_ref());
                    if let Some(vm) = build_variant_mesh_3d(&fp.footprint, [fp.body_w, fp.body_h], fp.model_3d.size_mm, &pad_xys, base) {
                        cache.insert(fp.footprint.clone(), Rc::new(vm));
                    }
                }
            }
        }
        self.pcb.mesh_cache = Rc::new(cache);
        let removed_cnt = if is_incremental {
            existing_by_ref.len().saturating_sub(board.footprints.len().saturating_sub(added_cnt))
        } else {
            0
        };
        self.pcb.board = board;
        self.rebake_pcb_3d();
        self.pcb.drc_issues = self.pcb.board.check_drc();
        self.pcb.selected_fp = None;
        self.pcb.selected_track = None;
        let msg = if is_incremental {
            if added_cnt == 0 && removed_cnt == 0 {
                format!("{} ({fp_cnt} {}, {rat_cnt} {})", self.t("已增量同步（保留现有布局与走线）"), self.t("封装"), self.t("飞线"))
            } else {
                format!("{} (+{added_cnt} / -{removed_cnt}, {rat_cnt} {})", self.t("已增量同步原理图"), self.t("飞线"))
            }
        } else {
            format!("{} ({fp_cnt} {}, {rat_cnt} {})", self.t("已同步原理图到 PCB"), self.t("封装"), self.t("飞线"))
        };
        self.status = msg.clone();
        self.show_toast(msg, t::OK(), cx);
        cx.notify();
    }

    /// KiCad / 嘉立创模式：为当前选中的 PCB 封装一键指派/替换板载标准接插件（排针 / 排母 / 双排针 / FPC 软排线 / JST-PH / 接线端子），实时同步 2D 焊盘与 3D 矢量模型。
    pub(crate) fn assign_connector_to_selected(&mut self, kind: ConnectorKind, cx: &mut Context<Self>) {
        let Some(idx) = self.pcb.selected_fp else { return };
        let Some(fp) = self.pcb.board.footprints.get_mut(idx) else { return };
        let sig_pins: Vec<(String, String)> = fp
            .pads
            .iter()
            .filter(|p| !p.pin.starts_with("MP") && !p.pin.starts_with("EP_"))
            .map(|p| (p.pin.clone(), p.net.clone()))
            .collect();
        let (fn_name, b_mm, sz3, new_pads) = build_connector_footprint(kind, &sig_pins);
        let refdes = fp.refdes.clone();
        fp.footprint = fn_name.clone();
        fp.body_w = b_mm[0];
        fp.body_h = b_mm[1];
        fp.pads = new_pads.clone();
        fp.model_3d.size_mm = sz3;
        fp.model_3d.shape = "connector".into();
        // 同步回原理图元件的 footprint 字段，保证后续再次同步不丢失
        if let Some(el) = self.scene.elements.iter_mut().find(|e| e.id == refdes) {
            el.footprint = Some(fn_name.clone());
        }
        let mesh = build_connector_mesh_3d(kind, b_mm, &new_pads);
        let mut cache = (*self.pcb.mesh_cache).clone();
        cache.insert(fn_name.clone(), Rc::new(mesh));
        self.pcb.mesh_cache = Rc::new(cache);
        self.pcb.board.rebuild_ratsnest();
        self.rebake_pcb_3d();
        self.pcb.drc_issues = self.pcb.board.check_drc();
        self.show_toast(format!("{refdes} → {fn_name}"), t::OK(), cx);
        cx.notify();
    }

    /// 保存当前 PCB 快照至撤销栈（最多保留 40 步）。
    pub(crate) fn pcb_push_undo(&mut self) {
        if self.pcb.undo_stack.len() >= 40 {
            self.pcb.undo_stack.remove(0);
        }
        self.pcb.undo_stack.push(self.pcb.board.clone());
        self.pcb.redo_stack.clear();
    }

    /// PCB 撤销（`Cmd+Z`）。
    pub(crate) fn pcb_undo(&mut self, cx: &mut Context<Self>) {
        if let Some(prev) = self.pcb.undo_stack.pop() {
            self.pcb.redo_stack.push(self.pcb.board.clone());
            self.pcb.board = prev;
            self.pcb.active_trace = None;
            self.pcb.selected_track = None;
            self.rebake_pcb_3d();
            self.pcb.drc_issues = self.pcb.board.check_drc();
            self.show_toast(self.t("已撤销 PCB 操作"), t::ACCENT(), cx);
            cx.notify();
        }
    }

    /// PCB 重做（`Cmd+Shift+Z`）。
    pub(crate) fn pcb_redo(&mut self, cx: &mut Context<Self>) {
        if let Some(next) = self.pcb.redo_stack.pop() {
            self.pcb.undo_stack.push(self.pcb.board.clone());
            self.pcb.board = next;
            self.pcb.active_trace = None;
            self.pcb.selected_track = None;
            self.rebake_pcb_3d();
            self.pcb.drc_issues = self.pcb.board.check_drc();
            self.show_toast(self.t("已重做 PCB 操作"), t::ACCENT(), cx);
            cx.notify();
        }
    }

    /// 居中并自适应缩放整块 PCB 到视口（快捷键 `0` 或未选中封装时按 `F`）。
    pub(crate) fn pcb_fit_view(&mut self, cx: &mut Context<Self>) {
        let (_, _, vw, vh) = self.pcb.bounds.get();
        let w = vw.max(320.0);
        let h = vh.max(240.0);
        let bw = self.pcb.board.width_mm.max(10.0);
        let bh = self.pcb.board.height_mm.max(10.0);
        let z = ((w - 80.0) / bw).min((h - 80.0) / bh).clamp(1.2, 24.0);
        self.pcb.zoom = z;
        self.pcb.pan = ((w - bw * z) * 0.5, (h - bh * z) * 0.5);
        cx.notify();
    }

    /// 使用方向键微调选中封装位置（`Shift` 为 5 倍步进）。
    pub(crate) fn pcb_nudge_selected(&mut self, dx: f32, dy: f32, cx: &mut Context<Self>) {
        if let Some(idx) = self.pcb.selected_fp {
            if idx < self.pcb.board.footprints.len() {
                self.pcb_push_undo();
                let bw = self.pcb.board.width_mm;
                let bh = self.pcb.board.height_mm;
                let fp = &mut self.pcb.board.footprints[idx];
                fp.x = (fp.x + dx).clamp(1.0, (bw - 1.0).max(1.0));
                fp.y = (fp.y + dy).clamp(1.0, (bh - 1.0).max(1.0));
                self.pcb.board.rebuild_ratsnest();
                self.rebake_pcb_3d();
                self.pcb.drc_issues = self.pcb.board.check_drc();
                cx.notify();
            }
        }
    }

    /// 删除当前选中的 PCB 走线（快捷键 `Delete` / `Backspace`）。
    pub(crate) fn pcb_delete_selected(&mut self, cx: &mut Context<Self>) {
        if let Some(ti) = self.pcb.selected_track.take() {
            if ti < self.pcb.board.tracks.len() {
                self.pcb_push_undo();
                self.pcb.board.tracks.remove(ti);
                self.pcb.board.rebuild_ratsnest();
                self.pcb.drc_issues = self.pcb.board.check_drc();
                self.show_toast(self.t("已删除选中走线"), t::ACCENT(), cx);
                cx.notify();
            }
        }
    }

    /// 切换手动走线模式（快捷键 `W`）。
    pub(crate) fn pcb_toggle_route_mode(&mut self, cx: &mut Context<Self>) {
        if self.pcb.routing_mode {
            self.pcb_commit_active_trace(cx);
            self.pcb.routing_mode = false;
            self.show_toast(self.t("已退出手动走线"), t::TEXT2(), cx);
        } else {
            self.pcb.routing_mode = true;
            self.pcb.selected_fp = None;
            self.pcb.selected_track = None;
            self.show_toast(self.t("手动走线：左键落点 · V 过孔换层 · 右键/Esc 结束"), t::ACCENT(), cx);
        }
        cx.notify();
    }

    /// 提交当前正在绘制的手动走线到 PCB 板卡。
    pub(crate) fn pcb_commit_active_trace(&mut self, cx: &mut Context<Self>) {
        if let Some((net, pts)) = self.pcb.active_trace.take() {
            if pts.len() >= 2 {
                self.pcb_push_undo();
                let is_pwr = {
                    let u = net.to_ascii_uppercase();
                    u == "GND" || u == "5V" || u == "V5" || u == "3V3" || u == "V33" || u == "VCC"
                };
                let width_mm = if is_pwr {
                    self.pcb.board.rules.power_track_width_mm
                } else {
                    self.pcb.board.rules.track_width_mm
                };
                self.pcb.board.tracks.push(zs_pcb::PcbTrack {
                    net,
                    layer: self.pcb.active_layer,
                    width_mm,
                    points: pts,
                });
                self.pcb.board.rebuild_ratsnest();
                self.pcb.drc_issues = self.pcb.board.check_drc();
            }
            cx.notify();
        }
    }

    /// 在当前布线末端打过孔并切换走线层（`F.Cu` ↔ `B.Cu`，快捷键 `V`）。
    pub(crate) fn pcb_drop_via_and_flip_layer(&mut self, cx: &mut Context<Self>) {
        let next_layer = if self.pcb.active_layer == PcbLayer::Top {
            PcbLayer::Bottom
        } else {
            PcbLayer::Top
        };
        if let Some((net, pts)) = self.pcb.active_trace.clone() {
            if let Some(&last_pt) = pts.last() {
                self.pcb_commit_active_trace(cx);
                self.pcb_push_undo();
                self.pcb.board.vias.push(zs_pcb::PcbVia {
                    net: net.clone(),
                    x: last_pt.0,
                    y: last_pt.1,
                    outer_mm: self.pcb.board.rules.via_outer_mm,
                    drill_mm: self.pcb.board.rules.via_drill_mm,
                });
                self.pcb.active_layer = next_layer;
                self.pcb.active_trace = Some((net, vec![last_pt]));
                self.show_toast(format!("Via → {}", next_layer.name()), t::ACCENT(), cx);
                cx.notify();
                return;
            }
        }
        self.pcb.active_layer = next_layer;
        self.show_toast(format!("{} {}", self.t("当前走线层"), next_layer.name()), t::ACCENT(), cx);
        cx.notify();
    }

    /// 循环切换 PCB 栅格吸附步进（0.25mm → 0.5mm → 1.0mm，快捷键 `G`）。
    pub(crate) fn pcb_cycle_grid(&mut self, cx: &mut Context<Self>) {
        self.pcb.grid_mm = if self.pcb.grid_mm < 0.4 {
            0.5
        } else if self.pcb.grid_mm < 0.9 {
            1.0
        } else {
            0.25
        };
        self.show_toast(format!("PCB Grid: {:.2}mm", self.pcb.grid_mm), t::ACCENT(), cx);
        cx.notify();
    }

    /// 旋转当前选中的 PCB 封装 90°（快捷键 `R`）。
    pub(crate) fn pcb_rotate_selected(&mut self, cx: &mut Context<Self>) {
        if let Some(idx) = self.pcb.selected_fp {
            if idx < self.pcb.board.footprints.len() {
                self.pcb_push_undo();
                if let Some(fp) = self.pcb.board.footprints.get_mut(idx) {
                    fp.rotate_cw_90();
                    self.pcb.board.rebuild_ratsnest();
                    self.rebake_pcb_3d();
                    self.pcb.drc_issues = self.pcb.board.check_drc();
                    cx.notify();
                }
            }
        }
    }

    /// 翻转当前选中的 PCB 封装到另一面（正面 Top ↔ 背面 Bottom，快捷键 `F`）。
    pub(crate) fn pcb_flip_selected(&mut self, cx: &mut Context<Self>) {
        if let Some(idx) = self.pcb.selected_fp {
            if idx < self.pcb.board.footprints.len() {
                self.pcb_push_undo();
                if let Some((refdes, is_bot)) = self.pcb.board.footprints.get_mut(idx).map(|fp| {
                    fp.flip_side();
                    (fp.refdes.clone(), fp.side == PcbLayer::Bottom)
                }) {
                    let side_lbl = if is_bot { self.t("背面") } else { self.t("正面") };
                    let msg = format!("{refdes} -> {side_lbl}");
                    self.pcb.board.rebuild_ratsnest();
                    self.rebake_pcb_3d();
                    self.pcb.drc_issues = self.pcb.board.check_drc();
                    self.show_toast(msg, t::ACCENT(), cx);
                    cx.notify();
                }
            }
        }
    }

    /// 在 PCB 视图中直接切换选中封装的物理变体（同步更新焊盘、3D 尺寸并回写原理图 `footprint`）。
    pub(crate) fn pcb_apply_footprint_variant(&mut self, fp_idx: usize, variant_name: &str, cx: &mut Context<Self>) {
        let Some(fp) = self.pcb.board.footprints.get(fp_idx) else { return };
        let comp = fp.component.clone();
        let refdes = fp.refdes.clone();
        let side = fp.side;
        let Some(pkg) = self.lib.get(&comp) else { return };
        let Some(pcb_spec) = &pkg.pcb else { return };
        let Some(var) = pcb_spec.variants.iter().find(|v| v.footprint.eq_ignore_ascii_case(variant_name)) else {
            return;
        };

        // 同步回原理图对应元件的 footprint 字段
        if let Some(el) = self.scene.elements.iter_mut().find(|e| e.id == refdes) {
            el.footprint = Some(var.footprint.clone());
            self.dirty = true;
        }
        // 取原有引脚网络映射
        let net_by_pin: std::collections::BTreeMap<String, String> = self.pcb.board.footprints[fp_idx]
            .pads
            .iter()
            .map(|p| (p.pin.clone(), p.net.clone()))
            .collect();

        let mut new_pads: Vec<PcbPad> = var
            .pads
            .iter()
            .map(|pd| {
                let mut layer = parse_pad_layer(&pd.layer);
                if side == PcbLayer::Bottom {
                    layer = match layer {
                        PadLayer::Top => PadLayer::Bottom,
                        PadLayer::Bottom => PadLayer::Top,
                        PadLayer::Through => PadLayer::Through,
                    };
                }
                PcbPad {
                    pin: pd.pin.clone(),
                    net: net_by_pin.get(&pd.pin).cloned().unwrap_or_default(),
                    x: pd.x,
                    y: pd.y,
                    w: pd.w.max(0.5),
                    h: pd.h.max(0.5),
                    layer,
                    drill_mm: pd.drill,
                    slot_len_mm: pd.slot_len,
                }
            })
            .collect();
        if let Some(fp_mut) = self.pcb.board.footprints.get_mut(fp_idx) {
            fp_mut.footprint = var.footprint.clone();
            fp_mut.body_w = var.body_mm[0].max(1.0);
            fp_mut.body_h = var.body_mm[1].max(0.5);
            if let Some(sz3) = var.size_3d_mm {
                fp_mut.model_3d.size_mm = sz3;
            }
            std::mem::swap(&mut fp_mut.pads, &mut new_pads);
        }
        self.pcb.board.rebuild_ratsnest();
        self.show_toast(format!("{refdes} -> {}", var.footprint), t::OK(), cx);
        cx.notify();
    }

    /// 执行嘉立创风格 PCB 模块化紧凑自动排版（主控/天线净空 + 接口靠边 + 网络亲和聚拢 + 自动紧凑板框）。
    pub(crate) fn run_pcb_autoplace(&mut self, compact: bool, cx: &mut Context<Self>) {
        if self.pcb.board.footprints.is_empty() {
            self.sync_pcb_from_schematic(cx);
        } else {
            self.pcb_push_undo();
        }
        zs_pcb::autoplace::autoplace(&mut self.pcb.board, compact);
        self.rebake_pcb_3d();
        self.pcb.drc_issues = self.pcb.board.check_drc();
        self.pcb.selected_fp = None;
        self.pcb.pan = (40.0, 32.0);
        let msg = format!(
            "{} ({:.0}×{:.0}mm · {} {})",
            self.t("自动排版完成"),
            self.pcb.board.width_mm,
            self.pcb.board.height_mm,
            self.pcb.board.footprints.len(),
            self.t("封装"),
        );
        self.status = msg.clone();
        self.show_toast(msg, t::OK(), cx);
        cx.notify();
    }

    /// 执行多层过孔自动布线（2 层 / 4 层 A* Autorouter + Rip-up & Reroute）。
    pub(crate) fn run_pcb_autoroute(&mut self, cx: &mut Context<Self>) {
        if self.pcb.board.footprints.is_empty() {
            self.sync_pcb_from_schematic(cx);
        } else {
            self.pcb_push_undo();
        }
        let st = zs_pcb::autorouter::autoroute(&mut self.pcb.board);
        self.pcb.drc_issues = self.pcb.board.check_drc();
        let pct = if st.total_links == 0 {
            100.0
        } else {
            (st.routed_links as f32 / st.total_links as f32) * 100.0
        };
        let msg = format!(
            "{} {}/{} ({pct:.0}%) · {}L · {} {} · {:.1}mm",
            self.t("自动布线完成"),
            st.routed_links,
            st.total_links,
            self.pcb.board.layer_count,
            st.via_count,
            self.t("过孔"),
            st.total_length_mm,
        );
        self.status = msg.clone();
        let col = if st.routed_links == st.total_links { t::OK() } else { t::WARN() };
        self.show_toast(msg, col, cx);
        cx.notify();
    }

    /// 清除所有 PCB 走线与过孔。
    pub(crate) fn clear_pcb_tracks(&mut self, cx: &mut Context<Self>) {
        self.pcb_push_undo();
        self.pcb.board.tracks.clear();
        self.pcb.board.vias.clear();
        self.pcb.board.last_route_stats = None;
        self.pcb.drc_issues.clear();
        self.pcb.selected_track = None;
        let msg = self.t("已清除全部 PCB 走线");
        self.status = msg.clone();
        self.show_toast(msg, t::ACCENT(), cx);
        cx.notify();
    }

    /// 运行 PCB DRC 检查。
    pub(crate) fn run_pcb_drc(&mut self, cx: &mut Context<Self>) {
        self.pcb.drc_issues = self.pcb.board.check_drc();
        let n = self.pcb.drc_issues.len();
        let msg = if n == 0 {
            self.t("PCB DRC 通过（0 错误）")
        } else {
            format!("{} ({n})", self.t("PCB DRC 发现问题"))
        };
        self.status = msg.clone();
        self.show_toast(msg, if n == 0 { t::OK() } else { t::WARN() }, cx);
        cx.notify();
    }

    /// 返回当前工程对应的 `.zpcb.json` 路径（与 `.zsch.json` 同目录同名）。
    pub(crate) fn zpcb_path(&self) -> std::path::PathBuf {
        let s = self.scene_path.to_string_lossy();
        if let Some(stem) = s.strip_suffix(".zsch.json") {
            std::path::PathBuf::from(format!("{stem}.zpcb.json"))
        } else {
            self.scene_path.with_extension("zpcb.json")
        }
    }

    /// 自动持久化当前 PCB 布局、异形板框、镂空槽、铺铜与走线到 `.zpcb.json`。
    pub(crate) fn save_pcb_file(&self) {
        if self.pcb.board.footprints.is_empty() {
            return;
        }
        let path = self.zpcb_path();
        let json = zs_pcb::persist::to_zpcb_json(&self.pcb.board);
        let _ = std::fs::write(path, json);
    }

    /// 尝试加载同工程已保存的 `.zpcb.json`（存在则完整恢复布局/异形板框/走线并烘焙 3D）。
    pub(crate) fn try_load_pcb_file(&mut self) -> bool {
        let path = self.zpcb_path();
        let Ok(text) = std::fs::read_to_string(&path) else {
            return false;
        };
        let Ok(board) = zs_pcb::persist::from_zpcb_json(&text) else {
            return false;
        };
        let mut cache = (*self.pcb.mesh_cache).clone();
        for fp in &board.footprints {
            if let Some(kind) = ConnectorKind::detect_from_name(&fp.footprint) {
                let mesh = build_connector_mesh_3d(kind, [fp.body_w, fp.body_h], &fp.pads);
                cache.insert(fp.footprint.clone(), Rc::new(mesh));
            } else {
                if !cache.contains_key(&fp.component) {
                    if let Some(p) = resolve_component_obj_path(
                        std::slice::from_ref(&self.roots),
                        &fp.component,
                        fp.model_3d.obj_rel_path.as_deref(),
                    ) {
                        if let Some(mesh) = load_obj_mesh(&p, fp.model_3d.color_rgb) {
                            cache.insert(fp.component.clone(), Rc::new(mesh));
                        }
                    }
                }
                if !cache.contains_key(&fp.footprint) {
                    let pad_xys: Vec<(f32, f32)> = fp.pads.iter().map(|p| (p.x, p.y)).collect();
                    let base = cache.get(&fp.component).map(|m| m.as_ref());
                    if let Some(vm) = build_variant_mesh_3d(&fp.footprint, [fp.body_w, fp.body_h], fp.model_3d.size_mm, &pad_xys, base) {
                        cache.insert(fp.footprint.clone(), Rc::new(vm));
                    }
                }
            }
        }
        self.pcb.mesh_cache = Rc::new(cache);
        self.pcb.board = board;
        self.rebake_pcb_3d();
        self.pcb.drc_issues = self.pcb.board.check_drc();
        true
    }

    /// 批量对齐当前框选的多个封装（`align_x = true` 左对齐，`false` 顶对齐）。
    pub(crate) fn pcb_align_selected(&mut self, align_x: bool, cx: &mut Context<Self>) {
        if self.pcb.selected_fps.len() < 2 {
            return;
        }
        self.pcb_push_undo();
        let target = self
            .pcb
            .selected_fps
            .iter()
            .filter_map(|&i| self.pcb.board.footprints.get(i))
            .map(|f| if align_x { f.x } else { f.y })
            .fold(f32::INFINITY, f32::min);
        if target.is_finite() {
            for &i in &self.pcb.selected_fps {
                if let Some(f) = self.pcb.board.footprints.get_mut(i) {
                    if align_x {
                        f.x = target;
                    } else {
                        f.y = target;
                    }
                }
            }
            self.pcb.board.rebuild_ratsnest();
            self.rebake_pcb_3d();
            self.pcb.drc_issues = self.pcb.board.check_drc();
            cx.notify();
        }
    }

    /// 切换单层独显模式（Shift+S：只高亮当前激活层 `F.Cu / In1.Cu / In2.Cu / B.Cu`，其余层自动变暗）。
    pub(crate) fn pcb_toggle_solo_layer(&mut self, cx: &mut Context<Self>) {
        self.pcb.solo_layer = !self.pcb.solo_layer;
        let msg = if self.pcb.solo_layer {
            format!("{} ({})", self.t("单层独显"), self.pcb.active_layer.name())
        } else {
            self.t("已恢复多层叠加显示")
        };
        self.show_toast(msg, t::ACCENT(), cx);
        cx.notify();
    }

    /// 切换 2D PCB 正/背面翻转视角（Shift+F：像 KiCad 一样镜像翻转直接编辑背面 `B.Cu`）。
    pub(crate) fn pcb_toggle_flip_view(&mut self, cx: &mut Context<Self>) {
        self.pcb.flip_view = !self.pcb.flip_view;
        let msg = if self.pcb.flip_view {
            self.t("已翻转至背面视角 (B.Cu)")
        } else {
            self.t("已切换回正面视角 (F.Cu)")
        };
        self.show_toast(msg, t::ACCENT(), cx);
        cx.notify();
    }

    /// 切换交互式 `Edge.Cuts` 板框物理外形编辑模式（快捷键 `E`：拖黄点变形 · 点绿 `+` 加顶点 · 右键删顶点）。
    pub(crate) fn pcb_toggle_outline_edit(&mut self, cx: &mut Context<Self>) {
        self.pcb.outline_edit_mode = !self.pcb.outline_edit_mode;
        if self.pcb.outline_edit_mode {
            self.pcb.routing_mode = false;
            self.pcb.measure_mode = false;
            self.pcb.cutout_draw_mode = false;
            if self.pcb.board.custom_outline.is_empty() {
                self.pcb_push_undo();
                let poly = self.pcb.board.outline_polygon();
                let step = (poly.len() / 12).max(1);
                self.pcb.board.custom_outline = poly.into_iter().step_by(step).collect();
            }
            self.show_toast(self.t("板框编辑：拖黄点变形 · 点绿+加顶点 · 右键删顶点"), t::ACCENT(), cx);
        }
        cx.notify();
    }

    /// 切换手绘板内镂空槽工具（快捷键 `K`：在 PCB 上左键拖拽直接挖出矩形槽）。
    pub(crate) fn pcb_toggle_cutout_draw(&mut self, cx: &mut Context<Self>) {
        self.pcb.cutout_draw_mode = !self.pcb.cutout_draw_mode;
        self.pcb.cutout_drag = None;
        if self.pcb.cutout_draw_mode {
            self.pcb.routing_mode = false;
            self.pcb.measure_mode = false;
            self.pcb.outline_edit_mode = false;
            self.show_toast(self.t("画镂空槽：左键拖拽开矩形槽（Esc 退出）"), t::ACCENT(), cx);
        }
        cx.notify();
    }

    /// 在板内添加一个圆形镂空孔（Cutout，16 边形闭合轮廓，同步导出至 `Edge_Cuts.gbr`）。
    pub(crate) fn pcb_add_circle_cutout(&mut self, cx: &mut Context<Self>) {
        self.pcb_push_undo();
        let cx_b = self.pcb.board.width_mm * 0.5;
        let cy_b = self.pcb.board.height_mm * 0.5;
        let r = (self.pcb.board.width_mm.min(self.pcb.board.height_mm) * 0.08).clamp(2.5, 8.0);
        let pts: Vec<(f32, f32)> = (0..16)
            .map(|i| {
                let a = (i as f32) * std::f32::consts::TAU / 16.0;
                (cx_b + r * a.cos(), cy_b + r * a.sin())
            })
            .collect();
        self.pcb.board.cutouts.push(pts);
        self.show_toast(self.t("已添加圆形板内镂空孔"), t::OK(), cx);
        cx.notify();
    }

    /// 对当前自定义多边形板框执行一键倒角（2mm 切角）。
    pub(crate) fn pcb_chamfer_outline(&mut self, cx: &mut Context<Self>) {
        self.pcb_push_undo();
        if self.pcb.board.custom_outline.is_empty() {
            let poly = self.pcb.board.outline_polygon();
            let step = (poly.len() / 12).max(1);
            self.pcb.board.custom_outline = poly.into_iter().step_by(step).collect();
        }
        let src = self.pcb.board.custom_outline.clone();
        let n = src.len();
        if n >= 3 && n <= 32 {
            let mut next = Vec::with_capacity(n * 2);
            for i in 0..n {
                let prev = src[(i + n - 1) % n];
                let cur = src[i];
                let nxt = src[(i + 1) % n];
                let d1 = (cur.0 - prev.0).hypot(cur.1 - prev.1);
                let d2 = (nxt.0 - cur.0).hypot(nxt.1 - cur.1);
                let c1 = 2.0f32.min(d1 * 0.25);
                let c2 = 2.0f32.min(d2 * 0.25);
                if d1 > 1.0 && d2 > 1.0 {
                    next.push((cur.0 - (cur.0 - prev.0) / d1 * c1, cur.1 - (cur.1 - prev.1) / d1 * c1));
                    next.push((cur.0 + (nxt.0 - cur.0) / d2 * c2, cur.1 + (nxt.1 - cur.1) / d2 * c2));
                } else {
                    next.push(cur);
                }
            }
            self.pcb.board.custom_outline = next;
            self.show_toast(self.t("已对板框执行 2mm 倒角"), t::OK(), cx);
        }
        cx.notify();
    }

    /// 在当前激活面添加自定义板面丝印文字（快捷键 `T`，2D 可直接拖动，3D 矢量投影同步显示）。
    pub(crate) fn pcb_add_silk_text(&mut self, cx: &mut Context<Self>) {
        self.pcb_push_undo();
        let layer = if self.pcb.active_layer == PcbLayer::Bottom {
            PcbLayer::Bottom
        } else {
            PcbLayer::Top
        };
        let n = self.pcb.board.silk_texts.len() + 1;
        let x = (self.pcb.board.width_mm * 0.5).clamp(6.0, self.pcb.board.width_mm - 6.0);
        let y = (8.0 + (n as f32 - 1.0) * 4.0).min(self.pcb.board.height_mm - 6.0);
        self.pcb.board.silk_texts.push(zs_pcb::PcbSilkText {
            text: format!("REV1.{n}"),
            x,
            y,
            size_mm: 2.0,
            layer,
        });
        self.show_toast(self.t("已添加板面丝印文字（可直接拖拽移动）"), t::OK(), cx);
        cx.notify();
    }

    /// 一键铺设 GND 缝合过孔阵列（Via Stitching，自动避让焊盘、走线、安装孔与镂空槽）。
    pub(crate) fn pcb_run_via_stitching(&mut self, cx: &mut Context<Self>) {
        self.pcb_push_undo();
        let added = self.pcb.board.add_gnd_via_stitching(6.0);
        self.pcb.drc_issues = self.pcb.board.check_drc();
        self.show_toast(format!("{} (+{added})", self.t("已铺设 GND 缝合过孔")), t::OK(), cx);
        cx.notify();
    }

    /// 切换 3D 视图透明透视基板模式（快捷键 `X`，透视 4 层板内层走线与贯穿式过孔）。
    pub(crate) fn pcb_toggle_xray_3d(&mut self, cx: &mut Context<Self>) {
        self.pcb.xray_3d = !self.pcb.xray_3d;
        let msg = if self.pcb.xray_3d {
            self.t("已开启 3D 透明透视模式（查看内层走线与过孔）")
        } else {
            self.t("已关闭 3D 透明透视模式")
        };
        self.show_toast(msg, t::ACCENT(), cx);
        cx.notify();
    }

    /// 切换 PCB 两点测距尺工具（快捷键 `M`）。
    pub(crate) fn pcb_toggle_measure(&mut self, cx: &mut Context<Self>) {
        self.pcb.measure_mode = !self.pcb.measure_mode;
        self.pcb.measure_pts = None;
        if self.pcb.measure_mode {
            self.pcb.routing_mode = false;
            self.show_toast(self.t("PCB 测距尺：左键点选起止点测量距离（Esc 退出）"), t::ACCENT(), cx);
        }
        cx.notify();
    }

    /// 将当前板框转为可自由拖拽顶点的自定义多边形（或恢复参数化预设）。
    pub(crate) fn pcb_toggle_custom_outline(&mut self, cx: &mut Context<Self>) {
        self.pcb_push_undo();
        if self.pcb.board.custom_outline.is_empty() {
            let poly = self.pcb.board.outline_polygon();
            // 降采样到最多 12 个易拖拽顶点
            let step = (poly.len() / 12).max(1);
            self.pcb.board.custom_outline = poly.into_iter().step_by(step).collect();
            self.show_toast(self.t("已开启自定义板框顶点编辑（拖拽黄色顶点即可变形）"), t::ACCENT(), cx);
        } else {
            self.pcb.board.custom_outline.clear();
            self.show_toast(self.t("已恢复参数化板框外形"), t::TEXT2(), cx);
        }
        cx.notify();
    }

    /// 在板内添加一个居中镂空槽（Cutout，同步导出至 `Edge_Cuts.gbr`）。
    #[allow(dead_code)]
    pub(crate) fn pcb_add_cutout(&mut self, cx: &mut Context<Self>) {
        self.pcb_push_undo();
        let cx_b = self.pcb.board.width_mm * 0.5;
        let cy_b = self.pcb.board.height_mm * 0.5;
        let hw = (self.pcb.board.width_mm * 0.08).clamp(3.0, 10.0);
        let hh = (self.pcb.board.height_mm * 0.08).clamp(2.0, 6.0);
        self.pcb.board.cutouts.push(vec![
            (cx_b - hw, cy_b - hh),
            (cx_b + hw, cy_b - hh),
            (cx_b + hw, cy_b + hh),
            (cx_b - hw, cy_b + hh),
        ]);
        self.show_toast(self.t("已添加板内镂空槽（Cutout）"), t::OK(), cx);
        cx.notify();
    }

    /// 一键导出嘉立创 SMT 完整生产包（`gerber.zip` + 全套铜皮/阻焊/锡膏/丝印/板框/钻孔 + `BOM_JLC.csv` + `CPL.csv` + `board_3d.obj` + `board_3d.mtl`）。
    pub(crate) fn export_pcb_manufacturing(&mut self, cx: &mut Context<Self>) {
        let dir = self
            .scene_path
            .parent()
            .unwrap_or_else(|| std::path::Path::new("."))
            .join("pcb_manufacturing");
        let _ = std::fs::create_dir_all(&dir);
        let b = &self.pcb.board;
        let mut files = vec![
            ("F_Cu.gbr", zs_pcb::export::export_gerber_copper(b, PcbLayer::Top)),
            ("B_Cu.gbr", zs_pcb::export::export_gerber_copper(b, PcbLayer::Bottom)),
            ("F_Mask.gbr", zs_pcb::export::export_gerber_mask(b, PcbLayer::Top)),
            ("B_Mask.gbr", zs_pcb::export::export_gerber_mask(b, PcbLayer::Bottom)),
            ("F_Paste.gbr", zs_pcb::export::export_gerber_paste(b, PcbLayer::Top)),
            ("B_Paste.gbr", zs_pcb::export::export_gerber_paste(b, PcbLayer::Bottom)),
            ("F_SilkS.gbr", zs_pcb::export::export_gerber_silkscreen(b, PcbLayer::Top)),
            ("B_SilkS.gbr", zs_pcb::export::export_gerber_silkscreen(b, PcbLayer::Bottom)),
            ("Edge_Cuts.gbr", zs_pcb::export::export_gerber_edge_cuts(b)),
            ("drill.drl", zs_pcb::export::export_excellon_drill(b)),
            ("BOM_JLC.csv", zs_pcb::export::export_bom_jlc_csv(b)),
            ("CPL.csv", zs_pcb::export::export_cpl_csv(b)),
            ("board_3d.obj", zs_pcb::export::export_board_obj(b)),
            ("board_3d.mtl", zs_pcb::export::export_board_mtl(b)),
        ];
        if b.layer_count >= 4 {
            files.push(("In1_Cu.gbr", zs_pcb::export::export_gerber_copper(b, PcbLayer::Inner1)));
            files.push(("In2_Cu.gbr", zs_pcb::export::export_gerber_copper(b, PcbLayer::Inner2)));
        }
        for (fname, content) in files {
            if let Err(e) = std::fs::write(dir.join(fname), content) {
                let msg = format!("{}: {e}", self.t("导出制造文件失败"));
                self.show_toast(msg, t::POWER(), cx);
                cx.notify();
                return;
            }
        }
        let zip_bytes = zs_pcb::export::export_gerber_zip(b);
        if let Err(e) = std::fs::write(dir.join("gerber.zip"), zip_bytes) {
            let msg = format!("{}: {e}", self.t("导出制造文件失败"));
            self.show_toast(msg, t::POWER(), cx);
            cx.notify();
            return;
        }
        let msg = format!("{} {}", self.t("已导出 Gerber/钻孔/CPL/3D 到"), dir.display());
        self.status = msg.clone();
        self.show_toast(msg, t::OK(), cx);
        cx.notify();
    }

    /// 弹出系统「另存为」对话框，将全套嘉立创制造包（`gerber.zip` + Gerber/BOM/CPL/OBJ+MTL）保存到用户自定义位置。
    pub(crate) fn export_pcb_manufacturing_prompt(&mut self, cx: &mut Context<Self>) {
        let default_out = self.export_path_with_suffix("_gerber.zip");
        self.prompt_export_path(default_out, cx, |ed, out, cx| {
            let dir = out.parent().unwrap_or_else(|| std::path::Path::new(".")).to_path_buf();
            let _ = std::fs::create_dir_all(&dir);
            let b = &ed.pcb.board;
            let zip_bytes = zs_pcb::export::export_gerber_zip(b);
            if let Err(e) = std::fs::write(&out, zip_bytes) {
                ed.show_toast(format!("{}: {e}", ed.t("导出制造文件失败")), t::POWER(), cx);
                cx.notify();
                return;
            }
            let companions = [
                ("BOM_JLC.csv", zs_pcb::export::export_bom_jlc_csv(b)),
                ("CPL.csv", zs_pcb::export::export_cpl_csv(b)),
                ("board_3d.obj", zs_pcb::export::export_board_obj(b)),
                ("board_3d.mtl", zs_pcb::export::export_board_mtl(b)),
            ];
            for (name, content) in companions {
                let _ = std::fs::write(dir.join(name), content);
            }
            let msg = format!("{} {}", ed.t("已导出制造包到"), out.display());
            ed.status = msg.clone();
            ed.show_toast(msg, t::OK(), cx);
            cx.notify();
        });
    }

    /// 弹出系统「另存为」对话框导出 3D 模型为单文件带材质 `glTF 2.0 (.gltf)`。
    pub(crate) fn export_pcb_3d_gltf(&mut self, cx: &mut Context<Self>) {
        let default_out = self.export_path_with_suffix("_3d.gltf");
        self.prompt_export_path(default_out, cx, |ed, out, cx| {
            let data = zs_pcb::export::export_board_gltf(&ed.pcb.board);
            match std::fs::write(&out, data) {
                Ok(()) => {
                    let msg = format!("{} {}", ed.t("已导出 3D 模型"), out.display());
                    ed.status = msg.clone();
                    ed.show_toast(msg, t::OK(), cx);
                }
                Err(e) => ed.show_toast(format!("{}: {e}", ed.t("导出失败")), t::POWER(), cx),
            }
            cx.notify();
        });
    }

    /// 弹出系统「另存为」对话框导出 3D 模型为二进制 `STL (.stl)`（3D 打印 / 结构件）。
    pub(crate) fn export_pcb_3d_stl(&mut self, cx: &mut Context<Self>) {
        let default_out = self.export_path_with_suffix("_3d.stl");
        self.prompt_export_path(default_out, cx, |ed, out, cx| {
            let data = zs_pcb::export::export_board_stl(&ed.pcb.board);
            match std::fs::write(&out, data) {
                Ok(()) => {
                    let msg = format!("{} {}", ed.t("已导出 3D 模型"), out.display());
                    ed.status = msg.clone();
                    ed.show_toast(msg, t::OK(), cx);
                }
                Err(e) => ed.show_toast(format!("{}: {e}", ed.t("导出失败")), t::POWER(), cx),
            }
            cx.notify();
        });
    }

    /// 弹出系统「另存为」对话框导出 3D 模型为 `Wavefront OBJ (.obj + .mtl)`。
    pub(crate) fn export_pcb_3d_obj(&mut self, cx: &mut Context<Self>) {
        let default_out = self.export_path_with_suffix("_3d.obj");
        self.prompt_export_path(default_out, cx, |ed, out, cx| {
            let obj = zs_pcb::export::export_board_obj(&ed.pcb.board);
            let mtl = zs_pcb::export::export_board_mtl(&ed.pcb.board);
            let mtl_path = out.with_file_name("board_3d.mtl");
            let _ = std::fs::write(&mtl_path, mtl);
            match std::fs::write(&out, obj) {
                Ok(()) => {
                    let msg = format!("{} {}", ed.t("已导出 3D 模型"), out.display());
                    ed.status = msg.clone();
                    ed.show_toast(msg, t::OK(), cx);
                }
                Err(e) => ed.show_toast(format!("{}: {e}", ed.t("导出失败")), t::POWER(), cx),
            }
            cx.notify();
        });
    }

    /// 弹出系统「另存为」对话框导出 3D 模型为 `ISO STEP AP214 (.step)`（SolidWorks / Fusion 360 / FreeCAD）。
    pub(crate) fn export_pcb_3d_step(&mut self, cx: &mut Context<Self>) {
        let default_out = self.export_path_with_suffix("_3d.step");
        self.prompt_export_path(default_out, cx, |ed, out, cx| {
            let data = zs_pcb::export::export_board_step(&ed.pcb.board);
            match std::fs::write(&out, data) {
                Ok(()) => {
                    let msg = format!("{} {}", ed.t("已导出 3D 模型"), out.display());
                    ed.status = msg.clone();
                    ed.show_toast(msg, t::OK(), cx);
                }
                Err(e) => ed.show_toast(format!("{}: {e}", ed.t("导出失败")), t::POWER(), cx),
            }
            cx.notify();
        });
    }

    /// 弹出系统「另存为」对话框导出 3D 模型为 `Stanford PLY (.ply)` 彩色网格。
    pub(crate) fn export_pcb_3d_ply(&mut self, cx: &mut Context<Self>) {
        let default_out = self.export_path_with_suffix("_3d.ply");
        self.prompt_export_path(default_out, cx, |ed, out, cx| {
            let data = zs_pcb::export::export_board_ply(&ed.pcb.board);
            match std::fs::write(&out, data) {
                Ok(()) => {
                    let msg = format!("{} {}", ed.t("已导出 3D 模型"), out.display());
                    ed.status = msg.clone();
                    ed.show_toast(msg, t::OK(), cx);
                }
                Err(e) => ed.show_toast(format!("{}: {e}", ed.t("导出失败")), t::POWER(), cx),
            }
            cx.notify();
        });
    }

    /// 弹出系统「另存为」对话框将当前 PCB 工程保存为 `.zpcb.json`。
    pub(crate) fn export_pcb_zpcb_as(&mut self, cx: &mut Context<Self>) {
        let default_out = self.export_path_with_suffix(".zpcb.json");
        self.prompt_export_path(default_out, cx, |ed, out, cx| {
            let data = zs_pcb::persist::to_zpcb_json(&ed.pcb.board);
            match std::fs::write(&out, data) {
                Ok(()) => {
                    let msg = format!("{} {}", ed.t("已保存 PCB 工程到"), out.display());
                    ed.status = msg.clone();
                    ed.show_toast(msg, t::OK(), cx);
                }
                Err(e) => ed.show_toast(format!("{}: {e}", ed.t("导出失败")), t::POWER(), cx),
            }
            cx.notify();
        });
    }

    /// 自动识别全部差分对（`_P/_N`, `DP/DM`, `D+/D-`）并执行 45° 蛇形等长绕线。
    pub(crate) fn pcb_tune_diff_pairs(&mut self, cx: &mut Context<Self>) {
        self.pcb_push_undo();
        let tuned = zs_pcb::highspeed::tune_all_diff_pairs(&mut self.pcb.board);
        self.pcb.drc_issues = self.pcb.board.check_drc();
        self.save_pcb_file();
        let msg = if tuned > 0 {
            format!("{} {tuned}", self.t("已完成差分对等长绕线，调整对数："))
        } else {
            let pairs = zs_pcb::highspeed::detect_diff_pairs(&self.pcb.board);
            if pairs.is_empty() {
                self.t("未检测到差分对走线（需 _P/_N 或 DP/DM 命名）")
            } else {
                self.t("所有差分对已满足等长容差（≤ 0.3mm）")
            }
        };
        self.status = msg.clone();
        self.show_toast(msg, if tuned > 0 { t::OK() } else { t::ACCENT() }, cx);
        cx.notify();
    }

    /// 弹出系统文件选择框，为当前选中封装绑定任意本地 `.obj` 自定义 3D 模型并立即重烘焙 3D。
    pub(crate) fn pcb_import_custom_obj(&mut self, fp_idx: usize, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(gpui_kit::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else { return };
            let Some(chosen) = paths.into_iter().next() else { return };
            let _ = this.update(cx, |ed, cx| {
                let Some(fp) = ed.pcb.board.footprints.get(fp_idx) else { return };
                let fallback_rgb = fp.model_3d.color_rgb;
                let fp_key = fp.footprint.clone();
                if let Some(mesh) = load_obj_mesh(&chosen, fallback_rgb) {
                    let size = mesh.size_mm;
                    let mut map = (*ed.pcb.mesh_cache).clone();
                    map.insert(fp_key, Rc::new(mesh));
                    ed.pcb.mesh_cache = Rc::new(map);
                    if let Some(fp_mut) = ed.pcb.board.footprints.get_mut(fp_idx) {
                        fp_mut.model_3d.size_mm = size;
                        fp_mut.model_3d.obj_rel_path = Some(chosen.display().to_string());
                    }
                    ed.rebake_pcb_3d();
                    ed.save_pcb_file();
                    let msg = format!("{} {}", ed.t("已绑定自定义 3D 模型"), chosen.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default());
                    ed.status = msg.clone();
                    ed.show_toast(msg, t::OK(), cx);
                } else {
                    ed.show_toast(ed.t("无法解析所选 OBJ 3D 模型文件"), t::POWER(), cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// 在当前选中封装上快速追加一个标准贴片焊盘（内置轻量图形化封装编辑器）。
    pub(crate) fn pcb_add_pad_to_selected(&mut self, cx: &mut Context<Self>) {
        let Some(idx) = self.pcb.selected_fp else { return };
        self.pcb_push_undo();
        if let Some(fp) = self.pcb.board.footprints.get_mut(idx) {
            let n = fp.pads.len() + 1;
            let pitch = 1.27f32;
            let px = ((n as f32) * 0.5 - 0.5) * pitch;
            let py = fp.body_h * 0.5 + 0.6;
            fp.pads.push(PcbPad {
                pin: format!("{n}"),
                x: px.clamp(-fp.body_w * 0.5, fp.body_w * 0.5),
                y: py,
                w: 0.7,
                h: 1.1,
                drill_mm: 0.0,
                slot_len_mm: 0.0,
                layer: if fp.side == PcbLayer::Bottom { PadLayer::Bottom } else { PadLayer::Top },
                net: String::new(),
            });
        }
        self.pcb.drc_issues = self.pcb.board.check_drc();
        self.save_pcb_file();
        self.show_toast(self.t("已向选中封装追加焊盘"), t::OK(), cx);
        cx.notify();
    }

    /// 快速微调当前选中封装的外形本体宽/高并同步 3D 尺寸。
    pub(crate) fn pcb_resize_selected_body(&mut self, dw: f32, dh: f32) {
        let Some(idx) = self.pcb.selected_fp else { return };
        self.pcb_push_undo();
        if let Some(fp) = self.pcb.board.footprints.get_mut(idx) {
            fp.body_w = (fp.body_w + dw).clamp(0.8, 80.0);
            fp.body_h = (fp.body_h + dh).clamp(0.8, 80.0);
            fp.model_3d.size_mm[0] = fp.body_w;
            fp.model_3d.size_mm[1] = fp.body_h;
        }
        self.rebake_pcb_3d();
        self.pcb.drc_issues = self.pcb.board.check_drc();
        self.save_pcb_file();
    }

    /// 可视化 Git 变更对比：将当前原理图/PCB 与 `HEAD` 版本比对，汇报元件与走线增删/位移差异。
    pub(crate) fn run_git_diff_check(&mut self, cx: &mut Context<Self>) {
        let Some(parent) = self.scene_path.parent() else { return };
        let fname = self.scene_path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        let top_out = std::process::Command::new("git")
            .args(["rev-parse", "--show-toplevel"])
            .current_dir(parent)
            .output();
        let Ok(top_out) = top_out else {
            self.show_toast(self.t("当前目录不在 Git 仓库中"), t::POWER(), cx);
            return;
        };
        if !top_out.status.success() {
            self.show_toast(self.t("当前目录不在 Git 仓库中"), t::POWER(), cx);
            return;
        }
        let repo_root = Path::new(String::from_utf8_lossy(&top_out.stdout).trim()).to_path_buf();
        let rel = self.scene_path.strip_prefix(&repo_root).unwrap_or(&self.scene_path);
        let rel_str = rel.to_string_lossy().replace('\\', "/");
        let head_out = std::process::Command::new("git")
            .args(["show", &format!("HEAD:{rel_str}")])
            .current_dir(&repo_root)
            .output();
        let summary = match head_out {
            Ok(out) if out.status.success() => {
                let head_txt = String::from_utf8_lossy(&out.stdout);
                if let Ok(head_scene) = serde_json::from_str::<crate::model::Scene>(&head_txt) {
                    let cur_ids: std::collections::HashMap<&str, (f32, f32)> =
                        self.scene.elements.iter().map(|e| (e.id.as_str(), (e.x, e.y))).collect();
                    let head_ids: std::collections::HashMap<&str, (f32, f32)> =
                        head_scene.elements.iter().map(|e| (e.id.as_str(), (e.x, e.y))).collect();
                    let added = cur_ids.keys().filter(|k| !head_ids.contains_key(*k)).count();
                    let removed = head_ids.keys().filter(|k| !cur_ids.contains_key(*k)).count();
                    let moved = cur_ids
                        .iter()
                        .filter(|(k, &(x, y))| {
                            head_ids
                                .get(*k)
                                .is_some_and(|&(hx, hy)| (x - hx).abs() > 0.5 || (y - hy).abs() > 0.5)
                        })
                        .count();
                    let net_delta = (self.scene.nets.len() as isize) - (head_scene.nets.len() as isize);
                    format!(
                        "HEAD vs {fname}: +{added} / -{removed} / {} {moved} · {} {net_delta:+}",
                        self.t("移动"),
                        self.t("网络")
                    )
                } else {
                    format!("HEAD:{fname} {}", self.t("已存在（无法解析旧版 JSON）"))
                }
            }
            _ => format!("{fname} {}", self.t("尚未提交至 Git HEAD")),
        };
        self.pcb.git_diff_summary = Some(summary.clone());
        self.status = summary.clone();
        self.show_toast(summary, t::ACCENT(), cx);
        cx.notify();
    }
}
