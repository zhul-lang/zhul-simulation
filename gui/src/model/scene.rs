//! 场景模型（ZSCH/1）：元件实例、图纸、电气量静态值。

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::model::library::Symbol;
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Scene {
    pub format: String,
    pub sheet: Sheet,
    pub elements: Vec<Element>,
    #[serde(default)]
    pub nets: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub values: BTreeMap<String, ElemValue>,
    /// IO 供电电压（znet/1 的 `io_v`），默认 3.3。
    #[serde(default)]
    pub io_v: Option<f64>,
    /// 手动路由：网名 → 折线点（拖拽过线后记录）。
    #[serde(default)]
    pub net_routes: BTreeMap<String, Vec<(f32, f32)>>,
    /// 使用 45° 走线的网（这些网的 net_routes 不做正交化，保留斜段）。
    #[serde(default)]
    pub wire_45: std::collections::BTreeSet<String>,
    /// 多端网（≥3 引脚）的主干定义：网名 → 主干方向 + 坐标（P1-4）。
    /// 有记录的多端网按"主干 + 垂直分支"渲染（`engine::topology`），无记录的保持逐对路由。
    /// 空表不写盘，旧场景文件与截图基线不受影响。
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub net_trunks: BTreeMap<String, crate::engine::Trunk>,
    /// 网络标签（local / global）。
    #[serde(default)]
    pub net_labels: Vec<crate::model::labels::NetLabel>,
    /// 远程标签接线模式（模块化原理图）：这些网不拉跨区长线，而在每个引脚端拉出短线桩并挂同名网络旗标。
    #[serde(default, skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    pub label_nets: std::collections::BTreeSet<String>,
    /// 远程标签接线端口的自定义世界坐标（key 为 `"U1.GPIO45"`；用户拖拽旗标后持久化）。
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub net_port_pos: BTreeMap<String, (f32, f32)>,
    /// 用户沿导线手动拖动后的网名标签位置（世界坐标，渲染时自动吸附到所属网的最近线段上）。
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub net_label_pos: BTreeMap<String, (f32, f32)>,
    /// 总线（粗线 + 成员网）。
    #[serde(default)]
    pub buses: Vec<crate::model::bus::Bus>,
    /// 子图（层级图纸）
    #[serde(default)]
    pub subsheets: Vec<crate::model::sheet::SheetRef>,
    /// 独立文本标注元素（可拖拽、可配字号/加粗/颜色/边框）
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub texts: Vec<crate::model::text::TextItem>,
    /// 场景记住的仿真时长（毫秒）与步长（微秒），避免切换/重开项目丢失表单状态。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sim_duration_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sim_step_us: Option<u64>,
    /// 不连接标记（No-Connect `×`，键为 `"U1.PA0"`）：ERC 自动放行有意悬空的引脚。
    #[serde(default, skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    pub no_connects: std::collections::BTreeSet<String>,
    /// 标准工程图框与标题栏（可选；开启后画布与 PDF/SVG 导出均带工程边框与右下角标题栏）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title_block: Option<TitleBlock>,
    /// 模块功能分区框（画布上一个个带标题的功能模块虚线框，同步导出 SVG/PDF）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub modules: Vec<ModuleBox>,
    /// 当前首页名称（多页原理图页签显示用）。
    #[serde(default = "default_page_name", skip_serializing_if = "is_default_page_name")]
    pub page_name: String,
    /// 多页原理图：除当前首页外的其余页面（向后兼容单页 `.zsch.json`）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extra_pages: Vec<SheetPage>,
}

fn default_page_name() -> String { "主图".into() }
fn is_default_page_name(s: &str) -> bool { s.is_empty() || s == "主图" }
fn default_mod_color() -> String { "#3b82f6".into() }
fn default_true() -> bool { true }

/// 画布上的功能模块分区框（表示一个独立硬件功能模块，如「电源树」「主控 MCU」「音频功放」）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ModuleBox {
    pub title: String,
    #[serde(default)]
    pub subtitle: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    #[serde(default = "default_mod_color")]
    pub color: String,
    #[serde(default = "default_true")]
    pub dashed: bool,
}

