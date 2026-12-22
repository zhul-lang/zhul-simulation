//! `zs-pcb` —— 零外部依赖 PCB 布局、双层过孔自动布线器（Autorouter）、DRC 与生产导出引擎。

pub mod autoplace;
pub mod autorouter;
pub mod connectors;
pub mod export;
pub mod highspeed;
pub mod persist;

use std::collections::BTreeMap;

/// PCB 铜层（支持 2 层 / 4 层 / 6 层板叠层）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PcbLayer {
    Top,    // F.Cu
    Inner1, // In1.Cu
    Inner2, // In2.Cu
    Bottom, // B.Cu
}

impl PcbLayer {
    /// 返回标准 KiCad / Gerber 铜层名称。
    pub fn name(self) -> &'static str {
        match self {
            Self::Top => "F.Cu",
            Self::Inner1 => "In1.Cu",
            Self::Inner2 => "In2.Cu",
            Self::Bottom => "B.Cu",
        }
    }
}

/// PCB 基板材质。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoardMaterial {
    Fr4,
    Aluminum,
    Rogers,
    FlexPolyimide,
}

/// PCB 板框外形（支持矩形、圆角矩形、圆形、跑道胶囊形、八角切角、L 形异形板）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoardShape {
    Rectangle,
    RoundedRect,
    Circle,
    Stadium,
    Octagon,
    LShape,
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
    /// 若 > 0，表示为机械椭圆形槽孔（如 USB-C 屏蔽脚，Excellon 输出 G85 槽孔路由指令）。
    pub slot_len_mm: f32,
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

