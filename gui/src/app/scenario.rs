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

/// 原理图自动排布与分页逻辑预设。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaginationPreset {
    /// 单页共边网格排布（所有功能模块紧贴工程内框连续排成一页）
    SingleSheetGrid,
    /// 按硬件功能域自动分页（页1: 电源与主控 / 页2: 视觉与音视频 / 页3: 交互与驱动）
    ByFunctionalDomain,
    /// 按单页器件容量上限自动分页（每页 ≤ max_per_page 颗元件，保持模块完整不拆散）
    ByComponentBudget(usize),
}

/// 归类元件所属的标准硬件功能域（返回 `(域索引, 学术模块名, 副标题)`）。
fn classify_functional_module(el: &crate::model::scene::Element) -> (u8, &'static str, &'static str) {
    let c = el.component.as_str();
    let id_u = el.id.to_ascii_uppercase();
    if crate::model::mcu_catalog::is_mcu_component(c) || c == "crystal" || id_u.contains("SDA") || id_u.contains("SCL") || id_u.contains("PD45") {
        (1, "MCU CORE", "主控核心与启动配置")
    } else if matches!(c, "dc-source" | "battery" | "fuse" | "tps563201" | "ams1117-3v3" | "lm7805" | "tp4056" | "mt3608" | "bridge-rectifier")
        || (matches!(c, "diode" | "capacitor") && (id_u == "D1" || id_u == "C1" || id_u == "C2"))
    {
        (0, "POWER SUPPLY", "电源树与稳压滤波")
    } else if c.contains("ov2640") || c.contains("ssd1306") || c.contains("st7789") || c.contains("ili9341") || c.contains("lcd") || c.contains("seg7") {
        (2, "DISPLAY & VISION", "显示与图像采集")
    } else if matches!(c, "inmp441" | "max98357a" | "speaker" | "buzzer") {
        (3, "AUDIO SUBSYSTEM", "I²S 音频输入输出")
    } else if matches!(c, "push-button" | "keypad-4x4" | "pcf8574" | "ws2812b" | "led" | "rgb-led" | "rc522" | "rotary-encoder" | "joystick")
        || id_u.contains("BELL")
    {
        (4, "HMI & SENSORS", "人机交互与识别传感")
    } else if matches!(c, "pc817" | "relay-5v" | "solenoid-lock" | "mosfet-n" | "mosfet-p" | "npn-bjt" | "pnp-bjt" | "l298n" | "a4988")
        || id_u == "R1" || id_u == "D6" || id_u == "D7" || id_u == "PS3"
    {
        (5, "ACTUATORS & ISOLATION", "隔离驱动与执行器")
    } else if c.contains("uart") || c.contains("rs485") || c.contains("rs232") || c.contains("can") || c.contains("swd") || c.contains("usb") || c.contains("hc05") || c.contains("w5500") || c.contains("lora") {
        (6, "COMMS & DEBUG", "通信接口与调试端口")
    } else {
        (4, "PERIPHERALS", "外围接口电路")
    }
}

