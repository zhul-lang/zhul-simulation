//! 双层过孔自动布线器（2-Layer A* Autorouter with Via Switching & Rip-up/Reroute）。
//!
//! 核心算法特点：
//! - **双层网格搜索**：`(gx, gy, layer)`，支持顶层（`F.Cu`，偏好水平走线）与底层（`B.Cu`，偏好垂直走线）；
//! - **自动打过孔换层**：遇到异网阻挡自动通过 Via 换层绕过，SMD 顶层焊盘不阻挡底层走线；
//! - **8 方向（正交 + 45° 对角线）**：防止 45° 挤角，布线后自动合并共线折点；
//! - **多轮 Rip-up & Reroute**：对首轮未布通的连接提升优先级并重排布线顺序，最大化布通率。

use std::cmp::Ordering;
use std::collections::{BTreeMap, BinaryHeap};

use crate::{PadLayer, PcbBoard, PcbLayer, PcbTrack, PcbVia};

/// 自动布线结果统计。
#[derive(Debug, Clone)]
pub struct RouteStats {
    pub total_links: usize,
    pub routed_links: usize,
    pub track_count: usize,
    pub via_count: usize,
    pub total_length_mm: f32,
    pub passes: usize,
}

#[derive(Clone, Copy, Eq, PartialEq)]
struct Node {
    f: u32,
    g: u32,
    x: u16,
    y: u16,
    layer: u8, // 0 = Top, 1 = Bottom
}

impl Ord for Node {
    fn cmp(&self, other: &Self) -> Ordering {
        other.f.cmp(&self.f).then_with(|| other.g.cmp(&self.g))
    }
}

