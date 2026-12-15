//! 主流 EDA 原理图逆向导入：
//! - **KiCad 7/8/9 原理图（`.kicad_sch`）**：S-expression 解析、坐标/旋转还原、并查集网络重建；
//! - **立创EDA / EasyEDA 原理图（`.easyeda.json`）**：支持 `#@$` / `#@` 分隔、5 段 / 7 段 `^^` 引脚、多点折线 `W~`。

use std::collections::{BTreeMap, BTreeSet};

use crate::model::labels::{LabelKind, NetLabel};
use crate::model::library::Library;
use crate::model::refdes::{next_refdes, prefix_for};
use crate::model::routing::dist_to_segment;
use crate::model::scene::{Element, Scene, Sheet};
use crate::model::text::{TextItem, TextStyle};

/// KiCad 毫米坐标（2.54mm = 100mil = 1U）→ ZSCH 世界坐标（20px = 1U）。
#[inline]
fn mm_to_px(mm: f32) -> f32 {
    (mm / 2.54) * 20.0
}

#[inline]
fn snap_20(v: f32) -> f32 {
    (v / 20.0).round() * 20.0
}

/// 若靠近 20px 整格点（1.5px 内）则吸附到整格，否则保留精确值。
#[inline]
fn snap_near_20(v: f32) -> f32 {
    let s = snap_20(v);
    if (v - s).abs() <= 1.5 {
        s
    } else {
        v
    }
}

#[inline]
fn easyeda_to_px(v: f32) -> f32 {
    v * 2.0
}

// ── 轻量平衡 S-expression 解析器 ─────────────────────────────────────────
#[derive(Debug, Clone)]
enum Sexp {
    Atom(String),
    List(Vec<Sexp>),
}

impl Sexp {
    fn as_list(&self) -> Option<&[Sexp]> {
        match self {
            Sexp::List(v) => Some(v),
            Sexp::Atom(_) => None,
        }
    }

    fn as_atom(&self) -> Option<&str> {
        match self {
            Sexp::Atom(s) => Some(s.as_str()),
            Sexp::List(_) => None,
        }
    }

    fn head(&self) -> Option<&str> {
        self.as_list()?.first()?.as_atom()
    }

    fn find_child(&self, name: &str) -> Option<&Sexp> {
        self.as_list()?
            .iter()
            .skip(1)
            .find(|c| c.head() == Some(name))
    }

    fn children<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Sexp> {
        let slice = self.as_list().unwrap_or(&[]);
        slice
            .iter()
            .skip(1)
            .filter(move |c| c.head() == Some(name))
    }
}

fn parse_sexp(src: &str) -> Result<Sexp, String> {
    let chars: Vec<char> = src.chars().collect();
    let mut i = 0usize;

    fn skip_ws(chars: &[char], i: &mut usize) {
        while *i < chars.len() {
            if chars[*i].is_whitespace() {
                *i += 1;
            } else {
                break;
            }
        }
    }

    fn parse_node(chars: &[char], i: &mut usize) -> Result<Sexp, String> {
        skip_ws(chars, i);
        if *i >= chars.len() {
            return Err("意外的 S-expression 结尾".into());
        }
        if chars[*i] == '(' {
            *i += 1;
            let mut items = Vec::new();
            loop {
                skip_ws(chars, i);
                if *i >= chars.len() {
                    return Err("S-expression 括号未闭合".into());
                }
                if chars[*i] == ')' {
                    *i += 1;
                    return Ok(Sexp::List(items));
                }
                items.push(parse_node(chars, i)?);
            }
        } else if chars[*i] == '"' {
            *i += 1;
            let mut s = String::new();
            while *i < chars.len() {
                let c = chars[*i];
                if c == '\\' {
                    *i += 1;
                    if *i >= chars.len() {
                        return Err("字符串转义未闭合".into());
                    }
                    match chars[*i] {
                        'n' => s.push('\n'),
                        'r' => s.push('\r'),
                        't' => s.push('\t'),
                        other => s.push(other),
                    }
                    *i += 1;
                } else if c == '"' {
                    *i += 1;
                    return Ok(Sexp::Atom(s));
                } else {
                    s.push(c);
                    *i += 1;
                }
            }
            Err("S-expression 字符串未闭合".into())
        } else {
            let start = *i;
            while *i < chars.len()
                && !chars[*i].is_whitespace()
                && chars[*i] != '('
                && chars[*i] != ')'
            {
                *i += 1;
            }
            let atom: String = chars[start..*i].iter().collect();
            Ok(Sexp::Atom(atom))
        }
    }

    let root = parse_node(&chars, &mut i)?;
    Ok(root)
}

fn parse_at_node(node: &Sexp) -> Option<(f32, f32, f32)> {
    let items = node.as_list()?;
    let x = items.get(1)?.as_atom()?.parse::<f32>().ok()?;
    let y = items.get(2)?.as_atom()?.parse::<f32>().ok()?;
    let rot = items
        .get(3)
        .and_then(|a| a.as_atom())
        .and_then(|s| s.parse::<f32>().ok())
        .unwrap_or(0.0);
    Some((x, y, rot))
}

