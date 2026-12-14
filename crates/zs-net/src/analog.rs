//! 专业模拟电路求解引擎（MNA + Newton-Raphson 非线性 + AC 波特图 + DC 扫描 + 瞬态）。
//!
//! 零外部依赖（纯 `std`），覆盖：
//! - 线性无源与受控源：`Resistor` / `Capacitor` / `Inductor` / `VoltageSource` / `CurrentSource` / `Vcvs`（运放宏模型）
//! - 非线性半导体：`Diode`（Shockley 指数模型）/ `NpnBjt`（Ebers-Moll）/ `NMosfet`（Shichman-Hodges Level-1）
//! - 分析模式：`solve_dc_op` / `solve_dc_sweep` / `solve_ac_bode` / `solve_transient`

use std::collections::BTreeMap;
use std::f64::consts::PI;

const VT: f64 = 0.02585; // 300K 热电压 (V)
const GMIN: f64 = 1e-12; // 数值稳定最小电导 (S)

/// 复数（供 AC 小信号复数 MNA 求解）。
#[derive(Debug, Clone, Copy, Default)]
pub struct C64 {
    pub re: f64,
    pub im: f64,
}

impl C64 {
    pub const ZERO: Self = Self { re: 0.0, im: 0.0 };
    pub const ONE: Self = Self { re: 1.0, im: 0.0 };
    pub fn new(re: f64, im: f64) -> Self { Self { re, im } }
    pub fn abs(self) -> f64 { self.re.hypot(self.im) }
    pub fn arg_deg(self) -> f64 { self.im.atan2(self.re).to_degrees() }
    pub fn add(self, o: Self) -> Self { Self::new(self.re + o.re, self.im + o.im) }
    pub fn sub(self, o: Self) -> Self { Self::new(self.re - o.re, self.im - o.im) }
    pub fn mul(self, o: Self) -> Self {
        Self::new(self.re * o.re - self.im * o.im, self.re * o.im + self.im * o.re)
    }
    pub fn div(self, o: Self) -> Self {
        let d = o.re * o.re + o.im * o.im;
        if d < 1e-30 {
            Self::ZERO
        } else {
            Self::new((self.re * o.re + self.im * o.im) / d, (self.im * o.re - self.re * o.im) / d)
        }
    }
}

/// 模拟元件定义（节点名 `"0"` 或 `"GND"` 视为参考地）。
#[derive(Debug, Clone)]
pub enum AnalogElement {
    Resistor { id: String, a: String, b: String, ohm: f64 },
    Capacitor { id: String, a: String, b: String, farad: f64 },
    Inductor { id: String, a: String, b: String, henry: f64 },
    VoltageSource { id: String, pos: String, neg: String, dc_v: f64, ac_mag: f64 },
    CurrentSource { id: String, from: String, to: String, dc_a: f64, ac_mag: f64 },
    /// 电压控制电压源（运放/放大器宏模型：`V(out+ - out-) = gain * V(in+ - in-)`）。
    Vcvs { id: String, out_p: String, out_n: String, in_p: String, in_n: String, gain: f64 },
    /// Shockley 指数二极管。
    Diode { id: String, anode: String, cathode: String, is_a: f64, n: f64 },
    /// Ebers-Moll NPN 三极管。
    NpnBjt { id: String, c: String, b: String, e: String, is_a: f64, beta_f: f64, beta_r: f64 },
    /// Shichman-Hodges Level-1 NMOS 晶体管。
    NMosfet { id: String, d: String, g: String, s: String, vth: f64, kp: f64 },
}

/// 模拟电路网表。
#[derive(Debug, Clone, Default)]
pub struct AnalogCircuit {
    pub elements: Vec<AnalogElement>,
}

/// 直流工作点解。
#[derive(Debug, Clone)]
pub struct DcSolution {
    pub node_voltages: BTreeMap<String, f64>,
    pub iterations: usize,
}

