//! 硬件工程工具与仿真剧本：
//! - 不连接标记（No-Connect `×`，快捷键 `Q`）
//! - 一键自动重编号（Annotate Schematic，按从上到下、从左到右重排位号）
//! - 标准工程图框与标题栏开关（Title Block）
//! - 固件产物热监听（外部 IDE/CLI 重编 `.hex/.bin/.elf` 自动感知并提示一键重跑）
//! - 交互式硬件仿真剧本录制与回放（按键/开关/串口/NFC 交互序列）

use std::collections::BTreeMap;
use std::time::{Instant, SystemTime};

use serde::{Deserialize, Serialize};

use crate::app::events::EditorEvent;
use crate::model::scene::TitleBlock;
use crate::prelude::*;

/// 单步硬件交互剧本动作。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ScenarioAction {
    SetControl { el_id: String, ctrl_id: String, value: f64 },
    KeypadPress { row: usize, col: usize },
    UartSend { el_id: String, cmd: String },
    RfidCard { card_idx: usize },
}

/// 带时间戳的一条剧本记录。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ScenarioStep {
    pub t_ms: u64,
    pub action: ScenarioAction,
}

/// 可持久化/回放的硬件测试剧本状态。
#[derive(Default)]
pub struct ScenarioState {
    pub recording: bool,
    pub started_at: Option<Instant>,
    pub steps: Vec<ScenarioStep>,
}

/// 从位号提取字母前缀（如 `"R12"` → `"R"`、`"LED1"` → `"LED"`、`"R_SDA"` → `"R"`）。
fn refdes_prefix(id: &str) -> String {
    let p: String = id.chars().take_while(|c| c.is_ascii_alphabetic()).collect();
    if p.is_empty() { "U".into() } else { p.to_ascii_uppercase() }
}

impl Editor {
    /// 快捷键 `Q`：在光标悬停引脚（或当前选中元件首个悬空引脚）上切换不连接标记（No-Connect `×`）。
    pub(crate) fn toggle_no_connect_at_cursor(&mut self, cx: &mut Context<Self>) {
        // 优先取光标附近的引脚
        let target: Option<String> = self
            .hover
            .and_then(|w| self.pin_at(w, 22.0))
            .map(|(ei, pin, _)| format!("{}.{}", self.scene.elements[ei].id, pin))
            .or_else(|| {
                let ei = *self.selected.first()?;
                let el = self.scene.elements.get(ei)?;
                let sym = self.lib.symbol_for(el);
                sym.pins
                    .iter()
                    .find(|p| !el.pins.contains_key(&p.id))
                    .map(|p| format!("{}.{}", el.id, p.id))
            });
        let Some(pin_ref) = target else {
            self.show_toast(self.t("请将光标移到引脚上再按 Q 放置不连接标记"), t::WARN(), cx);
            return;
        };
        let before = self.scene.clone();
        let added = if self.scene.no_connects.remove(&pin_ref) {
            false
        } else {
            self.scene.no_connects.insert(pin_ref.clone());
            true
        };
        self.push_undo(UndoCmd::SceneSnapshot { before: Box::new(before), after: Box::new(self.scene.clone()) });
        self.dirty = true;
        let msg = if added {
            format!("{} {pin_ref}", self.t("已标记不连接 ×"))
        } else {
            format!("{} {pin_ref}", self.t("已移除不连接 ×"))
        };
        self.status = msg.clone();
        self.show_toast(msg, t::ACCENT(), cx);
        cx.emit(EditorEvent::SceneEdited);
        cx.notify();
    }

    /// 快捷键 `` ` ``：切换整网高亮聚焦查线模式（高亮选中网络，柔灰其余器件与走线）。
    pub(crate) fn toggle_net_focus(&mut self, cx: &mut Context<Self>) {
        self.net_focus_mode = !self.net_focus_mode;
        let msg = if self.net_focus_mode {
            self.t("已开启整网高亮查线")
        } else {
            self.t("已关闭整网高亮查线")
        };
        self.status = msg.clone();
        self.show_toast(msg, t::ACCENT(), cx);
        cx.notify();
    }