fn resolve_component_name(raw: &str, lib: &Library) -> String {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("zhul:") {
        if let Some(mcu) = rest.strip_prefix("mcu_") {
            let cand = format!("mcu.{mcu}");
            if lib.get(&cand).is_some() || crate::model::mcu_catalog::is_mcu_component(&cand) {
                return cand;
            }
        }
        if lib.get(rest).is_some() {
            return rest.to_string();
        }
        let dashed = rest.replace('_', "-");
        if lib.get(&dashed).is_some() {
            return dashed;
        }
        let dotted = rest.replace('_', ".");
        if lib.get(&dotted).is_some() {
            return dotted;
        }
        return rest.to_string();
    }
    if lib.get(trimmed).is_some() || crate::model::mcu_catalog::is_mcu_component(trimmed) {
        return trimmed.to_string();
    }
    let lower = trimmed.to_ascii_lowercase();
    if trimmed == "Device:R" || trimmed.starts_with("Device:R_") || lower == "r" {
        return "resistor".into();
    }
    if trimmed == "Device:C" || trimmed.starts_with("Device:C_") || lower == "c" {
        return "capacitor".into();
    }
    if trimmed == "Device:LED" || trimmed.starts_with("Device:LED_") || lower == "led" {
        return "led".into();
    }
    if trimmed == "Device:D" || trimmed.starts_with("Device:D_") || lower == "d" || lower == "diode" {
        return "diode".into();
    }
    if let Some((_, rhs)) = trimmed.split_once(':') {
        let rhs_l = rhs.to_ascii_lowercase();
        if lib.get(&rhs_l).is_some() {
            return rhs_l;
        }
        let dashed = rhs_l.replace('_', "-");
        if lib.get(&dashed).is_some() {
            return dashed;
        }
        return rhs_l;
    }
    trimmed.to_string()
}

fn try_extract_passive_param(component: &str, value_str: &str, params: &mut BTreeMap<String, f64>) {
    let v = value_str.trim();
    if v.is_empty() || v.eq_ignore_ascii_case(component) {
        return;
    }
    match component {
        "resistor" => {
            if let Some(val) = crate::app::params::parse_engineering_value(v) {
                if val > 0.0 {
                    params.insert("resistance".into(), val);
                }
            }
        }
        "capacitor" => {
            if let Some(val) = crate::app::params::parse_engineering_value(v) {
                if val > 0.0 {
                    params.insert("capacitance".into(), val);
                }
            }
        }
        "dc-source" => {
            if let Some(val) = crate::app::params::parse_engineering_value(v) {
                params.insert("voltage".into(), val);
            }
        }
        "led" => {
            let stripped = v.strip_prefix("LED").map(str::trim).unwrap_or(v);
            if let Some(val) = crate::app::params::parse_engineering_value(stripped) {
                if val > 0.0 {
                    params.insert("forward_voltage_v".into(), val);
                }
            }
        }
        _ => {}
    }
}

// ── 并查集 + 几何网络重建 ────────────────────────────────────────────────
struct UnionFind {
    parent: Vec<usize>,
}

impl UnionFind {
    fn new(n: usize) -> Self {
        Self { parent: (0..n).collect() }
    }

    fn find(&mut self, mut x: usize) -> usize {
        while self.parent[x] != x {
            self.parent[x] = self.parent[self.parent[x]];
            x = self.parent[x];
        }
        x
    }

    fn union(&mut self, a: usize, b: usize) {
        let ra = self.find(a);
        let rb = self.find(b);
        if ra != rb {
            self.parent[rb] = ra;
        }
    }
}

#[derive(Clone)]
struct PinAnchor {
    el_idx: usize,
    pin_id: String,
    pos: (f32, f32),
}

#[derive(Clone)]
struct LabelAnchor {
    name: String,
    is_global: bool,
    pos: (f32, f32),
    emit_net_label: bool,
}

#[inline]
fn dist_pt(a: (f32, f32), b: (f32, f32)) -> f32 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

type WireSeg = ((f32, f32), (f32, f32));