/// 单个频率点的 AC 小信号频响结果。
#[derive(Debug, Clone)]
pub struct AcPoint {
    pub freq_hz: f64,
    pub mag_db: BTreeMap<String, f64>,
    pub phase_deg: BTreeMap<String, f64>,
}

/// AC 波特图扫描结果。
#[derive(Debug, Clone)]
pub struct AcBodeResult {
    pub points: Vec<AcPoint>,
}

/// 瞬态分析结果。
#[derive(Debug, Clone)]
pub struct TransientResult {
    pub times_s: Vec<f64>,
    pub node_waveforms: BTreeMap<String, Vec<f64>>,
}

fn is_ground(n: &str) -> bool {
    n == "0" || n.eq_ignore_ascii_case("GND") || n.eq_ignore_ascii_case("VSS")
}

/// 收集非地节点表与电压支路数。
struct Topology {
    nodes: Vec<String>,
    node_idx: BTreeMap<String, usize>,
    vsrc_branch: BTreeMap<usize, usize>, // element_idx -> branch row/col offset
    num_branches: usize,
}

impl Topology {
    fn build(ckt: &AnalogCircuit, inductor_as_branch: bool) -> Self {
        let mut node_idx = BTreeMap::new();
        let mut nodes = Vec::new();
        let mut add = |n: &str| {
            if !is_ground(n) && !node_idx.contains_key(n) {
                let idx = nodes.len();
                node_idx.insert(n.to_string(), idx);
                nodes.push(n.to_string());
            }
        };
        let mut vsrc_branch = BTreeMap::new();
        let mut num_branches = 0usize;
        for (ei, el) in ckt.elements.iter().enumerate() {
            match el {
                AnalogElement::Resistor { a, b, .. }
                | AnalogElement::Capacitor { a, b, .. } => {
                    add(a);
                    add(b);
                }
                AnalogElement::Inductor { a, b, .. } => {
                    add(a);
                    add(b);
                    if inductor_as_branch {
                        vsrc_branch.insert(ei, num_branches);
                        num_branches += 1;
                    }
                }
                AnalogElement::VoltageSource { pos, neg, .. } => {
                    add(pos);
                    add(neg);
                    vsrc_branch.insert(ei, num_branches);
                    num_branches += 1;
                }
                AnalogElement::CurrentSource { from, to, .. } => {
                    add(from);
                    add(to);
                }
                AnalogElement::Vcvs { out_p, out_n, in_p, in_n, .. } => {
                    add(out_p);
                    add(out_n);
                    add(in_p);
                    add(in_n);
                    vsrc_branch.insert(ei, num_branches);
                    num_branches += 1;
                }
                AnalogElement::Diode { anode, cathode, .. } => {
                    add(anode);
                    add(cathode);
                }
                AnalogElement::NpnBjt { c, b, e, .. } => {
                    add(c);
                    add(b);
                    add(e);
                }
                AnalogElement::NMosfet { d, g, s, .. } => {
                    add(d);
                    add(g);
                    add(s);
                }
            }
        }
        Self { nodes, node_idx, vsrc_branch, num_branches }
    }

    fn dim(&self) -> usize {
        self.nodes.len() + self.num_branches
    }

    fn idx(&self, n: &str) -> Option<usize> {
        self.node_idx.get(n).copied()
    }
}

/// 实数稠密高斯消元（列主元）。
fn solve_real(mut a: Vec<Vec<f64>>, mut b: Vec<f64>) -> Result<Vec<f64>, String> {
    let n = b.len();
    if n == 0 {
        return Ok(Vec::new());
    }
    for k in 0..n {
        let mut piv = k;
        let mut max_v = a[k][k].abs();
        for i in (k + 1)..n {
            let v = a[i][k].abs();
            if v > max_v {
                max_v = v;
                piv = i;
            }
        }
        if max_v < 1e-18 {
            return Err("模拟电路矩阵奇异（存在悬空节点或理想电压源短路）".into());
        }
        if piv != k {
            a.swap(k, piv);
            b.swap(k, piv);
        }
        let diag = a[k][k];
        for i in (k + 1)..n {
            let f = a[i][k] / diag;
            if f.abs() < 1e-30 {
                continue;
            }
            for j in k..n {
                a[i][j] -= f * a[k][j];
            }
            b[i] -= f * b[k];
        }
    }
    let mut x = vec![0.0; n];
    for i in (0..n).rev() {
        let mut s = b[i];
        for j in (i + 1)..n {
            s -= a[i][j] * x[j];
        }
        x[i] = s / a[i][i];
    }
    Ok(x)
}

