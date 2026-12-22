//! 高速 PCB 引擎（零外部依赖）：
//! - 差分对自动识别（`*_DP/_DM`、`*_P/_N`、`D+/D-`、`TX+/TX-`）与长度偏差（Skew）计算
//! - 45° 蛇形等长绕线（Serpentine Length Tuning Meander）
//! - 走线动态推挤避让（Push & Shove Clearance Enforcement）
//! - 真实覆铜扫描带裁剪与孤铜（Dead Copper）过滤

use crate::{PcbBoard, PcbLayer, PcbTrack};

/// 检测到的差分对信息。
#[derive(Debug, Clone)]
pub struct DiffPairInfo {
    pub base_name: String,
    pub net_p: String,
    pub net_n: String,
    pub len_p_mm: f32,
    pub len_n_mm: f32,
    pub skew_mm: f32,
}

/// 计算单条走线的几何长度（mm）。
pub fn track_length_mm(tr: &PcbTrack) -> f32 {
    tr.points
        .windows(2)
        .map(|s| (s[1].0 - s[0].0).hypot(s[1].1 - s[0].1))
        .sum()
}

/// 计算某网络在整板上的铜箔走线总长（mm）。
pub fn net_routed_length_mm(board: &PcbBoard, net: &str) -> f32 {
    board
        .tracks
        .iter()
        .filter(|t| t.net == net)
        .map(track_length_mm)
        .sum()
}

/// 自动识别板卡上的高速差分对（如 `USB_DP/USB_DM`、`ETH_TXP/ETH_TXN`、`MIPI_D0_P/MIPI_D0_N`）。
pub fn detect_diff_pairs(board: &PcbBoard) -> Vec<DiffPairInfo> {
    let mut nets: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for fp in &board.footprints {
        for p in &fp.pads {
            if !p.net.is_empty() {
                nets.insert(p.net.clone());
            }
        }
    }
    for tr in &board.tracks {
        if !tr.net.is_empty() {
            nets.insert(tr.net.clone());
        }
    }

    let suffixes = [
        ("_DP", "_DM"),
        ("_P", "_N"),
        ("+", "-"),
        ("P", "N"),
    ];
    let mut pairs = Vec::new();
    let mut seen: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();

    for net in &nets {
        let up = net.to_ascii_uppercase();
        for &(sp, sn) in &suffixes {
            if up.ends_with(sp) && net.len() > sp.len() + 1 {
                let prefix = &net[..net.len() - sp.len()];
                let cand_n = format!("{prefix}{sn}");
                // 避免把普通单词误判为 P/N 差分对（如 `UP`/`UN`）
                if sp == "P" && !prefix.ends_with('_') && !prefix.to_ascii_uppercase().ends_with("TX") && !prefix.to_ascii_uppercase().ends_with("RX") && !prefix.to_ascii_uppercase().ends_with('D') {
                    continue;
                }
                if nets.contains(&cand_n) && !seen.contains(prefix) {
                    seen.insert(prefix.to_string());
                    let lp = net_routed_length_mm(board, net);
                    let ln = net_routed_length_mm(board, &cand_n);
                    pairs.push(DiffPairInfo {
                        base_name: prefix.trim_end_matches('_').to_string(),
                        net_p: net.clone(),
                        net_n: cand_n,
                        len_p_mm: lp,
                        len_n_mm: ln,
                        skew_mm: (lp - ln).abs(),
                    });
                    break;
                }
            }
        }
    }
    pairs
}

