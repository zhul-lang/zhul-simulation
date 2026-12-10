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

#[cfg(test)]
mod tests {
    use super::*;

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
}