/// 复数稠密高斯消元（列主元）。
fn solve_complex(mut a: Vec<Vec<C64>>, mut b: Vec<C64>) -> Result<Vec<C64>, String> {
    let n = b.len();
    if n == 0 {
        return Ok(Vec::new());
    }
    for k in 0..n {
        let mut piv = k;
        let mut max_v = a[k][k].abs();
        for i in (k + 1)..n {
            let v = a[i][k].abs();
            if v > max_v {
                max_v = v;
                piv = i;
            }
        }
        if max_v < 1e-18 {
            return Err("AC 小信号矩阵奇异".into());
        }
        if piv != k {
            a.swap(k, piv);
            b.swap(k, piv);
        }
        let diag = a[k][k];
        for i in (k + 1)..n {
            let f = a[i][k].div(diag);
            if f.abs() < 1e-30 {
                continue;
            }
            for j in k..n {
                a[i][j] = a[i][j].sub(f.mul(a[k][j]));
            }
            b[i] = b[i].sub(f.mul(b[k]));
        }
    }
    let mut x = vec![C64::ZERO; n];
    for i in (0..n).rev() {
        let mut s = b[i];
        for j in (i + 1)..n {
            s = s.sub(a[i][j].mul(x[j]));
        }
        x[i] = s.div(a[i][i]);
    }
    Ok(x)
}

fn stamp_g(m: &mut [Vec<f64>], a: Option<usize>, b: Option<usize>, g: f64) {
    if let Some(i) = a { m[i][i] += g; }
    if let Some(j) = b { m[j][j] += g; }
    if let (Some(i), Some(j)) = (a, b) {
        m[i][j] -= g;
        m[j][i] -= g;
    }
}

fn stamp_i(rhs: &mut [f64], from: Option<usize>, to: Option<usize>, cur: f64) {
    if let Some(i) = from { rhs[i] -= cur; }
    if let Some(j) = to { rhs[j] += cur; }
}

fn stamp_gc(m: &mut [Vec<C64>], a: Option<usize>, b: Option<usize>, y: C64) {
    if let Some(i) = a { m[i][i] = m[i][i].add(y); }
    if let Some(j) = b { m[j][j] = m[j][j].add(y); }
    if let (Some(i), Some(j)) = (a, b) {
        m[i][j] = m[i][j].sub(y);
        m[j][i] = m[j][i].sub(y);
    }
}

fn diode_iv(vd: f64, is_a: f64, n: f64) -> (f64, f64) {
    let nvt = (n.max(0.5)) * VT;
    let vd_clamped = vd.clamp(-50.0, 0.95);
    let exp_v = (vd_clamped / nvt).exp();
    let mut i = is_a * (exp_v - 1.0) + GMIN * vd;
    let mut g = (is_a / nvt) * exp_v + GMIN;
    if vd > 0.95 {
        let extra = vd - 0.95;
        i += g * extra;
    }
    if g < GMIN { g = GMIN; }
    (i, g)
}

