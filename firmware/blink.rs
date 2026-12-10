//! Minimal real firmware (ARMv7-M / Thumb-2), built by rustc + rust-lld.
//!
//! Purpose: prove that Youzhu can load and execute an artifact produced by a
//! toolchain unrelated to Zhulong, and that it understands the 32-bit Thumb-2
//! forms that any real compiler emits:
//!
//!   * `BL`        - a real function call (`bl set_led`)
//!   * `MOVW/MOVT` - 32-bit constant materialisation (the `ldr =0x...` pseudo-op)
//!
//! Behaviour: enable the GPIOA clock, then call a function that sets PA5 high.
//! The first peripheral write is expected to stop Youzhu at `peripheral_access`
//! with the exact address and value.

#![no_std]
#![no_main]

use core::arch::global_asm;

global_asm!(
    r#"
    .syntax unified
    .thumb

    .section .isr_vector, "a", %progbits
    .word 0x20005000
    .word Reset_Handler

    .section .text.Reset_Handler, "ax", %progbits
    .global Reset_Handler
    .type Reset_Handler, %function
Reset_Handler:
    @ Enable the GPIOA clock: RCC_APB2ENR = 0x40021018, write IOPAEN (bit 2).
    ldr r0, =0x40021018
    movs r1, #4
    str r1, [r0]
    @ A real call. The assembler emits BL here (32-bit Thumb-2).
    bl set_led
1:  b 1b
    .size Reset_Handler, . - Reset_Handler

    .type set_led, %function
set_led:
    @ GPIOA_BSRR = 0x40010810, set PA5.
    ldr r0, =0x40010810
    movs r1, #32
    str r1, [r0]
    bx lr
    .size set_led, . - set_led
"#
);

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    loop {
        core::hint::spin_loop();
    }
}
