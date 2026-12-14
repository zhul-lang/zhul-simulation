//! `zs-net` —— **无头电气网络求解器**（切片 1：电阻 / 理想电压源 / 电流源 + 节点分析）。
//!
//! 设计依据：[`docs/05-电气网络与求解器.md`](../../docs/05-电气网络与求解器.md)§2（MNA）与 §11（实现顺序）。
//!
//! 本切片只做**直流工作点**（`op`）：不含电容/电感/非线性器件，因此**不需要**牛顿迭代。
//! 每一步都刻意做成"手算可验"——这是 `docs/05 §11` 的纪律：
//! **验收是「用例 + 手算值」，不是「代码写完了」**。
//!
//! ## 符号约定（容易错，先写清）
//!
//! 未知量 `x = [节点电压…, 电压源支路电流…]`，求解 `G·x = b`。
//!
//! - **参考节点**（`ground`）电压恒为 0，其行/列从方程组中消去；
//! - 元件 `pins[0] → pins[1]` 的方向即该元件**内部**的电流正方向；
//! - 于是 **`current_a` 对所有元件同一定义**：
//!   - 电阻：`i = (v0 − v1) / R`，吸热时 `power_w = v·i > 0`；
//!   - 电压源：`i` 取自 MNA 的支路未知量，**源在供电时为负**（能量流出）；
//!   - 电流源：`i` 就是参数值（恒定，与端电压无关）。
//!
//! 这条约定让"供电为负、吸热为正"对三类元件一致，不需要记特例。
//!
//! ## 诚实边界（本切片不做的）
//!
//! 电容/电感/非线性（二极管、BJT、MOSFET）、交流分析、温度、寄生参数、电磁场——
//! 均未实现。遇到不认识的 `kind` **显式报错**（`E-Y3405`），绝不静默跳过。

pub mod analog;
pub mod json;
pub mod model;
pub mod variation;

use std::collections::BTreeMap;
use std::fmt::Write as _;
use zs_spec::{Diagnostic, Severity};

/// 网表格式标识。**格式变了就换版本号**，不要靠"字段有没有"猜。
pub const FORMAT_NETLIST: &str = "znet/1";
/// 结果格式标识。
pub const FORMAT_RESULT: &str = "zres/1";
/// 未知量预算（`docs/05 §10` 的 `E-Y3402`）。
pub const MAX_UNKNOWNS: usize = 4096;
/// 瞬态步数预算（同样走 `E-Y3402`）：防止 `dt` 写太小把内存跑爆。
pub const MAX_STEPS: usize = 1_000_000;
/// Monte Carlo 抽样总量预算（样本数 × 元件数），同样走 `E-Y3402`。
pub const MAX_MC_DRAWS: u64 = 2_000_000;
/// 牛顿迭代上限（分段线性状态切换）。不收敛走 `E-Y3401`。
pub const MAX_NEWTON: u32 = 100;
/// 外部模型元件的**电压限幅**（每轮牛顿最多允许变化多少伏）。
///
/// 指数律器件上无限幅会让迭代在工作点两侧来回跳（3.3V ↔ 0V），
/// 表现为 `E-Y3401` 不收敛——这不是"模型错了"，是数值方法少了这一步。
const EXT_V_STEP: f64 = 0.1;

/// 引脚驱动方式（`docs/05 §5.1` 的电学等效）。
///
/// **引脚不是理想电压源，而是受控阻抗**——没有这层等效，就表达不了
/// "两个 GPIO 对拉""开漏缺上拉"这类真实问题，而它们恰恰是仿真最该抓的。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Drive {
    /// 推挽输出高：`io_v` 经 `rds_on`。
    PushPullHigh,
    /// 推挽输出低：`VSS` 经 `rds_on`。
    PushPullLow,
    /// 开漏输出低：`VSS` 经 `rds_on`。
    OpenDrainLow,
    /// 开漏输出高 / 高阻：到地 `leak_ohm`（默认 1 GΩ 泄漏）。
    OpenDrainHigh,
    /// 上拉输入：`io_v` 经 `pull_ohm`。
    InputPullUp,
    /// 下拉输入：`VSS` 经 `pull_ohm`。
    InputPullDown,
    /// 模拟输入：高阻 + 采样电容（本切片只做高阻部分）。
    Analog,
    /// 纯高阻。
    HighZ,
}

impl Drive {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "pushpull_high" | "pushpull-high" => Self::PushPullHigh,
            "pushpull_low" | "pushpull-low" => Self::PushPullLow,
            "opendrain_low" | "opendrain-low" => Self::OpenDrainLow,
            "opendrain_high" | "opendrain-high" => Self::OpenDrainHigh,
            "input_pullup" | "input-pullup" => Self::InputPullUp,
            "input_pulldown" | "input-pulldown" => Self::InputPullDown,
            "analog" => Self::Analog,
            "highz" | "high_z" => Self::HighZ,
            _ => return None,
        })
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Self::PushPullHigh => "pushpull_high",
            Self::PushPullLow => "pushpull_low",
            Self::OpenDrainLow => "opendrain_low",
            Self::OpenDrainHigh => "opendrain_high",
            Self::InputPullUp => "input_pullup",
            Self::InputPullDown => "input_pulldown",
            Self::Analog => "analog",
            Self::HighZ => "highz",
        }
    }
    /// 是否**强驱动**（推挽输出）——只有强驱动之间才会"对拉"。
    fn is_strong(self) -> bool {
        matches!(self, Self::PushPullHigh | Self::PushPullLow)
    }
    /// 是否提供到地的**直流通路**（用于悬浮判定）。
    ///
    /// 高阻/模拟输入**不算**通路：否则"开漏缺上拉"会被 1 GΩ 泄漏悄悄掩盖成 0 V，
    /// 而不是报出"这个节点根本没人驱动"。
    fn provides_dc_path(self) -> bool {
        matches!(
            self,
            Self::PushPullHigh
                | Self::PushPullLow
                | Self::OpenDrainLow
                | Self::InputPullUp
                | Self::InputPullDown
        )
    }
    /// 该驱动方式对应的 `(等效电压, 串联电阻)`——即戴维南等效，源均对地。
    ///
    /// 因为是**对地**源，可以直接转诺顿：电导 `1/R` 到地 + 注入电流 `V/R`，
    /// 不需要引入内部节点或额外未知量。
    fn thevenin(self, pin: &Pin, io_v: f64) -> (f64, f64) {
        match self {
            Self::PushPullHigh => (io_v, pin.rds_on_ohm),
            Self::PushPullLow | Self::OpenDrainLow => (0.0, pin.rds_on_ohm),
            Self::InputPullUp => (io_v, pin.pull_ohm),
            Self::InputPullDown => (0.0, pin.pull_ohm),
            Self::OpenDrainHigh | Self::HighZ | Self::Analog => (0.0, pin.leak_ohm),
        }
    }
}

/// 一个 MCU 引脚到电路节点的绑定。
#[derive(Debug, Clone, PartialEq)]
pub struct Pin {
    /// 引脚名（`PA5`），用于结果回显与诊断。
    pub id: String,
    /// 连接的电路节点名。
    pub node: String,
    pub drive: Drive,
    /// `Rds_on`（推挽/开漏的导通电阻），默认 25 Ω。
    pub rds_on_ohm: f64,
    /// 上下拉电阻，默认 40 kΩ。
    pub pull_ohm: f64,
    /// 高阻泄漏电阻，默认 1 GΩ。
    pub leak_ohm: f64,
}

impl Pin {
    fn new(id: String, node: String, drive: Drive) -> Self {
        Self {
            id,
            node,
            drive,
            rds_on_ohm: 25.0,
            pull_ohm: 40_000.0,
            leak_ohm: 1e9,
        }
    }
}

/// 引脚读回的**逻辑电平**。
///
/// `Unknown` 是**一等公民**，不是 0 也不是 1：按键没接上拉、两路弱驱动对分、
/// 或者分压落在阈值带里时，它就该是 `Unknown`——**绝不允许静默当成 Low**，
/// 那会把一堆接线错误变成"看起来正常"（`docs/05 §5.2`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    High,
    Low,
    Unknown,
}

impl Level {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::High => "high",
            Self::Low => "low",
            Self::Unknown => "unknown",
        }
    }
    /// 由**求解出的节点电压**判定（阈值 30% / 70%）。
    pub fn from_voltage(v: f64, io_v: f64) -> Self {
        if v >= 0.7 * io_v {
            Self::High
        } else if v <= 0.3 * io_v {
            Self::Low
        } else {
            Self::Unknown
        }
    }
}

/// 一个引脚的求解结果。
#[derive(Debug, Clone, PartialEq)]
pub struct PinReading {
    pub id: String,
    pub node: String,
    pub drive: Drive,
    pub voltage_v: f64,
    pub level: Level,
}

/// 外部包元件的行为接口（依赖倒置：求解器不关心包是进程、库还是内置实现）。
///
/// 语义：给定若干实例的**端电压**，返回各自的**线性化伴随模型** `i = gd·v + ieq`。
/// 求解器负责 stamping 与收敛判定——包只算数值，不碰矩阵。
pub trait ExternalModels {
    fn companions(
        &mut self,
        t_us: u64,
        items: &[(String, f64)],
    ) -> Result<Vec<model::Companion>, String>;
    /// 已求值次数（用于报告"批处理省了多少"）。
    fn calls(&self) -> u64 {
        0
    }
}

impl ExternalModels for model::ModelHost {
    fn companions(
        &mut self,
        t_us: u64,
        items: &[(String, f64)],
    ) -> Result<Vec<model::Companion>, String> {
        let ev: Vec<model::EvalItem> = items
            .iter()
            .map(|(id, v)| model::EvalItem {
                id: id.clone(),
                v: *v,
            })
            .collect();
        self.eval(t_us, &ev)
    }
    fn calls(&self) -> u64 {
        self.evals()
    }
}

/// 变体运行方式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VarMode {
    /// 只用标称值（默认）。
    Nominal,
    /// 两个最坏角：全部参数同时取最小 / 同时取最大。**确定性，不需要种子。**
    Worst,
    /// 蒙特卡洛：在误差内按分布抽样。
    MonteCarlo,
}

impl VarMode {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "nominal" => Self::Nominal,
            "worst" => Self::Worst,
            "mc" | "monte-carlo" => Self::MonteCarlo,
            _ => return None,
        })
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Nominal => "nominal",
            Self::Worst => "worst",
            Self::MonteCarlo => "mc",
        }
    }
}

/// 变体运行的配置。
#[derive(Debug, Clone)]
pub struct VarConfig {
    pub mode: VarMode,
    /// 蒙特卡洛种子（同一网表 + 同一种子 → 逐字节相同结果）。
    pub seed: u64,
    /// 蒙特卡洛样本数。
    pub samples: usize,
}

impl Default for VarConfig {
    fn default() -> Self {
        Self {
            mode: VarMode::Nominal,
            seed: 0,
            samples: 100,
        }
    }
}

/// 一个变体：标签 + 赋值清单 + 替换了参数值的网表副本。
#[derive(Debug, Clone)]
pub struct Variant {
    pub label: String,
    pub assigned: Vec<Assigned>,
    pub netlist: Netlist,
}

/// 一次参数赋值。
#[derive(Debug, Clone, PartialEq)]
pub struct Assigned {
    pub elem: String,
    pub param: &'static str,
    pub nominal: f64,
    pub value: f64,
}

/// 一个变体的运行结果。
#[derive(Debug, Clone)]
pub struct VarRun {
    pub label: String,
    pub assigned: Vec<Assigned>,
    /// 末态/工作点（瞬态里是最后一个采样时刻的状态）。
    pub final_solution: Solution,
    /// 探针末值（瞬态用；工作点为空）。
    pub probe_final: BTreeMap<String, f64>,
}

/// 变体运行的汇总。
#[derive(Debug, Clone)]
pub struct VarResult {
    pub mode: String,
    pub seed: Option<u64>,
    pub samples: usize,
    pub declared_tolerance: bool,
    pub runs: Vec<VarRun>,
    /// 每个节点电压 / 元件电流（瞬态里是探针末值）的统计量。
    pub stats: BTreeMap<String, variation::Stats>,
    pub warnings: Vec<String>,
}

/// 求解模式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// 直流工作点。
    Op,
    /// 瞬态（后向欧拉，固定步长）。
    Tran,
}

/// 未知量布局。
#[derive(Debug)]
struct Layout {
    /// 非地节点名（下标即未知量下标）。
    nodes: Vec<String>,
    /// 元件下标 → 支路未知量下标（只有电压源/直流电感有）。
    branch: Vec<Option<usize>>,
    /// 未知量总数。
    size: usize,
}

/// 非线性元件的分段状态（二极管导通/截止），按元件下标存放。
#[derive(Debug, Clone, Default)]
struct Nl {
    on: Vec<bool>,
    /// 外部包元件在本轮迭代里的伴随模型（`None` = 还没求过）。
    ext: Vec<Option<model::Companion>>,
}

impl Nl {
    fn new(n: usize) -> Self {
        Self {
            on: vec![false; n],
            ext: vec![None; n],
        }
    }
}

/// 动态元件的历史状态（电容电压 / 电感电流），按元件下标存放。
#[derive(Debug, Clone, Default)]
struct State {
    cap_v: Vec<f64>,
    ind_i: Vec<f64>,
}

/// 构造诊断。**装箱**：`Diagnostic` 体积不小（含位置/建议/上下文），
/// 不该让它出现在 `Result::Err` 里——本仓库既有约定（见 `zs-cli` 的同名说明，
/// clippy::result_large_err）。
fn err(code: &'static str, msg: impl Into<String>) -> Box<Diagnostic> {
    let mut d = Diagnostic::new(code, msg);
    if !d.is_registered() {
        // 码没登记是**代码的错**，不该把用户带偏；这里退化成通用码并保留原码文本。
        d = Diagnostic::new(
            "E-Y3405",
            format!("{}（内部：码 {} 未登记）", d.message, code),
        );
    }
    Box::new(d)
}

// ══════════════════════════ 网表模型 ══════════════════════════

/// 元件种类（**闭集**）。切片 1 只有三种。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ElemKind {
    Resistor,
    VSource,
    ISource,
    Capacitor,
    Inductor,
    /// 二极管（分段线性：导通 = `Vf` + `Rf`；截止 = `Roff`）。
    Diode,
    /// LED：二极管 + 亮度映射（`brightness = (i/rated)^gamma`，截断到 0..1）。
    Led,
    /// **外部包元件**：行为由 `zmodel/1` 包提供（任意语言）。
    External,
}

impl ElemKind {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "resistor" => Self::Resistor,
            "vsource" => Self::VSource,
            "isource" => Self::ISource,
            "capacitor" => Self::Capacitor,
            "inductor" => Self::Inductor,
            "diode" => Self::Diode,
            "led" => Self::Led,
            "external" => Self::External,
            _ => return None,
        })
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Resistor => "resistor",
            Self::VSource => "vsource",
            Self::ISource => "isource",
            Self::Capacitor => "capacitor",
            Self::Inductor => "inductor",
            Self::Diode => "diode",
            Self::Led => "led",
            Self::External => "external",
        }
    }
    /// 该种类在 JSON 里的参数名。
    pub fn param_name(self) -> &'static str {
        match self {
            Self::Resistor => "resistance_ohm",
            Self::VSource => "voltage_v",
            Self::ISource => "current_a",
            Self::Capacitor => "capacitance_f",
            Self::Inductor => "inductance_h",
            Self::Diode | Self::Led => "forward_voltage_v",
            // 外部包元件的数值全在 `params` 里，没有"主参数"
            Self::External => "params",
        }
    }
    /// 是否为非线性元件（需要牛顿迭代）。
    fn is_nonlinear(self) -> bool {
        matches!(self, Self::Diode | Self::Led | Self::External)
    }
    /// 是否由外部包提供行为。
    fn is_external(self) -> bool {
        matches!(self, Self::External)
    }
    /// 该种类的默认参数（可通过网表的 `params` 覆盖）。
    fn defaults(self) -> &'static [(&'static str, f64)] {
        match self {
            Self::Diode => &[("series_resistance_ohm", 10.0), ("reverse_leak_ohm", 1e9)],
            Self::Led => &[
                ("series_resistance_ohm", 10.0),
                ("reverse_leak_ohm", 1e9),
                ("rated_current_a", 0.02),
                ("brightness_gamma", 0.7),
            ],
            _ => &[],
        }
    }
    /// 是否为储能量元件（需要历史状态）。
    fn is_dynamic(self) -> bool {
        matches!(self, Self::Capacitor | Self::Inductor)
    }
    /// 是否需要在 MNA 里新增一条支路电流未知量。
    fn needs_branch(self) -> bool {
        matches!(self, Self::VSource)
    }
    /// 直流工作点下是否需要一条支路（电感在直流下是**短路**）。
    fn needs_branch_in_op(self) -> bool {
        matches!(self, Self::VSource | Self::Inductor)
    }
}

