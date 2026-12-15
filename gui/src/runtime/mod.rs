//! 元器件可执行模型运行时（L1 进程内编译表达式 + L3 常驻插件 + 坐标归一化动态渲染 + 交互控件）。

pub mod expr;
pub mod isa;
pub mod protocol;
pub mod wasm;
pub mod worker;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::Deserialize;

use crate::model::library::Library;
use crate::model::scene::Scene;
use crate::runtime::expr::{format_template, EvalCtx, Expr};
use crate::runtime::worker::{StdioWorker, WorkerRequest};

/// 交互控件种类（同时支持画布点击与右侧属性面板控制）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ControlKind {
    Toggle,
    Button,
    Slider,
}

#[derive(Debug, Clone)]
pub struct ControlSpec {
    pub id: String,
    pub label: String,
    pub kind: ControlKind,
    pub default: f64,
    pub min: f64,
    pub max: f64,
    /// 可选：归一化到元件 `body_bbox` 的画布交互热区 `[x, y, w, h] ∈ [0..1]`。
    pub rect: Option<[f32; 4]>,
}

/// 已求值的动态渲染原语（坐标全部归一化到元件本体 `body_bbox` `[0..1]`）。
#[derive(Debug, Clone)]
pub enum SurfacePrim {
    Rect {
        rect: [f32; 4],
        color: u32,
        border: Option<u32>,
    },
    Led {
        cx: f32,
        cy: f32,
        r: f32,
        rgb: u32,
        on: bool,
    },
    Bar {
        rect: [f32; 4],
        ratio: f32,
        color: u32,
        bg: u32,
    },
    Text {
        x: f32,
        y: f32,
        size: f32,
        color: u32,
        text: String,
    },
    Seg7 {
        rect: [f32; 4],
        mask: u8, // bit0..6 = a..g, bit7 = dp
        color: u32,
    },
}

#[derive(Debug, Clone)]
enum CompiledSurface {
    Rect {
        rect: [f32; 4],
        color: u32,
        border: Option<u32>,
    },
    Led {
        cx: f32,
        cy: f32,
        r: f32,
        r_expr: Expr,
        g_expr: Expr,
        b_expr: Expr,
        on_expr: Expr,
    },
    Bar {
        rect: [f32; 4],
        value_expr: Expr,
        min: f64,
        max: f64,
        color: u32,
        bg: u32,
    },
    Text {
        x: f32,
        y: f32,
        size: f32,
        color: u32,
        template: String,
    },
    Seg7 {
        rect: [f32; 4],
        segs: [Expr; 8],
        color: u32,
    },
}

/// `component.yaml` 中的可选 `model:` 声明（支持 L1 behavior.yaml / L2 model.wasm / L3 worker / mcu）。
#[derive(Debug, Clone, Default, Deserialize)]
#[allow(dead_code)]
pub struct ModelDecl {
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub file: Option<String>,
    #[serde(default)]
    pub exec: Option<Vec<String>>,
    #[serde(default)]
    #[allow(dead_code)]
    pub arch: Option<String>,
    #[serde(default)]
    #[allow(dead_code)]
    pub clock_hz: Option<u64>,
    #[serde(default)]
    #[allow(dead_code)]
    pub io_v: Option<f64>,
}

/// 单个组件包预编译后的可执行模型（加载组件库时编译一次，全程共享 `Arc`）。
#[derive(Debug, Clone)]
pub struct BehaviorModel {
    pub wakeup_ms: u64,
    pub controls: Vec<ControlSpec>,
    pub init_state: BTreeMap<String, f64>,
    pub outputs: Vec<(String, Expr)>,
    surfaces: Vec<CompiledSurface>,
    pub worker_exec: Option<(Vec<String>, PathBuf)>,
    pub wasm_module: Option<Arc<wasm::WasmModule>>,
}

#[derive(Debug, Deserialize)]
struct BehaviorYaml {
    #[serde(default)]
    wakeup_ms: u64,
    #[serde(default)]
    controls: Vec<ControlYaml>,
    #[serde(default)]
    state: BTreeMap<String, f64>,
    #[serde(default)]
    outputs: BTreeMap<String, String>,
    #[serde(default)]
    surface: Vec<SurfaceYaml>,
    #[serde(default)]
    worker_exec: Option<Vec<String>>,
}