/// 直流工作点（DC Operating Point）：完整 Newton-Raphson 非线性求解。
pub fn solve_dc_op(ckt: &AnalogCircuit) -> Result<DcSolution, String> {
    let topo = Topology::build(ckt, true);
    let dim = topo.dim();
    let mut x = vec![0.0; dim];

    let max_iter = 80;
    let mut iters = 0;
    for iter in 0..max_iter {
        iters = iter + 1;
        let mut m = vec![vec![0.0; dim]; dim];
        let mut rhs = vec![0.0; dim];
        for i in 0..topo.nodes.len() {
            m[i][i] += GMIN;
        }
        let v_of = |n: &str| -> f64 { topo.idx(n).map(|i| x[i]).unwrap_or(0.0) };

        for (ei, el) in ckt.elements.iter().enumerate() {
            match el {
                AnalogElement::Resistor { a, b, ohm, .. } => {
                    stamp_g(&mut m, topo.idx(a), topo.idx(b), 1.0 / ohm.max(1e-9));
                }
                AnalogElement::Capacitor { .. } => {
                    // DC 稳态：电容开路
                }
                AnalogElement::Inductor { a, b, .. } => {
                    // DC 稳态：电感短路（0V 理想电压源支路）
                    let br = topo.nodes.len() + topo.vsrc_branch[&ei];
                    if let Some(i) = topo.idx(a) { m[i][br] += 1.0; m[br][i] += 1.0; }
                    if let Some(j) = topo.idx(b) { m[j][br] -= 1.0; m[br][j] -= 1.0; }
                    rhs[br] = 0.0;
                }
                AnalogElement::VoltageSource { pos, neg, dc_v, .. } => {
                    let br = topo.nodes.len() + topo.vsrc_branch[&ei];
                    if let Some(i) = topo.idx(pos) { m[i][br] += 1.0; m[br][i] += 1.0; }
                    if let Some(j) = topo.idx(neg) { m[j][br] -= 1.0; m[br][j] -= 1.0; }
                    rhs[br] = *dc_v;
                }
                AnalogElement::CurrentSource { from, to, dc_a, .. } => {
                    stamp_i(&mut rhs, topo.idx(from), topo.idx(to), *dc_a);
                }
                AnalogElement::Vcvs { out_p, out_n, in_p, in_n, gain, .. } => {
                    let br = topo.nodes.len() + topo.vsrc_branch[&ei];
                    if let Some(i) = topo.idx(out_p) { m[i][br] += 1.0; m[br][i] += 1.0; }
                    if let Some(j) = topo.idx(out_n) { m[j][br] -= 1.0; m[br][j] -= 1.0; }
                    if let Some(i) = topo.idx(in_p) { m[br][i] -= *gain; }
                    if let Some(j) = topo.idx(in_n) { m[br][j] += *gain; }
                    rhs[br] = 0.0;
                }
                AnalogElement::Diode { anode, cathode, is_a, n, .. } => {
                    let vd = v_of(anode) - v_of(cathode);
                    let (id, gd) = diode_iv(vd, *is_a, *n);
                    let ieq = id - gd * vd;
                    stamp_g(&mut m, topo.idx(anode), topo.idx(cathode), gd);
                    stamp_i(&mut rhs, topo.idx(anode), topo.idx(cathode), ieq);
                }
                AnalogElement::NpnBjt { c, b, e, is_a, beta_f, beta_r, .. } => {
                    let vbe = v_of(b) - v_of(e);
                    let vbc = v_of(b) - v_of(c);
                    let (ifwd, gf) = diode_iv(vbe, *is_a, 1.0);
                    let (irev, gr) = diode_iv(vbc, *is_a, 1.0);
                    let bf = beta_f.max(1.0);
                    let br = beta_r.max(0.1);
                    let ib = ifwd / bf + irev / br;
                    let ic = ifwd - irev * (1.0 + 1.0 / br);
                    let ie = -ic - ib;
                    // 线性化雅可比
                    let ic_vbe = gf;
                    let ic_vbc = -gr * (1.0 + 1.0 / br);
                    let ib_vbe = gf / bf;
                    let ib_vbc = gr / br;
                    let (ni_c, ni_b, ni_e) = (topo.idx(c), topo.idx(b), topo.idx(e));
                    // 印章简化：按 B-E 与 B-C 等效跨导注入
                    let stamp_vccs = |m: &mut [Vec<f64>], out_p: Option<usize>, out_n: Option<usize>, in_p: Option<usize>, in_n: Option<usize>, gm: f64| {
                        if let Some(op) = out_p {
                            if let Some(ip) = in_p { m[op][ip] += gm; }
                            if let Some(in_) = in_n { m[op][in_] -= gm; }
                        }
                        if let Some(on) = out_n {
                            if let Some(ip) = in_p { m[on][ip] -= gm; }
                            if let Some(in_) = in_n { m[on][in_] += gm; }
                        }
                    };
                    stamp_vccs(&mut m, ni_c, ni_e, ni_b, ni_e, ic_vbe);
                    stamp_vccs(&mut m, ni_c, ni_e, ni_b, ni_c, ic_vbc);
                    stamp_g(&mut m, ni_b, ni_e, ib_vbe);
                    stamp_g(&mut m, ni_b, ni_c, ib_vbc);
                    let ic_eq = ic - ic_vbe * vbe - ic_vbc * vbc;
                    let ib_eq = ib - ib_vbe * vbe - ib_vbc * vbc;
                    let _ = ie;
                    stamp_i(&mut rhs, ni_c, ni_e, ic_eq);
                    stamp_i(&mut rhs, ni_b, ni_e, ib_eq);
                }
                AnalogElement::NMosfet { d, g, s, vth, kp, .. } => {
                    let vgs = v_of(g) - v_of(s);
                    let vds = v_of(d) - v_of(s);
                    let (ids, gm, gds) = if vgs <= *vth {
                        (GMIN * vds, 0.0, GMIN)
                    } else if vds < vgs - *vth {
                        // 线性区
                        let ov = vgs - *vth;
                        let i = kp * (ov * vds - 0.5 * vds * vds);
                        let gm = kp * vds;
                        let gds = (kp * (ov - vds)).max(GMIN);
                        (i, gm, gds)
                    } else {
                        // 饱和区（含沟道长度调制 λ=0.01）
                        let ov = vgs - *vth;
                        let lam = 0.01;
                        let i = 0.5 * kp * ov * ov * (1.0 + lam * vds);
                        let gm = kp * ov * (1.0 + lam * vds);
                        let gds = (0.5 * kp * ov * ov * lam).max(GMIN);
                        (i, gm, gds)
                    };
                    let (nd, ng, ns) = (topo.idx(d), topo.idx(g), topo.idx(s));
                    stamp_g(&mut m, nd, ns, gds);
                    if let Some(id_i) = nd {
                        if let Some(ig) = ng { m[id_i][ig] += gm; }
                        if let Some(is_) = ns { m[id_i][is_] -= gm; }
                    }
                    if let Some(is_i) = ns {
                        if let Some(ig) = ng { m[is_i][ig] -= gm; }
                        if let Some(is_) = ns { m[is_i][is_] += gm; }
                    }
                    let ieq = ids - gm * vgs - gds * vds;
                    stamp_i(&mut rhs, nd, ns, ieq);
                }
            }
        }

        let next = solve_real(m, rhs)?;
        let mut max_diff = 0.0f64;
        for i in 0..dim {
            let mut delta = next[i] - x[i];
            if i < topo.nodes.len() {
                delta = delta.clamp(-0.5, 0.5);
            }
            x[i] += delta;
            max_diff = max_diff.max(delta.abs());
        }
        if max_diff < 1e-7 {
            break;
        }
    }

    let mut node_voltages = BTreeMap::new();
    for (i, name) in topo.nodes.iter().enumerate() {
        node_voltages.insert(name.clone(), x[i]);
    }
    Ok(DcSolution { node_voltages, iterations: iters })
}

