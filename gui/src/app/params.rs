//! 元件参数编辑：组件包参数元数据（单位/范围/描述）+ 实例覆盖值 + 步进/撤销。
//!
//! 存储：`Element.params`（实例覆盖）优先，缺失时回退组件包 `parameters.*.default`；
//! 导出 znet/1 时同样按"覆盖优先"取值，所以这里改完仿真结果立即生效。

use crate::prelude::*;

impl Editor {
    /// 元件参数规格（来自组件包元数据；无元数据的 defaults 也回退成可编辑项）。
    pub(crate) fn param_specs(&self, idx: usize) -> Vec<(String, crate::model::library::ParamSpec)> {
        let Some(el) = self.scene.elements.get(idx) else { return Vec::new() };
        let Some(pkg) = self.lib.get(&el.component) else { return Vec::new() };
        let mut out: Vec<(String, crate::model::library::ParamSpec)> =
            pkg.params.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        out.sort_by(|a, b| a.0.cmp(&b.0));
        for (k, v) in &pkg.defaults {
            if !out.iter().any(|(name, _)| name == k) {
                out.push((
                    k.clone(),
                    crate::model::library::ParamSpec {
                        name: k.clone(),
                        unit: String::new(),
                        default: *v,
                        min: None,
                        max: None,
                        description: String::new(),
                    },
                ));
            }
        }
        out
    }

    /// 参数当前有效值：实例覆盖优先，否则组件包默认。
    pub(crate) fn effective_param(&self, idx: usize, key: &str) -> Option<f64> {
        let el = self.scene.elements.get(idx)?;
        el.params
            .get(key)
            .copied()
            .or_else(|| self.lib.get(&el.component).and_then(|p| p.defaults.get(key).copied()))
    }

    /// 参数是否被实例覆盖（UI 上以不同颜色/星号提示）。
    pub(crate) fn param_is_override(&self, idx: usize, key: &str) -> bool {
        self.scene.elements.get(idx).map(|e| e.params.contains_key(key)).unwrap_or(false)
    }

    /// 设置元件参数（写入实例覆盖；按组件包 min/max 夹取；可撤销）。
    pub(crate) fn set_element_param(&mut self, idx: usize, key: &str, value: f64) {
        if idx >= self.scene.elements.len() {
            return;
        }
        let spec = self
            .param_specs(idx)
            .into_iter()
            .find(|(k, _)| k == key)
            .map(|(_, s)| s);
        let mut v = value;
        if let Some(spec) = &spec {
            if let Some(min) = spec.min {
                v = v.max(min);
            }
            if let Some(max) = spec.max {
                v = v.min(max);
            }
        }
        let from = self.scene.elements[idx].params.get(key).copied();
        if from.map(|f| (f - v).abs() < f64::EPSILON).unwrap_or(false) {
            return;
        }
        let to = Some(v);
        if let Some(el) = self.scene.elements.get_mut(idx) {
            el.params.insert(key.to_string(), v);
        }
        self.push_undo(UndoCmd::Param { idx, key: key.to_string(), from, to });
        self.dirty = true;
        let unit = spec.as_ref().map(|s| s.unit.as_str()).unwrap_or("");
        let id = self.scene.elements[idx].id.clone();
        self.status = format!("{id} 参数 {key} = {}", format_param_value(v, unit));
    }

    /// 步进器：在当前有效值上 ±step（step 按量级自适应）。
    pub(crate) fn nudge_element_param(&mut self, idx: usize, key: &str, delta: f64) {
        let Some(cur) = self.effective_param(idx, key) else { return };
        let step = self
            .param_specs(idx)
            .into_iter()
            .find(|(k, _)| k == key)
            .map(|(_, s)| s.step())
            .unwrap_or(1.0);
        self.set_element_param(idx, key, cur + delta * step);
    }