/// 一个元件实例。
#[derive(Debug, Clone, PartialEq)]
pub struct Elem {
    pub id: String,
    pub kind: ElemKind,
    /// `pins[0]`：电流正方向的起点。
    pub a: String,
    /// `pins[1]`：电流正方向的终点。
    pub b: String,
    /// 参数值（按 `kind` 解释：Ω / V / A / F / H）。
    pub value: f64,
    /// 外部包的模型名（`kind: external` 必填；其余为 `None`）。
    pub model: Option<String>,
    /// 外部包的初始化参数（名字由包自己定义，引擎只透传）。
    pub external_params: Vec<(String, f64)>,
    /// 该种类额外的参数（二极管/LED 的 `Rf`/`Roff`/额定电流/亮度 gamma 等）。
    /// 键是静态字符串，值来自网表或默认值。
    pub extra: Vec<(&'static str, f64)>,
    /// 参数误差声明（可选）。`value` 始终是**标称值**，
    /// 误差只影响"变体运行"（`--mode worst|mc`），不影响默认的标称运行。
    pub tolerance: Option<variation::Tolerance>,
    /// 初始条件（可选）：电容的 `ic_v`（V）或电感的 `ic_i`（A）。
    ///
    /// **不给就取直流工作点的解**（SPICE 的常规行为）。要"从 0 开始充电"这种场景，
    /// 必须显式给 `ic_v: 0`——因为 RC 电路的工作点本来就是"电容充满"，
    /// 不显式设初值的话瞬态里什么都不会发生（这不是 bug，是电路的事实）。
    pub ic: Option<f64>,
}

/// 一张网表。
#[derive(Debug, Clone, PartialEq)]
pub struct Netlist {
    pub ground: String,
    pub elements: Vec<Elem>,
    /// MCU 引脚绑定（`docs/05 §5`）。引脚不是电路元件，单列一节。
    pub pins: Vec<Pin>,
    /// IO 供电电压（阈值与驱动高电平都按它算），默认 3.3 V。
    pub io_v: f64,
}

/// 解析一个参数：数字 = 标称值无误差；对象 = {nominal, tolerance?, dist?}。
fn parse_param_value(
    e: &json::Json,
    pname: &str,
    id: &str,
) -> Result<(f64, Option<variation::Tolerance>), Box<Diagnostic>> {
    match e.get(pname) {
        Some(json::Json::Num(_)) => Ok((e.get(pname).and_then(|v| v.as_finite()).unwrap(), None)),
        Some(json::Json::Obj(_)) => {
            let pv = e.get(pname).expect("上面已确认是对象");
            let nominal = pv
                .get("nominal")
                .and_then(|v| v.as_finite())
                .ok_or_else(|| {
                    err(
                        "E-Y3405",
                        format!("元件 `{id}` 的 `{pname}` 是对象，必须含数值 `nominal`"),
                    )
                })?;
            let rel = match pv.get("tolerance") {
                None => 0.0,
                Some(x) => x.as_finite().ok_or_else(|| {
                    err(
                        "E-Y3405",
                        format!("元件 `{id}` 的 `{pname}.tolerance` 必须是有限数值"),
                    )
                })?,
            };
            let dist = match pv.get("dist") {
                None => variation::Dist::Uniform,
                Some(x) => {
                    let s = x.as_str().ok_or_else(|| {
                        err(
                            "E-Y3405",
                            format!("元件 `{id}` 的 `{pname}.dist` 必须是字符串"),
                        )
                    })?;
                    variation::Dist::parse(s).ok_or_else(|| {
                        err(
                            "E-Y3405",
                            format!("元件 `{id}` 的 dist `{s}` 未知（支持 uniform / gaussian）"),
                        )
                    })?
                }
            };
            let tol = variation::Tolerance { rel, dist };
            tol.validate().map_err(|why| {
                err(
                    "E-Y3405",
                    format!("元件 `{id}` 的 `{pname}` 误差声明非法：{why}"),
                )
            })?;
            Ok((nominal, Some(tol)))
        }
        _ => Err(err(
            "E-Y3405",
            format!(
                "元件 `{id}`（{pname}）缺少有效数值字段 `{pname}`（数字或 {{nominal,tolerance}}）"
            ),
        )),
    }
}

impl Elem {
    /// 取额外参数（找不到用该种类的默认值）。
    fn extra_of(&self, key: &str) -> f64 {
        self.extra
            .iter()
            .find(|(n, _)| *n == key)
            .map(|(_, v)| *v)
            .unwrap_or_else(|| {
                self.kind
                    .defaults()
                    .iter()
                    .find(|(n, _)| *n == key)
                    .map(|(_, v)| *v)
                    .unwrap_or(0.0)
            })
    }
}

impl Netlist {
    /// 解析 `znet/1` 网表。**严格**：字段缺失一律报错，不做默认值兜底。
    pub fn parse(src: &str) -> Result<Self, Box<Diagnostic>> {
        let root = json::parse(src).map_err(|e| {
            err(
                "E-Y3405",
                format!("网表不是合法 JSON：{e}（JSON 不接受注释/尾逗号/单引号）"),
            )
        })?;
        if root.as_obj().is_none() {
            return Err(err("E-Y3405", "网表顶层必须是 JSON 对象"));
        }
        let format = root
            .get("format")
            .and_then(|v| v.as_str())
            .ok_or_else(|| err("E-Y3405", "网表缺少 `format` 字段（应为 \"znet/1\"）"))?;
        if format != FORMAT_NETLIST {
            return Err(err(
                "E-Y3405",
                format!("网表 format 应为 `{FORMAT_NETLIST}`，实际 `{format}`"),
            ));
        }
        let ground = root
            .get("ground")
            .and_then(|v| v.as_str())
            .ok_or_else(|| err("E-Y3405", "网表缺少 `ground`（参考节点名）"))?
            .to_string();
        if ground.is_empty() {
            return Err(err("E-Y3405", "`ground` 不能是空字符串"));
        }

        let arr = root
            .get("elements")
            .and_then(|v| v.as_arr())
            .ok_or_else(|| err("E-Y3405", "网表缺少 `elements` 数组"))?;
        // `elements` 可以为空：只靠 MCU 引脚互相连接的小电路
        // （例如"两个引脚接同一个节点"）是合法的。
        // 真正不可解的是"既没有元件也没有引脚"——在 pins 解析之后统一判。

        let mut elements = Vec::with_capacity(arr.len());
        for (i, e) in arr.iter().enumerate() {
            let id = e
                .get("id")
                .and_then(|v| v.as_str())
                .ok_or_else(|| err("E-Y3405", format!("elements[{i}] 缺少 `id`")))?;
            if id.is_empty() {
                return Err(err("E-Y3405", format!("elements[{i}] 的 `id` 为空")));
            }
            if elements.iter().any(|x: &Elem| x.id == id) {
                return Err(err("E-Y3405", format!("元件 id 重复：`{id}`")));
            }
            let kind_s = e
                .get("kind")
                .and_then(|v| v.as_str())
                .ok_or_else(|| err("E-Y3405", format!("元件 `{id}` 缺少 `kind`")))?;
            let kind = ElemKind::parse(kind_s).ok_or_else(|| {
                err(
                    "E-Y3405",
                    format!(
                        "元件 `{id}` 的 kind `{kind_s}` 未实现；本切片只支持 \
                         resistor / vsource / isource（不认识的种类不会静默跳过）"
                    ),
                )
            })?;
            let pins = e
                .get("pins")
                .and_then(|v| v.as_arr())
                .ok_or_else(|| err("E-Y3405", format!("元件 `{id}` 缺少 `pins` 数组")))?;
            if pins.len() != 2 {
                return Err(err(
                    "E-Y3405",
                    format!(
                        "元件 `{id}` 的 `pins` 必须正好 2 个（本切片只做两端元件），实际 {}",
                        pins.len()
                    ),
                ));
            }
            let a = pins[0]
                .as_str()
                .ok_or_else(|| err("E-Y3405", format!("元件 `{id}` 的 pins[0] 不是字符串")))?
                .to_string();
            let b = pins[1]
                .as_str()
                .ok_or_else(|| err("E-Y3405", format!("元件 `{id}` 的 pins[1] 不是字符串")))?
                .to_string();
            for n in [&a, &b] {
                if n.is_empty() {
                    return Err(err("E-Y3405", format!("元件 `{id}` 的引脚名不能为空")));
                }
            }
            // 外部包元件：不需要主参数，但必须有 `model`，参数全在 `params` 对象里
            let (value, model, external_params, tolerance) = if kind.is_external() {
                let model = e
                    .get("model")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| {
                        err(
                            "E-Y3405",
                            format!("外部包元件 `{id}` 缺少 `model`（包名/模型名）"),
                        )
                    })?
                    .to_string();
                let mut ps: Vec<(String, f64)> = Vec::new();
                if let Some(m) = e.get("params") {
                    let m = m.as_obj().ok_or_else(|| {
                        err("E-Y3405", format!("元件 `{id}` 的 `params` 必须是对象"))
                    })?;
                    for (k, v) in m {
                        let x = v.as_finite().ok_or_else(|| {
                            err(
                                "E-Y3405",
                                format!("元件 `{id}` 的参数 `{k}` 必须是有限数值"),
                            )
                        })?;
                        ps.push((k.clone(), x));
                    }
                }
                (0.0, Some(model), ps, None)
            } else {
                let pname = kind.param_name();
                let (v, tol) = parse_param_value(e, pname, id)?;
                (v, None, Vec::new(), tol)
            };
            let pname = kind.param_name();
            if kind == ElemKind::Resistor && value == 0.0 {
                return Err(err(
                    "E-Y3502",
                    format!(
                        "元件 `{id}` 的电阻为 0；短路请显式写成 \
                         `kind: vsource, voltage_v: 0`（求解器不替用户猜短路）"
                    ),
                ));
            }
            if kind == ElemKind::Resistor && value < 0.0 {
                return Err(err("E-Y3502", format!("元件 `{id}` 的电阻为负（{value}）")));
            }
            // 电容/电感的参数必须**严格为正**：0 会让伴随电导无穷大或零，
            // 负值在物理上不存在。这是器件事实，不该由求解器兜底。
            if kind.is_dynamic() && value <= 0.0 {
                return Err(err(
                    "E-Y3502",
                    format!(
                        "元件 `{id}`（{}）的 `{pname}` 必须为正，实际 {value}",
                        kind.as_str()
                    ),
                ));
            }
            let ic_key = match kind {
                ElemKind::Capacitor => Some("ic_v"),
                ElemKind::Inductor => Some("ic_i"),
                _ => None,
            };
            let ic = match ic_key {
                Some(k) => match e.get(k) {
                    None => None,
                    Some(v) => Some(v.as_finite().ok_or_else(|| {
                        err("E-Y3405", format!("元件 `{id}` 的 `{k}` 必须是有限数值"))
                    })?),
                },
                None => {
                    if e.get("ic_v").is_some() || e.get("ic_i").is_some() {
                        return Err(err(
                            "E-Y3405",
                            format!(
                                "元件 `{id}`（{}）不接受 `ic_v`/`ic_i`：只有电容/电感有历史状态",
                                kind.as_str()
                            ),
                        ));
                    }
                    None
                }
            };
            // 额外参数：先用默认值，再用网表的 `params` 覆盖（不认识的键显式报错，
            // 否则拼错的参数名会被静默忽略，结果"看起来对"但物理不对）
            let mut extra: Vec<(&'static str, f64)> = kind.defaults().to_vec();
            // 外部包元件的 `params` 是**包自己的闭集**，引擎只透传、不校验键名
            // （键名合法性由包的 `init` 负责——它比引擎更清楚自己有哪些参数）。
            if let Some(map) = e.get("params").filter(|_| !kind.is_external()) {
                let map = map
                    .as_obj()
                    .ok_or_else(|| err("E-Y3405", format!("元件 `{id}` 的 `params` 必须是对象")))?;
                for (k, v) in map {
                    let Some(slot) = extra.iter_mut().find(|(name, _)| name == k) else {
                        return Err(err(
                            "E-Y3405",
                            format!(
                                "元件 `{id}`（{}）不认识参数 `{k}`；可用：{}",
                                kind.as_str(),
                                kind.defaults()
                                    .iter()
                                    .map(|(n, _)| *n)
                                    .collect::<Vec<_>>()
                                    .join("、")
                            ),
                        ));
                    };
                    let x = v.as_finite().ok_or_else(|| {
                        err(
                            "E-Y3405",
                            format!("元件 `{id}` 的参数 `{k}` 必须是有限数值"),
                        )
                    })?;
                    if x <= 0.0 && k != "brightness_gamma" {
                        return Err(err(
                            "E-Y3502",
                            format!("元件 `{id}` 的参数 `{k}` 必须为正，实际 {x}"),
                        ));
                    }
                    slot.1 = x;
                }
            }
            elements.push(Elem {
                id: id.to_string(),
                kind,
                a,
                b,
                value,
                model,
                external_params,
                extra,
                tolerance,
                ic,
            });
        }
        // ── IO 电压（可省，默认 3.3V）──
        let io_v = match root.get("io_v") {
            None => 3.3,
            Some(v) => {
                let x = v
                    .as_finite()
                    .ok_or_else(|| err("E-Y3405", "网表的 `io_v` 必须是有限数值"))?;
                if x <= 0.0 {
                    return Err(err("E-Y3405", format!("`io_v` 必须为正，实际 {x}")));
                }
                x
            }
        };

        // ── 引脚 ──
        let mut pins: Vec<Pin> = Vec::new();
        if let Some(arr) = root.get("pins").and_then(|v| v.as_arr()) {
            for (i, p) in arr.iter().enumerate() {
                let id = p
                    .get("id")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| err("E-Y3405", format!("pins[{i}] 缺少 `id`")))?;
                let node = p
                    .get("node")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| err("E-Y3405", format!("引脚 `{id}` 缺少 `node`")))?;
                let driving = p
                    .get("drive")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| err("E-Y3405", format!("引脚 `{id}` 缺少 `drive`")))?;
                let drive = Drive::parse(driving).ok_or_else(|| {
                    err(
                        "E-Y3405",
                        format!(
                            "引脚 `{id}` 的 drive `{driving}` 未知（支持 pushpull_high/low、                             opendrain_high/low、input_pullup/pulldown、analog、highz）"
                        ),
                    )
                })?;
                if pins.iter().any(|x: &Pin| x.id == id) {
                    return Err(err("E-Y3405", format!("引脚 id 重复：`{id}`")));
                }
                let mut pin = Pin::new(id.to_string(), node.to_string(), drive);
                for (key, slot) in [
                    ("rds_on_ohm", &mut pin.rds_on_ohm),
                    ("pull_ohm", &mut pin.pull_ohm),
                    ("leak_ohm", &mut pin.leak_ohm),
                ] {
                    if let Some(v) = p.get(key) {
                        let x = v.as_finite().ok_or_else(|| {
                            err("E-Y3405", format!("引脚 `{id}` 的 `{key}` 必须是有限数值"))
                        })?;
                        if x <= 0.0 {
                            return Err(err(
                                "E-Y3502",
                                format!("引脚 `{id}` 的 `{key}` 必须为正，实际 {x}"),
                            ));
                        }
                        *slot = x;
                    }
                }
                pins.push(pin);
            }
        }

        if elements.is_empty() && pins.is_empty() {
            return Err(err("E-Y3405", "网表既没有元件也没有引脚：没有可解的东西"));
        }

        Ok(Netlist {
            ground,
            elements,
            pins,
            io_v,
        })
    }

    /// 所有出现过的节点名（含 ground 与引脚节点），按首次出现顺序。
    pub fn nodes(&self) -> Vec<String> {
        // 参考节点**总是**节点表的一员：引脚是"对地"源，即使没有任何元件提到 GND，
        // 地也是电路的隐含参考点（否则 union-find 连"地"这个槽位都找不到）。
        let mut out: Vec<String> = vec![self.ground.clone()];
        for e in &self.elements {
            for n in [&e.a, &e.b] {
                if !out.iter().any(|x| x == n) {
                    out.push(n.clone());
                }
            }
        }
        for p in &self.pins {
            if !out.iter().any(|x| x == &p.node) {
                out.push(p.node.clone());
            }
        }
        out
    }

    // ────────────────────────── 装配（op 与瞬态共用） ──────────────────────────

    /// 未知量布局：非地节点 + （按模式）需要支路电流的元件。
    fn layout(&self, op: bool) -> Result<Layout, Box<Diagnostic>> {
        let all = self.nodes();
        // "有没有地"的判据：有元件接地，或存在引脚（引脚是显式对地的源）。
        let touches_ground = self
            .elements
            .iter()
            .any(|e| e.a == self.ground || e.b == self.ground)
            || !self.pins.is_empty();
        if !touches_ground {
            return Err(err(
                "E-Y3404",
                format!(
                    "参考节点 `{}` 没有连接到任何元件；全网必须有唯一地",
                    self.ground
                ),
            ));
        }
        let nodes: Vec<String> = all.iter().filter(|n| **n != self.ground).cloned().collect();
        let mut branch = vec![None; self.elements.len()];
        let mut m = 0usize;
        for (i, e) in self.elements.iter().enumerate() {
            let needs = if op {
                e.kind.needs_branch_in_op()
            } else {
                e.kind.needs_branch()
            };
            if needs {
                branch[i] = Some(m);
                m += 1;
            }
        }
        let size = nodes.len() + m;
        if size > MAX_UNKNOWNS {
            return Err(err(
                "E-Y3402",
                format!("未知量数 {size} 超出预算 {MAX_UNKNOWNS}"),
            ));
        }

        // 悬浮子网：与矩阵连通性保持一致——op 下电容开路、电感短路；瞬态下 C/L 都有伴随电导。
        let n = all.len();
        let mut uf: Vec<usize> = (0..n).collect();
        fn find(uf: &mut [usize], mut x: usize) -> usize {
            while uf[x] != x {
                uf[x] = uf[uf[x]];
                x = uf[x];
            }
            x
        }
        let slot = |name: &str| all.iter().position(|x| x == name).expect("引脚必在节点表");
        // ── 引脚冲突（`E-Y3104`）──
        // 只有**强驱动**（推挽）之间才会对拉；两路同电平的推挽并联是合法的。
        for node in &all {
            let strong: Vec<&Pin> = self
                .pins
                .iter()
                .filter(|p| &p.node == node && p.drive.is_strong())
                .collect();
            if strong.len() < 2 {
                continue;
            }
            let (v0, _) = strong[0].drive.thevenin(strong[0], self.io_v);
            let conflicting: Vec<&Pin> = strong
                .iter()
                .copied()
                .filter(|p| {
                    let (v, _) = p.drive.thevenin(p, self.io_v);
                    (v - v0).abs() > 1e-12
                })
                .collect();
            if !conflicting.is_empty() {
                let names: Vec<String> = strong
                    .iter()
                    .map(|p| format!("{}={}", p.id, p.drive.as_str()))
                    .collect();
                return Err(err(
                    "E-Y3104",
                    format!(
                        "节点 `{node}` 上有推挽输出冲突：{}。                         强驱动对拉会烧器件，必须先查固件的引脚配置",
                        names.join("、")
                    ),
                ));
            }
        }

        // ── 引脚提供的直流通路 ──
        // 只由"不提供通路"的引脚（高阻/模拟）组成的节点，等于没人驱动它。
        for node in &all {
            if node == &self.ground {
                continue;
            }
            let has_elem = self.elements.iter().any(|e| &e.a == node || &e.b == node);
            let pins: Vec<&Pin> = self.pins.iter().filter(|p| &p.node == node).collect();
            if !has_elem && !pins.is_empty() && pins.iter().all(|p| !p.drive.provides_dc_path()) {
                let names: Vec<&str> = pins.iter().map(|p| p.id.as_str()).collect();
                return Err(err(
                    "E-Y3105",
                    format!(
                        "节点 `{node}` 只接了 {}，而且都是高阻/模拟/开漏高——\
                         没有任何上拉或驱动，读回电平不可信（`Unknown` 不是这么用的）",
                        names.join("、")
                    ),
                ));
            }
        }

        for e in &self.elements {
            let connects = match e.kind {
                ElemKind::Resistor | ElemKind::VSource | ElemKind::ISource => {
                    // 电流源不提供直流通路；但瞬态下它也不提供电导，同样跳过
                    matches!(e.kind, ElemKind::Resistor | ElemKind::VSource)
                }
                ElemKind::Inductor => op,   // op 下是短路；瞬态下是伴随电导
                ElemKind::Capacitor => !op, // op 下开路；瞬态下是伴随电导
                // 二极管/LED 总有 Roff（≥1 GΩ）构成的通路，op 与瞬态都算"有人连着"；
                // 外部包元件同理（包返回的 gd 恒为正）
                ElemKind::Diode | ElemKind::Led | ElemKind::External => true,
            };
            if !connects {
                continue;
            }
            let (ra, rb) = (find(&mut uf, slot(&e.a)), find(&mut uf, slot(&e.b)));
            if ra != rb {
                uf[ra] = rb;
            }
        }
        // 引脚的戴维南等效对地 → 提供到地的通路
        for p in &self.pins {
            if !p.drive.provides_dc_path() {
                continue;
            }
            let (rn, rg) = (
                find(&mut uf, slot(&p.node)),
                find(&mut uf, slot(&self.ground)),
            );
            if rn != rg {
                uf[rn] = rg;
            }
        }
        let gcomp = find(&mut uf, slot(&self.ground));
        let mut floating: Vec<&str> = Vec::new();
        for name in &all {
            if name == &self.ground {
                continue;
            }
            if find(&mut uf, slot(name)) != gcomp {
                floating.push(name.as_str());
            }
        }
        if !floating.is_empty() {
            floating.sort_unstable();
            return Err(err(
                "E-Y3403",
                format!(
                    "存在悬浮子网（没有到 `{}` 的直流通路）：{}",
                    self.ground,
                    floating.join("、")
                ),
            ));
        }
        Ok(Layout {
            nodes,
            branch,
            size,
        })
    }

    fn node_idx(lay: &Layout, ground: &str, name: &str) -> Option<usize> {
        if name == ground {
            None
        } else {
            lay.nodes.iter().position(|x| x == name)
        }
    }

    /// 装配 `G`。**矩阵只依赖模式**（瞬态的伴随电导由固定步长决定），
    /// 所以整个瞬态可以"**因子一次、回代多次**"。
    fn assemble(&self, lay: &Layout, kind: Kind, h: f64, nl: &Nl) -> Mat {
        let mut g = Mat::new(lay.size);
        for (i, e) in self.elements.iter().enumerate() {
            let ia = Self::node_idx(lay, &self.ground, &e.a);
            let ib = Self::node_idx(lay, &self.ground, &e.b);
            let stamp_conductance = |g: &mut Mat, gv: f64| {
                if let Some(a) = ia {
                    g.add(a, a, gv);
                }
                if let Some(b) = ib {
                    g.add(b, b, gv);
                }
                if let (Some(a), Some(b)) = (ia, ib) {
                    g.add(a, b, -gv);
                    g.add(b, a, -gv);
                }
            };
            match e.kind {
                ElemKind::Resistor => stamp_conductance(&mut g, 1.0 / e.value),
                ElemKind::Capacitor => {
                    if kind == Kind::Tran {
                        // 后向欧拉伴随电导 Geq = C/h
                        stamp_conductance(&mut g, e.value / h);
                    }
                }
                ElemKind::Inductor => {
                    if kind == Kind::Tran {
                        // 后向欧拉伴随电导 Geq = h/L
                        stamp_conductance(&mut g, h / e.value);
                    } else {
                        // 直流下电感 = 短路 = 0V 支路
                        Self::stamp_branch(&mut g, lay, i, ia, ib);
                    }
                }
                ElemKind::VSource => Self::stamp_branch(&mut g, lay, i, ia, ib),
                ElemKind::ISource => {}
                // 二极管/LED 的**诺顿伴随模型**：状态由上次迭代决定（PWL 分段线性）
                ElemKind::Diode | ElemKind::Led => {
                    stamp_conductance(&mut g, self.diode_gd(i, nl));
                }
                // 外部包元件的电导由包算出来（本轮迭代的结果）
                ElemKind::External => {
                    if let Some(c) = &nl.ext[i] {
                        stamp_conductance(&mut g, c.gd);
                    }
                }
            }
        }
        // 引脚：戴维南（V, R）对地 → 诺顿电导 1/R 到地
        for p in &self.pins {
            if let Some(n) = Self::node_idx(lay, &self.ground, &p.node) {
                let (_, r) = p.drive.thevenin(p, self.io_v);
                g.add(n, n, 1.0 / r);
            }
        }
        g
    }

    /// 二极管/LED 在当前分段状态下的电导。
    fn diode_gd(&self, i: usize, nl: &Nl) -> f64 {
        let e = &self.elements[i];
        if nl.on.get(i).copied().unwrap_or(false) {
            if e.kind == ElemKind::Led {
                // LED 在小电流下等效电阻更大（避免"零电流也 2V"的非物理行为）——
                // 这里沿用 PWL 的 `Rf`，但电流为负时会在牛顿里被切回截止。
            }
            1.0 / e.extra_of("series_resistance_ohm")
        } else {
            1.0 / e.extra_of("reverse_leak_ohm")
        }
    }

    fn stamp_branch(g: &mut Mat, lay: &Layout, i: usize, ia: Option<usize>, ib: Option<usize>) {
        let k = lay.branch[i].expect("支路元件必须有支路下标");
        let n = lay.nodes.len();
        if let Some(a) = ia {
            g.add(a, n + k, 1.0);
            g.add(n + k, a, 1.0);
        }
        if let Some(b) = ib {
            g.add(b, n + k, -1.0);
            g.add(n + k, b, -1.0);
        }
    }

    /// 装配右端项（每一步都可能变：源值与伴随电流源）。
    ///
    /// 命名上刻意用 `rhs` 而不是 `b`：下面会出现 `if let Some(nb) = ib` 这类按节点下标的
    /// 绑定，若向量也叫 `b` 就会被**遮蔽**成 usize，编译器报错还算走运，
    /// 换个写法就会变成静默的错下标。
    fn rhs(&self, lay: &Layout, kind: Kind, h: f64, st: &State, nl: &Nl) -> Vec<f64> {
        let mut rhs = vec![0.0f64; lay.size];
        let nn = lay.nodes.len();
        for (i, e) in self.elements.iter().enumerate() {
            let ia = Self::node_idx(lay, &self.ground, &e.a);
            let ib = Self::node_idx(lay, &self.ground, &e.b);
            // `inject_current(from, to, amp)`：**电流 `amp` 从 `from` 节点流向 `to` 节点**
            // （即：从 from 抽出、注入 to）。
            //
            // 名字必须把方向写死——这里连续踩过三次符号错误（二极管、LED、外部包），
            // 每次都是"inject 到底是注入还是抽出"这个问题。含糊的名字会一直复现同一类 bug。
            let inject_current =
                |rhs: &mut Vec<f64>, from: Option<usize>, to: Option<usize>, amp: f64| {
                    if let Some(x) = from {
                        rhs[x] -= amp;
                    }
                    if let Some(y) = to {
                        rhs[y] += amp;
                    }
                };
            match e.kind {
                ElemKind::VSource => {
                    rhs[nn + lay.branch[i].expect("电压源必有支路")] = e.value;
                }
                ElemKind::ISource => {
                    // 元件内部 a→b：从 a 抽出、注入 b
                    if let Some(x) = ia {
                        rhs[x] -= e.value;
                    }
                    if let Some(y) = ib {
                        rhs[y] += e.value;
                    }
                }
                ElemKind::Capacitor if kind == Kind::Tran => {
                    // i = Geq·v − Geq·v(h) ⇒ RHS 注入 +Geq·v(h)（从 b 注入 a？→ 见下）
                    // 推导：i_C(a→b) = Geq·(v_a − v_b) − Geq·v(h)
                    //   把 −Geq·v(h) 移到右端 ⇒ 等效电流源 −Ieq 从 a 流向 b，
                    //   即注入 b、从 a 抽出。
                    let ieq = (e.value / h) * st.cap_v[i];
                    inject_current(&mut rhs, ia, ib, -ieq);
                }
                ElemKind::Inductor if kind == Kind::Tran => {
                    // i_L = Geq·v + i(h) ⇒ 等效电流源 +i(h) 从 a 流向 b
                    let ieq = st.ind_i[i];
                    inject_current(&mut rhs, ia, ib, ieq);
                }
                ElemKind::Inductor => {
                    rhs[nn + lay.branch[i].expect("直流电感必有支路")] = 0.0;
                }
                // 外部包元件：`i = gd·v + ieq` → `ieq` 从 a 流向 b
                ElemKind::External => {
                    if let Some(c) = &nl.ext[i] {
                        inject_current(&mut rhs, ia, ib, c.ieq);
                    }
                }
                // 二极管导通时是 `Vf` + `Rf`：`i = gd·v − gd·Vf`，
                // 把常数项移到右端 → 等效注入 `gd·Vf` 进 a、抽出 b。
                ElemKind::Diode | ElemKind::Led if nl.on[i] => {
                    let gd = self.diode_gd(i, nl);
                    let vf = self.elements[i].value;
                    // 推导（a→b 为导通方向）：`i = gd·(v_a−v_b) − gd·Vf`
                    //   ⇒ 节点 a 的方程 ... + gd·(v_a−v_b) = **+**gd·Vf
                    //   ⇒ 右端 a 加、b 减。
                    // `inject_rhs(na,nb,amp)` 的语义是"从 na 抽出、注入 nb"，所以这里要**交换参数**；
                    // 一开始写成 `inject_rhs(ia, ib, gd·vf)` 会让二极管"越导越负"，
                    // 表现就是牛顿状态在导通/截止之间来回振荡、报 E-Y3401。
                    inject_current(&mut rhs, ib, ia, gd * vf);
                }
                _ => {}
            }
        }
        // 引脚：诺顿电流源 V/R 注入节点（源对地，所以只需注入）
        for p in &self.pins {
            if let Some(n) = Self::node_idx(lay, &self.ground, &p.node) {
                let (v, r) = p.drive.thevenin(p, self.io_v);
                if v != 0.0 {
                    rhs[n] += v / r;
                }
            }
        }
        rhs
    }

    /// 由解向量 `x` 组装可读结果（节点电压 + 每个元件的 v/i/p）。
    fn report(&self, lay: &Layout, kind: Kind, h: f64, x: &[f64], st: &State, nl: &Nl) -> Solution {
        let n = lay.nodes.len();
        let mut nodes: BTreeMap<String, f64> = BTreeMap::new();
        nodes.insert(self.ground.clone(), 0.0);
        for (i, name) in lay.nodes.iter().enumerate() {
            nodes.insert(name.clone(), clean(x[i]));
        }
        // 求值期告警（过流、弱冲突等）：先声明，元件循环里往里追加
        let mut warnings: Vec<String> = Vec::new();
        let mut elements = Vec::with_capacity(self.elements.len());
        for (i, e) in self.elements.iter().enumerate() {
            let v0 = *nodes.get(&e.a).unwrap_or(&0.0);
            let v1 = *nodes.get(&e.b).unwrap_or(&0.0);
            let v = v0 - v1;
            let cur = match e.kind {
                ElemKind::Resistor => v / e.value,
                ElemKind::ISource => e.value,
                ElemKind::Capacitor => {
                    if kind == Kind::Tran {
                        (e.value / h) * (v - st.cap_v[i])
                    } else {
                        0.0 // 直流下开路，电流恒为 0
                    }
                }
                ElemKind::Inductor => {
                    if kind == Kind::Tran {
                        // i = Geq·v + i(h)
                        (h / e.value) * v + st.ind_i[i]
                    } else {
                        x[n + lay.branch[i].unwrap()]
                    }
                }
                ElemKind::VSource => x[n + lay.branch[i].unwrap()],
                // 外部包元件：电流由包给出（`i = gd·v + ieq`，用本轮伴随模型算）
                ElemKind::External => match &nl.ext[i] {
                    Some(c) => c.gd * v + c.ieq,
                    None => 0.0,
                },
                // 二极管/LED：导通 = (v−Vf)/Rf；截止 = v/Roff
                ElemKind::Diode | ElemKind::Led => {
                    let vf = e.value;
                    if nl.on[i] {
                        (v - vf) / e.extra_of("series_resistance_ohm")
                    } else {
                        v / e.extra_of("reverse_leak_ohm")
                    }
                }
            };
            // LED 的**亮度**：`(i/rated)^gamma` 截断到 0..1。
            // 这是"亮度 = 电流"这条链的落点——上层的断言从此可以写"灯亮多少"，
            // 而不是"引脚电平是什么"。
            let brightness = if e.kind == ElemKind::External {
                nl.ext[i].as_ref().and_then(|c| c.brightness)
            } else if e.kind == ElemKind::Led {
                let rated = e.extra_of("rated_current_a");
                let gamma = e.extra_of("brightness_gamma");
                let ratio = if rated > 0.0 { cur / rated } else { 0.0 };
                Some(if cur > 0.0 {
                    ratio.clamp(0.0, 1.0).powf(gamma)
                } else {
                    0.0
                })
            } else {
                None
            };
            if e.kind == ElemKind::Led {
                let rated = e.extra_of("rated_current_a");
                if cur > rated {
                    warnings.push(format!(
                        "LED `{}` 电流 {:.4} A 超过额定 {:.4} A（{:.1}×）——\
                         检查是否漏了限流电阻",
                        e.id,
                        cur,
                        rated,
                        cur / rated
                    ));
                }
            }
            elements.push(SolvedElem {
                id: e.id.clone(),
                kind: e.kind,
                a: e.a.clone(),
                b: e.b.clone(),
                voltage_v: clean(v),
                current_a: clean(cur),
                power_w: clean(v * cur),
                brightness,
            });
        }
        // 引脚读回：电平由**解出的节点电压**判定（不是由固件意图决定）
        let mut pins = Vec::with_capacity(self.pins.len());
        for p in &self.pins {
            let v = *nodes.get(&p.node).unwrap_or(&0.0);
            let level = Level::from_voltage(v, self.io_v);
            // 弱冲突（`W-Y3106` 语义）：同一节点上同时有上拉与下拉
            pins.push(PinReading {
                id: p.id.clone(),
                node: p.node.clone(),
                drive: p.drive,
                voltage_v: clean(v),
                level,
            });
        }
        let mut per_node_pull_up = std::collections::BTreeSet::new();
        let mut per_node_pull_down = std::collections::BTreeSet::new();
        for p in &self.pins {
            match p.drive {
                Drive::InputPullUp => {
                    per_node_pull_up.insert(p.node.clone());
                }
                Drive::InputPullDown => {
                    per_node_pull_down.insert(p.node.clone());
                }
                _ => {}
            }
        }
        for n in per_node_pull_up.intersection(&per_node_pull_down) {
            warnings.push(format!(
                "节点 `{n}` 上同时存在上拉与下拉（弱冲突，按 W-Y3106 告警并继续求解）"
            ));
        }

        Solution {
            nodes,
            elements,
            pins,
            warnings,
        }
    }

    /// 一轮求解（含牛顿迭代）。
    ///
    /// 线性电路只解一次就返回；非线性电路（二极管/LED）按 `docs/05 §3` 的
    /// **分段线性 + 状态由上次迭代决定** 迭代，直到状态不再变化。
    /// 不收敛 → `E-Y3401`（附迭代次数）。
    fn solve_once(
        &self,
        lay: &Layout,
        kind: Kind,
        h: f64,
        st: &State,
    ) -> Result<(Solution, u32), Box<Diagnostic>> {
        self.solve_once_ext(lay, kind, h, st, None, 0)
    }

    fn solve_once_ext(
        &self,
        lay: &Layout,
        kind: Kind,
        h: f64,
        st: &State,
        mut ext: Option<&mut dyn ExternalModels>,
        t_us: u64,
    ) -> Result<(Solution, u32), Box<Diagnostic>> {
        let nl_count = self.elements.len();
        let has_nl = self.elements.iter().any(|e| e.kind.is_nonlinear());
        let has_ext = self.elements.iter().any(|e| e.kind.is_external());
        let mut nl = Nl::new(nl_count);
        let mut iters = 0u32;
        let mut prev_v: Vec<f64> = vec![0.0; nl_count];
        loop {
            iters += 1;
            let g = self.assemble(lay, kind, h, &nl);
            let lu = g.lu().map_err(|why| {
                err(
                    "E-Y3403",
                    format!("矩阵奇异（{why}）：常见原因是理想电压源并联或悬浮子网"),
                )
            })?;
            let b = self.rhs(lay, kind, h, st, &nl);
            let x = lu.solve(&b);
            let sol = self.report(lay, kind, h, &x, st, &nl);
            // 外部包元件：把**本轮解出的端电压**交给包，换回新的伴随模型。
            //
            // **必须限幅**（SPICE 的 `pnjlim` 同一个道理）：指数律器件上，
            // 相邻两轮解可能从 3.3V 直接跳到 0V，无限幅时会在两者之间**永久振荡**。
            // 每轮最多允许变化 `EXT_V_STEP`（0.1V），让迭代一步一步走向工作点。
            // 另外这是**批量**调用：一次带全部外部实例，而不是一实例一次 IPC。
            let mut ext_moved = false;
            if has_ext {
                if let Some(e) = ext.as_mut() {
                    let items: Vec<(String, f64)> = self
                        .elements
                        .iter()
                        .enumerate()
                        .filter(|(_, e)| e.kind.is_external())
                        .map(|(i, e)| {
                            let v_raw = sol.elem(&e.id).map(|x| x.voltage_v).unwrap_or(0.0);
                            let step = (v_raw - prev_v[i]).clamp(-EXT_V_STEP, EXT_V_STEP);
                            let v_lim = prev_v[i] + step;
                            // **收敛判据必须比"线性化点"**（`prev_v`），不能比限幅后的
                            // `v_lim`：只要步长没被截断，`v_lim` 就恒等于 `v_raw`，
                            // 于是"永远收敛"——第一版就是这么假收敛到 1.0977V、
                            // 残差差了 11 mA 的（解和伴随模型用的不是同一个电压）。
                            if (v_raw - prev_v[i]).abs() > 1e-9 {
                                ext_moved = true;
                            }
                            prev_v[i] = v_lim;
                            (e.id.clone(), v_lim)
                        })
                        .collect();
                    let comps = e
                        .companions(t_us, &items)
                        .map_err(|why| err("E-Y3401", format!("外部模型包求值失败：{why}")))?;
                    for (k, i) in self
                        .elements
                        .iter()
                        .enumerate()
                        .filter(|(_, e)| e.kind.is_external())
                        .map(|(i, _)| i)
                        .enumerate()
                    {
                        nl.ext[i] = Some(comps[k].clone());
                    }
                }
            }
            if !has_nl && !has_ext {
                return Ok((sol, iters));
            }
            // 一致性：导通态电流必须为正；截止态端电压不得超过 Vf
            let mut changed = false;
            for (i, e) in self.elements.iter().enumerate() {
                if !e.kind.is_nonlinear() {
                    continue;
                }
                let (v, cur) = sol
                    .elem(&e.id)
                    .map(|s| (s.voltage_v, s.current_a))
                    .unwrap_or((0.0, 0.0));
                let want_on = if nl.on[i] { cur > 0.0 } else { v > e.value };
                if want_on != nl.on[i] {
                    nl.on[i] = want_on;
                    changed = true;
                }
            }
            if !changed && !ext_moved {
                return Ok((sol, iters));
            }
            if iters >= MAX_NEWTON {
                return Err(err(
                    "E-Y3401",
                    format!(
                        "牛顿迭代 {MAX_NEWTON} 次仍未收敛（分段线性状态在振荡）；                         常见原因是二极管被理想电压源直接钳位，或两只二极管互相拉锯"
                    ),
                ));
            }
        }
    }

    /// 执行一步：解 + 推进历史状态。
    fn step(
        &self,
        lay: &Layout,
        lu: &Lu,
        h: f64,
        st: &mut State,
    ) -> Result<Solution, Box<Diagnostic>> {
        let _ = lu;
        let (sol, _) = self.solve_once(lay, Kind::Tran, h, st)?;
        for (i, e) in self.elements.iter().enumerate() {
            match e.kind {
                ElemKind::Capacitor => {
                    let s = sol.elem(&e.id).map(|x| x.voltage_v).unwrap_or(0.0);
                    st.cap_v[i] = s;
                }
                ElemKind::Inductor => {
                    let s = sol.elem(&e.id).map(|x| x.current_a).unwrap_or(0.0);
                    st.ind_i[i] = s;
                }
                _ => {}
            }
        }
        Ok(sol)
    }

    // ────────────────────────── 对外接口 ──────────────────────────

    /// 解直流工作点（`op`）。
    ///
    /// 动态元件的直流等效：**电容开路**、**电感短路**（0V 支路）。
    pub fn solve_op(&self) -> Result<Solution, Box<Diagnostic>> {
        let lay = self.layout(true)?;
        let (sol, _) = self.solve_once(&lay, Kind::Op, 0.0, &State::default())?;
        Ok(sol)
    }

    /// 用**外部模型包**解直流工作点（`zmodel/1`）。
    ///
    /// 外部包元件在网表里写成 `"kind":"external","model":"<名字>","params":{…}`，
    /// 求解器会在牛顿迭代中把它们当作非线性元件：每轮把端电压批量交给包，
    /// 拿回伴随模型再 stamping。**包只算数值，矩阵与收敛在引擎里**。
    pub fn solve_op_with(
        &self,
        ext: Option<&mut dyn ExternalModels>,
    ) -> Result<Solution, Box<Diagnostic>> {
        if self.elements.iter().any(|e| e.kind.is_external()) && ext.is_none() {
            return Err(err(
                "E-Y3405",
                "网表里有 `kind: external` 元件，但本次没有提供模型包（不能静默当成开路）",
            ));
        }
        let lay = self.layout(true)?;
        let st = State::default();
        let (sol, _) = match ext {
            Some(e) => self.solve_once_ext(&lay, Kind::Op, 0.0, &st, Some(e), 0)?,
            None => self.solve_once_ext(&lay, Kind::Op, 0.0, &st, None, 0)?,
        };
        Ok(sol)
    }

    /// 网表里有哪些外部包实例（供宿主初始化）。
    pub fn external_instances(&self) -> Vec<model::ModelInstance> {
        self.elements
            .iter()
            .filter(|e| e.kind.is_external())
            .map(|e| model::ModelInstance {
                id: e.id.clone(),
                params: e.external_params.clone(),
            })
            .collect()
    }

    /// 解瞬态（后向欧拉，固定步长）。
    ///
    /// - 初值优先取元件声明的 `ic_v`/`ic_i`，否则取**直流工作点**的解
    ///   （SPICE 的常规行为；不显式给初值的 RC 电路本来就已经"充满"，瞬态里不会变化）；
    /// - `probe` 可以是**节点名**（取电压）或**元件 id**（取电流）；
    /// - 采样点从 `t = h` 到 `t = tstop`，共 `steps` 个点（`t=0` 是初值，不进序列）。
    pub fn solve_tran(
        &self,
        dt: f64,
        tstop: f64,
        probes: &[String],
    ) -> Result<Transient, Box<Diagnostic>> {
        let steps = self.tran_steps(dt, tstop)?;
        self.run_tran(dt, steps, probes, None)
    }

    /// **从快照继续**瞬态（断点续跑 / 时间轴回拖）。
    ///
    /// `tstop_extra` 是从快照时刻**再跑多久**；`dt` 必须与快照一致（否则报错，
    /// 不允许"悄悄换步长接着跑"——那会让结果不可比）。
    pub fn solve_tran_continue(
        &self,
        dt: f64,
        tstop_extra: f64,
        probes: &[String],
        snap: &Snapshot,
    ) -> Result<Transient, Box<Diagnostic>> {
        self.check_snapshot(dt, snap)?;
        let steps = self.tran_steps(dt, tstop_extra)?;
        self.run_tran(dt, steps, probes, Some(snap))
    }

    fn tran_steps(&self, dt: f64, tstop: f64) -> Result<usize, Box<Diagnostic>> {
        if dt.is_nan() || dt <= 0.0 || !dt.is_finite() {
            return Err(err("E-Y3405", format!("步长 dt 必须为正，实际 {dt}")));
        }
        if tstop.is_nan() || tstop <= 0.0 || !tstop.is_finite() {
            return Err(err("E-Y3405", format!("时长 tstop 必须为正，实际 {tstop}")));
        }
        let steps = (tstop / dt).round();
        if steps < 1.0 {
            return Err(err(
                "E-Y3405",
                format!("tstop({tstop}) 小于一个步长({dt})，没有可执行的步"),
            ));
        }
        let steps = steps as usize;
        if steps > MAX_STEPS {
            return Err(err(
                "E-Y3402",
                format!("步数 {steps} 超出预算 {MAX_STEPS}（调大 dt 或缩短 tstop）"),
            ));
        }
        Ok(steps)
    }

    /// 校验快照能不能用在这个网表上。**宁可报错，也不要算出一堆错位的结果。**
    fn check_snapshot(&self, dt: f64, snap: &Snapshot) -> Result<(), Box<Diagnostic>> {
        if (snap.dt_s - dt).abs() > 1e-18 {
            return Err(err(
                "E-Y3405",
                format!(
                    "快照的步长是 {}，本次给的是 {dt}；不允许换步长续跑（结果不可比）",
                    snap.dt_s
                ),
            ));
        }
        let ids: Vec<&str> = self.elements.iter().map(|e| e.id.as_str()).collect();
        let snap_ids: Vec<&str> = snap.elements.iter().map(|s| s.as_str()).collect();
        if ids != snap_ids {
            return Err(err(
                "E-Y3405",
                format!(
                    "快照来自另一个电路（元件表不一致）：快照 [{}]，当前 [{}]",
                    snap_ids.join(","),
                    ids.join(",")
                ),
            ));
        }
        if snap.cap_v.len() != ids.len() || snap.ind_i.len() != ids.len() {
            return Err(err("E-Y3405", "快照的状态数组长度与元件数不一致"));
        }
        Ok(())
    }

    fn run_tran(
        &self,
        dt: f64,
        steps: usize,
        probes: &[String],
        start: Option<&Snapshot>,
    ) -> Result<Transient, Box<Diagnostic>> {
        // 校验 probe 名字，避免"打错一个字母却静默拿到空序列"
        for p in probes {
            let is_node = self.nodes().iter().any(|n| n == p);
            let is_elem = self.elements.iter().any(|e| &e.id == p);
            if !is_node && !is_elem {
                return Err(err(
                    "E-Y3405",
                    format!(
                        "probe `{p}` 既不是节点名也不是元件 id；可用节点：{}",
                        self.nodes().join("、")
                    ),
                ));
            }
        }

        let lay = self.layout(false)?;
        // **线性**电路的矩阵不随步变 → 因子一次、回代多次；
        // **含非线性元件**时状态每步都可能变，由 `solve_once` 内部重新装配并分解。
        let linear = !self.elements.iter().any(|e| e.kind.is_nonlinear());
        let lu = if linear {
            let g = self.assemble(&lay, Kind::Tran, dt, &Nl::default());
            Some(
                g.lu()
                    .map_err(|why| err("E-Y3403", format!("瞬态矩阵奇异（{why}）")))?,
            )
        } else {
            None
        };

        // 初值：优先用快照；否则"显式 ic → 直流工作点"
        let (mut st, start_step) = match start {
            Some(s) => (
                State {
                    cap_v: s.cap_v.clone(),
                    ind_i: s.ind_i.clone(),
                },
                s.step,
            ),
            None => {
                let op = self.solve_op()?;
                let mut st = State {
                    cap_v: vec![0.0; self.elements.len()],
                    ind_i: vec![0.0; self.elements.len()],
                };
                for (i, e) in self.elements.iter().enumerate() {
                    match e.kind {
                        ElemKind::Capacitor => {
                            st.cap_v[i] = e.ic.unwrap_or_else(|| {
                                op.elem(&e.id).map(|x| x.voltage_v).unwrap_or(0.0)
                            });
                        }
                        ElemKind::Inductor => {
                            st.ind_i[i] = e.ic.unwrap_or_else(|| {
                                op.elem(&e.id).map(|x| x.current_a).unwrap_or(0.0)
                            });
                        }
                        _ => {}
                    }
                }
                (st, 0)
            }
        };

        let mut series: BTreeMap<String, Vec<(f64, f64)>> = BTreeMap::new();
        for p in probes {
            series.insert(p.clone(), Vec::with_capacity(steps));
        }
        let mut last = self.report(
            &lay,
            Kind::Tran,
            dt,
            &vec![0.0; lay.size],
            &st,
            &Nl::new(self.elements.len()),
        );
        for k in 1..=steps {
            let sol = match &lu {
                Some(lu) => self.step(&lay, lu, dt, &mut st)?,
                None => {
                    let (s, _) = self.solve_once(&lay, Kind::Tran, dt, &st)?;
                    for (i, e) in self.elements.iter().enumerate() {
                        match e.kind {
                            ElemKind::Capacitor => {
                                st.cap_v[i] = s.elem(&e.id).map(|x| x.voltage_v).unwrap_or(0.0)
                            }
                            ElemKind::Inductor => {
                                st.ind_i[i] = s.elem(&e.id).map(|x| x.current_a).unwrap_or(0.0)
                            }
                            _ => {}
                        }
                    }
                    s
                }
            };
            let t = (start_step + k) as f64 * dt;
            for p in probes {
                let v = match sol.nodes.get(p) {
                    Some(v) => *v,
                    None => sol.elem(p).map(|e| e.current_a).unwrap_or(f64::NAN),
                };
                if let Some(s) = series.get_mut(p) {
                    s.push((clean(t), clean(v)));
                }
            }
            last = sol;
        }
        Ok(Transient {
            dt_s: dt,
            tstop_s: (start_step + steps) as f64 * dt,
            steps,
            series,
            final_state: last,
            state: Snapshot {
                dt_s: dt,
                step: start_step + steps,
                cap_v: st.cap_v.clone(),
                ind_i: st.ind_i.clone(),
                elements: self.elements.iter().map(|e| e.id.clone()).collect(),
            },
        })
    }

    // ────────────────────────── 参数误差与变体运行 ──────────────────────────

    /// 有没有任何元件声明了误差。
    pub fn has_tolerance(&self) -> bool {
        self.elements
            .iter()
            .any(|e| e.tolerance.map(|t| t.rel > 0.0).unwrap_or(false))
    }

    /// 生成变体网表：每个变体给出 `(标签, 赋值清单, 网表)`。
    ///
    /// - `Nominal`：一个变体（标称），不产生赋值；
    /// - `Worst`：两个角（全部取 **最小** / 全部取 **最大**），确定性、不需要种子；
    /// - `MonteCarlo`：`samples` 个变体，抽样由 `(seed, 元件 id, 参数名)` 推导。
    pub fn variants(
        &self,
        mode: VarMode,
        seed: u64,
        samples: usize,
    ) -> Result<Vec<Variant>, Box<Diagnostic>> {
        let tainted: Vec<(usize, variation::Tolerance)> = self
            .elements
            .iter()
            .enumerate()
            .filter_map(|(i, e)| e.tolerance.filter(|t| t.rel > 0.0).map(|t| (i, t)))
            .collect();
        let mut out = Vec::new();
        match mode {
            VarMode::Nominal => out.push(Variant {
                label: "nominal".to_string(),
                assigned: Vec::new(),
                netlist: self.clone(),
            }),
            VarMode::Worst => {
                for (label, sign) in [("min", -1.0), ("max", 1.0)] {
                    let mut nl = self.clone();
                    let mut assigned = Vec::new();
                    for (i, tol) in &tainted {
                        let e = &self.elements[*i];
                        let v = e.value * (1.0 + sign * tol.rel);
                        assigned.push(Assigned {
                            elem: e.id.clone(),
                            param: e.kind.param_name(),
                            nominal: e.value,
                            value: v,
                        });
                        nl.elements[*i].value = v;
                    }
                    out.push(Variant {
                        label: label.to_string(),
                        assigned,
                        netlist: nl,
                    });
                }
            }
            VarMode::MonteCarlo => {
                if samples == 0 {
                    return Err(err("E-Y3405", "Monte Carlo 样本数必须 ≥ 1"));
                }
                let total = samples as u64 * self.elements.len() as u64;
                if total > MAX_MC_DRAWS {
                    return Err(err(
                        "E-Y3402",
                        format!("Monte Carlo 抽样数 {total} 超出预算 {MAX_MC_DRAWS}（减小样本数）"),
                    ));
                }
                for k in 0..samples {
                    let mut nl = self.clone();
                    let mut assigned = Vec::new();
                    for (i, tol) in &tainted {
                        let e = &self.elements[*i];
                        // 每个样本再叠一层 `k`：否则所有样本会完全相同
                        let s = variation::sub_seed(seed, &e.id, e.kind.param_name())
                            ^ (k as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
                        let v = variation::draw(e.value, tol, s, &e.id, e.kind.param_name());
                        assigned.push(Assigned {
                            elem: e.id.clone(),
                            param: e.kind.param_name(),
                            nominal: e.value,
                            value: v,
                        });
                        nl.elements[*i].value = v;
                    }
                    out.push(Variant {
                        label: format!("mc#{k}"),
                        assigned,
                        netlist: nl,
                    });
                }
            }
        }
        Ok(out)
    }

    /// 带参数误差的直流工作点：跑所有变体并汇总统计。
    pub fn solve_op_varied(&self, cfg: &VarConfig) -> Result<VarResult, Box<Diagnostic>> {
        let variants = self.variants(cfg.mode, cfg.seed, cfg.samples)?;
        let mut runs = Vec::with_capacity(variants.len());
        let mut series: BTreeMap<String, Vec<f64>> = BTreeMap::new();
        for v in &variants {
            let sol = v.netlist.solve_op()?;
            for (k, val) in &sol.nodes {
                series.entry(k.clone()).or_default().push(*val);
            }
            for e in &sol.elements {
                series.entry(e.id.clone()).or_default().push(e.current_a);
            }
            runs.push(VarRun {
                label: v.label.clone(),
                assigned: v.assigned.clone(),
                final_solution: sol,
                probe_final: BTreeMap::new(),
            });
        }
        Ok(self.finish_var_result(cfg, runs, series))
    }

    /// 带参数误差的瞬态。
    ///
    /// **刻意只保留"末值统计"**：把每个样本的完整时间序列都留下会让内存随
    /// `样本数 × 步数` 线性增长（见 `docs/21` 的资源预算）。
    /// 需要看某一时刻的分布时，用 `--probes` 选探针 + 目前取的是 tstop 末值。
    pub fn solve_tran_varied(
        &self,
        dt: f64,
        tstop: f64,
        probes: &[String],
        cfg: &VarConfig,
    ) -> Result<VarResult, Box<Diagnostic>> {
        let variants = self.variants(cfg.mode, cfg.seed, cfg.samples)?;
        let mut runs = Vec::with_capacity(variants.len());
        let mut series: BTreeMap<String, Vec<f64>> = BTreeMap::new();
        for v in &variants {
            let tr = v.netlist.solve_tran(dt, tstop, probes)?;
            let mut probe_final = BTreeMap::new();
            for p in probes {
                let val = tr.probe_at(p, tstop).unwrap_or(f64::NAN);
                series.entry(p.clone()).or_default().push(val);
                probe_final.insert(p.clone(), val);
            }
            runs.push(VarRun {
                label: v.label.clone(),
                assigned: v.assigned.clone(),
                final_solution: tr.final_state.clone(),
                probe_final,
            });
        }
        Ok(self.finish_var_result(cfg, runs, series))
    }

    fn finish_var_result(
        &self,
        cfg: &VarConfig,
        runs: Vec<VarRun>,
        series: BTreeMap<String, Vec<f64>>,
    ) -> VarResult {
        let stats = series
            .iter()
            .filter_map(|(k, xs)| variation::Stats::of(xs).map(|s| (k.clone(), s)))
            .collect();
        let mut warnings = Vec::new();
        if self.has_tolerance() && cfg.mode == VarMode::Nominal {
            warnings.push(
                "网表声明了参数误差，但本次按**标称**运行；要评估误差影响请用 \
                 --mode worst（两角）或 --mode mc（蒙特卡洛）"
                    .to_string(),
            );
        }
        if (cfg.mode == VarMode::MonteCarlo || cfg.mode == VarMode::Worst) && !self.has_tolerance()
        {
            warnings.push("网表里没有任何参数声明误差，所有变体都等于标称运行".to_string());
        }
        VarResult {
            mode: cfg.mode.as_str().to_string(),
            seed: if cfg.mode == VarMode::MonteCarlo {
                Some(cfg.seed)
            } else {
                None
            },
            samples: runs.len(),
            declared_tolerance: self.has_tolerance(),
            runs,
            stats,
            warnings,
        }
    }

    /// 兼容旧名（切片 1 的 CLI/测试用的是 `solve_dc`）。
    pub fn solve_dc(&self) -> Result<Solution, Box<Diagnostic>> {
        self.solve_op()
    }
}

