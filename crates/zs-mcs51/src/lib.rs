//! zs-mcs51 —— MCS-51（8051）指令核 + STC8H8K64U 最小外设模型。
//!
//! 目的：让 **zhul 自研 8051 后端（`zl-cgen-8051`）生成的产物**能在仿真里受测，
//! 从而把「真板验证」推迟到后续（见 zhul 仓库 `docs/28-8051上板验证待办.md`）。
//!
//! 设计边界（刻意）：
//! - **只做产物真正用到的指令子集**；遇到没实现的编码一律显式报 `E-Y1021`，不静默当 NOP。
//! - 外设只建模到「能解释固件写进去的寄存器 + 能产出可断言事件」：SFR 直接寻址空间、
//!   GPIO 输出锁存/引脚事件、STC8H 的 XFR 块（`PWMA` 寄存器 + `EAXFR` 门控）。
//! - **不做电气求解**（那是 `zs-net` 的活）；引脚电平 = 输出锁存值，Mode 位只记录不解释。
//! - 不复用 `zs-core::exec`（那是 ARMv7-M）；复用它的**镜像装载**（`zs-core::image`）
//!   与**故障/诊断码**（`zs-core::error`）。
//!
//! 证据等级：指令语义按 MCS-51 手册（Intel 8051 用户手册 §3 指令集；STC8H 手册 §11
//! 指令集 印刷 p.364-367）逐条实现；**未上真板**，所以本 crate 的测试只声称"仿真级"。
//!
//! 相关文档：zhul-simulation `docs/02-总体架构与子系统.md`（子系统布局）、
//! `docs/23-zhul产物受测矩阵与可做内容.md`（受测矩阵）、`docs/25-里程碑与完成度.md`（M11）。

pub mod bus;
pub mod cpu;
pub mod run;
pub mod stc8h;

pub use bus::Bus;
pub use cpu::{Cpu, CpuState, Step};
pub use run::{
    run_hex, run_image, run_image_with_env, Config, Event, PinEnv, Report, Snapshot, StopReason,
};
pub use stc8h::Stc8h;
