//! 组件包（components/*）加载：component.yaml + symbols/*.yaml → 符号/引脚/默认参数。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::model::scene::Element;
// ── 组件包加载 ──────────────────────────────────────────────────────
#[derive(Debug, Clone, Default)]
pub struct Library {
    pub packages: Vec<Package>,
    by_dir: BTreeMap<String, usize>,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct Package {
    pub dir: String,
    pub id: String,
    pub category: String,
    pub name: String,
    pub name_zh: Option<String>,
    pub symbol: Symbol,
    pub pins: Vec<PinDecl>,
    /// `parameters.*.default`（数值型）——导出 znet/1 时的缺省值。
    pub defaults: BTreeMap<String, f64>,
    /// 参数元数据（单位/范围/描述），用于属性面板编辑。
    pub params: BTreeMap<String, ParamSpec>,
    /// 预编译的 L1/L3 可执行行为模型（`model/behavior.yaml`，缺省为 None）。
    pub behavior: Option<std::sync::Arc<crate::runtime::BehaviorModel>>,
    /// PCB 封装与多变体定义（`component.yaml` 的 `pcb` 节）。
    pub pcb: Option<PcbPackageSpec>,
    /// 3D 外形与网格文件描述（`component.yaml` 的 `model_3d` 节）。
    pub model_3d: Option<Model3DPackageSpec>,
}

/// 单个 PCB 焊盘规格。
#[derive(Debug, Clone, Deserialize)]
#[allow(dead_code)]
pub struct PcbPadSpec {
    pub pin: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    #[serde(default)]
    pub shape: String,
    #[serde(default)]
    pub layer: String,
    #[serde(default)]
    pub drill: f32,
    #[serde(default)]
    pub slot_len: f32,
}

/// 同一个原理图器件的可选 PCB 封装变体（如 R_0402 / R_0603 / R_0805 / R_1206 / R_Axial_THT）。
#[derive(Debug, Clone, Deserialize)]
pub struct PcbVariantSpec {
    pub footprint: String,
    #[serde(default)]
    pub body_mm: [f32; 2],
    #[serde(default)]
    pub size_3d_mm: Option<[f32; 3]>,
    #[serde(default)]
    pub pads: Vec<PcbPadSpec>,
}

/// 器件包级 PCB 配置（默认封装 + 全部可选封装变体）。
#[derive(Debug, Clone, Deserialize)]
pub struct PcbPackageSpec {
    pub footprint: String,
    #[serde(default)]
    pub body_mm: [f32; 2],
    #[serde(default)]
    pub pads: Vec<PcbPadSpec>,
    #[serde(default)]
    pub variants: Vec<PcbVariantSpec>,
}

/// 器件包级 3D 模型配置。
#[derive(Debug, Clone, Deserialize)]
pub struct Model3DPackageSpec {
    #[serde(default)]
    pub file: String,
    #[serde(default)]
    pub shape: String,
    #[serde(default)]
    pub size_mm: [f32; 3],
    #[serde(default)]
    pub color: String,
}

impl Package {
    /// 按当前语言返回组件显示名（优先使用 `component.yaml` 中的 `name_zh`）。
    pub fn display_name(&self, lang: crate::app::settings::Lang) -> String {
        crate::i18n::component_name(lang, &self.id, &self.name, self.name_zh.as_deref())
    }
}

/// 组件包参数的元数据。
#[derive(Debug, Clone, Default)]
#[allow(dead_code)]
pub struct ParamSpec {
    pub name: String,
    pub unit: String,
    pub default: f64,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub description: String,
}

impl ParamSpec {
    /// 步进器一次的增量（按量级自适应）。
    pub fn step(&self) -> f64 {
        if self.default >= 100.0 {
            10.0
        } else if self.default >= 1.0 {
            1.0
        } else if self.default > 0.0 {
            self.default / 10.0
        } else {
            0.1
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Symbol {
    pub name: String,
    /// 已展开成折线的图元（rect→4 点、circle→采样点、arc→采样点）。
    pub graphic: Vec<Graphic>,
    pub pins: Vec<SymPin>,
}

#[derive(Debug, Clone)]
pub struct Graphic {
    pub layer: Layer,
    pub points: Vec<(f32, f32)>,
    pub closed: bool,
    pub text: Option<String>,
    pub text_at: (f32, f32),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Layer {
    Body,
    Background,
    Foreground,
}

#[derive(Debug, Clone)]
pub struct SymPin {
    pub id: String,
    pub at: (f32, f32),
    pub rotation: i32,
    pub length: f32,
    pub hidden: bool,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct PinDecl {
    pub id: String,
    pub name: String,
    pub number: String,
}

impl Library {
    /// 扫 `root/components/*/component.yaml`（跳过没有符号的包）。
    pub fn load(root: &Path) -> Self {
        Self::load_with_extras(root, &[])
    }

    /// 扫 `root/components/*` 并追加用户导入的额外器件包目录；按 `pkg.dir` 去重（后者覆盖前者）。
    pub fn load_with_extras(root: &Path, extra_dirs: &[PathBuf]) -> Self {
        let mut packages = Vec::new();
        let mut by_dir = BTreeMap::new();
        let mut insert_pkg = |pkg: Package| {
            if let Some(&idx) = by_dir.get(&pkg.dir) {
                packages[idx] = pkg;
            } else {
                by_dir.insert(pkg.dir.clone(), packages.len());
                packages.push(pkg);
            }
        };

        let dir = if root.join("components").is_dir() {
            root.join("components")
        } else {
            root.to_path_buf()
        };
        let mut entries: Vec<PathBuf> = std::fs::read_dir(&dir)
            .map(|rd| rd.flatten().map(|e| e.path()).collect())
            .unwrap_or_default();
        entries.sort();
        for comp_dir in entries {
            if !comp_dir.is_dir() {
                continue;
            }
            if let Ok(pkg) = load_package_from_dir(&comp_dir) {
                insert_pkg(pkg);
            }
        }

        for extra in extra_dirs {
            if extra.join("component.yaml").is_file() {
                if let Ok(pkg) = load_package_from_dir(extra) {
                    insert_pkg(pkg);
                }
            } else if extra.is_dir() {
                let mut sub_entries: Vec<PathBuf> = std::fs::read_dir(extra)
                    .map(|rd| rd.flatten().map(|e| e.path()).collect())
                    .unwrap_or_default();
                sub_entries.sort();
                for sub in sub_entries {
                    if sub.is_dir() && sub.join("component.yaml").is_file() {
                        if let Ok(pkg) = load_package_from_dir(&sub) {
                            insert_pkg(pkg);
                        }
                    }
                }
            }
        }

        // 内置特定型号 MCU（与 zs 仿真运行时支持的真实芯片型号对应）
        for mcu in crate::model::mcu_catalog::builtin_mcu_packages() {
            if !by_dir.contains_key(&mcu.dir) {
                by_dir.insert(mcu.dir.clone(), packages.len());
                packages.push(mcu);
            }
        }
        Self { packages, by_dir }
    }

    /// 校验并加载单个元器件包目录（强制校验 `component.yaml`、`symbols/*.yaml` 及 1U=5 单位网格与边缘引脚契约）。
    pub fn validate_package_dir(pkg_dir: &Path) -> Result<Package, String> {
        if !pkg_dir.is_dir() {
            return Err(format!("元器件包目录不存在：{}", pkg_dir.display()));
        }
        let pkg = load_package_from_dir(pkg_dir)?;
        if pkg.symbol.graphic.is_empty() {
            return Err(format!("{}: 符号缺少图元", pkg.dir));
        }
        let mut bx0 = f32::INFINITY;
        let mut by0 = f32::INFINITY;
        let mut bx1 = f32::NEG_INFINITY;
        let mut by1 = f32::NEG_INFINITY;
        for g in &pkg.symbol.graphic {
            for &(x, y) in &g.points {
                bx0 = bx0.min(x);
                by0 = by0.min(y);
                bx1 = bx1.max(x);
                by1 = by1.max(y);
            }
        }
        if !bx0.is_finite() {
            return Err(format!("{}: 符号几何无效", pkg.dir));
        }
        for pin in &pkg.symbol.pins {
            if (pin.at.0 / 5.0 - (pin.at.0 / 5.0).round()).abs() >= 1e-3
                || (pin.at.1 / 5.0 - (pin.at.1 / 5.0).round()).abs() >= 1e-3
            {
                return Err(format!(
                    "{}.{}: 引脚坐标 {:?} 必须是 1U (=5) 整倍数",
                    pkg.dir, pin.id, pin.at
                ));
            }
            if pin.length < 5.0 - 1e-3 || pin.length > 7.5 + 1e-3 {
                return Err(format!(
                    "{}.{}: 引脚长度 {} 越界（应为 5.0..=7.5）",
                    pkg.dir, pin.id, pin.length
                ));
            }
            let dir = crate::model::rotate((pin.length, 0.0), pin.rotation);
            let root_pt = (pin.at.0 + dir.0, pin.at.1 + dir.1);
            if root_pt.0 < bx0 - 0.5
                || root_pt.0 > bx1 + 0.5
                || root_pt.1 < by0 - 0.5
                || root_pt.1 > by1 + 0.5
            {
                return Err(format!(
                    "{}.{}: 引脚根部 {:?} 未接在本体 [{bx0}..{bx1}, {by0}..{by1}] 边缘",
                    pkg.dir, pin.id, root_pt
                ));
            }
        }
        Ok(pkg)
    }

    pub fn get(&self, dir: &str) -> Option<&Package> {
        self.by_dir.get(dir).map(|i| &self.packages[*i])
    }
}

fn load_package_from_dir(comp_dir: &Path) -> Result<Package, String> {
    let meta_path = comp_dir.join("component.yaml");
    let meta_src = std::fs::read_to_string(&meta_path)
        .map_err(|e| format!("读取 {} 失败：{e}", meta_path.display()))?;
    let meta = serde_yaml::from_str::<ComponentYaml>(&meta_src)
        .map_err(|e| format!("解析 {} 失败：{e}", meta_path.display()))?;
    let sym_ref = meta
        .symbols
        .as_ref()
        .and_then(|s| s.first())
        .ok_or_else(|| format!("{} 缺少 symbols 声明", meta_path.display()))?;
    let sym_path = comp_dir.join(&sym_ref.file);
    let sym_src = std::fs::read_to_string(&sym_path)
        .map_err(|e| format!("读取符号 {} 失败：{e}", sym_path.display()))?;
    let sym_yaml = serde_yaml::from_str::<SymbolYaml>(&sym_src)
        .map_err(|e| format!("解析符号 {} 失败：{e}", sym_path.display()))?;
    let symbol = sym_yaml.symbol.into_symbol();
    let pins = meta
        .pins
        .iter()
        .map(|p| PinDecl {
            id: p.id.clone(),
            name: p.name.clone().unwrap_or_else(|| p.id.clone()),
            number: p.number.clone().unwrap_or_default(),
        })
        .collect();
    let defaults = meta
        .parameters
        .as_ref()
        .map(|m| {
            m.iter()
                .filter_map(|(k, v)| v.default.as_ref().and_then(|d| d.as_f64()).map(|d| (k.clone(), d)))
                .collect()
        })
        .unwrap_or_default();
    let params: BTreeMap<String, ParamSpec> = meta
        .parameters
        .as_ref()
        .map(|m| {
            m.iter()
                .filter_map(|(k, v)| {
                    let default = v.default.as_ref().and_then(|d| d.as_f64())?;
                    Some((
                        k.clone(),
                        ParamSpec {
                            name: k.clone(),
                            unit: v.unit.clone().unwrap_or_default(),
                            default,
                            min: v.min,
                            max: v.max,
                            description: v.description.clone().unwrap_or_default(),
                        },
                    ))
                })
                .collect()
        })
        .unwrap_or_default();
    let category = meta
        .component
        .category
        .unwrap_or_else(|| meta.component.id.split('.').next().unwrap_or("other").to_string());
    let behavior = crate::runtime::BehaviorModel::load_package(comp_dir, meta.model.as_ref());
    Ok(Package {
        dir: comp_dir
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default(),
        id: meta.component.id,
        category,
        name: meta.component.name,
        name_zh: meta.component.name_zh,
        symbol,
        pins,
        defaults,
        params,
        behavior,
        pcb: meta.pcb,
        model_3d: meta.model_3d,
    })
}

// ── YAML 反序列化形状（只取用到的字段）──────────────────────────────
#[derive(Deserialize)]
struct ComponentYaml {
    component: ComponentHead,
    #[serde(default)]
    model: Option<crate::runtime::ModelDecl>,
    #[serde(default)]
    pins: Vec<PinYaml>,
    #[serde(default)]
    symbols: Option<Vec<SymbolRef>>,
    #[serde(default)]
    parameters: Option<BTreeMap<String, ParamYaml>>,
    #[serde(default)]
    pcb: Option<PcbPackageSpec>,
    #[serde(default)]
    model_3d: Option<Model3DPackageSpec>,
}

#[derive(Deserialize)]
struct ParamYaml {
    /// 可能是数字（quantity）或字符串（enum），只要数字进 defaults。
    #[serde(default)]
    default: Option<serde_yaml::Value>,
    #[serde(default)]
    unit: Option<String>,
    #[serde(default)]
    min: Option<f64>,
    #[serde(default)]
    max: Option<f64>,
    #[serde(default)]
    description: Option<String>,
}

#[derive(Deserialize)]
struct ComponentHead {
    id: String,
    #[serde(default)]
    category: Option<String>,
    name: String,
    #[serde(default)]
    name_zh: Option<String>,
}

#[derive(Deserialize)]
struct PinYaml {
    id: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    number: Option<String>,
}

#[derive(Deserialize)]
struct SymbolRef {
    file: String,
}

#[derive(Deserialize)]
struct SymbolYaml {
    symbol: SymbolBody,
}

#[derive(Deserialize)]
struct SymbolBody {
    #[serde(default)]
    name: String,
    #[serde(default, alias = "graphic")]
    graphics: Vec<GraphicYaml>,
    #[serde(default)]
    pins: Vec<PinYaml2>,
}

#[derive(Deserialize)]
struct GraphicYaml {
    #[serde(alias = "kind")]
    shape: String,
    #[serde(default)]
    layer: Option<String>,
    #[serde(default)]
    at: Option<Vec<f32>>,
    #[serde(default)]
    size: Option<Vec<f32>>,
    #[serde(default)]
    from: Option<Vec<f32>>,
    #[serde(default)]
    to: Option<Vec<f32>>,
    #[serde(default)]
    points: Option<Vec<Vec<f32>>>,
    #[serde(default)]
    text: Option<String>,
}

#[derive(Deserialize)]
struct PinYaml2 {
    id: String,
    at: Vec<f32>,
    #[serde(default)]
    rotation: Option<f32>,
    #[serde(default)]
    length: Option<f32>,
    #[serde(default)]
    hidden: bool,
}

impl SymbolBody {
    fn into_symbol(self) -> Symbol {
        let mut graphic = Vec::new();
        for g in self.graphics {
            let layer = match g.layer.as_deref() {
                Some("background") => Layer::Background,
                Some("foreground") => Layer::Foreground,
                _ => Layer::Body,
            };
            let at = g.at.unwrap_or_default();
            let size = g.size.unwrap_or_default();
            let from = g.from.unwrap_or_default();
            let to = g.to.unwrap_or_default();
            let (points, closed) = match g.shape.as_str() {
                "rect" if at.len() >= 2 && size.len() >= 2 => (
                    vec![
                        (at[0], at[1]),
                        (at[0] + size[0], at[1]),
                        (at[0] + size[0], at[1] + size[1]),
                        (at[0], at[1] + size[1]),
                    ],
                    true,
                ),
                "rect" if from.len() >= 2 && to.len() >= 2 => (
                    vec![
                        (from[0], from[1]),
                        (to[0], from[1]),
                        (to[0], to[1]),
                        (from[0], to[1]),
                    ],
                    true,
                ),
                "polyline" => (
                    g.points
                        .unwrap_or_default()
                        .into_iter()
                        .filter(|p| p.len() >= 2)
                        .map(|p| (p[0], p[1]))
                        .collect(),
                    false,
                ),
                "circle" if at.len() >= 2 && !size.is_empty() => {
                    let r = size[0];
                    let pts = (0..32)
                        .map(|i| {
                            let a = i as f32 / 32.0 * std::f32::consts::TAU;
                            (at[0] + r * a.cos(), at[1] + r * a.sin())
                        })
                        .collect();
                    (pts, true)
                }
                "arc" if at.len() >= 2 && !size.is_empty() => {
                    let r = size[0];
                    let pts = (0..12)
                        .map(|i| {
                            let a = i as f32 / 12.0 * std::f32::consts::FRAC_PI_2;
                            (at[0] + r * a.cos(), at[1] + r * a.sin())
                        })
                        .collect();
                    (pts, false)
                }
                _ => (Vec::new(), false),
            };
            graphic.push(Graphic {
                layer,
                points,
                closed,
                text: g.text,
                text_at: if at.len() >= 2 { (at[0], at[1]) } else { (0.0, 0.0) },
            });
        }
        let pins = self
            .pins
            .into_iter()
            .map(|p| SymPin {
                id: p.id,
                at: (p.at.first().copied().unwrap_or(0.0), p.at.get(1).copied().unwrap_or(0.0)),
                rotation: p.rotation.unwrap_or(0.0) as i32,
                length: p.length.unwrap_or(0.0),
                hidden: p.hidden,
            })
            .collect();
        Symbol {
            name: self.name,
            graphic,
            pins,
        }
    }
}


impl Library {
    /// 组件包符号的借用版（热路径用，避免每帧 clone）。MCU 按场景引脚动态生成，返回 `None` 走 `builtin_mcu_symbol`。
    pub fn symbol_ref(&self, element: &Element) -> Option<&Symbol> {
        if crate::model::mcu_catalog::is_mcu_component(&element.component) {
            return None;
        }
        self.get(&element.component).map(|pkg| &pkg.symbol)
    }

    pub fn symbol_for(&self, element: &Element) -> Symbol {
        self.symbol_ref(element)
            .cloned()
            .unwrap_or_else(|| builtin_mcu_symbol(element))
    }
}

/// 场景里的 MCU 符号：按 `el.pins`（或该型号默认引脚）动态生成方块符号。
pub(crate) fn builtin_mcu_symbol(el: &Element) -> Symbol {
    crate::model::mcu_catalog::symbol_for_mcu_element(el)
}

#[cfg(test)]
mod geometry_gate_tests {
    use super::*;

    /// 硬门禁：所有元器件包（含所有内置 MCU 与显示屏）必须满足单位网格契约（1U = 5 符号单位 = 20px）：
    /// 1) 所有引脚坐标严格落在 1U 整网格点上；
    /// 2) 引脚长度统一为 1U（电容内部到极板为 1.5U，绝不超过 7.5），杜绝 4-5 格超长引脚；
    /// 3) 引脚根部精确落在元件本体边界上（绝不悬空）。
    #[test]
    fn all_packages_obey_unit_grid_and_edge_pin_contract() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
        let lib = Library::load(&root);
        assert!(lib.packages.len() >= 100, "应加载全部 100+ 器件包，实际 {}", lib.packages.len());
        for pkg in &lib.packages {
            let mut bx0 = f32::INFINITY;
            let mut by0 = f32::INFINITY;
            let mut bx1 = f32::NEG_INFINITY;
            let mut by1 = f32::NEG_INFINITY;
            for g in &pkg.symbol.graphic {
                for &(x, y) in &g.points {
                    bx0 = bx0.min(x);
                    by0 = by0.min(y);
                    bx1 = bx1.max(x);
                    by1 = by1.max(y);
                }
            }
            for pin in &pkg.symbol.pins {
                assert!(
                    (pin.at.0 / 5.0 - (pin.at.0 / 5.0).round()).abs() < 1e-3
                        && (pin.at.1 / 5.0 - (pin.at.1 / 5.0).round()).abs() < 1e-3,
                    "{}.{}: 引脚坐标 {:?} 必须是 1U (=5) 整倍数",
                    pkg.dir,
                    pin.id,
                    pin.at
                );
                assert!(
                    pin.length >= 5.0 - 1e-3 && pin.length <= 7.5 + 1e-3,
                    "{}.{}: 引脚长度 {} 越界（应为 1U=5，电容最多 7.5）",
                    pkg.dir,
                    pin.id,
                    pin.length
                );
                let dir = crate::model::rotate((pin.length, 0.0), pin.rotation);
                let root_pt = (pin.at.0 + dir.0, pin.at.1 + dir.1);
                assert!(
                    root_pt.0 >= bx0 - 0.5 && root_pt.0 <= bx1 + 0.5 && root_pt.1 >= by0 - 0.5 && root_pt.1 <= by1 + 0.5,
                    "{}.{}: 引脚根部 {:?} 未接在本体 [{bx0}..{bx1}, {by0}..{by1}] 边缘",
                    pkg.dir,
                    pin.id,
                    root_pt
                );
            }
        }
    }

    #[test]
    fn wasm_plugin_template_validates_and_loads_with_extras() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
        let tpl = root.join("examples/wasm-plugin-template");
        let validated = Library::validate_package_dir(&tpl).expect("wasm-plugin-template 应通过校验");
        assert_eq!(validated.id, "plugin.wasm_comparator");
        assert!(
            validated.behavior.as_ref().and_then(|b| b.wasm_module.as_ref()).is_some(),
            "应通过 BehaviorModel::load_package 加载 model/model.wasm"
        );
        let lib = Library::load_with_extras(&root, &[tpl]);
        let pkg = lib.get("wasm-plugin-template").expect("extras 包应在库中");
        assert!(pkg.behavior.as_ref().and_then(|b| b.wasm_module.as_ref()).is_some());
    }
}


