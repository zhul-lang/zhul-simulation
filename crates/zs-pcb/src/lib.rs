//! `zs-pcb` —— 零外部依赖 PCB 布局、双层过孔自动布线器（Autorouter）、DRC 与生产导出引擎。

pub mod autorouter;
pub mod export;

use std::collections::BTreeMap;

/// PCB 铜层（支持 2 层 / 4 层 / 6 层板叠层）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PcbLayer {
    Top,    // F.Cu
    Inner1, // In1.Cu
    Inner2, // In2.Cu
    Bottom, // B.Cu
}

/// PCB 基板材质。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoardMaterial {
    Fr4,
    Aluminum,
    Rogers,
    FlexPolyimide,
}

impl BoardMaterial {
    /// 3D 渲染时的板边基材色。
    pub fn core_edge_rgb(self) -> u32 {
        match self {
            Self::Fr4 => 0xa3a86b,           // 经典 FR-4 淡黄绿玻纤
            Self::Aluminum => 0xcbd5e1,      // 铝基板银灰金属边
            Self::Rogers => 0xd6d3d1,        // 罗杰斯陶瓷高频白灰
            Self::FlexPolyimide => 0xd97706, // 聚酰亚胺琥珀橙
        }
    }
    /// 相对介电常数 Er。
    pub fn er(self) -> f32 {
        match self {
            Self::Fr4 => 4.4,
            Self::Aluminum => 4.2,
            Self::Rogers => 3.48,
            Self::FlexPolyimide => 3.4,
        }
    }
}

/// 焊盘表面处理工艺。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurfaceFinish {
    EnigGold,   // 沉金
    HaslSilver, // 喷锡
    OspCopper,  // OSP 裸铜
}

impl SurfaceFinish {
    pub fn pad_rgb(self) -> u32 {
        match self {
            Self::EnigGold => 0xeab308,
            Self::HaslSilver => 0xd1d5db,
            Self::OspCopper => 0xd97706,
        }
    }
}

/// 焊盘类型（SMD 顶层/底层 或 THT 通孔）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PadLayer {
    Top,
    Bottom,
    Through,
}

/// 焊盘定义（局部坐标，单位 mm）。
#[derive(Debug, Clone)]
pub struct PcbPad {
    pub pin: String,
    pub net: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub layer: PadLayer,
    pub drill_mm: f32,
}

/// 3D 外形描述（用于 3D 渲染与整板 OBJ 导出）。
#[derive(Debug, Clone)]
pub struct Model3DSpec {
    pub shape: String,
    pub size_mm: [f32; 3],
    pub color_rgb: u32,
    pub obj_rel_path: Option<String>,
}

impl Default for Model3DSpec {
    fn default() -> Self {
        Self {
            shape: "ic_soic".into(),
            size_mm: [4.0, 4.0, 1.5],
            color_rgb: 0x1e293b,
            obj_rel_path: None,
        }
    }
}

/// PCB 器件封装实例（世界坐标，单位 mm，原点在板框左上角）。
#[derive(Debug, Clone)]
pub struct PcbFootprint {
    pub refdes: String,
    pub component: String,
    pub footprint: String,
    pub lcsc: String,
    pub x: f32,
    pub y: f32,
    pub rotation_deg: f32,
    /// 安装面（Top 正面 / Bottom 背面）。
    pub side: PcbLayer,
    pub body_w: f32,
    pub body_h: f32,
    pub pads: Vec<PcbPad>,
    pub model_3d: Model3DSpec,
}

impl PcbFootprint {
    /// 计算焊盘在 PCB 板上的世界坐标 `(x, y)`（单位 mm）。
    pub fn pad_world_pos(&self, pad: &PcbPad) -> (f32, f32) {
        let lx = if self.side == PcbLayer::Bottom { -pad.x } else { pad.x };
        let rad = self.rotation_deg.to_radians();
        let (s, c) = rad.sin_cos();
        (self.x + lx * c - pad.y * s, self.y + lx * s + pad.y * c)
    }

    /// 翻转元件到另一面（Top ↔ Bottom），同步切换 SMD 焊盘所在层。
    pub fn flip_side(&mut self) {
        self.side = if self.side == PcbLayer::Bottom { PcbLayer::Top } else { PcbLayer::Bottom };
        for p in &mut self.pads {
            p.layer = match p.layer {
                PadLayer::Top => PadLayer::Bottom,
                PadLayer::Bottom => PadLayer::Top,
                PadLayer::Through => PadLayer::Through,
            };
        }
    }

    /// 顺时针旋转 90°。
    pub fn rotate_cw_90(&mut self) {
        self.rotation_deg = (self.rotation_deg + 90.0) % 360.0;
    }
}

/// 铜箔走线段。
#[derive(Debug, Clone)]
pub struct PcbTrack {
    pub net: String,
    pub layer: PcbLayer,
    pub width_mm: f32,
    pub points: Vec<(f32, f32)>,
}

/// 换层过孔（Via）。
#[derive(Debug, Clone)]
pub struct PcbVia {
    pub net: String,
    pub x: f32,
    pub y: f32,
    pub outer_mm: f32,
    pub drill_mm: f32,
}