// ══════════════════════════ 稠密线性求解 ══════════════════════════
//
// 规模判断：一块真实开发板的电路是**几十到几百个节点**，稠密 LU 足够，
// 不必引线性代数库（`docs/02` 的依赖政策明确写了"自己实现 LU，规模上限 2000 未知量"）。
// 稀疏化留给真的需要它的时候，而不是提前付出复杂度。

/// 稠密矩阵（行主序）。
#[derive(Debug)]
struct Mat {
    n: usize,
    a: Vec<f64>,
}

impl Mat {
    fn new(n: usize) -> Self {
        Self {
            n,
            a: vec![0.0; n * n],
        }
    }
    fn add(&mut self, r: usize, c: usize, v: f64) {
        self.a[r * self.n + c] += v;
    }

    /// LU 分解（部分主元）。**瞬态只分解一次**，然后每步只回代。
    fn lu(&self) -> Result<Lu, String> {
        let n = self.n;
        let mut a = self.a.clone();
        let mut perm: Vec<usize> = (0..n).collect();
        for col in 0..n {
            let mut piv = col;
            for r in col + 1..n {
                if a[r * n + col].abs() > a[piv * n + col].abs() {
                    piv = r;
                }
            }
            let p = a[piv * n + col];
            if p.abs() < 1e-14 {
                return Err(format!("第 {col} 列主元为 {p:e}，矩阵在数值上退化"));
            }
            if piv != col {
                for c in 0..n {
                    a.swap(col * n + c, piv * n + c);
                }
                perm.swap(col, piv);
            }
            let p = a[col * n + col];
            for r in col + 1..n {
                let f = a[r * n + col] / p;
                a[r * n + col] = f; // L 的乘子就地存放
                if f == 0.0 {
                    continue;
                }
                for c in col + 1..n {
                    a[r * n + c] -= f * a[col * n + c];
                }
            }
        }
        Ok(Lu { n, a, perm })
    }
}