    /// 恢复参数为组件包默认值（删除实例覆盖，可撤销）。
    pub(crate) fn reset_element_param(&mut self, idx: usize, key: &str) {
        let Some(from) = self.scene.elements.get(idx).and_then(|e| e.params.get(key).copied()) else {
            return;
        };
        if let Some(el) = self.scene.elements.get_mut(idx) {
            el.params.remove(key);
        }
        self.push_undo(UndoCmd::Param { idx, key: key.to_string(), from: Some(from), to: None });
        self.dirty = true;
        let id = self.scene.elements[idx].id.clone();
        self.status = format!("{id} 参数 {key} 已恢复默认");
    }
}

/// 参数值格式化（带常见单位符号；未知单位原样后缀）。
pub(crate) fn format_param_value(v: f64, unit: &str) -> String {
    let abs = v.abs();
    match unit {
        "ohm" | "Ω" => {
            if abs >= 1_000_000.0 {
                format!("{:.3} MΩ", v / 1_000_000.0)
            } else if abs >= 1_000.0 {
                format!("{:.3} kΩ", v / 1_000.0)
            } else if abs >= 100.0 {
                format!("{v:.1} Ω")
            } else if abs >= 1.0 {
                format!("{v:.2} Ω")
            } else {
                format!("{v:.4} Ω")
            }
        }
        "F" => {
            if abs >= 1e-3 {
                format!("{:.3} mF", v * 1e3)
            } else if abs >= 1e-6 {
                format!("{:.3} µF", v * 1e6)
            } else if abs >= 1e-9 {
                format!("{:.3} nF", v * 1e9)
            } else {
                format!("{:.3} pF", v * 1e12)
            }
        }
        "V" => format!("{v:.3} V"),
        "A" => format!("{v:.4} A"),
        "W" => format!("{v:.3} W"),
        "%" => format!("{v:.1} %"),
        "" => {
            if abs >= 1000.0 {
                format!("{v:.1}")
            } else if abs >= 1.0 {
                format!("{v:.3}")
            } else {
                format!("{v:.6}")
            }
        }
        u => format!("{v:.4} {u}"),
    }
}

/// 解析工程数值输入：支持 `4.7k` / `10kΩ` / `100nF` / `10u` / `1M` / `0x3C` / `3.3V` / 普通浮点数。
pub fn parse_engineering_value(raw: &str) -> Option<f64> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        return u64::from_str_radix(hex.trim(), 16).ok().map(|v| v as f64);
    }
    // 剥离常见物理单位后缀（ohm / Ω / Hz / F / V / A / W / H / %）
    let mut t = s.trim_end();
    for suf in ["ohm", "OHM", "Ohm", "Ω", "Hz", "hz", "HZ", "F", "f", "V", "v", "A", "a", "W", "w", "H", "h", "%"] {
        if let Some(stripped) = t.strip_suffix(suf) {
            t = stripped.trim_end();
            break;
        }
    }
    let (num_str, mult) = if let Some(n) = t.strip_suffix('G') {
        (n, 1e9)
    } else if let Some(n) = t.strip_suffix('M') {
        (n, 1e6)
    } else if let Some(n) = t.strip_suffix('k').or_else(|| t.strip_suffix('K')) {
        (n, 1e3)
    } else if let Some(n) = t.strip_suffix('m') {
        (n, 1e-3)
    } else if let Some(n) = t.strip_suffix('u').or_else(|| t.strip_suffix('µ')).or_else(|| t.strip_suffix('μ')) {
        (n, 1e-6)
    } else if let Some(n) = t.strip_suffix('n') {
        (n, 1e-9)
    } else if let Some(n) = t.strip_suffix('p') {
        (n, 1e-12)
    } else {
        (t, 1.0)
    };
    let base: f64 = num_str.trim().parse().ok()?;
    let val = base * mult;
    val.is_finite().then_some(val)
}

