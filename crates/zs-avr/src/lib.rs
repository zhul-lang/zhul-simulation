//! **ATmega328P（AVR）最小执行核**：吃 zhul 自研 AVR 后端（`zl-cgen-avr`）的产物，
//! 产出与其它核一致的 trace 事件（`gpio` / `uart_line` / `run_stop` / `summary`）。
//!
//! ## 为什么要有这份实现
//!
//! zhul 仓库里已经有一份 [`zl-avr-sim`](https://github.com)（后端自己的语义对照实现）。
//! 本 crate 是**独立实现**：解码/执行/存储器模型都另写一份，才能与后端互为对照——
//! 同一份 HEX 在两边跑出同一结论，才是"产物可验证"，而不是"实现自证"。
//!
//! ## 覆盖范围（只做 zhul AVR 后端实际发射的指令）
//!
//! | 类别 | 指令 |
//! | --- | --- |
//! | 传送 | `LDI` `MOV` `MOVW` `IN` `OUT` `LDS` `STS` `LD Z` `LD Z+` `ST Z` `ST Z+` `PUSH` `POP` |
//! | 算术 | `ADD` `ADC` `SUB` `SBC` `SUBI` `SBCI` `MUL` `INC` `SBIW` |
//! | 逻辑 | `AND` `OR` `EOR` `COM` `LSR` `ROR` |
//! | 比较 | `CP` `CPC` `CPI` |
//! | 位操作 | `SBI` `CBI` `SBIC` `SBIS` `SBRC` `SBRS` |
//! | 分支/调用 | `RJMP` `RCALL` `JMP` `CALL` `RET` `RETI` `BRBS` `BRBC` |
//! | 控制 | `SEI` `CLI` `NOP` |
//!
//! 未实现编码一律返回 `E-Y1021`（点名 PC 与机器字），**绝不静默当 NOP**。
//!
//! ## 外设（第一批）
//!
//! * **GPIO**：`PINB/C/D`、`DDRB/C/D`、`PORTB/C/D`（数据地址 0x23..0x2B）——
//!   `PORTx` 位变化且 `DDRx` 对应位是输出 ⇒ 一条 `gpio` 事件（端口字母 B/C/D）；
//! * **USART0**：`UCSR0A/B/C`、`UBRR0L/H`、`UDR0`（0xC0..0xC6）——写 `UDR0` = 发出一字节，
//!   立刻置 `UDRE0`/`TXC0`；读 `UDR0` 取注入的接收字节（`Config.uart_rx`）；
//! * **SREG**（0x5F）、**SP**（0x5D/0x5E）。**Timer0/中断派发**在下一片（见 `docs/25` M12）。
//!
//! ## 不声称的东西
//!
//! 不建模逐周期时序（用近似周期表）、不建模中断（本片）、不做电气求解；结论只能是**仿真级**。

pub mod bus;
pub mod cpu;
pub mod run;

pub use bus::Bus;
pub use cpu::{Cpu, CpuState, Step};
pub use run::{
    run_hex, run_image, run_image_with_env, Config, Event, PinEnv, Report, StopReason,
};