fn reconstruct_nets(
    elements: &mut [Element],
    wire_segs: &[WireSeg],
    junctions: &[(f32, f32)],
    pin_anchors: &[PinAnchor],
    labels: &[LabelAnchor],
    texts: Vec<TextItem>,
) -> Scene {
    let nw = wire_segs.len();
    let np = pin_anchors.len();
    let nl = labels.len();
    let mut uf = UnionFind::new(nw + np + nl);

    // 1. 导线之间相接（端点碰端点或端点落在另一导线线段上 / 接点覆盖）
    for (i, &(a0, a1)) in wire_segs.iter().enumerate() {
        for (j, &(b0, b1)) in wire_segs.iter().enumerate().skip(i + 1) {
            let touch = dist_to_segment(a0, b0, b1) <= 2.5
                || dist_to_segment(a1, b0, b1) <= 2.5
                || dist_to_segment(b0, a0, a1) <= 2.5
                || dist_to_segment(b1, a0, a1) <= 2.5;
            if touch {
                uf.union(i, j);
            }
        }
    }

    // 2. 接点 J~ / junction 合并穿过该点（4px 内）的导线
    for &jpt in junctions {
        let mut first_w: Option<usize> = None;
        for (i, &(a, b)) in wire_segs.iter().enumerate() {
            if dist_to_segment(jpt, a, b) <= 4.0 {
                if let Some(fw) = first_w {
                    uf.union(fw, i);
                } else {
                    first_w = Some(i);
                }
            }
        }
    }

    // 3. 引脚连接到导线（5px 容差）或直接与其他引脚相碰（5px 容差）
    for (pi, pa) in pin_anchors.iter().enumerate() {
        let p_node = nw + pi;
        for (wi, &(wa, wb)) in wire_segs.iter().enumerate() {
            if dist_to_segment(pa.pos, wa, wb) <= 5.0 {
                uf.union(wi, p_node);
            }
        }
        for (pj, pb) in pin_anchors.iter().enumerate().skip(pi + 1) {
            if dist_pt(pa.pos, pb.pos) <= 5.0 {
                uf.union(p_node, nw + pj);
            }
        }
    }

    // 4. 网络标签 / 电源符号锚定到最近的导线或引脚（10px 容差，优先 5px 内导线）
    for (li, lbl) in labels.iter().enumerate() {
        let l_node = nw + np + li;
        let mut best_w: Option<(f32, usize)> = None;
        for (wi, &(wa, wb)) in wire_segs.iter().enumerate() {
            let d = dist_to_segment(lbl.pos, wa, wb);
            if d <= 8.0 && best_w.is_none_or(|b| d < b.0) {
                best_w = Some((d, wi));
            }
        }
        if let Some((_, wi)) = best_w {
            uf.union(wi, l_node);
        } else {
            let mut best_p: Option<(f32, usize)> = None;
            for (pi, pa) in pin_anchors.iter().enumerate() {
                let d = dist_pt(lbl.pos, pa.pos);
                if d <= 10.0 && best_p.is_none_or(|b| d < b.0) {
                    best_p = Some((d, nw + pi));
                }
            }
            if let Some((_, pn)) = best_p {
                uf.union(pn, l_node);
            }
        }
    }

    // 5. 同名标签（local / global）在同一图纸内合并为同一网络
    let mut name_first_node: BTreeMap<String, usize> = BTreeMap::new();
    for (li, lbl) in labels.iter().enumerate() {
        if lbl.name.is_empty() {
            continue;
        }
        let l_node = nw + np + li;
        if let Some(&prev) = name_first_node.get(&lbl.name) {
            uf.union(prev, l_node);
        } else {
            name_first_node.insert(lbl.name.clone(), l_node);
        }
    }

    // 6. 按连通分量收集引脚、导线与标签
    struct Comp {
        pins: Vec<usize>,
        wires: Vec<usize>,
        label_name: Option<String>,
    }
    let mut comps: BTreeMap<usize, Comp> = BTreeMap::new();
    for wi in 0..nw {
        let r = uf.find(wi);
        comps
            .entry(r)
            .or_insert_with(|| Comp { pins: Vec::new(), wires: Vec::new(), label_name: None })
            .wires
            .push(wi);
    }
    for pi in 0..np {
        let r = uf.find(nw + pi);
        comps
            .entry(r)
            .or_insert_with(|| Comp { pins: Vec::new(), wires: Vec::new(), label_name: None })
            .pins
            .push(pi);
    }
    for (li, lbl) in labels.iter().enumerate() {
        let r = uf.find(nw + np + li);
        let entry = comps.entry(r).or_insert_with(|| Comp {
            pins: Vec::new(),
            wires: Vec::new(),
            label_name: None,
        });
        if entry.label_name.is_none() || lbl.is_global {
            entry.label_name = Some(lbl.name.clone());
        }
    }

    let mut nets: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut net_routes: BTreeMap<String, Vec<(f32, f32)>> = BTreeMap::new();
    let mut used_names: BTreeSet<String> = BTreeSet::new();
    for c in comps.values() {
        if let Some(ref name) = c.label_name {
            used_names.insert(name.clone());
        }
    }

    let mut auto_idx = 1usize;
    let mut root_to_net: BTreeMap<usize, String> = BTreeMap::new();
    for (root, c) in &comps {
        if c.pins.is_empty() {
            continue;
        }
        if c.pins.len() < 2 && c.label_name.is_none() {
            continue;
        }
        let net_name = if let Some(ref name) = c.label_name {
            name.clone()
        } else {
            loop {
                let cand = format!("N{auto_idx}");
                auto_idx += 1;
                if !used_names.contains(&cand) {
                    used_names.insert(cand.clone());
                    break cand;
                }
            }
        };
        root_to_net.insert(*root, net_name.clone());
        let entry = nets.entry(net_name.clone()).or_default();
        for &pi in &c.pins {
            let pa = &pin_anchors[pi];
            let el = &mut elements[pa.el_idx];
            el.pins.insert(pa.pin_id.clone(), net_name.clone());
            let pin_ref = format!("{}.{}", el.id, pa.pin_id);
            if !entry.contains(&pin_ref) {
                entry.push(pin_ref);
            }
        }

        // 对于两端网且导线形成连续链条的网，保留 net_routes 走线折线
        if c.pins.len() == 2 && !c.wires.is_empty() {
            let p_start = pin_anchors[c.pins[0]].pos;
            let p_end = pin_anchors[c.pins[1]].pos;
            if let Some(chain) = build_wire_chain(&c.wires, wire_segs, p_start, p_end) {
                if chain.len() >= 2 {
                    net_routes.insert(net_name, chain);
                }
            }
        }
    }

    let mut net_labels = Vec::new();
    for (li, lbl) in labels.iter().enumerate() {
        if !lbl.emit_net_label {
            continue;
        }
        let r = uf.find(nw + np + li);
        let net = root_to_net.get(&r).cloned().unwrap_or_else(|| lbl.name.clone());
        net_labels.push(NetLabel {
            net,
            text: lbl.name.clone(),
            kind: if lbl.is_global { LabelKind::Global } else { LabelKind::Local },
            x: lbl.pos.0,
            y: lbl.pos.1,
        });
    }

    let mut max_x = 800.0_f32;
    let mut max_y = 600.0_f32;
    for el in elements.iter() {
        max_x = max_x.max(el.x + 200.0);
        max_y = max_y.max(el.y + 200.0);
    }
    for (a, b) in wire_segs {
        max_x = max_x.max(a.0 + 100.0).max(b.0 + 100.0);
        max_y = max_y.max(a.1 + 100.0).max(b.1 + 100.0);
    }

    Scene {
        format: "zsch/1".into(),
        sheet: Sheet {
            w: snap_20(max_x),
            h: snap_20(max_y),
            grid: 20.0,
            symbol_scale: Some(4.0),
        },
        elements: elements.to_vec(),
        nets,
        values: BTreeMap::new(),
        io_v: Some(3.3),
        net_routes,
        wire_45: BTreeSet::new(),
        net_trunks: BTreeMap::new(),
        net_labels,
        label_nets: BTreeSet::new(),
        net_port_pos: BTreeMap::new(),
        net_label_pos: BTreeMap::new(),
        buses: Vec::new(),
        subsheets: Vec::new(),
        texts,
        sim_duration_ms: None,
        sim_step_us: None,
            no_connects: std::collections::BTreeSet::new(),
            title_block: None,
            modules: Vec::new(),
            page_name: "主图".into(),
            extra_pages: Vec::new(),
    }
}