/// 一次 LU 分解的结果。
///
/// **为什么要单独做它**：瞬态的伴随电导由固定步长决定，矩阵在整个时间轴上恒定；
/// "因子一次、回代多次"把每步的 O(n³) 降到 O(n²)——这是"资源小"在求解器里的落点
/// （见 `docs/05 §8` 与 `docs/21` 的性能预算）。
#[derive(Debug)]
struct Lu {
    n: usize,
    a: Vec<f64>,
    /// 行交换记录：第 i 步与 `perm[i]` 行交换。
    perm: Vec<usize>,
}

impl Lu {
    fn solve(&self, b: &[f64]) -> Vec<f64> {
        let n = self.n;
        // 行置换：`perm[i]` 是"现在第 i 行来自原始第几行"，
        // 所以要 `y[i] = b[perm[i]]`。**不能**写成连续 swap(i, perm[i])——
        // 那只是把置换做了一遍"轮换"，与分解时记录的交换序列不是同一个操作
        // （这个错误让整张矩阵的右端项错位，表现是"所有手算锚点都偏"）。
        let mut x = vec![0.0f64; n];
        for i in 0..n {
            x[i] = b[self.perm[i]];
        }
        // 前代：Ly = Pb（L 单位对角，乘子存放在下三角）
        for i in 0..n {
            let mut s = x[i];
            for (j, xj) in x.iter().enumerate().take(i) {
                s -= self.a[i * n + j] * xj;
            }
            x[i] = s;
        }
        // 回代：Ux = y
        for i in (0..n).rev() {
            let mut s = x[i];
            for (j, xj) in x.iter().enumerate().skip(i + 1) {
                s -= self.a[i * n + j] * xj;
            }
            x[i] = s / self.a[i * n + i];
        }
        x
    }
}