/// 板面自定义丝印文字（支持正面 F.SilkS / 背面 B.SilkS，2D 可直接拖动，3D 矢量投影渲染）。
#[derive(Debug, Clone)]
pub struct PcbSilkText {
    pub text: String,
    pub x: f32,
    pub y: f32,
    pub size_mm: f32,
    pub layer: PcbLayer,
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
    /// 内电层 1 整面铺铜网络（如 `Some("GND")`，None 表示普通信号走线层）。
    pub inner1_plane_net: Option<String>,
    /// 内电层 2 整面铺铜网络（如 `Some("V5")` 或 `Some("V33")`，None 表示普通信号走线层）。
    pub inner2_plane_net: Option<String>,
    /// 顶层 / 底层动态覆铜网络（如 `Some("GND")`；2D/3D 实时显示铜皮并导出至 Gerber）。
    pub top_pour_net: Option<String>,
    pub bottom_pour_net: Option<String>,
    /// 焊盘/过孔泪滴开关（Teardrops：2D 铜皮过渡渲染 + Gerber 输出，增强抗断线可靠性）。
    pub teardrops: bool,
    /// 阻焊开窗单边膨胀量（默认 0.05 mm，符合嘉立创工艺标准）。
    pub mask_expansion_mm: f32,
    /// 嘉立创 EDA 铺铜模式：自动布线时跳过 GND 网络，改由底层/内电层整板铺铜 + 过孔直连（默认开启，大幅提升 2 层板布通率与整洁度）。
    pub skip_gnd_pour: bool,
    pub material: BoardMaterial,
    pub finish: SurfaceFinish,
    /// 板框外形与圆角半径（mm），同步驱动 2D 画布、3D 实体挤出与 Gerber `Edge_Cuts.gbr`。
    pub shape: BoardShape,
    pub corner_radius_mm: f32,
    /// 四角安装定位孔开关与钻孔直径（如 M2=2.2mm, M2.5=2.7mm, M3=3.2mm）。
    pub mounting_holes: bool,
    pub mounting_hole_drill_mm: f32,
    /// 自定义 `Edge.Cuts` 多边形板框顶点（非空且 ≥ 3 点时优先替代参数化 `shape`）。
    pub custom_outline: Vec<(f32, f32)>,
    /// 板内镂空槽 / 开窗轮廓（Cutouts，每个为闭合多边形，同步渲染并导出至 `Edge_Cuts.gbr`）。
    pub cutouts: Vec<Vec<(f32, f32)>>,
    pub rules: PcbRules,
    pub footprints: Vec<PcbFootprint>,
    pub tracks: Vec<PcbTrack>,
    pub vias: Vec<PcbVia>,
    pub silk_texts: Vec<PcbSilkText>,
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
            inner1_plane_net: Some("GND".into()),
            inner2_plane_net: Some("V5".into()),
            top_pour_net: None,
            bottom_pour_net: None,
            teardrops: false,
            mask_expansion_mm: 0.05,
            skip_gnd_pour: true,
            material: BoardMaterial::Fr4,
            finish: SurfaceFinish::EnigGold,
            shape: BoardShape::RoundedRect,
            corner_radius_mm: 3.0,
            mounting_holes: true,
            mounting_hole_drill_mm: 3.2,
            custom_outline: Vec::new(),
            cutouts: Vec::new(),
            rules: PcbRules::default(),
            footprints: Vec::new(),
            tracks: Vec::new(),
            vias: Vec::new(),
            silk_texts: Vec::new(),
            ratsnest: Vec::new(),
            last_route_stats: None,
        }
    }

    /// 射线法判断点 `(x, y)` 是否位于简单多边形内部。
    pub fn point_in_polygon(x: f32, y: f32, poly: &[(f32, f32)]) -> bool {
        let n = poly.len();
        if n < 3 {
            return false;
        }
        let mut inside = false;
        let mut j = n - 1;
        for i in 0..n {
            let (xi, yi) = poly[i];
            let (xj, yj) = poly[j];
            if ((yi > y) != (yj > y)) && (x < (xj - xi) * (y - yi) / (yj - yi + 1e-9) + xi) {
                inside = !inside;
            }
            j = i;
        }
        inside
    }

    /// 一键铺设 GND 缝合过孔阵列（Via Stitching）：在板框内部按 `spacing_mm` 栅格自动避让镂空槽、安装孔、所有焊盘、非 GND 走线与已有过孔，返回新增过孔数。
    pub fn add_gnd_via_stitching(&mut self, spacing_mm: f32) -> usize {
        let step = spacing_mm.clamp(2.5, 25.0);
        let outline = self.outline_polygon();
        let mh_pos = self.mounting_hole_positions();
        let mh_r = self.mounting_hole_drill_mm * 0.5 + 1.8;
        let via_r = self.rules.via_outer_mm * 0.5;
        let clr = self.rules.clearance_mm + 0.15;
        let mut added = 0usize;

        let margin = 2.5f32;
        let mut x = margin;
        while x <= self.width_mm - margin {
            let mut y = margin;
            while y <= self.height_mm - margin {
                if !Self::point_in_polygon(x, y, &outline) {
                    y += step;
                    continue;
                }
                if self.cutouts.iter().any(|h| Self::point_in_polygon(x, y, h)) {
                    y += step;
                    continue;
                }
                if mh_pos.iter().any(|&(mx, my)| (x - mx).hypot(y - my) < mh_r + via_r + clr) {
                    y += step;
                    continue;
                }
                // 避让所有焊盘（含热间距）
                let mut blocked = false;
                'fp: for fp in &self.footprints {
                    for pad in &fp.pads {
                        let (px, py) = fp.pad_world_pos(pad);
                        let rx = pad.w * 0.5 + via_r + clr;
                        let ry = pad.h * 0.5 + via_r + clr;
                        if (x - px).abs() < rx && (y - py).abs() < ry {
                            blocked = true;
                            break 'fp;
                        }
                    }
                }
                // 避让已有过孔
                if !blocked
                    && self
                        .vias
                        .iter()
                        .any(|v| (x - v.x).hypot(y - v.y) < v.outer_mm * 0.5 + via_r + clr + 0.4)
                {
                    blocked = true;
                }
                // 避让所有已有走线
                if !blocked {
                    'tr: for tr in &self.tracks {
                        let lim = tr.width_mm * 0.5 + via_r + clr;
                        for seg in tr.points.windows(2) {
                            let dx = seg[1].0 - seg[0].0;
                            let dy = seg[1].1 - seg[0].1;
                            let l2 = dx * dx + dy * dy;
                            let t = if l2 < 1e-6 {
                                0.0
                            } else {
                                (((x - seg[0].0) * dx + (y - seg[0].1) * dy) / l2).clamp(0.0, 1.0)
                            };
                            let d = (x - (seg[0].0 + dx * t)).hypot(y - (seg[0].1 + dy * t));
                            if d < lim {
                                blocked = true;
                                break 'tr;
                            }
                        }
                    }
                }
                if !blocked {
                    self.vias.push(PcbVia {
                        net: "GND".into(),
                        x,
                        y,
                        outer_mm: self.rules.via_outer_mm,
                        drill_mm: self.rules.via_drill_mm,
                    });
                    added += 1;
                }
                y += step;
            }
            x += step;
        }
        added
    }

    /// 生成当前板框外形的闭合顺时针多边形轮廓（单位 mm，用于 2D/3D 渲染与 Gerber `Edge_Cuts.gbr`）。
    pub fn outline_polygon(&self) -> Vec<(f32, f32)> {
        if self.custom_outline.len() >= 3 {
            return self.custom_outline.clone();
        }
        let w = self.width_mm.max(10.0);
        let h = self.height_mm.max(10.0);
        match self.shape {
            BoardShape::Rectangle => vec![(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)],
            BoardShape::RoundedRect => {
                let r = self.corner_radius_mm.clamp(0.5, w.min(h) * 0.45);
                let mut pts = Vec::with_capacity(28);
                let corners = [
                    (w - r, r, -std::f32::consts::FRAC_PI_2, 0.0),
                    (w - r, h - r, 0.0, std::f32::consts::FRAC_PI_2),
                    (r, h - r, std::f32::consts::FRAC_PI_2, std::f32::consts::PI),
                    (r, r, std::f32::consts::PI, std::f32::consts::PI * 1.5),
                ];
                let segs = 6usize;
                for (cx, cy, a0, a1) in corners {
                    for i in 0..=segs {
                        let a = a0 + (a1 - a0) * (i as f32 / segs as f32);
                        pts.push((cx + r * a.cos(), cy + r * a.sin()));
                    }
                }
                pts
            }
            BoardShape::Circle => {
                let cx = w * 0.5;
                let cy = h * 0.5;
                let rx = w * 0.5;
                let ry = h * 0.5;
                let segs = 36usize;
                (0..segs)
                    .map(|i| {
                        let a = (i as f32) * std::f32::consts::TAU / (segs as f32);
                        (cx + rx * a.cos(), cy + ry * a.sin())
                    })
                    .collect()
            }
            BoardShape::Stadium => {
                let r = h * 0.5;
                if w <= h {
                    let cx = w * 0.5;
                    let cy = h * 0.5;
                    return (0..32)
                        .map(|i| {
                            let a = (i as f32) * std::f32::consts::TAU / 32.0;
                            (cx + (w * 0.5) * a.cos(), cy + r * a.sin())
                        })
                        .collect();
                }
                let mut pts = Vec::with_capacity(32);
                let segs = 12usize;
                for i in 0..=segs {
                    let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::PI * (i as f32 / segs as f32);
                    pts.push((w - r + r * a.cos(), r + r * a.sin()));
                }
                for i in 0..=segs {
                    let a = std::f32::consts::FRAC_PI_2 + std::f32::consts::PI * (i as f32 / segs as f32);
                    pts.push((r + r * a.cos(), r + r * a.sin()));
                }
                pts
            }
            BoardShape::Octagon => {
                let c = self.corner_radius_mm.max(4.0).min(w.min(h) * 0.35);
                vec![
                    (c, 0.0), (w - c, 0.0), (w, c), (w, h - c),
                    (w - c, h), (c, h), (0.0, h - c), (0.0, c),
                ]
            }
            BoardShape::LShape => {
                let cut_x = w * 0.58;
                let cut_y = h * 0.42;
                vec![
                    (0.0, 0.0), (cut_x, 0.0), (cut_x, cut_y), (w, cut_y), (w, h), (0.0, h),
                ]
            }
        }
    }

    /// 返回当前板框对应的安装定位孔中心坐标列表（圆形/跑道形自动缩进避免悬空在板外）。
    pub fn mounting_hole_positions(&self) -> Vec<(f32, f32)> {
        if !self.mounting_holes {
            return Vec::new();
        }
        let w = self.width_mm;
        let h = self.height_mm;
        let off = 4.2f32.min(w * 0.10).min(h * 0.10);
        match self.shape {
            BoardShape::Rectangle | BoardShape::RoundedRect => {
                let o = off.max(self.corner_radius_mm * 0.65);
                vec![(o, o), (w - o, o), (w - o, h - o), (o, h - o)]
            }
            BoardShape::Circle => {
                let cx = w * 0.5;
                let cy = h * 0.5;
                let rx = (w * 0.5 - off * 1.4).max(4.0);
                let ry = (h * 0.5 - off * 1.4).max(4.0);
                vec![(cx - rx, cy), (cx + rx, cy), (cx, cy - ry), (cx, cy + ry)]
            }
            BoardShape::Stadium => {
                let r = h * 0.5;
                vec![(r * 0.65, r), (w - r * 0.65, r)]
            }
            BoardShape::Octagon => {
                let o = off + self.corner_radius_mm * 0.55;
                vec![(o, o), (w - o, o), (w - o, h - o), (o, h - o)]
            }
            BoardShape::LShape => {
                vec![(off, off), (w * 0.58 - off, off), (w - off, h - off), (off, h - off)]
            }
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

    /// 执行生产级 PCB DRC 规则检查（板框越界、未布通飞线、工艺极限、异网焊盘/走线真实欧氏间距）。
    pub fn check_drc(&self) -> Vec<PcbDrcIssue> {
        let mut issues = Vec::new();
        // 1. 工艺制造极限检查（嘉立创最小线宽 0.09mm、最小孔径 0.15mm）
        if self.rules.track_width_mm < 0.09 {
            issues.push(PcbDrcIssue {
                severity: "error",
                msg: format!("信号线宽 {:.2}mm 小于工艺极限 0.09mm", self.rules.track_width_mm),
                at: None,
            });
        }
        if self.rules.via_drill_mm < 0.15 {
            issues.push(PcbDrcIssue {
                severity: "error",
                msg: format!("过孔钻径 {:.2}mm 小于工艺极限 0.15mm", self.rules.via_drill_mm),
                at: None,
            });
        }

        // 2. 器件越出板框检查（考虑 90°/270° 旋转后的真实长宽）
        for fp in &self.footprints {
            let rot90 = ((fp.rotation_deg / 90.0).round() as i32).rem_euclid(2) == 1;
            let (ew, eh) = if rot90 { (fp.body_h, fp.body_w) } else { (fp.body_w, fp.body_h) };
            let hw = ew * 0.5;
            let hh = eh * 0.5;
            if fp.x - hw < 0.0 || fp.y - hh < 0.0 || fp.x + hw > self.width_mm || fp.y + hh > self.height_mm {
                issues.push(PcbDrcIssue {
                    severity: "error",
                    msg: format!("{} ({}) 超出板框范围", fp.refdes, fp.footprint),
                    at: Some((fp.x, fp.y)),
                });
            }
        }

        // 3. 异网焊盘-焊盘真实欧氏间距检查（忽略空网与同网）
        struct WorldPad<'a> {
            refdes: &'a str,
            pin: &'a str,
            net: &'a str,
            x: f32,
            y: f32,
            r: f32,
            layer: PadLayer,
        }
        let mut wpads = Vec::new();
        for fp in &self.footprints {
            for p in &fp.pads {
                let (wx, wy) = fp.pad_world_pos(p);
                wpads.push(WorldPad {
                    refdes: &fp.refdes,
                    pin: &p.pin,
                    net: &p.net,
                    x: wx,
                    y: wy,
                    r: p.w.min(p.h) * 0.5,
                    layer: p.layer,
                });
            }
        }
        let min_clr = self.rules.clearance_mm.max(0.08);
        'pad_loop: for i in 0..wpads.len() {
            for j in (i + 1)..wpads.len() {
                let (a, b) = (&wpads[i], &wpads[j]);
                if a.refdes == b.refdes { continue; }
                if !a.net.is_empty() && a.net == b.net { continue; }
                let same_layer = a.layer == b.layer || a.layer == PadLayer::Through || b.layer == PadLayer::Through;
                if !same_layer { continue; }
                let gap = (a.x - b.x).hypot(a.y - b.y) - (a.r + b.r);
                if gap < min_clr * 0.85 {
                    issues.push(PcbDrcIssue {
                        severity: "error",
                        msg: format!("焊盘间距违规：{}.{} 与 {}.{} 间距 {:.2}mm < {:.2}mm", a.refdes, a.pin, b.refdes, b.pin, gap.max(0.0), min_clr),
                        at: Some(((a.x + b.x) * 0.5, (a.y + b.y) * 0.5)),
                    });
                    if issues.len() >= 32 { break 'pad_loop; }
                }
            }
        }

        // 4. 同层异网走线段-走线段真实欧氏最小间距检查
        let mut segs: Vec<(&str, PcbLayer, f32, (f32, f32), (f32, f32))> = Vec::new();
        for tr in &self.tracks {
            for w in tr.points.windows(2) {
                segs.push((&tr.net, tr.layer, tr.width_mm, w[0], w[1]));
            }
        }
        'seg_loop: for i in 0..segs.len() {
            for j in (i + 1)..segs.len() {
                let (na, la, wa, a0, a1) = segs[i];
                let (nb, lb, wb, b0, b1) = segs[j];
                if la != lb || na == nb { continue; }
                // 快速包围盒过滤
                let pad_m = (wa + wb) * 0.5 + min_clr;
                if a0.0.max(a1.0) + pad_m < b0.0.min(b1.0)
                    || b0.0.max(b1.0) + pad_m < a0.0.min(a1.0)
                    || a0.1.max(a1.1) + pad_m < b0.1.min(b1.1)
                    || b0.1.max(b1.1) + pad_m < a0.1.min(a1.1)
                {
                    continue;
                }
                let d = seg_seg_dist(a0, a1, b0, b1) - (wa + wb) * 0.5;
                if d < min_clr * 0.80 {
                    issues.push(PcbDrcIssue {
                        severity: "error",
                        msg: format!("走线间距违规：{na} 与 {nb} 在 {:?} 间距 {:.2}mm < {:.2}mm", la, d.max(0.0), min_clr),
                        at: Some(((a0.0 + a1.0) * 0.5, (a0.1 + a1.1) * 0.5)),
                    });
                    if issues.len() >= 48 { break 'seg_loop; }
                }
            }
        }

        // 5. 未布通飞线检查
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

fn pt_seg_dist(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let dx = b.0 - a.0;
    let dy = b.1 - a.1;
    let l2 = dx * dx + dy * dy;
    if l2 < 1e-8 {
        return (p.0 - a.0).hypot(p.1 - a.1);
    }
    let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / l2).clamp(0.0, 1.0);
    let qx = a.0 + t * dx;
    let qy = a.1 + t * dy;
    (p.0 - qx).hypot(p.1 - qy)
}

pub(crate) fn seg_seg_dist(a0: (f32, f32), a1: (f32, f32), b0: (f32, f32), b1: (f32, f32)) -> f32 {
    let orient = |p: (f32, f32), q: (f32, f32), r: (f32, f32)| -> f32 {
        (q.0 - p.0) * (r.1 - p.1) - (q.1 - p.1) * (r.0 - p.0)
    };
    let o1 = orient(a0, a1, b0);
    let o2 = orient(a0, a1, b1);
    let o3 = orient(b0, b1, a0);
    let o4 = orient(b0, b1, a1);
    if o1 * o2 < 0.0 && o3 * o4 < 0.0 {
        return 0.0;
    }
    pt_seg_dist(a0, b0, b1)
        .min(pt_seg_dist(a1, b0, b1))
        .min(pt_seg_dist(b0, a0, a1))
        .min(pt_seg_dist(b1, a0, a1))
}
