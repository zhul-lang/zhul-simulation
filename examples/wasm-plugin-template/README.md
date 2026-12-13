# Zhul-Simulation L2 `model.wasm` Plugin Template

This directory is a complete, importable component package demonstrating an **L2 in-process WASM behavior plugin** conforming to `docs/component-runtime-protocol.md`.

## Package Layout

```text
examples/wasm-plugin-template/
├── component.yaml               # Metadata, pins, parameters, and `model: { kind: "wasm", file: "model/model.wasm" }`
├── symbols/wasm-comparator.yaml # 1U=5 unit grid & edge-pin compliant symbol
└── model/
    ├── plugin.wat               # Documented WebAssembly Text source (1:1 with model.wasm)
    └── model.wasm               # Pre-assembled MVP WASM binary
```

## Host ABI (`"env"` Allowlist)

For security (`E-Y4010`), only functions imported from `"env"` in the allowlist below are permitted. WASI (`wasi_snapshot_preview1`) and arbitrary OS/filesystem/network imports are rejected at load time.

- `pin_read(ptr: i32, len: i32) -> f64`
- `param_read(ptr: i32, len: i32) -> f64`
- `ctrl_read(ptr: i32, len: i32) -> f64`
- `state_read(ptr: i32, len: i32) -> f64`
- `state_write(ptr: i32, len: i32, val: f64)`
- `pin_write(ptr: i32, len: i32, val: f64)`
- `time_ms() -> f64`

## Plugin Exports & Sandbox Limits

- `zs_abi_version() -> i32`: MUST return `1` (otherwise rejected with `E-Y4011`).
- `zs_step(t_ms: f64)` (or `zs_step()`): Invoked by `ComponentRuntime::evaluate_scene`.
- **Memory**: Linear memory capped at `16` pages (`1 MiB`); out-of-bounds accesses trap cleanly.
- **Fuel**: `100_000` instructions per `zs_step` invocation; infinite loops trap cleanly without hanging the host.

## Building & Importing

1. Assemble `model/plugin.wat` -> `model/model.wasm` (e.g., with `wat2wasm model/plugin.wat -o model/model.wasm` or Rust `wasm32-unknown-unknown` with `#[no_mangle]`).
2. In `zs-gui`, choose **File → Import Component Package…** (or click **Import** in the Component Library header) and select this directory.
