//! 元器件可执行模型运行时（L1 进程内编译表达式 + L3 常驻插件 + 坐标归一化动态渲染 + 交互控件）。

pub mod expr;
pub mod isa;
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

/// 单个组件包预编译后的可执行模型（加载组件库时编译一次，全程共享 `Arc`）。
#[derive(Debug, Clone)]
pub struct BehaviorModel {
    pub wakeup_ms: u64,
    pub controls: Vec<ControlSpec>,
    pub init_state: BTreeMap<String, f64>,
    pub outputs: Vec<(String, Expr)>,
    surfaces: Vec<CompiledSurface>,
    pub worker_exec: Option<(Vec<String>, PathBuf)>,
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
        }))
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
    pub dirty: bool,
    worker: Option<StdioWorker>,
}

/// 全场景事件驱动元器件运行时（按元件 ID 持有状态，零无效轮询）。
#[derive(Default)]
pub struct ComponentRuntime {
    pub instances: BTreeMap<String, ComponentInstance>,
    /// 经元件输出驱动合成后的网络电压缓存。
    pub net_voltages: BTreeMap<String, f64>,
}

impl ComponentRuntime {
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
                        dirty: true,
                        worker: None,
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

                // L1 进程内编译表达式求值
                let ctx = EvalCtx {
                    pins: &cur_pins,
                    params: &params,
                    controls: &inst.controls,
                    state: &inst.state,
                    t_ms,
                };
                inst.pin_outputs.clear();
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
                            let ratio = ((v - min) / span).clamp(0.0, 1.0) as f32;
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
            }
            if !any_changed {
                break;
            }
        }
        self.net_voltages = nets;
    }
}