#[derive(Debug, Deserialize)]
struct ControlYaml {
    id: String,
    label: String,
    kind: ControlKind,
    #[serde(default)]
    default: f64,
    #[serde(default)]
    min: f64,
    #[serde(default = "default_one")]
    max: f64,
    #[serde(default)]
    rect: Option<[f32; 4]>,
}

fn default_one() -> f64 {
    1.0
}

#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
enum SurfaceYaml {
    Rect {
        rect: [f32; 4],
        color: String,
        #[serde(default)]
        border: Option<String>,
    },
    Led {
        cx: f32,
        cy: f32,
        r: f32,
        #[serde(default = "default_expr_zero")]
        r_expr: String,
        #[serde(default = "default_expr_one")]
        g_expr: String,
        #[serde(default = "default_expr_zero")]
        b_expr: String,
        #[serde(default = "default_expr_one")]
        on_expr: String,
    },
    Bar {
        rect: [f32; 4],
        value_expr: String,
        #[serde(default)]
        min: f64,
        #[serde(default = "default_one")]
        max: f64,
        color: String,
        #[serde(default = "default_bar_bg")]
        bg: String,
    },
    Text {
        x: f32,
        y: f32,
        #[serde(default = "default_text_sz")]
        size: f32,
        #[serde(default = "default_text_col")]
        color: String,
        text: String,
    },
    Seg7 {
        rect: [f32; 4],
        #[serde(default = "default_seg_a")]
        a: String,
        #[serde(default = "default_seg_b")]
        b: String,
        #[serde(default = "default_seg_c")]
        c: String,
        #[serde(default = "default_seg_d")]
        d: String,
        #[serde(default = "default_seg_e")]
        e: String,
        #[serde(default = "default_seg_f")]
        f: String,
        #[serde(default = "default_seg_g")]
        g: String,
        #[serde(default = "default_seg_dp")]
        dp: String,
        #[serde(default = "default_seg_col")]
        color: String,
    },
}

fn default_expr_zero() -> String { "0".into() }
fn default_expr_one() -> String { "1".into() }
fn default_bar_bg() -> String { "#161b22".into() }
fn default_text_sz() -> f32 { 0.16 }
fn default_text_col() -> String { "#3fb950".into() }
fn default_seg_a() -> String { "high('a')".into() }
fn default_seg_b() -> String { "high('b')".into() }
fn default_seg_c() -> String { "high('c')".into() }
fn default_seg_d() -> String { "high('d')".into() }
fn default_seg_e() -> String { "high('e')".into() }
fn default_seg_f() -> String { "high('f')".into() }
fn default_seg_g() -> String { "high('g')".into() }
fn default_seg_dp() -> String { "high('dp')".into() }
fn default_seg_col() -> String { "#ff4d4f".into() }

fn parse_hex_color(s: &str) -> u32 {
    let hex = s.trim().trim_start_matches('#');
    u32::from_str_radix(hex, 16).unwrap_or(0x3fb950)
}

