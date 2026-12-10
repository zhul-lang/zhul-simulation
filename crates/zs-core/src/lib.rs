//! zs-core —— 执行内核：镜像装载、存储器模型、ARMv7-M 执行、虚拟时间。
//!
//! 设计依据：[`docs/03-执行内核与镜像加载.md`](../../../docs/03-执行内核与镜像加载.md)。
//!
//! 边界（刻意如此）：
//! - 内核知道**地址**，不知道**语义**：外设寄存器只是「落在外设区间的访问」，由上层模型解释。
//! - 内核不做电气求解，也不认识任何元器件（[`docs/02`](../../../docs/02-总体架构与子系统.md)§1）。
//!
//! 与zhul `zl-arm::sim` 的关系：**不复用代码，复用经验**。
//! 那个解释器只覆盖自研后端会发出的约 15 组编码；zhul-simulation要跑任意工具链的产物。
//! 可以复用的是它踩过的坑（PC 语义、条件标志、非叶函数保存 LR 等），见 docs/03§3.1。

pub mod error;
pub mod exec;
pub mod image;
pub mod memory;
pub mod peripherals;
pub mod run;
pub mod snapshot;
pub mod time;

pub use error::{Fault, FaultKind, Result};
pub use exec::{Cpu, RunSummary, Stop};
pub use image::{
    load_bytes, load_into_memory, Image, ImageFormat, LoadOptions, LoadedImage, Segment,
};
pub use memory::{Access, Memory, Region, PAGE_SIZE};
pub use peripherals::{GpioTransition, PeripheralSet, PwmDuty};
pub use run::{regions_for, run_image, RunConfig, RunOutcome, RunReport, TraceEvent};
pub use time::VirtualTime;