/// 解析时间输入为微秒（µs）：支持 `5s` / `0.5s` / `500ms` / `10ms` / `250us` / `250µs`；
/// 纯数字默认按 `default_unit_us` 换算（时长默认 ms = 1000，步长默认 ms = 1000）。
pub fn parse_time_us(raw: &str, default_unit_us: f64) -> Option<u64> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    let (num_s, mult) = if let Some(n) = s.strip_suffix("ms").or_else(|| s.strip_suffix("MS")) {
        (n, 1_000.0)
    } else if let Some(n) = s
        .strip_suffix("us")
        .or_else(|| s.strip_suffix("US"))
        .or_else(|| s.strip_suffix("µs"))
        .or_else(|| s.strip_suffix("μs"))
    {
        (n, 1.0)
    } else if let Some(n) = s.strip_suffix('s').or_else(|| s.strip_suffix('S')) {
        (n, 1_000_000.0)
    } else {
        (s, default_unit_us)
    };
    let v: f64 = num_s.trim().parse().ok()?;
    if !v.is_finite() || v <= 0.0 {
        return None;
    }
    Some((v * mult).round().max(1.0) as u64)
}

/// 把微秒格式化为紧凑输入/显示字符串（如 `5s`、`500ms`、`250us`）。
pub fn format_time_compact(us: u64) -> String {
    if us >= 1_000_000 && us % 1_000_000 == 0 {
        format!("{}s", us / 1_000_000)
    } else if us >= 1_000_000 {
        format!("{:.2}s", us as f64 / 1_000_000.0)
    } else if us >= 1_000 && us % 1_000 == 0 {
        format!("{}ms", us / 1_000)
    } else if us >= 1_000 {
        format!("{:.1}ms", us as f64 / 1_000.0)
    } else {
        format!("{us}us")
    }
}

impl Editor {
    /// 返回当前内联编辑文本（带 530ms 闪烁光标，隐藏时用空格占位避免抖动）。
    pub(crate) fn edit_display(&self) -> String {
        if self.edit_select_all {
            format!("[{}]", self.edit_buffer)
        } else if self.cursor_visible {
            format!("{}│", self.edit_buffer)
        } else {
            format!("{} ", self.edit_buffer)
        }
    }

    pub(crate) fn edit_undo_text(&mut self, cx: &mut Context<Self>) {
        if let Some(prev) = self.edit_undo.pop() {
            self.edit_redo.push(std::mem::replace(&mut self.edit_buffer, prev));
            self.edit_select_all = false;
            self.reset_cursor_blink(cx);
            cx.notify();
        }
    }

    pub(crate) fn edit_redo_text(&mut self, cx: &mut Context<Self>) {
        if let Some(next) = self.edit_redo.pop() {
            self.edit_undo.push(std::mem::replace(&mut self.edit_buffer, next));
            self.edit_select_all = false;
            self.reset_cursor_blink(cx);
            cx.notify();
        }
    }

    pub(crate) fn edit_select_all_text(&mut self, cx: &mut Context<Self>) {
        self.edit_select_all = true;
        self.reset_cursor_blink(cx);
        cx.notify();
    }

