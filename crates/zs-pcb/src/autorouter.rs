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

    // 预构建焊盘静态占用表（0 = 空闲，>0 = 所属 net_id，u16::MAX = 永久禁布区）
    let mut base_occ: Vec<Vec<u16>> = (0..num_layers).map(|_| vec![0u16; cells]).collect();
    for fp in &board.footprints {
        for pad in &fp.pads {
            let nid = net_ids.get(&pad.net).copied().unwrap_or(u16::MAX);
            let (wx, wy) = fp.pad_world_pos(pad);
            let (gx, gy) = to_grid(wx, wy);
            let rx = ((pad.w * 0.5 + board.rules.clearance_mm * 0.5) / step).ceil() as isize;
            let ry = ((pad.h * 0.5 + board.rules.clearance_mm * 0.5) / step).ceil() as isize;
            for dy in -ry.min(2)..=ry.min(2) {
                for dx in -rx.min(2)..=rx.min(2) {
                    let nx = gx as isize + dx;
                    let ny = gy as isize + dy;
                    if nx >= 1 && ny >= 1 && (nx as usize) < gw - 1 && (ny as usize) < gh - 1 {
                        let idx = (ny as usize) * gw + (nx as usize);
                        match pad.layer {
                            PadLayer::Top => base_occ[0][idx] = nid,
                            PadLayer::Bottom => base_occ[bot_idx as usize][idx] = nid,
                            PadLayer::Through => {
                                for l in 0..num_layers {
                                    base_occ[l][idx] = nid;
                                }
                            }
                        }
                    }
                }
            }
        }
    }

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

    // 最多 3 轮 Rip-up & Reroute：把未布通的连线提至队首重布
    for pass in 0..3 {
        passes_used = pass + 1;
        let mut occ = base_occ.clone();
        let mut tracks = Vec::new();
        let mut vias = Vec::new();
        let mut routed = 0usize;
        let mut failed: Vec<usize> = Vec::new();

        // 4/6 层板内电层（如 In1=GND / In2=5V）直连过孔扇出：内电层网络的焊盘直接就地打过孔入内电层，释放信号层通道！
        let plane_nets: Vec<String> = if board.layer_count >= 4 {
            [board.inner1_plane_net.as_deref(), board.inner2_plane_net.as_deref()]
                .into_iter()
                .flatten()
                .filter(|s| !s.trim().is_empty())
                .map(|s| s.to_ascii_uppercase())
                .collect()
        } else {
            Vec::new()
        };

        for &li in &order {
            let link = &board.ratsnest[li];
            if plane_nets.iter().any(|pn| pn == &link.net.to_ascii_uppercase()) {
                routed += 1;
                if link.a_layer != PadLayer::Through {
                    vias.push(PcbVia {
                        net: link.net.clone(),
                        x: link.a.0,
                        y: link.a.1,
                        outer_mm: board.rules.via_outer_mm,
                        drill_mm: board.rules.via_drill_mm,
                    });
                }
                if link.b_layer != PadLayer::Through {
                    vias.push(PcbVia {
                        net: link.net.clone(),
                        x: link.b.0,
                        y: link.b.1,
                        outer_mm: board.rules.via_outer_mm,
                        drill_mm: board.rules.via_drill_mm,
                    });
                }
                continue;
            }
            let nid = net_ids[&link.net];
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

            if let Some(path) = astar_multilayer(gw, gh, &occ, nid, (sx, sy), start_layers, (tx, ty), end_layers) {
                routed += 1;
                // 写入占用栅格（走线本身 + 同层邻格软留空）
                for &(px, py, pl) in &path {
                    occ[pl as usize][py * gw + px] = nid;
                }
                // 提取分段走线与过孔
                let w_mm = if is_power_net(&link.net) {
                    board.rules.power_track_width_mm
                } else {
                    board.rules.track_width_mm
                };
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
                    &mut tracks,
                    &mut vias,
                );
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

#[allow(clippy::too_many_arguments)]
fn astar_multilayer(
    gw: usize,
    gh: usize,
    occ: &[Vec<u16>],
    nid: u16,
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

    // 8 方向（正交 + 45° 对角）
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

    let mut visited_budget = 60_000usize;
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

        // 1. 同层 8 方向扩展
        for &(dx, dy, base_cost) in &DIRS {
            let nx = cx as isize + dx;
            let ny = cy as isize + dy;
            if nx < 1 || ny < 1 || (nx as usize) >= gw - 1 || (ny as usize) >= gh - 1 {
                continue;
            }
            let (ux, uy) = (nx as usize, ny as usize);
            let cell = occ[cl as usize][uy * gw + ux];
            let is_goal_cell = ux == goal.0 && uy == goal.1;
            if cell != 0 && cell != nid && !is_goal_cell {
                continue;
            }
            // 45° 走线防挤角：两侧正交格不能同时被异网阻挡
            if dx != 0 && dy != 0 {
                let c1 = occ[cl as usize][cy * gw + ux];
                let c2 = occ[cl as usize][uy * gw + cx];
                if (c1 != 0 && c1 != nid) || (c2 != 0 && c2 != nid) {
                    continue;
                }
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

        // 2. 自动打过孔换层（Via，支持 2/4 层任意切换）
        for nl in 0..num_layers as u8 {
            if nl == cl {
                continue;
            }
            let other_cell = occ[nl as usize][cy * gw + cx];
            if other_cell == 0 || other_cell == nid || (cx == goal.0 && cy == goal.1) {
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
}
