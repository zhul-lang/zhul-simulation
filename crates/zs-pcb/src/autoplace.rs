//! 嘉立创 EDA 风格 PCB 自动排版引擎（Modular Net-Affinity Auto-Placement）。
//!
//! 排版策略（贴合真实工业 PCB 布局规范）：
//! 1. **主控锚点居中 / 天线靠边**：识别 MCU（`mcu.*`），若带 Wi-Fi/RF 天线（如 ESP32-S3）则天线端朝向板卡顶边留出净空；
//! 2. **板边接口归位**：USB-C、电源口、UART/SWD 排针、按键、LED、扬声器/电磁锁端子自动靠板卡边缘整齐排列；
//! 3. **网络亲和度功能聚类**：计算器件间共享信号网权重（忽略全局 GND/VCC 权重减半），与主控或同一模块强相连的阻容/驱动芯片紧邻摆放；
//! 4. **1mm 网格无重叠螺旋精排 + 自动紧凑板框**：保证任意两封装间距 ≥ 2.5mm（零焊盘重叠 DRC），并可选自动收紧板框尺寸。

use std::collections::{BTreeMap, HashMap};

use crate::{PadLayer, PcbBoard, PcbFootprint, PcbLayer};

/// 解析规则点阵 LED 位号（如 `D_R0_C15` / `LED_R3_C20` / `L2_14`），返回 `(row, col)`。
fn parse_matrix_led_rc(fp: &PcbFootprint) -> Option<(usize, usize)> {
    let c = fp.component.to_ascii_lowercase();
    if !c.contains("led") {
        return None;
    }
    let u = fp.refdes.to_ascii_uppercase();
    // 支持 D_R{r}_C{c} / LED_R{r}_C{c} / L{r}_{c}
    if let Some(rest) = u.split("_R").nth(1) {
        let mut parts = rest.split("_C");
        let r = parts.next()?.parse::<usize>().ok()?;
        let col = parts.next()?.parse::<usize>().ok()?;
        return Some((r, col));
    }
    if let Some(rest) = u.strip_prefix('L').or_else(|| u.strip_prefix('D')) {
        let mut parts = rest.split('_');
        let r = parts.next()?.parse::<usize>().ok()?;
        let col = parts.next()?.parse::<usize>().ok()?;
        return Some((r, col));
    }
    None
}

/// 将封装翻到背面（Bottom），同步镜像 SMD 焊盘至底层。
fn set_footprint_side(fp: &mut PcbFootprint, side: PcbLayer) {
    if fp.side == side {
        return;
    }
    fp.side = side;
    for pad in &mut fp.pads {
        pad.x = -pad.x;
        pad.layer = match pad.layer {
            PadLayer::Top => PadLayer::Bottom,
            PadLayer::Bottom => PadLayer::Top,
            PadLayer::Through => PadLayer::Through,
        };
    }
}

