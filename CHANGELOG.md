# Changelog

All notable changes to **zhul-simulation** will be documented in this file.

## [0.1.0] - 2026-12-14

### Highlights
- **Dual Workspace Modes (`Cmd+1` / `Cmd+2`)**: Dedicated **Schematic View** (clean drafting canvas, engineering Title Block, Annotate Schematic, No-Connect `×`, Net Highlight Focus `` ` ``, multi-select Align & Distribute) and **Simulation View** (oscilloscope/logic-analyzer waveform panel, timeline, interactive hardware controls, and scenario playback).
- **108 Built-in Components & MCUs (100% Behavioral Coverage)**:
  - 12 collapsible categories with search, hot-reload, and package import.
  - All 93 non-MCU components ship with L1 `behavior.yaml` models.
  - Built-in official L2 pure-Rust WASM sandbox component (`components/wasm-comparator`) plus reusable `examples/wasm-plugin-template`.
  - 7 protocol simulators & instruments (`uart-sim`, `rs485-sim`, `rs232-sim`, `can-sim`, `i2c-analyzer`, `spi-analyzer`, `oscilloscope`).
- **Multi-Architecture Instruction-Level MCU Simulation (Zero-Dependency `crates/*`)**:
  - **ARM Cortex-M (`zs-core`)**: STM32F1/GD32F1, STM32F4, STM32H7, STM32G0, RP2040 (SIO GPIO), nRF52840 (P0 GPIO).
  - **RISC-V RV32IMC (`zs-riscv`)**: ESP32-C3, CH32V307.
  - **Xtensa (`zs-xtensa`)**: ESP32-S3, ESP8266.
  - **AVR (`zs-avr`)**: ATmega328P, ATtiny85.
  - **MCS-51 (`zs-mcs51`)**: STC8H8K64U.
  - Decoupled 1.5s external firmware watcher (`.hex` / `.bin` / `.elf`).
- **ERC, Smart Circuit Lint & Hierarchical Sheets**:
  - One-click `标 ×` (No-Connect) quick-fix in the ERC panel, plus filter/expand/ignore/restore.
  - Smart Circuit Lint for I²C missing pull-ups, inductive flyback diodes, 3.3V overvoltage, and power rail shorts.
  - Recursive hierarchical subsheet flattening (`flatten_hierarchy`) for simulation, SPICE, and BOM export, plus `D[7:0]` / `D[0..7]` bus expansion & port ERC checks.
- **EDA Interoperability & Exports**:
  - Bidirectional KiCad (`.kicad_sch`) and EasyEDA (`.json`) import/export.
  - SVG / PDF (with Title Block metadata), SPICE (`.cir`), BOM CSV (with editable `Footprint` & `LCSC` fields), and Waveform HTML (ECharts) & CSV export.
- **Interactive Simulation Scenarios**:
  - Record, save, load, auto-discover, and replay hardware interaction sequences (`.scenario.json`), with a prebuilt demo scenario for `examples/wifi-video-doorbell/door.zsch.json`.
- **8-Language Internationalization & Accessibility**:
  - Full UI, component catalog, and ERC translations in `Zh`, `ZhTw`, `En`, `Ja`, `Ko`, `De`, `Fr`, `Es`, with 180ms smooth camera animations, Toast notifications, reduced-motion mode, and ARIA semantics.