/// 硬件交互剧本动作。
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

    /// 按预设逻辑执行学术化自动模块共边排布与智能分页（紧贴工程内框、不压元件、自动生成右下角项目标题栏）。
    pub(crate) fn auto_layout_and_paginate(&mut self, preset: PaginationPreset, cx: &mut Context<Self>) {
        let before = self.scene.clone();

        // 1. 合并所有已有页面的元件、网络与不连接标记，避免切换预设时丢失任何数据
        let mut all_elements = std::mem::take(&mut self.scene.elements);
        let mut all_nets = std::mem::take(&mut self.scene.nets);
        let mut all_label_nets = std::mem::take(&mut self.scene.label_nets);
        let mut all_no_connects = std::mem::take(&mut self.scene.no_connects);
        for pg in self.scene.extra_pages.drain(..) {
            all_elements.extend(pg.elements);
            for (k, v) in pg.nets {
                let entry = all_nets.entry(k).or_default();
                for r in v {
                    if !entry.contains(&r) {
                        entry.push(r);
                    }
                }
            }
            all_label_nets.extend(pg.label_nets);
            all_no_connects.extend(pg.no_connects);
        }

        // 2. 按功能域分组
        let mut grouped: BTreeMap<u8, (String, String, Vec<crate::model::scene::Element>)> = BTreeMap::new();
        for el in all_elements {
            let (gid, title, sub) = classify_functional_module(&el);
            grouped
                .entry(gid)
                .or_insert_with(|| (title.to_string(), sub.to_string(), Vec::new()))
                .2
                .push(el);
        }
        let mod_groups: Vec<(u8, String, String, Vec<crate::model::scene::Element>)> = grouped
            .into_iter()
            .map(|(k, (t, s, els))| (k, t, s, els))
            .collect();

        // 3. 按分页预设切分为若干页
        let page_buckets: Vec<(String, Vec<(String, String, Vec<crate::model::scene::Element>)>)> = match preset {
            PaginationPreset::SingleSheetGrid => {
                vec![(
                    self.t("主图"),
                    mod_groups.into_iter().map(|(_, t, s, els)| (t, s, els)).collect(),
                )]
            }
            PaginationPreset::ByFunctionalDomain => {
                let mut p1 = Vec::new(); // Power + MCU + Comms
                let mut p2 = Vec::new(); // Display + Audio
                let mut p3 = Vec::new(); // HMI + Actuators
                for (gid, t, s, els) in mod_groups {
                    match gid {
                        0 | 1 | 6 => p1.push((t, s, els)),
                        2 | 3 => p2.push((t, s, els)),
                        _ => p3.push((t, s, els)),
                    }
                }
                let mut pages = Vec::new();
                if !p1.is_empty() { pages.push(("01 · 电源与主控".into(), p1)); }
                if !p2.is_empty() { pages.push(("02 · 视觉与音频".into(), p2)); }
                if !p3.is_empty() { pages.push(("03 · 交互与驱动".into(), p3)); }
                pages
            }
            PaginationPreset::ByComponentBudget(budget) => {
                let cap = budget.max(4);
                let mut pages: Vec<(String, Vec<(String, String, Vec<crate::model::scene::Element>)>)> = Vec::new();
                let mut cur = Vec::new();
                let mut cur_cnt = 0usize;
                for (_, t, s, els) in mod_groups {
                    if !cur.is_empty() && cur_cnt + els.len() > cap {
                        let pno = pages.len() + 1;
                        pages.push((format!("{:02} · {}", pno, self.t("图纸页")), std::mem::take(&mut cur)));
                        cur_cnt = 0;
                    }
                    cur_cnt += els.len();
                    cur.push((t, s, els));
                }
                if !cur.is_empty() {
                    let pno = pages.len() + 1;
                    pages.push((format!("{:02} · {}", pno, self.t("图纸页")), cur));
                }
                pages
            }
        };

        // 确保开启标准工程图框
        if self.scene.title_block.is_none() {
            self.scene.title_block = Some(TitleBlock::default());
        }

        let m = 28.0f32;
        let scale = self.scene.sheet.scale();
        let mut req_sheet_w = self.scene.sheet.w.max(2600.0);
        let mut req_sheet_h = self.scene.sheet.h.max(1800.0);

        let build_page = |name: String, mods: Vec<(String, String, Vec<crate::model::scene::Element>)>, sw: &mut f32, sh: &mut f32| -> crate::model::scene::SheetPage {
            let n_mods = mods.len().max(1);
            let cols = match n_mods {
                1 => 1,
                2 => 2,
                3..=4 => 2,
                _ => 3,
            };
            let rows = (n_mods + cols - 1) / cols;

            // 先按每个模块内元件的真实包围盒（含引脚和远程标签留白）计算最小所需宽高
            let mut mod_min_w = vec![480.0f32; n_mods];
            let mut mod_min_h = vec![340.0f32; n_mods];
            for (mi, (_, _, els)) in mods.iter().enumerate() {
                let ec = els.len().max(1);
                let e_cols = if ec <= 3 { ec } else { ((ec as f32).sqrt().ceil() as usize).max(2) };
                let e_rows = (ec + e_cols - 1) / e_cols;
                let mut max_ew = 140.0f32;
                let mut max_eh = 120.0f32;
                for el in els {
                    let sym = self.lib.symbol_for(el);
                    let (bx0, by0, bx1, by1) = el.bbox(&sym, scale);
                    // 左右各留 90px 给引脚与远程标签，上下各留 45px 给位号与留白
                    max_ew = max_ew.max((bx1 - bx0) + 180.0);
                    max_eh = max_eh.max((by1 - by0) + 90.0);
                }
                let is_br = (mi / cols) + 1 == rows && ((mi % cols) + 1 == cols || mi + 1 == n_mods);
                let tb_extra = if is_br { 170.0 } else { 0.0 };
                mod_min_w[mi] = (e_cols as f32 * max_ew + 80.0).max(520.0);
                mod_min_h[mi] = (e_rows as f32 * max_eh + 80.0 + tb_extra).max(360.0);
            }

            let mut col_w = vec![520.0f32; cols];
            let mut row_h = vec![360.0f32; rows];
            for mi in 0..n_mods {
                let r = mi / cols;
                let c = mi % cols;
                col_w[c] = col_w[c].max(mod_min_w[mi]);
                row_h[r] = row_h[r].max(mod_min_h[mi]);
            }

            let sum_w: f32 = col_w.iter().sum();
            let sum_h: f32 = row_h.iter().sum();
            let inner_w = (*sw - 2.0 * m).max(sum_w);
            let inner_h = (*sh - 2.0 * m).max(sum_h);
            *sw = (*sw).max(inner_w + 2.0 * m);
            *sh = (*sh).max(inner_h + 2.0 * m);
            // 按比例把多余空间分摊到各列与各行，保证严丝合缝贴合工程内框！
            let scale_x = inner_w / sum_w.max(1.0);
            let scale_y = inner_h / sum_h.max(1.0);
            for w_c in &mut col_w { *w_c *= scale_x; }
            for h_r in &mut row_h { *h_r *= scale_y; }

            let mut col_x = vec![m; cols];
            for c in 1..cols { col_x[c] = col_x[c - 1] + col_w[c - 1]; }
            let mut row_y = vec![m; rows];
            for r in 1..rows { row_y[r] = row_y[r - 1] + row_h[r - 1]; }

            let mut page_els = Vec::new();
            let mut page_mods = Vec::new();
            let mut page_el_ids = std::collections::BTreeSet::new();

            for (mi, (title, sub, mut els)) in mods.into_iter().enumerate() {
                let r = mi / cols;
                let c = mi % cols;
                let is_last = mi + 1 == n_mods;
                let cx0 = col_x[c];
                let cy0 = row_y[r];
                let cw = if is_last && c + 1 < cols {
                    (m + inner_w) - cx0
                } else {
                    col_w[c]
                };
                let ch = row_h[r];

                page_mods.push(crate::model::scene::ModuleBox {
                    title: format!("{}. {title}", mi + 1),
                    subtitle: sub,
                    x: cx0,
                    y: cy0,
                    w: cw,
                    h: ch,
                    color: "#475569".into(),
                    dashed: false,
                });

                // 在模块格安全内边距内规整排布每个元件（右下角格严格避让标题栏 165px）
                let is_bottom_right = r + 1 == rows && (cx0 + cw >= m + inner_w - 1.0);
                let pad_top = 46.0f32;
                let pad_bot = if is_bottom_right { 172.0 } else { 36.0 };
                let pad_side = 56.0f32;
                let usable_w = (cw - 2.0 * pad_side).max(160.0);
                let usable_h = (ch - pad_top - pad_bot).max(140.0);
                let ec = els.len().max(1);
                let e_cols = if ec <= 3 { ec } else { ((ec as f32).sqrt().ceil() as usize).max(2) };
                let e_rows = (ec + e_cols - 1) / e_cols;
                let step_x = usable_w / e_cols as f32;
                let step_y = usable_h / e_rows as f32;

                for (ei, el) in els.iter_mut().enumerate() {
                    let er = ei / e_cols;
                    let ec_i = ei % e_cols;
                    let sym = self.lib.symbol_for(el);
                    let (bx0, by0, bx1, by1) = el.bbox(&sym, scale);
                    let bw = bx1 - bx0;
                    let bh = by1 - by0;
                    // 注意：el.bbox 返回的是世界坐标包围盒，需要计算元素锚点到包围盒中心的偏移
                    let off_cx = (bx0 + bx1) * 0.5 - el.x;
                    let off_cy = (by0 + by1) * 0.5 - el.y;
                    let target_cx = cx0 + pad_side + (ec_i as f32 + 0.5) * step_x;
                    let target_cy = cy0 + pad_top + (er as f32 + 0.5) * step_y;
                    let clamped_cx = target_cx.clamp(cx0 + bw * 0.5 + 80.0, (cx0 + cw - bw * 0.5 - 80.0).max(cx0 + bw * 0.5 + 80.0));
                    let clamped_cy = target_cy.clamp(cy0 + pad_top + bh * 0.5 + 24.0, (cy0 + ch - pad_bot - bh * 0.5 - 20.0).max(cy0 + pad_top + bh * 0.5 + 24.0));
                    el.x = ((clamped_cx - off_cx) / 20.0).round() * 20.0;
                    el.y = ((clamped_cy - off_cy) / 20.0).round() * 20.0;
                    page_el_ids.insert(el.id.clone());
                }
                page_els.extend(els);
            }

            // 分配属于本页的网络引用（跨页同名网自动使用远程标签接线，清晰整洁）
            let mut page_nets: BTreeMap<String, Vec<String>> = BTreeMap::new();
            let mut page_label_nets = std::collections::BTreeSet::new();
            for (net_name, refs) in &all_nets {
                let local_refs: Vec<String> = refs
                    .iter()
                    .filter(|r| r.split_once('.').map(|(id, _)| page_el_ids.contains(id)).unwrap_or(false))
                    .cloned()
                    .collect();
                if !local_refs.is_empty() {
                    if local_refs.len() < refs.len() || all_label_nets.contains(net_name) {
                        page_label_nets.insert(net_name.clone());
                    }
                    page_nets.insert(net_name.clone(), local_refs);
                }
            }
            let page_ncs = all_no_connects
                .iter()
                .filter(|r| r.split_once('.').map(|(id, _)| page_el_ids.contains(id)).unwrap_or(false))
                .cloned()
                .collect();

            crate::model::scene::SheetPage {
                name,
                elements: page_els,
                nets: page_nets,
                net_routes: BTreeMap::new(),
                label_nets: page_label_nets,
                net_labels: Vec::new(),
                buses: Vec::new(),
                texts: Vec::new(),
                modules: page_mods,
                no_connects: page_ncs,
            }
        };

        let mut built: Vec<crate::model::scene::SheetPage> = page_buckets
            .into_iter()
            .map(|(name, mods)| build_page(name, mods, &mut req_sheet_w, &mut req_sheet_h))
            .collect();
        self.scene.sheet.w = req_sheet_w;
        self.scene.sheet.h = req_sheet_h;

        if let Some(first) = built.first().cloned() {
            self.scene.page_name = first.name;
            self.scene.elements = first.elements;
            self.scene.nets = first.nets;
            self.scene.net_routes = first.net_routes;
            self.scene.label_nets = first.label_nets;
            self.scene.net_labels = first.net_labels;
            self.scene.buses = first.buses;
            self.scene.texts = first.texts;
            self.scene.modules = first.modules;
            self.scene.no_connects = first.no_connects;
            self.scene.extra_pages = built.drain(1..).collect();
        }

        self.push_undo(UndoCmd::SceneSnapshot { before: Box::new(before), after: Box::new(self.scene.clone()) });
        self.selected.clear();
        self.selected_nets.clear();
        self.dirty = true;
        let page_cnt = 1 + self.scene.extra_pages.len();
        let msg = format!("{} ({page_cnt} {})", self.t("已完成学术化模块排布与分页"), self.t("页"));
        self.status = msg.clone();
        self.show_toast(msg, t::OK(), cx);
        self.fit_view(cx);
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