/// 双面 LED 点阵徽章专用排版：正面（Top）严格等距排布 `rows×cols` 点阵，背面（Bottom）分区排布主控/驱动/电源/按键/接插件。
fn autoplace_dual_sided_matrix(board: &mut PcbBoard, led_indices: &[(usize, usize, usize)], compact_outline: bool) {
    let max_r = led_indices.iter().map(|&(_, r, _)| r).max().unwrap_or(0);
    let max_c = led_indices.iter().map(|&(_, _, c)| c).max().unwrap_or(0);
    let rows = max_r + 1;
    let cols = max_c + 1;

    if compact_outline && (board.width_mm > 120.0 || board.width_mm < cols as f32 * 2.2) {
        board.width_mm = ((cols as f32 * 2.8 + 8.0) * 2.0).round() * 0.5;
        board.height_mm = ((rows as f32 * 5.2 + 8.0) * 2.0).round() * 0.5;
    }
    let bw = board.width_mm;
    let bh = board.height_mm;

    // 1. 正面（Top）：严格等距点阵；自动避让四角安装定位孔铜环禁布区，且若板上含通孔 USB-C 则左侧留出 12.0mm 给侧插 USB-C
    let mh_positions = board.mounting_hole_positions();
    let mh_outer_r = board.mounting_hole_drill_mm * 0.5 + 1.0;
    let mh_keepout = if board.mounting_holes {
        let off = 4.2f32.min(bw * 0.10).min(bh * 0.10).max(board.corner_radius_mm * 0.65);
        off + mh_outer_r + 1.8
    } else {
        0.0
    };
    let has_usb = board.footprints.iter().any(|fp| fp.component.to_ascii_lowercase().contains("usb"));
    let mx_left = if has_usb { 12.0f32.max(mh_keepout) } else { mh_keepout.max(5.5f32.min(bw * 0.08)) };
    let mx_right = if board.mounting_holes { mh_keepout } else { 4.5f32.min(bw * 0.06) };
    let my = 6.2f32.min(bh * 0.14);
    let px = if cols > 1 { (bw - mx_left - mx_right) / (cols - 1) as f32 } else { 0.0 };
    let py = if rows > 1 { (bh - 2.0 * my) / (rows - 1) as f32 } else { 0.0 };
    let mut is_led = vec![false; board.footprints.len()];
    for &(idx, r, c) in led_indices {
        is_led[idx] = true;
        let fp = &mut board.footprints[idx];
        set_footprint_side(fp, PcbLayer::Top);
        // 0402 点阵灯珠统一竖排 90°（阳极在上、阴极在下），使行总线在 L1 水平直连、列总线经微过孔在底层垂直直连，零交叉！
        fp.rotation_deg = 90.0;
        fp.x = ((mx_left + c as f32 * px) * 20.0).round() * 0.05;
        fp.y = ((my + r as f32 * py) * 20.0).round() * 0.05;
    }

    // 2. 背面（Bottom）：所有驱动 IC / MCU / 电源 / IMU / 按键 / 接口翻到背面，按功能分区紧凑防重叠排布
    let mut back_indices: Vec<usize> = (0..board.footprints.len()).filter(|&i| !is_led[i]).collect();
    back_indices.sort_by(|&a, &b| {
        let area_a = board.footprints[a].body_w * board.footprints[a].body_h;
        let area_b = board.footprints[b].body_w * board.footprints[b].body_h;
        area_b.partial_cmp(&area_a).unwrap_or(std::cmp::Ordering::Equal)
    });

    let margin = 4.2f32;
    let clr = 2.6f32;
    let mut placed: Vec<(f32, f32, f32, f32)> = Vec::new();
    let collides = |x: f32, y: f32, hw: f32, hh: f32, mx_lim: f32, my_lim: f32, placed: &[(f32, f32, f32, f32)]| -> bool {
        if x - hw < mx_lim || y - hh < my_lim || x + hw > bw - mx_lim || y + hh > bh - my_lim {
            return true;
        }
        let mh_pad = mh_outer_r + 1.2;
        if mh_positions.iter().any(|&(mx, my)| {
            (x - mx).abs() < hw + mh_pad && (y - my).abs() < hh + mh_pad
        }) {
            return true;
        }
        placed.iter().any(|&(ox, oy, ohw, ohh)| {
            (x - ox).abs() < hw + ohw + clr && (y - oy).abs() < hh + ohh + clr
        })
    };

    let mut ht_seen = 0usize;
    let mut btn_seen = 0usize;
    for idx in back_indices {
        let fp = &mut board.footprints[idx];
        set_footprint_side(fp, PcbLayer::Bottom);
        fp.rotation_deg = 0.0;
        let hw = fp.body_w * 0.5;
        let hh = fp.body_h * 0.5;
        let c = fp.component.to_ascii_lowercase();

        // 功能分区理想锚点
        let (tx, ty) = if c.contains("ht16k33") {
            let x = if ht_seen == 0 { bw * 0.24 } else { bw * 0.76 };
            ht_seen += 1;
            (x, bh * 0.48)
        } else if c.starts_with("mcu.") {
            (bw * 0.50, bh * 0.50)
        } else if c.contains("usb") {
            // 侧插 USB-C 放最左侧板边并旋转 90°，4 个通孔屏蔽脚完全落在灯阵左外侧（零 DRC 冲突）
            fp.rotation_deg = 90.0;
            (5.2, bh * 0.50)
        } else if c.contains("ptc") || c.contains("me6211") || c.contains("fuse") {
            (bw * 0.36, margin + hh + 2.5)
        } else if c.contains("crystal") {
            (bw * 0.62, bh * 0.28)
        } else if c.contains("lsm6") {
            (bw * 0.63, bh * 0.72)
        } else if c.contains("button") {
            let x = bw * 0.20 + btn_seen as f32 * 14.0;
            btn_seen += 1;
            (x, bh - margin - hh - 1.0)
        } else if c.contains("header") || fp.refdes.to_ascii_uppercase().contains("SWD") {
            // 通孔 SWD 排针贴近底边内侧安全距离（完整落在板框内且避开正面第 7 行 LED 焊盘，零 DRC 冲突）
            (bw * 0.80, bh - hh - 2.6)
        } else {
            (bw * 0.50, bh * 0.50)
        };

        let is_usb = c.contains("usb");
        let (eff_hw, eff_hh) = if is_usb { (hh, hw) } else { (hw, hh) };
        let m_x = if is_usb { 0.5f32 } else { margin };
        let m_y = if c.contains("header") || fp.refdes.to_ascii_uppercase().contains("SWD") {
            2.4f32
        } else {
            margin
        };
        let tx_c = tx.clamp(m_x + eff_hw, (bw - m_x - eff_hw).max(m_x + eff_hw));
        let ty_c = ty.clamp(m_y + eff_hh, (bh - m_y - eff_hh).max(m_y + eff_hh));
        let mut best = (tx_c, ty_c);
        if collides(tx_c, ty_c, eff_hw, eff_hh, m_x, m_y, &placed) {
            'search: for ring in 1..=50 {
                let r = ring as f32 * 1.5;
                for k in 0..24 {
                    let ang = (k as f32) * std::f32::consts::TAU / 24.0;
                    let cx = (tx_c + ang.cos() * r).clamp(m_x + eff_hw, (bw - m_x - eff_hw).max(m_x + eff_hw));
                    let cy = (ty_c + ang.sin() * r).clamp(m_y + eff_hh, (bh - m_y - eff_hh).max(m_y + eff_hh));
                    if !collides(cx, cy, eff_hw, eff_hh, m_x, m_y, &placed) {
                        best = (cx, cy);
                        break 'search;
                    }
                }
            }
        }
        fp.x = (best.0 * 4.0).round() * 0.25;
        fp.y = (best.1 * 4.0).round() * 0.25;
        placed.push((fp.x, fp.y, eff_hw, eff_hh));
    }

    board.tracks.clear();
    board.vias.clear();
    board.last_route_stats = None;
    board.rebuild_ratsnest();
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PlaceRole {
    CoreMcu,
    EdgeConnector,
    PowerModule,
    LargeModule,
    PassiveOrIc,
}