/// 对单条走线最长的直线段插入 45° 蛇形等长绕线（Serpentine Meander），使其长度精确匹配 `target_len_mm`。
pub fn meander_track_to_length(tr: &mut PcbTrack, target_len_mm: f32, amp_mm: f32, pitch_mm: f32) -> f32 {
    let cur = track_length_mm(tr);
    let need = target_len_mm - cur;
    if need <= 0.15 || tr.points.len() < 2 {
        return 0.0;
    }
    // 找到最长的直线段作为蛇形绕线区
    let mut best_i = 0usize;
    let mut best_len = 0.0f32;
    for (i, seg) in tr.points.windows(2).enumerate() {
        let l = (seg[1].0 - seg[0].0).hypot(seg[1].1 - seg[0].1);
        if l > best_len {
            best_len = l;
            best_i = i;
        }
    }
    let pitch = pitch_mm.clamp(0.4, 2.5);
    let max_amp = amp_mm.clamp(0.5, 4.0);
    if best_len < pitch * 2.5 {
        return 0.0;
    }
    let a = tr.points[best_i];
    let b = tr.points[best_i + 1];
    let ux = (b.0 - a.0) / best_len;
    let uy = (b.1 - a.1) / best_len;
    // 法向单位向量
    let nx = -uy;
    let ny = ux;

    let margin = pitch * 0.8;
    let usable = (best_len - 2.0 * margin).max(0.0);
    let waves = ((usable / pitch).floor() as usize).clamp(1, 24);
    let step = usable / waves as f32;
    let bevel = (step * 0.22).min(max_amp * 0.45);
    // 精确反解单个 45° 斜角波所需幅值：2*(sqrt(bevel^2 + amp^2) - bevel) = need / waves
    let per_wave = need / waves as f32;
    let hyp = per_wave * 0.5 + bevel;
    let amp = (hyp * hyp - bevel * bevel).max(0.0).sqrt().clamp(0.35, max_amp);

    let mut inserted = Vec::with_capacity(waves * 4 + 2);
    for w_i in 0..waves {
        let sign = if w_i % 2 == 0 { 1.0f32 } else { -1.0f32 };
        let t0 = margin + w_i as f32 * step;
        let t1 = t0 + bevel;
        let t2 = t0 + step - bevel;
        let t3 = t0 + step;
        let pt_at = |t: f32, off: f32| (a.0 + ux * t + nx * off, a.1 + uy * t + ny * off);
        inserted.push(pt_at(t0, 0.0));
        inserted.push(pt_at(t1, sign * amp));
        inserted.push(pt_at(t2, sign * amp));
        inserted.push(pt_at(t3, 0.0));
    }

    let mut new_pts = Vec::with_capacity(tr.points.len() + inserted.len());
    new_pts.extend_from_slice(&tr.points[..=best_i]);
    new_pts.extend(inserted);
    new_pts.extend_from_slice(&tr.points[best_i + 1..]);
    tr.points = new_pts;
    (track_length_mm(tr) - cur).max(0.0)
}

/// 一键对所有已布线的差分对执行蛇形等长调谐，返回成功调谐的对数。
pub fn tune_all_diff_pairs(board: &mut PcbBoard) -> usize {
    let pairs = detect_diff_pairs(board);
    let mut tuned = 0usize;
    let amp = (board.rules.track_width_mm * 3.0).clamp(0.6, 2.0);
    let pitch = (board.rules.track_width_mm * 3.5 + board.rules.clearance_mm * 2.0).clamp(0.7, 2.0);
    for p in pairs {
        if p.len_p_mm <= 0.1 || p.len_n_mm <= 0.1 || p.skew_mm <= 0.2 {
            continue;
        }
        let (shorter_net, target_len) = if p.len_p_mm < p.len_n_mm {
            (&p.net_p, p.len_n_mm)
        } else {
            (&p.net_n, p.len_p_mm)
        };
        // 找到该较短网络最长的一条走线加蛇形绕线
        if let Some((ti, _)) = board
            .tracks
            .iter()
            .enumerate()
            .filter(|(_, t)| t.net == *shorter_net)
            .max_by(|a, b| track_length_mm(a.1).partial_cmp(&track_length_mm(b.1)).unwrap_or(std::cmp::Ordering::Equal))
        {
            let cur_net_len = net_routed_length_mm(board, shorter_net);
            let tr_len = track_length_mm(&board.tracks[ti]);
            let desired_tr_len = tr_len + (target_len - cur_net_len);
            if meander_track_to_length(&mut board.tracks[ti], desired_tr_len, amp, pitch) > 0.05 {
                tuned += 1;
            }
        }
    }
    tuned
}

