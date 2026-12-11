//! MCU 固件上传（.hex / .bin / .elf）与真实 `zs` 指令仿真联动。
//!
//! 严格纪律：点击「运行仿真」绝不复用旧场景的预烘焙轨迹——
//! 画布上的每一帧电压、电流、LED 亮度与 OLED 表面状态，全部来自当前固件在 `zs` 里的真实执行事件。

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use crate::model::mcu_catalog::{is_mcu_component, mcu_spec_for};
use crate::model::trace::{CircuitTrace, Sample, SurfaceState};
use crate::prelude::*;

impl Editor {
    /// 切换选中 MCU 的芯片型号（同步调整场景 `io_v`）。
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
        self.sim_running = false;
        self.sim_progress = None;
        self.status = "已停止仿真".into();
        cx.notify();
    }

    /// 真实执行选中 MCU 上加载的 `.hex`/`.bin`/`.elf` 固件，并把真实 trace 事件驱动到电路求解与外设表面。
    pub(crate) fn run_mcu_firmware(&mut self, idx: usize, cx: &mut Context<Self>) {
        if self.sim_running {
            return;
        }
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
        let spec = mcu_spec_for(&el.component);
        let zs_model = spec.map(|s| s.zs_model).unwrap_or("st.stm32f103c8t6");
        let clock_hz = spec.map(|s| s.clock_hz).unwrap_or(16_000_000);
        let io_v = self.scene.io_v.unwrap_or_else(|| spec.map(|s| s.io_v).unwrap_or(3.3));
        let zs_bin = self.find_zs_binary();

        let tmp = std::env::temp_dir().join("zs-gui-sim");
        let _ = std::fs::create_dir_all(&tmp);
        let trace_file = tmp.join("run.trace.jsonl");
        let _ = std::fs::remove_file(&trace_file);
        let znet_path = tmp.join("circuit.znet.json");
        let znet_ok = match crate::model::znet::export_znet_json(&self.scene, &self.lib, io_v) {
            Ok(j) => std::fs::write(&znet_path, &j).is_ok(),
            Err(_) => false,
        };

        let dur_ms = self.sim_duration_ms.max(1);
        let dur_us = dur_ms * 1000;
        let dur_label = if dur_ms >= 1000 && dur_ms % 1000 == 0 {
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
            "schema_version: \"1.0\"\ncase:\n  id: \"gui.mcu.run\"\n  class: \"boot\"\nfirmware:\n  image: \"{}\"\ncircuit:\n  netlist: \"circuit.net.yaml\"\n  config:\n    mcu:\n      model: \"{}\"\n      clock_hz: {}\n    circuit:\n      supply: {{ vcc: {}, ground_net: \"GND\" }}\n      capabilities:\n        trace.output:\n          provider: \"headless\"\n          path: \"{}\"\n          format: \"jsonl\"\nrun:\n  virtual_time_limit: \"{}ms\"\n  seed: 1\nexpect:\n  assert: \"assert.zs.yaml\"\n",
            fw_path.display(),
            zs_model,
            clock_hz,
            io_v,
            trace_file.display(),
            dur_ms,
        );
        let _ = std::fs::write(&case_path, case_yaml);

        // 先提示用户正在按目标时长仿真，放到后台线程执行并实时上报进度，支持随时点击「停止」
        let running_msg = format!("正在仿真 {fw_name} ({dur_label})...");
        let cancel = Arc::new(AtomicBool::new(false));
        let done_us_atom = Arc::new(AtomicU64::new(0));
        let insns_atom = Arc::new(AtomicU64::new(0));
        let finished_atom = Arc::new(AtomicBool::new(false));
        let result_slot: Arc<Mutex<Option<(Option<String>, Option<String>, u64)>>> = Arc::new(Mutex::new(None));

        self.sim_running = true;
        self.sim_progress = Some((0, dur_us, 0));
        self.sim_cancel = Some(cancel.clone());
        self.firmware_summaries.insert(el_id.clone(), running_msg.clone());
        self.status = running_msg;
        self.playing = false;
        cx.notify();

        let zs_model_owned = zs_model.to_string();
        let trace_file_bg = trace_file.clone();
        let cancel_bg = cancel.clone();
        let done_bg = done_us_atom.clone();
        let insns_bg = insns_atom.clone();
        let finished_bg = finished_atom.clone();
        let result_bg = result_slot.clone();

        std::thread::spawn(move || {
            let mut summary: Option<String> = None;
            let mut last_err: Option<String> = None;
            let mut virtual_us_end: u64 = 0;

            let mut cmd = Command::new(&zs_bin);
            cmd.env("ZS_PROGRESS", "1")
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());

            let is_stm32 = zs_model_owned.contains("stm32");
            if is_stm32 {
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
            } else {
                cmd.args(["test", &case_path.to_string_lossy(), "--trace-dir", &tmp.to_string_lossy(), "--json"]);
            }

            match cmd.spawn() {
                Ok(mut child) => {
                    let stderr = child.stderr.take();
                    let stdout = child.stdout.take();
                    let done_r = done_bg.clone();
                    let insns_r = insns_bg.clone();
                    let err_lines: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
                    let err_lines_r = err_lines.clone();
                    let stderr_handle = std::thread::spawn(move || {
                        if let Some(se) = stderr {
                            for line in BufReader::new(se).lines().map_while(Result::ok) {
                                if let Some(rest) = line.strip_prefix("ZS_PROG ") {
                                    let mut it = rest.split_whitespace();
                                    if let (Some(u), Some(_lim), Some(ins)) = (it.next(), it.next(), it.next()) {
                                        if let Ok(v) = u.parse::<u64>() {
                                            done_r.store(v, Ordering::Relaxed);
                                        }
                                        if let Ok(v) = ins.parse::<u64>() {
                                            insns_r.store(v, Ordering::Relaxed);
                                        }
                                    }
                                } else if !line.trim().is_empty() {
                                    if let Ok(mut g) = err_lines_r.lock() {
                                        g.push(line);
                                    }
                                }
                            }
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
                            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(30)),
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

        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(std::time::Duration::from_millis(80)).await;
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
                        ed.sim_running = false;
                        ed.sim_progress = None;
                        ed.sim_cancel = None;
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
                    ed.sim_running = false;
                    ed.sim_progress = None;
                    ed.sim_cancel = None;
                    let zs_bin = ed.find_zs_binary();
                    // 从真实执行产出的 `run.trace.jsonl` 重建画布轨迹（绝不复用旧场景的假帧）
                    let real_samples = ed.build_samples_from_real_trace(&zs_bin, &trace_file, io_v, virtual_us_end, znet_ok);
                    ed.trace = CircuitTrace {
                        samples: real_samples,
                        path: trace_file.to_string_lossy().to_string(),
                    };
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
                    if ed.trace.samples.len() > 1 {
                        ed.sample_idx = 0;
                        ed.toggle_play(cx);
                        return;
                    }
                    cx.notify();
                });
                break;
            }
        })
        .detach();
    }

    /// 把 `zs` 产出的真实事件流（`gpio` / `i2c` / `run_stop`）逐事件转成真实电路求解快照与外设表面。
    fn build_samples_from_real_trace(
        &self,
        zs_bin: &Path,
        trace_file: &Path,
        io_v: f64,
        virtual_us_end: u64,
        znet_ok: bool,
    ) -> Vec<Sample> {
        let text = std::fs::read_to_string(trace_file).unwrap_or_default();
        let mut pin_drives: BTreeMap<String, String> = BTreeMap::new();
        let mut i2c_bytes: Vec<String> = Vec::new();
        let mut samples: Vec<Sample> = Vec::new();

        // 找场景中声明的显示屏元件 id（支持 SSD1306 I²C / SPI 与 ST7789 SPI）
        let oled_id = self
            .scene
            .elements
            .iter()
            .find(|e| e.component.starts_with("ssd1306") || e.component.starts_with("st7789"))
            .map(|e| e.id.clone());

        // 初始帧 t=0（上电复位态：全部引脚默认高阻，OLED 关屏）
        samples.push(self.solve_snapshot(zs_bin, 0, &pin_drives, &i2c_bytes, oled_id.as_deref(), io_v, znet_ok));

        for line in text.lines() {
            let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else { continue };
            let kind = v.get("kind").and_then(|x| x.as_str()).unwrap_or("");
            let t_us = v.get("t_us").and_then(|x| x.as_u64()).unwrap_or(0);
            match kind {
                "gpio" => {
                    let port = v.get("port").and_then(|x| x.as_str()).unwrap_or("");
                    let pin_num = v.get("pin").and_then(|x| x.as_u64());
                    let pin_name = match (port, pin_num) {
                        (p, Some(n)) if !p.is_empty() => format!("P{p}{n}"),
                        _ => v.get("pin").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                    };
                    let level = v.get("level").and_then(|x| x.as_str()).unwrap_or("low");
                    if !pin_name.is_empty() {
                        let drv = if level == "high" { "pushpull_high" } else { "pushpull_low" };
                        pin_drives.insert(pin_name, drv.to_string());
                        samples.push(self.solve_snapshot(zs_bin, t_us, &pin_drives, &i2c_bytes, oled_id.as_deref(), io_v, znet_ok));
                    }
                }
                "i2c" => {
                    let addr = v.get("addr").and_then(|x| x.as_str()).unwrap_or("0x3C");
                    let byte = v.get("byte").and_then(|x| x.as_str()).unwrap_or("0x00");
                    i2c_bytes.push(format!("{addr}:{byte}"));
                    samples.push(self.solve_snapshot(zs_bin, t_us, &pin_drives, &i2c_bytes, oled_id.as_deref(), io_v, znet_ok));
                }
                _ => {}
            }
        }

        // 始终在末态时刻 virtual_us_end 补一帧稳态快照，确保时间轴完整覆盖实际仿真结束时刻
        if virtual_us_end > samples.last().map(|s| s.t_us).unwrap_or(0) {
            samples.push(self.solve_snapshot(
                zs_bin,
                virtual_us_end,
                &pin_drives,
                &i2c_bytes,
                oled_id.as_deref(),
                io_v,
                znet_ok,
            ));
        }
        samples
    }

    fn solve_snapshot(
        &self,
        zs_bin: &Path,
        t_us: u64,
        pin_drives: &BTreeMap<String, String>,
        i2c_bytes: &[String],
        oled_id: Option<&str>,
        io_v: f64,
        znet_ok: bool,
    ) -> Sample {
        let mut s = Sample { t_us, ..Default::default() };
        if znet_ok {
            let mut scene = self.scene.clone();
            for el in &mut scene.elements {
                if is_mcu_component(&el.component) {
                    el.pin_drives.clear();
                    for (k, v) in pin_drives {
                        el.pin_drives.insert(k.clone(), v.clone());
                    }
                }
            }
            let tmp = std::env::temp_dir().join("zs-gui-sim/step.znet.json");
            if let Ok(json) = crate::model::znet::export_znet_json(&scene, &self.lib, io_v) {
                if std::fs::write(&tmp, json).is_ok() {
                    if let Ok(out) = Command::new(zs_bin)
                        .args(["net", &tmp.to_string_lossy(), "--json"])
                        .output()
                    {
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
        // OLED 表面：严格按真实收到的 I²C 字节驱动，没有 I²C 写入就保持关屏
        if let Some(oid) = oled_id {
            if i2c_bytes.is_empty() {
                s.surfaces.insert(
                    oid.to_string(),
                    SurfaceState::Framebuffer {
                        width: 128,
                        height: 64,
                        power_on: false,
                        text: None,
                        rows: Vec::new(),
                    },
                );
            } else {
                let last = i2c_bytes.last().cloned().unwrap_or_default();
                s.surfaces.insert(
                    oid.to_string(),
                    SurfaceState::Framebuffer {
                        width: 128,
                        height: 64,
                        power_on: true,
                        text: Some(format!("I2C {}\n{}", i2c_bytes.len(), last)),
                        rows: Vec::new(),
                    },
                );
            }
        }
        s
    }
}
