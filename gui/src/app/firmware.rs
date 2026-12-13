//! MCU 固件上传（.hex / .bin / .elf）与真实 `zs` 指令仿真联动。
//!
//! 严格纪律：点击「运行仿真」绝不复用旧场景的预烘焙轨迹——
//! 画布上的每一帧电压、电流、LED 亮度与 OLED 表面状态，全部来自当前固件在 `zs` 里的真实执行事件。

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use crate::model::mcu_catalog::{is_mcu_component, mcu_spec_for};
use crate::model::trace::{CircuitTrace, Sample, SurfaceState};
use crate::prelude::*;
use crate::runtime::protocol::{BusSniffer, DecodedFrame};

static SIM_RUN_SEQ: AtomicU64 = AtomicU64::new(1);

type SimResultSlot = Arc<Mutex<Option<(Option<String>, Option<String>, u64)>>>;
type TraceSamples = (Vec<Sample>, BTreeMap<String, Vec<(u64, f64)>>);

impl Editor {
    /// 切换选中 MCU 的芯片型号（同步调整场景 `io_v`）。
    #[allow(dead_code)]
    pub(crate) fn set_mcu_model(&mut self, idx: usize, dir: &str, cx: &mut Context<Self>) {
        let Some(spec) = mcu_spec_for(dir) else { return };
        let Some(el) = self.scene.elements.get_mut(idx) else { return };
        if !is_mcu_component(&el.component) {
            return;
        }
        el.component = spec.dir.to_string();
        self.scene.io_v = Some(spec.io_v);
        self.dirty = true;
        self.status = format!("已切换芯片型号：{}", spec.name);
        cx.emit(crate::app::events::EditorEvent::SceneEdited);
        cx.notify();
    }