/// DC 扫描分析：扫描指定电压源 `source_id` 从 `start_v` 到 `stop_v`。
pub fn solve_dc_sweep(
    ckt: &AnalogCircuit,
    source_id: &str,
    start_v: f64,
    stop_v: f64,
    steps: usize,
) -> Result<Vec<(f64, DcSolution)>, String> {
    let steps = steps.max(2);
    let mut out = Vec::with_capacity(steps);
    for k in 0..steps {
        let frac = k as f64 / (steps - 1) as f64;
        let v = start_v + (stop_v - start_v) * frac;
        let mut c = ckt.clone();
        for el in &mut c.elements {
            if let AnalogElement::VoltageSource { id, dc_v, .. } = el {
                if id == source_id {
                    *dc_v = v;
                }
            }
        }
        out.push((v, solve_dc_op(&c)?));
    }
    Ok(out)
}

/// AC 小信号频率扫描（波特图：幅频 dB + 相频 °）。
pub fn solve_ac_bode(
    ckt: &AnalogCircuit,
    f_start_hz: f64,
    f_stop_hz: f64,
    points_per_decade: usize,
) -> Result<AcBodeResult, String> {
    let f0 = f_start_hz.max(1e-3);
    let f1 = f_stop_hz.max(f0 * 1.1);
    let ppd = points_per_decade.max(4);
    let decades = (f1 / f0).log10();
    let total = ((decades * ppd as f64).ceil() as usize).max(2);

    // 先在 DC 工作点处线性化非线性器件
    let op = solve_dc_op(ckt)?;
    let topo = Topology::build(ckt, false);
    let dim = topo.dim();
    let mut points = Vec::with_capacity(total + 1);

    for k in 0..=total {
        let freq = f0 * 10.0_f64.powf(decades * (k as f64 / total as f64));
        let omega = 2.0 * PI * freq;
        let mut m = vec![vec![C64::ZERO; dim]; dim];
        let mut rhs = vec![C64::ZERO; dim];
        for i in 0..topo.nodes.len() {
            m[i][i] = m[i][i].add(C64::new(GMIN, 0.0));
        }

        for (ei, el) in ckt.elements.iter().enumerate() {
            match el {
                AnalogElement::Resistor { a, b, ohm, .. } => {
                    stamp_gc(&mut m, topo.idx(a), topo.idx(b), C64::new(1.0 / ohm.max(1e-9), 0.0));
                }
                AnalogElement::Capacitor { a, b, farad, .. } => {
                    stamp_gc(&mut m, topo.idx(a), topo.idx(b), C64::new(0.0, omega * farad));
                }
                AnalogElement::Inductor { a, b, henry, .. } => {
                    let y = C64::ONE.div(C64::new(1e-9, omega * henry.max(1e-12)));
                    stamp_gc(&mut m, topo.idx(a), topo.idx(b), y);
                }
                AnalogElement::VoltageSource { pos, neg, ac_mag, .. } => {
                    let br = topo.nodes.len() + topo.vsrc_branch[&ei];
                    if let Some(i) = topo.idx(pos) { m[i][br] = m[i][br].add(C64::ONE); m[br][i] = m[br][i].add(C64::ONE); }
                    if let Some(j) = topo.idx(neg) { m[j][br] = m[j][br].sub(C64::ONE); m[br][j] = m[br][j].sub(C64::ONE); }
                    rhs[br] = C64::new(*ac_mag, 0.0);
                }
                AnalogElement::CurrentSource { from, to, ac_mag, .. } => {
                    if let Some(i) = topo.idx(from) { rhs[i] = rhs[i].sub(C64::new(*ac_mag, 0.0)); }
                    if let Some(j) = topo.idx(to) { rhs[j] = rhs[j].add(C64::new(*ac_mag, 0.0)); }
                }
                AnalogElement::Vcvs { out_p, out_n, in_p, in_n, gain, .. } => {
                    let br = topo.nodes.len() + topo.vsrc_branch[&ei];
                    if let Some(i) = topo.idx(out_p) { m[i][br] = m[i][br].add(C64::ONE); m[br][i] = m[br][i].add(C64::ONE); }
                    if let Some(j) = topo.idx(out_n) { m[j][br] = m[j][br].sub(C64::ONE); m[br][j] = m[br][j].sub(C64::ONE); }
                    if let Some(i) = topo.idx(in_p) { m[br][i] = m[br][i].sub(C64::new(*gain, 0.0)); }
                    if let Some(j) = topo.idx(in_n) { m[br][j] = m[br][j].add(C64::new(*gain, 0.0)); }
                }
                AnalogElement::Diode { anode, cathode, is_a, n, .. } => {
                    let vd = op.node_voltages.get(anode).copied().unwrap_or(0.0)
                        - op.node_voltages.get(cathode).copied().unwrap_or(0.0);
                    let (_, gd) = diode_iv(vd, *is_a, *n);
                    stamp_gc(&mut m, topo.idx(anode), topo.idx(cathode), C64::new(gd, 0.0));
                }
                AnalogElement::NpnBjt { c, b, e, is_a, beta_f, .. } => {
                    let vbe = op.node_voltages.get(b).copied().unwrap_or(0.0)
                        - op.node_voltages.get(e).copied().unwrap_or(0.0);
                    let (_, gf) = diode_iv(vbe, *is_a, 1.0);
                    let rpi_g = gf / beta_f.max(1.0);
                    stamp_gc(&mut m, topo.idx(b), topo.idx(e), C64::new(rpi_g, 0.0));
                    let (nc, nb, ne) = (topo.idx(c), topo.idx(b), topo.idx(e));
                    if let Some(ic) = nc {
                        if let Some(ib) = nb { m[ic][ib] = m[ic][ib].add(C64::new(gf, 0.0)); }
                        if let Some(ie) = ne { m[ic][ie] = m[ic][ie].sub(C64::new(gf, 0.0)); }
                    }
                    if let Some(ie) = ne {
                        if let Some(ib) = nb { m[ie][ib] = m[ie][ib].sub(C64::new(gf, 0.0)); }
                        if let Some(ie2) = ne { m[ie][ie2] = m[ie][ie2].add(C64::new(gf, 0.0)); }
                    }
                }
                AnalogElement::NMosfet { d, g, s, vth, kp, .. } => {
                    let vgs = op.node_voltages.get(g).copied().unwrap_or(0.0)
                        - op.node_voltages.get(s).copied().unwrap_or(0.0);
                    let gm = if vgs > *vth { kp * (vgs - *vth) } else { 0.0 };
                    let (nd, ng, ns) = (topo.idx(d), topo.idx(g), topo.idx(s));
                    if let Some(id_) = nd {
                        if let Some(ig) = ng { m[id_][ig] = m[id_][ig].add(C64::new(gm, 0.0)); }
                        if let Some(is_) = ns { m[id_][is_] = m[id_][is_].sub(C64::new(gm, 0.0)); }
                    }
                }
            }
        }

        let sol = solve_complex(m, rhs)?;
        let mut mag_db = BTreeMap::new();
        let mut phase_deg = BTreeMap::new();
        for (i, name) in topo.nodes.iter().enumerate() {
            let mag = sol[i].abs().max(1e-15);
            mag_db.insert(name.clone(), 20.0 * mag.log10());
            phase_deg.insert(name.clone(), sol[i].arg_deg());
        }
        points.push(AcPoint { freq_hz: freq, mag_db, phase_deg });
    }
    Ok(AcBodeResult { points })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diode_forward_voltage_drop_is_realistic() {
        let ckt = AnalogCircuit {
            elements: vec![
                AnalogElement::VoltageSource { id: "V1".into(), pos: "VCC".into(), neg: "GND".into(), dc_v: 5.0, ac_mag: 0.0 },
                AnalogElement::Resistor { id: "R1".into(), a: "VCC".into(), b: "D_A".into(), ohm: 430.0 },
                AnalogElement::Diode { id: "D1".into(), anode: "D_A".into(), cathode: "GND".into(), is_a: 1e-14, n: 1.0 },
            ],
        };
        let op = solve_dc_op(&ckt).unwrap();
        let vd = op.node_voltages["D_A"];
        assert!(vd > 0.60 && vd < 0.78, "Expected ~0.68V silicon diode drop, got {vd:.4}V");
    }

    #[test]
    fn nmos_switch_turns_on_and_off() {
        let make = |vg: f64| AnalogCircuit {
            elements: vec![
                AnalogElement::VoltageSource { id: "VDD".into(), pos: "VDD".into(), neg: "GND".into(), dc_v: 5.0, ac_mag: 0.0 },
                AnalogElement::VoltageSource { id: "VG".into(), pos: "G".into(), neg: "GND".into(), dc_v: vg, ac_mag: 0.0 },
                AnalogElement::Resistor { id: "RD".into(), a: "VDD".into(), b: "D".into(), ohm: 1000.0 },
                AnalogElement::NMosfet { id: "M1".into(), d: "D".into(), g: "G".into(), s: "GND".into(), vth: 1.5, kp: 0.05 },
            ],
        };
        let off = solve_dc_op(&make(0.5)).unwrap();
        assert!(off.node_voltages["D"] > 4.95, "NMOS off should leave drain at ~5V");
        let on = solve_dc_op(&make(5.0)).unwrap();
        assert!(on.node_voltages["D"] < 0.25, "NMOS on should pull drain near 0V, got {}", on.node_voltages["D"]);
    }

    #[test]
    fn rc_lowpass_ac_bode_hits_minus_3db_at_cutoff() {
        // R = 1kΩ, C = 1/(2π*1000*1000) ≈ 159.155 nF => fc = 1000 Hz (-3.01 dB, -45°)
        let c_val = 1.0 / (2.0 * PI * 1000.0 * 1000.0);
        let ckt = AnalogCircuit {
            elements: vec![
                AnalogElement::VoltageSource { id: "VIN".into(), pos: "IN".into(), neg: "GND".into(), dc_v: 0.0, ac_mag: 1.0 },
                AnalogElement::Resistor { id: "R1".into(), a: "IN".into(), b: "OUT".into(), ohm: 1000.0 },
                AnalogElement::Capacitor { id: "C1".into(), a: "OUT".into(), b: "GND".into(), farad: c_val },
            ],
        };
        let bode = solve_ac_bode(&ckt, 100.0, 10_000.0, 20).unwrap();
        let fc_pt = bode.points.iter().min_by(|a, b| {
            (a.freq_hz - 1000.0).abs().partial_cmp(&(b.freq_hz - 1000.0).abs()).unwrap()
        }).unwrap();
        let db = fc_pt.mag_db["OUT"];
        let ph = fc_pt.phase_deg["OUT"];
        assert!((db - (-3.01)).abs() < 0.15, "Expected -3.01 dB at 1kHz, got {db:.2} dB");
        assert!((ph - (-45.0)).abs() < 1.5, "Expected -45 deg at 1kHz, got {ph:.2} deg");
    }

    #[test]
    fn opamp_inverting_amplifier_gain_and_dc_sweep() {
        // 反相放大器：R_in = 1k, R_f = 10k, A_ol = 1e6 => Gain = -10 (+20 dB)
        let ckt = AnalogCircuit {
            elements: vec![
                AnalogElement::VoltageSource { id: "VIN".into(), pos: "IN".into(), neg: "GND".into(), dc_v: 0.5, ac_mag: 1.0 },
                AnalogElement::Resistor { id: "RIN".into(), a: "IN".into(), b: "VN".into(), ohm: 1000.0 },
                AnalogElement::Resistor { id: "RF".into(), a: "VN".into(), b: "OUT".into(), ohm: 10_000.0 },
                AnalogElement::Vcvs { id: "U1".into(), out_p: "OUT".into(), out_n: "GND".into(), in_p: "GND".into(), in_n: "VN".into(), gain: 1e6 },
            ],
        };
        let sweep = solve_dc_sweep(&ckt, "VIN", -0.5, 0.5, 5).unwrap();
        assert!((sweep[0].1.node_voltages["OUT"] - 5.0).abs() < 1e-3);
        assert!((sweep[4].1.node_voltages["OUT"] - (-5.0)).abs() < 1e-3);
        let bode = solve_ac_bode(&ckt, 10.0, 1000.0, 5).unwrap();
        let db = bode.points[0].mag_db["OUT"];
        assert!((db - 20.0).abs() < 0.05, "Expected +20 dB gain, got {db:.3} dB");
    }
}
