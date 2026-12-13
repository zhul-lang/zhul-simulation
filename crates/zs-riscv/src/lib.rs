//! **RISC-V（RV32IMC：ESP32-C3 / CH32V307）执行核**：零第三方依赖（仅 `std` + `zs-core`），
//! 支持 RV32I + RV32M + RV32C 16 位压缩指令 + 基础机器态 CSR，以及 ESP32-C3 与 CH32V307 的
//! 内存映射、GPIO、UART、RCC/IO_MUX 外设与统一 trace 事件。

pub mod bus;
pub mod cpu;
pub mod run;

pub use bus::{Bus, ChipProfile, PinChange};
pub use cpu::{Cpu, CpuState, Step};
pub use run::{
    run_hex, run_image, run_image_with_env, run_image_with_env_and_rx, Config, Event, PinEnv,
    Report, StopReason,
};