    /// 开关标准工程图框与标题栏（Title Block）。
    pub(crate) fn toggle_title_block(&mut self, cx: &mut Context<Self>) {
        let before = self.scene.clone();
        let enabled = if self.scene.title_block.is_some() {
            self.scene.title_block = None;
            false
        } else {
            let name = self
                .scene_path
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| "Zhul Schematic".into());
            self.scene.title_block = Some(TitleBlock {
                title: name,
                ..TitleBlock::default()
            });
            true
        };
        self.push_undo(UndoCmd::SceneSnapshot { before: Box::new(before), after: Box::new(self.scene.clone()) });
        self.dirty = true;
        let msg = if enabled {
            self.t("已显示标准工程图框与标题栏")
        } else {
            self.t("已隐藏工程图框")
        };
        self.status = msg.clone();
        self.show_toast(msg, t::ACCENT(), cx);
        cx.emit(EditorEvent::SceneEdited);
        cx.notify();
    }

    /// 一键自动重编号（Annotate Schematic）：按从上到下、从左到右重排位号，并同步更新全部网表与引脚引用。
    pub(crate) fn annotate_schematic(&mut self, cx: &mut Context<Self>) {
        if self.scene.elements.is_empty() {
            return;
        }
        let before = self.scene.clone();
        let mut order: Vec<usize> = (0..self.scene.elements.len()).collect();
        order.sort_by(|&a, &b| {
            let ea = &self.scene.elements[a];
            let eb = &self.scene.elements[b];
            let ra = (ea.y / 80.0).round() as i32;
            let rb = (eb.y / 80.0).round() as i32;
            ra.cmp(&rb).then_with(|| (ea.x.round() as i32).cmp(&(eb.x.round() as i32)))
        });
        let mut counters: BTreeMap<String, usize> = BTreeMap::new();
        let mut rename_map: BTreeMap<String, String> = BTreeMap::new();
        for idx in order {
            let old_id = self.scene.elements[idx].id.clone();
            let prefix = refdes_prefix(&old_id);
            let n = counters.entry(prefix.clone()).or_insert(0);
            *n += 1;
            let new_id = format!("{prefix}{n}");
            rename_map.insert(old_id, new_id);
        }
        let remap_ref = |r: &str| -> String {
            if let Some((id, pin)) = r.split_once('.') {
                if let Some(nid) = rename_map.get(id) {
                    return format!("{nid}.{pin}");
                }
            }
            r.to_string()
        };
        for el in &mut self.scene.elements {
            if let Some(nid) = rename_map.get(&el.id) {
                el.id = nid.clone();
            }
        }
        for refs in self.scene.nets.values_mut() {
            for r in refs.iter_mut() {
                *r = remap_ref(r);
            }
        }
        self.scene.no_connects = self.scene.no_connects.iter().map(|r| remap_ref(r)).collect();
        self.scene.net_port_pos = self
            .scene
            .net_port_pos
            .iter()
            .map(|(k, v)| (remap_ref(k), *v))
            .collect();
        self.push_undo(UndoCmd::SceneSnapshot { before: Box::new(before), after: Box::new(self.scene.clone()) });
        self.dirty = true;
        let msg = self.t("已完成原理图自动重编号");
        self.status = msg.clone();
        self.show_toast(msg, t::OK(), cx);
        cx.emit(EditorEvent::SceneEdited);
        cx.notify();
    }

    /// 在当前画布中心添加一个功能模块分区框（带标题与柔和虚线框）。
    pub(crate) fn add_module_box(&mut self, cx: &mut Context<Self>) {
        let before = self.scene.clone();
        const PALETTE: &[&str] = &["#3b82f6", "#10b981", "#f59e0b", "#8b5cf6", "#06b6d4", "#ef4444"];
        let idx = self.scene.modules.len();
        let color = PALETTE[idx % PALETTE.len()].to_string();
        let center = self.s2w((Self::content_x() + t::canvas_w() * 0.5, Self::content_y() + t::canvas_h() * 0.5));
        let w = 420.0f32;
        let h = 260.0f32;
        self.scene.modules.push(crate::model::scene::ModuleBox {
            title: format!("{} {}", self.t("模块"), idx + 1),
            subtitle: self.t("功能分区描述"),
            x: ((center.0 - w * 0.5) / 20.0).round() * 20.0,
            y: ((center.1 - h * 0.5) / 20.0).round() * 20.0,
            w,
            h,
            color,
            dashed: true,
        });
        self.push_undo(UndoCmd::SceneSnapshot { before: Box::new(before), after: Box::new(self.scene.clone()) });
        self.dirty = true;
        let msg = self.t("已添加模块框");
        self.status = msg.clone();
        self.show_toast(msg, t::ACCENT(), cx);
        cx.emit(EditorEvent::SceneEdited);
        cx.notify();
    }

    /// 删除指定索引的模块分区框。
    pub(crate) fn delete_module_box(&mut self, idx: usize, cx: &mut Context<Self>) {
        if idx >= self.scene.modules.len() {
            return;
        }
        let before = self.scene.clone();
        self.scene.modules.remove(idx);
        self.push_undo(UndoCmd::SceneSnapshot { before: Box::new(before), after: Box::new(self.scene.clone()) });
        self.dirty = true;
        cx.emit(EditorEvent::SceneEdited);
        cx.notify();
    }

    /// 在当前工程中新增一页原理图并立即切换过去（多页图纸）。
    pub(crate) fn add_schematic_page(&mut self, cx: &mut Context<Self>) {
        let next_no = 2 + self.scene.extra_pages.len();
        let new_name = format!("{} {next_no}", self.t("图纸页"));
        self.scene.extra_pages.push(crate::model::scene::SheetPage {
            name: new_name.clone(),
            elements: Vec::new(),
            nets: BTreeMap::new(),
            net_routes: BTreeMap::new(),
            label_nets: std::collections::BTreeSet::new(),
            net_labels: Vec::new(),
            buses: Vec::new(),
            texts: Vec::new(),
            modules: Vec::new(),
            no_connects: std::collections::BTreeSet::new(),
        });
        let target = self.scene.extra_pages.len();
        self.switch_schematic_page(target, cx);
        let msg = format!("{}: {new_name}", self.t("已新增原理图页"));
        self.status = msg.clone();
        self.show_toast(msg, t::OK(), cx);
    }

    /// 切换当前激活的原理图页（`0` 表示当前正在编辑的首页，`1..=extra_pages.len()` 表示交换对应扩展页到主画布）。
    pub(crate) fn switch_schematic_page(&mut self, target_idx: usize, cx: &mut Context<Self>) {
        if target_idx == 0 || target_idx > self.scene.extra_pages.len() {
            return;
        }
        let slot = target_idx - 1;
        let page = &mut self.scene.extra_pages[slot];
        std::mem::swap(&mut self.scene.page_name, &mut page.name);
        std::mem::swap(&mut self.scene.elements, &mut page.elements);
        std::mem::swap(&mut self.scene.nets, &mut page.nets);
        std::mem::swap(&mut self.scene.net_routes, &mut page.net_routes);
        std::mem::swap(&mut self.scene.label_nets, &mut page.label_nets);
        std::mem::swap(&mut self.scene.net_labels, &mut page.net_labels);
        std::mem::swap(&mut self.scene.buses, &mut page.buses);
        std::mem::swap(&mut self.scene.texts, &mut page.texts);
        std::mem::swap(&mut self.scene.modules, &mut page.modules);
        std::mem::swap(&mut self.scene.no_connects, &mut page.no_connects);
        self.selected.clear();
        self.selected_nets.clear();
        self.dirty = true;
        cx.emit(EditorEvent::SceneEdited);
        cx.notify();
    }

    /// 扫描所有 MCU 绑定固件的修改时间；若外部编译器更新了 `.hex/.bin/.elf`，标记更新并提示一键重跑。
    pub(crate) fn poll_firmware_updates(&mut self, cx: &mut Context<Self>) {
        let mut found: Option<(usize, String)> = None;
        for (idx, el) in self.scene.elements.iter().enumerate() {
            let Some(raw) = el.firmware.as_deref().filter(|s| !s.is_empty()) else { continue };
            let path = {
                let p = std::path::PathBuf::from(raw);
                if p.is_absolute() {
                    p
                } else if let Some(dir) = self.scene_path.parent() {
                    let cand = dir.join(&p);
                    if cand.is_file() { cand } else { self.roots.join(p) }
                } else {
                    self.roots.join(p)
                }
            };
            let Ok(meta) = std::fs::metadata(&path) else { continue };
            let Ok(mtime) = meta.modified() else { continue };
            let key = path.to_string_lossy().to_string();
            match self.fw_mtimes.get(&key).copied() {
                None => {
                    self.fw_mtimes.insert(key, mtime);
                }
                Some(prev) if mtime > prev => {
                    self.fw_mtimes.insert(key, mtime);
                    let name = path
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or(raw)
                        .to_string();
                    found = Some((idx, name));
                }
                _ => {}
            }
        }
        if let Some((idx, name)) = found {
            self.fw_updated = Some((idx, name.clone()));
            let msg = format!("{} {name}", self.t("检测到外部固件更新："));
            self.status = msg.clone();
            self.show_toast(msg, t::OK(), cx);
        }
    }

    /// 启动 1.5s 周期固件产物热监听（解耦 IDE，外部编译完自动感知）。
    pub(crate) fn start_firmware_watcher(&mut self, cx: &mut Context<Self>) {
        if cfg!(test) {
            return;
        }
        // 初始化基准 mtime
        self.poll_firmware_updates(cx);
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(std::time::Duration::from_millis(1500)).await;
                let alive = this
                    .update(cx, |ed, cx| {
                        ed.poll_firmware_updates(cx);
                    })
                    .is_ok();
                if !alive {
                    break;
                }
            }
        })
        .detach();
    }

    /// 开始/停止录制硬件仿真交互剧本。
    pub(crate) fn toggle_scenario_record(&mut self, cx: &mut Context<Self>) {
        if self.scenario.recording {
            self.scenario.recording = false;
            self.scenario.started_at = None;
            let msg = format!("{} ({})", self.t("已停止录制剧本"), self.scenario.steps.len());
            self.status = msg.clone();
            self.show_toast(msg, t::ACCENT(), cx);
        } else {
            self.scenario.steps.clear();
            self.scenario.recording = true;
            self.scenario.started_at = Some(Instant::now());
            let msg = self.t("开始录制仿真交互剧本");
            self.status = msg.clone();
            self.show_toast(msg, t::POWER(), cx);
        }
        cx.notify();
    }

    /// 记录一条硬件交互动作（仅在录制态生效）。
    pub(crate) fn record_scenario_action(&mut self, action: ScenarioAction) {
        if !self.scenario.recording {
            return;
        }
        let t_ms = self
            .scenario
            .started_at
            .map(|s| s.elapsed().as_millis() as u64)
            .unwrap_or(0);
        self.scenario.steps.push(ScenarioStep { t_ms, action });
    }

    /// 回放已录制的硬件仿真交互剧本。
    pub(crate) fn replay_scenario(&mut self, cx: &mut Context<Self>) {
        if self.scenario.steps.is_empty() {
            self.show_toast(self.t("暂无可回放的仿真剧本"), t::WARN(), cx);
            return;
        }
        self.set_view_mode(crate::app::editor::WorkspaceMode::Simulation, cx);
        let steps = self.scenario.steps.clone();
        let count = steps.len();
        if cfg!(test) {
            for s in steps {
                self.apply_scenario_action(&s.action, cx);
            }
            return;
        }
        self.show_toast(format!("{} ({count})", self.t("正在回放仿真剧本")), t::OK(), cx);
        cx.spawn(async move |this, cx| {
            let mut prev_ms = 0u64;
            for step in steps {
                let wait = step.t_ms.saturating_sub(prev_ms).min(2000);
                prev_ms = step.t_ms;
                if wait > 0 {
                    cx.background_executor().timer(std::time::Duration::from_millis(wait)).await;
                }
                let ok = this
                    .update(cx, |ed, cx| {
                        ed.apply_scenario_action(&step.action, cx);
                    })
                    .is_ok();
                if !ok {
                    break;
                }
            }
        })
        .detach();
    }

    /// 将已录制的仿真剧本保存为 `<scene>.scenario.json`（便于分享或 CI 回归）。
    pub(crate) fn save_scenario_json(&mut self, cx: &mut Context<Self>) {
        if self.scenario.steps.is_empty() {
            self.show_toast(self.t("暂无可回放的仿真剧本"), t::WARN(), cx);
            return;
        }
        let path = self.scene_path.with_extension("scenario.json");
        match serde_json::to_string_pretty(&self.scenario.steps) {
            Ok(json) => {
                if let Err(e) = std::fs::write(&path, format!("{json}\n")) {
                    let msg = format!("{}: {e}", self.t("保存剧本失败"));
                    self.show_toast(msg, t::POWER(), cx);
                } else {
                    let msg = format!("{} {}", self.t("已保存仿真剧本"), path.file_name().and_then(|s| s.to_str()).unwrap_or("scenario.json"));
                    self.status = msg.clone();
                    self.show_toast(msg, t::OK(), cx);
                }
            }
            Err(e) => {
                let msg = format!("{}: {e}", self.t("序列化剧本失败"));
                self.show_toast(msg, t::POWER(), cx);
            }
        }
        cx.notify();
    }

    /// 自动检测并加载与当前场景同名的 `.scenario.json`（兼容 `foo.zsch.scenario.json` 与 `foo.scenario.json`）。
    pub(crate) fn autoload_scenario_if_present(&mut self) {
        let primary = self.scene_path.with_extension("scenario.json");
        let alt = self
            .scene_path
            .file_name()
            .and_then(|s| s.to_str())
            .and_then(|name| name.strip_suffix(".zsch.json"))
            .map(|stem| self.scene_path.with_file_name(format!("{stem}.scenario.json")));
        for path in std::iter::once(primary).chain(alt) {
            if path.is_file() {
                if let Ok(src) = std::fs::read_to_string(&path) {
                    if let Ok(steps) = serde_json::from_str::<Vec<ScenarioStep>>(&src) {
                        self.scenario.steps = steps;
                        return;
                    }
                }
            }
        }
    }

    /// 打开文件选择框加载 `.scenario.json` 仿真交互剧本。
    pub(crate) fn pick_scenario_json(&mut self, cx: &mut Context<Self>) {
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
                match std::fs::read_to_string(&chosen).and_then(|s| {
                    serde_json::from_str::<Vec<ScenarioStep>>(&s)
                        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
                }) {
                    Ok(steps) => {
                        let n = steps.len();
                        ed.scenario.steps = steps;
                        let msg = format!("{} ({n})", ed.t("已加载仿真剧本"));
                        ed.status = msg.clone();
                        ed.show_toast(msg, t::OK(), cx);
                    }
                    Err(e) => {
                        let msg = format!("{}: {e}", ed.t("加载剧本失败"));
                        ed.show_toast(msg, t::POWER(), cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn apply_scenario_action(&mut self, action: &ScenarioAction, cx: &mut Context<Self>) {
        match action {
            ScenarioAction::SetControl { el_id, ctrl_id, value } => {
                self.runtime.set_control(el_id, ctrl_id, *value);
                cx.notify();
            }
            ScenarioAction::KeypadPress { row, col } => {
                self.press_keypad_key(*row, *col, cx);
            }
            ScenarioAction::UartSend { el_id, cmd } => {
                self.send_uart_command(el_id, cmd, cx);
            }
            ScenarioAction::RfidCard { card_idx } => {
                self.trigger_rfid_card(*card_idx, cx);
            }
        }
    }
}

#[allow(dead_code)]
fn _keep_system_time(_: SystemTime) {}