    /// 重置光标为实心可见并启动 530ms 闪烁循环（离开编辑态或有新按键时旧循环自动退出）。
    pub(crate) fn reset_cursor_blink(&mut self, cx: &mut Context<Self>) {
        self.cursor_visible = true;
        self.cursor_blink_gen = self.cursor_blink_gen.wrapping_add(1);
        let gen = self.cursor_blink_gen;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(std::time::Duration::from_millis(530)).await;
                let keep = this
                    .update(cx, |ed, cx| {
                        if ed.editing_field.is_none() || ed.cursor_blink_gen != gen {
                            return false;
                        }
                        ed.cursor_visible = !ed.cursor_visible;
                        cx.notify();
                        true
                    })
                    .unwrap_or(false);
                if !keep {
                    break;
                }
            }
        })
        .detach();
    }

    /// 开始内联编辑属性面板字段（X / Y / 参数），同时把窗口焦点拉回编辑画布接收键盘输入。
    pub(crate) fn begin_field_edit(&mut self, field: crate::app::editor::EditField, initial: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.editing_field.as_ref() == Some(&field) {
            return;
        }
        if self.editing_field.is_some() {
            self.commit_field_edit(cx);
        }
        self.editing_field = Some(field);
        self.edit_buffer = initial;
        self.edit_undo.clear();
        self.edit_redo.clear();
        self.edit_select_all = false;
        self.reset_cursor_blink(cx);
        window.focus(&self.ui.focus, cx);
        cx.notify();
    }

    /// 提交当前属性面板输入框内容（自动解析工程单位 / 时间单位并写入撤销栈）。
    pub(crate) fn commit_field_edit(&mut self, cx: &mut Context<Self>) {
        let Some(field) = self.editing_field.take() else { return };
        let raw = std::mem::take(&mut self.edit_buffer);
        self.edit_undo.clear();
        self.edit_redo.clear();
        self.edit_select_all = false;
        match field {
            crate::app::editor::EditField::SimDuration => {
                let Some(us) = parse_time_us(&raw, 1_000_000.0) else {
                    self.status = format!("无效数值：{raw}");
                    cx.notify();
                    return;
                };
                let ms = (us / 1_000).max(1);
                self.sim_duration_ms = ms;
                self.scene.sim_duration_ms = Some(ms);
                self.settings.sim_duration_ms = ms;
                crate::app::settings::save(&self.settings);
                self.dirty = true;
                cx.emit(crate::app::events::EditorEvent::SceneEdited);
                cx.notify();
                return;
            }
            crate::app::editor::EditField::SimStep => {
                let Some(us) = parse_time_us(&raw, 1_000.0) else {
                    self.status = format!("无效数值：{raw}");
                    cx.notify();
                    return;
                };
                self.sim_step_us = us;
                self.scene.sim_step_us = Some(us);
                self.settings.sim_step_us = us;
                crate::app::settings::save(&self.settings);
                self.dirty = true;
                cx.emit(crate::app::events::EditorEvent::SceneEdited);
                cx.notify();
                return;
            }
            crate::app::editor::EditField::WifiUrl => {
                let next = raw.trim().to_string();
                if !next.is_empty() {
                    self.devices.wifi_url = next;
                }
                cx.notify();
                return;
            }
            crate::app::editor::EditField::NetName(old) => {
                let next = raw.trim().to_string();
                if !next.is_empty() {
                    self.last_net_label = Some(next.clone());
                }
                if !next.is_empty() && next != old {
                    if self.scene.nets.contains_key(&next) {
                        // 输入了已存在的网名：将当前网络引脚合并到目标网络（实现 KiCad 同名无线标签自动连通！）
                        let before = self.wiring();
                        let was_label = self.scene.label_nets.remove(&old);
                        if let Some(old_refs) = self.scene.nets.remove(&old) {
                            let target = self.scene.nets.entry(next.clone()).or_default();
                            for r in old_refs {
                                if !target.contains(&r) {
                                    target.push(r);
                                }
                            }
                        }
                        self.scene.net_routes.remove(&old);
                        self.scene.net_routes.remove(&next);
                        if was_label {
                            self.scene.label_nets.insert(next.clone());
                        }
                        for s in self.selected_nets.iter_mut() {
                            if s == &old {
                                *s = next.clone();
                            }
                        }
                        self.commit_wiring(before, cx);
                        self.status = format!("{} → {next}", self.t("已通过同名无线标签连通网络"));
                    } else {
                        crate::app::state::rename_net_in(&mut self.scene, &old, &next);
                        for s in self.selected_nets.iter_mut() {
                            if s == &old {
                                *s = next.clone();
                            }
                        }
                        self.push_undo(UndoCmd::RenameNet { before: old, after: next.clone() });
                        self.dirty = true;
                        self.status = format!("已重命名网络为 {next}");
                        cx.emit(crate::app::events::EditorEvent::SceneEdited);
                    }
                }
                cx.notify();
                return;
            }
            crate::app::editor::EditField::ModuleTitle(idx) => {
                if let Some(m) = self.scene.modules.get_mut(idx) {
                    let next = raw.trim().to_string();
                    if !next.is_empty() && next != m.title {
                        m.title = next;
                        self.dirty = true;
                        cx.emit(crate::app::events::EditorEvent::SceneEdited);
                    }
                }
                cx.notify();
                return;
            }
            crate::app::editor::EditField::TextContent(idx) => {
                if let Some(item) = self.scene.texts.get(idx) {
                    let next = raw.trim().to_string();
                    if !next.is_empty() && next != item.text {
                        let before = self.scene.texts.clone();
                        self.scene.texts[idx].text = next;
                        let after = self.scene.texts.clone();
                        self.push_undo(UndoCmd::Texts { before, after });
                        self.dirty = true;
                        cx.emit(crate::app::events::EditorEvent::SceneEdited);
                    }
                }
                cx.notify();
                return;
            }
            crate::app::editor::EditField::TextX(idx) | crate::app::editor::EditField::TextY(idx) => {
                if let Some(v) = parse_engineering_value(&raw) {
                    if idx < self.scene.texts.len() {
                        let before = self.scene.texts.clone();
                        if matches!(field, crate::app::editor::EditField::TextX(_)) {
                            self.scene.texts[idx].x = self.snap(v as f32);
                        } else {
                            self.scene.texts[idx].y = self.snap(v as f32);
                        }
                        let after = self.scene.texts.clone();
                        if before != after {
                            self.push_undo(UndoCmd::Texts { before, after });
                            self.dirty = true;
                            cx.emit(crate::app::events::EditorEvent::SceneEdited);
                        }
                    }
                } else {
                    self.status = format!("无效数值：{raw}");
                }
                cx.notify();
                return;
            }
            crate::app::editor::EditField::ElemFootprint(idx) => {
                if idx < self.scene.elements.len() {
                    let before = self.scene.clone();
                    let t = raw.trim().to_string();
                    self.scene.elements[idx].footprint = if t.is_empty() { None } else { Some(t) };
                    self.push_undo(UndoCmd::SceneSnapshot { before: Box::new(before), after: Box::new(self.scene.clone()) });
                    self.dirty = true;
                    cx.emit(crate::app::events::EditorEvent::SceneEdited);
                }
                cx.notify();
                return;
            }
            crate::app::editor::EditField::ElemLcsc(idx) => {
                if idx < self.scene.elements.len() {
                    let before = self.scene.clone();
                    let t = raw.trim().to_string();
                    self.scene.elements[idx].lcsc = if t.is_empty() { None } else { Some(t) };
                    self.push_undo(UndoCmd::SceneSnapshot { before: Box::new(before), after: Box::new(self.scene.clone()) });
                    self.dirty = true;
                    cx.emit(crate::app::events::EditorEvent::SceneEdited);
                }
                cx.notify();
                return;
            }
            _ => {}
        }
        let Some(val) = parse_engineering_value(&raw) else {
            self.status = format!("无效数值：{raw}");
            cx.notify();
            return;
        };
        match field {
            crate::app::editor::EditField::ElemX(idx) => {
                if let Some(el) = self.scene.elements.get_mut(idx) {
                    let from = (el.x, el.y);
                    let nx = (val as f32).max(0.0);
                    if (nx - el.x).abs() > 1e-3 {
                        el.x = nx;
                        let to = (el.x, el.y);
                        self.push_undo(UndoCmd::Move { idx: vec![idx], from: vec![from], to: vec![to] });
                        self.dirty = true;
                        cx.emit(crate::app::events::EditorEvent::SceneEdited);
                    }
                }
            }
            crate::app::editor::EditField::ElemY(idx) => {
                if let Some(el) = self.scene.elements.get_mut(idx) {
                    let from = (el.x, el.y);
                    let ny = (val as f32).max(0.0);
                    if (ny - el.y).abs() > 1e-3 {
                        el.y = ny;
                        let to = (el.x, el.y);
                        self.push_undo(UndoCmd::Move { idx: vec![idx], from: vec![from], to: vec![to] });
                        self.dirty = true;
                        cx.emit(crate::app::events::EditorEvent::SceneEdited);
                    }
                }
            }
            crate::app::editor::EditField::Param(idx, key) => {
                self.set_element_param(idx, &key, val);
                cx.emit(crate::app::events::EditorEvent::SceneEdited);
            }
            crate::app::editor::EditField::SimDuration
            | crate::app::editor::EditField::SimStep
            | crate::app::editor::EditField::TextContent(_)
            | crate::app::editor::EditField::ModuleTitle(_)
            | crate::app::editor::EditField::TextX(_)
            | crate::app::editor::EditField::TextY(_)
            | crate::app::editor::EditField::NetName(_)
            | crate::app::editor::EditField::WifiUrl
            | crate::app::editor::EditField::ElemFootprint(_)
            | crate::app::editor::EditField::ElemLcsc(_) => unreachable!(),
        }
        cx.notify();
    }

    pub(crate) fn cancel_field_edit(&mut self, cx: &mut Context<Self>) {
        self.editing_field = None;
        self.edit_buffer.clear();
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Library;
    use std::path::PathBuf;

    fn lib() -> Library {
        Library::load(&PathBuf::from("../"))
    }

    #[test]
    fn component_parameter_metadata_is_loaded() {
        let lib = lib();
        let r = lib.get("resistor").expect("resistor 包");
        let spec = r.params.get("resistance").expect("resistance 元数据");
        assert_eq!(spec.unit, "ohm");
        assert!((spec.default - 1000.0).abs() < 1e-9);
        assert_eq!(spec.min, Some(0.001));
        assert!(!spec.description.is_empty(), "resistance 应带描述（属性面板标签用）");
        let led = lib.get("led").expect("led 包");
        let fv = led.params.get("forward_voltage_v").expect("forward_voltage_v 元数据");
        assert_eq!(fv.unit, "V");
        assert_eq!(fv.min, Some(0.5));
        assert_eq!(fv.max, Some(5.0));
    }

    #[test]
    fn format_param_value_units() {
        assert_eq!(format_param_value(330.0, "ohm"), "330.0 Ω");
        assert_eq!(format_param_value(4_700.0, "ohm"), "4.700 kΩ");
        assert_eq!(format_param_value(1e-6, "F"), "1.000 µF");
        assert_eq!(format_param_value(3.3, "V"), "3.300 V");
        assert_eq!(format_param_value(5.0, "%"), "5.0 %");
        assert_eq!(format_param_value(42.0, ""), "42.000");
    }

    #[test]
    fn step_scales_with_magnitude() {
        let mut s = crate::model::library::ParamSpec { default: 1000.0, ..Default::default() };
        assert_eq!(s.step(), 10.0);
        s.default = 5.0;
        assert_eq!(s.step(), 1.0);
        s.default = 0.02;
        assert!((s.step() - 0.002).abs() < 1e-9);
    }

    #[test]
    fn parse_engineering_values_with_si_units_and_hex() {
        assert!((parse_engineering_value("4.7k").unwrap() - 4700.0).abs() < 1e-6);
        assert!((parse_engineering_value("10 kΩ").unwrap() - 10_000.0).abs() < 1e-6);
        assert!((parse_engineering_value("100nF").unwrap() - 1e-7).abs() < 1e-12);
        assert!((parse_engineering_value("10u").unwrap() - 1e-5).abs() < 1e-12);
        assert!((parse_engineering_value("1M").unwrap() - 1_000_000.0).abs() < 1e-6);
        assert!((parse_engineering_value("3.3V").unwrap() - 3.3).abs() < 1e-9);
        assert!((parse_engineering_value("0x3C").unwrap() - 60.0).abs() < 1e-9);
        assert!((parse_engineering_value("540").unwrap() - 540.0).abs() < 1e-9);
        assert!(parse_engineering_value("abc").is_none());
        assert_eq!(parse_time_us("5s", 1_000_000.0), Some(5_000_000));
        assert_eq!(parse_time_us("500ms", 1_000.0), Some(500_000));
        assert_eq!(parse_time_us("0.5s", 1_000_000.0), Some(500_000));
        assert_eq!(parse_time_us("250us", 1_000.0), Some(250));
        assert_eq!(parse_time_us("5", 1_000_000.0), Some(5_000_000));
        assert_eq!(parse_time_us("500", 1_000.0), Some(500_000));
    }
}
