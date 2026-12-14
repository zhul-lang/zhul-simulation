//! PCB 布局布线与 3D 视图状态管理：
//! - 原理图 → PCB 一键同步（按每个元件实例的 `footprint` 自动匹配多封装变体与 3D 尺寸）
//! - 调用 `zs_pcb::autorouter::autoroute` 执行双层过孔自动布线
//! - PCB DRC 检查与生产制造文件导出（Gerber RS-274X / Excellon 钻孔 / 嘉立创 CPL / 整板 3D OBJ）

use std::cell::Cell;
use std::rc::Rc;

use zs_pcb::{Model3DSpec, PadLayer, PcbBoard, PcbDrcIssue, PcbFootprint, PcbPad};

use crate::prelude::*;

/// PCB 2D 与 3D 视图共享状态。
pub struct PcbViewState {
    pub board: PcbBoard,
    pub zoom: f32,
    pub pan: (f32, f32),
    pub show_top: bool,
    pub show_bottom: bool,
    pub show_ratsnest: bool,
    pub selected_fp: Option<usize>,
    pub dragging_fp: Option<(usize, (f32, f32))>,
    pub panning: Option<(f32, f32)>,
    pub bounds: Rc<Cell<(f32, f32, f32, f32)>>,
    pub drc_issues: Vec<PcbDrcIssue>,
    // 3D 视图参数
    pub yaw: f32,
    pub pitch: f32,
    pub zoom_3d: f32,
    pub solder_mask: u32,
    pub orbit_drag: Option<(f32, f32)>,
}

impl Default for PcbViewState {
    fn default() -> Self {
        Self {
            board: PcbBoard::new("zhul-board", 100.0, 80.0),
            zoom: 6.5,
            pan: (60.0, 48.0),
            show_top: true,
            show_bottom: true,
            show_ratsnest: true,
            selected_fp: None,
            dragging_fp: None,
            panning: None,
            bounds: Rc::new(Cell::new((0.0, 0.0, 800.0, 600.0))),
            drc_issues: Vec::new(),
            yaw: -0.58,
            pitch: 0.72,
            zoom_3d: 5.2,
            solder_mask: 0x14532d, // 经典嘉立创绿油
            orbit_drag: None,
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
    /// 从当前原理图（自动展平层级子图）同步生成 PCB 板卡封装与飞线。
    pub(crate) fn sync_pcb_from_schematic(&mut self, cx: &mut Context<Self>) {
        let base = self.scene_path.parent().unwrap_or_else(|| std::path::Path::new("."));
        let flat = crate::model::sheet::flatten_hierarchy(&self.scene, base).unwrap_or_else(|_| self.scene.clone());

        let name = self
            .scene_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("zhul-board")
            .to_string();

        // 计算原理图包围盒，用于按相对位置映射到紧凑 PCB 板上（保留功能模块聚类）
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
        let board_w = (60.0 + (count as f32).sqrt() * 24.0).clamp(80.0, 200.0);
        let board_h = (50.0 + (count as f32).sqrt() * 18.0).clamp(64.0, 150.0);
        let margin = 12.0;

        let mut board = PcbBoard::new(name, board_w, board_h);

        for (idx, el) in flat.elements.iter().enumerate() {
            let pkg = self.lib.get(&el.component);
            let desired_fp = el.footprint.as_deref().unwrap_or("").trim();

            // 1. 解析封装尺寸、焊盘与 3D 尺寸（优先匹配元件实例指定的封装变体！）
            let (fp_name, body_w, body_h, mut pads, model_3d) = if let Some(p) = pkg {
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

                if let Some(pcb_spec) = &p.pcb {
                    // 若实例指定了某个变体封装（如 R_0805 / R_Axial_THT），优先使用该变体！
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
                } else {
                    (
                        if desired_fp.is_empty() { "Custom_2P".into() } else { desired_fp.to_string() },
                        6.0,
                        4.0,
                        Vec::new(),
                        Model3DSpec::default(),
                    )
                }
            } else {
                // MCU 或自定义元件：按引脚数自动生成规范双列/四边封装（如 ESP32-S3-WROOM / LQFP-48）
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

            // 补齐原理图里有连线但封装未声明的引脚（兜底保证不丢网）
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
                    });
                }
            }

            // 按原理图相对坐标映射初始位置，并做轻微防重叠分散
            let mut px = margin + ((el.x - min_x) / span_x) * (board_w - 2.0 * margin);
            let mut py = margin + ((el.y - min_y) / span_y) * (board_h - 2.0 * margin);
            px = px.clamp(margin + body_w * 0.5, (board_w - margin - body_w * 0.5).max(margin));
            py = py.clamp(margin + body_h * 0.5, (board_h - margin - body_h * 0.5).max(margin));
            // 简单防完全重叠
            if board.footprints.iter().any(|o| (o.x - px).hypot(o.y - py) < 3.0) {
                px = (px + (idx as f32 % 4.0) * 5.0).min(board_w - margin);
                py = (py + ((idx / 4) as f32 % 4.0) * 5.0).min(board_h - margin);
            }

            board.footprints.push(PcbFootprint {
                refdes: el.id.clone(),
                component: el.component.clone(),
                footprint: fp_name,
                lcsc: el.lcsc.clone().unwrap_or_default(),
                x: (px * 2.0).round() * 0.5,
                y: (py * 2.0).round() * 0.5,
                rotation_deg: el.rotation as f32,
                body_w,
                body_h,
                pads,
                model_3d,
            });
        }