/// 飞线（MST 最短连接）。
#[derive(Debug, Clone)]
pub struct RatsnestLink {
    pub net: String,
    pub a: (f32, f32),
    pub b: (f32, f32),
    pub a_layer: PadLayer,
    pub b_layer: PadLayer,
}

/// PCB 设计规则（默认兼容嘉立创 2 层板免费打样工艺）。
#[derive(Debug, Clone)]
pub struct PcbRules {
    pub track_width_mm: f32,
    pub power_track_width_mm: f32,
    pub clearance_mm: f32,
    pub via_outer_mm: f32,
    pub via_drill_mm: f32,
    pub grid_mm: f32,
}

impl Default for PcbRules {
    fn default() -> Self {
        Self {
            track_width_mm: 0.25,
            power_track_width_mm: 0.50,
            clearance_mm: 0.20,
            via_outer_mm: 0.60,
            via_drill_mm: 0.30,
            grid_mm: 0.50,
        }
    }
}

/// DRC 检查项。
#[derive(Debug, Clone)]
pub struct PcbDrcIssue {
    pub severity: &'static str,
    pub msg: String,
    pub at: Option<(f32, f32)>,
}

/// 完整 PCB 板卡对象。
#[derive(Debug, Clone)]
pub struct PcbBoard {
    pub name: String,
    pub width_mm: f32,
    pub height_mm: f32,
    pub thickness_mm: f32,
    /// 铜层数：2 / 4 / 6。
    pub layer_count: u8,
    pub material: BoardMaterial,
    pub finish: SurfaceFinish,
    pub rules: PcbRules,
    pub footprints: Vec<PcbFootprint>,
    pub tracks: Vec<PcbTrack>,
    pub vias: Vec<PcbVia>,
    pub ratsnest: Vec<RatsnestLink>,
    pub last_route_stats: Option<autorouter::RouteStats>,
}

impl PcbBoard {
    pub fn new(name: impl Into<String>, width_mm: f32, height_mm: f32) -> Self {
        Self {
            name: name.into(),
            width_mm: width_mm.max(20.0),
            height_mm: height_mm.max(20.0),
            thickness_mm: 1.6,
            layer_count: 2,
            material: BoardMaterial::Fr4,
            finish: SurfaceFinish::EnigGold,
            rules: PcbRules::default(),
            footprints: Vec::new(),
            tracks: Vec::new(),
            vias: Vec::new(),
            ratsnest: Vec::new(),
            last_route_stats: None,
        }
    }

    /// 根据所有封装的焊盘网络，用 Prim 最小生成树（MST）计算最短飞线。
    pub fn rebuild_ratsnest(&mut self) {
        let mut by_net: BTreeMap<String, Vec<((f32, f32), PadLayer)>> = BTreeMap::new();
        for fp in &self.footprints {
            for pad in &fp.pads {
                if !pad.net.is_empty() {
                    by_net.entry(pad.net.clone()).or_default().push((fp.pad_world_pos(pad), pad.layer));
                }
            }
        }
        let mut links = Vec::new();
        for (net, pts) in by_net {
            if pts.len() < 2 {
                continue;
            }
            // Prim MST
            let n = pts.len();
            let mut in_tree = vec![false; n];
            in_tree[0] = true;
            for _ in 1..n {
                let mut best = (usize::MAX, usize::MAX, f32::INFINITY);
                for i in 0..n {
                    if !in_tree[i] { continue; }
                    for j in 0..n {
                        if in_tree[j] { continue; }
                        let d = (pts[i].0.0 - pts[j].0.0).hypot(pts[i].0.1 - pts[j].0.1);
                        if d < best.2 {
                            best = (i, j, d);
                        }
                    }
                }
                if best.1 < n {
                    in_tree[best.1] = true;
                    links.push(RatsnestLink {
                        net: net.clone(),
                        a: pts[best.0].0,
                        b: pts[best.1].0,
                        a_layer: pts[best.0].1,
                        b_layer: pts[best.1].1,
                    });
                }
            }
        }
        self.ratsnest = links;
    }

    /// 执行 PCB DRC 规则检查。
    pub fn check_drc(&self) -> Vec<PcbDrcIssue> {
        let mut issues = Vec::new();
        // 1. 器件越出板框检查
        for fp in &self.footprints {
            let hw = fp.body_w * 0.5;
            let hh = fp.body_h * 0.5;
            if fp.x - hw < 0.0 || fp.y - hh < 0.0 || fp.x + hw > self.width_mm || fp.y + hh > self.height_mm {
                issues.push(PcbDrcIssue {
                    severity: "error",
                    msg: format!("{} ({}) 超出板框范围", fp.refdes, fp.footprint),
                    at: Some((fp.x, fp.y)),
                });
            }
        }
        // 2. 未布通飞线检查
        if let Some(st) = &self.last_route_stats {
            if st.routed_links < st.total_links {
                issues.push(PcbDrcIssue {
                    severity: "warn",
                    msg: format!("尚有 {} 条飞线未布通（已布通 {}/{}）", st.total_links - st.routed_links, st.routed_links, st.total_links),
                    at: None,
                });
            }
        } else if !self.ratsnest.is_empty() && self.tracks.is_empty() {
            issues.push(PcbDrcIssue {
                severity: "warn",
                msg: format!("{} 条飞线尚未布线", self.ratsnest.len()),
                at: None,
            });
        }
        issues
    }
}