impl BehaviorModel {
    pub fn load(path: &Path, pkg_dir: &Path) -> Option<Arc<Self>> {
        let src = std::fs::read_to_string(path).ok()?;
        let y: BehaviorYaml = serde_yaml::from_str(&src).ok()?;
        let controls = y
            .controls
            .into_iter()
            .map(|c| ControlSpec {
                id: c.id,
                label: c.label,
                kind: c.kind,
                default: c.default,
                min: c.min,
                max: c.max,
                rect: c.rect,
            })
            .collect();
        let mut outputs = Vec::new();
        for (pin, expr_s) in y.outputs {
            if let Ok(e) = Expr::parse(&expr_s) {
                outputs.push((pin, e));
            }
        }
        let mut surfaces = Vec::new();
        for s in y.surface {
            match s {
                SurfaceYaml::Rect { rect, color, border } => surfaces.push(CompiledSurface::Rect {
                    rect,
                    color: parse_hex_color(&color),
                    border: border.as_deref().map(parse_hex_color),
                }),
                SurfaceYaml::Led { cx, cy, r, r_expr, g_expr, b_expr, on_expr } => {
                    surfaces.push(CompiledSurface::Led {
                        cx,
                        cy,
                        r,
                        r_expr: Expr::parse(&r_expr).unwrap_or(Expr::Num(0.0)),
                        g_expr: Expr::parse(&g_expr).unwrap_or(Expr::Num(1.0)),
                        b_expr: Expr::parse(&b_expr).unwrap_or(Expr::Num(0.0)),
                        on_expr: Expr::parse(&on_expr).unwrap_or(Expr::Num(1.0)),
                    });
                }
                SurfaceYaml::Bar { rect, value_expr, min, max, color, bg } => {
                    surfaces.push(CompiledSurface::Bar {
                        rect,
                        value_expr: Expr::parse(&value_expr).unwrap_or(Expr::Num(0.0)),
                        min,
                        max,
                        color: parse_hex_color(&color),
                        bg: parse_hex_color(&bg),
                    });
                }
                SurfaceYaml::Text { x, y, size, color, text } => surfaces.push(CompiledSurface::Text {
                    x,
                    y,
                    size,
                    color: parse_hex_color(&color),
                    template: text,
                }),
                SurfaceYaml::Seg7 { rect, a, b, c, d, e, f, g, dp, color } => {
                    let p = |s: &str| Expr::parse(s).unwrap_or(Expr::Num(0.0));
                    surfaces.push(CompiledSurface::Seg7 {
                        rect,
                        segs: [p(&a), p(&b), p(&c), p(&d), p(&e), p(&f), p(&g), p(&dp)],
                        color: parse_hex_color(&color),
                    });
                }
            }
        }
        let worker_exec = y.worker_exec.map(|v| (v, pkg_dir.to_path_buf()));
        Some(Arc::new(Self {
            wakeup_ms: y.wakeup_ms,
            controls,
            init_state: y.state,
            outputs,
            surfaces,
            worker_exec,
            wasm_module: None,
        }))
    }

    /// 统一加载组件包内的 L1 (`behavior.yaml`)、L2 (`model.wasm`) 或 L3 (`worker`) 可执行模型。
    #[allow(dead_code)]
    pub fn load_package(comp_dir: &Path, model_decl: Option<&ModelDecl>) -> Option<Arc<Self>> {
        let kind = model_decl.map(|m| m.kind.as_str()).unwrap_or("");
        let decl_file = model_decl.and_then(|m| m.file.as_deref());

        let behavior_path = if kind == "behavior" {
            decl_file.map(|f| comp_dir.join(f)).unwrap_or_else(|| comp_dir.join("model/behavior.yaml"))
        } else {
            comp_dir.join("model/behavior.yaml")
        };

        let mut model = if behavior_path.is_file() {
            let loaded = Self::load(&behavior_path, comp_dir)?;
            (*loaded).clone()
        } else {
            Self {
                wakeup_ms: 0,
                controls: Vec::new(),
                init_state: BTreeMap::new(),
                outputs: Vec::new(),
                surfaces: Vec::new(),
                worker_exec: None,
                wasm_module: None,
            }
        };

        if let Some(decl) = model_decl {
            if matches!(decl.kind.as_str(), "worker" | "mcu") {
                if let Some(exec) = &decl.exec {
                    if !exec.is_empty() {
                        model.worker_exec = Some((exec.clone(), comp_dir.to_path_buf()));
                    }
                }
            }
        }

        let wasm_path = if kind == "wasm" {
            Some(decl_file.map(|f| comp_dir.join(f)).unwrap_or_else(|| comp_dir.join("model/model.wasm")))
        } else {
            let cand = comp_dir.join("model/model.wasm");
            cand.is_file().then_some(cand)
        };

        if let Some(wp) = wasm_path {
            match wasm::WasmModule::from_file(&wp) {
                Ok(m) => {
                    let arc_m = Arc::new(m);
                    // Load-time ABI check (`E-Y4011` / data bounds)
                    if wasm::WasmInstance::instantiate(arc_m.clone()).is_err() {
                        if kind == "wasm" {
                            return None;
                        }
                    } else {
                        model.wasm_module = Some(arc_m);
                    }
                }
                Err(_) if kind == "wasm" => return None,
                Err(_) => {}
            }
        }

        if !behavior_path.is_file() && model.wasm_module.is_none() && model.worker_exec.is_none() {
            return None;
        }
        Some(Arc::new(model))
    }
}