        board.rebuild_ratsnest();
        let fp_cnt = board.footprints.len();
        let rat_cnt = board.ratsnest.len();
        self.pcb.board = board;
        self.pcb.drc_issues.clear();
        self.pcb.selected_fp = None;
        let msg = format!("{} ({fp_cnt} {}, {rat_cnt} {})", self.t("已同步原理图到 PCB"), self.t("封装"), self.t("飞线"));
        self.status = msg.clone();
        self.show_toast(msg, t::OK(), cx);
        cx.notify();
    }

    /// 执行双层过孔自动布线（2-Layer A* Autorouter + Rip-up & Reroute）。
    pub(crate) fn run_pcb_autoroute(&mut self, cx: &mut Context<Self>) {
        if self.pcb.board.footprints.is_empty() {
            self.sync_pcb_from_schematic(cx);
        }
        let st = zs_pcb::autorouter::autoroute(&mut self.pcb.board);
        self.pcb.drc_issues = self.pcb.board.check_drc();
        let pct = if st.total_links == 0 {
            100.0
        } else {
            (st.routed_links as f32 / st.total_links as f32) * 100.0
        };
        let msg = format!(
            "{} {}/{} ({pct:.0}%) · {} {} · {:.1}mm",
            self.t("自动布线完成"),
            st.routed_links,
            st.total_links,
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
        self.pcb.board.tracks.clear();
        self.pcb.board.vias.clear();
        self.pcb.board.last_route_stats = None;
        self.pcb.drc_issues.clear();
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

    /// 一键导出生产制造文件包（Gerber F.Cu / B.Cu / Edge.Cuts + Excellon 钻孔 + 嘉立创 CPL + 3D OBJ）。
    pub(crate) fn export_pcb_manufacturing(&mut self, cx: &mut Context<Self>) {
        let dir = self
            .scene_path
            .parent()
            .unwrap_or_else(|| std::path::Path::new("."))
            .join("pcb_manufacturing");
        let _ = std::fs::create_dir_all(&dir);
        let b = &self.pcb.board;
        let files = [
            ("F_Cu.gbr", zs_pcb::export::export_gerber_copper(b, zs_pcb::PcbLayer::Top)),
            ("B_Cu.gbr", zs_pcb::export::export_gerber_copper(b, zs_pcb::PcbLayer::Bottom)),
            ("Edge_Cuts.gbr", zs_pcb::export::export_gerber_edge_cuts(b)),
            ("drill.drl", zs_pcb::export::export_excellon_drill(b)),
            ("CPL.csv", zs_pcb::export::export_cpl_csv(b)),
            ("board_3d.obj", zs_pcb::export::export_board_obj(b)),
        ];
        for (fname, content) in files {
            if let Err(e) = std::fs::write(dir.join(fname), content) {
                let msg = format!("{}: {e}", self.t("导出制造文件失败"));
                self.show_toast(msg, t::POWER(), cx);
                cx.notify();
                return;
            }
        }
        let msg = format!("{} {}", self.t("已导出 Gerber/钻孔/CPL/3D 到"), dir.display());
        self.status = msg.clone();
        self.show_toast(msg, t::OK(), cx);
        cx.notify();
    }
}