/// 把 `-0.0` 与数值噪声归一，保证输出稳定可比。
fn clean(v: f64) -> f64 {
    if !v.is_finite() {
        return v;
    }
    if v == 0.0 {
        return 0.0;
    }
    // 数值上"就是 0"的量（例如 1e-20 的残差）统一成 0，避免 trace 里出现
    // `1.3877787807814457e-17` 这种既不可读、也不利于比对的噪声。
    if v.abs() < 1e-15 {
        return 0.0;
    }
    v
}

// ══════════════════════════ 结果 ══════════════════════════

/// 单个元件的解。
#[derive(Debug, Clone, PartialEq)]
pub struct SolvedElem {
    pub id: String,
    pub kind: ElemKind,
    pub a: String,
    pub b: String,
    /// `pins[0]` 相对 `pins[1]` 的电压差。
    pub voltage_v: f64,
    /// 元件**内部**从 `pins[0]` 流向 `pins[1]` 的电流（吸热为正、供电为负）。
    pub current_a: f64,
    /// 吸收功率 `v·i`。
    pub power_w: f64,
    /// LED 的归一化亮度（0..1）；非 LED 为 `None`。
    pub brightness: Option<f64>,
}

/// 一次求解的结果。
#[derive(Debug, Clone, PartialEq)]
pub struct Solution {
    /// 节点电压（含参考节点 0），键有序。
    pub nodes: BTreeMap<String, f64>,
    /// 元件解，顺序与网表一致（**保证可复现**）。
    pub elements: Vec<SolvedElem>,
    /// 引脚读回（电压 + 三态电平）。
    pub pins: Vec<PinReading>,
    /// 求值期的告警（如弱冲突），不影响结果但必须显示。
    pub warnings: Vec<String>,
}

impl Solution {
    pub fn node_voltage(&self, name: &str) -> Option<f64> {
        self.nodes.get(name).copied()
    }
    pub fn elem(&self, id: &str) -> Option<&SolvedElem> {
        self.elements.iter().find(|e| e.id == id)
    }

    fn nodes_json(&self) -> String {
        let mut o = String::from("{");
        let mut first = true;
        for (k, v) in &self.nodes {
            if !first {
                o.push(',');
            }
            first = false;
            let _ = write!(o, "{}:{}", json::str_to_json(k), json::num_to_json(*v));
        }
        o.push('}');
        o
    }

    fn elements_json(&self) -> String {
        let mut o = String::from("[");
        for (i, e) in self.elements.iter().enumerate() {
            if i > 0 {
                o.push(',');
            }
            let _ = write!(
                o,
                "{{\"id\":{},\"kind\":\"{}\",\"pins\":[{},{}],\"voltage_v\":{},\"current_a\":{},\"power_w\":{}",
                json::str_to_json(&e.id),
                e.kind.as_str(),
                json::str_to_json(&e.a),
                json::str_to_json(&e.b),
                json::num_to_json(e.voltage_v),
                json::num_to_json(e.current_a),
                json::num_to_json(e.power_w),
            );
            // LED 的亮度是"从电流算出来的观测量"，必须出现在结果里，
            // 否则上层断言只能看电流、没法直接断言"灯亮多少"。
            if let Some(b) = e.brightness {
                let _ = write!(o, ",\"brightness\":{}", json::num_to_json(b));
            }
            o.push('}');
        }
        o.push(']');
        o
    }

    /// 输出 `zres/1` JSON。**确定性**：节点按名排序、元件按网表顺序、浮点最短往返。
    fn pins_json(&self) -> String {
        let mut o = String::from("[");
        for (i, p) in self.pins.iter().enumerate() {
            if i > 0 {
                o.push(',');
            }
            let _ = write!(
                o,
                "{{\"id\":{},\"node\":{},\"drive\":\"{}\",\"voltage_v\":{},\"level\":\"{}\"}}",
                json::str_to_json(&p.id),
                json::str_to_json(&p.node),
                p.drive.as_str(),
                json::num_to_json(p.voltage_v),
                p.level.as_str()
            );
        }
        o.push(']');
        o
    }

    fn warnings_json(&self) -> String {
        let mut o = String::from("[");
        for (i, w) in self.warnings.iter().enumerate() {
            if i > 0 {
                o.push(',');
            }
            o.push_str(&json::str_to_json(w));
        }
        o.push(']');
        o
    }

    pub fn to_json(&self) -> String {
        format!(
            "{{\"format\":\"{FORMAT_RESULT}\",\"analysis\":\"op\",\"nodes\":{},\"elements\":{},\"pins\":{},\"warnings\":{}}}\n",
            self.nodes_json(),
            self.elements_json(),
            self.pins_json(),
            self.warnings_json()
        )
    }

    /// 人读渲染（`zs net` 的默认输出）。
    pub fn render_text(&self) -> String {
        let mut o = String::new();
        let _ = writeln!(o, "直流工作点（MNA）");
        let _ = writeln!(o, "  节点电压：");
        for (k, v) in &self.nodes {
            let _ = writeln!(o, "    {k:<10} {:>10.6} V", v);
        }
        let _ = writeln!(o, "  元件：");
        let _ = writeln!(
            o,
            "    {:<8} {:<9} {:>10} {:>12} {:>12}",
            "id", "kind", "电压/V", "电流/A", "功率/W"
        );
        for e in &self.elements {
            let _ = writeln!(
                o,
                "    {:<8} {:<9} {:>10.6} {:>12.9} {:>12.9}",
                e.id,
                e.kind.as_str(),
                e.voltage_v,
                e.current_a,
                e.power_w
            );
        }
        if !self.pins.is_empty() {
            let _ = writeln!(o, "  引脚读回（电平由解出的节点电压判定，不是固件意图）：");
            for p in &self.pins {
                let _ = writeln!(
                    o,
                    "    {:<6} {:<16} {:>10.6} V → {}",
                    p.id,
                    p.drive.as_str(),
                    p.voltage_v,
                    p.level.as_str()
                );
            }
        }
        for w in &self.warnings {
            let _ = writeln!(o, "  ⚠ {w}");
        }
        let _ = writeln!(
            o,
            "  符号约定：电流为元件内部 pins[0]→pins[1]；吸热为正、供电为负。"
        );
        o
    }
}

/// 求解器快照：**断点续跑 / 时间轴回拖**所需的全部动态状态。
///
/// 只存"跨步必须带走的东西"：电容电压、电感电流、步号。
/// 二极管的分段状态**不存**——它每步由牛顿迭代重新求得（从全截止起步），
/// 所以恢复后与"没中断地跑"得到的是**逐位相同**的结果（有测试证明）。
///
/// 另外存一份**元件 id 指纹**：把快照恢复到别的电路上必须报错，
/// 而不是算出一堆看起来合理、实际错位的结果。
#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    pub dt_s: f64,
    pub step: usize,
    pub cap_v: Vec<f64>,
    pub ind_i: Vec<f64>,
    /// 元件 id（顺序即网表顺序）。
    pub elements: Vec<String>,
}

impl Snapshot {
    pub fn to_json(&self) -> String {
        let mut o = String::new();
        let _ = write!(
            o,
            "{{\"format\":\"zsnap/1\",\"dt_s\":{},\"step\":{},\"cap_v\":[",
            json::num_to_json(self.dt_s),
            self.step
        );
        for (i, v) in self.cap_v.iter().enumerate() {
            if i > 0 {
                o.push(',');
            }
            o.push_str(&json::num_to_json(*v));
        }
        o.push_str("],\"ind_i\":[");
        for (i, v) in self.ind_i.iter().enumerate() {
            if i > 0 {
                o.push(',');
            }
            o.push_str(&json::num_to_json(*v));
        }
        o.push_str("],\"elements\":[");
        for (i, v) in self.elements.iter().enumerate() {
            if i > 0 {
                o.push(',');
            }
            o.push_str(&json::str_to_json(v));
        }
        o.push_str("]}\n");
        o
    }

    pub fn from_json(src: &str) -> Result<Self, Box<Diagnostic>> {
        let j = json::parse(src).map_err(|e| err("E-Y3405", format!("快照不是合法 JSON：{e}")))?;
        let fmt = j.get("format").and_then(|v| v.as_str()).unwrap_or("");
        if fmt != "zsnap/1" {
            return Err(err(
                "E-Y3405",
                format!("快照 format 应为 zsnap/1，实际 `{fmt}`"),
            ));
        }
        let dt = j
            .get("dt_s")
            .and_then(|v| v.as_finite())
            .ok_or_else(|| err("E-Y3405", "快照缺少 `dt_s`"))?;
        let num = |key: &str| -> Result<Vec<f64>, Box<Diagnostic>> {
            let a = j
                .get(key)
                .and_then(|v| v.as_arr())
                .ok_or_else(|| err("E-Y3405", format!("快照缺少 `{key}` 数组")))?;
            a.iter()
                .map(|v| {
                    v.as_finite()
                        .ok_or_else(|| err("E-Y3405", format!("`{key}` 里有非数值")))
                })
                .collect()
        };
        let elements = j
            .get("elements")
            .and_then(|v| v.as_arr())
            .ok_or_else(|| err("E-Y3405", "快照缺少 `elements` 数组"))?
            .iter()
            .map(|v| v.as_str().unwrap_or("").to_string())
            .collect();
        Ok(Self {
            dt_s: dt,
            step: j.get("step").and_then(|v| v.as_f64()).unwrap_or(0.0) as usize,
            cap_v: num("cap_v")?,
            ind_i: num("ind_i")?,
            elements,
        })
    }
}

/// 一次瞬态仿真的结果。
///
/// **刻意不返回"每步全节点快照"**：那只会在时间轴上线性膨胀
/// （见 `docs/21` 的资源预算）。这里只回**探针序列** + 末态。
#[derive(Debug, Clone, PartialEq)]
pub struct Transient {
    pub dt_s: f64,
    pub tstop_s: f64,
    pub steps: usize,
    /// 探针名 → `[(t, 值)]`。节点名给电压，元件 id 给电流。
    pub series: BTreeMap<String, Vec<(f64, f64)>>,
    /// 末态（可直接当 `op` 结果看）。
    pub final_state: Solution,
    /// 末态快照：直接落盘就能断点续跑。
    pub state: Snapshot,
}

impl Transient {
    /// 取某个探针在时刻 `t` 的值（取**不大于 t 的最后一个采样**；没有则 `None`）。
    pub fn probe_at(&self, name: &str, t: f64) -> Option<f64> {
        let s = self.series.get(name)?;
        let mut cur = None;
        for (ts, v) in s {
            if *ts <= t + 1e-18 {
                cur = Some(*v);
            } else {
                break;
            }
        }
        cur
    }

    pub fn to_json(&self) -> String {
        let mut o = String::new();
        let _ = write!(
            o,
            "{{\"format\":\"{FORMAT_RESULT}\",\"analysis\":\"tran\",\"dt_s\":{},\"tstop_s\":{},\"steps\":{},\"series\":{{",
            json::num_to_json(self.dt_s),
            json::num_to_json(self.tstop_s),
            self.steps
        );
        let mut first = true;
        for (k, pts) in &self.series {
            if !first {
                o.push(',');
            }
            first = false;
            let _ = write!(o, "{}:[", json::str_to_json(k));
            for (i, (t, v)) in pts.iter().enumerate() {
                if i > 0 {
                    o.push(',');
                }
                let _ = write!(o, "[{},{}]", json::num_to_json(*t), json::num_to_json(*v));
            }
            o.push(']');
        }
        let _ = writeln!(
            o,
            "}},\"final\":{{\"nodes\":{},\"elements\":{}}}}}",
            self.final_state.nodes_json(),
            self.final_state.elements_json()
        );
        o
    }