    /// 打开系统原生文件选择框，为选中 MCU 加载 `.hex` / `.bin` / `.elf` 固件。
    pub(crate) fn pick_firmware_for_mcu(&mut self, idx: usize, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(gpui_kit::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else { return };
            let Some(chosen) = paths.into_iter().next() else { return };
            let _ = this.update(cx, |ed, cx| {
                if let Some(el) = ed.scene.elements.get_mut(idx) {
                    let path_str = chosen.to_string_lossy().to_string();
                    let name = chosen
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("firmware")
                        .to_string();
                    let el_id = el.id.clone();
                    el.firmware = Some(path_str);
                    ed.dirty = true;
                    ed.firmware_summaries.insert(el_id, format!("{name} (ready)"));
                    // 换了新固件后清空旧固件轨迹，避免误看旧轨迹
                    ed.trace = CircuitTrace::default();
                    ed.sample_idx = 0;
                    ed.playing = false;
                    ed.status = format!("已加载固件 {name}");
                    cx.emit(crate::app::events::EditorEvent::SceneEdited);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// 定位 `zs` 仿真器可执行文件（兼容 `self.roots` 是仓库根或其 `components/` 子目录、以及通过 `zs-gui` 路径向上查找）。
    fn find_zs_binary(&self) -> PathBuf {
        let mut bases: Vec<PathBuf> = Vec::new();
        for start in [
            Some(self.roots.clone()),
            std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)),
            self.scene_path.parent().map(Path::to_path_buf),
        ]
        .into_iter()
        .flatten()
        {
            let mut cur = Some(start.as_path());
            for _ in 0..5 {
                let Some(dir) = cur else { break };
                bases.push(dir.to_path_buf());
                cur = dir.parent();
            }
        }
        for dir in &bases {
            for rel in ["target/release/zs", "target/debug/zs", "zs"] {
                let cand = dir.join(rel);
                if cand.is_file() {
                    return cand;
                }
            }
        }
        PathBuf::from("zs")
    }

    /// 把 MCU 的固件路径解析为绝对路径（相对路径优先相对于当前场景目录，其次仓库根目录）。
    fn resolve_firmware_path(&self, raw: &str) -> PathBuf {
        let p = PathBuf::from(raw);
        if p.is_absolute() {
            return p;
        }
        if let Some(dir) = self.scene_path.parent() {
            let cand = dir.join(&p);
            if cand.is_file() {
                return cand;
            }
        }
        self.roots.join(p)
    }

    /// 立即停止当前后台仿真进程。
    pub(crate) fn stop_mcu_firmware(&mut self, cx: &mut Context<Self>) {
        if let Some(flag) = self.sim_cancel.take() {
            flag.store(true, Ordering::Relaxed);
        }
        self.devices.clear_sim_stdin();
        self.sim_running = false;
        self.sim_progress = None;
        self.status = "已停止仿真".into();
        cx.notify();
    }

    /// 真实执行选中 MCU 上加载的 `.hex`/`.bin`/`.elf` 固件，并把真实 trace 事件驱动到电路求解与外设表面。
    pub(crate) fn run_mcu_firmware(&mut self, idx: usize, cx: &mut Context<Self>) {
        let queued = std::mem::take(&mut self.devices.uart_rx_queue);
        self.run_mcu_firmware_with_rx(idx, queued, cx);
    }

    /// 带初始 UART RX 字节注入的固件仿真入口（供 `UART1` 离线命令注入使用）。
    pub(crate) fn run_mcu_firmware_with_rx(
        &mut self,
        idx: usize,
        rx_bytes: Vec<u8>,
        cx: &mut Context<Self>,
    ) {
        if self.sim_running {
            return;
        }
        // 运行仿真时自动切入仿真视图，显示实时看板、UART 终端、波形与时间轴
        self.set_view_mode(crate::app::editor::WorkspaceMode::Simulation, cx);
        self.devices.clear_sim_stdin();
        let Some(el) = self.scene.elements.get(idx).cloned() else { return };
        if !is_mcu_component(&el.component) {
            return;
        }
        let el_id = el.id.clone();
        let Some(raw_fw) = el.firmware.as_deref().filter(|s| !s.is_empty()) else {
            let msg = "请先上传固件文件（.hex / .bin / .elf）".to_string();
            self.firmware_summaries.insert(el_id, msg.clone());
            self.status = msg;
            cx.notify();
            return;
        };
        let fw_path = self.resolve_firmware_path(raw_fw);
        if !fw_path.is_file() {
            let msg = format!("找不到固件文件：{}", fw_path.display());
            self.firmware_summaries.insert(el_id, msg.clone());
            self.status = msg;
            cx.notify();
            return;
        }
        let ext_isa = self
            .lib
            .get(&el.component)
            .and_then(|p| p.behavior.as_ref())
            .and_then(|b| b.worker_exec.as_ref())
            .map(|(exec, cwd)| (exec.clone(), cwd.clone(), el.component.clone(), 16_000_000u64, 3.3f64));
        let isa = crate::runtime::isa::IsaDescriptor::resolve(&el.component, ext_isa);
        let spec = mcu_spec_for(&el.component);
        let zs_model = match &isa {
            Some(d) => match &d.backend {
                crate::runtime::isa::IsaBackend::Builtin { zs_model, .. } => zs_model.as_str(),
                crate::runtime::isa::IsaBackend::ExternalPlugin { .. } => "external",
            },
            None => spec.map(|s| s.zs_model).unwrap_or("st.stm32f103c8t6"),
        };
        let clock_hz = isa.as_ref().map(|d| d.clock_hz).unwrap_or_else(|| spec.map(|s| s.clock_hz).unwrap_or(16_000_000));
        let io_v = self.scene.io_v.unwrap_or_else(|| isa.as_ref().map(|d| d.io_v).unwrap_or(3.3));
        let external_isa_cmd = match isa.as_ref().map(|d| &d.backend) {
            Some(crate::runtime::isa::IsaBackend::ExternalPlugin { exec, cwd }) => Some((exec.clone(), cwd.clone())),
            _ => None,
        };
        let zs_bin = self.find_zs_binary();

        let seq = SIM_RUN_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp = std::env::temp_dir().join(format!("zs-gui-sim-{}-{}", std::process::id(), seq));
        let _ = std::fs::create_dir_all(&tmp);
        let is_stm32_main = zs_model.contains("stm32");
        let is_avr_main = zs_model.contains("atmega") || zs_model.starts_with("microchip/");
        let is_riscv_main = isa.as_ref().is_some_and(|d| d.arch_id == "riscv")
            || zs_model.contains("esp32c3")
            || zs_model.contains("ch32v307")
            || zs_model.contains("riscv");
        let trace_file = if is_stm32_main {
            tmp.join("run.trace.jsonl")
        } else {
            // `zs test --trace-dir <tmp>` 按 `case.id` 写 `<case.id>.trace.jsonl`
            tmp.join("gui.mcu.run.trace.jsonl")
        };
        let _ = std::fs::remove_file(&trace_file);
        let znet_path = tmp.join("circuit.znet.json");
        let znet_ok = match crate::model::znet::export_znet_json(&self.scene, &self.lib, io_v) {
            Ok(j) => std::fs::write(&znet_path, &j).is_ok(),
            Err(_) => false,
        };

        // AVR 核：先对当前原理图做一次直流求解，把 PC0..PC5 (ADC0..ADC5) 上的真实分压电压换算成
        // 10-bit ADC 原始码注入固件——用户修改 R1/R2 电阻值后，固件读到的 ADC 码会真实随之变化。
        let mut extra_case_yaml = String::new();
        if is_avr_main && znet_ok {
            let empty_oled = Ssd1306Decoder::default();
            let dc = self.solve_snapshot(&zs_bin, 0, &BTreeMap::new(), &empty_oled, None, io_v, true);
            let mut raws = [0u16; 6];
            let mut any_adc = false;
            for (ch, slot) in raws.iter_mut().enumerate() {
                let pin_id = format!("PC{ch}");
                if let Some(net) = el.pins.get(&pin_id) {
                    if let Some(&v) = dc.nodes.get(net) {
                        // ATmega328P 数据手册 §24.7：ADC = round(Vin * 1024 / Vref)，上限 1023
                        *slot = ((v / io_v.max(0.1)) * 1024.0).round().clamp(0.0, 1023.0) as u16;
                        any_adc = true;
                    }
                }
            }
            if any_adc {
                let list: Vec<String> = raws.iter().map(|r| r.to_string()).collect();
                extra_case_yaml = format!(
                    "inject:\n  - kind: \"adc.value\"\n    series: [{}]\n",
                    list.join(", ")
                );
            }
        }

        let mut stm32_rx_arg: Option<String> = None;
        let mut rx_via_stdin = false;
        let mut run_extra_yaml = String::new();
        if !rx_bytes.is_empty() {
            if is_stm32_main {
                stm32_rx_arg = Some(String::from_utf8_lossy(&rx_bytes).into_owned());
            } else if is_riscv_main {
                let esc = escape_case_text(&rx_bytes);
                extra_case_yaml.push_str(&format!(
                    "inject:\n  - kind: \"uart.rx\"\n    port: 1\n    text: \"{esc}\"\n"
                ));
            } else if !rx_bytes.iter().any(|&b| matches!(b, b'\r' | b'\n' | b'"' | b'\\')) {
                let s = String::from_utf8_lossy(&rx_bytes);
                run_extra_yaml.push_str(&format!("  uart_rx: \"{s}\"\n"));
            } else {
                rx_via_stdin = true;
            }
        }

        let dur_ms = self.sim_duration_ms.max(1);
        let dur_us = dur_ms * 1000;
        let dur_label = if dur_ms >= 1000 && dur_ms.is_multiple_of(1000) {
            format!("{} s", dur_ms / 1000)
        } else {
            format!("{dur_ms} ms")
        };
        let fw_name = Path::new(&fw_path)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(raw_fw)
            .to_string();

        let case_path = tmp.join("case.yaml");
        let dummy_net = tmp.join("circuit.net.yaml");
        let dummy_assert = tmp.join("assert.zs.yaml");
        let _ = std::fs::write(&dummy_net, "project: \"gui-run\"\nnets: []\nelements: []\n");
        let _ = std::fs::write(&dummy_assert, "schema_version: \"1.0\"\nassertions: []\n");
        let case_yaml = format!(
            "schema_version: \"1.0\"\ncase:\n  id: \"gui.mcu.run\"\n  class: \"boot\"\nfirmware:\n  image: \"{}\"\ncircuit:\n  netlist: \"circuit.net.yaml\"\n  config:\n    mcu:\n      model: \"{}\"\n      clock_hz: {}\n    circuit:\n      supply: {{ vcc: {}, ground_net: \"GND\" }}\n      capabilities:\n        trace.output:\n          provider: \"headless\"\n          path: \"{}\"\n          format: \"jsonl\"\n{}run:\n  virtual_time_limit: \"{}ms\"\n  seed: 1\n{}expect:\n  assert: \"assert.zs.yaml\"\n",
            fw_path.display(),
            zs_model,
            clock_hz,
            io_v,
            trace_file.display(),
            extra_case_yaml,
            dur_ms,
            run_extra_yaml,
        );
        let _ = std::fs::write(&case_path, case_yaml);

        // 先提示用户正在按目标时长仿真，放到后台线程执行并实时上报进度，支持随时点击「停止」
        let running_msg = format!("正在仿真 {fw_name} ({dur_label})...");
        let cancel = Arc::new(AtomicBool::new(false));
        let done_us_atom = Arc::new(AtomicU64::new(0));
        let insns_atom = Arc::new(AtomicU64::new(0));
        let finished_atom = Arc::new(AtomicBool::new(false));
        let result_slot: SimResultSlot = Arc::new(Mutex::new(None));

        // 实时演示模式（零前摇）：点击运行立即以 t=0 开跑，每经过一个步长把当前帧实时推上画布与波形面板
        let user_step = self.scene.sim_step_us.unwrap_or(self.settings.sim_step_us).max(1);
        let step_us = user_step.max(dur_us.div_ceil(200)).max(1);
        let oled_elem = self
            .scene
            .elements
            .iter()
            .find(|e| e.component.starts_with("ssd1306") || e.component.starts_with("st7789"));
        let oled_id = oled_elem.map(|e| e.id.clone());
        let oled_addr: u8 = oled_elem
            .and_then(|e| e.params.get("address").copied())
            .unwrap_or(60.0)
            .round() as u8;
        let pin_net: BTreeMap<String, String> = self
            .scene
            .elements
            .iter()
            .filter(|e| is_mcu_component(&e.component))
            .flat_map(|e| e.pins.iter().map(|(p, n)| (p.clone(), n.clone())))
            .collect();

        // 立刻构造 t=0 初始帧（无需等仿真跑完，画布与波形第 0 毫秒就进入实时状态）
        let init_empty = Ssd1306Decoder::default();
        let mut init_snap = self.solve_snapshot(&zs_bin, 0, &BTreeMap::new(), &init_empty, oled_id.as_deref(), io_v, znet_ok);
        if let Some(oid) = oled_id.as_deref() {
            init_snap.surfaces.insert(
                oid.to_string(),
                SurfaceState::Framebuffer { width: 128, height: 64, power_on: false, text: None, rows: Vec::new() },
            );
        }
        let mut init_analog: BTreeMap<String, Vec<(u64, f64)>> = BTreeMap::new();
        for (net, v) in &init_snap.nodes {
            init_analog.insert(net.clone(), vec![(0, *v)]);
        }
        self.trace = CircuitTrace {
            samples: vec![init_snap.clone()],
            path: trace_file.to_string_lossy().to_string(),
            digital: BTreeMap::new(),
            analog: init_analog,
            end_ns: dur_us.saturating_mul(1000),
        };
        self.sample_idx = 0;
        self.wave_view = None;

        #[derive(Default)]
        struct LiveStream {
            samples: Vec<Sample>,
            digital: Vec<(String, u64, bool, bool)>, // (net, t_ns, high, idle_high)
            analog: Vec<(String, u64, f64)>,
            uart_lines: Vec<(u64, String, String)>, // (t_us, port, text)
            bus_frames: Vec<(String, DecodedFrame)>, // (el_id_or_proto, decoded)
        }
        let has_uart_bridge = self
            .scene
            .elements
            .iter()
            .any(|e| matches!(e.component.as_str(), "uart-sim" | "rs232-sim" | "rs485-sim"));
        // 每次新仿真开始清空 UART/协议仿真器的旧日志（若无离线注入指令）
        if has_uart_bridge && rx_bytes.is_empty() {
            self.devices.proto_log.clear();
            self.devices.uart_terminal_lines.clear();
        }
        let pin_net_bg = pin_net.clone();
        let live: Arc<Mutex<LiveStream>> = Arc::new(Mutex::new(LiveStream::default()));
        let live_bg = live.clone();
        let scene_base = self.scene_path.parent().unwrap_or_else(|| std::path::Path::new("."));
        let scene_bg = crate::model::sheet::flatten_hierarchy(&self.scene, scene_base)
            .unwrap_or_else(|_| self.scene.clone());
        let lib_bg = self.lib.clone();
        let zs_bin_solve = zs_bin.clone();
        let init_snap_bg = init_snap;

        self.sim_running = true;
        self.sim_progress = Some((0, dur_us, 0));
        self.sim_cancel = Some(cancel.clone());
        self.firmware_summaries.insert(el_id.clone(), running_msg.clone());
        self.status = running_msg;
        self.playing = false;
        cx.notify();

        let zs_model_owned = zs_model.to_string();
        let trace_file_bg = trace_file.clone();
        // 自动识别场景里的 I²C 外设（如 SSD1306 OLED），向 `zs run` 注册对应从机地址使其正常回 ACK
        let i2c_slave_spec: Option<String> = self
            .scene
            .elements
            .iter()
            .find(|e| e.component == "ssd1306")
            .map(|e| {
                let addr = e.params.get("address").copied().unwrap_or(60.0).round().clamp(1.0, 127.0) as u8;
                format!("{addr}:0")
            });
        let cancel_bg = cancel.clone();
        let done_bg = done_us_atom.clone();
        let insns_bg = insns_atom.clone();
        let finished_bg = finished_atom.clone();
        let result_bg = result_slot.clone();
        let sim_stdin_bg = self.devices.sim_stdin.clone();
        let pipe_stdin = has_uart_bridge || !rx_bytes.is_empty();
        let rx_bytes_bg = if rx_via_stdin { rx_bytes } else { Vec::new() };

        std::thread::spawn(move || {
            let mut summary: Option<String> = None;
            let mut last_err: Option<String> = None;
            let mut virtual_us_end: u64 = 0;

            let mut cmd = if let Some((ref argv, ref cwd)) = external_isa_cmd {
                let mut c = Command::new(&argv[0]);
                c.args(&argv[1..])
                    .current_dir(cwd)
                    .args([
                        "--firmware",
                        &fw_path.to_string_lossy(),
                        "--duration-us",
                        &dur_us.to_string(),
                        "--clock-hz",
                        &clock_hz.to_string(),
                    ]);
                c
            } else {
                Command::new(&zs_bin)
            };
            cmd.env("ZS_PROGRESS", "1")
                .env("ZS_STREAM", "1")
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            if pipe_stdin {
                cmd.env("ZS_UART_STDIN", "1").stdin(Stdio::piped());
            } else {
                cmd.stdin(Stdio::null());
            }

            let is_stm32 = external_isa_cmd.is_none() && zs_model_owned.contains("stm32");
            if external_isa_cmd.is_some() {
                // 第三方外部 ISA 插件参数已在上方注入
            } else if is_stm32 {
                let us_arg = dur_us.to_string();
                let cycles_upper = (clock_hz / 1_000_000)
                    .max(1)
                    .saturating_mul(dur_us)
                    .saturating_add(1_000_000);
                let budget_arg = cycles_upper.to_string();
                cmd.args([
                    "run",
                    &fw_path.to_string_lossy(),
                    "--ticks-us",
                    &us_arg,
                    "--budget",
                    &budget_arg,
                    "--trace",
                    &trace_file_bg.to_string_lossy(),
                    "--json",
                ]);
                if let Some(ref spec) = i2c_slave_spec {
                    cmd.args(["--inject-i2c-slave", spec]);
                }
                if let Some(ref rx_arg) = stm32_rx_arg {
                    cmd.args(["--inject-uart-rx", rx_arg, "--inject-at", "0ms"]);
                }
            } else {
                cmd.args(["test", &case_path.to_string_lossy(), "--trace-dir", &tmp.to_string_lossy(), "--json"]);
            }

            match cmd.spawn() {
                Ok(mut child) => {
                    if let Some(mut stdin) = child.stdin.take() {
                        if !rx_bytes_bg.is_empty() {
                            let _ = stdin.write_all(&rx_bytes_bg);
                            let _ = stdin.flush();
                        }
                        if let Ok(mut g) = sim_stdin_bg.lock() {
                            *g = Some(stdin);
                        }
                    }
                    let stderr = child.stderr.take();
                    let stdout = child.stdout.take();
                    let done_r = done_bg.clone();
                    let insns_r = insns_bg.clone();
                    let err_lines: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
                    let err_lines_r = err_lines.clone();
                    let cancel_r = cancel_bg.clone();
                    let stderr_handle = std::thread::spawn(move || {
                        let mut pin_drives: BTreeMap<String, String> = BTreeMap::new();
                        let mut open_drain: BTreeMap<String, bool> = BTreeMap::new();
                        let mut oled = Ssd1306Decoder::default();
                        let mut sniffer = BusSniffer::new(&scene_bg);
                        let mut net_cache: std::collections::HashMap<BTreeMap<String, String>, Sample> =
                            std::collections::HashMap::new();
                        net_cache.insert(BTreeMap::new(), init_snap_bg);
                        let mut next_grid_us = step_us;
                        let mut last_seen_us = 0u64;

                        let mut solve_cached = |drives: &BTreeMap<String, String>, t: u64| -> Sample {
                            if let Some(s) = net_cache.get(drives) {
                                let mut c = s.clone();
                                c.t_us = t;
                                c.surfaces.clear();
                                return c;
                            }
                            let solved = solve_snapshot_standalone(
                                &scene_bg,
                                &lib_bg,
                                &zs_bin_solve,
                                t,
                                drives,
                                io_v,
                                znet_ok,
                            );
                            if net_cache.len() < 512 {
                                net_cache.insert(drives.clone(), solved.clone());
                            }
                            solved
                        };

                        let emit_step = |gt: u64,
                                         drives: &BTreeMap<String, String>,
                                         oled: &Ssd1306Decoder,
                                         solve_cached: &mut dyn FnMut(&BTreeMap<String, String>, u64) -> Sample,
                                         live_bg: &Arc<Mutex<LiveStream>>| {
                            let mut snap = solve_cached(drives, gt);
                            if let Some(oid) = oled_id.as_deref() {
                                snap.surfaces.insert(
                                    oid.to_string(),
                                    SurfaceState::Framebuffer {
                                        width: 128,
                                        height: 64,
                                        power_on: oled.display_on,
                                        text: None,
                                        rows: if oled.display_on { oled.to_rows() } else { Vec::new() },
                                    },
                                );
                            }
                            if let Ok(mut g) = live_bg.lock() {
                                g.samples.push(snap);
                            }
                        };

                        if let Some(se) = stderr {
                            for line in BufReader::new(se).lines().map_while(Result::ok) {
                                if let Some(rest) = line.strip_prefix("ZS_PROG ") {
                                    let mut it = rest.split_whitespace();
                                    if let (Some(u), Some(_lim), Some(ins)) = (it.next(), it.next(), it.next()) {
                                        if let Ok(cur_us) = u.parse::<u64>() {
                                            last_seen_us = last_seen_us.max(cur_us);
                                            done_r.store(cur_us, Ordering::Relaxed);
                                            while next_grid_us <= cur_us && next_grid_us <= dur_us {
                                                emit_step(next_grid_us, &pin_drives, &oled, &mut solve_cached, &live_bg);
                                                next_grid_us = next_grid_us.saturating_add(step_us);
                                            }
                                        }
                                        if let Ok(v) = ins.parse::<u64>() {
                                            insns_r.store(v, Ordering::Relaxed);
                                        }
                                    }
                                } else if let Some(ev_json) = line.strip_prefix("ZS_EV ") {
                                    let Ok(v) = serde_json::from_str::<serde_json::Value>(ev_json) else { continue };
                                    let kind = v.get("kind").and_then(|x| x.as_str()).unwrap_or("");
                                    let t_us = v.get("t_us").and_then(|x| x.as_u64()).unwrap_or(0);
                                    // 若事件时间已经跨过下一个步长点，先按旧状态补齐此前步长帧，保证波形/画布因果严格一致
                                    while next_grid_us < t_us && next_grid_us <= dur_us {
                                        emit_step(next_grid_us, &pin_drives, &oled, &mut solve_cached, &live_bg);
                                        next_grid_us = next_grid_us.saturating_add(step_us);
                                    }
                                    last_seen_us = last_seen_us.max(t_us);
                                    let high = v.get("level").and_then(|x| x.as_str()) == Some("high");
                                    let drive_of = |od: bool, h: bool| -> String {
                                        match (od, h) {
                                            (false, true) => "pushpull_high",
                                            (false, false) => "pushpull_low",
                                            (true, true) => "opendrain_high",
                                            (true, false) => "opendrain_low",
                                        }
                                        .to_string()
                                    };
                                    match kind {
                                        "gpio" | "pin" | "gpio_mode" => {
                                            let port_str = v.get("port").and_then(|x| x.as_str()).unwrap_or("");
                                            let pin = if kind == "pin" {
                                                let port_n = v.get("port").and_then(|x| x.as_u64()).unwrap_or(0);
                                                let Some(n) = v.get("pin").and_then(|x| x.as_u64()) else { continue };
                                                let gpio_name = format!("GPIO{n}");
                                                if pin_net_bg.contains_key(&gpio_name) {
                                                    gpio_name
                                                } else {
                                                    format!("P{port_n}.{n}")
                                                }
                                            } else {
                                                match (port_str, v.get("pin").and_then(|x| x.as_u64())) {
                                                    (p, Some(n)) if !p.is_empty() => format!("P{p}{n}"),
                                                    _ => v.get("pin").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                                                }
                                            };
                                            if pin.is_empty() {
                                                continue;
                                            }
                                            let drv = if kind == "gpio" || kind == "pin" {
                                                let od = open_drain.get(&pin).copied().unwrap_or(false);
                                                drive_of(od, high)
                                            } else {
                                                match v.get("mode").and_then(|x| x.as_str()) {
                                                    Some("pushpull") => {
                                                        open_drain.insert(pin.clone(), false);
                                                        drive_of(false, high)
                                                    }
                                                    Some("opendrain") => {
                                                        open_drain.insert(pin.clone(), true);
                                                        drive_of(true, high)
                                                    }
                                                    _ => "highz".to_string(),
                                                }
                                            };
                                            let sniffed = if drv != "highz" {
                                                sniffer.on_gpio_edge(t_us, &pin, high)
                                            } else {
                                                Vec::new()
                                            };
                                            if pin_drives.get(&pin) != Some(&drv) {
                                                pin_drives.insert(pin.clone(), drv.clone());
                                                let solved = solve_cached(&pin_drives, t_us);
                                                if let Ok(mut g) = live_bg.lock() {
                                                    for (net, nv) in &solved.nodes {
                                                        g.analog.push((net.clone(), t_us * 1000, *nv));
                                                    }
                                                    if drv != "highz" {
                                                        if let Some(net) = pin_net_bg.get(&pin) {
                                                            g.digital.push((net.clone(), t_us * 1000, high, false));
                                                        }
                                                    }
                                                    g.bus_frames.extend(sniffed);
                                                }
                                            } else if !sniffed.is_empty() {
                                                if let Ok(mut g) = live_bg.lock() {
                                                    g.bus_frames.extend(sniffed);
                                                }
                                            }
                                        }
                                        "i2c" => {
                                            let ack = v.get("ack").and_then(|x| x.as_bool()).unwrap_or(false);
                                            let is_read = v.get("dir").and_then(|x| x.as_str()) == Some("read");
                                            let port = v.get("port").and_then(|x| x.as_u64()).unwrap_or(1) as u8;
                                            let addr = parse_hex_u8(v.get("addr").and_then(|x| x.as_str()).unwrap_or("0x3C"))
                                                .unwrap_or(oled_addr);
                                            let byte = parse_hex_u8(v.get("byte").and_then(|x| x.as_str()).unwrap_or("0x00"))
                                                .unwrap_or(0);
                                            if ack && addr == oled_addr {
                                                oled.feed(byte, byte == (oled_addr << 1));
                                            }
                                            let sniffed = sniffer.on_i2c_xfer(t_us, port, addr, byte, ack, is_read);
                                            if !sniffed.is_empty() {
                                                if let Ok(mut g) = live_bg.lock() {
                                                    g.bus_frames.extend(sniffed);
                                                }
                                            }
                                        }
                                        "i2c_line" => {
                                            let port = v.get("port").and_then(|x| x.as_u64()).unwrap_or(1) as u8;
                                            let scl = v.get("line").and_then(|x| x.as_str()) == Some("scl");
                                            let pin = match (port, scl) {
                                                (2, true) => "PB10",
                                                (2, false) => "PB11",
                                                (_, true) => "PB6",
                                                (_, false) => "PB7",
                                            };
                                            let sniffed = sniffer.on_i2c_line(t_us, port, scl, high);
                                            if let Ok(mut g) = live_bg.lock() {
                                                if let Some(net) = pin_net_bg.get(pin) {
                                                    let t_ns = v.get("t_ns").and_then(|x| x.as_u64()).unwrap_or(t_us * 1000);
                                                    g.digital.push((net.clone(), t_ns, high, true));
                                                }
                                                g.bus_frames.extend(sniffed);
                                            }
                                        }
                                        "spi" => {
                                            let port = v.get("port").and_then(|x| x.as_u64()).unwrap_or(1) as u8;
                                            let mosi = parse_hex_u8(v.get("mosi").and_then(|x| x.as_str()).unwrap_or("0x00"))
                                                .unwrap_or(0);
                                            let miso = parse_hex_u8(v.get("miso").and_then(|x| x.as_str()).unwrap_or("0x00"))
                                                .unwrap_or(0);
                                            let sniffed = sniffer.on_spi_xfer(t_us, port, mosi, miso);
                                            if !sniffed.is_empty() {
                                                if let Ok(mut g) = live_bg.lock() {
                                                    g.bus_frames.extend(sniffed);
                                                }
                                            }
                                        }
                                        "uart_line" => {
                                            let port = v.get("port").and_then(|x| x.as_str()).unwrap_or("UART0").to_string();
                                            let text = v.get("text").and_then(|x| x.as_str()).unwrap_or("").to_string();
                                            if !text.is_empty() {
                                                let sniffed = sniffer.on_uart_line(t_us, &port, &text);
                                                if let Ok(mut g) = live_bg.lock() {
                                                    g.uart_lines.push((t_us, port, text));
                                                    g.bus_frames.extend(sniffed);
                                                }
                                            }
                                        }
                                        _ => {}
                                    }
                                } else if !line.trim().is_empty() {
                                    if let Ok(mut g) = err_lines_r.lock() {
                                        g.push(line);
                                    }
                                }
                            }
                        }
                        // 仿真自然结束时补齐末帧（若被用户手动停止则保留已走到时刻的真实帧）
                        if !cancel_r.load(Ordering::Relaxed) && last_seen_us > 0 {
                            let final_t = last_seen_us.max(dur_us);
                            while next_grid_us < final_t {
                                emit_step(next_grid_us, &pin_drives, &oled, &mut solve_cached, &live_bg);
                                next_grid_us = next_grid_us.saturating_add(step_us);
                            }
                            emit_step(final_t, &pin_drives, &oled, &mut solve_cached, &live_bg);
                        }
                    });
                    let stdout_handle = std::thread::spawn(move || {
                        let mut buf = Vec::new();
                        if let Some(mut so) = stdout {
                            let _ = so.read_to_end(&mut buf);
                        }
                        buf
                    });

                    loop {
                        if cancel_bg.load(Ordering::Relaxed) {
                            let _ = child.kill();
                            let _ = child.wait();
                            break;
                        }
                        match child.try_wait() {
                            Ok(Some(_)) => break,
                            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(25)),
                            Err(_) => break,
                        }
                    }
                    let _ = stderr_handle.join();
                    let out_bytes = stdout_handle.join().unwrap_or_default();

                    if !cancel_bg.load(Ordering::Relaxed) {
                        if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&out_bytes) {
                            let row = if is_stm32 {
                                &v
                            } else {
                                v.get("cases").and_then(|c| c.as_array()).and_then(|a| a.first()).unwrap_or(&v)
                            };
                            if let Some(insns) = row.get("instructions").and_then(|x| x.as_u64()) {
                                let us = row.get("virtual_us").and_then(|x| x.as_u64()).unwrap_or(0);
                                virtual_us_end = us;
                                done_bg.store(us, Ordering::Relaxed);
                                insns_bg.store(insns, Ordering::Relaxed);
                                if is_stm32 {
                                    let reason = row.get("reason").and_then(|x| x.as_str()).unwrap_or("ok");
                                    summary = Some(format!("{insns} 条指令 · {us} µs ({reason})"));
                                } else {
                                    summary = Some(format!("{insns} 条指令 · {us} µs"));
                                }
                            } else if let Some(msg) = row.get("message").and_then(|x| x.as_str()) {
                                last_err = Some(msg.to_string());
                            }
                        } else {
                            let err_txt = err_lines.lock().ok().and_then(|g| g.first().cloned()).unwrap_or_default();
                            let out_txt = String::from_utf8_lossy(&out_bytes).trim().to_string();
                            let raw = if !err_txt.is_empty() { err_txt } else { out_txt };
                            if !raw.is_empty() {
                                last_err = Some(raw.lines().next().unwrap_or(&raw).to_string());
                            }
                        }
                    }
                }
                Err(e) => {
                    last_err = Some(format!("无法启动 zs ({}): {e}", zs_bin.display()));
                }
            }
            if let Ok(mut g) = result_bg.lock() {
                *g = Some((summary, last_err, virtual_us_end));
            }
            finished_bg.store(true, Ordering::Release);
        });

        let drain_live = |ed: &mut Editor, live: &Arc<Mutex<LiveStream>>| {
            let Ok(mut g) = live.lock() else { return };
            if !g.samples.is_empty() {
                ed.trace.samples.append(&mut g.samples);
                ed.sample_idx = ed.trace.samples.len().saturating_sub(1);
            }
            for (net, t_ns, high, idle_high) in g.digital.drain(..) {
                if high && net.to_ascii_uppercase().contains("BUZZ") && ed.scene.elements.iter().any(|e| e.component == "buzzer") {
                    ed.trigger_buzzer_beep(2700.0, 140);
                }
                let edges = ed.trace.digital.entry(net).or_insert_with(|| {
                    if idle_high { vec![(0, true)] } else { Vec::new() }
                });
                if edges.last().map(|l| l.1 != high).unwrap_or(true) {
                    edges.push((t_ns, high));
                }
            }
            for (net, t_ns, v) in g.analog.drain(..) {
                let pts = ed.trace.analog.entry(net).or_default();
                if pts.last().map(|l| (l.1 - v).abs() > 1e-6).unwrap_or(true) {
                    pts.push((t_ns, v));
                }
            }
            if !g.uart_lines.is_empty() {
                for (t_us, port, text) in g.uart_lines.drain(..) {
                    ed.devices.push_uart_line(t_us, &port, &text);
                }
                let tail: Vec<String> = ed
                    .devices
                    .uart_terminal_lines
                    .iter()
                    .rev()
                    .take(5)
                    .cloned()
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect();
                for e in &ed.scene.elements {
                    if e.component == "uart-sim" {
                        ed.runtime.set_terminal_lines(&e.id, tail.clone());
                    }
                }
            }
            if !g.bus_frames.is_empty() {
                let mut touched = std::collections::BTreeSet::new();
                for (key, frame) in g.bus_frames.drain(..) {
                    ed.devices.push_decoded_frame(&key, frame);
                    touched.insert(key);
                }
                for key in touched {
                    if let Some(list) = ed.devices.decoded_bus_frames.get(&key) {
                        let lines: Vec<String> = list.iter().rev().take(4).rev().map(|f| f.summary.clone()).collect();
                        ed.runtime.set_terminal_lines(&key, lines.clone());
                        if let Some(last) = ed.trace.samples.last_mut() {
                            if let Some(el) = ed.scene.elements.iter().find(|e| e.id == key) {
                                if matches!(el.component.as_str(), "rs485-sim" | "can-sim" | "i2c-analyzer" | "spi-analyzer") {
                                    last.surfaces.insert(
                                        key.clone(),
                                        SurfaceState::Terminal {
                                            title: el.component.to_uppercase(),
                                            lines,
                                        },
                                    );
                                }
                            }
                        }
                    }
                }
            }
        };

        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(std::time::Duration::from_millis(50)).await;
                let done = done_us_atom.load(Ordering::Relaxed);
                let insns = insns_atom.load(Ordering::Relaxed);
                let is_done = finished_atom.load(Ordering::Acquire);
                let is_canceled = cancel.load(Ordering::Relaxed);

                if !is_done && !is_canceled {
                    let keep = this
                        .update(cx, |ed, cx| {
                            if !ed.sim_running {
                                return false;
                            }
                            drain_live(ed, &live);
                            ed.sim_progress = Some((done, dur_us, insns));
                            cx.notify();
                            true
                        })
                        .unwrap_or(false);
                    if !keep {
                        break;
                    }
                    continue;
                }

                if is_canceled {
                    let _ = this.update(cx, |ed, cx| {
                        drain_live(ed, &live);
                        ed.devices.clear_sim_stdin();
                        ed.sim_running = false;
                        ed.sim_progress = None;
                        ed.sim_cancel = None;
                        if let Some(last) = ed.trace.samples.last() {
                            ed.trace.end_ns = last.t_us.saturating_mul(1000).max(1);
                        }
                        cx.notify();
                    });
                    break;
                }

                let (summary, last_err, virtual_us_end) = result_slot
                    .lock()
                    .ok()
                    .and_then(|mut g| g.take())
                    .unwrap_or((None, None, 0));

                let _ = this.update(cx, |ed, cx| {
                    drain_live(ed, &live);
                    ed.devices.clear_sim_stdin();
                    ed.sim_running = false;
                    ed.sim_progress = None;
                    ed.sim_cancel = None;
                    let run_text = if trace_file.exists() {
                        std::fs::read_to_string(&trace_file).unwrap_or_default()
                    } else {
                        String::new()
                    };
                    // 若该芯片核尚未支持流式事件（例如 STC8/ESP32），则回退读取 trace 文件
                    if ed.trace.samples.len() <= 1 && !run_text.is_empty() {
                        let zs_bin = ed.find_zs_binary();
                        let (real_samples, analog) = ed.build_samples_from_real_trace(&zs_bin, &trace_file, io_v, virtual_us_end, znet_ok);
                        let digital = crate::model::trace::digital_edges_from_run_trace(&run_text, &pin_net);
                        let end_ns = real_samples.last().map(|s| s.t_us).unwrap_or(virtual_us_end).max(virtual_us_end) * 1000;
                        ed.trace = CircuitTrace {
                            samples: real_samples,
                            path: trace_file.to_string_lossy().to_string(),
                            digital,
                            analog,
                            end_ns,
                        };
                    } else {
                        let end_us = ed.trace.samples.last().map(|s| s.t_us).unwrap_or(virtual_us_end).max(virtual_us_end);
                        ed.trace.end_ns = end_us.saturating_mul(1000);
                    }
                    // 对未节流的完整 trace 文件跑一次协议总线嗅探，补齐高速 bit-banged I²C/SPI/RS485/CAN 帧
                    if !run_text.is_empty() {
                        let mut post_sniffer = BusSniffer::new(&ed.scene);
                        let decoded = post_sniffer.feed_trace_jsonl(&run_text);
                        if !decoded.is_empty() {
                            let mut by_key: BTreeMap<String, Vec<DecodedFrame>> = BTreeMap::new();
                            for (key, frame) in decoded {
                                by_key.entry(key).or_default().push(frame);
                            }
                            let had_uart = !ed.devices.uart_terminal_lines.is_empty();
                            for (key, frames) in by_key {
                                let is_uart_elem = ed
                                    .scene
                                    .elements
                                    .iter()
                                    .any(|e| e.id == key && e.component == "uart-sim");
                                if is_uart_elem && had_uart {
                                    continue;
                                }
                                if !had_uart && is_uart_elem {
                                    for f in &frames {
                                        ed.devices.push_uart_line(f.t_us, "UART1", &f.summary);
                                    }
                                }
                                let entry = ed.devices.decoded_bus_frames.entry(key.clone()).or_default();
                                for f in frames {
                                    if !entry.iter().any(|e| e.t_us == f.t_us && e.summary == f.summary) {
                                        entry.push(f);
                                    }
                                }
                                if entry.len() > 120 {
                                    let excess = entry.len() - 120;
                                    entry.drain(0..excess);
                                }
                                let lines: Vec<String> = entry.iter().rev().take(4).rev().map(|f| f.summary.clone()).collect();
                                ed.runtime.set_terminal_lines(&key, lines.clone());
                                if let Some(last) = ed.trace.samples.last_mut() {
                                    if let Some(el) = ed.scene.elements.iter().find(|e| e.id == key) {
                                        if matches!(el.component.as_str(), "rs485-sim" | "can-sim" | "i2c-analyzer" | "spi-analyzer") {
                                            last.surfaces.insert(
                                                key.clone(),
                                                SurfaceState::Terminal {
                                                    title: el.component.to_uppercase(),
                                                    lines,
                                                },
                                            );
                                        }
                                    }
                                }
                            }
                        }
                    }
                    ed.sample_idx = ed.trace.samples.len().saturating_sub(1);
                    ed.playing = false;

                    if let Some(s) = summary {
                        let msg = format!("{fw_name}: {s}");
                        ed.firmware_summaries.insert(el_id.clone(), msg.clone());
                        ed.status = format!("固件仿真完成：{msg}");
                    } else {
                        let detail = last_err.unwrap_or_else(|| "请确认固件格式与芯片型号匹配".into());
                        let msg = format!("{fw_name}: {detail}");
                        ed.firmware_summaries.insert(el_id.clone(), msg.clone());
                        ed.status = format!("运行固件失败：{msg}");
                    }
                    cx.notify();
                });
                break;
            }
        })
        .detach();
    }

    /// 把 `zs` 产出的真实事件流（`gpio` / `i2c` / `run_stop`）逐事件转成真实电路求解快照与真实 SSD1306 GDDRAM 显存。
    fn build_samples_from_real_trace(
        &self,
        zs_bin: &Path,
        trace_file: &Path,
        io_v: f64,
        virtual_us_end: u64,
        znet_ok: bool,
    ) -> TraceSamples {
        let text = std::fs::read_to_string(trace_file).unwrap_or_default();
        let mut pin_drives: BTreeMap<String, String> = BTreeMap::new();
        let mut oled = Ssd1306Decoder::default();
        let mut samples: Vec<Sample> = Vec::new();

        // 找场景中声明的显示屏元件 id 与 I²C 地址
        let oled_elem = self
            .scene
            .elements
            .iter()
            .find(|e| e.component.starts_with("ssd1306") || e.component.starts_with("st7789"));
        let oled_id = oled_elem.map(|e| e.id.clone());
        let oled_addr: u8 = oled_elem
            .and_then(|e| e.params.get("address").copied())
            .unwrap_or(60.0)
            .round() as u8;

        // 收集真实事件流（按时间戳升序）
        enum TraceEv {
            Gpio { pin: String, drv: String },
            I2c { addr: u8, byte: u8 },
        }
        // 引脚是否配置成开漏（来自 `gpio_mode`），影响 `gpio` 高电平的驱动语义
        let mut open_drain: BTreeMap<String, bool> = BTreeMap::new();
        let mut events: Vec<(u64, TraceEv)> = Vec::new();
        for line in text.lines() {
            let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else { continue };
            let kind = v.get("kind").and_then(|x| x.as_str()).unwrap_or("");
            let t_us = v.get("t_us").and_then(|x| x.as_u64()).unwrap_or(0);
            let pin_name = || {
                let port = v.get("port").and_then(|x| x.as_str()).unwrap_or("");
                match (port, v.get("pin").and_then(|x| x.as_u64())) {
                    (p, Some(n)) if !p.is_empty() => format!("P{p}{n}"),
                    _ => v.get("pin").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                }
            };
            let high = v.get("level").and_then(|x| x.as_str()) == Some("high");
            let drive_of = |od: bool, high: bool| -> String {
                match (od, high) {
                    (false, true) => "pushpull_high",
                    (false, false) => "pushpull_low",
                    (true, true) => "opendrain_high",
                    (true, false) => "opendrain_low",
                }
                .to_string()
            };
            match kind {
                "gpio" => {
                    let pin = pin_name();
                    if !pin.is_empty() {
                        let od = open_drain.get(&pin).copied().unwrap_or(false);
                        events.push((t_us, TraceEv::Gpio { drv: drive_of(od, high), pin }));
                    }
                }
                "pin" => {
                    if let Some(n) = v.get("pin").and_then(|x| x.as_u64()) {
                        let pin = format!("GPIO{n}");
                        events.push((t_us, TraceEv::Gpio { drv: drive_of(false, high), pin }));
                    }
                }
                // 引脚刚被配置成输出：立刻按 ODR 当前电平驱动；切回输入：高阻
                "gpio_mode" => {
                    let pin = pin_name();
                    if pin.is_empty() {
                        continue;
                    }
                    let drv = match v.get("mode").and_then(|x| x.as_str()) {
                        Some("pushpull") => {
                            open_drain.insert(pin.clone(), false);
                            drive_of(false, high)
                        }
                        Some("opendrain") => {
                            open_drain.insert(pin.clone(), true);
                            drive_of(true, high)
                        }
                        _ => "highz".to_string(),
                    };
                    events.push((t_us, TraceEv::Gpio { pin, drv }));
                }
                "i2c" => {
                    let ack = v.get("ack").and_then(|x| x.as_bool()).unwrap_or(false);
                    if !ack {
                        continue;
                    }
                    let addr_s = v.get("addr").and_then(|x| x.as_str()).unwrap_or("0x3C");
                    let byte_s = v.get("byte").and_then(|x| x.as_str()).unwrap_or("0x00");
                    let addr = parse_hex_u8(addr_s).unwrap_or(oled_addr);
                    let byte = parse_hex_u8(byte_s).unwrap_or(0);
                    events.push((t_us, TraceEv::I2c { addr, byte }));
                }
                _ => {}
            }
        }

        // 按引脚驱动状态缓存 `zs net` 电气求解结果：同一状态只求解一次（流水灯只有几种状态）
        let mut net_cache: std::collections::HashMap<BTreeMap<String, String>, Sample> = std::collections::HashMap::new();
        const MAX_SOLVES: usize = 512;
        let empty_oled = Ssd1306Decoder::default();
        let mut solve = |drives: &BTreeMap<String, String>, t: u64| -> Option<Sample> {
            if let Some(s) = net_cache.get(drives) {
                let mut s = s.clone();
                s.t_us = t;
                return Some(s);
            }
            if net_cache.len() >= MAX_SOLVES {
                return None;
            }
            let s = self.solve_snapshot(zs_bin, t, drives, &empty_oled, None, io_v, znet_ok);
            net_cache.insert(drives.clone(), s.clone());
            Some(s)
        };

        // ① 事件级模拟时间线：每次引脚驱动变化都重新求解，波形面板画阶梯波形，不受仿真步长混叠
        let mut analog: BTreeMap<String, Vec<(u64, f64)>> = BTreeMap::new();
        {
            let mut drives: BTreeMap<String, String> = BTreeMap::new();
            let push_nodes = |s: &Sample, t_ns: u64, analog: &mut BTreeMap<String, Vec<(u64, f64)>>| {
                for (net, v) in &s.nodes {
                    let e = analog.entry(net.clone()).or_default();
                    if e.last().map(|l| (l.1 - v).abs() > 1e-6).unwrap_or(true) {
                        e.push((t_ns, *v));
                    }
                }
            };
            if let Some(s0) = solve(&drives, 0) {
                push_nodes(&s0, 0, &mut analog);
            }
            let mut i = 0usize;
            while i < events.len() {
                let t = events[i].0;
                let before = drives.clone();
                while i < events.len() && events[i].0 == t {
                    if let TraceEv::Gpio { pin, drv } = &events[i].1 {
                        drives.insert(pin.clone(), drv.clone());
                    }
                    i += 1;
                }
                if drives != before {
                    match solve(&drives, t) {
                        Some(s) => push_nodes(&s, t * 1000, &mut analog),
                        None => break,
                    }
                }
            }
        }

        // ② 按用户配置的仿真时长与仿真步长生成等间隔采样时间轴（例如 5s / 500ms -> 0s, 0.5s, 1.0s, ..., 5.0s）
        let cfg_dur_ms = self.scene.sim_duration_ms.unwrap_or(self.settings.sim_duration_ms).max(1);
        let dur_us = virtual_us_end.max(cfg_dur_ms.saturating_mul(1000)).max(1);
        let user_step = self.scene.sim_step_us.unwrap_or(self.settings.sim_step_us).max(1);
        let max_steps = 200u64;
        let step_us = user_step.max(dur_us.div_ceil(max_steps)).max(1);
        let mut grid: Vec<u64> = Vec::new();
        let mut t = 0u64;
        while t < dur_us {
            grid.push(t);
            t = t.saturating_add(step_us);
        }
        grid.push(dur_us);

        let mut ev_idx = 0usize;
        for (gi, &gt) in grid.iter().enumerate() {
            // t=0（第 0 帧）保留上电复位初态；后续步进点应用 `t_us <= gt` 的全部真实事件
            if gi > 0 {
                while ev_idx < events.len() && events[ev_idx].0 <= gt {
                    match &events[ev_idx].1 {
                        TraceEv::Gpio { pin, drv } => {
                            pin_drives.insert(pin.clone(), drv.clone());
                        }
                        TraceEv::I2c { addr, byte } => {
                            if *addr == oled_addr {
                                let is_addr_byte = *byte == (oled_addr << 1);
                                oled.feed(*byte, is_addr_byte);
                            }
                        }
                    }
                    ev_idx += 1;
                }
            }

            let mut snap = solve(&pin_drives, gt).unwrap_or_else(|| {
                self.solve_snapshot(zs_bin, gt, &pin_drives, &empty_oled, None, io_v, znet_ok)
            });
            snap.surfaces.clear();

            if let Some(oid) = oled_id.as_deref() {
                snap.surfaces.insert(
                    oid.to_string(),
                    SurfaceState::Framebuffer {
                        width: 128,
                        height: 64,
                        power_on: oled.display_on,
                        text: None,
                        rows: if oled.display_on { oled.to_rows() } else { Vec::new() },
                    },
                );
            }
            samples.push(snap);
        }
        (samples, analog)
    }

    #[allow(clippy::too_many_arguments)]
    fn solve_snapshot(
        &self,
        zs_bin: &Path,
        t_us: u64,
        pin_drives: &BTreeMap<String, String>,
        oled: &Ssd1306Decoder,
        oled_id: Option<&str>,
        io_v: f64,
        znet_ok: bool,
    ) -> Sample {
        let mut s = solve_snapshot_standalone(&self.scene, &self.lib, zs_bin, t_us, pin_drives, io_v, znet_ok);
        // OLED 表面：严格按真实 SSD1306 GDDRAM 显存位图渲染（固件写什么像素就显示什么，未点亮保持黑屏）
        if let Some(oid) = oled_id {
            s.surfaces.insert(
                oid.to_string(),
                SurfaceState::Framebuffer {
                    width: 128,
                    height: 64,
                    power_on: oled.display_on,
                    text: None,
                    rows: if oled.display_on { oled.to_rows() } else { Vec::new() },
                },
            );
        }
        s
    }
}