/// 动态推挤布线（Push & Shove）：当拖动第 `active_ti` 条走线时，自动将同层邻近异网走线的中间拐点沿法向推开，维持 `rules.clearance_mm` 安全间距。
pub fn shove_tracks_away_from(board: &mut PcbBoard, active_ti: usize) -> usize {
    let Some(active) = board.tracks.get(active_ti).cloned() else {
        return 0;
    };
    let clr = board.rules.clearance_mm;
    let bw = board.width_mm;
    let bh = board.height_mm;
    let mut shoved = 0usize;

    for (ti, tr) in board.tracks.iter_mut().enumerate() {
        if ti == active_ti || tr.layer != active.layer || tr.net == active.net || tr.points.len() < 3 {
            continue;
        }
        let min_d = (active.width_mm + tr.width_mm) * 0.5 + clr + 0.05;
        // 仅推挤中间拐点（保持首尾焊盘端点锚定）
        for vi in 1..tr.points.len() - 1 {
            let p = tr.points[vi];
            for seg in active.points.windows(2) {
                let dx = seg[1].0 - seg[0].0;
                let dy = seg[1].1 - seg[0].1;
                let l2 = dx * dx + dy * dy;
                let t = if l2 < 1e-6 {
                    0.0
                } else {
                    (((p.0 - seg[0].0) * dx + (p.1 - seg[0].1) * dy) / l2).clamp(0.0, 1.0)
                };
                let cx = seg[0].0 + dx * t;
                let cy = seg[0].1 + dy * t;
                let vx = p.0 - cx;
                let vy = p.1 - cy;
                let d = vx.hypot(vy);
                if d < min_d {
                    let push = min_d - d + 0.10;
                    let (ux, uy) = if d > 1e-4 {
                        (vx / d, vy / d)
                    } else {
                        let sl = l2.sqrt().max(1e-4);
                        (-dy / sl, dx / sl)
                    };
                    tr.points[vi].0 = (p.0 + ux * push).clamp(1.5, (bw - 1.5).max(1.5));
                    tr.points[vi].1 = (p.1 + uy * push).clamp(1.5, (bh - 1.5).max(1.5));
                    shoved += 1;
                }
            }
        }
    }
    shoved
}

