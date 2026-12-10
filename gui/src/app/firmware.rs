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
                    ed.firmware_summary = None;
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
    /// 1. 导出当前原理图为 `znet/1`；
    /// 2. 优先调用 `zs cosim` 做固件×电路联合仿真；若该架构未接 cosim，回退到 `zs run` + `zs net`；
    /// 3. 将求解结果回填到画布实时快照并汇报执行指令数与虚拟时间。
    pub(crate) fn run_mcu_firmware(&mut self, idx: usize, cx: &mut Context<Self>) {
        let Some(el) = self.scene.elements.get(idx).cloned() else { return };
        if !is_mcu_component(&el.component) {
            return;
        }
        let Some(raw_fw) = el.firmware.as_deref().filter(|s| !s.is_empty()) else {
            self.status = "请先上传固件文件（.hex / .bin / .elf）".into();
            cx.notify();
            return;
        };
        let fw_path = self.resolve_firmware_path(raw_fw);
        if !fw_path.is_file() {
            self.status = format!("找不到固件文件：{}", fw_path.display());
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
        let znet_json = match crate::model::znet::export_znet_json(&self.scene, &self.lib, io_v) {
            Ok(j) => j,
            Err(e) => {
                self.status = format!("写出仿真网表失败：{e}");
                cx.notify();
                return;
            }
        };
        if let Err(e) = std::fs::write(&znet_path, &znet_json) {
            self.status = format!("写出仿真网表失败：{e}");
            cx.notify();
            return;
        }

        // 先构造临时 case.yaml 尝试 `zs cosim` 联合仿真
        let case_path = tmp.join("case.yaml");
        let dummy_net = tmp.join("circuit.net.yaml");
        let _ = std::fs::write(&dummy_net, "project: \"gui-run\"\nnets: []\nelements: []\n");
        let case_yaml = format!(
            "schema_version: \"1.0\"\ncase:\n  id: \"gui.mcu.run\"\n  class: \"boot\"\nfirmware:\n  image: \"{}\"\ncircuit:\n  netlist: \"circuit.net.yaml\"\n  config:\n    mcu:\n      model: \"{}\"\n      clock_hz: {}\n    circuit:\n      supply: {{ vcc: {}, ground_net: \"GND\" }}\nrun:\n  virtual_time_limit: \"5ms\"\n  seed: 1\nexpect:\n  assert: \"circuit.net.yaml\"\n",
            fw_path.display(),
            zs_model,
            clock_hz,
            io_v,
        );
        let _ = std::fs::write(&case_path, case_yaml);

        let mut summary_parts: Vec<String> = Vec::new();
        let mut ran_fw = false;

        if let Ok(out) = Command::new(&zs_bin)
            .args(["cosim", &case_path.to_string_lossy(), "--netlist", &znet_path.to_string_lossy(), "--json"])
            .output()
        {
            if out.status.success() {
                if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&out.stdout) {
                    let insns = v.get("instructions").and_then(|x| x.as_u64()).unwrap_or(0);
                    let us = v.get("virtual_us").and_then(|x| x.as_u64()).unwrap_or(0);
                    let solves = v.get("solves").and_then(|x| x.as_u64()).unwrap_or(0);
                    summary_parts.push(format!("{insns} 条指令 · {us} µs · 求解 {solves} 次"));
                    ran_fw = true;
                }
            }
        }

        // 若 `zs cosim` 不支持该型号，尝试 `zs run` 跑纯指令执行
        if !ran_fw {
            if let Ok(out) = Command::new(&zs_bin)
                .args(["run", &fw_path.to_string_lossy(), "--json"])
                .output()
            {
                if out.status.success() {
                    if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&out.stdout) {
                        let insns = v.get("instructions").and_then(|x| x.as_u64()).unwrap_or(0);
                        let us = v.get("virtual_us").and_then(|x| x.as_u64()).unwrap_or(0);
                        summary_parts.push(format!("{insns} 条指令 · {us} µs"));
                        ran_fw = true;
                    }
                }
            }
        }

        // 同时用 `zs net` 求解当前电路工作点，把实时电压/电流/LED 亮度回填画布
        let net_ok = self.solve_net_into_trace(&zs_bin, &znet_path);
        let fw_name = Path::new(&fw_path)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(raw_fw);

        if ran_fw {
            let msg = format!("{fw_name}: {}", summary_parts.join(" · "));
            self.firmware_summary = Some(msg.clone());
            self.status = format!("固件仿真完成：{msg}");
        } else if net_ok {
            let msg = format!("{fw_name}: 电路已求解（该架构离线联合仿真待接）");
            self.firmware_summary = Some(msg.clone());
            self.status = msg;
        } else {
            self.status = format!("运行固件失败：请确认 {fw_name} 格式正确（.hex/.bin/.elf）");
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
            nodes: Default::default(),
            elems: Default::default(),
            pins: Default::default(),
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
