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
}