fn build_wire_chain(
    wire_indices: &[usize],
    wire_segs: &[WireSeg],
    start: (f32, f32),
    end: (f32, f32),
) -> Option<Vec<(f32, f32)>> {
    let mut used = vec![false; wire_indices.len()];
    let mut pts = vec![start];
    let mut cur = start;
    for _ in 0..wire_indices.len() {
        if dist_pt(cur, end) <= 5.0 {
            break;
        }
        let mut next_step: Option<(usize, (f32, f32))> = None;
        for (k, &wi) in wire_indices.iter().enumerate() {
            if used[k] {
                continue;
            }
            let (a, b) = wire_segs[wi];
            if dist_pt(cur, a) <= 3.0 {
                next_step = Some((k, b));
                break;
            }
            if dist_pt(cur, b) <= 3.0 {
                next_step = Some((k, a));
                break;
            }
        }
        let (k, nxt) = next_step?;
        used[k] = true;
        if dist_pt(*pts.last().unwrap(), nxt) > 0.5 {
            pts.push(nxt);
        }
        cur = nxt;
    }
    if dist_pt(cur, end) <= 5.0 {
        if dist_pt(*pts.last().unwrap(), end) > 0.5 {
            *pts.last_mut().unwrap() = end;
        }
        Some(pts)
    } else {
        None
    }
}