/// 多页原理图中的单页快照数据。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SheetPage {
    pub name: String,
    #[serde(default)]
    pub elements: Vec<Element>,
    #[serde(default)]
    pub nets: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub net_routes: BTreeMap<String, Vec<(f32, f32)>>,
    #[serde(default)]
    pub label_nets: std::collections::BTreeSet<String>,
    #[serde(default)]
    pub net_labels: Vec<crate::model::NetLabel>,
    #[serde(default)]
    pub buses: Vec<crate::model::bus::Bus>,
    #[serde(default)]
    pub texts: Vec<crate::model::text::TextItem>,
    #[serde(default)]
    pub modules: Vec<ModuleBox>,
    #[serde(default)]
    pub no_connects: std::collections::BTreeSet<String>,
}

/// 标准工程图纸标题栏（A4 / A3 图框元数据，位于图纸右下角作为项目描述）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TitleBlock {
    #[serde(default = "default_tb_title")]
    pub title: String,
    #[serde(default)]
    pub company: String,
    #[serde(default)]
    pub comment: String,
    #[serde(default = "default_tb_rev")]
    pub rev: String,
    #[serde(default = "default_tb_date")]
    pub date: String,
    #[serde(default)]
    pub author: String,
    #[serde(default = "default_tb_paper")]
    pub paper: String,
}

fn default_tb_title() -> String { "Zhul Schematic".into() }
fn default_tb_rev() -> String { "v1.0".into() }
fn default_tb_date() -> String { "2026".into() }
fn default_tb_paper() -> String { "A4".into() }