/// 无状态电路快照求解（供后台流式线程与主线程共用）。
fn solve_snapshot_standalone(
    base_scene: &Scene,
    lib: &Library,
    zs_bin: &Path,
    t_us: u64,
    pin_drives: &BTreeMap<String, String>,
    io_v: f64,
    znet_ok: bool,
) -> Sample {
    let mut s = Sample { t_us, ..Default::default() };
    if znet_ok {
        let mut scene = base_scene.clone();
        for el in &mut scene.elements {
            if is_mcu_component(&el.component) {
                el.pin_drives.clear();
                for (k, v) in pin_drives {
                    el.pin_drives.insert(k.clone(), v.clone());
                }
            }
        }
        let tmp = std::env::temp_dir().join(format!(
            "zs-gui-sim-step-{}-{}.znet.json",
            std::process::id(),
            SIM_RUN_SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        if let Ok(json) = crate::model::znet::export_znet_json(&scene, lib, io_v) {
            if std::fs::write(&tmp, json).is_ok() {
                if let Ok(out) = Command::new(zs_bin)
                    .args(["net", &tmp.to_string_lossy(), "--json"])
                    .output()
                {
                    let _ = std::fs::remove_file(&tmp);
                    if out.status.success() {
                        if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&out.stdout) {
                            if let Some(final_obj) = v
                                .get("runs")
                                .and_then(|r| r.as_array())
                                .and_then(|a| a.first())
                                .and_then(|r| r.get("final"))
                            {
                                if let Some(nodes) = final_obj.get("nodes").and_then(|n| n.as_object()) {
                                    for (k, val) in nodes {
                                        if let Some(f) = val.as_f64() {
                                            s.nodes.insert(k.clone(), f);
                                        }
                                    }
                                }
                                if let Some(elems) = final_obj.get("elements").and_then(|e| e.as_array()) {
                                    for e in elems {
                                        if let Some(id) = e.get("id").and_then(|x| x.as_str()) {
                                            let volt = e.get("voltage_v").and_then(|x| x.as_f64()).unwrap_or(0.0);
                                            let curr = e.get("current_a").and_then(|x| x.as_f64()).unwrap_or(0.0);
                                            let bright = e.get("brightness").and_then(|x| x.as_f64());
                                            s.elems.insert(id.to_string(), (volt, curr, bright));
                                        }
                                    }
                                }
                                if let Some(pins) = final_obj.get("pins").and_then(|p| p.as_array()) {
                                    for p in pins {
                                        if let Some(id) = p.get("id").and_then(|x| x.as_str()) {
                                            let volt = p.get("voltage_v").and_then(|x| x.as_f64()).unwrap_or(0.0);
                                            let level = p.get("level").and_then(|x| x.as_str()).unwrap_or("unknown").to_string();
                                            s.pins.insert(id.to_string(), (volt, level));
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    // 兜底合成：当场景含交互件（如按键）导致 znet/1 跳过模拟求解、或部分数字引脚未被模拟网表覆盖时，
    // 直接依据固件真实的 pin_drives 驱动态合成引脚与对应网络电压，确保波形面板与画布探针显示真实 0V / io_v 电平。
    if !znet_ok || s.nodes.is_empty() {
        for el in &base_scene.elements {
            if el.component == "dc-source" {
                let v = el.params.get("voltage").copied().unwrap_or(io_v);
                if let Some(net) = el.pins.get("pos") {
                    s.nodes.entry(net.clone()).or_insert(v);
                }
                if let Some(net) = el.pins.get("neg") {
                    s.nodes.entry(net.clone()).or_insert(0.0);
                }
            } else if is_mcu_component(&el.component) {
                for (pin, net) in &el.pins {
                    if let Some(drv) = pin_drives.get(pin) {
                        let (v, lv) = match drv.as_str() {
                            "pushpull_high" | "opendrain_high" => (io_v, "high"),
                            "pushpull_low" | "opendrain_low" => (0.0, "low"),
                            _ => continue,
                        };
                        s.pins.entry(pin.clone()).or_insert((v, lv.to_string()));
                        s.nodes.insert(net.clone(), v);
                    }
                }
            }
        }
        for net in base_scene.nets.keys() {
            let up = net.to_ascii_uppercase();
            if up == "GND" {
                s.nodes.entry(net.clone()).or_insert(0.0);
            } else if up == "V33" || up == "3V3" {
                s.nodes.entry(net.clone()).or_insert(io_v);
            } else if up == "V5" || up == "5V" {
                s.nodes.entry(net.clone()).or_insert(5.0);
            } else if up == "V12" || up == "12V" {
                s.nodes.entry(net.clone()).or_insert(12.0);
            }
        }
    }
    s
}

fn escape_case_text(bytes: &[u8]) -> String {
    let raw = String::from_utf8_lossy(bytes);
    let mut out = String::with_capacity(raw.len() + 8);
    for ch in raw.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\r' => out.push_str("\\r"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {}
            c => out.push(c),
        }
    }
    out
}

fn parse_hex_u8(s: &str) -> Option<u8> {
    let t = s.trim();
    if let Some(h) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        u8::from_str_radix(h, 16).ok()
    } else {
        t.parse::<u8>().ok()
    }
}

/// 真实 SSD1306 128×64 I²C 控制器解码器（页/水平寻址 + 1024 字节 GDDRAM 显存）。
struct Ssd1306Decoder {
    gddram: [[u8; 128]; 8],
    display_on: bool,
    expect_ctrl: bool,
    data_mode: bool,
    col: usize,
    page: usize,
    col_start: usize,
    col_end: usize,
    page_start: usize,
    page_end: usize,
    cmd_pending: u8,
    cmd_args_left: u8,
    cmd_buf: [u8; 2],
}

impl Default for Ssd1306Decoder {
    fn default() -> Self {
        Self {
            gddram: [[0; 128]; 8],
            display_on: false,
            expect_ctrl: true,
            data_mode: false,
            col: 0,
            page: 0,
            col_start: 0,
            col_end: 127,
            page_start: 0,
            page_end: 7,
            cmd_pending: 0,
            cmd_args_left: 0,
            cmd_buf: [0; 2],
        }
    }
}

impl Ssd1306Decoder {
    /// 喂入一个真实 I²C 字节；若写入了 GDDRAM 像素返回 `true`。
    fn feed(&mut self, byte: u8, is_addr_byte: bool) -> bool {
        if is_addr_byte {
            self.expect_ctrl = true;
            return false;
        }
        if self.expect_ctrl {
            self.expect_ctrl = false;
            self.data_mode = (byte & 0x40) != 0;
            return false;
        }
        if self.data_mode {
            let p = self.page.min(7);
            let c = self.col.min(127);
            self.gddram[p][c] = byte;
            if self.col < self.col_end {
                self.col += 1;
            } else {
                self.col = self.col_start;
                if self.page < self.page_end {
                    self.page += 1;
                } else {
                    self.page = self.page_start;
                }
            }
            return true;
        }
        // 命令流解析
        if self.cmd_args_left > 0 {
            let idx = (2 - self.cmd_args_left) as usize;
            if idx < 2 {
                self.cmd_buf[idx] = byte;
            }
            self.cmd_args_left -= 1;
            if self.cmd_args_left == 0 {
                match self.cmd_pending {
                    0x21 => {
                        self.col_start = (self.cmd_buf[0] as usize).min(127);
                        self.col_end = (self.cmd_buf[1] as usize).min(127);
                        self.col = self.col_start;
                    }
                    0x22 => {
                        self.page_start = (self.cmd_buf[0] as usize).min(7);
                        self.page_end = (self.cmd_buf[1] as usize).min(7);
                        self.page = self.page_start;
                    }
                    _ => {}
                }
            }
            return false;
        }
        match byte {
            0xAE => self.display_on = false,
            0xAF => self.display_on = true,
            0x00..=0x0F => self.col = (self.col & 0xF0) | (byte as usize & 0x0F),
            0x10..=0x1F => self.col = (self.col & 0x0F) | ((byte as usize & 0x0F) << 4),
            0xB0..=0xB7 => self.page = (byte - 0xB0) as usize,
            0x21 | 0x22 => {
                self.cmd_pending = byte;
                self.cmd_args_left = 2;
            }
            0x20 | 0x81 | 0x8D | 0xA8 | 0xD3 | 0xD5 | 0xD9 | 0xDA | 0xDB => {
                self.cmd_pending = byte;
                self.cmd_args_left = 1;
            }
            _ => {}
        }
        false
    }

    /// 把 128×64 GDDRAM 显存转成 64 行 128 列点阵字符串（`#` = 亮，`.` = 灭）。
    fn to_rows(&self) -> Vec<String> {
        let mut rows = Vec::with_capacity(64);
        for y in 0..64usize {
            let page = y / 8;
            let bit = y % 8;
            let mut line = String::with_capacity(128);
            for x in 0..128usize {
                if (self.gddram[page][x] >> bit) & 1 != 0 {
                    line.push('#');
                } else {
                    line.push('.');
                }
            }
            rows.push(line);
        }
        rows
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::{AppContext as _, TestAppContext, VisualTestContext};

    fn i_type(imm: i32, rs1: u32, funct3: u32, rd: u32, opcode: u32) -> u32 {
        (((imm as u32) & 0xFFF) << 20) | (rs1 << 15) | (funct3 << 12) | (rd << 7) | opcode
    }
    fn s_type(imm: i32, rs2: u32, rs1: u32, funct3: u32, opcode: u32) -> u32 {
        let u = imm as u32;
        (((u >> 5) & 0x7F) << 25) | (rs2 << 20) | (rs1 << 15) | (funct3 << 12) | ((u & 0x1F) << 7) | opcode
    }
    fn b_type(imm: i32, rs2: u32, rs1: u32, funct3: u32) -> u32 {
        let u = imm as u32;
        (((u >> 12) & 1) << 31)
            | (((u >> 5) & 0x3F) << 25)
            | (rs2 << 20)
            | (rs1 << 15)
            | (funct3 << 12)
            | (((u >> 1) & 0xF) << 8)
            | (((u >> 11) & 1) << 7)
            | 0x63
    }
    fn li32(rd: u32, val: u32) -> [u32; 2] {
        let lo = (val & 0xFFF) as i32;
        let lo_signed = if lo >= 0x800 { lo - 0x1000 } else { lo };
        let hi = val.wrapping_sub(lo_signed as u32);
        [(hi & 0xFFFF_F000) | (rd << 7) | 0x37, i_type(lo_signed, rd, 0, rd, 0x13)]
    }
    fn make_rv32_elf(entry: u32, words: &[u32]) -> Vec<u8> {
        let mut payload = Vec::with_capacity(words.len() * 4);
        for &w in words {
            payload.extend_from_slice(&w.to_le_bytes());
        }
        let mut elf = vec![0u8; 52 + 32 + payload.len()];
        elf[0..4].copy_from_slice(b"\x7fELF");
        elf[4] = 1;
        elf[5] = 1;
        elf[6] = 1;
        elf[16..18].copy_from_slice(&2u16.to_le_bytes());
        elf[18..20].copy_from_slice(&243u16.to_le_bytes()); // EM_RISCV
        elf[20..24].copy_from_slice(&1u32.to_le_bytes());
        elf[24..28].copy_from_slice(&entry.to_le_bytes());
        elf[28..32].copy_from_slice(&52u32.to_le_bytes());
        elf[40..42].copy_from_slice(&52u16.to_le_bytes());
        elf[42..44].copy_from_slice(&32u16.to_le_bytes());
        elf[44..46].copy_from_slice(&1u16.to_le_bytes());
        let ph = 52;
        elf[ph..ph + 4].copy_from_slice(&1u32.to_le_bytes());
        elf[ph + 4..ph + 8].copy_from_slice(&84u32.to_le_bytes());
        elf[ph + 8..ph + 12].copy_from_slice(&entry.to_le_bytes());
        elf[ph + 12..ph + 16].copy_from_slice(&entry.to_le_bytes());
        elf[ph + 16..ph + 20].copy_from_slice(&(payload.len() as u32).to_le_bytes());
        elf[ph + 20..ph + 24].copy_from_slice(&(payload.len() as u32).to_le_bytes());
        elf[ph + 24..ph + 28].copy_from_slice(&5u32.to_le_bytes());
        elf[84..84 + payload.len()].copy_from_slice(&payload);
        elf
    }

    fn open_test_scene(cx: &mut TestAppContext, scene_path: PathBuf) -> (gpui_kit::Entity<Editor>, VisualTestContext) {
        cx.update(gpui_kit::init);
        let roots = PathBuf::from("..");
        let window = cx.update(|cx| {
            cx.open_window(Default::default(), move |window, cx| {
                cx.new(|cx| Editor::new(scene_path.clone(), roots.clone(), window, cx))
            })
            .expect("open headless window")
        });
        let mut vcx = VisualTestContext::from_window(window.into(), cx);
        let editor = window.root(&mut vcx).expect("root view");
        (editor, vcx)
    }

    #[gpui_kit::test]
    fn uart1_bidirectional_command_reaches_mcu_rx_fifo_and_echoes_response(cx: &mut TestAppContext) {
        let tmp = std::env::temp_dir().join(format!("zs-uart1-bidir-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        // Build ESP32-C3 RISC-V ELF that:
        // 1) Prints "BOOT\n" on UART0 TX
        // 2) Reads bytes from UART0 RX FIFO (polling UART_STATUS_REG 0x6000_001C & 0x3FF),
        //    echoes each byte back to UART0 TX FIFO (0x6000_0000), and when '\n' arrives,
        //    if first byte was 'U' prints "ACK:UNLOCK\n" else "ACK:STATUS\n", then EBREAK.
        let entry = 0x4200_0000u32;
        let [l_u0, a_u0] = li32(10, 0x6000_0000);
        let [l_gpio, a_gpio] = li32(11, 0x6000_4000);
        let words = vec![
            l_u0,
            a_u0,
            l_gpio,
            a_gpio,
            // Drive GPIO2 high -> low so GPIO trace is also tested
            i_type(4, 0, 0, 1, 0x13),
            s_type(0x24, 1, 11, 2, 0x23), // ENABLE_W1TS
            s_type(0x08, 1, 11, 2, 0x23), // OUT_W1TS
            // Print "BOOT\n"
            i_type(b'B' as i32, 0, 0, 2, 0x13), s_type(0, 2, 10, 2, 0x23),
            i_type(b'O' as i32, 0, 0, 2, 0x13), s_type(0, 2, 10, 2, 0x23),
            i_type(b'O' as i32, 0, 0, 2, 0x13), s_type(0, 2, 10, 2, 0x23),
            i_type(b'T' as i32, 0, 0, 2, 0x13), s_type(0, 2, 10, 2, 0x23),
            i_type(b'\n' as i32, 0, 0, 2, 0x13), s_type(0, 2, 10, 2, 0x23),
            // x3 = first byte (0 initially)
            i_type(0, 0, 0, 3, 0x13),
            // loop_rx: (idx 18)
            i_type(0x1C, 10, 2, 4, 0x03),  // lw x4, 0x1C(x10)
            i_type(0x3FF, 4, 7, 4, 0x13),  // andi x4, x4, 0x3FF
            b_type(-8, 0, 4, 0),           // beq x4, x0, -8 (wait RXFIFO_CNT > 0)
            i_type(0, 10, 4, 5, 0x03),     // lbu x5, 0(x10)
            b_type(8, 0, 3, 1),            // bne x3, x0, +8
            i_type(0, 5, 0, 3, 0x13),      // addi x3, x5, 0 (capture first char)
            s_type(0, 5, 10, 2, 0x23),     // sw x5, 0(x10) (echo byte)
            i_type(b'\n' as i32, 0, 0, 6, 0x13),
            b_type(-32, 6, 5, 1),          // bne x5, x6, loop_rx
            // Print "ACK:"
            i_type(b'A' as i32, 0, 0, 2, 0x13), s_type(0, 2, 10, 2, 0x23),
            i_type(b'C' as i32, 0, 0, 2, 0x13), s_type(0, 2, 10, 2, 0x23),
            i_type(b'K' as i32, 0, 0, 2, 0x13), s_type(0, 2, 10, 2, 0x23),
            i_type(b':' as i32, 0, 0, 2, 0x13), s_type(0, 2, 10, 2, 0x23),
            i_type(b'U' as i32, 0, 0, 7, 0x13),
            b_type(16, 7, 3, 1),           // bne x3, 'U', +16 (to print 'S')
            i_type(b'U' as i32, 0, 0, 2, 0x13), s_type(0, 2, 10, 2, 0x23),
            b_type(12, 0, 0, 0),           // beq x0, x0, +12 (to '\n')
            i_type(b'S' as i32, 0, 0, 2, 0x13), s_type(0, 2, 10, 2, 0x23),
            i_type(b'\n' as i32, 0, 0, 2, 0x13), s_type(0, 2, 10, 2, 0x23),
            0x0010_0073,                   // EBREAK
        ];
        let elf = make_rv32_elf(entry, &words);
        let fw_path = tmp.join("uart_echo_c3.elf");
        std::fs::write(&fw_path, &elf).unwrap();

        let scene_json = serde_json::json!({
            "format": "zsch/1",
            "sheet": { "w": 800, "h": 600, "grid": 20 },
            "elements": [
                {
                    "id": "U1",
                    "component": "mcu.esp32c3",
                    "symbol": "mcu.box",
                    "x": 200,
                    "y": 200,
                    "pins": { "GPIO2": "LED", "GPIO20": "UART0_RX", "GPIO21": "UART0_TX", "GND": "GND", "3V3": "V33" },
                    "firmware": fw_path.to_string_lossy()
                },
                {
                    "id": "UART1",
                    "component": "uart-sim",
                    "symbol": "instrument.uart_sim",
                    "x": 500,
                    "y": 200,
                    "pins": { "tx": "UART0_RX", "rx": "UART0_TX", "vcc": "V33", "gnd": "GND" }
                }
            ],
            "nets": {
                "UART0_TX": ["U1.GPIO21", "UART1.rx"],
                "UART0_RX": ["U1.GPIO20", "UART1.tx"],
                "LED": ["U1.GPIO2"]
            }
        });
        let scene_path = tmp.join("scene.zsch.json");
        std::fs::write(&scene_path, serde_json::to_string_pretty(&scene_json).unwrap()).unwrap();

        let (editor, mut vcx) = open_test_scene(cx, scene_path);
        editor.update(&mut vcx, |ed, cx| {
            ed.sim_duration_ms = 20;
            ed.send_uart_command("UART1", "UNLOCK", cx);
        });

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            vcx.background_executor.advance_clock(std::time::Duration::from_millis(60));
            vcx.run_until_parked();
            let done = editor.read_with(&vcx, |ed, _| !ed.sim_running);
            if done || std::time::Instant::now() > deadline {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }

        editor.read_with(&vcx, |ed, _| {
            assert!(!ed.sim_running, "simulation should complete");
            assert!(
                ed.devices.sim_stdin.lock().unwrap().is_none(),
                "sim_stdin must be cleared on completion"
            );
            let joined = ed.devices.uart_terminal_lines.join("\n");
            assert!(joined.contains("[UART1 -> UART0] UNLOCK"), "tx missing: {joined}");
            assert!(joined.contains("BOOT"), "boot line missing: {joined}");
            assert!(joined.contains("UNLOCK"), "echo missing: {joined}");
            assert!(joined.contains("ACK:U"), "ACK response missing: {joined}");
            assert!(ed.runtime.instances.get("UART1").is_some_and(|i| !i.terminal_lines.is_empty()));
        });

        // Second command: STATUS
        editor.update(&mut vcx, |ed, cx| {
            ed.send_uart_command("UART1", "STATUS", cx);
        });
        let deadline2 = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            vcx.background_executor.advance_clock(std::time::Duration::from_millis(60));
            vcx.run_until_parked();
            let done = editor.read_with(&vcx, |ed, _| !ed.sim_running);
            if done || std::time::Instant::now() > deadline2 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        editor.read_with(&vcx, |ed, _| {
            let joined = ed.devices.uart_terminal_lines.join("\n");
            assert!(joined.contains("ACK:S"), "STATUS response missing: {joined}");
        });

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[gpui_kit::test]
    fn rs485_can_i2c_spi_proto_linkage_and_ch32v307_riscv_exec(cx: &mut TestAppContext) {
        let tmp = std::env::temp_dir().join(format!("zs-proto-ch32-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        // Build CH32V307 RISC-V ELF: toggle PA5 high and print "CH32\n" to USART1 (0x4001_3800)
        let entry = 0x0800_0000u32;
        let [l_pa, a_pa] = li32(10, 0x4001_0800);
        let [l_u1, a_u1] = li32(11, 0x4001_3800);
        let words = vec![
            l_pa,
            a_pa,
            i_type(0x20, 0, 0, 1, 0x13),
            s_type(0x10, 1, 10, 2, 0x23), // BSHR PA5=1
            l_u1,
            a_u1,
            i_type(b'C' as i32, 0, 0, 2, 0x13), s_type(0x04, 2, 11, 2, 0x23),
            i_type(b'H' as i32, 0, 0, 2, 0x13), s_type(0x04, 2, 11, 2, 0x23),
            i_type(b'3' as i32, 0, 0, 2, 0x13), s_type(0x04, 2, 11, 2, 0x23),
            i_type(b'2' as i32, 0, 0, 2, 0x13), s_type(0x04, 2, 11, 2, 0x23),
            i_type(b'\n' as i32, 0, 0, 2, 0x13), s_type(0x04, 2, 11, 2, 0x23),
            0x0010_0073, // EBREAK
        ];
        let elf = make_rv32_elf(entry, &words);
        let fw_path = tmp.join("ch32.elf");
        std::fs::write(&fw_path, &elf).unwrap();

        let scene_json = serde_json::json!({
            "format": "zsch/1",
            "sheet": { "w": 800, "h": 600, "grid": 20 },
            "elements": [
                {
                    "id": "U1",
                    "component": "mcu.ch32v307vct6",
                    "symbol": "mcu.box",
                    "x": 200,
                    "y": 200,
                    "pins": { "PA5": "LED", "PA9": "UART_TX", "PA10": "UART_RX", "GND": "GND", "VDD": "V33" },
                    "firmware": fw_path.to_string_lossy()
                },
                { "id": "UART1", "component": "uart-sim", "symbol": "instrument.uart_sim", "x": 400, "y": 100, "pins": { "tx": "UART_RX", "rx": "UART_TX" } },
                { "id": "RS1", "component": "rs485-sim", "symbol": "instrument.rs485_sim", "x": 400, "y": 200, "pins": { "a": "RS_A", "b": "RS_B" } },
                { "id": "CAN1", "component": "can-sim", "symbol": "instrument.can_sim", "x": 400, "y": 300, "pins": { "canh": "CAN_H", "canl": "CAN_L" } },
                { "id": "I2C1", "component": "i2c-analyzer", "symbol": "instrument.i2c_analyzer", "x": 400, "y": 400, "pins": { "scl": "I2C_SCL", "sda": "I2C_SDA" } },
                { "id": "SPI1", "component": "spi-analyzer", "symbol": "instrument.spi_analyzer", "x": 400, "y": 500, "pins": { "sck": "SPI_SCK", "mosi": "SPI_MOSI", "miso": "SPI_MISO", "cs": "SPI_CS" } }
            ],
            "nets": {
                "LED": ["U1.PA5"],
                "UART_TX": ["U1.PA9", "UART1.rx"],
                "UART_RX": ["U1.PA10", "UART1.tx"]
            }
        });
        let scene_path = tmp.join("scene.zsch.json");
        std::fs::write(&scene_path, serde_json::to_string_pretty(&scene_json).unwrap()).unwrap();

        let (editor, mut vcx) = open_test_scene(cx, scene_path);

        // 1. Test RS-485 / CAN / I2C / SPI protocol frame linkage & decoding
        editor.update(&mut vcx, |ed, cx| {
            ed.send_proto_frame("RS485", "01 03 00 00 00 02 C4 0B", cx);
            ed.send_proto_frame("CAN", "ID:0x123 [11 22 33 44]", cx);
            ed.send_proto_frame("I2C", "0x3C 0xAF", cx);
            ed.send_proto_frame("SPI", "0x9F 0x00", cx);
        });
        editor.read_with(&vcx, |ed, _| {
            assert_eq!(ed.devices.decoded_bus_frames["RS1"][0].summary, "Modbus Addr=01 FC=03 CRC=OK");
            assert_eq!(ed.devices.decoded_bus_frames["CAN1"][0].summary, "ID:0x123 DLC=4 [11 22 33 44]");
            assert_eq!(ed.devices.decoded_bus_frames["I2C1"][0].summary, "ADDR 0x3C W [AF] ACK");
            assert_eq!(ed.devices.decoded_bus_frames["SPI1"][0].summary, "CS0 TX:[9F 00] RX:[]");
        });

        // 2. Run CH32V307 RISC-V firmware through Editor::run_mcu_firmware
        editor.update(&mut vcx, |ed, cx| {
            ed.sim_duration_ms = 20;
            ed.run_mcu_firmware(0, cx);
        });
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            vcx.background_executor.advance_clock(std::time::Duration::from_millis(60));
            vcx.run_until_parked();
            let done = editor.read_with(&vcx, |ed, _| !ed.sim_running);
            if done || std::time::Instant::now() > deadline {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        editor.read_with(&vcx, |ed, _| {
            assert!(!ed.sim_running);
            let uart = ed.devices.uart_terminal_lines.join("\n");
            assert!(uart.contains("CH32"), "CH32V307 UART output missing: {uart}");
            let led_edges = ed.trace.digital.get("LED").expect("LED digital edges");
            assert!(led_edges.iter().any(|&(_, h)| h), "PA5 high edge missing");
        });

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
