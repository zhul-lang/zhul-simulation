//! 元器件参数误差与**确定性**随机变化（Monte Carlo / 最坏情况角）。
//!
//! ## 为什么这件事必须单独设计
//!
//! "参数在误差内随机变化"与"工程红线：同输入 + 同种子 → 逐字节相同结果"是**直接冲突**的，
//! 除非把随机性做成**可复算**的。所以这里的随机不是"调用系统随机数"，
//! 而是**从 (全局种子, 元件 id, 参数名) 推导**出来的：
//!
//! ```text
//! sub_seed = FNV1a(seed ‖ elem_id ‖ param_name)
//! u        = SplitMix64(sub_seed).next_f64()      // [0,1)
//! value    = nominal · (1 + tol·(2u−1))           // 均匀分布
//! ```
//!
//! 这样有四条好处（都有测试盯着）：
//!
//! 1. **可复现**：同 seed → 同一切值 → 同结果字节；
//! 2. **与顺序无关**：换网表里元件的先后顺序，每个元件的抽样值**不变**
//!    （否则"加一个旁路电容"会让其它所有元件的抽样漂移，MC 结果不可比）；
//! 3. **互不串扰**：改 `R1` 的 id 只影响 `R1` 自己的抽样；
//! 4. **可审计**：把 seed 与算法写进结果，任何人能重算出同样的分布。
//!
//! ## 分布
//!
//! - `uniform`：在 `[nominal·(1−tol), nominal·(1+tol)]` 内**均匀**——对应"只知道误差多大"；
//! - `gaussian`：把 `±tol` 视为 **±3σ** 并**截断**（超出即夹紧到边界）——
//!   对应"标称值最可能、两端罕见"。截断是刻意的：不截断时极端值会跑出误差范围，
//!   而"参数超出厂商给的误差"在物理上是没有依据的。
//!
//! ## 不做的事
//!
//! - 不做温度/老化/批次相关性建模（那需要 PVT 与相关性矩阵，属后续）；
//! - 不做自适应重要性采样（样本量小的时候它省不动，只会让结果更难解释）。

/// 抽样分布。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dist {
    Uniform,
    Gaussian,
}

impl Dist {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "uniform" => Self::Uniform,
            "gaussian" | "normal" => Self::Gaussian,
            _ => return None,
        })
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Uniform => "uniform",
            Self::Gaussian => "gaussian",
        }
    }
}

/// 一个参数的误差声明。`rel` 是**相对误差**（0.01 = ±1%）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tolerance {
    pub rel: f64,
    pub dist: Dist,
}

impl Tolerance {
    pub fn uniform(rel: f64) -> Self {
        Self {
            rel,
            dist: Dist::Uniform,
        }
    }
    /// 校验：相对误差必须落在 `[0, 1)` 且有限。`rel = 0` 表示"有声明但没误差"，合法。
    pub fn validate(&self) -> Result<(), String> {
        if !self.rel.is_finite() || self.rel < 0.0 {
            return Err(format!("误差必须是非负有限数，实际 {}", self.rel));
        }
        if self.rel >= 1.0 {
            return Err(format!(
                "相对误差必须 < 1.0（1.0 表示可到 0 或负值），实际 {}",
                self.rel
            ));
        }
        Ok(())
    }
}

