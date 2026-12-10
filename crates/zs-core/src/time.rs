//! 虚拟时间：整数 µs + 周期换算的**分数累加**。
//!
//! 设计依据：[`docs/06-虚拟时间与事件总线.md`](../../../docs/06-虚拟时间与事件总线.md)§2 与
//! [`docs/03-执行内核与镜像加载.md`](../../../docs/03-执行内核与镜像加载.md)§4。
//!
//! 三个决定与理由：
//! 1. **单位是整数 µs**：时间轴要当排序键用，浮点舍入路径不像整数那样可复现。
//! 2. **不用纳秒**：72 MHz 的一个周期是 13.888… ns，不是整数纳秒——用纳秒只是把不精确藏起来。
//! 3. **不用毫秒**：I²C 位时间 10 µs、115200 波特率下一位 8.68 µs，毫秒精度会塌成 0。
//!
//! 周期换算必须**余数累加**，否则「每次进位都截断」会让时间轴系统性偏慢：
//! 7200 万个周期在 72 MHz 上应当正好是 1 000 000 µs，逐周期截断会得到 0。

use crate::error::{Fault, FaultKind, Result};

/// 虚拟时间的可保存状态（`zmach/1` 的一部分）。
///
/// 时钟频率**不在这里**：它由 MCU 型号决定，恢复时另行校验（快照里的时钟
/// 与本次不同 ⇒ 显式报错，而不是拿旧频率继续换算）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimeSnapshot {
    pub now_us: u64,
    pub total_cycles: u64,
    pub cycle_remainder: u64,
}

/// 虚拟时间轴：µs 整数 + 未消化的周期余数。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VirtualTime {
    /// 自仿真开始经过的虚拟微秒数。
    now_us: u64,
    /// 时钟频率（Hz）。
    clock_hz: u32,
    /// 已执行但还没凑满 1 µs 的周期数（分数部分的分子）。
    cycle_remainder: u64,
    /// 累计执行的周期数（不因换算而丢失）。
    total_cycles: u64,
}

impl VirtualTime {
    /// 新建。`clock_hz` 为 0 时用 1 Hz 兜底——型号必须给时钟，但兜底不能让换算除零。
    pub fn new(clock_hz: u32) -> Self {
        Self {
            now_us: 0,
            clock_hz: clock_hz.max(1),
            cycle_remainder: 0,
            total_cycles: 0,
        }
    }

    pub fn now_us(&self) -> u64 {
        self.now_us
    }

    pub fn clock_hz(&self) -> u32 {
        self.clock_hz
    }

    /// 取出可保存状态。
    pub fn snapshot(&self) -> TimeSnapshot {
        TimeSnapshot {
            now_us: self.now_us,
            total_cycles: self.total_cycles,
            cycle_remainder: self.cycle_remainder,
        }
    }

    /// 从状态恢复。时钟频率不在快照里（它由 MCU 型号决定，恢复时另行校验）。
    pub fn restore(&mut self, s: &TimeSnapshot) {
        self.now_us = s.now_us;
        self.total_cycles = s.total_cycles;
        self.cycle_remainder = s.cycle_remainder;
    }

    pub fn total_cycles(&self) -> u64 {
        self.total_cycles
    }

    /// 尚未凑满 1 µs 的周期数（诊断与测试用）。
    pub fn cycle_remainder(&self) -> u64 {
        self.cycle_remainder
    }

    pub fn set_clock_hz(&mut self, hz: u32) {
        self.clock_hz = hz.max(1);
    }

    /// 推进若干 CPU 周期。
    ///
    /// 用 `cycles * 1_000_000 + remainder` 一次除，而不是「每次都除再累加」：
    /// 后者会逐次截断，长跑必然偏慢。
    pub fn advance_cycles(&mut self, cycles: u64) -> u64 {
        self.total_cycles += cycles;
        let total = self
            .cycle_remainder
            .saturating_add(cycles.saturating_mul(1_000_000));
        let us = total / self.clock_hz as u64;
        self.cycle_remainder = total % self.clock_hz as u64;
        self.now_us += us;
        us
    }

    /// 直接推进虚拟时间（用于「推进到下一个事件」而不消耗 CPU 周期的场景，例如 WFI）。
    pub fn advance_us(&mut self, us: u64) {
        self.now_us += us;
    }

