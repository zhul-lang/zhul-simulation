//! 仿真联动与 ERC：快照/元件电气量/播放、探针与波形序列、ERC 问题与画布标注/跳转。
//!
//! 从 `state.rs` 按职责拆出（行为不变，测试守护）。

use crate::app::events::EditorEvent;
use crate::model::Sample;
use crate::prelude::*;

impl Editor {
    pub(crate) fn sample(&self) -> Option<&Sample> {
        self.trace.samples.get(self.sample_idx)
    }

    /// 某元件的电气量：优先取当前快照，否则退回场景里的静态值。
    pub(crate) fn elem_values(&self) -> std::collections::BTreeMap<String, (f64, f64, Option<f64>)> {
        if let Some(s) = self.sample() {
            return s.elems.clone();
        }
        self.scene
            .values
            .iter()
            .map(|(k, v)| (k.clone(), (v.voltage_v as f64, v.current_a as f64, v.brightness.map(|b| b as f64))))
            .collect()
    }

    pub(crate) fn advance_playback(&mut self) {
        if self.trace.samples.is_empty() {
            self.playing = false;
            return;
        }
        if self.sample_idx + 1 < self.trace.samples.len() {
            self.sample_idx += 1;
        } else {
            self.sample_idx = 0;
            self.playing = false;
        }
    }

    pub(crate) fn toggle_play(&mut self, cx: &mut Context<Self>) {
        if self.trace.samples.is_empty() {
            self.status = "没有 circuit-trace：先跑 `zs test <case> --circuit-trace <file>`".into();
            cx.notify();
            return;
        }
        self.playing = !self.playing;
        if self.playing {
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(std::time::Duration::from_millis(260)).await;
                    let keep = this
                        .update(cx, |this, cx| {
                            if !this.playing {
                                return false;
                            }
                            this.advance_playback();
                            cx.notify();
                            this.playing
                        })
                        .unwrap_or(false);
                    if !keep {
                        break;
                    }
                }
            })
            .detach();
        }
        cx.notify();
    }

    /// 切换某个网的仿真探针。
    pub(crate) fn toggle_probe(&mut self, net: &str, cx: &mut Context<Self>) {
        if let Some(pos) = self.probes.iter().position(|n| n == net) {
            self.probes.remove(pos);
            self.status = format!("已移除探针 {net}");
        } else {
            self.probes.push(net.to_string());
            self.status = format!("已添加探针 {net}");
        }
        cx.emit(EditorEvent::Status(self.status.clone()));
        cx.notify();
    }

    /// 每个探针的电压序列（按样本索引；节点电压优先，缺失时用引脚/0）。
    pub(crate) fn probe_series(&self) -> Vec<(String, Vec<f64>)> {
        self.probes
            .iter()
            .map(|net| {
                let values: Vec<f64> = self
                    .trace
                    .samples
                    .iter()
                    .map(|s| s.nodes.get(net).copied().unwrap_or_else(|| s.pins.get(net).map(|p| p.0).unwrap_or(0.0)))
                    .collect();
                (net.clone(), values)
            })
            .filter(|(_, v)| !v.is_empty())
            .collect()
    }

    pub(crate) fn erc_issues(&self) -> Vec<crate::model::Issue> {
        if self.scene.extra_pages.is_empty() {
            crate::model::erc(&self.scene, &self.lib)
        } else {
            let mut merged = self.scene.clone();
            for pg in &self.scene.extra_pages {
                merged.elements.extend(pg.elements.iter().cloned());
                for (net, refs) in &pg.nets {
                    let entry = merged.nets.entry(net.clone()).or_default();
                    for r in refs {
                        if !entry.contains(r) {
                            entry.push(r.clone());
                        }
                    }
                }
                for nc in &pg.no_connects {
                    merged.no_connects.insert(nc.clone());
                }
            }
            crate::model::erc(&merged, &self.lib)
        }
    }

    /// ERC 标注位置：(世界坐标, 是否 error)。
    pub(crate) fn erc_markers(&self) -> Vec<((f32, f32), bool)> {
        let scale = self.scene.sheet.scale();
        let mut out = Vec::new();
        for issue in self.erc_issues() {
            let Some(at) = issue.at else { continue };
            let pos = if let Some((id, pin)) = at.split_once('.') {
                self.pin_world_ref(&format!("{id}.{pin}"))
            } else {
                self.scene
                    .elements
                    .iter()
                    .find(|e| e.id == at)
                    .map(|e| e.to_world((0.0, 0.0), scale))
            };
            if let Some(p) = pos {
                out.push((p, issue.severity == "error"));
            }
        }
        out
    }

    /// 跳到某个 ERC 问题（选中关联元件/引脚并居中）。
    pub(crate) fn goto_erc(&mut self, at: &str, cx: &mut Context<Self>) {
        let id = at.split('.').next().unwrap_or(at).to_string();
        let Some(i) = self.scene.elements.iter().position(|e| e.id == id) else {
            cx.notify();
            return;
        };
        self.selected = vec![i];
        self.selected_nets.clear();
        let (x, y) = (self.scene.elements[i].x, self.scene.elements[i].y);
        self.cam = (x - t::CANVAS_W / 2.0 + t::RULER * 0.5, y - t::CANVAS_H / 2.0 + t::RULER * 0.5);
        self.status = format!("跳转到 ERC：{at}");
        cx.emit(EditorEvent::SelectionChanged(1));
        cx.notify();
    }
}