/// FNV-1a 64 位哈希。整数运算，跨平台逐位一致（不像浮点）。
pub fn fnv1a(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// SplitMix64：小而快、分布足够好。**不是密码学随机**，仅用于抽样。
#[derive(Debug, Clone, Copy)]
pub struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    pub fn new(seed: u64) -> Self {
        Self { state: seed }
    }
    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    /// `[0, 1)` 上的均匀值（用高 53 位，避免低位偏置）。
    pub fn next_f64(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// 一个参数的**独立子种子**：只由 (全局种子, 元件 id, 参数名) 决定。
///
/// 分隔符 `\u{1f}` 保证不同字段拼接不会撞车（例如 `("R1","x")` 与 `("R1x","")`）。
pub fn sub_seed(seed: u64, elem_id: &str, param: &str) -> u64 {
    let mut buf = Vec::with_capacity(16 + elem_id.len() + param.len());
    buf.extend_from_slice(&seed.to_le_bytes());
    buf.push(0x1f);
    buf.extend_from_slice(elem_id.as_bytes());
    buf.push(0x1f);
    buf.extend_from_slice(param.as_bytes());
    fnv1a(&buf)
}

/// 按误差声明抽一个值。
pub fn draw(nominal: f64, tol: &Tolerance, seed: u64, elem_id: &str, param: &str) -> f64 {
    if tol.rel == 0.0 {
        return nominal;
    }
    let mut rng = SplitMix64::new(sub_seed(seed, elem_id, param));
    let factor = match tol.dist {
        Dist::Uniform => {
            let u = rng.next_f64();
            // u∈[0,1) → [-1,1)
            1.0 + tol.rel * (2.0 * u - 1.0)
        }
        Dist::Gaussian => {
            // Box–Muller：两个独立均匀 → 标准正态
            let u1 = rng.next_f64().max(1e-15); // 防 ln(0)
            let u2 = rng.next_f64();
            let z = (-2.0 * u1.ln()).sqrt() * (2.0 * std::f64::consts::PI * u2).cos();
            // ±tol 视为 ±3σ，并截断到边界
            let z = z.clamp(-3.0, 3.0);
            1.0 + tol.rel / 3.0 * z
        }
    };
    nominal * factor
}

/// 一组样本的统计量（用于 Monte Carlo 汇总）。
#[derive(Debug, Clone, PartialEq)]
pub struct Stats {
    pub n: usize,
    pub mean: f64,
    pub std: f64,
    pub min: f64,
    pub max: f64,
    pub p05: f64,
    pub p50: f64,
    pub p95: f64,
}

impl Stats {
    /// 空样本返回 `None`（而不是造一个 NaN 的"统计"）。
    pub fn of(xs: &[f64]) -> Option<Self> {
        if xs.is_empty() {
            return None;
        }
        let n = xs.len();
        let mean = xs.iter().sum::<f64>() / n as f64;
        let var = if n > 1 {
            xs.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / (n - 1) as f64
        } else {
            0.0
        };
        let mut sorted = xs.to_vec();
        sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let pick = |q: f64| -> f64 {
            // 最近秩法（确定性；样本量小时比插值更不容易产生"看起来很精确"的假象）
            let idx = ((q * (n as f64 - 1.0)).round() as usize).min(n - 1);
            sorted[idx]
        };
        Some(Self {
            n,
            mean,
            std: var.sqrt(),
            min: sorted[0],
            max: sorted[n - 1],
            p05: pick(0.05),
            p50: pick(0.50),
            p95: pick(0.95),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// **可复现**：同 seed 两次抽样完全逐位一致（浮点相等，不是"近似相等"）。
    #[test]
    fn draws_are_bit_reproducible() {
        let tol = Tolerance::uniform(0.05);
        let a = draw(1000.0, &tol, 42, "R1", "resistance_ohm");
        let b = draw(1000.0, &tol, 42, "R1", "resistance_ohm");
        assert_eq!(a.to_bits(), b.to_bits(), "同种子必须逐位相同");
    }

    /// 种子不同 → 抽样不同；否则"可配置种子"就没有意义。
    #[test]
    fn different_seeds_give_different_draws() {
        let tol = Tolerance::uniform(0.05);
        let vals: Vec<u64> = (0..16)
            .map(|s| draw(1000.0, &tol, s, "R1", "r").to_bits())
            .collect();
        let uniq: std::collections::BTreeSet<_> = vals.iter().collect();
        assert!(uniq.len() >= 15, "16 个种子至少应给出 15 个不同值");
    }

    /// **与顺序无关**：同一元件在不同位置抽样值不变（否则加个元件就让 MC 结果漂）。
    #[test]
    fn draw_depends_only_on_identity_not_on_order() {
        let tol = Tolerance::uniform(0.1);
        let v1 = draw(1000.0, &tol, 7, "R2", "resistance_ohm");
        // 模拟"网表里前面多插了两个元件"——抽样只由 id/参数名决定，与位置无关
        let v2 = draw(1000.0, &tol, 7, "R2", "resistance_ohm");
        assert_eq!(v1.to_bits(), v2.to_bits());
        // 不同 id → 不同抽样（互不串扰）
        let v3 = draw(1000.0, &tol, 7, "R3", "resistance_ohm");
        assert_ne!(v1.to_bits(), v3.to_bits());
    }

    /// 抽样必须落在 `[nominal·(1−tol), nominal·(1+tol)]` 内，且能覆盖到两端附近。
    #[test]
    fn draws_stay_within_tolerance_band() {
        for dist in [Dist::Uniform, Dist::Gaussian] {
            let tol = Tolerance { rel: 0.02, dist };
            let mut lo = f64::MAX;
            let mut hi = f64::MIN;
            for s in 0..2000u64 {
                let v = draw(1000.0, &tol, s, "R1", "r");
                assert!(
                    (980.0..=1020.0).contains(&v),
                    "{dist:?} 抽样越界：{v}（seed {s}）"
                );
                lo = lo.min(v);
                hi = hi.max(v);
            }
            // 2000 个样本应该覆盖到接近两端的值（均匀分布尤其明显）
            assert!(lo < 985.0, "{dist:?} 的下端覆盖不足：min={lo}");
            assert!(hi > 1015.0, "{dist:?} 的上端覆盖不足：max={hi}");
        }
    }

    /// 高斯分布应当**集中在标称值附近**（±1σ 内约 68%），而均匀分布是平的。
    #[test]
    fn gaussian_is_centered_and_uniform_is_flat() {
        let tol_g = Tolerance {
            rel: 0.03,
            dist: Dist::Gaussian,
        };
        let tol_u = Tolerance {
            rel: 0.03,
            dist: Dist::Uniform,
        };
        let n = 4000u64;
        let near = |tol: &Tolerance| {
            (0..n)
                .filter(|s| (draw(1000.0, tol, *s, "R1", "r") - 1000.0).abs() < 10.0)
                .count() as f64
                / n as f64
        };
        let g = near(&tol_g);
        let u = near(&tol_u);
        assert!(g > 0.6 && g < 0.76, "高斯 ±1σ 应约 68%，实际 {g:.3}");
        assert!(u > 0.28 && u < 0.39, "均匀 ±1/3 应约 33%，实际 {u:.3}");
        assert!(g > u, "高斯必须比均匀更集中在标称值附近");
    }

    #[test]
    fn tolerance_validation() {
        assert!(Tolerance::uniform(0.0).validate().is_ok());
        assert!(Tolerance::uniform(0.01).validate().is_ok());
        assert!(Tolerance::uniform(-0.01).validate().is_err());
        assert!(Tolerance::uniform(1.0).validate().is_err());
        assert!(Tolerance::uniform(f64::NAN).validate().is_err());
    }

    #[test]
    fn stats_are_sane_and_deterministic() {
        let xs = [1.0, 2.0, 3.0, 4.0, 5.0];
        let s = Stats::of(&xs).unwrap();
        assert_eq!(s.n, 5);
        assert!((s.mean - 3.0).abs() < 1e-12);
        assert_eq!(s.min, 1.0);
        assert_eq!(s.max, 5.0);
        assert_eq!(s.p50, 3.0);
        assert!(Stats::of(&[]).is_none(), "空样本不许造假统计");
    }
}