    /// 把虚拟时间设回某个值。**只允许回退到 0**（装载/复位）；其它回退是错误。
    ///
    /// 为什么允许 0：快照恢复与重复运行需要一个干净的起点，而那是"重新开始"不是"时间倒流"。
    /// 为什么其它回退是错误：一旦允许，[`docs/06`](../../../docs/06-虚拟时间与事件总线.md)§6
    /// 说的历史项与 trace 排序全部失效。
    pub fn reset_to_zero(&mut self) {
        self.now_us = 0;
        self.cycle_remainder = 0;
        self.total_cycles = 0;
    }

    /// 显式设置时间（快照恢复用）。目标必须 ≥ 当前值。
    pub fn restore_to(&mut self, now_us: u64) -> Result<()> {
        if now_us < self.now_us {
            return Err(Fault::new(
                FaultKind::TimeWentBackwards,
                format!(
                    "虚拟时间不允许倒退：当前 {}us，试图恢复到 {}us",
                    self.now_us, now_us
                ),
            ));
        }
        self.now_us = now_us;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// docs/06§2 给的手算验收之一：72 个周期 @72 MHz = 1 µs。
    #[test]
    fn seventy_two_cycles_is_one_microsecond() {
        let mut t = VirtualTime::new(72_000_000);
        t.advance_cycles(72);
        assert_eq!(t.now_us(), 1);
    }

    /// docs/06§2 的手算验收之二：10⁶ 个周期 = 13888 µs（向下取整的余数留在账上）。
    #[test]
    fn million_cycles_keeps_the_remainder() {
        let mut t = VirtualTime::new(72_000_000);
        t.advance_cycles(1_000_000);
        assert_eq!(t.now_us(), 13_888);
        // 余数 = 1e6*1e6 mod 72e6 = 64e6；它必须始终小于时钟频率，否则说明换算写错了
        assert_eq!(t.cycle_remainder(), 64_000_000);
        assert!(t.cycle_remainder() < t.clock_hz() as u64);
    }

    /// docs/06§2 的手算验收之三：7200 万个周期 = 正好 1 000 000 µs，**不允许漂移**。
    /// 这条就是"逐周期截断会得到 0"的反例。
    #[test]
    fn seventy_two_million_cycles_is_exactly_one_second() {
        let mut t = VirtualTime::new(72_000_000);
        t.advance_cycles(72_000_000);
        assert_eq!(t.now_us(), 1_000_000);
        assert_eq!(t.cycle_remainder(), 0);
    }

    /// 分多次推进与一次推进必须等价（这是"余数累加"的核心承诺）。
    #[test]
    fn piecewise_advance_equals_single_advance() {
        let mut a = VirtualTime::new(72_000_000);
        let mut b = VirtualTime::new(72_000_000);
        b.advance_cycles(72_000_000);
        for _ in 0..1_000_000 {
            a.advance_cycles(72);
        }
        assert_eq!(a.now_us(), b.now_us());
        assert_eq!(a.cycle_remainder(), b.cycle_remainder());
        assert_eq!(a.total_cycles(), b.total_cycles());
    }

    /// 非整除频率也不能丢时间：1 MHz 下 3 个周期 = 3 µs。
    #[test]
    fn works_at_other_clocks() {
        let mut t = VirtualTime::new(1_000_000);
        t.advance_cycles(3);
        assert_eq!(t.now_us(), 3);

        let mut t = VirtualTime::new(8_000_000);
        t.advance_cycles(8);
        assert_eq!(t.now_us(), 1);
    }

    #[test]
    fn clock_zero_does_not_divide_by_zero() {
        let mut t = VirtualTime::new(0);
        assert_eq!(t.clock_hz(), 1);
        t.advance_cycles(1);
        assert_eq!(t.now_us(), 1_000_000);
    }

    #[test]
    fn backward_restore_is_rejected() {
        let mut t = VirtualTime::new(72_000_000);
        t.advance_cycles(72_000_000);
        let e = t.restore_to(10).unwrap_err();
        assert_eq!(e.kind, FaultKind::TimeWentBackwards);
        assert_eq!(e.kind.code(), "E-Y6304");
        t.restore_to(1_000_000).unwrap();
        assert_eq!(t.now_us(), 1_000_000);
    }

    #[test]
    fn reset_to_zero_is_allowed_and_clears_remainder() {
        let mut t = VirtualTime::new(72_000_000);
        t.advance_cycles(1_000_000);
        t.reset_to_zero();
        assert_eq!(t.now_us(), 0);
        assert_eq!(t.cycle_remainder(), 0);
        assert_eq!(t.total_cycles(), 0);
    }
}
