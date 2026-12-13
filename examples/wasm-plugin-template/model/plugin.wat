;; Zhul-Simulation L2 WASM Plugin Template (matches model.wasm 1:1)
;; Implements a voltage comparator: vout = (pin("vin") >= param("threshold_v")) ? 3.3 : 0.0

(module
  ;; Host ABI imports from "env" (E-Y4010 allowlist)
  (import "env" "pin_read"    (func $pin_read    (param i32 i32) (result f64)))
  (import "env" "param_read"  (func $param_read  (param i32 i32) (result f64)))
  (import "env" "pin_write"   (func $pin_write   (param i32 i32 f64)))

  ;; 1 initial page (64 KiB), capped at 16 pages (1 MiB)
  (memory 1 16)

  ;; Static UTF-8 key strings in linear memory
  (data (i32.const 0)  "vin")          ;; ptr=0, len=3
  (data (i32.const 3)  "threshold_v")  ;; ptr=3, len=11
  (data (i32.const 14) "vout")         ;; ptr=14, len=4

  ;; Required ABI version check (must return 1; E-Y4011 otherwise)
  (func (export "zs_abi_version") (result i32)
    (i32.const 1)
  )

  ;; Simulation step callback invoked by ComponentRuntime
  (func (export "zs_step") (param $t_ms f64)
    (local $vin f64)
    (local $thr f64)

    (local.set $vin (call $pin_read (i32.const 0) (i32.const 3)))
    (local.set $thr (call $param_read (i32.const 3) (i32.const 11)))

    (call $pin_write
      (i32.const 14)
      (i32.const 4)
      (if (result f64) (f64.ge (local.get $vin) (local.get $thr))
        (then (f64.const 3.3))
        (else (f64.const 0.0))
      )
    )
  )
)