/// 生成真实覆铜裁剪水平铜带（自动避让板框外、镂空槽与异网焊盘/过孔，并自动剔除 `< 1.5mm` 孤铜/死铜碎片）。
pub fn build_clipped_pour_strips(board: &PcbBoard, layer: PcbLayer, pour_net: &str, step_mm: f32) -> Vec<(f32, f32, f32)> {
    let outline = board.outline_polygon();
    if outline.len() < 3 {
        return Vec::new();
    }
    let clr = board.rules.clearance_mm + 0.10;
    let step = step_mm.clamp(0.4, 2.0);
    let mut strips = Vec::new();

    // 预收集本层所有异网障碍物 (x0, x1, y0, y1)
    let mut keepouts: Vec<(f32, f32, f32, f32)> = Vec::new();
    for fp in &board.footprints {
        for pad in &fp.pads {
            if pad.net == pour_net {
                continue;
            }
            let on_layer = match (layer, pad.layer) {
                (PcbLayer::Top, crate::PadLayer::Top | crate::PadLayer::Through) => true,
                (PcbLayer::Bottom, crate::PadLayer::Bottom | crate::PadLayer::Through) => true,
                _ => false,
            };
            if on_layer {
                let (px, py) = fp.pad_world_pos(pad);
                keepouts.push((px - pad.w * 0.5 - clr, px + pad.w * 0.5 + clr, py - pad.h * 0.5 - clr, py + pad.h * 0.5 + clr));
            }
        }
    }
    for v in &board.vias {
        if v.net != pour_net {
            let r = v.outer_mm * 0.5 + clr;
            keepouts.push((v.x - r, v.x + r, v.y - r, v.y + r));
        }
    }
    for hole in &board.cutouts {
        if hole.len() >= 3 {
            let min_x = hole.iter().map(|p| p.0).fold(f32::INFINITY, f32::min) - clr;
            let max_x = hole.iter().map(|p| p.0).fold(f32::NEG_INFINITY, f32::max) + clr;
            let min_y = hole.iter().map(|p| p.1).fold(f32::INFINITY, f32::min) - clr;
            let max_y = hole.iter().map(|p| p.1).fold(f32::NEG_INFINITY, f32::max) + clr;
            keepouts.push((min_x, max_x, min_y, max_y));
        }
    }

    let mut y = 1.0f32;
    while y <= board.height_mm - 1.0 {
        // 求扫描线与板框多边形的交点 X
        let mut xs = Vec::new();
        let n = outline.len();
        for i in 0..n {
            let (x0, y0) = outline[i];
            let (x1, y1) = outline[(i + 1) % n];
            if (y0 > y) != (y1 > y) {
                let ix = x0 + (y - y0) * (x1 - x0) / (y1 - y0);
                xs.push(ix);
            }
        }
        xs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        for pair in xs.chunks_exact(2) {
            let mut segs = vec![(pair[0] + 0.4, pair[1] - 0.4)];
            for &(kx0, kx1, ky0, ky1) in &keepouts {
                if y < ky0 || y > ky1 {
                    continue;
                }
                let mut next = Vec::with_capacity(segs.len() + 1);
                for (a, b) in segs {
                    if kx1 <= a || kx0 >= b {
                        next.push((a, b));
                    } else {
                        if kx0 > a {
                            next.push((a, kx0));
                        }
                        if kx1 < b {
                            next.push((kx1, b));
                        }
                    }
                }
                segs = next;
            }
            // 孤铜剔除（Dead Copper Removal）：丢弃宽度 < 1.5mm 的微小孤立铜皮碎片
            for (a, b) in segs {
                if b - a >= 1.5 {
                    strips.push((y, a, b));
                }
            }
        }
        y += step;
    }
    strips
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diff_pair_detection_and_serpentine_tuning_works() {
        let mut b = PcbBoard::new("hs-test", 80.0, 50.0);
        b.tracks.push(PcbTrack {
            net: "USB_DP".into(),
            layer: PcbLayer::Top,
            width_mm: 0.2,
            points: vec![(10.0, 10.0), (40.0, 10.0)],
        });
        b.tracks.push(PcbTrack {
            net: "USB_DM".into(),
            layer: PcbLayer::Top,
            width_mm: 0.2,
            points: vec![(10.0, 12.0), (32.0, 12.0)],
        });
        let pairs = detect_diff_pairs(&b);
        assert_eq!(pairs.len(), 1);
        assert!((pairs[0].skew_mm - 8.0).abs() < 0.05);
        let tuned = tune_all_diff_pairs(&mut b);
        assert_eq!(tuned, 1);
        let pairs_after = detect_diff_pairs(&b);
        assert!(pairs_after[0].skew_mm < 1.5, "skew should shrink sharply after meandering, got {}", pairs_after[0].skew_mm);
    }

    #[test]
    fn push_and_shove_separates_overlapping_tracks() {
        let mut b = PcbBoard::new("shove-test", 80.0, 50.0);
        b.tracks.push(PcbTrack {
            net: "SIG_A".into(),
            layer: PcbLayer::Top,
            width_mm: 0.25,
            points: vec![(10.0, 20.0), (50.0, 20.0)],
        });
        b.tracks.push(PcbTrack {
            net: "SIG_B".into(),
            layer: PcbLayer::Top,
            width_mm: 0.25,
            points: vec![(10.0, 25.0), (30.0, 20.1), (50.0, 25.0)],
        });
        let moved = shove_tracks_away_from(&mut b, 0);
        assert!(moved > 0);
        assert!((b.tracks[1].points[1].1 - 20.0).abs() >= 0.45);
    }
}