    pub fn render_text(&self) -> String {
        let mut o = String::new();
        let _ = writeln!(
            o,
            "瞬态（后向欧拉）dt = {:.3e} s，tstop = {:.3e} s，共 {} 步",
            self.dt_s, self.tstop_s, self.steps
        );
        for (k, pts) in &self.series {
            let _ = write!(o, "  {k}：");
            // 只打 6 个采样点，避免把终端刷爆
            let n = pts.len();
            for (i, (t, v)) in pts.iter().enumerate() {
                let show = i == 0 || i + 1 == n || (n > 5 && i == n / 2);
                if show {
                    let _ = write!(o, " t={t:.6e}→{v:.6e}");
                } else if i == 1 {
                    let _ = write!(o, " …");
                }
            }
            let _ = writeln!(o);
        }
        let _ = writeln!(o, "  末态：");
        o.push_str(&self.final_state.render_text());
        o
    }
}

impl VarResult {
    /// 输出 `zres/1` JSON。
    ///
    /// **样本多时只给统计、不逐条列运行**：100 个样本 × 每样本完整末态会让结果体积
    /// 随样本数线性膨胀，而统计量已经把分布说清了。
    /// 需要逐条看时把样本数降到 ≤ 8（或后续加 `--dump-runs`）。
    pub fn to_json(&self, analysis: &str) -> String {
        let mut o = String::new();
        let _ = write!(
            o,
            "{{\"format\":\"{FORMAT_RESULT}\",\"analysis\":\"{analysis}\",\"variation\":{{\"mode\":\"{}\",",
            self.mode
        );
        if let Some(s) = self.seed {
            let _ = write!(o, "\"seed\":{s},");
        }
        let _ = write!(
            o,
            "\"samples\":{},\"declared_tolerance\":{},\"warnings\":[",
            self.samples, self.declared_tolerance
        );
        for (i, w) in self.warnings.iter().enumerate() {
            if i > 0 {
                o.push(',');
            }
            o.push_str(&json::str_to_json(w));
        }
        o.push_str("]},");

        // 统计
        o.push_str("\"stats\":{");
        let mut first = true;
        for (k, s) in &self.stats {
            if !first {
                o.push(',');
            }
            first = false;
            let _ = write!(
                o,
                "{}:{{\"n\":{},\"mean\":{},\"std\":{},\"min\":{},\"max\":{},\"p05\":{},\"p50\":{},\"p95\":{}}}",
                json::str_to_json(k),
                s.n,
                json::num_to_json(s.mean),
                json::num_to_json(s.std),
                json::num_to_json(s.min),
                json::num_to_json(s.max),
                json::num_to_json(s.p05),
                json::num_to_json(s.p50),
                json::num_to_json(s.p95),
            );
        }
        o.push_str("},");

        // 运行明细（样本少时给出，便于审计）
        o.push_str("\"runs\":[");
        let dump = self.runs.len() <= 8;
        if dump {
            for (i, r) in self.runs.iter().enumerate() {
                if i > 0 {
                    o.push(',');
                }
                let _ = write!(
                    o,
                    "{{\"label\":{},\"assigned\":[",
                    json::str_to_json(&r.label)
                );
                for (j, a) in r.assigned.iter().enumerate() {
                    if j > 0 {
                        o.push(',');
                    }
                    let _ = write!(
                        o,
                        "{{\"elem\":{},\"param\":\"{}\",\"nominal\":{},\"value\":{}}}",
                        json::str_to_json(&a.elem),
                        a.param,
                        json::num_to_json(a.nominal),
                        json::num_to_json(a.value)
                    );
                }
                let _ = write!(o, "],\"final\":{}}}", r.final_solution.to_json().trim_end());
            }
        }
        o.push_str("]}\n");
        o
    }

    pub fn render_text(&self, analysis: &str) -> String {
        let mut o = String::new();
        let _ = writeln!(
            o,
            "变体运行（{analysis}）：模式 = {}，样本 = {}，声明了误差 = {}",
            self.mode, self.samples, self.declared_tolerance
        );
        if let Some(s) = self.seed {
            let _ = writeln!(o, "  种子 = {s}（同网表 + 同种子 → 逐字节相同）");
        }
        for w in &self.warnings {
            let _ = writeln!(o, "  ⚠ {w}");
        }
        let _ = writeln!(
            o,
            "  {:<10} {:>12} {:>12} {:>12} {:>12} {:>12}",
            "量", "均值", "标准差", "最小", "最大", "p95"
        );
        for (k, s) in &self.stats {
            let _ = writeln!(
                o,
                "  {:<10} {:>12.6} {:>12.6} {:>12.6} {:>12.6} {:>12.6}",
                k, s.mean, s.std, s.min, s.max, s.p95
            );
        }
        for r in self.runs.iter().take(8) {
            let assigns: Vec<String> = r
                .assigned
                .iter()
                .map(|a| format!("{}={:.6}", a.elem, a.value))
                .collect();
            let _ = writeln!(o, "  运行 {}：{}", r.label, assigns.join(" "));
        }
        o
    }
}

