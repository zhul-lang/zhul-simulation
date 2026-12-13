//! 子图（层级图纸）：画布上的 sheet 对象 + 端口，双击进入子场景。

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PortSide {
    Left,
    Right,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SheetPort {
    pub name: String,
    /// 端口连接的网名（父图侧）
    #[serde(default)]
    pub net: String,
    pub side: PortSide,
    /// 沿边偏移（0..1，相对高度）
    #[serde(default)]
    pub offset: f32,
}

fn default_w() -> f32 {
    280.0
}
fn default_h() -> f32 {
    180.0
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SheetRef {
    pub id: String,
    pub name: String,
    /// 子场景文件（相对当前场景目录）
    pub path: String,
    pub x: f32,
    pub y: f32,
    #[serde(default = "default_w")]
    pub w: f32,
    #[serde(default = "default_h")]
    pub h: f32,
    #[serde(default)]
    pub ports: Vec<SheetPort>,
}

impl SheetRef {
    pub fn rect(&self) -> (f32, f32, f32, f32) {
        (self.x, self.y, self.x + self.w, self.y + self.h)
    }

    pub fn port_pos(&self, p: &SheetPort) -> (f32, f32) {
        let y = self.y + self.h * p.offset.clamp(0.0, 1.0);
        match p.side {
            PortSide::Left => (self.x, y),
            PortSide::Right => (self.x + self.w, y),
        }
    }

    pub fn contains(&self, w: (f32, f32)) -> bool {
        let (x0, y0, x1, y1) = self.rect();
        w.0 >= x0 && w.0 <= x1 && w.1 >= y0 && w.1 <= y1
    }
}

fn is_global_power_net(name: &str) -> bool {
    let u = name.to_ascii_uppercase();
    matches!(
        u.as_str(),
        "GND" | "AGND" | "DGND" | "PGND" | "VSS" | "VCC" | "VDD" | "V33" | "3V3" | "V5" | "5V" | "V12" | "12V"
    )
}

/// 将包含层级子图（`subsheets`）的场景递归展平为单一可仿真/可导出网表的 `Scene`。
///
/// - 子图端口 `port.name` 映射到父图对应的 `port.net`；
/// - 全局电源/地网（`GND`/`V33`/`V5`/`VCC` 等）跨页自动合网；
/// - 其余子图内部网络按 `<sheet_id>/<net>` 隔离命名，器件按 `<sheet_id>_<el_id>` 隔离命名；
/// - 自动检测循环引用并保护最大递归深度（8 层）。
pub fn flatten_hierarchy(
    root: &crate::model::scene::Scene,
    base_dir: &std::path::Path,
) -> Result<crate::model::scene::Scene, String> {
    let mut visited = std::collections::BTreeSet::new();
    flatten_inner(root, base_dir, &mut visited, 0)
}

fn flatten_inner(
    root: &crate::model::scene::Scene,
    base_dir: &std::path::Path,
    visited: &mut std::collections::BTreeSet<std::path::PathBuf>,
    depth: usize,
) -> Result<crate::model::scene::Scene, String> {
    if root.subsheets.is_empty() {
        return Ok(root.clone());
    }
    if depth >= 8 {
        return Err("层级子图嵌套深度超过上限 (8)".into());
    }
    let mut flat = root.clone();
    flat.subsheets.clear();

    for sub in &root.subsheets {
        let child_path = base_dir.join(&sub.path);
        let canon = child_path.canonicalize().unwrap_or_else(|_| child_path.clone());
        if !visited.insert(canon.clone()) {
            return Err(format!("检测到子图循环引用: {}", sub.path));
        }
        let child_raw = crate::model::scene::Scene::load(&child_path)
            .map_err(|e| format!("无法加载子图 {} ({}): {e}", sub.id, sub.path))?;
        let child_dir = child_path.parent().unwrap_or(base_dir);
        let child = flatten_inner(&child_raw, child_dir, visited, depth + 1)?;
        visited.remove(&canon);

        // 端口映射：子图网名 -> 父图网名
        let mut port_map: std::collections::BTreeMap<String, String> = std::collections::BTreeMap::new();
        for p in &sub.ports {
            if !p.name.is_empty() && !p.net.is_empty() {
                port_map.insert(p.name.clone(), p.net.clone());
            }
        }
        let remap_net = |n: &str| -> String {
            if let Some(parent_net) = port_map.get(n) {
                parent_net.clone()
            } else if is_global_power_net(n) {
                n.to_string()
            } else {
                format!("{}/{n}", sub.id)
            }
        };

        // 合并子图元件（位号加子图前缀防冲突）
        for el in &child.elements {
            let mut nel = el.clone();
            nel.id = format!("{}_{}", sub.id, el.id);
            nel.pins = el.pins.iter().map(|(k, v)| (k.clone(), remap_net(v))).collect();
            flat.elements.push(nel);
        }

        // 合并子图网络（端点引用同步加子图前缀）
        for (net_name, refs) in &child.nets {
            let target_net = remap_net(net_name);
            let entry = flat.nets.entry(target_net).or_default();
            for r in refs {
                let mapped_ref = if let Some((id, pin)) = r.split_once('.') {
                    format!("{}_{}.{pin}", sub.id, id)
                } else {
                    format!("{}_{r}", sub.id)
                };
                if !entry.contains(&mapped_ref) {
                    entry.push(mapped_ref);
                }
            }
        }
    }
    Ok(flat)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::scene::Scene;

    fn sheet() -> SheetRef {
        SheetRef {
            id: "S1".into(),
            name: "电源".into(),
            path: "power.zsch.json".into(),
            x: 100.0,
            y: 100.0,
            w: 200.0,
            h: 100.0,
            ports: vec![
                SheetPort { name: "VIN".into(), net: "V33".into(), side: PortSide::Left, offset: 0.25 },
                SheetPort { name: "GND".into(), net: "GND".into(), side: PortSide::Right, offset: 0.75 },
            ],
        }
    }

    #[test]
    fn rect_ports_and_hit() {
        let s = sheet();
        assert_eq!(s.rect(), (100.0, 100.0, 300.0, 200.0));
        assert_eq!(s.port_pos(&s.ports[0]), (100.0, 125.0));
        assert_eq!(s.port_pos(&s.ports[1]), (300.0, 175.0));
        assert!(s.contains((150.0, 150.0)));
        assert!(!s.contains((350.0, 150.0)));
    }

    #[test]
    fn flatten_hierarchy_merges_ports_and_scopes_internal_nets() {
        let dir = std::env::temp_dir().join(format!("zs_flatten_test_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let child_json = r#"{
            "format": "zsch",
            "sheet": { "w": 800, "h": 600, "grid": 20 },
            "elements": [{
                "id": "R1",
                "component": "resistor",
                "x": 0.0,
                "y": 0.0,
                "pins": { "a": "VIN", "b": "MID" }
            }],
            "nets": { "VIN": ["R1.a"], "MID": ["R1.b"] }
        }"#;
        let child: Scene = serde_json::from_str(child_json).unwrap();
        child.save(&dir.join("power.zsch.json")).unwrap();

        let mut root: Scene = serde_json::from_str(r#"{"format":"zsch","sheet":{"w":800,"h":600,"grid":20},"elements":[],"nets":{"V33":["U1.vcc"]}}"#).unwrap();
        root.subsheets.push(sheet());

        let flat = flatten_hierarchy(&root, &dir).unwrap();
        assert!(flat.subsheets.is_empty());
        assert!(flat.elements.iter().any(|e| e.id == "S1_R1"));
        let v33 = flat.nets.get("V33").unwrap();
        assert!(v33.contains(&"U1.vcc".to_string()));
        assert!(v33.contains(&"S1_R1.a".to_string()));
        assert_eq!(flat.nets.get("S1/MID").unwrap(), &vec!["S1_R1.b".to_string()]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
