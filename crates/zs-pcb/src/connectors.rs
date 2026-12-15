//! 工业标准板载接插件封装生成器（KiCad / 嘉立创 EDA 冲突与板外模组映射策略）。
//!
//! 当原理图元件为**板外模组**（如 `OV2640` 摄像头、`RC522` 读卡器、`4×4` 薄膜键盘、扬声器、电磁锁）
//! 或**未指定专属 IC 封装的自定义元件**时，禁止在 PCB 上放“黑砖块”，而是按引脚数与用途自动映射为真实工业接插件：
//! - `PinHeader1x`：1×N 2.54mm 单排针（THT，1.0mm 钻孔）
//! - `PinSocket1x`：1×N 2.54mm 单排母（THT，1.0mm 钻孔）
//! - `PinHeader2x`：2×M 2.54mm 双排针（THT，1.0mm 钻孔）
//! - `FpcZif`：N-Pin 0.5mm 间距翻盖软排线座（SMD，带左右金属固定耳）
//! - `JstPh`：N-Pin 2.0mm 白色防呆插座（THT，0.8mm 钻孔）
//! - `ScrewTerminal`：N-Pin 5.08mm KF301 螺丝接线端子（THT，1.3mm 钻孔）

use crate::{PadLayer, PcbPad};

/// 标准板载接插件族。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectorKind {
    PinHeader1x,
    PinSocket1x,
    PinHeader2x,
    FpcZif,
    JstPh,
    ScrewTerminal,
}

impl ConnectorKind {
    pub fn all() -> &'static [Self] {
        &[
            Self::PinHeader1x,
            Self::PinSocket1x,
            Self::PinHeader2x,
            Self::FpcZif,
            Self::JstPh,
            Self::ScrewTerminal,
        ]
    }

    /// 根据封装名称字符串识别是否属于标准接插件族。
    pub fn detect_from_name(fp_name: &str) -> Option<Self> {
        let u = fp_name.to_ascii_uppercase();
        if u.contains("FPC") || u.contains("FFC") || u.contains("ZIF") {
            Some(Self::FpcZif)
        } else if u.contains("KF301") || u.contains("TERMINAL") || u.contains("SCREW") || u.contains("5.08") {
            Some(Self::ScrewTerminal)
        } else if u.contains("JST") || u.contains("PH2") || u.contains("PH-") || u.contains("XH") {
            Some(Self::JstPh)
        } else if u.contains("PINSOCKET") || u.contains("SOCKET") || u.contains("FEMALE") {
            Some(Self::PinSocket1x)
        } else if u.contains("2X") && (u.contains("HEADER") || u.contains("HDR") || u.contains("PIN")) {
            Some(Self::PinHeader2x)
        } else if u.contains("PINHEADER") || u.contains("HEADER") || u.contains("HDR-") || u.contains("1X") {
            Some(Self::PinHeader1x)
        } else {
            None
        }
    }

    /// 针对板外模组或未知封装的智能默认接插件推荐（参考 KiCad / 嘉立创工程规范）。
    pub fn recommend_for_component(component: &str, pin_count: usize) -> Option<Self> {
        let c = component.to_ascii_lowercase();
        if c.contains("ov2640") || c.contains("camera") || c.contains("lcd") || c.contains("tft") || c.contains("oled") {
            return Some(if pin_count >= 10 { Self::FpcZif } else { Self::PinHeader1x });
        }
        if c.contains("rc522") || c.contains("rfid") || c.contains("nrf24") || c.contains("lora") {
            return Some(Self::PinSocket1x);
        }
        if c.contains("keypad") || c.contains("matrix") {
            return Some(Self::PinHeader1x);
        }
        if c.contains("speaker") || c.contains("motor") || c.contains("fan") {
            return Some(Self::JstPh);
        }
        if c.contains("solenoid") || c.contains("lock") || c.contains("dc-source") || c.contains("power-in") {
            return Some(Self::ScrewTerminal);
        }
        None
    }

    /// 通用缺失封装按引脚数自动兜底（绝不生成黑砖块）。
    pub fn fallback_by_pins(pin_count: usize) -> Self {
        match pin_count {
            0..=2 => Self::JstPh,
            3..=10 => Self::PinHeader1x,
            11..=16 => Self::PinHeader2x,
            _ => Self::FpcZif,
        }
    }
}