/// 供 CLI 复用的严重级判定（目前只有错误）。
pub fn is_fatal(d: &Diagnostic) -> bool {
    d.severity == Severity::Error
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIVIDER: &str = r#"{
      "format": "znet/1",
      "ground": "GND",
      "elements": [
        {"id": "V1", "kind": "vsource", "pins": ["VCC", "GND"], "voltage_v": 3.3},
        {"id": "R1", "kind": "resistor", "pins": ["VCC", "MID"], "resistance_ohm": 1000},
        {"id": "R2", "kind": "resistor", "pins": ["MID", "GND"], "resistance_ohm": 1000}
      ]
    }"#;

    fn close(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() <= tol
    }

    /// **锚点用例**：`components/resistor/tests/divider.yaml` 的手算基准。
    ///
    /// 等值分压 3.3V / 2 = **1.65V**，电流 1.65mA，串联等效 2kΩ。
    /// 这条过不了，求解器就还没到可用状态（`docs/05 §2.2`）。
    #[test]
    fn divider_matches_hand_calculation() {
        let nl = Netlist::parse(DIVIDER).expect("网表要能解析");
        let s = nl.solve_dc().expect("要能求解");
        assert!(
            close(s.node_voltage("MID").unwrap(), 1.65, 1e-12),
            "MID 应为 1.65V"
        );
        assert!(close(s.node_voltage("VCC").unwrap(), 3.3, 1e-12));
        assert_eq!(s.node_voltage("GND"), Some(0.0));
        // R1：VCC→MID，电流 1.65mA
        let r1 = s.elem("R1").unwrap();
        assert!(close(r1.current_a, 1.65e-3, 1e-15), "R1 电流应为 1.65mA");
        assert!(close(r1.voltage_v, 1.65, 1e-12));
        // 电压源在供电 → 电流为负
        let v1 = s.elem("V1").unwrap();
        assert!(v1.current_a < 0.0, "供电时源电流应为负（约定）");
        assert!(close(v1.current_a, -1.65e-3, 1e-15));
        // 功率守恒：源供出的功率 = 两个电阻吸收之和
        let absorbed: f64 = s
            .elements
            .iter()
            .filter(|e| e.kind == ElemKind::Resistor)
            .map(|e| e.power_w)
            .sum();
        assert!(
            close(absorbed, 1.65e-3 * 3.3, 1e-15),
            "电阻吸热应等于源供出"
        );
    }

    /// 非等值分压：3.3 × 700/1000 = **2.31 V**（手算）。
    #[test]
    fn unequal_divider_matches_hand_calculation() {
        let src = r#"{"format":"znet/1","ground":"GND","elements":[
            {"id":"V1","kind":"vsource","pins":["VCC","GND"],"voltage_v":3.3},
            {"id":"R1","kind":"resistor","pins":["VCC","MID"],"resistance_ohm":300},
            {"id":"R2","kind":"resistor","pins":["MID","GND"],"resistance_ohm":700}
        ]}"#;
        let s = Netlist::parse(src).unwrap().solve_dc().unwrap();
        assert!(close(s.node_voltage("MID").unwrap(), 2.31, 1e-12));
        assert!(close(s.elem("R1").unwrap().current_a, 3.3 / 1000.0, 1e-15));
    }

    /// 电流源注入电阻：1mA × 1kΩ = **1.0 V**（手算）。
    #[test]
    fn current_source_into_resistor() {
        let src = r#"{"format":"znet/1","ground":"GND","elements":[
            {"id":"I1","kind":"isource","pins":["GND","N"],"current_a":0.001},
            {"id":"R1","kind":"resistor","pins":["N","GND"],"resistance_ohm":1000}
        ]}"#;
        let s = Netlist::parse(src).unwrap().solve_dc().unwrap();
        assert!(close(s.node_voltage("N").unwrap(), 1.0, 1e-12));
        assert!(close(s.elem("R1").unwrap().current_a, 1e-3, 1e-15));
    }

    /// 三节点串并联：手算 V_MID = 3.3 × (1k ∥ 1k) / (1k + 0.5k) = 1.1 V
    #[test]
    fn series_parallel_matches_hand_calculation() {
        let src = r#"{"format":"znet/1","ground":"GND","elements":[
            {"id":"V1","kind":"vsource","pins":["VCC","GND"],"voltage_v":3.3},
            {"id":"R1","kind":"resistor","pins":["VCC","MID"],"resistance_ohm":1000},
            {"id":"R2","kind":"resistor","pins":["MID","GND"],"resistance_ohm":1000},
            {"id":"R3","kind":"resistor","pins":["MID","GND"],"resistance_ohm":1000}
        ]}"#;
        let s = Netlist::parse(src).unwrap().solve_dc().unwrap();
        // R2∥R3 = 500Ω；分压 = 3.3 × 500/1500 = 1.1V
        assert!(close(s.node_voltage("MID").unwrap(), 1.1, 1e-12));
    }

    #[test]
    fn missing_ground_is_e_y3404() {
        let src = r#"{"format":"znet/1","ground":"GND","elements":[
            {"id":"R1","kind":"resistor","pins":["A","B"],"resistance_ohm":1000}
        ]}"#;
        let e = Netlist::parse(src).unwrap().solve_dc().unwrap_err();
        assert_eq!(e.code, "E-Y3404", "无地必须是 E-Y3404：{e:?}");
    }

    #[test]
    fn floating_subnet_is_e_y3403() {
        // N 只经电流源连接 → 没有直流通路 → 悬浮
        let src = r#"{"format":"znet/1","ground":"GND","elements":[
            {"id":"V1","kind":"vsource","pins":["VCC","GND"],"voltage_v":3.3},
            {"id":"R1","kind":"resistor","pins":["VCC","GND"],"resistance_ohm":1000},
            {"id":"I1","kind":"isource","pins":["GND","N"],"current_a":0.001},
            {"id":"R2","kind":"resistor","pins":["N","M"],"resistance_ohm":1000}
        ]}"#;
        let e = Netlist::parse(src).unwrap().solve_dc().unwrap_err();
        assert_eq!(e.code, "E-Y3403", "悬浮子网必须是 E-Y3403：{e:?}");
        assert!(
            e.message.contains('N') && e.message.contains('M'),
            "要点名悬浮节点"
        );
    }

    #[test]
    fn zero_and_negative_resistance_are_rejected() {
        for r in ["0", "-100"] {
            let src = format!(
                r#"{{"format":"znet/1","ground":"GND","elements":[
                {{"id":"R1","kind":"resistor","pins":["A","GND"],"resistance_ohm":{r}}}
            ]}}"#
            );
            let e = Netlist::parse(&src).unwrap_err();
            assert_eq!(e.code, "E-Y3502", "电阻 {r} 必须是 E-Y3502");
        }
    }

    #[test]
    fn unknown_kind_and_bad_shape_are_e_y3405() {
        let cases = [
            r#"{"format":"znet/1","ground":"GND","elements":[{"id":"X","kind":"transformer","pins":["A","B"],"ratio":2}]}"#,
            r#"{"format":"znet/1","ground":"GND","elements":[{"id":"R","kind":"resistor","pins":["A"],"resistance_ohm":1}]}"#,
            r#"{"format":"znet/1","ground":"GND","elements":[{"id":"R","kind":"resistor","pins":["A","B"],"resistance_ohm":"1k"}]}"#,
            r#"{"format":"znet/2","ground":"GND","elements":[{"id":"R","kind":"resistor","pins":["A","B"],"resistance_ohm":1}]}"#,
            r#"{"format":"znet/1","elements":[{"id":"R","kind":"resistor","pins":["A","B"],"resistance_ohm":1}]}"#,
            r#"{"format":"znet/1","ground":"GND","elements":[]}"#,
        ];
        for src in cases {
            let e = Netlist::parse(src).unwrap_err();
            assert_eq!(e.code, "E-Y3405", "应报 E-Y3405：{src}\n得到 {e:?}");
        }
    }

    /// **确定性**：同网表两次求解 → JSON 逐字节相同。
    #[test]
    fn solve_and_json_are_deterministic() {
        let a = Netlist::parse(DIVIDER).unwrap().solve_dc().unwrap();
        let b = Netlist::parse(DIVIDER).unwrap().solve_dc().unwrap();
        assert_eq!(a, b);
        assert_eq!(a.to_json(), b.to_json());
        // 输出能被自己的 JSON 解析器读回来（格式自洽）
        let j = json::parse(&a.to_json()).unwrap();
        assert_eq!(
            j.get("format").and_then(|v| v.as_str()),
            Some(FORMAT_RESULT)
        );
    }

    // ────────────── 切片 2：电容/电感与后向欧拉瞬态 ──────────────

    /// RC 充电：3.3V — 1kΩ — 1µF → **τ = 1 ms**，在 t=τ 处应达到 63.2%。
    ///
    /// 这条是 `docs/05 §11` 切片 2 的验收锚点：
    /// 解析解 `v(τ) = V·(1−e⁻¹) = 2.08599 V`；
    /// 后向欧拉是一阶方法，1000 步下与解析解相差约 0.03%（2.08539 V），
    /// 所以容差取 1%——**用容差而不是死值，是因为离散化误差是方法本身的性质**。
    #[test]
    fn rc_charge_reaches_63_percent_at_tau() {
        let src = r#"{"format":"znet/1","ground":"GND","elements":[
            {"id":"V1","kind":"vsource","pins":["IN","GND"],"voltage_v":3.3},
            {"id":"R1","kind":"resistor","pins":["IN","OUT"],"resistance_ohm":1000},
            {"id":"C1","kind":"capacitor","pins":["OUT","GND"],"capacitance_f":1e-6,"ic_v":0.0}
        ]}"#;
        let nl = Netlist::parse(src).unwrap();
        let tau = 1e-3; // R·C
        let tr = nl
            .solve_tran(1e-6, tau, &["OUT".to_string()])
            .expect("瞬态要能求解");
        assert_eq!(tr.steps, 1000);
        let v = tr.probe_at("OUT", tau).expect("要有 t=τ 的采样");
        let analytic = 3.3 * (1.0 - (-1.0f64).exp()); // 2.08599
        let rel = (v - analytic).abs() / analytic;
        assert!(
            rel < 1e-2,
            "τ 处应为解析解的 63.2%（{analytic:.6} V），实际 {v:.6} V，相对误差 {rel:.4}"
        );
        // 反方向也要能被证伪：在 τ/4 处绝不能已经到 63.2%
        let v_quarter = tr.probe_at("OUT", tau / 4.0).unwrap();
        assert!(
            v_quarter < 0.4 * 3.3,
            "t=τ/4 时不该超过 40%（实际 {v_quarter:.4}）"
        );
    }

    /// RL 电流上升：3.3V — 10Ω — 10mH → **τ = L/R = 1 ms**，同样在 τ 处 63.2%。
    #[test]
    fn rl_current_rise_reaches_63_percent_at_tau() {
        let src = r#"{"format":"znet/1","ground":"GND","elements":[
            {"id":"V1","kind":"vsource","pins":["IN","GND"],"voltage_v":3.3},
            {"id":"R1","kind":"resistor","pins":["IN","OUT"],"resistance_ohm":10},
            {"id":"L1","kind":"inductor","pins":["OUT","GND"],"inductance_h":0.01,"ic_i":0.0}
        ]}"#;
        let nl = Netlist::parse(src).unwrap();
        let tau = 0.01 / 10.0;
        let tr = nl
            .solve_tran(1e-6, tau, &["L1".to_string()])
            .expect("瞬态要能求解");
        let i = tr.probe_at("L1", tau).expect("要有 t=τ 的采样");
        let analytic = (3.3 / 10.0) * (1.0 - (-1.0f64).exp()); // 0.20860 A
        let rel = (i - analytic).abs() / analytic;
        assert!(
            rel < 1e-2,
            "τ 处电流应为 63.2%（{analytic:.6} A），实际 {i:.6} A，相对误差 {rel:.4}"
        );
    }

    /// 直流工作点下：**电容开路、电感短路**。
    ///
    /// 这是 SPICE 的常规语义，也解释了"为什么不给 `ic_v` 的 RC 电路瞬态里什么都不变"：
    /// 它的工作点本来就是充满的状态。
    #[test]
    fn op_treats_capacitor_as_open_and_inductor_as_short() {
        // RC：稳态电流为 0，电容上电压 = 3.3V
        let rc = r#"{"format":"znet/1","ground":"GND","elements":[
            {"id":"V1","kind":"vsource","pins":["IN","GND"],"voltage_v":3.3},
            {"id":"R1","kind":"resistor","pins":["IN","OUT"],"resistance_ohm":1000},
            {"id":"C1","kind":"capacitor","pins":["OUT","GND"],"capacitance_f":1e-6}
        ]}"#;
        let s = Netlist::parse(rc).unwrap().solve_op().unwrap();
        assert!(
            close(s.node_voltage("OUT").unwrap(), 3.3, 1e-12),
            "电容应开路"
        );
        assert!(
            close(s.elem("R1").unwrap().current_a, 0.0, 1e-15),
            "稳态无电流"
        );

        // RL：电感短路 → 电流 = V/R = 0.33A，电感上电压 = 0
        let rl = r#"{"format":"znet/1","ground":"GND","elements":[
            {"id":"V1","kind":"vsource","pins":["IN","GND"],"voltage_v":3.3},
            {"id":"R1","kind":"resistor","pins":["IN","OUT"],"resistance_ohm":10},
            {"id":"L1","kind":"inductor","pins":["OUT","GND"],"inductance_h":0.01}
        ]}"#;
        let s = Netlist::parse(rl).unwrap().solve_op().unwrap();
        assert!(
            close(s.elem("L1").unwrap().voltage_v, 0.0, 1e-12),
            "电感应短路"
        );
        assert!(
            close(s.elem("L1").unwrap().current_a, 0.33, 1e-12),
            "短路电流 = V/R"
        );
    }

    /// 电容参数必须为正；步长/时长/probe 都有显式失败路径。
    #[test]
    fn transient_rejects_bad_parameters_loudly() {
        let bad_c = r#"{"format":"znet/1","ground":"GND","elements":[
            {"id":"C1","kind":"capacitor","pins":["A","GND"],"capacitance_f":0}]}"#;
        assert_eq!(Netlist::parse(bad_c).unwrap_err().code, "E-Y3502");

        let ok = r#"{"format":"znet/1","ground":"GND","elements":[
            {"id":"V1","kind":"vsource","pins":["A","GND"],"voltage_v":1},
            {"id":"R1","kind":"resistor","pins":["A","GND"],"resistance_ohm":100}]}"#;
        let nl = Netlist::parse(ok).unwrap();
        for (dt, tstop) in [(0.0, 1e-3), (-1e-6, 1e-3), (1e-6, 0.0), (1e-6, 1e-9)] {
            let e = nl.solve_tran(dt, tstop, &[]).unwrap_err();
            assert_eq!(e.code, "E-Y3405", "dt={dt} tstop={tstop} 应报 E-Y3405");
        }
        // probe 打错不许静默给空序列
        let e = nl
            .solve_tran(1e-6, 1e-3, &["NOPE".to_string()])
            .unwrap_err();
        assert_eq!(e.code, "E-Y3405");
        assert!(e.message.contains("NOPE"));
    }

    /// 瞬态结果必须**确定性**：同输入两次 → JSON 逐字节相同。
    #[test]
    fn transient_output_is_deterministic() {
        let src = r#"{"format":"znet/1","ground":"GND","elements":[
            {"id":"V1","kind":"vsource","pins":["IN","GND"],"voltage_v":3.3},
            {"id":"R1","kind":"resistor","pins":["IN","OUT"],"resistance_ohm":1000},
            {"id":"C1","kind":"capacitor","pins":["OUT","GND"],"capacitance_f":1e-7,"ic_v":0.0}
        ]}"#;
        let nl = Netlist::parse(src).unwrap();
        let a = nl.solve_tran(1e-5, 1e-4, &["OUT".to_string()]).unwrap();
        let b = nl.solve_tran(1e-5, 1e-4, &["OUT".to_string()]).unwrap();
        assert_eq!(a, b);
        assert_eq!(a.to_json(), b.to_json());
        let j = json::parse(&a.to_json()).unwrap();
        assert_eq!(j.get("analysis").and_then(|v| v.as_str()), Some("tran"));
        assert_eq!(j.get("steps").and_then(|v| v.as_f64()), Some(10.0));
    }

    // ────────────── 参数误差与变体运行 ──────────────

    const DIVIDER_TOL: &str = r#"{"format":"znet/1","ground":"GND","elements":[
        {"id":"V1","kind":"vsource","pins":["VCC","GND"],"voltage_v":3.3},
        {"id":"R1","kind":"resistor","pins":["VCC","MID"],
         "resistance_ohm":{"nominal":1000,"tolerance":0.01}},
        {"id":"R2","kind":"resistor","pins":["MID","GND"],"resistance_ohm":1000}
    ]}"#;

    /// 标称模式：带误差声明的网表**默认仍按标称跑**，并给出"误差未被评估"的告警。
    #[test]
    fn nominal_mode_ignores_tolerance_but_warns() {
        let nl = Netlist::parse(DIVIDER_TOL).unwrap();
        assert!(nl.has_tolerance());
        let r = nl.solve_op_varied(&VarConfig::default()).unwrap();
        assert_eq!(r.samples, 1);
        assert!(!r.warnings.is_empty(), "声明了误差却没评估，必须告警");
        let mid = r.runs[0].final_solution.node_voltage("MID").unwrap();
        assert!(close(mid, 1.65, 1e-12), "标称模式必须等于标称解");
    }

    /// 最坏情况角：R1 ±1% → MID 在 [1.6346, 1.6653] 之间（手算），且两端都覆盖到。
    #[test]
    fn worst_case_corners_bracket_the_nominal() {
        let nl = Netlist::parse(DIVIDER_TOL).unwrap();
        let r = nl
            .solve_op_varied(&VarConfig {
                mode: VarMode::Worst,
                ..Default::default()
            })
            .unwrap();
        assert_eq!(r.samples, 2, "最坏情况 = 两个角");
        let mut mids: Vec<f64> = r
            .runs
            .iter()
            .map(|x| x.final_solution.node_voltage("MID").unwrap())
            .collect();
        mids.sort_by(|a, b| a.partial_cmp(b).unwrap());
        // R1 取大 → MID 变大：3.3·1000/(1010+1000)=1.6418；R1 取小 → 3.3·1000/(990+1000)=1.6583
        assert!(
            close(mids[0], 3.3 * 1000.0 / 2010.0, 1e-12),
            "下界：{mids:?}"
        );
        assert!(
            close(mids[1], 3.3 * 1000.0 / 1990.0, 1e-12),
            "上界：{mids:?}"
        );
        assert!(mids[0] < 1.65 && mids[1] > 1.65, "标称值应被两个角夹住");
        // 统计量也要如实反映
        let s = r.stats.get("MID").unwrap();
        assert_eq!(s.n, 2);
        assert!(close(s.min, mids[0], 1e-12) && close(s.max, mids[1], 1e-12));
    }

    /// Monte Carlo：**同种子逐字节相同**、不同种子不同；统计落在误差带内。
    #[test]
    fn monte_carlo_is_reproducible_and_bounded() {
        let nl = Netlist::parse(DIVIDER_TOL).unwrap();
        let cfg = |seed: u64| VarConfig {
            mode: VarMode::MonteCarlo,
            seed,
            samples: 200,
        };
        let a = nl.solve_op_varied(&cfg(12345)).unwrap();
        let b = nl.solve_op_varied(&cfg(12345)).unwrap();
        assert_eq!(a.to_json("op"), b.to_json("op"), "同种子必须逐字节相同");
        let c = nl.solve_op_varied(&cfg(999)).unwrap();
        assert_ne!(
            a.to_json("op"),
            c.to_json("op"),
            "换种子必须得到不同结果（否则种子是假的）"
        );
        assert_eq!(a.samples, 200);
        let s = a.stats.get("MID").unwrap();
        assert_eq!(s.n, 200);
        // MID 的允许范围：R1∈[990,1010] → MID ∈ [1.6418, 1.6583]（R2 固定）
        assert!(s.min >= 1.6417 && s.max <= 1.6584, "统计越界：{s:?}");
        // 均匀分布：均值应贴近标称附近，且分布有宽度
        assert!(s.std > 1e-4, "误差没有真的传播到输出：{s:?}");
        // 每次运行都必须落在误差带内
        for run in &a.runs {
            let v = run.assigned[0].value;
            assert!((990.0..=1010.0).contains(&v), "抽样越界：{v}");
        }
    }

    /// 瞬态 + 误差：RC 电路给时间常数上误差，末值应当有分散，且可复现。
    #[test]
    fn transient_with_tolerance_works_and_is_reproducible() {
        let src = r#"{"format":"znet/1","ground":"GND","elements":[
            {"id":"V1","kind":"vsource","pins":["IN","GND"],"voltage_v":3.3},
            {"id":"R1","kind":"resistor","pins":["IN","OUT"],
             "resistance_ohm":{"nominal":1000,"tolerance":0.2}},
            {"id":"C1","kind":"capacitor","pins":["OUT","GND"],
             "capacitance_f":{"nominal":1e-6,"tolerance":0.2},"ic_v":0.0}
        ]}"#;
        let nl = Netlist::parse(src).unwrap();
        let cfg = VarConfig {
            mode: VarMode::MonteCarlo,
            seed: 7,
            samples: 20,
        };
        let a = nl
            .solve_tran_varied(1e-6, 1e-3, &["OUT".to_string()], &cfg)
            .unwrap();
        let b = nl
            .solve_tran_varied(1e-6, 1e-3, &["OUT".to_string()], &cfg)
            .unwrap();
        assert_eq!(a.to_json("tran"), b.to_json("tran"));
        let s = a.stats.get("OUT").unwrap();
        // τ 在 ±20% 内变化 → τ=1ms 时的充电比例显著不同
        assert!(s.min < 1.9 && s.max > 2.3, "误差没有传播到瞬态末值：{s:?}");
        assert_eq!(s.n, 20);
    }

    /// 误差声明非法必须显式报错（不许静默按标称跑）。
    #[test]
    fn bad_tolerance_declarations_are_rejected() {
        let cases = [
            // tolerance 是字符串
            r#"{"format":"znet/1","ground":"GND","elements":[
                {"id":"R1","kind":"resistor","pins":["A","GND"],
                 "resistance_ohm":{"nominal":100,"tolerance":"1%"}}]}"#,
            // 只给 tolerance 不给 nominal
            r#"{"format":"znet/1","ground":"GND","elements":[
                {"id":"R1","kind":"resistor","pins":["A","GND"],
                 "resistance_ohm":{"tolerance":0.01}}]}"#,
            // 相对误差 ≥ 1
            r#"{"format":"znet/1","ground":"GND","elements":[
                {"id":"R1","kind":"resistor","pins":["A","GND"],
                 "resistance_ohm":{"nominal":100,"tolerance":1.5}}]}"#,
            // 未知分布
            r#"{"format":"znet/1","ground":"GND","elements":[
                {"id":"R1","kind":"resistor","pins":["A","GND"],
                 "resistance_ohm":{"nominal":100,"tolerance":0.01,"dist":"triangular"}}]}"#,
        ];
        for src in cases {
            let e = Netlist::parse(src).unwrap_err();
            assert_eq!(e.code, "E-Y3405", "应报 E-Y3405：{src}\n得到 {e:?}");
        }
    }

    // ────────────── 切片 3：MCU 引脚电学等效与 Unknown 三态 ──────────────

    /// 推挽高驱动电阻负载：`v = io_v·R/(R+Rds_on)`。
    ///
    /// 3.3 × 1000/1025 = **3.21951 V**（不是 3.3V！）——引脚是受控阻抗，不是理想源。
    #[test]
    fn pushpull_high_is_a_controlled_impedance_not_an_ideal_source() {
        let src = r#"{"format":"znet/1","ground":"GND","io_v":3.3,
          "elements":[{"id":"R1","kind":"resistor","pins":["LOAD","GND"],"resistance_ohm":1000}],
          "pins":[{"id":"PA5","node":"LOAD","drive":"pushpull_high"}]}"#;
        let s = Netlist::parse(src).unwrap().solve_op().unwrap();
        let v = s.node_voltage("LOAD").unwrap();
        assert!(
            close(v, 3.3 * 1000.0 / 1025.0, 1e-12),
            "应为 {:.6}，实际 {v:.6}",
            3.3 * 1000.0 / 1025.0
        );
        assert!(v < 3.3, "受控阻抗下必然低于 io_v");
        let p = &s.pins[0];
        assert_eq!(p.level, Level::High);
        assert_eq!(p.id, "PA5");
    }

    /// 推挽低 → 节点接近 0，读 Low。
    #[test]
    fn pushpull_low_reads_low() {
        let src = r#"{"format":"znet/1","ground":"GND","io_v":3.3,
          "elements":[{"id":"R1","kind":"resistor","pins":["LOAD","V33"],"resistance_ohm":1000},
                      {"id":"V1","kind":"vsource","pins":["V33","GND"],"voltage_v":3.3}],
          "pins":[{"id":"PA5","node":"LOAD","drive":"pushpull_low"}]}"#;
        let s = Netlist::parse(src).unwrap().solve_op().unwrap();
        assert!(s.node_voltage("LOAD").unwrap() < 0.1, "应为接近 0");
        assert_eq!(s.pins[0].level, Level::Low);
    }

    /// 开漏低 + 上拉输入 → 读到 **Low**（上拉被开漏拉下去）：
    /// `v = io_v·25/(40000+25) ≈ 2.06 mV`。
    #[test]
    fn opendrain_low_wins_against_pullup() {
        let src = r#"{"format":"znet/1","ground":"GND","io_v":3.3,
          "elements":[],
          "pins":[{"id":"PA5","node":"SDA","drive":"opendrain_low"},
                  {"id":"PB7","node":"SDA","drive":"input_pullup"}]}"#;
        let s = Netlist::parse(src).unwrap().solve_op().unwrap();
        let v = s.node_voltage("SDA").unwrap();
        assert!(close(v, 3.3 * 25.0 / 40025.0, 1e-12), "实际 {v:.6}");
        // 两个引脚读同一个节点，都应读 Low
        assert!(s.pins.iter().all(|p| p.level == Level::Low));
    }

    /// **`Unknown` 三态**：上拉 + 下拉同时存在 → 节点停在 1.65 V → 40%~60% 区间 → `Unknown`，
    /// 并给出弱冲突告警（`W-Y3106` 语义）。**绝不允许静默当成 Low。**
    #[test]
    fn pullup_plus_pulldown_reads_unknown_and_warns() {
        let src = r#"{"format":"znet/1","ground":"GND","io_v":3.3,
          "elements":[],
          "pins":[{"id":"PA1","node":"MID","drive":"input_pullup"},
                  {"id":"PA2","node":"MID","drive":"input_pulldown"}]}"#;
        let s = Netlist::parse(src).unwrap().solve_op().unwrap();
        let v = s.node_voltage("MID").unwrap();
        assert!(close(v, 1.65, 1e-9), "上下拉对分应为 1.65V，实际 {v}");
        assert_eq!(s.pins[0].level, Level::Unknown, "阈值带内必须是 Unknown");
        assert!(
            s.warnings.iter().any(|w| w.contains("上拉与下拉")),
            "弱冲突必须告警：{:?}",
            s.warnings
        );
    }

    /// 分压落在阈值带里，高阻输入读回 `Unknown`——这正是"接线不确定"该有的表现。
    #[test]
    fn divider_within_threshold_band_reads_unknown() {
        let src = r#"{"format":"znet/1","ground":"GND","io_v":3.3,
          "elements":[{"id":"V1","kind":"vsource","pins":["V33","GND"],"voltage_v":3.3},
                      {"id":"R1","kind":"resistor","pins":["V33","MID"],"resistance_ohm":1000},
                      {"id":"R2","kind":"resistor","pins":["MID","GND"],"resistance_ohm":1000}],
          "pins":[{"id":"PA6","node":"MID","drive":"analog"}]}"#;
        let s = Netlist::parse(src).unwrap().solve_op().unwrap();
        // 高阻输入几乎不影响分压（1GΩ 与 500Ω 并联）
        assert!(close(s.node_voltage("MID").unwrap(), 1.65, 1e-6));
        assert_eq!(s.pins[0].level, Level::Unknown);
    }

    /// 两个推挽输出对拉 → **E-Y3104**（并点名是哪两个引脚、什么配置）。
    #[test]
    fn conflicting_pushpull_outputs_are_e_y3104() {
        let src = r#"{"format":"znet/1","ground":"GND","io_v":3.3,
          "elements":[],
          "pins":[{"id":"PA5","node":"NET","drive":"pushpull_high"},
                  {"id":"PB6","node":"NET","drive":"pushpull_low"}]}"#;
        let e = Netlist::parse(src).unwrap().solve_op().unwrap_err();
        assert_eq!(e.code, "E-Y3104", "对拉必须是 E-Y3104：{e:?}");
        assert!(
            e.message.contains("PA5") && e.message.contains("PB6"),
            "要点名引脚：{}",
            e.message
        );
    }

    /// 两个推挽输出**同电平**并联是合法的（不报错）。
    #[test]
    fn same_level_pushpull_parallel_is_allowed() {
        let src = r#"{"format":"znet/1","ground":"GND","io_v":3.3,
          "elements":[{"id":"R1","kind":"resistor","pins":["NET","GND"],"resistance_ohm":1000}],
          "pins":[{"id":"PA5","node":"NET","drive":"pushpull_high"},
                  {"id":"PB6","node":"NET","drive":"pushpull_high"}]}"#;
        let s = Netlist::parse(src).unwrap().solve_op().unwrap();
        // 两个 25Ω 并联 = 12.5Ω → v = 3.3·1000/1012.5
        assert!(close(
            s.node_voltage("NET").unwrap(),
            3.3 * 1000.0 / 1012.5,
            1e-12
        ));
        assert_eq!(s.pins[0].level, Level::High);
    }

    /// 节点上只有开漏高（高阻），没有任何上拉/驱动 → **E-Y3105**，不能靠 1GΩ 泄漏
    /// 悄悄读成 Low。
    #[test]
    fn floating_opendrain_node_is_e_y3105() {
        let src = r#"{"format":"znet/1","ground":"GND","io_v":3.3,
          "elements":[],
          "pins":[{"id":"PA5","node":"SDA","drive":"opendrain_high"}]}"#;
        let e = Netlist::parse(src).unwrap().solve_op().unwrap_err();
        assert_eq!(e.code, "E-Y3105", "开漏缺上拉必须是 E-Y3105：{e:?}");
        assert!(e.message.contains("PA5"));
    }

    /// 引脚读回必须进结果 JSON（可断言、可回归）。
    #[test]
    fn pin_readings_appear_in_json() {
        let src = r#"{"format":"znet/1","ground":"GND","io_v":3.3,
          "elements":[{"id":"R1","kind":"resistor","pins":["LOAD","GND"],"resistance_ohm":1000}],
          "pins":[{"id":"PA5","node":"LOAD","drive":"pushpull_high"}]}"#;
        let s = Netlist::parse(src).unwrap().solve_op().unwrap();
        let j = s.to_json();
        assert!(j.contains("\"pins\":["), "结果里必须有 pins：{j}");
        assert!(j.contains("\"level\":\"high\""), "必须有电平：{j}");
        assert!(j.contains("\"PA5\""), "必须点名引脚");
        // 且能被自己的解析器读回
        let parsed = json::parse(&j).unwrap();
        assert!(parsed.get("pins").and_then(|v| v.as_arr()).is_some());
    }

    /// 引脚参数越界要显式失败（`E-Y3502`），而不是当成 0 或负电导静默算。
    #[test]
    fn bad_pin_parameters_are_rejected() {
        let src = r#"{"format":"znet/1","ground":"GND","io_v":3.3,
          "elements":[],
          "pins":[{"id":"PA5","node":"N","drive":"pushpull_high","rds_on_ohm":0}]}"#;
        assert_eq!(Netlist::parse(src).unwrap_err().code, "E-Y3502");
        let bad_drive = r#"{"format":"znet/1","ground":"GND",
          "elements":[],"pins":[{"id":"PA5","node":"N","drive":"totem"}]}"#;
        assert_eq!(Netlist::parse(bad_drive).unwrap_err().code, "E-Y3405");
    }

    // ────────────── 切片 4：PWL 二极管 / LED ──────────────

    /// **`lit-with-resistor`**：3.3V — 330Ω — LED(Vf=2.0, Rf=10) — GND。
    ///
    /// 手算：`i = (3.3−2.0)/(330+10) = 3.8235 mA`，`v_LED = 2.0 + i·10 = 2.0382 V`。
    /// 亮度按 `(i/rated)^gamma = (0.19118)^0.7 ≈ 0.3141`。
    #[test]
    fn led_with_resistor_matches_hand_calculation() {
        let src = r#"{"format":"znet/1","ground":"GND","elements":[
            {"id":"V1","kind":"vsource","pins":["V33","GND"],"voltage_v":3.3},
            {"id":"R1","kind":"resistor","pins":["V33","A"],"resistance_ohm":330},
            {"id":"D1","kind":"led","pins":["A","GND"],"forward_voltage_v":2.0}
        ]}"#;
        let s = Netlist::parse(src).unwrap().solve_op().unwrap();
        let i = 1.3 / 340.0;
        let led = s.elem("D1").unwrap();
        assert!(
            close(led.current_a, i, 1e-12),
            "电流应为 {i:.6}，实际 {:.9}",
            led.current_a
        );
        assert!(
            close(led.voltage_v, 2.0 + i * 10.0, 1e-12),
            "v_LED 应为 {:.6}",
            2.0 + i * 10.0
        );
        let want_b = (i / 0.02).powf(0.7);
        let got_b = led.brightness.expect("LED 必须有亮度");
        assert!(
            close(got_b, want_b, 1e-9),
            "亮度应为 {want_b:.6}，实际 {got_b:.6}"
        );
        assert!(got_b > 0.3 && got_b < 0.33, "亮度应约 0.314：{got_b}");
        assert!(
            s.warnings.is_empty(),
            "有限流电阻时不该告警：{:?}",
            s.warnings
        );
    }

    /// **`no-resistor-overcurrent`**：LED 直接跨在 5V 上（没有限流电阻）——
    /// 电流 300 mA（额定 20 mA 的 15 倍），必须**告警**且亮度截断到 1.0。
    #[test]
    fn led_without_resistor_warns_overcurrent() {
        let src = r#"{"format":"znet/1","ground":"GND","elements":[
            {"id":"V1","kind":"vsource","pins":["V5","GND"],"voltage_v":5.0},
            {"id":"D1","kind":"led","pins":["V5","GND"],"forward_voltage_v":2.0}
        ]}"#;
        let s = Netlist::parse(src).unwrap().solve_op().unwrap();
        let led = s.elem("D1").unwrap();
        // 理想 5V 直接钳位 → (5−2)/10 = 300 mA
        assert!(
            close(led.current_a, 0.3, 1e-9),
            "应为 300 mA，实际 {:.6}",
            led.current_a
        );
        assert_eq!(led.brightness, Some(1.0), "亮度必须截断到 1.0");
        assert!(
            s.warnings.iter().any(|w| w.contains("超过额定")),
            "过流必须告警：{:?}",
            s.warnings
        );
    }

    /// 反向偏置：LED 不导亮，电流是 μA 级以下的漏电，亮度 0。
    #[test]
    fn reverse_biased_led_is_off() {
        let src = r#"{"format":"znet/1","ground":"GND","elements":[
            {"id":"V1","kind":"vsource","pins":["V33","GND"],"voltage_v":3.3},
            {"id":"R1","kind":"resistor","pins":["V33","K"],"resistance_ohm":330},
            {"id":"D1","kind":"led","pins":["A","K"],"forward_voltage_v":2.0},
            {"id":"R2","kind":"resistor","pins":["A","GND"],"resistance_ohm":330}
        ]}"#;
        let s = Netlist::parse(src).unwrap().solve_op().unwrap();
        let led = s.elem("D1").unwrap();
        assert!(
            led.current_a.abs() < 1e-6,
            "反向应几乎不导通：{:.3e}",
            led.current_a
        );
        assert_eq!(led.brightness, Some(0.0));
    }

    /// 普通二极管（Vf=0.7, Rf=1）与 100Ω 串联：i = (5−0.7)/101 = 42.574 mA。
    #[test]
    fn diode_forward_drop_matches_hand_calculation() {
        let src = r#"{"format":"znet/1","ground":"GND","elements":[
            {"id":"V1","kind":"vsource","pins":["V5","GND"],"voltage_v":5.0},
            {"id":"R1","kind":"resistor","pins":["V5","A"],"resistance_ohm":100},
            {"id":"D1","kind":"diode","pins":["A","GND"],"forward_voltage_v":0.7,
             "params":{"series_resistance_ohm":1.0,"reverse_leak_ohm":1e9}}
        ]}"#;
        let s = Netlist::parse(src).unwrap().solve_op().unwrap();
        let d = s.elem("D1").unwrap();
        let i = 4.3 / 101.0;
        assert!(
            close(d.current_a, i, 1e-12),
            "电流应为 {i:.6}，实际 {:.9}",
            d.current_a
        );
        assert!(close(d.voltage_v, 0.7 + i * 1.0, 1e-12), "压降应约 0.7426V");
        assert_eq!(d.brightness, None, "普通二极管没有亮度");
    }

    /// 不认识的参数名必须报错（拼错的参数被静默忽略会让"看起来对、物理不对"）。
    #[test]
    fn unknown_led_param_is_rejected() {
        let src = r#"{"format":"znet/1","ground":"GND","elements":[
            {"id":"D1","kind":"led","pins":["A","GND"],"forward_voltage_v":2.0,
             "params":{"r_f_ohm":10}}]}"#;
        let e = Netlist::parse(src).unwrap_err();
        assert_eq!(e.code, "E-Y3405");
        assert!(
            e.message.contains("r_f_ohm"),
            "要点名拼错的参数：{}",
            e.message
        );
    }

    // ────────────── 切片 7：快照 / 恢复 ──────────────

    const RC_SNAP: &str = r#"{"format":"znet/1","ground":"GND","elements":[
        {"id":"V1","kind":"vsource","pins":["IN","GND"],"voltage_v":3.3},
        {"id":"R1","kind":"resistor","pins":["IN","OUT"],"resistance_ohm":1000},
        {"id":"C1","kind":"capacitor","pins":["OUT","GND"],"capacitance_f":1e-6,"ic_v":0.0}
    ]}"#;

    /// **断点续跑必须与"一口气跑完"逐位相同**。
    ///
    /// 这是快照功能的唯一硬指标：分段跑与连续跑若有任何差异，
    /// 时间轴回拖与断点续跑就都不可信了。
    #[test]
    fn snapshot_resume_is_bit_identical_to_uninterrupted_run() {
        let nl = Netlist::parse(RC_SNAP).unwrap();
        let probes = ["OUT".to_string()];
        // 一口气跑 1000 步
        let full = nl.solve_tran(1e-6, 1e-3, &probes).unwrap();
        // 分段：先 300 步，快照，再从快照跑 700 步
        let a = nl.solve_tran(1e-6, 300e-6, &probes).unwrap();
        assert_eq!(a.state.step, 300);
        let b = nl
            .solve_tran_continue(1e-6, 700e-6, &probes, &a.state)
            .unwrap();
        assert_eq!(b.state.step, 1000);
        // 末值必须与连续跑一致（逐位）
        let vfull = full.series["OUT"].last().unwrap().1;
        let vparts = b.series["OUT"].last().unwrap().1;
        assert_eq!(
            vfull.to_bits(),
            vparts.to_bits(),
            "分段续跑末值 {vparts} 与连续跑 {vfull} 不一致"
        );
        // 快照本身也要一致
        assert_eq!(full.state.cap_v[2].to_bits(), b.state.cap_v[2].to_bits());
    }

    /// 快照要能落盘再读回：JSON 往返后继续跑，结果仍然逐位相同。
    #[test]
    fn snapshot_json_round_trip_preserves_continuation() {
        let nl = Netlist::parse(RC_SNAP).unwrap();
        let probes = ["OUT".to_string()];
        let a = nl.solve_tran(1e-6, 500e-6, &probes).unwrap();
        let text = a.state.to_json();
        let back = Snapshot::from_json(&text).expect("快照 JSON 要能读回");
        assert_eq!(back, a.state, "JSON 往返必须无损");
        let cont = nl
            .solve_tran_continue(1e-6, 500e-6, &probes, &back)
            .unwrap();
        let full = nl.solve_tran(1e-6, 1e-3, &probes).unwrap();
        assert_eq!(
            full.series["OUT"].last().unwrap().1.to_bits(),
            cont.series["OUT"].last().unwrap().1.to_bits(),
            "JSON 往返后续跑必须与连续跑一致"
        );
    }

    /// 恢复后的时间戳必须接着快照的时刻走（不能从 0 重新开始）。
    #[test]
    fn continuation_timestamps_continue_from_snapshot() {
        let nl = Netlist::parse(RC_SNAP).unwrap();
        let probes = ["OUT".to_string()];
        let a = nl.solve_tran(1e-6, 300e-6, &probes).unwrap();
        let b = nl
            .solve_tran_continue(1e-6, 200e-6, &probes, &a.state)
            .unwrap();
        assert_eq!(b.steps, 200);
        let (t0, _) = b.series["OUT"][0];
        assert!(
            (t0 - 301e-6).abs() < 1e-15,
            "第一个采样应接在 301µs，实际 {t0}"
        );
        let (tn, _) = *b.series["OUT"].last().unwrap();
        assert!((tn - 500e-6).abs() < 1e-15, "末采样应在 500µs，实际 {tn}");
        assert!((b.tstop_s - 500e-6).abs() < 1e-15);
    }

    /// **把快照恢复到别的电路上必须报错**，而不是算出一堆错位的结果。
    #[test]
    fn snapshot_from_another_circuit_is_rejected() {
        let nl = Netlist::parse(RC_SNAP).unwrap();
        let probes = ["OUT".to_string()];
        let a = nl.solve_tran(1e-6, 100e-6, &probes).unwrap();

        // 另一张网表（元件表不同）
        let other = r#"{"format":"znet/1","ground":"GND","elements":[
            {"id":"V1","kind":"vsource","pins":["IN","GND"],"voltage_v":3.3},
            {"id":"R9","kind":"resistor","pins":["IN","OUT"],"resistance_ohm":2000},
            {"id":"C1","kind":"capacitor","pins":["OUT","GND"],"capacitance_f":1e-6}
        ]}"#;
        let e = Netlist::parse(other)
            .unwrap()
            .solve_tran_continue(1e-6, 100e-6, &probes, &a.state)
            .unwrap_err();
        assert_eq!(e.code, "E-Y3405");
        assert!(
            e.message.contains("另一个电路"),
            "要点明是电路不匹配：{}",
            e.message
        );

        // 步长不一致也要拒绝
        let e = nl
            .solve_tran_continue(2e-6, 100e-6, &probes, &a.state)
            .unwrap_err();
        assert_eq!(e.code, "E-Y3405");
        assert!(e.message.contains("步长"));
    }

    /// 含非线性元件的电路：续跑同样必须逐位一致
    /// （二极管分段状态是每步重算的，所以它不需要进快照——这条测试证明这个判断成立）。
    #[test]
    fn snapshot_resume_works_with_nonlinear_elements() {
        let src = r#"{"format":"znet/1","ground":"GND","elements":[
            {"id":"V1","kind":"vsource","pins":["V33","GND"],"voltage_v":3.3},
            {"id":"R1","kind":"resistor","pins":["V33","A"],"resistance_ohm":330},
            {"id":"D1","kind":"led","pins":["A","GND"],"forward_voltage_v":2.0},
            {"id":"C1","kind":"capacitor","pins":["A","GND"],"capacitance_f":1e-7,"ic_v":0.0}
        ]}"#;
        let nl = Netlist::parse(src).unwrap();
        let probes = ["A".to_string()];
        let full = nl.solve_tran(1e-6, 200e-6, &probes).unwrap();
        let a = nl.solve_tran(1e-6, 80e-6, &probes).unwrap();
        let b = nl
            .solve_tran_continue(1e-6, 120e-6, &probes, &a.state)
            .unwrap();
        assert_eq!(
            full.series["A"].last().unwrap().1.to_bits(),
            b.series["A"].last().unwrap().1.to_bits(),
            "含二极管时续跑也要逐位一致"
        );
    }

    // ────────────── 外部模型包（zmodel/1）──────────────

    /// 测试用的指数律二极管（与参考包同一公式），用于在**不启进程**的前提下验证求解器集成。
    struct MockDiode {
        is_a: f64,
        nvt: f64,
        calls: u64,
        items: u64,
    }

    impl ExternalModels for MockDiode {
        fn companions(
            &mut self,
            _t_us: u64,
            items: &[(String, f64)],
        ) -> Result<Vec<model::Companion>, String> {
            self.calls += 1;
            self.items += items.len() as u64;
            Ok(items
                .iter()
                .map(|(id, v)| {
                    let ex = (v / self.nvt).clamp(-40.0, 40.0).exp();
                    let i = self.is_a * (ex - 1.0);
                    let gd = self.is_a / self.nvt * ex;
                    model::Companion {
                        id: id.clone(),
                        gd,
                        ieq: i - gd * v,
                        i,
                        brightness: None,
                    }
                })
                .collect())
        }
        fn calls(&self) -> u64 {
            self.calls
        }
    }

    const EXT_DIODE: &str = r#"{"format":"znet/1","ground":"GND","elements":[
        {"id":"V1","kind":"vsource","pins":["V33","GND"],"voltage_v":3.3},
        {"id":"R1","kind":"resistor","pins":["V33","A"],"resistance_ohm":330},
        {"id":"D1","kind":"external","pins":["A","GND"],"model":"behavioral_diode",
         "params":{"is_a":1e-12,"emission_n":1.8,"thermal_v":0.025852}}
    ]}"#;

    /// 外部模型被当作非线性元件参与牛顿迭代，解必须**满足电路方程**（残差检查），
    /// 而不是"看起来在 0.7V 附近"。
    #[test]
    fn external_model_solves_the_circuit_equation() {
        let nl = Netlist::parse(EXT_DIODE).unwrap();
        assert_eq!(nl.external_instances().len(), 1);
        let mut m = MockDiode {
            is_a: 1e-12,
            nvt: 1.8 * 0.025852,
            calls: 0,
            items: 0,
        };
        let s = nl.solve_op_with(Some(&mut m)).expect("外部模型求解要成功");
        let d = s.elem("D1").unwrap();
        let v = d.voltage_v;
        // 电路方程残差：流过电阻的电流应等于二极管的电流
        let i_r = (3.3 - v) / 330.0;
        let i_d = 1e-12 * ((v / (1.8 * 0.025852)).exp() - 1.0);
        assert!(
            (i_r - i_d).abs() < 1e-9,
            "残差过大：i_R={i_r:.3e} i_D={i_d:.3e} v={v:.6}"
        );
        // 这组参数（`Is=1e-12`、`n=1.8`）在 6.8mA 下的导通压降约 **1.05V**，
        // 不是教科书里的 0.7V —— 0.7V 对应的是 Is≈1e-14、n≈1.0 的量级。
        // 断言用区间而不是死值，是因为它由参数决定；真正的正确性由上面的**残差**保证。
        assert!(
            (0.9..=1.2).contains(&v),
            "导通压降应在 0.9~1.2V（该参数组），实际 {v}"
        );
        // 包的调用次数应当是"迭代轮数"，而不是"每元件每次"
        assert!(
            m.calls >= 2 && m.calls <= 100,
            "调用次数 {calls}",
            calls = m.calls
        );
        assert_eq!(m.items, m.calls, "只有一个实例时，条数应等于调用次数");
    }

    /// 网表里有外部元件却没提供包 → **显式报错**，不能静默当开路。
    #[test]
    fn external_element_without_host_is_an_error() {
        let nl = Netlist::parse(EXT_DIODE).unwrap();
        let e = nl.solve_op_with(None).unwrap_err();
        assert_eq!(e.code, "E-Y3405");
        assert!(e.message.contains("external"), "要点明原因：{}", e.message);
    }

    /// 外部元件的 `model` 必填。
    #[test]
    fn external_element_requires_model_name() {
        let src = r#"{"format":"znet/1","ground":"GND","elements":[
            {"id":"D1","kind":"external","pins":["A","GND"],"params":{"is_a":1e-12}}]}"#;
        let e = Netlist::parse(src).unwrap_err();
        assert_eq!(e.code, "E-Y3405");
        assert!(e.message.contains("model"));
    }

    /// 元件顺序必须与网表一致（可复现、可 diff）。
    #[test]
    fn element_order_follows_netlist() {
        let s = Netlist::parse(DIVIDER).unwrap().solve_dc().unwrap();
        let ids: Vec<&str> = s.elements.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids, vec!["V1", "R1", "R2"]);
    }
}