/// 逆向导入 KiCad 7/8/9 `.kicad_sch` S-expression 原理图。
pub fn import_kicad_sch(src: &str, lib: &Library) -> Result<Scene, String> {
    let root = parse_sexp(src)?;
    if root.head() != Some("kicad_sch") {
        return Err("无效的 KiCad 原理图：根节点不是 (kicad_sch ...)".into());
    }

    let mut elements: Vec<Element> = Vec::new();
    let mut used_ids: Vec<String> = Vec::new();
    let mut wire_segs: Vec<((f32, f32), (f32, f32))> = Vec::new();
    let mut junctions: Vec<(f32, f32)> = Vec::new();
    let mut labels: Vec<LabelAnchor> = Vec::new();
    let mut texts: Vec<TextItem> = Vec::new();

    for sym_node in root.children("symbol") {
        let lib_id = sym_node
            .find_child("lib_id")
            .and_then(|n| n.as_list())
            .and_then(|l| l.get(1))
            .and_then(|a| a.as_atom())
            .unwrap_or("");
        let (kx, ky, krot) = sym_node
            .find_child("at")
            .and_then(parse_at_node)
            .unwrap_or((0.0, 0.0, 0.0));
        let px = snap_20(mm_to_px(kx));
        let py = snap_20(mm_to_px(ky));

        let mut reference = String::new();
        let mut value_str = String::new();
        for prop in sym_node.children("property") {
            let items = prop.as_list().unwrap_or(&[]);
            let pname = items.get(1).and_then(|a| a.as_atom()).unwrap_or("");
            let pval = items.get(2).and_then(|a| a.as_atom()).unwrap_or("");
            if pname == "Reference" {
                reference = pval.to_string();
            } else if pname == "Value" {
                value_str = pval.to_string();
            }
        }

        // power:GND / power:VCC / power:+3V3 / power:+5V -> 全局电源/地标签
        if let Some(power_name) = lib_id.strip_prefix("power:") {
            let rail = if !value_str.is_empty() && value_str != "~" {
                value_str.clone()
            } else {
                power_name.to_string()
            };
            labels.push(LabelAnchor {
                name: rail,
                is_global: true,
                pos: (snap_near_20(mm_to_px(kx)), snap_near_20(mm_to_px(ky))),
                emit_net_label: true,
            });
            continue;
        }

        let component = resolve_component_name(lib_id, lib);
        let rot = (-(krot.round() as i32)).rem_euclid(360);
        let mirror = sym_node.find_child("mirror").is_some();

        let id = if !reference.is_empty() && !used_ids.contains(&reference) {
            reference
        } else {
            next_refdes(used_ids.iter().map(|s| s.as_str()), prefix_for(&component))
        };
        used_ids.push(id.clone());

        let symbol_name = lib
            .get(&component)
            .map(|p| p.symbol.name.clone())
            .unwrap_or_else(|| component.clone());

        let mut params = BTreeMap::new();
        try_extract_passive_param(&component, &value_str, &mut params);

        elements.push(Element {
            id,
            component,
            symbol: symbol_name,
            x: px,
            y: py,
            rotation: rot,
            mirror,
            pins: BTreeMap::new(),
            params,
            pin_drives: BTreeMap::new(),
            firmware: None,
            footprint: None,
            lcsc: None,
        });
    }

    for wire_node in root.children("wire") {
        if let Some(pts_node) = wire_node.find_child("pts") {
            let mut pts: Vec<(f32, f32)> = Vec::new();
            for xy_node in pts_node.children("xy") {
                if let Some(items) = xy_node.as_list() {
                    if let (Some(x), Some(y)) = (
                        items.get(1).and_then(|a| a.as_atom()).and_then(|s| s.parse::<f32>().ok()),
                        items.get(2).and_then(|a| a.as_atom()).and_then(|s| s.parse::<f32>().ok()),
                    ) {
                        pts.push((snap_near_20(mm_to_px(x)), snap_near_20(mm_to_px(y))));
                    }
                }
            }
            for w in pts.windows(2) {
                wire_segs.push((w[0], w[1]));
            }
        }
    }

    for j_node in root.children("junction") {
        if let Some((jx, jy, _)) = j_node.find_child("at").and_then(parse_at_node) {
            junctions.push((snap_near_20(mm_to_px(jx)), snap_near_20(mm_to_px(jy))));
        }
    }

    for l_node in root.children("label") {
        let name = l_node
            .as_list()
            .and_then(|l| l.get(1))
            .and_then(|a| a.as_atom())
            .unwrap_or("")
            .to_string();
        if let Some((lx, ly, _)) = l_node.find_child("at").and_then(parse_at_node) {
            if !name.is_empty() {
                labels.push(LabelAnchor {
                    name,
                    is_global: false,
                    pos: (mm_to_px(lx), mm_to_px(ly)),
                    emit_net_label: false,
                });
            }
        }
    }

    for gl_node in root.children("global_label") {
        let name = gl_node
            .as_list()
            .and_then(|l| l.get(1))
            .and_then(|a| a.as_atom())
            .unwrap_or("")
            .to_string();
        if let Some((lx, ly, _)) = gl_node.find_child("at").and_then(parse_at_node) {
            if !name.is_empty() {
                labels.push(LabelAnchor {
                    name,
                    is_global: true,
                    pos: (mm_to_px(lx), mm_to_px(ly)),
                    emit_net_label: true,
                });
            }
        }
    }

    for t_node in root.children("text") {
        let txt = t_node
            .as_list()
            .and_then(|l| l.get(1))
            .and_then(|a| a.as_atom())
            .unwrap_or("")
            .to_string();
        if let Some((tx, ty, _)) = t_node.find_child("at").and_then(parse_at_node) {
            if !txt.is_empty() {
                let id = format!("T{}", texts.len() + 1);
                texts.push(TextItem {
                    id,
                    x: snap_near_20(mm_to_px(tx)),
                    y: snap_near_20(mm_to_px(ty)),
                    text: txt,
                    style: TextStyle::default(),
                });
            }
        }
    }

    let mut pin_anchors = Vec::new();
    for (ei, el) in elements.iter().enumerate() {
        let sym = lib.symbol_for(el);
        for pin in &sym.pins {
            if let Some(pos) = el.pin_world(&sym, &pin.id, 4.0) {
                pin_anchors.push(PinAnchor {
                    el_idx: ei,
                    pin_id: pin.id.clone(),
                    pos,
                });
            }
        }
    }

    Ok(reconstruct_nets(
        &mut elements,
        &wire_segs,
        &junctions,
        &pin_anchors,
        &labels,
        texts,
    ))
}

fn split_easyeda_lib(shape: &str) -> Vec<&str> {
    if shape.contains("#@$") {
        let mut parts: Vec<&str> = shape.split("#@$").collect();
        if let Some(first) = parts.first().copied() {
            if let Some((head, sub0)) = first.split_once("#@") {
                parts[0] = head;
                parts.insert(1, sub0);
            }
        }
        parts
    } else if shape.contains("#@") {
        shape.split("#@").collect()
    } else {
        vec![shape]
    }
}