/// 生成标准接插件的真实封装名、板体尺寸 `[w, h]`、3D 尺寸 `[w, h, z]` 与精确焊盘列表。
pub fn build_connector_footprint(
    kind: ConnectorKind,
    pins: &[(String, String)], // (pin_id, net_name)
) -> (String, [f32; 2], [f32; 3], Vec<PcbPad>) {
    let n = pins.len().max(2);
    let mut pads = Vec::with_capacity(n + 2);

    match kind {
        ConnectorKind::PinHeader1x | ConnectorKind::PinSocket1x => {
            let pitch = 2.54f32;
            let bw = n as f32 * pitch;
            let bh = 2.54f32;
            let h3d = if kind == ConnectorKind::PinSocket1x { 8.5 } else { 8.2 };
            let x0 = -((n as f32 - 1.0) * pitch * 0.5);
            for i in 0..n {
                let (pid, net) = pins
                    .get(i)
                    .cloned()
                    .unwrap_or_else(|| (format!("{}", i + 1), String::new()));
                pads.push(PcbPad {
                    pin: pid,
                    net,
                    x: x0 + i as f32 * pitch,
                    y: 0.0,
                    w: 1.70,
                    h: 1.70,
                    layer: PadLayer::Through,
                    drill_mm: 1.00,
                    slot_len_mm: 0.0,
                });
            }
            let prefix = if kind == ConnectorKind::PinSocket1x {
                "PinSocket"
            } else {
                "PinHeader"
            };
            (format!("{prefix}_1x{n}_P2.54mm"), [bw, bh], [bw, bh, h3d], pads)
        }
        ConnectorKind::PinHeader2x => {
            let cols = (n + 1) / 2;
            let pitch = 2.54f32;
            let bw = cols as f32 * pitch;
            let bh = 5.08f32;
            let x0 = -((cols as f32 - 1.0) * pitch * 0.5);
            for i in 0..n {
                let col = i / 2;
                let row = i % 2;
                let (pid, net) = pins
                    .get(i)
                    .cloned()
                    .unwrap_or_else(|| (format!("{}", i + 1), String::new()));
                pads.push(PcbPad {
                    pin: pid,
                    net,
                    x: x0 + col as f32 * pitch,
                    y: if row == 0 { -1.27 } else { 1.27 },
                    w: 1.65,
                    h: 1.65,
                    layer: PadLayer::Through,
                    drill_mm: 1.00,
                    slot_len_mm: 0.0,
                });
            }
            (format!("PinHeader_2x{cols}_P2.54mm"), [bw, bh], [bw, bh, 8.2], pads)
        }
        ConnectorKind::FpcZif => {
            let pitch = 0.50f32;
            let span = (n as f32 - 1.0) * pitch;
            let bw = span + 5.6;
            let bh = 4.6f32;
            let x0 = -span * 0.5;
            for i in 0..n {
                let (pid, net) = pins
                    .get(i)
                    .cloned()
                    .unwrap_or_else(|| (format!("{}", i + 1), String::new()));
                pads.push(PcbPad {
                    pin: pid,
                    net,
                    x: x0 + i as f32 * pitch,
                    y: -1.85,
                    w: 0.30,
                    h: 1.35,
                    layer: PadLayer::Top,
                    drill_mm: 0.0,
                    slot_len_mm: 0.0,
                });
            }
            // 左右 2 个 SMT 金属固定耳焊盘
            for (mi, mx) in [-(span * 0.5 + 1.85), span * 0.5 + 1.85].into_iter().enumerate() {
                pads.push(PcbPad {
                    pin: format!("MP{}", mi + 1),
                    net: String::new(),
                    x: mx,
                    y: 0.90,
                    w: 1.60,
                    h: 2.20,
                    layer: PadLayer::Top,
                    drill_mm: 0.0,
                    slot_len_mm: 0.0,
                });
            }
            (format!("FPC-{n}P-0.5mm"), [bw, bh], [bw, bh, 2.0], pads)
        }
        ConnectorKind::JstPh => {
            let pitch = 2.00f32;
            let bw = (n as f32 - 1.0) * pitch + 3.9;
            let bh = 4.50f32;
            let x0 = -((n as f32 - 1.0) * pitch * 0.5);
            for i in 0..n {
                let (pid, net) = pins
                    .get(i)
                    .cloned()
                    .unwrap_or_else(|| (format!("{}", i + 1), String::new()));
                pads.push(PcbPad {
                    pin: pid,
                    net,
                    x: x0 + i as f32 * pitch,
                    y: 0.0,
                    w: 1.35,
                    h: 1.35,
                    layer: PadLayer::Through,
                    drill_mm: 0.80,
                    slot_len_mm: 0.0,
                });
            }
            (format!("JST-PH-{n}P-2.0mm"), [bw, bh], [bw, bh, 6.0], pads)
        }
        ConnectorKind::ScrewTerminal => {
            let pitch = 5.08f32;
            let bw = n as f32 * pitch + 0.8;
            let bh = 7.60f32;
            let x0 = -((n as f32 - 1.0) * pitch * 0.5);
            for i in 0..n {
                let (pid, net) = pins
                    .get(i)
                    .cloned()
                    .unwrap_or_else(|| (format!("{}", i + 1), String::new()));
                pads.push(PcbPad {
                    pin: pid,
                    net,
                    x: x0 + i as f32 * pitch,
                    y: 0.0,
                    w: 2.40,
                    h: 2.40,
                    layer: PadLayer::Through,
                    drill_mm: 1.30,
                    slot_len_mm: 0.0,
                });
            }
            (format!("KF301-{n}P-5.08mm"), [bw, bh], [bw, bh, 10.2], pads)
        }
    }
}