impl Default for TitleBlock {
    fn default() -> Self {
        Self {
            title: default_tb_title(),
            company: String::new(),
            comment: String::new(),
            rev: default_tb_rev(),
            date: default_tb_date(),
            author: String::new(),
            paper: default_tb_paper(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Sheet {
    pub w: f32,
    pub h: f32,
    pub grid: f32,
    /// 符号单位 → 场景单位（原理图里一个 symbol 单位画多少 px）；默认 4。
    #[serde(default)]
    pub symbol_scale: Option<f32>,
}

impl Sheet {
    pub fn scale(&self) -> f32 {
        self.symbol_scale.unwrap_or(4.0)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Element {
    pub id: String,
    pub component: String,
    #[serde(default)]
    pub symbol: String,
    pub x: f32,
    pub y: f32,
    #[serde(default)]
    pub rotation: i32,
    #[serde(default)]
    pub mirror: bool,
    #[serde(default)]
    pub pins: BTreeMap<String, String>,
    /// 实例参数覆盖（如 `resistance`），缺省用组件包默认值。
    #[serde(default)]
    pub params: BTreeMap<String, f64>,
    /// MCU 引脚的初始驱动（`pushpull_low` 等），cosim 运行时会由固件覆盖。
    #[serde(default)]
    pub pin_drives: BTreeMap<String, String>,
    /// MCU 绑定的固件可执行文件路径（`.hex` / `.bin` / `.elf`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub firmware: Option<String>,
    /// PCB 封装名（如 `R_0603`、`LQFP-48`、`SOT-23`），用于 BOM 与 KiCad/立创导出。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub footprint: Option<String>,
    /// 厂商/立创商城料号（如 `C25804`），用于 BOM 贴片采购衔接。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lcsc: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ElemValue {
    #[serde(default)]
    pub voltage_v: f32,
    #[serde(default)]
    pub current_a: f32,
    #[serde(default)]
    pub brightness: Option<f32>,
}

impl Scene {
    pub fn load(path: &Path) -> Result<Self, String> {
        let src = std::fs::read_to_string(path).map_err(|e| format!("读不到场景 {}: {e}", path.display()))?;
        let scene: Scene = serde_json::from_str(&src).map_err(|e| format!("解析场景 {}: {e}", path.display()))?;
        Ok(scene)
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let mut json = serde_json::to_string_pretty(self).map_err(|e| format!("序列化失败: {e}"))?;
        json.push('\n');
        std::fs::write(path, json).map_err(|e| format!("写 {} 失败: {e}", path.display()))
    }
}

// ── 几何工具（旋转/包围盒/引脚世界坐标）──────────────────────────────
pub fn rotate(p: (f32, f32), deg: i32) -> (f32, f32) {
    let a = (deg as f32).to_radians();
    let (s, c) = a.sin_cos();
    (p.0 * c - p.1 * s, p.0 * s + p.1 * c)
}

impl Element {
    /// 局部坐标（symbol 单位）→ 场景坐标（含缩放/旋转/镜像）。
    pub fn to_world(&self, local: (f32, f32), scale: f32) -> (f32, f32) {
        let local = (local.0 * scale, local.1 * scale);
        let mut p = rotate(local, self.rotation);
        if self.mirror {
            // 镜像后再旋转已在 rotate 内；这里按先镜像后旋转的常见约定
            p.0 = -p.0;
        }
        (self.x + p.0, self.y + p.1)
    }

    /// 引脚"向外"方向（世界坐标单位向量）：用于连线从引脚垂直引出的小尾巴。
    pub fn pin_dir(&self, sym: &Symbol, pin_id: &str) -> Option<(f32, f32)> {
        let pin = sym.pins.iter().find(|p| p.id == pin_id)?;
        // 引脚 rotation 指向元件本体内侧，外法线恰好为 (-1, 0) 旋转 pin.rotation
        let mut d = rotate((-1.0, 0.0), pin.rotation);
        d = rotate(d, self.rotation);
        if self.mirror {
            d.0 = -d.0;
        }
        Some(d)
    }

    pub fn pin_world(&self, sym: &Symbol, pin_id: &str, scale: f32) -> Option<(f32, f32)> {
        sym.pins
            .iter()
            .find(|p| p.id == pin_id)
            .map(|p| self.to_world(p.at, scale))
    }

    /// 屏幕像素包围盒（用于命中测试与选中框）。
    pub fn bbox(&self, sym: &Symbol, scale: f32) -> (f32, f32, f32, f32) {
        let mut min = (f32::INFINITY, f32::INFINITY);
        let mut max = (f32::NEG_INFINITY, f32::NEG_INFINITY);
        let add = |p: (f32, f32), min: &mut (f32, f32), max: &mut (f32, f32)| {
            min.0 = min.0.min(p.0);
            min.1 = min.1.min(p.1);
            max.0 = max.0.max(p.0);
            max.1 = max.1.max(p.1);
        };
        for g in &sym.graphic {
            for &p in &g.points {
                add(self.to_world(p, scale), &mut min, &mut max);
            }
        }
        for p in &sym.pins {
            add(self.to_world(p.at, scale), &mut min, &mut max);
        }
        if !min.0.is_finite() {
            min = (-20.0, -20.0);
            max = (20.0, 20.0);
        }
        (min.0, min.1, max.0, max.1)
    }

    /// 元件本体包围盒（仅含 `sym.graphic`，不含向外伸出的引脚端头）：
    /// 用于布线障碍互斥，确保走线绝不穿过元件本体，同时引脚端点始终处于自由网格上不被误封死。
    pub fn body_bbox(&self, sym: &Symbol, scale: f32) -> (f32, f32, f32, f32) {
        let mut min = (f32::INFINITY, f32::INFINITY);
        let mut max = (f32::NEG_INFINITY, f32::NEG_INFINITY);
        for g in &sym.graphic {
            for &p in &g.points {
                let w = self.to_world(p, scale);
                min.0 = min.0.min(w.0);
                min.1 = min.1.min(w.1);
                max.0 = max.0.max(w.0);
                max.1 = max.1.max(w.1);
            }
        }
        if !min.0.is_finite() {
            return self.bbox(sym, scale);
        }
        (min.0, min.1, max.0, max.1)
    }
}

