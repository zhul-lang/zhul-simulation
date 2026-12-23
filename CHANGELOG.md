# Changelog

All notable changes to **zhul-simulation** will be documented in this file.

## [0.2.0] - 2026-12-23

### Highlights
- **Full-Flow Multi-Layer PCB Layout & High-Speed Routing (`crates/zs-pcb`, zero external dependencies)**:
  - **2 / 4 / 6-Layer Stackup & Manufacturing Materials**: `F.Cu` / `In1.Cu` / `In2.Cu` / `B.Cu`, per-layer Solo Mode (`Shift+S`), 2D Flipped Back View (`Shift+F`), FR-4 / Aluminum / Rogers / Flex substrates, and ENIG / HASL / OSP finishes.
  - **Interactive Board Shape & Cutouts**: 6 parametric outlines (`Rectangle`, `RoundedRect`, `Circle`, `Stadium`, `Octagon`, `LShape`), interactive `Edge.Cuts` vertex drag / midpoint `+` insert / right-click delete, 2mm chamfer, hand-drawn & draggable board cutouts (`K`), and M2/M2.5/M3 corner mounting holes.
  - **EasyEDA-Style Modular Auto-Placement & 2L/4L Autorouter**: Net-affinity clustering with RF antenna keepout and corner mounting-hole keepout, dual-sided LED matrix auto-placement, multi-layer A* autorouter with `5V`/`V5` & `3V3`/`V33` inner-plane net normalization, Rip-up & Reroute, and DRC clearance guards.
  - **High-Speed & Interactive Routing**: 45° miter routing (`Shift+W`) with live DRC warning ring, track vertex drag with **Push & Shove** clearance enforcement, **Differential Pair detection & 45° serpentine length tuning**, **Teardrops**, **real clipped copper pour with dead-copper island removal**, **GND via stitching**, draggable silkscreen text (`T`), measure ruler (`M`), and 40-step PCB undo/redo.
  - **`.zpcb.json` Project Persistence & Bidirectional Cross-Probing**: Save/load full PCB state alongside schematics, and sync selection between Schematic and PCB views.
- **High-Fidelity Pre-Baked 3D Viewer & 5-Format 3D Export**:
  - Single-mesh pre-baked 3D board renderer with per-part depth sorting, large-triangle subdivision, micro-SMD LOD, Blinn-Phong metallic shading, contact shadows, flat board-aligned mounting holes, **3D X-Ray substrate transparency (`X`)**, and **3D Cross-Section Cutaway Slider (`15%–100%`)**.
  - Built-in **Footprint Quick-Editor** (`Body W/H`, `+ Add Pad`) and **Custom `.obj` 3D Model Importer**.
  - Native Save-As dialog for **glTF 2.0 (`.gltf`)**, binary **STL (`.stl`)**, **Wavefront OBJ + MTL**, **B-Rep Faceted STEP AP214 (`.step`)**, **colored PLY (`.ply`)**, plus JLCPCB-ready **`gerber.zip`**, **`BOM_JLC.csv`**, and **`CPL.csv`**.
- **Schematic & Component Library Upgrades**:
  - Hand-drawn draggable/resizable/editable module frames (`B`), strictly physical wires (`W`) vs. explicit KiCad-style Net Labels (`L`) with auto-increment (`D0→D1`), multi-page vector PDF export, and visual **Git Diff** against `HEAD`.
  - **121+ Official Component Packages**: Added 18 industrial connectors (male/female headers, dual-row headers, FPC 6/12/24/40P, JST-PH, KF301 4P, DC-005) and `GND`/`3V3`/`5V`/`VCC` power symbols, with Schematic / PCB / 3D tri-view preview and footprint variant switching.
- **Reference Project & Live CLI Automation**:
  - Added complete 4-layer `96.5 × 49.5 mm` **32×8 LED Prompt Badge** reference design (`examples/prompt-badge/badge.zsch.json` with CH32V203C8T6, dual HT16K33A, LSM6DS3TR-C, USB-C, ME6211, and LCSC part numbers).
  - Added **`zs-gui --cli`** live window IPC automation (`status`, `open`, `view`, `sheet`, `pcb-sync`, `pcb-autoplace`, `pcb-autoroute`, `pcb-drc`, `pcb-export`, `camera3d`, `screenshot`).
  - Added macOS `.app` / `.dmg` packaging script (`scripts/package_macos_app.sh`) and full community maintenance docs (`CONTRIBUTING.md`, `CODE_OF_CONDUCT.md`, `SECURITY.md`, GitHub Issue/PR templates).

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