fn parse_easyeda_attrs(attrs: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let parts: Vec<&str> = attrs.split('`').collect();
    let mut i = 0;
    while i + 1 < parts.len() {
        let k = parts[i].trim();
        let v = parts[i + 1].trim();
        if !k.is_empty() {
            out.insert(k.to_string(), v.to_string());
        }
        i += 2;
    }
    out
}

fn extract_easyeda_text_value(fields: &[&str]) -> Option<String> {
    for (i, &f) in fields.iter().enumerate() {
        if matches!(f, "start" | "middle" | "end") {
            if let Some(&val) = fields.get(i + 1) {
                if !val.is_empty() {
                    return Some(val.to_string());
                }
            }
        }
    }
    fields
        .get(12)
        .or_else(|| fields.get(11))
        .map(|s| s.to_string())
        .filter(|s| !s.is_empty())
}

/// 逆向导入立创EDA / EasyEDA Standard 原理图 JSON（`.easyeda.json`）。
pub fn import_easyeda_json(src: &str, lib: &Library) -> Result<Scene, String> {
    let val: serde_json::Value =
        serde_json::from_str(src).map_err(|e| format!("解析 EasyEDA JSON 失败：{e}"))?;
    let shapes = val
        .get("shape")
        .and_then(|v| v.as_array())
        .ok_or_else(|| "无效的 EasyEDA JSON：缺少 shape 数组".to_string())?;

    let mut elements: Vec<Element> = Vec::new();
    let mut used_ids: Vec<String> = Vec::new();
    let mut explicit_pins: Vec<Vec<(String, (f32, f32))>> = Vec::new();
    let mut wire_segs: Vec<((f32, f32), (f32, f32))> = Vec::new();
    let mut junctions: Vec<(f32, f32)> = Vec::new();
    let mut labels: Vec<LabelAnchor> = Vec::new();
    let mut texts: Vec<TextItem> = Vec::new();

    for item in shapes {
        let Some(s) = item.as_str() else { continue };
        if s.starts_with("LIB~") {
            let chunks = split_easyeda_lib(s);
            let head_fields: Vec<&str> = chunks[0].split('~').collect();
            let cx = head_fields.get(1).and_then(|x| x.parse::<f32>().ok()).unwrap_or(0.0);
            let cy = head_fields.get(2).and_then(|x| x.parse::<f32>().ok()).unwrap_or(0.0);
            let attrs = head_fields
                .get(3)
                .map(|a| parse_easyeda_attrs(a))
                .unwrap_or_default();
            let rot = head_fields
                .get(4)
                .and_then(|r| r.parse::<f32>().ok())
                .map(|r| (r.round() as i32).rem_euclid(360))
                .unwrap_or(0);

            let mut refdes = String::new();
            let mut val_str = attrs.get("Name").cloned().unwrap_or_default();
            let mut pin_pts: Vec<(String, (f32, f32))> = Vec::new();

            for sub in chunks.iter().skip(1) {
                if sub.starts_with("T~P~") {
                    let fields: Vec<&str> = sub.split('~').collect();
                    if let Some(txt) = extract_easyeda_text_value(&fields) {
                        refdes = txt;
                    }
                } else if sub.starts_with("T~N~") {
                    let fields: Vec<&str> = sub.split('~').collect();
                    if let Some(txt) = extract_easyeda_text_value(&fields) {
                        val_str = txt;
                    }
                } else if sub.starts_with("P~") {
                    let segs: Vec<&str> = sub.split("^^").collect();
                    let p0: Vec<&str> = segs.first().copied().unwrap_or("").split('~').collect();
                    let px = p0.get(4).and_then(|v| v.parse::<f32>().ok()).map(easyeda_to_px);
                    let py = p0.get(5).and_then(|v| v.parse::<f32>().ok()).map(easyeda_to_px);
                    let pin_name = if let Some(s3) = segs.get(3).copied() {
                        if s3.contains('~') {
                            s3.split('~').nth(4).unwrap_or("").trim().to_string()
                        } else if !s3.trim().starts_with('#') {
                            s3.trim().to_string()
                        } else {
                            segs.iter()
                                .skip(2)
                                .find_map(|s| {
                                    if s.contains('~') {
                                        s.split('~').nth(4).map(str::trim).filter(|x| !x.is_empty())
                                    } else {
                                        None
                                    }
                                })
                                .unwrap_or("")
                                .to_string()
                        }
                    } else {
                        p0.get(3).copied().unwrap_or("").trim().to_string()
                    };
                    if let (Some(x), Some(y)) = (px, py) {
                        if !pin_name.is_empty() {
                            pin_pts.push((pin_name, (snap_near_20(x), snap_near_20(y))));
                        }
                    }
                }
            }

            let pkg_hint = attrs
                .get("package")
                .map(String::as_str)
                .filter(|x| !x.is_empty())
                .or_else(|| attrs.get("Name").map(String::as_str))
                .or_else(|| attrs.get("pre").map(String::as_str))
                .unwrap_or("");
            let component = resolve_component_name(pkg_hint, lib);

            let id = if !refdes.is_empty() && !used_ids.contains(&refdes) {
                refdes
            } else {
                let pre = attrs
                    .get("pre")
                    .map(String::as_str)
                    .filter(|p| !p.is_empty())
                    .unwrap_or_else(|| prefix_for(&component));
                next_refdes(used_ids.iter().map(|s| s.as_str()), pre)
            };
            used_ids.push(id.clone());

            let symbol_name = lib
                .get(&component)
                .map(|p| p.symbol.name.clone())
                .unwrap_or_else(|| component.clone());

            let mut params = BTreeMap::new();
            try_extract_passive_param(&component, &val_str, &mut params);

            elements.push(Element {
                id,
                component,
                symbol: symbol_name,
                x: snap_20(easyeda_to_px(cx)),
                y: snap_20(easyeda_to_px(cy)),
                rotation: rot,
                mirror: false,
                pins: BTreeMap::new(),
                params,
                pin_drives: BTreeMap::new(),
                firmware: None,
            footprint: None,
            lcsc: None,
            });
            explicit_pins.push(pin_pts);
        } else if s.starts_with("W~") {
            let fields: Vec<&str> = s.split('~').collect();
            if let Some(pts_str) = fields.get(1) {
                let nums: Vec<f32> = pts_str
                    .split_whitespace()
                    .filter_map(|tok| tok.parse::<f32>().ok())
                    .collect();
                let mut pts = Vec::new();
                for pair in nums.as_chunks::<2>().0 {
                    pts.push((snap_near_20(easyeda_to_px(pair[0])), snap_near_20(easyeda_to_px(pair[1]))));
                }
                for w in pts.windows(2) {
                    wire_segs.push((w[0], w[1]));
                }
            }
        } else if s.starts_with("N~") {
            let fields: Vec<&str> = s.split('~').collect();
            if let (Some(nx), Some(ny)) = (
                fields.get(1).and_then(|v| v.parse::<f32>().ok()),
                fields.get(2).and_then(|v| v.parse::<f32>().ok()),
            ) {
                let name = fields.get(5).copied().unwrap_or("").trim().to_string();
                if !name.is_empty() {
                    labels.push(LabelAnchor {
                        name,
                        is_global: false,
                        pos: (easyeda_to_px(nx), easyeda_to_px(ny)),
                        emit_net_label: false,
                    });
                }
            }
        } else if s.starts_with("J~") {
            let fields: Vec<&str> = s.split('~').collect();
            if let (Some(jx), Some(jy)) = (
                fields.get(1).and_then(|v| v.parse::<f32>().ok()),
                fields.get(2).and_then(|v| v.parse::<f32>().ok()),
            ) {
                junctions.push((snap_near_20(easyeda_to_px(jx)), snap_near_20(easyeda_to_px(jy))));
            }
        } else if s.starts_with("T~L~") {
            let fields: Vec<&str> = s.split('~').collect();
            if let (Some(tx), Some(ty)) = (
                fields.get(2).and_then(|v| v.parse::<f32>().ok()),
                fields.get(3).and_then(|v| v.parse::<f32>().ok()),
            ) {
                if let Some(txt) = extract_easyeda_text_value(&fields) {
                    let id = format!("T{}", texts.len() + 1);
                    texts.push(TextItem {
                        id,
                        x: snap_near_20(easyeda_to_px(tx)),
                        y: snap_near_20(easyeda_to_px(ty)),
                        text: txt,
                        style: TextStyle::default(),
                    });
                }
            }
        }
    }

    let mut pin_anchors = Vec::new();
    for (ei, el) in elements.iter().enumerate() {
        let sym = lib.symbol_for(el);
        let ep = &explicit_pins[ei];
        if !ep.is_empty() {
            for (pin_id, pos) in ep {
                pin_anchors.push(PinAnchor {
                    el_idx: ei,
                    pin_id: pin_id.clone(),
                    pos: *pos,
                });
            }
        } else {
            for pin in &sym.pins {
                if let Some(pos) = el.pin_world(&sym, &pin.id, 4.0) {
                    pin_anchors.push(PinAnchor {
                        el_idx: ei,
                        pin_id: pin.id.clone(),
                        pos,
                    });
                }
            }
        }
    }

    Ok(reconstruct_nets(
        &mut elements,
        &wire_segs,
        &junctions,
        &pin_anchors,
        &labels,
        texts,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::eda_export::{export_easyeda_json, export_kicad_sch};

    #[test]
    fn roundtrip_kicad_sch_import_preserves_elements_and_nets() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
        let lib = Library::load(&root);
        let orig = Scene::load(&root.join("gui/scenes/led.zsch.json")).expect("load led");
        let kicad = export_kicad_sch(&orig, &lib);
        let imported = import_kicad_sch(&kicad, &lib).expect("import kicad");

        assert_eq!(imported.elements.len(), orig.elements.len());
        for el in &orig.elements {
            let imp_el = imported.elements.iter().find(|e| e.id == el.id).expect("element id preserved");
            assert_eq!(imp_el.component, el.component);
            assert!((imp_el.x - el.x).abs() <= 20.0);
            assert!((imp_el.y - el.y).abs() <= 20.0);
        }
        assert!(imported.nets.contains_key("V33"), "nets: {:?}", imported.nets);
        assert!(imported.nets.contains_key("LED_A"), "nets: {:?}", imported.nets);
        assert!(imported.nets.contains_key("LED_K"), "nets: {:?}", imported.nets);
    }

    #[test]
    fn import_kicad_sch_handles_device_and_power_symbols() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
        let lib = Library::load(&root);
        let sch = r##"(kicad_sch
  (version 20231120)
  (symbol (lib_id "Device:R") (at 25.4 25.4 90)
    (property "Reference" "R1" (at 25.4 20 0))
    (property "Value" "4.7k" (at 25.4 30 0)))
  (symbol (lib_id "power:GND") (at 25.4 33.02 0)
    (property "Reference" "#PWR01" (at 25.4 33.02 0))
    (property "Value" "GND" (at 25.4 35 0)))
  (symbol (lib_id "zhul:mcu_stm32f103c8t6") (at 50.8 25.4 0)
    (property "Reference" "U1" (at 50.8 10 0))
    (property "Value" "stm32" (at 50.8 40 0)))
  (text "Hello Note" (at 12.7 12.7 0))
)"##;
        let scene = import_kicad_sch(sch, &lib).expect("import");
        let r1 = scene.elements.iter().find(|e| e.id == "R1").unwrap();
        assert_eq!(r1.component, "resistor");
        assert_eq!(r1.rotation, 270);
        assert!((r1.params["resistance"] - 4700.0).abs() < 1e-6);
        let u1 = scene.elements.iter().find(|e| e.id == "U1").unwrap();
        assert_eq!(u1.component, "mcu.stm32f103c8t6");
        assert!(scene.net_labels.iter().any(|l| l.text == "GND" && l.kind.is_global()));
        assert!(scene.texts.iter().any(|t| t.text == "Hello Note"));
    }

    #[test]
    fn roundtrip_easyeda_json_import_handles_5_and_7_seg_pins_and_delimiters() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
        let lib = Library::load(&root);
        let orig = Scene::load(&root.join("gui/scenes/led.zsch.json")).expect("load led");
        let easyeda = export_easyeda_json(&orig, &lib).expect("export easyeda");
        let imported = import_easyeda_json(&easyeda, &lib).expect("import easyeda");
        assert_eq!(imported.elements.len(), orig.elements.len());
        assert!(imported.nets.contains_key("V33"), "nets: {:?}", imported.nets);
        assert!(imported.nets.contains_key("LED_A"), "nets: {:?}", imported.nets);

        // 也验证仓库中的 5 段 ^^ + #@ 分隔格式的 stm32-chaser 示例可导入
        let chaser_src = std::fs::read_to_string(root.join("examples/stm32-chaser/circuit.easyeda.json")).unwrap();
        let chaser = import_easyeda_json(&chaser_src, &lib).expect("import chaser easyeda");
        assert!(chaser.elements.len() >= 10);
        assert!(chaser.nets.contains_key("V33"), "chaser nets: {:?}", chaser.nets);
        assert!(chaser.nets.contains_key("GND"), "chaser nets: {:?}", chaser.nets);
    }

    #[test]
    fn import_easyeda_handles_multipoint_polyline_and_junction() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
        let lib = Library::load(&root);
        let doc = serde_json::json!({
            "docType": "1",
            "shape": [
                "LIB~100.0~100.0~package`resistor`pre`R`~0~0~gge1~#@R~80~90~0~0~40~20~#880000~1~0~#FFFDE7~gge2~0~#@$T~P~100~80~0~#000080~Arial~8pt~bold~normal~start~R1~0~gge3~0~0#@$P~show~0~1~70.0~100.0~0~gge4~0^^M 70 100^^#880000^^a^^#0000FF#@$P~show~0~2~130.0~100.0~180~gge5~0^^M 130 100^^#880000^^b^^#0000FF",
                "LIB~250.0~100.0~package`led`pre`D`~0~0~gge6~#@$T~P~250~80~0~#000080~Arial~8pt~bold~~~start~D1~0~gge7~0~0#@$P~show~0~1~220.0~100.0~0~gge8~0^^220~100^^M 220 100~#880000^^1~225~100~0~anode~start~~~#0000FF^^0~225~100~0~1~middle~~~#0000FF^^0~230~100^^0~M 230 100",
                "W~130.0 100.0 180.0 100.0 180.0 120.0 220.0 120.0 220.0 100.0~#008800~1~0~none~gge9~0",
                "N~180.0~100.0~0~#0000FF~LED_DRV~gge10~start~0~0~Arial~8pt",
                "J~180.0~100.0~2.5~#CC0000~gge11~0",
                "T~L~50.0~50.0~0~#1E293B~Arial~12pt~normal~normal~start~PolyNote~0~gge12~0~0"
            ]
        });
        let scene = import_easyeda_json(&doc.to_string(), &lib).expect("import multipoint");
        assert_eq!(scene.elements.len(), 2);
        let refs = scene.nets.get("LED_DRV").expect("LED_DRV net");
        assert!(refs.contains(&"R1.b".to_string()) && refs.contains(&"D1.anode".to_string()), "{refs:?}");
        assert!(scene.texts.iter().any(|t| t.text == "PolyNote"));
    }
}