/// 单个元件实例的运行时状态。
#[derive(Default)]
pub struct ComponentInstance {
    pub controls: BTreeMap<String, f64>,
    pub state: BTreeMap<String, f64>,
    pub last_pins: BTreeMap<String, f64>,
    pub pin_outputs: BTreeMap<String, f64>,
    pub surface: Vec<SurfacePrim>,
    pub terminal_lines: Vec<String>,
    pub dirty: bool,
    worker: Option<StdioWorker>,
    wasm: Option<wasm::WasmInstance>,
}

/// 全场景事件驱动元器件运行时（按元件 ID 持有状态，零无效轮询）。
#[derive(Default)]
pub struct ComponentRuntime {
    pub instances: BTreeMap<String, ComponentInstance>,
    /// 经元件输出驱动合成后的网络电压缓存。
    pub net_voltages: BTreeMap<String, f64>,
}

impl ComponentRuntime {
    /// 更新协议器件（`uart-sim` / `rs485-sim` / `can-sim` / `i2c-analyzer` / `spi-analyzer`）的动态终端行。
    pub fn set_terminal_lines(&mut self, el_id: &str, lines: Vec<String>) {
        let inst = self.instances.entry(el_id.to_string()).or_default();
        inst.terminal_lines = lines;
        inst.dirty = true;
    }

    /// 获取或初始化元件控件值。
    pub fn control_value(&self, el_id: &str, ctrl_id: &str, default: f64) -> f64 {
        self.instances
            .get(el_id)
            .and_then(|i| i.controls.get(ctrl_id).copied())
            .unwrap_or(default)
    }

    /// 用户操作控件（点击开关/按键/滑块）：标记该元件为脏，立即触发增量求值。
    pub fn set_control(&mut self, el_id: &str, ctrl_id: &str, val: f64) {
        let inst = self.instances.entry(el_id.to_string()).or_default();
        inst.controls.insert(ctrl_id.to_string(), val);
        inst.dirty = true;
    }