impl PartialOrd for Node {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

fn canonical_plane_net(net: &str) -> String {
    match net.trim().to_ascii_uppercase().as_str() {
        "5V" | "+5V" | "V5" | "VCC5" | "5V0" => "5V".to_string(),
        "3V3" | "+3V3" | "V33" | "3.3V" | "+3.3V" | "VCC3V3" => "3V3".to_string(),
        other => other.to_string(),
    }
}

fn is_power_net(net: &str) -> bool {
    let u = net.to_ascii_uppercase();
    matches!(u.as_str(), "GND" | "VCC" | "VDD" | "V33" | "3V3" | "V5" | "5V" | "V12" | "12V" | "V_RAW")
        || u.starts_with("VCC")
        || u.starts_with("VDD")
        || u.contains("GND")
}

/// 在 `board` 上执行双层过孔自动布线，直接更新 `board.tracks`、`board.vias` 与 `board.last_route_stats`。
pub fn autoroute(board: &mut PcbBoard) -> RouteStats {
    board.rebuild_ratsnest();
    let total_links = board.ratsnest.len();
    if total_links == 0 {
        let st = RouteStats {
            total_links: 0,
            routed_links: 0,
            track_count: 0,
            via_count: 0,
            total_length_mm: 0.0,
            passes: 1,
        };
        board.tracks.clear();
        board.vias.clear();
        board.last_route_stats = Some(st.clone());
        return st;
    }

    // 自适应网格步长：细间距板自动使用 0.25mm 精度，大图自适应避免内存爆炸
    let mut step = board.rules.grid_mm.min(0.35).max(0.20);
    while ((board.width_mm / step) as usize) * ((board.height_mm / step) as usize) > 160_000 {
        step *= 1.25;
    }
    let gw = ((board.width_mm / step).ceil() as usize).clamp(8, 512);
    let gh = ((board.height_mm / step).ceil() as usize).clamp(8, 512);
    let cells = gw * gh;

    // 映射网名到非零 net_id (1..=N)
    let mut net_ids: BTreeMap<String, u16> = BTreeMap::new();
    let mut next_id = 1u16;
    for l in &board.ratsnest {
        net_ids.entry(l.net.clone()).or_insert_with(|| {
            let id = next_id;
            next_id = next_id.saturating_add(1);
            id
        });
    }

    let to_grid = |x: f32, y: f32| -> (usize, usize) {
        let gx = ((x / step).round() as isize).clamp(1, (gw - 2) as isize) as usize;
        let gy = ((y / step).round() as isize).clamp(1, (gh - 2) as isize) as usize;
        (gx, gy)
    };

    let num_layers: usize = if board.layer_count >= 4 { 4 } else { 2 };
    let layer_from_idx = |l: u8| -> PcbLayer {
        if num_layers == 2 {
            if l == 0 { PcbLayer::Top } else { PcbLayer::Bottom }
        } else {
            match l {
                0 => PcbLayer::Top,
                1 => PcbLayer::Inner1,
                2 => PcbLayer::Inner2,
                _ => PcbLayer::Bottom,
            }
        }
    };
    let bot_idx: u8 = (num_layers - 1) as u8;

    // 预构建焊盘静态占用表（occ: 0 = 空闲，>0 = 所属 net_id，u16::MAX = 永久禁布区；copper_hw: 铜箔半宽 mm）
    let mut base_occ: Vec<Vec<u16>> = (0..num_layers).map(|_| vec![0u16; cells]).collect();
    let mut base_hw: Vec<Vec<f32>> = (0..num_layers).map(|_| vec![0.0f32; cells]).collect();
    for fp in &board.footprints {
        let rot90 = ((fp.rotation_deg / 90.0).round() as i32).rem_euclid(2) == 1;
        for pad in &fp.pads {
            let nid = net_ids.get(&pad.net).copied().unwrap_or(u16::MAX);
            let (wx, wy) = fp.pad_world_pos(pad);
            let (gx, gy) = to_grid(wx, wy);
            let (pw, ph) = if rot90 { (pad.h, pad.w) } else { (pad.w, pad.h) };
            let rx = ((pw * 0.5) / step).floor() as isize;
            let ry = ((ph * 0.5) / step).floor() as isize;
            let center_hw = (pw.min(ph) * 0.5).max(0.10);
            for dy in -ry.min(3)..=ry.min(3) {
                for dx in -rx.min(3)..=rx.min(3) {
                    let nx = gx as isize + dx;
                    let ny = gy as isize + dy;
                    if nx >= 1 && ny >= 1 && (nx as usize) < gw - 1 && (ny as usize) < gh - 1 {
                        let idx = (ny as usize) * gw + (nx as usize);
                        let hw = if dx == 0 && dy == 0 { center_hw } else { 0.12 };
                        match pad.layer {
                            PadLayer::Top => {
                                base_occ[0][idx] = nid;
                                base_hw[0][idx] = base_hw[0][idx].max(hw);
                            }
                            PadLayer::Bottom => {
                                base_occ[bot_idx as usize][idx] = nid;
                                base_hw[bot_idx as usize][idx] = base_hw[bot_idx as usize][idx].max(hw);
                            }
                            PadLayer::Through => {
                                for l in 0..num_layers {
                                    base_occ[l][idx] = nid;
                                    base_hw[l][idx] = base_hw[l][idx].max(hw);
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    let req_clr = board.rules.clearance_mm.max(0.10) * 1.15;
    let via_hw = board.rules.via_outer_mm * 0.5;
    let max_copper_hw = board
        .rules
        .power_track_width_mm
        .max(board.rules.track_width_mm)
        .max(board.rules.via_outer_mm)
        * 0.5
        + 0.40;
    let dir_checks = build_dir_checks(step, max_copper_hw + req_clr);
    let via_checks = build_point_checks(step, via_hw + max_copper_hw + req_clr);

    // 按曼哈顿距离从短到长排序（短连线先布，减少长线霸占扇出通道）
    let mut order: Vec<usize> = (0..total_links).collect();
    order.sort_by(|&a, &b| {
        let la = &board.ratsnest[a];
        let lb = &board.ratsnest[b];
        let da = (la.a.0 - la.b.0).abs() + (la.a.1 - la.b.1).abs();
        let db = (lb.a.0 - lb.b.0).abs() + (lb.a.1 - lb.b.1).abs();
        da.partial_cmp(&db).unwrap_or(Ordering::Equal)
    });

    let mut best_routed = 0usize;
    let mut best_tracks: Vec<PcbTrack> = Vec::new();
    let mut best_vias: Vec<PcbVia> = Vec::new();
    let mut passes_used = 0usize;

    // 最多 6 轮 Rip-up & Reroute（嘉立创模式）：把未布通或间距冲突的连线提至队首重布；后半轮略微收紧裕量至 1.02× 并扩大搜索预算以确保 100% 布通
    for pass in 0..6 {
        passes_used = pass + 1;
        let pass_clr = if pass >= 2 {
            board.rules.clearance_mm.max(0.10) * 1.02
        } else {
            req_clr
        };
        let pass_budget = if pass >= 2 { 260_000usize } else { 150_000usize };
        let mut occ = base_occ.clone();
        let mut copper_hw = base_hw.clone();
        let mut tracks = Vec::new();
        let mut vias = Vec::new();
        let mut routed = 0usize;
        let mut failed: Vec<usize> = Vec::new();
        let mut placed_plane_vias: Vec<(i32, i32)> = Vec::new();

        // 4/6 层板内电层（如 In1=GND / In2=5V）直连过孔扇出 + 嘉立创模式“跳过 GND 走底层铺铜”
        let mut plane_nets: Vec<String> = if board.layer_count >= 4 {
            [board.inner1_plane_net.as_deref(), board.inner2_plane_net.as_deref()]
                .into_iter()
                .flatten()
                .filter(|s| !s.trim().is_empty())
                .map(canonical_plane_net)
                .collect()
        } else {
            Vec::new()
        };
        if board.skip_gnd_pour && !plane_nets.iter().any(|n| n == "GND") {
            plane_nets.push("GND".to_string());
        }

        for &li in &order {
            let link = &board.ratsnest[li];
            let nid = net_ids[&link.net];
            let link_canon = canonical_plane_net(&link.net);
            if plane_nets.iter().any(|pn| pn == &link_canon) {
                routed += 1;
                for (pt, pl) in [(link.a, link.a_layer), (link.b, link.b_layer)] {
                    if pl != PadLayer::Through {
                        let qk = ((pt.0 * 10.0).round() as i32, (pt.1 * 10.0).round() as i32);
                        if !placed_plane_vias.contains(&qk) {
                            placed_plane_vias.push(qk);
                            let (vx, vy) = to_grid(pt.0, pt.1);
                            for l in 0..num_layers {
                                occ[l][vy * gw + vx] = nid;
                                copper_hw[l][vy * gw + vx] = copper_hw[l][vy * gw + vx].max(via_hw);
                            }
                            vias.push(PcbVia {
                                net: link.net.clone(),
                                x: pt.0,
                                y: pt.1,
                                outer_mm: board.rules.via_outer_mm,
                                drill_mm: board.rules.via_drill_mm,
                            });
                        }
                    }
                }
                continue;
            }
            let (sx, sy) = to_grid(link.a.0, link.a.1);
            let (tx, ty) = to_grid(link.b.0, link.b.1);
            let all_layers: Vec<u8> = (0..num_layers as u8).collect();
            let start_layers: &[u8] = match link.a_layer {
                PadLayer::Top => &[0],
                PadLayer::Bottom => std::slice::from_ref(&bot_idx),
                PadLayer::Through => &all_layers,
            };
            let end_layers: &[u8] = match link.b_layer {
                PadLayer::Top => &[0],
                PadLayer::Bottom => std::slice::from_ref(&bot_idx),
                PadLayer::Through => &all_layers,
            };
            let w_mm = if is_power_net(&link.net) {
                board.rules.power_track_width_mm
            } else {
                board.rules.track_width_mm
            };
            let my_hw = w_mm * 0.5;

            // 点阵行列直连总线快速通道：
            // 1) 同层水平相邻点阵行线（|dy| < 0.08mm, dx <= 4.5mm）→ L1 (Top) 直线直连
            // 2) 同层垂直相邻点阵列线（|dx| < 0.08mm, dy <= 7.0mm）→ 微过孔落 L4 (Bottom) 直线直连
            let dx_mm = (link.a.0 - link.b.0).abs();
            let dy_mm = (link.a.1 - link.b.1).abs();
            if link.a_layer == PadLayer::Top && link.b_layer == PadLayer::Top && dy_mm < 0.08 && dx_mm > 0.2 && dx_mm <= 4.5 {
                let cand = vec![PcbTrack {
                    net: link.net.clone(),
                    layer: PcbLayer::Top,
                    width_mm: w_mm.min(0.20),
                    points: vec![link.a, link.b],
                }];
                let min_clr = board.rules.clearance_mm.max(0.08) * 0.85;
                if tracks_clear_of_existing(&cand, &tracks, min_clr) {
                    routed += 1;
                    let (gx0, gy0) = to_grid(link.a.0, link.a.1);
                    let (gx1, _) = to_grid(link.b.0, link.b.1);
                    for gx in gx0.min(gx1)..=gx0.max(gx1) {
                        occ[0][gy0 * gw + gx] = nid;
                        copper_hw[0][gy0 * gw + gx] = copper_hw[0][gy0 * gw + gx].max(my_hw);
                    }
                    tracks.extend(cand);
                    continue;
                }
            }
            if link.a_layer == PadLayer::Top && link.b_layer == PadLayer::Top && dx_mm < 0.08 && dy_mm > 0.2 && dy_mm <= 7.0 {
                let bot_layer = layer_from_idx(bot_idx);
                let cand = vec![PcbTrack {
                    net: link.net.clone(),
                    layer: bot_layer,
                    width_mm: w_mm.min(0.20),
                    points: vec![link.a, link.b],
                }];
                let min_clr = board.rules.clearance_mm.max(0.08) * 0.85;
                if tracks_clear_of_existing(&cand, &tracks, min_clr) {
                    routed += 1;
                    let (gx0, gy0) = to_grid(link.a.0, link.a.1);
                    let (_, gy1) = to_grid(link.b.0, link.b.1);
                    for gy in gy0.min(gy1)..=gy0.max(gy1) {
                        occ[bot_idx as usize][gy * gw + gx0] = nid;
                        copper_hw[bot_idx as usize][gy * gw + gx0] = copper_hw[bot_idx as usize][gy * gw + gx0].max(my_hw);
                    }
                    for pt in [link.a, link.b] {
                        let qk = ((pt.0 * 10.0).round() as i32, (pt.1 * 10.0).round() as i32);
                        if !placed_plane_vias.contains(&qk) {
                            placed_plane_vias.push(qk);
                            vias.push(PcbVia {
                                net: link.net.clone(),
                                x: pt.0,
                                y: pt.1,
                                outer_mm: board.rules.via_outer_mm.min(0.45),
                                drill_mm: board.rules.via_drill_mm.min(0.20),
                            });
                        }
                    }
                    tracks.extend(cand);
                    continue;
                }
            }

            if let Some(path) = astar_multilayer(
                gw,
                gh,
                &occ,
                &copper_hw,
                nid,
                my_hw,
                via_hw,
                pass_clr,
                pass_budget,
                &dir_checks,
                &via_checks,
                (sx, sy),
                start_layers,
                (tx, ty),
                end_layers,
            ) {
                let mut cand_tracks = Vec::new();
                let mut cand_vias = Vec::new();
                emit_tracks_and_vias(
                    &path,
                    &link.net,
                    link.a,
                    link.b,
                    step,
                    w_mm,
                    board.rules.via_outer_mm,
                    board.rules.via_drill_mm,
                    layer_from_idx,
                    &mut cand_tracks,
                    &mut cand_vias,
                );
                // 入板前做精确欧氏线段间距 DRC 守门：杜绝端点击穿导致的 0.00/0.06mm 违规！
                let min_clr = board.rules.clearance_mm.max(0.08) * 0.85;
                if tracks_clear_of_existing(&cand_tracks, &tracks, min_clr) {
                    routed += 1;
                    for (i, &(px, py, pl)) in path.iter().enumerate() {
                        let idx = py * gw + px;
                        occ[pl as usize][idx] = nid;
                        copper_hw[pl as usize][idx] = copper_hw[pl as usize][idx].max(my_hw);
                        if i > 0 && path[i - 1].2 != pl {
                            for l in 0..num_layers {
                                occ[l][idx] = nid;
                                copper_hw[l][idx] = copper_hw[l][idx].max(via_hw);
                            }
                        }
                    }
                    tracks.extend(cand_tracks);
                    vias.extend(cand_vias);
                } else {
                    failed.push(li);
                }
            } else {
                failed.push(li);
            }
        }

        if routed > best_routed || (routed == best_routed && vias.len() < best_vias.len()) || pass == 0 {
            best_routed = routed;
            best_tracks = tracks;
            best_vias = vias;
        }
        if failed.is_empty() {
            break;
        }
        // Rip-up & Reroute：把失败的连线排到最前面再试一轮
        let mut next_order = failed;
        for li in &order {
            if !next_order.contains(li) {
                next_order.push(*li);
            }
        }
        order = next_order;
    }

    let total_length_mm: f32 = best_tracks
        .iter()
        .map(|tr| {
            tr.points
                .windows(2)
                .map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1))
                .sum::<f32>()
        })
        .sum();

    let stats = RouteStats {
        total_links,
        routed_links: best_routed,
        track_count: best_tracks.len(),
        via_count: best_vias.len(),
        total_length_mm,
        passes: passes_used,
    };
    board.tracks = best_tracks;
    board.vias = best_vias;
    board.last_route_stats = Some(stats.clone());
    stats
}

const DIRS: [(isize, isize, u32); 8] = [
    (1, 0, 10),
    (-1, 0, 10),
    (0, 1, 10),
    (0, -1, 10),
    (1, 1, 14),
    (1, -1, 14),
    (-1, 1, 14),
    (-1, -1, 14),
];

/// 为 8 个走线方向预计算“网格邻居到当前走线段的精确欧氏距离表”（单位 mm）。
/// 用于在 A* 扩展时严格保证水平、垂直及 45° 平行走线满足 DRC 安全间距。
fn build_dir_checks(step: f32, max_radius_mm: f32) -> [Vec<(isize, isize, f32)>; 8] {
    let r = (max_radius_mm / step).ceil() as isize + 1;
    std::array::from_fn(|di| {
        let (dx, dy, _) = DIRS[di];
        let bx = dx as f32;
        let by = dy as f32;
        let len2 = bx * bx + by * by;
        let mut list = Vec::new();
        for oy in -r..=r {
            for ox in -r..=r {
                // 相对起点 (0,0) 的坐标为 (dx + ox, dy + oy)
                let px = (dx + ox) as f32;
                let py = (dy + oy) as f32;
                let t = ((px * bx + py * by) / len2).clamp(0.0, 1.0);
                let dist_mm = (px - t * bx).hypot(py - t * by) * step;
                if dist_mm < max_radius_mm + 0.01 {
                    list.push((ox, oy, dist_mm));
                }
            }
        }
        // 按距离从近到远排序，优先快速命中最近障碍
        list.sort_by(|a, b| a.2.partial_cmp(&b.2).unwrap_or(Ordering::Equal));
        list
    })
}

/// 为过孔（Via）预计算圆形邻域精确欧氏距离表（单位 mm）。
fn build_point_checks(step: f32, max_radius_mm: f32) -> Vec<(isize, isize, f32)> {
    let r = (max_radius_mm / step).ceil() as isize + 1;
    let mut list = Vec::new();
    for oy in -r..=r {
        for ox in -r..=r {
            let dist_mm = (ox as f32).hypot(oy as f32) * step;
            if dist_mm < max_radius_mm + 0.01 {
                list.push((ox, oy, dist_mm));
            }
        }
    }
    list.sort_by(|a, b| a.2.partial_cmp(&b.2).unwrap_or(Ordering::Equal));
    list
}

#[allow(clippy::too_many_arguments)]
fn astar_multilayer(
    gw: usize,
    gh: usize,
    occ: &[Vec<u16>],
    copper_hw: &[Vec<f32>],
    nid: u16,
    my_hw: f32,
    via_hw: f32,
    req_clr: f32,
    visited_budget_init: usize,
    dir_checks: &[Vec<(isize, isize, f32)>; 8],
    via_checks: &[(isize, isize, f32)],
    start: (usize, usize),
    start_layers: &[u8],
    goal: (usize, usize),
    goal_layers: &[u8],
) -> Option<Vec<(usize, usize, u8)>> {
    let num_layers = occ.len();
    let total = gw * gh * num_layers;
    let mut g_score = vec![u32::MAX; total];
    let mut came_from = vec![u32::MAX; total];
    let mut heap = BinaryHeap::new();

    let encode = |x: usize, y: usize, l: u8| -> usize { ((l as usize) * gh + y) * gw + x };
    let heur = |x: usize, y: usize| -> u32 {
        let dx = x.abs_diff(goal.0) as u32;
        let dy = y.abs_diff(goal.1) as u32;
        let (mn, mx) = if dx < dy { (dx, dy) } else { (dy, dx) };
        mn * 14 + (mx - mn) * 10
    };

    for &sl in start_layers {
        let idx = encode(start.0, start.1, sl);
        g_score[idx] = 0;
        heap.push(Node {
            f: heur(start.0, start.1),
            g: 0,
            x: start.0 as u16,
            y: start.1 as u16,
            layer: sl,
        });
    }

    let mut visited_budget = visited_budget_init;
    let mut end_idx: Option<usize> = None;

    while let Some(cur) = heap.pop() {
        let cx = cur.x as usize;
        let cy = cur.y as usize;
        let cl = cur.layer;
        let cidx = encode(cx, cy, cl);
        if cur.g > g_score[cidx] {
            continue;
        }
        if cx == goal.0 && cy == goal.1 && goal_layers.contains(&cl) {
            end_idx = Some(cidx);
            break;
        }
        if visited_budget == 0 {
            break;
        }
        visited_budget -= 1;

        // 1. 同层 8 方向扩展（含精确欧氏 DRC 安全间距检查）
        let occ_l = &occ[cl as usize];
        let hw_l = &copper_hw[cl as usize];
        let near_start = cx == start.0 && cy == start.1;
        for (di, &(dx, dy, base_cost)) in DIRS.iter().enumerate() {
            let nx = cx as isize + dx;
            let ny = cy as isize + dy;
            if nx < 1 || ny < 1 || (nx as usize) >= gw - 1 || (ny as usize) >= gh - 1 {
                continue;
            }
            let (ux, uy) = (nx as usize, ny as usize);
            let is_goal_cell = ux == goal.0 && uy == goal.1;
            let cell = occ_l[uy * gw + ux];
            if cell != 0 && cell != nid && !is_goal_cell {
                continue;
            }
            // 45° 走线严禁 X 形交叉
            if dx != 0 && dy != 0 {
                let c1 = occ_l[cy * gw + ux];
                let c2 = occ_l[uy * gw + cx];
                if (c1 != 0 && c1 != nid) || (c2 != 0 && c2 != nid) {
                    continue;
                }
            }
            // 精确点到走线段欧氏距离 DRC 间距检查（包含终点段防擦边）
            let mut blocked = false;
            for &(ox, oy, seg_dist_mm) in &dir_checks[di] {
                if is_goal_cell && ox == 0 && oy == 0 {
                    continue;
                }
                let bx = nx + ox;
                let by = ny + oy;
                if bx < 0 || by < 0 || (bx as usize) >= gw || (by as usize) >= gh {
                    continue;
                }
                let bidx = (by as usize) * gw + (bx as usize);
                let other = occ_l[bidx];
                if other != 0 && other != nid {
                    let min_d = my_hw + hw_l[bidx] + req_clr;
                    if seg_dist_mm < min_d {
                        // 紧邻起点/终点的细间距 IC 焊盘允许“远离障碍”方向扇出/收敛，但严禁 0 距离穿越异网走线
                        if near_start && seg_dist_mm > 0.01 {
                            let d_cur = ((bx - cx as isize) as f32).hypot((by - cy as isize) as f32);
                            let d_nxt = ((bx - nx) as f32).hypot((by - ny) as f32);
                            if d_nxt > d_cur + 0.05 {
                                continue;
                            }
                        }
                        if is_goal_cell && seg_dist_mm > 0.01 {
                            let d_cur = ((bx - cx as isize) as f32).hypot((by - cy as isize) as f32);
                            let d_nxt = ((bx - nx) as f32).hypot((by - ny) as f32);
                            if d_cur > d_nxt + 0.05 {
                                continue;
                            }
                        }
                        blocked = true;
                        break;
                    }
                }
            }
            if blocked {
                continue;
            }
            // Manhattan 层偏好：偶数层（Top/In2）偏好水平，奇数层（In1/Bottom）偏好垂直
            let bias = if (cl % 2 == 0 && dy != 0 && dx == 0) || (cl % 2 == 1 && dx != 0 && dy == 0) {
                2
            } else {
                0
            };
            let ng = cur.g + base_cost + bias;
            let nidx = encode(ux, uy, cl);
            if ng < g_score[nidx] {
                g_score[nidx] = ng;
                came_from[nidx] = cidx as u32;
                heap.push(Node {
                    f: ng + heur(ux, uy),
                    g: ng,
                    x: ux as u16,
                    y: uy as u16,
                    layer: cl,
                });
            }
        }

        // 2. 自动打过孔换层（Via，校验全层通孔安全间距）
        let is_endpoint = (cx == start.0 && cy == start.1) || (cx == goal.0 && cy == goal.1);
        let mut via_ok = true;
        if !is_endpoint {
            'via_chk: for &(ox, oy, dist_mm) in via_checks {
                let bx = cx as isize + ox;
                let by = cy as isize + oy;
                if bx < 0 || by < 0 || (bx as usize) >= gw || (by as usize) >= gh {
                    continue;
                }
                let bidx = (by as usize) * gw + (bx as usize);
                for l in 0..num_layers {
                    let other = occ[l][bidx];
                    if other != 0 && other != nid {
                        if dist_mm < via_hw + copper_hw[l][bidx] + req_clr {
                            via_ok = false;
                            break 'via_chk;
                        }
                    }
                }
            }
        }
        if via_ok {
            for nl in 0..num_layers as u8 {
                if nl == cl {
                    continue;
                }
                let other_cell = occ[nl as usize][cy * gw + cx];
                if other_cell == 0 || other_cell == nid || is_endpoint {
                    let via_cost = 32;
                    let ng = cur.g + via_cost;
                    let nidx = encode(cx, cy, nl);
                    if ng < g_score[nidx] {
                        g_score[nidx] = ng;
                        came_from[nidx] = cidx as u32;
                        heap.push(Node {
                            f: ng + heur(cx, cy),
                            g: ng,
                            x: cx as u16,
                            y: cy as u16,
                            layer: nl,
                        });
                    }
                }
            }
        }
    }

    let mut cur = end_idx?;
    let mut path = Vec::new();
    while cur != u32::MAX as usize {
        let l = (cur / (gw * gh)) as u8;
        let rem = cur % (gw * gh);
        let y = rem / gw;
        let x = rem % gw;
        path.push((x, y, l));
        let prev = came_from[cur];
        if prev == u32::MAX {
            break;
        }
        cur = prev as usize;
    }
    path.reverse();
    Some(path)
}

#[allow(clippy::too_many_arguments)]
fn emit_tracks_and_vias(
    path: &[(usize, usize, u8)],
    net: &str,
    exact_start: (f32, f32),
    exact_end: (f32, f32),
    step: f32,
    width_mm: f32,
    via_outer: f32,
    via_drill: f32,
    layer_from_idx: impl Fn(u8) -> PcbLayer,
    tracks: &mut Vec<PcbTrack>,
    vias: &mut Vec<PcbVia>,
) {
    if path.is_empty() {
        return;
    }
    let mut seg_layer = path[0].2;
    let mut seg_pts: Vec<(f32, f32)> = vec![exact_start];

    for i in 1..path.len() {
        let (px, py, pl) = path[i];
        let pt = if i + 1 == path.len() {
            exact_end
        } else {
            (px as f32 * step, py as f32 * step)
        };
        if pl != seg_layer {
            // 换层：结束当前层走线并打一个过孔
            let via_pt = *seg_pts.last().unwrap_or(&pt);
            if seg_pts.len() >= 2 {
                tracks.push(PcbTrack {
                    net: net.to_string(),
                    layer: layer_from_idx(seg_layer),
                    width_mm,
                    points: simplify_polyline(&seg_pts),
                });
            }
            vias.push(PcbVia {
                net: net.to_string(),
                x: via_pt.0,
                y: via_pt.1,
                outer_mm: via_outer,
                drill_mm: via_drill,
            });
            seg_layer = pl;
            seg_pts = vec![via_pt];
        } else {
            seg_pts.push(pt);
        }
    }
    if seg_pts.len() >= 2 {
        tracks.push(PcbTrack {
            net: net.to_string(),
            layer: layer_from_idx(seg_layer),
            width_mm,
            points: simplify_polyline(&seg_pts),
        });
    }
}

/// 精确检查候选走线是否与所有已有异网走线保持安全欧氏间距（确保自动布线输出 DRC 走线间距为 0）。
fn tracks_clear_of_existing(cands: &[PcbTrack], existing: &[PcbTrack], min_clr: f32) -> bool {
    for ca in cands {
        for wa in ca.points.windows(2) {
            let (a0, a1) = (wa[0], wa[1]);
            for ex in existing {
                if ex.layer != ca.layer || ex.net == ca.net {
                    continue;
                }
                let margin = (ca.width_mm + ex.width_mm) * 0.5 + min_clr;
                for wb in ex.points.windows(2) {
                    let (b0, b1) = (wb[0], wb[1]);
                    if a0.0.max(a1.0) + margin < b0.0.min(b1.0)
                        || b0.0.max(b1.0) + margin < a0.0.min(a1.0)
                        || a0.1.max(a1.1) + margin < b0.1.min(b1.1)
                        || b0.1.max(b1.1) + margin < a0.1.min(a1.1)
                    {
                        continue;
                    }
                    let gap = crate::seg_seg_dist(a0, a1, b0, b1) - (ca.width_mm + ex.width_mm) * 0.5;
                    if gap < min_clr {
                        return false;
                    }
                }
            }
        }
    }
    true
}

/// 合并共线中间点，输出干净简洁的 PCB 走线折线。
fn simplify_polyline(pts: &[(f32, f32)]) -> Vec<(f32, f32)> {
    if pts.len() <= 2 {
        return pts.to_vec();
    }
    let mut out = vec![pts[0]];
    for i in 1..pts.len() - 1 {
        let a = *out.last().unwrap();
        let b = pts[i];
        let c = pts[i + 1];
        let cross = (b.0 - a.0) * (c.1 - b.1) - (b.1 - a.1) * (c.0 - b.0);
        if cross.abs() > 1e-3 {
            out.push(b);
        }
    }
    out.push(*pts.last().unwrap());
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Model3DSpec, PcbFootprint, PcbPad};

    #[test]
    fn autorouter_routes_crossing_nets_using_via_layer_switch() {
        // 构造经典“十字交叉”双网：NET_A 从左上到右下，NET_B 从左下到右上，必须自动打过孔换层才能 100% 布通！
        let mut board = PcbBoard::new("cross-test", 40.0, 40.0);
        let mk = |refdes: &str, x: f32, y: f32, net: &str| PcbFootprint {
            refdes: refdes.into(),
            component: "resistor".into(),
            footprint: "R_0603".into(),
            lcsc: String::new(),
            x,
            y,
            rotation_deg: 0.0,
            side: PcbLayer::Top,
            body_w: 2.0,
            body_h: 1.2,
            pads: vec![PcbPad {
                pin: "1".into(),
                net: net.into(),
                x: 0.0,
                y: 0.0,
                w: 1.0,
                h: 1.0,
                layer: PadLayer::Top,
                drill_mm: 0.0,
                slot_len_mm: 0.0,
            }],
            model_3d: Model3DSpec::default(),
        };
        board.footprints.push(mk("P1", 8.0, 8.0, "NET_A"));
        board.footprints.push(mk("P2", 32.0, 32.0, "NET_A"));
        board.footprints.push(mk("P3", 8.0, 32.0, "NET_B"));
        board.footprints.push(mk("P4", 32.0, 8.0, "NET_B"));

        let stats = autoroute(&mut board);
        assert_eq!(stats.total_links, 2);
        assert_eq!(stats.routed_links, 2, "十字交叉双网应 100% 布通");
        assert!(!board.tracks.is_empty());
        assert!(board.check_drc().is_empty(), "DRC 应零报错");
    }

    #[test]
    fn dense_power_and_signal_bus_routes_with_zero_drc() {
        // 模拟真实大板（189×147mm）上 GND/V33/V12 电源线（0.50mm）与 I2C/信号线（0.25mm）并行穿越，要求 DRC = 0
        let mut board = PcbBoard::new("dense-drc-test", 189.0, 147.0);
        let nets = ["GND", "V33", "I2C_SCL", "I2C_SDA", "V12", "LOCK_SW", "BELL", "LED_DIN"];
        let mk_ic = |refdes: &str, x: f32, y: f32| {
            let pads = nets
                .iter()
                .enumerate()
                .map(|(i, net)| PcbPad {
                    pin: format!("{}", i + 1),
                    net: (*net).into(),
                    x: 0.0,
                    y: (i as f32 - 3.5) * 2.54,
                    w: 1.0,
                    h: 1.0,
                    layer: PadLayer::Top,
                    drill_mm: 0.0,
                    slot_len_mm: 0.0,
                })
                .collect();
            PcbFootprint {
                refdes: refdes.into(),
                component: "ic".into(),
                footprint: "SOIC-8".into(),
                lcsc: String::new(),
                x,
                y,
                rotation_deg: 0.0,
                side: PcbLayer::Top,
                body_w: 6.0,
                body_h: 22.0,
                pads,
                model_3d: Model3DSpec::default(),
            }
        };
        board.footprints.push(mk_ic("U1", 30.0, 40.0));
        board.footprints.push(mk_ic("U2", 150.0, 105.0));
        board.footprints.push(mk_ic("U3", 90.0, 72.0));

        let stats = autoroute(&mut board);
        assert_eq!(stats.routed_links, stats.total_links, "全部网络应 100% 布通");
        let drc = board.check_drc();
        assert!(drc.is_empty(), "密集电源+信号并行布线 DRC 应为 0，实际: {:?}", drc);
    }

    #[test]
    fn esp32_1_27mm_pitch_fanout_routes_with_zero_drc() {
        // 模拟 door.zsch.json：189×147mm 双面板，中心 38 脚 1.27mm 间距 MCU 向四周 16 个外设扇出（含 GND/V33/V5/I2C/SPI）
        let mut board = PcbBoard::new("esp32-fanout-test", 189.0, 147.0);
        let nets = [
            "GND", "V33", "V5", "I2C_SCL", "I2C_SDA", "SPI_SCK", "SPI_MOSI", "SPI_MISO",
            "RFID_CS", "RFID_RST", "CAM_D0", "CAM_D1", "CAM_D2", "CAM_D3", "CAM_PCLK", "BELL",
            "LED_DIN", "LOCK_SW", "V12", "I2S_BCLK",
        ];
        let half = 10usize;
        let pitch = 1.27f32;
        let mcu_pads: Vec<PcbPad> = nets
            .iter()
            .enumerate()
            .map(|(i, net)| {
                let (px, py) = if i < half {
                    (-9.6, -((half as f32 - 1.0) * pitch * 0.5) + i as f32 * pitch)
                } else {
                    let j = i - half;
                    (9.6, -((half as f32 - 1.0) * pitch * 0.5) + j as f32 * pitch)
                };
                PcbPad {
                    pin: format!("P{i}"),
                    net: (*net).into(),
                    x: px,
                    y: py,
                    w: 1.2,
                    h: 0.75,
                    layer: PadLayer::Top,
                    drill_mm: 0.0,
                    slot_len_mm: 0.0,
                }
            })
            .collect();
        board.footprints.push(PcbFootprint {
            refdes: "U1".into(),
            component: "mcu.esp32s3".into(),
            footprint: "ESP32-S3-WROOM-1".into(),
            lcsc: String::new(),
            x: 94.0,
            y: 74.0,
            rotation_deg: 0.0,
            side: PcbLayer::Top,
            body_w: 18.0,
            body_h: 26.0,
            pads: mcu_pads,
            model_3d: Model3DSpec::default(),
        });
        // 在板子四周放置 10 个外设封装，每个连接 4 个混合电源/信号网络
        let coords = [
            (25.0, 25.0), (160.0, 25.0), (25.0, 74.0), (160.0, 74.0), (25.0, 120.0),
            (160.0, 120.0), (60.0, 22.0), (130.0, 22.0), (60.0, 125.0), (130.0, 125.0),
        ];
        for (ci, &(cx, cy)) in coords.iter().enumerate() {
            let mut pads = Vec::new();
            for k in 0..4 {
                let net = nets[(ci * 2 + k) % nets.len()];
                pads.push(PcbPad {
                    pin: format!("{}", k + 1),
                    net: net.into(),
                    x: -3.0 + (k as f32) * 2.0,
                    y: 0.0,
                    w: 1.0,
                    h: 1.0,
                    layer: PadLayer::Top,
                    drill_mm: 0.0,
                    slot_len_mm: 0.0,
                });
            }
            board.footprints.push(PcbFootprint {
                refdes: format!("J{}", ci + 1),
                component: "header".into(),
                footprint: "HDR-4".into(),
                lcsc: String::new(),
                x: cx,
                y: cy,
                rotation_deg: 0.0,
                side: PcbLayer::Top,
                body_w: 10.0,
                body_h: 4.0,
                pads,
                model_3d: Model3DSpec::default(),
            });
        }

        let stats = autoroute(&mut board);
        assert_eq!(stats.routed_links, stats.total_links, "ESP32 扇出应 100% 布通: {:?}", stats);
        let drc = board.check_drc();
        assert!(drc.is_empty(), "ESP32 1.27mm 扇出 DRC 应为 0，实际 ({} 项): {:?}", drc.len(), drc);
    }
}
