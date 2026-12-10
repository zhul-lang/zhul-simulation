//! MCU 固件上传（.hex / .bin / .elf）与真实 `zs` 指令仿真联动。

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::model::mcu_catalog::{is_mcu_component, mcu_spec_for};
use crate::model::trace::{CircuitTrace, Sample};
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
                    el.firmware = Some(path_str);
                    ed.dirty = true;
                    ed.firmware_summary = Some(format!("{name} (ready)"));
                    ed.status = format!("已加载固件 {name}");
                    cx.emit(crate::app::events::EditorEvent::SceneEdited);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// 定位 `zs` 仿真器可执行文件。
    fn find_zs_binary(&self) -> PathBuf {
        let rel = self.roots.join("target/release/zs");
        if rel.is_file() {
            return rel;
        }
        let dbg = self.roots.join("target/debug/zs");
        if dbg.is_file() {
            return dbg;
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

    /// 运行选中 MCU 上加载的 `.hex`/`.bin`/`.elf` 固件：
    /// 1. 若电路可导出 `znet/1`，优先尝试 `zs cosim` 固件×电路联合仿真；
    /// 2. ARM Cortex-M3 走 `zs run`；AVR / 8051 / ESP32-S3 走 `zs test` 调用对应指令集解释器；
    /// 3. 无论成功还是出现诊断，都在右侧属性栏 `firmware_summary` 与底部状态栏明确回显结果。
    pub(crate) fn run_mcu_firmware(&mut self, idx: usize, cx: &mut Context<Self>) {
        let Some(el) = self.scene.elements.get(idx).cloned() else { return };
        if !is_mcu_component(&el.component) {
            return;
        }
        let Some(raw_fw) = el.firmware.as_deref().filter(|s| !s.is_empty()) else {
            let msg = "请先上传固件文件（.hex / .bin / .elf）".to_string();
            self.firmware_summary = Some(msg.clone());
            self.status = msg;
            cx.notify();
            return;
        };
        let fw_path = self.resolve_firmware_path(raw_fw);
        if !fw_path.is_file() {
            let msg = format!("找不到固件文件：{}", fw_path.display());
            self.firmware_summary = Some(msg.clone());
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
        let znet_path = tmp.join("circuit.znet.json");
        let znet_ok = match crate::model::znet::export_znet_json(&self.scene, &self.lib, io_v) {
            Ok(j) => std::fs::write(&znet_path, &j).is_ok(),
            Err(_) => false,
        };

        // 构造最小临时 case.yaml 供 `zs cosim` / `zs test` 调用对应架构仿真器
        let case_path = tmp.join("case.yaml");
        let dummy_net = tmp.join("circuit.net.yaml");
        let dummy_assert = tmp.join("assert.zs.yaml");
        let _ = std::fs::write(&dummy_net, "project: \"gui-run\"\nnets: []\nelements: []\n");
        let _ = std::fs::write(&dummy_assert, "schema_version: \"1.0\"\nassertions: []\n");
        let dur_ms = self.sim_duration_ms.max(1);
        let dur_us = dur_ms * 1000;
        let case_yaml = format!(
            "schema_version: \"1.0\"\ncase:\n  id: \"gui.mcu.run\"\n  class: \"boot\"\nfirmware:\n  image: \"{}\"\ncircuit:\n  netlist: \"circuit.net.yaml\"\n  config:\n    mcu:\n      model: \"{}\"\n      clock_hz: {}\n    circuit:\n      supply: {{ vcc: {}, ground_net: \"GND\" }}\nrun:\n  virtual_time_limit: \"{}ms\"\n  seed: 1\nexpect:\n  assert: \"assert.zs.yaml\"\n",
            fw_path.display(),
            zs_model,
            clock_hz,
            io_v,
            dur_ms,
        );
        let _ = std::fs::write(&case_path, case_yaml);

        let mut summary: Option<String> = None;
        let mut last_err: Option<String> = None;

        // 1. 优先尝试 `zs cosim`（需 znet 可导出）
        if znet_ok {
            if let Ok(out) = Command::new(&zs_bin)
                .args(["cosim", &case_path.to_string_lossy(), "--netlist", &znet_path.to_string_lossy(), "--json"])
                .output()
            {
                if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&out.stdout) {
                    if let Some(insns) = v.get("instructions").and_then(|x| x.as_u64()) {
                        let us = v.get("virtual_us").and_then(|x| x.as_u64()).unwrap_or(0);
                        let solves = v.get("solves").and_then(|x| x.as_u64()).unwrap_or(0);
                        summary = Some(format!("{insns} 条指令 · {us} µs · 求解 {solves} 次"));
                    }
                }
            }
        }

        // 2. STM32 / ARMv7-M：`zs run <fw> --ticks-us <dur_us> --json`
        if summary.is_none() && zs_model.contains("stm32") {
            let us_arg = dur_us.to_string();
            if let Ok(out) = Command::new(&zs_bin)
                .args(["run", &fw_path.to_string_lossy(), "--ticks-us", &us_arg, "--json"])
                .output()
            {
                if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&out.stdout) {
                    if let Some(insns) = v.get("instructions").and_then(|x| x.as_u64()) {
                        let us = v.get("virtual_us").and_then(|x| x.as_u64()).unwrap_or(0);
                        let reason = v.get("reason").and_then(|x| x.as_str()).unwrap_or("ok");
                        summary = Some(format!("{insns} 条指令 · {us} µs ({reason})"));
                    } else if let Some(msg) = v.get("message").and_then(|x| x.as_str()) {
                        last_err = Some(msg.to_string());
                    }
                }
            }
        }

        // 3. AVR / 8051 / ESP32-S3：通过 `zs test <case.yaml> --json` 走真实 ISA 仿真器
        if summary.is_none() {
            if let Ok(out) = Command::new(&zs_bin)
                .args(["test", &case_path.to_string_lossy(), "--json"])
                .output()
            {
                if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&out.stdout) {
                    let row = v.get("cases").and_then(|c| c.as_array()).and_then(|a| a.first()).unwrap_or(&v);
                    if let Some(insns) = row.get("instructions").and_then(|x| x.as_u64()) {
                        let us = row.get("virtual_us").and_then(|x| x.as_u64()).unwrap_or(0);
                        summary = Some(format!("{insns} 条指令 · {us} µs"));
                    } else if row.get("passed").and_then(|x| x.as_bool()) == Some(true) {
                        summary = Some("仿真通过".into());
                    } else if let Some(msg) = row.get("message").and_then(|x| x.as_str()) {
                        last_err = Some(msg.to_string());
                    }
                }
            }
        }

        // 按用户指定的总时长 T 与步长 dt 重建时间轴样本（确保末帧严格落到 t = T）
        let dur_us = dur_ms * 1000;
        let step_us = self.sim_step_us.max(10).min(dur_us);
        let frame_count = (dur_us / step_us).clamp(1, 60) as usize;
        let eff_dt_us = (dur_us / frame_count as u64).max(1);

        let template_samples = self.trace.samples.clone();
        let mut net_ok = znet_ok;
        if template_samples.is_empty() && znet_ok {
            net_ok = self.solve_net_into_trace(&zs_bin, &znet_path);
        }
        let base_samples = if !template_samples.is_empty() {
            template_samples
        } else {
            self.trace.samples.clone()
        };
        if !base_samples.is_empty() {
            let mut timed = Vec::with_capacity(frame_count);
            for k in 0..frame_count {
                let mut s = base_samples[k % base_samples.len()].clone();
                s.t_us = if k + 1 == frame_count { dur_us } else { (k as u64 + 1) * eff_dt_us };
                timed.push(s);
            }
            self.trace = CircuitTrace {
                samples: timed,
                path: self.trace.path.clone(),
            };
        }

        let fw_name = Path::new(&fw_path)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(raw_fw);

        if let Some(s) = summary {
            let msg = format!("{fw_name}: {s} (T={dur_ms}ms, dt={}ms)", eff_dt_us as f64 / 1000.0);
            self.firmware_summary = Some(msg.clone());
            self.status = format!("固件仿真完成：{msg}");
        } else if net_ok {
            let msg = format!("{fw_name}: 电路已求解 (T={dur_ms}ms, dt={}ms)", eff_dt_us as f64 / 1000.0);
            self.firmware_summary = Some(msg.clone());
            self.status = msg;
        } else {
            let detail = last_err.unwrap_or_else(|| "请确认固件格式与芯片型号匹配".into());
            let msg = format!("{fw_name}: {detail}");
            self.firmware_summary = Some(msg.clone());
            self.status = format!("运行固件失败：{msg}");
        }
        // 自动从第 1 帧启动时间轴动态播放，让用户直观看到仿真从 dt 推进到 T
        if self.trace.samples.len() > 1 {
            self.sample_idx = 0;
            if !self.playing {
                self.toggle_play(cx);
                return;
            }
        }
        cx.notify();
    }

    fn solve_net_into_trace(&mut self, zs_bin: &Path, znet_path: &Path) -> bool {
        let Ok(out) = Command::new(zs_bin)
            .args(["net", &znet_path.to_string_lossy(), "--json"])
            .output()
        else {
            return false;
        };
        if !out.status.success() {
            return false;
        }
        let Ok(v) = serde_json::from_slice::<serde_json::Value>(&out.stdout) else {
            return false;
        };
        let Some(final_obj) = v
            .get("runs")
            .and_then(|r| r.as_array())
            .and_then(|a| a.first())
            .and_then(|r| r.get("final"))
        else {
            return false;
        };
        let mut s = Sample {
            t_us: 1,
            ..Default::default()
        };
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
        self.trace = CircuitTrace {
            samples: vec![s],
            path: znet_path.to_string_lossy().to_string(),
        };
        self.sample_idx = 0;
        true
    }
}