    /// 事件驱动步进：把节点电压输入各元件，做最多 3 轮拓扑收敛，更新输出引脚与动态渲染表面。
    pub fn evaluate_scene(
        &mut self,
        scene: &Scene,
        lib: &Library,
        base_nodes: &BTreeMap<String, f64>,
        t_us: u64,
    ) {
        let t_ms = t_us as f64 / 1000.0;
        let mut nets = base_nodes.clone();
        // 直流电源/电池在无仿真轨迹时也能直接点亮下游交互器件
        for el in &scene.elements {
            if el.component == "dc-source" || el.component == "battery" {
                let v = el.params.get("voltage").copied().unwrap_or(if el.component == "battery" { 3.7 } else { 5.0 });
                if let Some(net) = el.pins.get("pos") {
                    nets.entry(net.clone()).or_insert(v);
                }
                if let Some(net) = el.pins.get("neg") {
                    nets.entry(net.clone()).or_insert(0.0);
                }
            }
        }
        nets.entry("GND".into()).or_insert(0.0);

        // 最多 3 轮事件传播（支持稳压器 → 逻辑门 → 数码管/万用表级联）
        for pass in 0..3 {
            let mut any_changed = false;
            for el in &scene.elements {
                let Some(pkg) = lib.get(&el.component) else { continue };
                let Some(model) = &pkg.behavior else { continue };

                let inst = self.instances.entry(el.id.clone()).or_insert_with(|| {
                    let mut controls = BTreeMap::new();
                    for c in &model.controls {
                        controls.insert(c.id.clone(), c.default);
                    }
                    ComponentInstance {
                        controls,
                        state: model.init_state.clone(),
                        last_pins: BTreeMap::new(),
                        pin_outputs: BTreeMap::new(),
                        surface: Vec::new(),
                        terminal_lines: Vec::new(),
                        dirty: true,
                        worker: None,
                        wasm: None,
                    }
                });

                // 收集引脚输入电压并检查是否发生 >10mV 变化
                let mut cur_pins = BTreeMap::new();
                let mut pin_changed = false;
                for p in &pkg.pins {
                    let v = el.pins.get(&p.id).and_then(|n| nets.get(n).copied()).unwrap_or(0.0);
                    let prev = inst.last_pins.get(&p.id).copied().unwrap_or(f64::NAN);
                    if prev.is_nan() || (prev - v).abs() > 0.01 {
                        pin_changed = true;
                    }
                    cur_pins.insert(p.id.clone(), v);
                }
                let periodic = model.wakeup_ms > 0 && pass == 0;
                if !inst.dirty && !pin_changed && !periodic {
                    continue;
                }
                inst.dirty = false;
                inst.last_pins = cur_pins.clone();

                // 合并包默认参数与场景实例参数
                let mut params = pkg.defaults.clone();
                for (k, v) in &el.params {
                    params.insert(k.clone(), *v);
                }

                inst.pin_outputs.clear();

                // 若配置了 L3 常驻外部进程插件，先调用外部插件
                if let Some((ref argv, ref cwd)) = model.worker_exec {
                    if inst.worker.is_none() {
                        inst.worker = StdioWorker::spawn(argv, cwd).ok();
                    }
                    if let Some(ref mut w) = inst.worker {
                        let req = WorkerRequest { t_us, pins: &cur_pins, params: &params, controls: &inst.controls };
                        if let Ok(resp) = w.step(&req) {
                            for (pin, v) in resp.pins_out {
                                if !v.is_nan() {
                                    inst.pin_outputs.insert(pin.clone(), v);
                                    cur_pins.insert(pin.clone(), v);
                                    if let Some(net) = el.pins.get(&pin) {
                                        if nets.get(net).map(|&old| (old - v).abs() > 0.01).unwrap_or(true) {
                                            nets.insert(net.clone(), v);
                                            any_changed = true;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                // L2 进程内 WASM 沙箱执行
                if let Some(ref wasm_mod) = model.wasm_module {
                    if inst.wasm.is_none() {
                        inst.wasm = wasm::WasmInstance::instantiate(wasm_mod.clone()).ok();
                    }
                    if let Some(ref mut wi) = inst.wasm {
                        let mut wasm_outs = BTreeMap::new();
                        if wi
                            .step(t_ms, &cur_pins, &params, &inst.controls, &mut inst.state, &mut wasm_outs)
                            .is_ok()
                        {
                            for (pin, v) in wasm_outs {
                                if !v.is_nan() {
                                    inst.pin_outputs.insert(pin.clone(), v);
                                    cur_pins.insert(pin.clone(), v);
                                    if let Some(net) = el.pins.get(&pin) {
                                        if nets.get(net).map(|&old| (old - v).abs() > 0.01).unwrap_or(true) {
                                            nets.insert(net.clone(), v);
                                            any_changed = true;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                // L1 进程内编译表达式求值
                let ctx = EvalCtx {
                    pins: &cur_pins,
                    params: &params,
                    controls: &inst.controls,
                    state: &inst.state,
                    t_ms,
                };
                for (pin, expr) in &model.outputs {
                    let v = expr.eval(&ctx);
                    if !v.is_nan() {
                        inst.pin_outputs.insert(pin.clone(), v);
                        if let Some(net) = el.pins.get(pin) {
                            if nets.get(net).map(|&old| (old - v).abs() > 0.01).unwrap_or(true) {
                                nets.insert(net.clone(), v);
                                any_changed = true;
                            }
                        }
                    }
                }
                // 把本元件刚产生的输出电压也合入 cur_pins 供自身 surface 渲染使用
                for (pin, v) in &inst.pin_outputs {
                    cur_pins.insert(pin.clone(), *v);
                }
                let ctx_surf = EvalCtx {
                    pins: &cur_pins,
                    params: &params,
                    controls: &inst.controls,
                    state: &inst.state,
                    t_ms,
                };
                inst.surface.clear();
                for s in &model.surfaces {
                    match s {
                        CompiledSurface::Rect { rect, color, border } => {
                            inst.surface.push(SurfacePrim::Rect { rect: *rect, color: *color, border: *border });
                        }
                        CompiledSurface::Led { cx, cy, r, r_expr, g_expr, b_expr, on_expr } => {
                            let on = on_expr.eval(&ctx_surf).abs() >= 1e-6;
                            let rc = (r_expr.eval(&ctx_surf).clamp(0.0, 1.0) * 255.0).round() as u32;
                            let gc = (g_expr.eval(&ctx_surf).clamp(0.0, 1.0) * 255.0).round() as u32;
                            let bc = (b_expr.eval(&ctx_surf).clamp(0.0, 1.0) * 255.0).round() as u32;
                            inst.surface.push(SurfacePrim::Led {
                                cx: *cx,
                                cy: *cy,
                                r: *r,
                                rgb: (rc << 16) | (gc << 8) | bc,
                                on,
                            });
                        }
                        CompiledSurface::Bar { rect, value_expr, min, max, color, bg } => {
                            let v = value_expr.eval(&ctx_surf);
                            let span = (max - min).abs().max(1e-9);
                            let raw = (v - min) / span;
                            let ratio = if raw.is_finite() {
                                raw.clamp(0.0, 1.0) as f32
                            } else {
                                0.0
                            };
                            inst.surface.push(SurfacePrim::Bar { rect: *rect, ratio, color: *color, bg: *bg });
                        }
                        CompiledSurface::Text { x, y, size, color, template } => {
                            inst.surface.push(SurfacePrim::Text {
                                x: *x,
                                y: *y,
                                size: *size,
                                color: *color,
                                text: format_template(template, &ctx_surf),
                            });
                        }
                        CompiledSurface::Seg7 { rect, segs, color } => {
                            let mut mask = 0u8;
                            for (bit, e) in segs.iter().enumerate() {
                                if e.eval(&ctx_surf).abs() >= 1e-6 {
                                    mask |= 1 << bit;
                                }
                            }
                            inst.surface.push(SurfacePrim::Seg7 { rect: *rect, mask, color: *color });
                        }
                    }
                }
                if !inst.terminal_lines.is_empty() {
                    if let Some(last) = inst.terminal_lines.last() {
                        if let Some(SurfacePrim::Text { text, .. }) = inst.surface.iter_mut().rev().find(|p| matches!(p, SurfacePrim::Text { .. })) {
                            *text = last.clone();
                        } else {
                            inst.surface.push(SurfacePrim::Text {
                                x: 0.16,
                                y: 0.56,
                                size: 0.13,
                                color: 0x3fb950,
                                text: last.clone(),
                            });
                        }
                    }
                }
            }
            if !any_changed {
                break;
            }
        }
        self.net_voltages = nets;
    }
}

#[cfg(test)]
mod wasm_runtime_tests {
    use super::*;
    use crate::model::library::{Graphic, Layer, Package, PinDecl, SymPin, Symbol};
    use crate::model::scene::{Element, Sheet};

    #[test]
    fn loads_and_evaluates_example_wasm_plugin_template() {
        let pkg_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../examples/wasm-plugin-template");
        let decl = ModelDecl {
            kind: "wasm".into(),
            file: Some("model/model.wasm".into()),
            ..Default::default()
        };
        let model = BehaviorModel::load_package(&pkg_dir, Some(&decl)).expect("example model.wasm should load");
        assert!(model.wasm_module.is_some());

        // Construct minimal Library containing plugin.wasm_comparator
        let mut lib = Library::default();
        lib.packages.push(Package {
            dir: "wasm-plugin-template".into(),
            id: "plugin.wasm_comparator".into(),
            category: "logic".into(),
            name: "WASM Voltage Comparator".into(),
            name_zh: None,
            symbol: Symbol {
                name: "plugin.wasm_comparator".into(),
                graphic: vec![Graphic {
                    layer: Layer::Body,
                    points: vec![(-10.0, -10.0), (10.0, -10.0), (10.0, 10.0), (-10.0, 10.0)],
                    closed: true,
                    text: None,
                    text_at: (0.0, 0.0),
                }],
                pins: vec![
                    SymPin { id: "vin".into(), at: (-15.0, -5.0), rotation: 0, length: 5.0, hidden: false },
                    SymPin { id: "gnd".into(), at: (-15.0, 5.0), rotation: 0, length: 5.0, hidden: false },
                    SymPin { id: "vout".into(), at: (15.0, 0.0), rotation: 180, length: 5.0, hidden: false },
                ],
            },
            pins: vec![
                PinDecl { id: "vin".into(), name: "VIN".into(), number: "1".into() },
                PinDecl { id: "gnd".into(), name: "GND".into(), number: "2".into() },
                PinDecl { id: "vout".into(), name: "VOUT".into(), number: "3".into() },
            ],
            defaults: [("threshold_v".into(), 2.5)].into_iter().collect(),
            params: BTreeMap::new(),
            behavior: Some(model),
            pcb: None,
            model_3d: None,
        });
        // Also verify Library::get works if we construct a scene via direct Package lookup?
        // Wait: Library.by_dir is private! Let's check how Library exposes lookup.
        let _ = lib;

        // Verify WasmInstance directly on the loaded BehaviorModel with threshold_v = 2.5
        let loaded = BehaviorModel::load_package(&pkg_dir, Some(&decl)).unwrap();
        let wasm_mod = loaded.wasm_module.as_ref().unwrap().clone();
        let mut wi = wasm::WasmInstance::instantiate(wasm_mod).unwrap();

        let params: BTreeMap<String, f64> = [("threshold_v".into(), 2.5)].into_iter().collect();
        let controls = BTreeMap::new();
        let mut state = BTreeMap::new();
        let mut outs = BTreeMap::new();

        // Below threshold: vin = 1.0V -> vout = 0.0V
        let pins_low: BTreeMap<String, f64> = [("vin".into(), 1.0), ("gnd".into(), 0.0)].into_iter().collect();
        wi.step(10.0, &pins_low, &params, &controls, &mut state, &mut outs).unwrap();
        assert!((outs["vout"] - 0.0).abs() < 1e-6);

        // Above threshold: vin = 3.0V -> vout = 3.3V
        outs.clear();
        let pins_high: BTreeMap<String, f64> = [("vin".into(), 3.0), ("gnd".into(), 0.0)].into_iter().collect();
        wi.step(20.0, &pins_high, &params, &controls, &mut state, &mut outs).unwrap();
        assert!((outs["vout"] - 3.3).abs() < 1e-6);

        // Also test ComponentRuntime::evaluate_scene using a temporary component directory under temp_dir
        let tmp_root = std::env::temp_dir().join(format!("zs-wasm-pkg-test-{}", std::process::id()));
        let tmp_pkg = tmp_root.join("components/wasm-comparator");
        let _ = std::fs::remove_dir_all(&tmp_root);
        std::fs::create_dir_all(tmp_pkg.join("symbols")).unwrap();
        std::fs::create_dir_all(tmp_pkg.join("model")).unwrap();
        std::fs::copy(pkg_dir.join("component.yaml"), tmp_pkg.join("component.yaml")).unwrap();
        std::fs::copy(pkg_dir.join("symbols/wasm-comparator.yaml"), tmp_pkg.join("symbols/wasm-comparator.yaml")).unwrap();
        std::fs::copy(pkg_dir.join("model/model.wasm"), tmp_pkg.join("model/model.wasm")).unwrap();

        let mut loaded_lib = Library::load(&tmp_root);
        // Attach BehaviorModel::load_package until Milestone D wires Library::load
        if let Some(pkg) = loaded_lib.packages.iter_mut().find(|p| p.dir == "wasm-comparator") {
            pkg.behavior = Some(loaded);
        }
        let scene = Scene {
            format: "zsch/1".into(),
            sheet: Sheet { w: 400.0, h: 400.0, grid: 20.0, symbol_scale: None },
            elements: vec![Element {
                id: "U1".into(),
                component: "wasm-comparator".into(),
                symbol: "plugin.wasm_comparator".into(),
                x: 100.0,
                y: 100.0,
                rotation: 0,
                mirror: false,
                pins: [("vin".into(), "VIN".into()), ("gnd".into(), "GND".into()), ("vout".into(), "VOUT".into())]
                    .into_iter()
                    .collect(),
                params: [("threshold_v".into(), 2.5)].into_iter().collect(),
                pin_drives: BTreeMap::new(),
                firmware: None,
            footprint: None,
            lcsc: None,
            }],
            nets: BTreeMap::new(),
            values: BTreeMap::new(),
            io_v: Some(3.3),
            net_routes: BTreeMap::new(),
            wire_45: Default::default(),
            net_trunks: BTreeMap::new(),
            net_labels: Vec::new(),
            label_nets: Default::default(),
            net_port_pos: BTreeMap::new(),
            net_label_pos: BTreeMap::new(),
            buses: Vec::new(),
            subsheets: Vec::new(),
            texts: Vec::new(),
            sim_duration_ms: None,
            sim_step_us: None,
            no_connects: std::collections::BTreeSet::new(),
            title_block: None,
            modules: Vec::new(),
            page_name: "主图".into(),
            extra_pages: Vec::new(),
        };
        let mut rt = ComponentRuntime::default();
        let mut nodes_lo = BTreeMap::new();
        nodes_lo.insert("VIN".into(), 1.2);
        rt.evaluate_scene(&scene, &loaded_lib, &nodes_lo, 1000);
        assert!((rt.net_voltages["VOUT"] - 0.0).abs() < 1e-6);

        let mut nodes_hi = BTreeMap::new();
        nodes_hi.insert("VIN".into(), 3.0);
        rt.evaluate_scene(&scene, &loaded_lib, &nodes_hi, 2000);
        assert!((rt.net_voltages["VOUT"] - 3.3).abs() < 1e-6);

        let _ = std::fs::remove_dir_all(&tmp_root);
    }

    #[test]
    fn bar_surface_sanitizes_nan_net_voltages() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
        let lib = Library::load(&root);
        let scene = Scene {
            format: "zsch/1".into(),
            sheet: Sheet { w: 400.0, h: 400.0, grid: 20.0, symbol_scale: None },
            elements: vec![Element {
                id: "C1".into(),
                component: "capacitor".into(),
                symbol: "capacitor.iec".into(),
                x: 100.0,
                y: 100.0,
                rotation: 0,
                mirror: false,
                pins: [("pos".into(), "N_NAN".into()), ("neg".into(), "GND".into())]
                    .into_iter()
                    .collect(),
                params: BTreeMap::new(),
                pin_drives: BTreeMap::new(),
                firmware: None,
            footprint: None,
            lcsc: None,
            }],
            nets: BTreeMap::new(),
            values: BTreeMap::new(),
            io_v: Some(3.3),
            net_routes: BTreeMap::new(),
            wire_45: Default::default(),
            net_trunks: BTreeMap::new(),
            net_labels: Vec::new(),
            label_nets: Default::default(),
            net_port_pos: BTreeMap::new(),
            net_label_pos: BTreeMap::new(),
            buses: Vec::new(),
            subsheets: Vec::new(),
            texts: Vec::new(),
            sim_duration_ms: None,
            sim_step_us: None,
            no_connects: std::collections::BTreeSet::new(),
            title_block: None,
            modules: Vec::new(),
            page_name: "主图".into(),
            extra_pages: Vec::new(),
        };
        let mut rt = ComponentRuntime::default();
        let mut nodes = BTreeMap::new();
        nodes.insert("N_NAN".into(), f64::NAN);
        nodes.insert("GND".into(), 0.0);
        rt.evaluate_scene(&scene, &lib, &nodes, 0);
        let inst = rt.instances.get("C1").expect("C1 instance");
        let bars: Vec<f32> = inst
            .surface
            .iter()
            .filter_map(|p| match p {
                SurfacePrim::Bar { ratio, .. } => Some(*ratio),
                _ => None,
            })
            .collect();
        assert!(!bars.is_empty(), "capacitor should emit a Bar primitive");
        for ratio in bars {
            assert!(ratio.is_finite(), "Bar ratio must be finite, got {ratio}");
        }
    }
}
