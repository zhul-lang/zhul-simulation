//! **Xtensa（ESP8266 / LX106）最小执行核**：吃 zhul 自研 Xtensa 后端（`zl-cgen-xtensa`）的
//! 产物，产出与其它核一致的 trace 事件（`uart_line` / `run_stop` / `summary`）。
//!
//! ## 为什么先做 ESP8266
//!
//! zhul 有一条**手写、不经 MIR** 的自证程序 [`zl-cgen-xtensa::alive`]：往 UART0 反复打印
//! `ZL8266-ALIVE`（真板实测 2 s 收到 145 行）。它恰好只用很小的一套指令与两个外设，
//! 是"第三块 ISA 从 0 到 1"的最小可验证切片——比一上来追 MIR 下译的完整产物风险低。
//!
//! ## 指令子集（只做 alive 程序用到的）
//!
//! | 类别 | 指令 |
//! | --- | --- |
//! | 立即数 | `MOVI`（imm12 有符号）、`ADDI`（imm8 有符号） |
//! | 访存 | `L32I`/`S32I`（`imm8 << 2` 字节偏移）、`L32R`（常量池在低地址） |
//! | 控制 | `CALL0`（字偏移，`a0 ← PC+3`）、`RET`（`PC ← a0 & ~3`）、`J`（**字节**偏移）、`BNEZ`/`BEQZ`（字节偏移） |
//! | 其它 | `NOP`；未知编码报 `E-Y1021`（点名 PC 与机器字），**绝不静默当 NOP** |
//!
//! **编码事实**：Espressif《Overview of Xtensa ISA》v0021604 与 Tensilica ISA Reference
//! Manual 2010（zhul 仓库已 vendor，`packages/chip/espressif/esp8266/vendor/`）。
//! 两处最容易抄错的单位在 `zl-cgen-xtensa/src/isa.rs` 里有原文摘录：`L32I/S32I` 的
//! `imm8` 零扩展后左移 2 位、`J` 是字节偏移而 `CALL0` 是字偏移。
//!
//! ## 外设（第一批）
//!
//! * **UART0 FIFO**（`0x6000_0000`）：一次 32 位写 = **一个字节**（真板实测见 zhul
//!   `alive.rs` 的证据说明）；
//! * **WDT**（`0x6000_0900`）：写 0 = 关看门狗（本模型只"吸收"写，不建模计时）；
//! * **GPIO**（`0x6000_0300` 段）：`GPIO_OUT_W1TS/W1TC/ENABLE_W1TS` 记引脚事件（留给后续
//!   的读回自证程序）。
//!
//! ## 不声称的东西
//!
//! 不建模流水线/窗口 ABI/中断/时钟树；周期数是近似表；没有真板对照 ⇒ 结论只能是**仿真级**。

pub mod bus;
pub mod cpu;
pub mod run;

pub use bus::Bus;
pub use cpu::{Cpu, CpuState, Step};
pub use run::{
    run_hex, run_image, run_image_with_env, Config, Event, PinEnv, Report, StopReason,
};