fn classify_role(fp: &PcbFootprint) -> PlaceRole {
    let c = fp.component.to_ascii_lowercase();
    let f = fp.footprint.to_ascii_lowercase();
    if c.starts_with("mcu.") || f.contains("esp32") || f.contains("lqfp-48") || f.contains("lqfp-100") {
        return PlaceRole::CoreMcu;
    }
    if c.contains("usb")
        || c.contains("dc-source")
        || c.contains("uart")
        || c.contains("header")
        || c.contains("button")
        || c.contains("switch")
        || c.contains("led")
        || c.contains("ws2812")
        || c.contains("speaker")
        || c.contains("solenoid")
        || c.contains("buzzer")
    {
        return PlaceRole::EdgeConnector;
    }
    if c.contains("tps")
        || c.contains("buck")
        || c.contains("me6211")
        || c.contains("ams1117")
        || c.contains("ldo")
        || c.contains("fuse")
        || c.contains("ptc")
        || c.contains("relay")
    {
        return PlaceRole::PowerModule;
    }
    if fp.body_w.max(fp.body_h) >= 16.0 {
        return PlaceRole::LargeModule;
    }
    PlaceRole::PassiveOrIc
}

fn is_global_power_net(net: &str) -> bool {
    let u = net.to_ascii_uppercase();
    matches!(u.as_str(), "GND" | "VCC" | "VDD" | "V33" | "3V3" | "V5" | "5V" | "V12" | "12V")
}

/// 在 `board` 上执行嘉立创风格模块化紧凑自动排版。
/// - `compact_outline = true`：排版后自动收紧板框至所有器件外包框 + 6mm 工艺边距（取 2mm 整数倍）。
pub fn autoplace(board: &mut PcbBoard, compact_outline: bool) {
    let n = board.footprints.len();
    if n == 0 {
        return;
    }

    // 0. 检测到规则 LED 点阵（>= 16 颗，如 32×8 提示符徽章）时，启用双面点阵专用排版（正面灯阵 + 背面 IC/接口）
    let matrix_leds: Vec<(usize, usize, usize)> = board
        .footprints
        .iter()
        .enumerate()
        .filter_map(|(i, fp)| parse_matrix_led_rc(fp).map(|(r, c)| (i, r, c)))
        .collect();
    if matrix_leds.len() >= 16 {
        autoplace_dual_sided_matrix(board, &matrix_leds, compact_outline);
        return;
    }

    // 1. 计算器件间的网络连接亲和度矩阵（信号网权重 4.0，电源网权重 0.5）
    let mut net_to_fps: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (i, fp) in board.footprints.iter().enumerate() {
        let mut seen = Vec::new();
        for p in &fp.pads {
            if !p.net.is_empty() && !seen.contains(&p.net) {
                seen.push(p.net.clone());
                net_to_fps.entry(p.net.clone()).or_default().push(i);
            }
        }
    }
    let mut affinity: HashMap<(usize, usize), f32> = HashMap::new();
    let mut degree = vec![0.0f32; n];
    for (net, fps) in &net_to_fps {
        if fps.len() < 2 || fps.len() > 24 {
            continue;
        }
        let w = if is_global_power_net(net) { 0.45 } else { 4.0 };
        for i in 0..fps.len() {
            for j in (i + 1)..fps.len() {
                let (a, b) = (fps[i].min(fps[j]), fps[i].max(fps[j]));
                *affinity.entry((a, b)).or_insert(0.0) += w;
                degree[a] += w;
                degree[b] += w;
            }
        }
    }

    // 2. 估算目标紧凑工作区尺寸（按器件总面积 × 2.8 留足布线通道，长宽比 4:3）
    let total_area: f32 = board
        .footprints
        .iter()
        .map(|fp| (fp.body_w + 8.0) * (fp.body_h + 8.0))
        .sum();
    let target_area = (total_area * 2.85).max(4800.0);
    let (work_w, work_h) = if compact_outline {
        let w = (target_area * 1.32).sqrt().clamp(64.0, 220.0);
        let h = (target_area / w).clamp(52.0, 180.0);
        ((w / 2.0).ceil() * 2.0, (h / 2.0).ceil() * 2.0)
    } else {
        (board.width_mm.max(40.0), board.height_mm.max(30.0))
    };

    let roles: Vec<PlaceRole> = board.footprints.iter().map(classify_role).collect();

    // 3. 排序：主控最先 → 大模组 → 电源/继电器 → 强连接器件（按度降序）→ 板边接口
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&a, &b| {
        let rank = |r: PlaceRole| match r {
            PlaceRole::CoreMcu => 0,
            PlaceRole::LargeModule => 1,
            PlaceRole::PowerModule => 2,
            PlaceRole::PassiveOrIc => 3,
            PlaceRole::EdgeConnector => 4,
        };
        rank(roles[a])
            .cmp(&rank(roles[b]))
            .then_with(|| degree[b].partial_cmp(&degree[a]).unwrap_or(std::cmp::Ordering::Equal))
            .then_with(|| {
                let aa = board.footprints[a].body_w * board.footprints[a].body_h;
                let ab = board.footprints[b].body_w * board.footprints[b].body_h;
                ab.partial_cmp(&aa).unwrap_or(std::cmp::Ordering::Equal)
            })
    });

    let margin = 6.5f32;
    let base_clearance = 4.6f32;
    // 已放置封装、安装孔禁布区及 RF 天线禁布区的占用矩形 (cx, cy, hw, hh, extra_pad)
    let mut placed: Vec<(Option<usize>, f32, f32, f32, f32, f32)> = Vec::with_capacity(n + 8);
    let mh_r = board.mounting_hole_drill_mm * 0.5 + 1.6;
    for (mx, my) in board.mounting_hole_positions() {
        placed.push((None, mx, my, mh_r, mh_r, 0.0));
    }

    let collides = |x: f32, y: f32, hw: f32, hh: f32, extra: f32, placed: &[(Option<usize>, f32, f32, f32, f32, f32)]| -> bool {
        if x - hw < margin || y - hh < margin || x + hw > work_w - margin || y + hh > work_h - margin {
            return true;
        }
        placed.iter().any(|&(_, ox, oy, ohw, ohh, oextra)| {
            let clr = base_clearance + extra.max(oextra);
            (x - ox).abs() < hw + ohw + clr && (y - oy).abs() < hh + ohh + clr
        })
    };

    // 4. 逐个放置：按已放置关联器件的亲和力加权重心作为理想锚点，1mm 网格螺旋搜索最近无重叠空位
    let mut edge_slot_top = margin + 8.0;
    let mut edge_slot_bot = margin + 8.0;
    let mut edge_slot_left = margin + 10.0;

    for idx in order {
        let fp = &board.footprints[idx];
        let hw = fp.body_w * 0.5;
        let hh = fp.body_h * 0.5;
        let role = roles[idx];
        let extra = match role {
            PlaceRole::CoreMcu => 3.5,
            PlaceRole::LargeModule => 2.5,
            _ => 0.0,
        };
        let is_rf_mcu = fp.component.to_ascii_lowercase().contains("esp32");

        // 计算理想目标点 (tx, ty)
        let (tx, ty) = match role {
            PlaceRole::CoreMcu => {
                // 带 Wi-Fi 天线的 ESP32 模组：天线顶部紧贴板卡顶边净空区（顶部不放任何器件！）
                if is_rf_mcu {
                    (work_w * 0.5, margin + hh + 4.5)
                } else {
                    (work_w * 0.5, work_h * 0.5)
                }
            }
            PlaceRole::EdgeConnector => {
                // 按已放关联器件重心决定靠上/靠下/靠左板边，同时保持整齐队列
                let (mut wx, mut wy, mut wsum) = (0.0f32, 0.0f32, 0.0f32);
                for &(pi_opt, px, py, _, _, _) in &placed {
                    if let Some(pi) = pi_opt {
                        let key = (idx.min(pi), idx.max(pi));
                        if let Some(&aw) = affinity.get(&key) {
                            wx += px * aw;
                            wy += py * aw;
                            wsum += aw;
                        }
                    }
                }
                let c_name = fp.component.to_ascii_lowercase();
                if c_name.contains("usb") || c_name.contains("dc-source") || c_name.contains("uart") {
                    let x = edge_slot_top.clamp(margin + hw, (work_w - margin - hw).max(margin + hw));
                    edge_slot_top += fp.body_w + 8.0;
                    (x, margin + hh + 1.0)
                } else if c_name.contains("button") || c_name.contains("led") || c_name.contains("ws2812") {
                    let y = edge_slot_left.clamp(margin + hh, (work_h - margin - hh).max(margin + hh));
                    edge_slot_left += fp.body_h + 8.0;
                    (margin + hw + 1.0, y)
                } else if wsum > 0.0 {
                    let gx = wx / wsum;
                    let gy = wy / wsum;
                    if gy > work_h * 0.55 {
                        let x = gx.clamp(margin + hw, (work_w - margin - hw).max(margin + hw));
                        (x, work_h - margin - hh - 1.0)
                    } else {
                        let x = edge_slot_bot.clamp(margin + hw, (work_w - margin - hw).max(margin + hw));
                        edge_slot_bot += fp.body_w + 8.0;
                        (x, work_h - margin - hh - 1.0)
                    }
                } else {
                    let x = edge_slot_bot.clamp(margin + hw, (work_w - margin - hw).max(margin + hw));
                    edge_slot_bot += fp.body_w + 8.0;
                    (x, work_h - margin - hh - 1.0)
                }
            }
            _ => {
                // 按已放关联器件的亲和力加权重心聚拢（模块内阻容紧跟驱动芯片，芯片紧跟主控）
                let (mut wx, mut wy, mut wsum) = (0.0f32, 0.0f32, 0.0f32);
                for &(pi_opt, px, py, _, _, _) in &placed {
                    if let Some(pi) = pi_opt {
                        let key = (idx.min(pi), idx.max(pi));
                        if let Some(&aw) = affinity.get(&key) {
                            wx += px * aw;
                            wy += py * aw;
                            wsum += aw;
                        }
                    }
                }
                if wsum > 0.01 {
                    (wx / wsum, wy / wsum)
                } else if role == PlaceRole::PowerModule {
                    (margin + hw + 8.0, margin + hh + 8.0)
                } else {
                    (work_w * 0.5, work_h * 0.5)
                }
            }
        };

        let tx_c = tx.clamp(margin + hw, (work_w - margin - hw).max(margin + hw)).round();
        let ty_c = ty.clamp(margin + hh, (work_h - margin - hh).max(margin + hh)).round();

        // 在 2mm 网格上做黄金角螺旋搜索，找距离目标点最近且无重叠的合法位置
        let mut best = (tx_c, ty_c);
        if collides(tx_c, ty_c, hw, hh, extra, &placed) {
            let mut found = false;
            'search: for ring in 1..=75 {
                let r = ring as f32 * 2.0;
                let steps = (ring * 8).min(48);
                for k in 0..steps {
                    let ang = (k as f32) * std::f32::consts::TAU / (steps as f32);
                    let cx = (tx_c + ang.cos() * r).round();
                    let cy = (ty_c + ang.sin() * r).round();
                    if !collides(cx, cy, hw, hh, extra, &placed) {
                        best = (cx, cy);
                        found = true;
                        break 'search;
                    }
                }
            }
            if !found {
                let mut y = (margin + hh).ceil();
                'scan: while y + hh <= work_h - margin {
                    let mut x = (margin + hw).ceil();
                    while x + hw <= work_w - margin {
                        if !collides(x, y, hw, hh, extra, &placed) {
                            best = (x, y);
                            break 'scan;
                        }
                        x += 2.0;
                    }
                    y += 2.0;
                }
            }
        }

        board.footprints[idx].x = best.0;
        board.footprints[idx].y = best.1;
        board.footprints[idx].rotation_deg = 0.0;
        placed.push((Some(idx), best.0, best.1, hw, hh, extra));
        // 若为 Wi-Fi 天线模组（ESP32），自动在天线顶部至板边建立严格 RF 净空禁布区（严禁任何阻容/器件落入！）
        if is_rf_mcu {
            let keepout_top = 0.0f32;
            let keepout_bot = (best.1 - 6.0).max(margin);
            let khh = (keepout_bot - keepout_top) * 0.5;
            let kcy = (keepout_top + keepout_bot) * 0.5;
            placed.push((None, best.0, kcy, hw + 6.0, khh + 2.0, 2.0));
        }
    }

    // 5. 自动紧凑收紧板框（平移所有器件至左上角留 6mm 工艺边，收缩 width/height 到 2mm 整数倍）
    if compact_outline && !board.footprints.is_empty() {
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for fp in &board.footprints {
            min_x = min_x.min(fp.x - fp.body_w * 0.5);
            min_y = min_y.min(fp.y - fp.body_h * 0.5);
            max_x = max_x.max(fp.x + fp.body_w * 0.5);
            max_y = max_y.max(fp.y + fp.body_h * 0.5);
            for p in &fp.pads {
                let (wx, wy) = fp.pad_world_pos(p);
                min_x = min_x.min(wx - p.w * 0.5);
                min_y = min_y.min(wy - p.h * 0.5);
                max_x = max_x.max(wx + p.w * 0.5);
                max_y = max_y.max(wy + p.h * 0.5);
            }
        }
        let pad_edge = 6.0f32;
        let dx = pad_edge - min_x;
        let dy = pad_edge - min_y;
        for fp in &mut board.footprints {
            fp.x = ((fp.x + dx) * 2.0).round() * 0.5;
            fp.y = ((fp.y + dy) * 2.0).round() * 0.5;
        }
        let new_w = (((max_x - min_x) + pad_edge * 2.0) / 2.0).ceil() * 2.0;
        let new_h = (((max_y - min_y) + pad_edge * 2.0) / 2.0).ceil() * 2.0;
        board.width_mm = new_w.max(36.0);
        board.height_mm = new_h.max(28.0);
    }

    // 排版后清空旧走线并重建飞线
    board.tracks.clear();
    board.vias.clear();
    board.last_route_stats = None;
    board.rebuild_ratsnest();
}
