//! 主流 EDA 原理图与网表格式导出：
//! - **KiCad 7/8/9 原理图（`.kicad_sch`）**：标准 S-expression，20px = 2.54mm（100 mil 标准网格），可直接用 KiCad 打开；
//! - **立创EDA / EasyEDA 原理图（`.easyeda.json`）**：标准 JSON 原理图文档，可直接导入立创EDA；
//! - **SPICE 网表（`.cir`）**：兼容 LTspice / ngspice；
//! - **BOM 物料清单（`.bom.csv`）**：兼容嘉立创 / KiCad 采购清单。

use std::collections::{BTreeMap, BTreeSet};

use crate::model::{Element, Library, Scene, Symbol};

/// ZSCH 世界坐标（20px = 1U）→ KiCad 毫米坐标（2.54mm = 100mil = 1U）。
#[inline]
fn px_to_mm(v: f32) -> f32 {
    (v / 20.0) * 2.54
}

/// 确定性 UUID（按字符串哈希生成标准 8-4-4-4-12 十六进制，保证同场景重复导出逐字节一致）。
fn det_uuid(tag: &str) -> String {
    let mut h1: u64 = 0xcbf2_9ce4_8422_2325;
    let mut h2: u64 = 0x9e37_79b9_7f4a_7c15;
    for b in tag.as_bytes() {
        h1 ^= u64::from(*b);
        h1 = h1.wrapping_mul(0x0100_0000_01b3);
        h2 = h2.wrapping_mul(0x517c_c1b7_2722_0a95).wrapping_add(u64::from(*b) + 1);
    }
    format!(
        "{:08x}-{:04x}-4{:03x}-{:04x}-{:012x}",
        (h1 >> 32) as u32,
        ((h1 >> 16) & 0xFFFF) as u16,
        (h1 & 0x0FFF) as u16,
        0x8000 | (((h2 >> 48) as u16) & 0x3FFF),
        h2 & 0xFFFF_FFFF_FFFF,
    )
}

fn sexp_escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n")
}

fn elem_value_str(el: &Element, lib: &Library) -> String {
    if let Some(fw) = el.firmware.as_deref().filter(|s| !s.is_empty()) {
        return format!("{} ({fw})", el.component);
    }
    if let Some(&r) = el.params.get("resistance") {
        return crate::app::params::format_param_value(r, "Ω");
    }
    if let Some(&c) = el.params.get("capacitance") {
        return crate::app::params::format_param_value(c, "F");
    }
    if let Some(&v) = el.params.get("voltage") {
        return crate::app::params::format_param_value(v, "V");
    }
    if let Some(&vf) = el.params.get("forward_voltage_v") {
        return format!("LED {:.1}V", vf);
    }
    if let Some(pkg) = lib.get(&el.component) {
        return pkg.name.clone();
    }
    el.component.clone()
}

fn kicad_lib_id(component: &str) -> String {
    let clean: String = component
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' })
        .collect();
    format!("zhul:{clean}")
}

fn emit_kicad_lib_symbol(out: &mut String, component: &str, sym: &Symbol, scale: f32) {
    let lib_id = kicad_lib_id(component);
    let prefix = crate::model::prefix_for(component);
    let sym_name = lib_id.split(':').nth(1).unwrap_or("Part");
    out.push_str(&format!(
        "    (symbol \"{lib_id}\" (in_bom yes) (on_board yes)\n\
         \x20     (property \"Reference\" \"{prefix}\" (at 0 2.54 0) (effects (font (size 1.27 1.27))))\n\
         \x20     (property \"Value\" \"{sym_name}\" (at 0 -2.54 0) (effects (font (size 1.27 1.27))))\n\
         \x20     (symbol \"{sym_name}_0_1\"\n"
    ));
    // KiCad lib_symbol 的 Y 轴向上（与屏幕 Y 向下相反，取反即可）
    for g in &sym.graphic {
        if g.points.len() < 2 {
            continue;
        }
        out.push_str("        (polyline (pts");
        for &(x, y) in &g.points {
            let kx = px_to_mm(x * scale);
            let ky = -px_to_mm(y * scale);
            out.push_str(&format!(" (xy {kx:.3} {ky:.3})"));
        }
        if g.closed {
            let (x0, y0) = g.points[0];
            out.push_str(&format!(" (xy {:.3} {:.3})", px_to_mm(x0 * scale), -px_to_mm(y0 * scale)));
        }
        out.push_str(") (stroke (width 0.254) (type default)) (fill (type background)))\n");
    }
    out.push_str("      )\n");
    out.push_str(&format!("      (symbol \"{sym_name}_1_1\"\n"));
    for (idx, pin) in sym.pins.iter().enumerate() {
        let kx = px_to_mm(pin.at.0 * scale);
        let ky = -px_to_mm(pin.at.1 * scale);
        let len_mm = px_to_mm(pin.length.max(5.0) * scale);
        // KiCad pin 角度指向本体内部（0=右, 90=上, 180=左, 270=下）
        let ang = if pin.at.0.abs() >= pin.at.1.abs() {
            if pin.at.0 < 0.0 { 0 } else { 180 }
        } else if pin.at.1 < 0.0 {
            270
        } else {
            90
        };
        let pid = sexp_escape(&pin.id);
        let num = idx + 1;
        out.push_str(&format!(
            "        (pin passive line (at {kx:.3} {ky:.3} {ang}) (length {len_mm:.3})\n\
             \x20         (name \"{pid}\" (effects (font (size 1.0 1.0))))\n\
             \x20         (number \"{num}\" (effects (font (size 1.0 1.0)))))\n"
        ));
    }
    out.push_str("      )\n    )\n");
}

/// 导出为 **KiCad 7/8/9 原理图（`.kicad_sch`）**。
pub fn export_kicad_sch(scene: &Scene, lib: &Library) -> String {
    let scale = scene.sheet.scale();
    let segs = crate::model::routing::scene_segments(scene, lib);
    let mut out = String::with_capacity(8192);
    out.push_str(&format!(
        "(kicad_sch\n\
         \x20 (version 20231120)\n\
         \x20 (generator \"zhul-simulation\")\n\
         \x20 (generator_version \"1.0\")\n\
         \x20 (uuid \"{}\")\n\
         \x20 (paper \"A3\")\n\
         \x20 (lib_symbols\n",
        det_uuid("root-sheet")
    ));

    // 1. 嵌入所有用到的元件符号
    let mut emitted_libs: BTreeSet<String> = BTreeSet::new();
    for el in &scene.elements {
        if emitted_libs.insert(el.component.clone()) {
            let sym = lib.symbol_for(el);
            emit_kicad_lib_symbol(&mut out, &el.component, &sym, scale);
        }
    }
    out.push_str("  )\n\n");

    // 2. 放置所有元器件实例
    for el in &scene.elements {
        let sym = lib.symbol_for(el);
        let kx = px_to_mm(el.x);
        let ky = px_to_mm(el.y);
        let rot = ((-el.rotation).rem_euclid(360)) as i32;
        let lib_id = kicad_lib_id(&el.component);
        let val = sexp_escape(&elem_value_str(el, lib));
        let refdes = sexp_escape(&el.id);
        let uid = det_uuid(&format!("el:{}", el.id));
        out.push_str(&format!(
            "  (symbol (lib_id \"{lib_id}\") (at {kx:.3} {ky:.3} {rot}) (unit 1)\n\
             \x20   (in_bom yes) (on_board yes) (dnp no)\n\
             \x20   (uuid \"{uid}\")\n\
             \x20   (property \"Reference\" \"{refdes}\" (at {kx:.3} {:.3} 0) (effects (font (size 1.27 1.27))))\n\
             \x20   (property \"Value\" \"{val}\" (at {kx:.3} {:.3} 0) (effects (font (size 1.27 1.27))))\n",
            ky - 3.81,
            ky + 3.81
        ));
        for (pi, _) in sym.pins.iter().enumerate() {
            let puid = det_uuid(&format!("pin:{}:{}", el.id, pi + 1));
            out.push_str(&format!("    (pin \"{}\" (uuid \"{puid}\"))\n", pi + 1));
        }
        out.push_str("  )\n");
    }

    // 3. 导线与接点
    for (i, s) in segs.iter().enumerate() {
        let (ax, ay) = (px_to_mm(s.a.0), px_to_mm(s.a.1));
        let (bx, by) = (px_to_mm(s.b.0), px_to_mm(s.b.1));
        let uid = det_uuid(&format!("wire:{i}:{}:{ax:.2}:{ay:.2}:{bx:.2}:{by:.2}", s.net));
        out.push_str(&format!(
            "  (wire (pts (xy {ax:.3} {ay:.3}) (xy {bx:.3} {by:.3}))\n\
             \x20   (stroke (width 0) (type default))\n\
             \x20   (uuid \"{uid}\"))\n"
        ));
    }

    // T 形接点（多条同网线段交汇处）
    let mut deg: BTreeMap<(i32, i32), usize> = BTreeMap::new();
    for s in &segs {
        for p in [s.a, s.b] {
            *deg.entry((p.0.round() as i32, p.1.round() as i32)).or_insert(0) += 1;
        }
    }
    for ((ix, iy), count) in deg {
        if count >= 3 {
            let (jx, jy) = (px_to_mm(ix as f32), px_to_mm(iy as f32));
            out.push_str(&format!(
                "  (junction (at {jx:.3} {jy:.3}) (diameter 0) (color 0 0 0 0) (uuid \"{}\"))\n",
                det_uuid(&format!("junc:{ix}:{iy}"))
            ));
        }
    }

    // 4. 网络标签（按每个网首条线段中点放置 label，确保 KiCad 电气网络名一致）
    let mut labeled_nets: BTreeSet<String> = BTreeSet::new();
    for s in &segs {
        if labeled_nets.insert(s.net.clone()) {
            let mx = px_to_mm((s.a.0 + s.b.0) * 0.5);
            let my = px_to_mm((s.a.1 + s.b.1) * 0.5);
            let net = sexp_escape(&s.net);
            out.push_str(&format!(
                "  (label \"{net}\" (at {mx:.3} {my:.3} 0) (effects (font (size 1.27 1.27))) (uuid \"{}\"))\n",
                det_uuid(&format!("lbl:{}", s.net))
            ));
        }
    }
    for (i, (_pin_ref, net, tip, dir)) in crate::model::routing::remote_port_stubs(scene, lib).iter().enumerate() {
        let lx = px_to_mm(tip.0);
        let ly = px_to_mm(tip.1);
        let rot = if dir.0 > 0.5 { 0 } else if dir.0 < -0.5 { 180 } else if dir.1 < -0.5 { 90 } else { 270 };
        let txt = sexp_escape(net);
        out.push_str(&format!(
            "  (global_label \"{txt}\" (shape passive) (at {lx:.3} {ly:.3} {rot}) (effects (font (size 1.27 1.27))) (uuid \"{}\"))\n",
            det_uuid(&format!("glbl:{i}:{txt}"))
        ));
    }
    for (i, l) in scene.net_labels.iter().enumerate() {
        let lx = px_to_mm(l.x);
        let ly = px_to_mm(l.y);
        let txt = sexp_escape(&l.text);
        let tag = if l.kind.is_global() { "global_label" } else { "label" };
        out.push_str(&format!(
            "  ({tag} \"{txt}\" (at {lx:.3} {ly:.3} 0) (effects (font (size 1.27 1.27))) (uuid \"{}\"))\n",
            det_uuid(&format!("ulbl:{i}:{txt}"))
        ));
    }

    // 5. 独立文本元素
    for (i, t) in scene.texts.iter().enumerate() {
        let tx = px_to_mm(t.x);
        let ty = px_to_mm(t.y);
        let sz = (t.style.font_size * 0.11).clamp(1.0, 6.0);
        let bold = if t.style.bold { " bold" } else { "" };
        let txt = sexp_escape(&t.text);
        out.push_str(&format!(
            "  (text \"{txt}\" (at {tx:.3} {ty:.3} 0) (effects (font (size {sz:.2} {sz:.2}){bold})) (uuid \"{}\"))\n",
            det_uuid(&format!("txt:{i}:{}", t.id))
        ));
    }

    out.push_str("  (sheet_instances (path \"/\" (page \"1\")))\n)\n");
    out
}

/// 导出为 **立创EDA / EasyEDA 原理图 JSON（`.easyeda.json`）**。
///
/// 严格遵循 EasyEDA Standard 原理图格式（嘉立创EDA 专业版可直接导入）：
/// * 坐标按 `20px (1U) = 10 EasyEDA 单位 (100 mil)` 缩放，引脚与导线端点全部落在标准 100 mil 格点上；
/// * `LIB` 头与子图元之间必须使用 `#@$` 分隔（否则立创EDA 会把元件识别为空符号 `☒`）；
/// * 引脚 `P` 采用标准 7 段 `^^` 格式，含引脚线路径、引脚名与引脚号；
/// * 元件图形同时导出 `R` / `PL` 本体轮廓以及 `T~P`（位号）与 `T~N`（器件值）。
pub fn export_easyeda_json(scene: &Scene, lib: &Library) -> Result<String, String> {
    let scale = scene.sheet.scale();
    let segs = crate::model::routing::scene_segments(scene, lib);
    // ZSCH 20px = 1U = 100 mil = 10 EasyEDA 单位
    let sc = |v: f32| v * 0.5;
    let mut shapes: Vec<String> = Vec::new();
    let mut gid = 100usize;
    let mut next_id = || {
        gid += 1;
        format!("gge{gid}")
    };

    // 1. 元件（LIB）
    for el in &scene.elements {
        let sym = lib.symbol_for(el);
        let mut sub: Vec<String> = Vec::new();
        let (bx0, by0, bx1, by1) = el.body_bbox(&sym, scale);
        let (x0, y0, x1, y1) = (sc(bx0), sc(by0), sc(bx1), sc(by1));
        let (cx, cy) = (sc(el.x), sc(el.y));
        let val = elem_value_str(el, lib).replace('~', "-").replace('`', "'");
        let prefix = crate::model::prefix_for(&el.component);

        // 元件本体与符号图形（PL / R）
        let mut drew_body = false;
        for g in &sym.graphic {
            if g.points.len() < 2 {
                continue;
            }
            let mut pts: Vec<String> = g
                .points
                .iter()
                .map(|p| {
                    let w = el.to_world(*p, scale);
                    format!("{:.1} {:.1}", sc(w.0), sc(w.1))
                })
                .collect();
            if g.closed {
                if let Some(first) = pts.first().cloned() {
                    pts.push(first);
                }
            }
            let fill = if g.closed && matches!(g.layer, crate::model::Layer::Body) {
                drew_body = true;
                "#FFFDE7"
            } else {
                "none"
            };
            sub.push(format!(
                "PL~{}~#880000~1~0~{fill}~{}~0",
                pts.join(" "),
                next_id()
            ));
        }
        if !drew_body {
            sub.push(format!(
                "R~{:.1}~{:.1}~0~0~{:.1}~{:.1}~#880000~1~0~#FFFDE7~{}~0~",
                x0,
                y0,
                (x1 - x0).max(10.0),
                (y1 - y0).max(10.0),
                next_id()
            ));
        }

        // 位号（T~P）与值（T~N）
        sub.push(format!(
            "T~P~{:.1}~{:.1}~0~#000080~Arial~8pt~bold~~~start~{}~0~{}~0~0",
            cx,
            y0 - 4.0,
            el.id,
            next_id()
        ));
        sub.push(format!(
            "T~N~{:.1}~{:.1}~0~#000080~Arial~7pt~normal~~~start~{}~0~{}~0~0",
            cx,
            y1 + 9.0,
            val,
            next_id()
        ));

        // 引脚（标准 7 段 ^^ 格式：端点落在 pin_world，引脚线连到本体边缘）
        for (pi, pin) in sym.pins.iter().enumerate() {
            let Some((wpx, wpy)) = el.pin_world(&sym, &pin.id, scale) else { continue };
            let (px, py) = (sc(wpx), sc(wpy));
            let dir = el.pin_dir(&sym, &pin.id).unwrap_or((1.0, 0.0));
            let lead = sc(pin.length.max(5.0) * scale);
            // 从引脚端点向元件本体内部延伸引脚线
            let (ix, iy) = (px - dir.0 * lead, py - dir.1 * lead);
            let rot = if dir.0.abs() >= dir.1.abs() {
                if dir.0 < 0.0 { 180 } else { 0 }
            } else if dir.1 < 0.0 {
                270
            } else {
                90
            };
            let num = pi + 1;
            let pid_txt = pin.id.replace('~', "-");
            let (nx, ny) = (ix - dir.0 * 3.0, iy - dir.1 * 3.0);
            let (bx, by) = ((px + ix) * 0.5, (py + iy) * 0.5 - 2.0);
            let anchor = if dir.0 < -0.5 { "start" } else if dir.0 > 0.5 { "end" } else { "middle" };
            sub.push(format!(
                "P~show~0~{num}~{px:.1}~{py:.1}~{rot}~{}~0^^\
                 {px:.1}~{py:.1}^^\
                 M {px:.1} {py:.1} L {ix:.1} {iy:.1}~#880000^^\
                 1~{nx:.1}~{ny:.1}~0~{pid_txt}~{anchor}~~~#0000FF^^\
                 0~{bx:.1}~{by:.1}~0~{num}~middle~~~#0000FF^^\
                 0~{ix:.1}~{iy:.1}^^\
                 0~M {ix:.1} {iy:.1}",
                next_id()
            ));
        }

        let attrs = format!(
            "package`{}`pre`{}`Contributor`zhul-simulation`Name`{}`",
            el.component, prefix, val
        );
        shapes.push(format!(
            "LIB~{cx:.1}~{cy:.1}~{attrs}~0~0~{}~0~~~#@${}",
            next_id(),
            sub.join("#@$")
        ));
    }

    // 2. 导线（W）、接点（J）与网络标签（N）
    let mut labeled: BTreeSet<String> = BTreeSet::new();
    let mut deg: BTreeMap<(i32, i32), usize> = BTreeMap::new();
    for s in &segs {
        let (ax, ay, bx, by) = (sc(s.a.0), sc(s.a.1), sc(s.b.0), sc(s.b.1));
        shapes.push(format!(
            "W~{ax:.1} {ay:.1} {bx:.1} {by:.1}~#008800~1~0~none~{}~0",
            next_id()
        ));
        *deg.entry((ax.round() as i32, ay.round() as i32)).or_insert(0) += 1;
        *deg.entry((bx.round() as i32, by.round() as i32)).or_insert(0) += 1;
        if scene.label_nets.contains(&s.net) {
            shapes.push(format!(
                "N~{:.1}~{:.1}~0~#0000FF~{}~{}~start~0~0~Arial~8pt",
                bx,
                by,
                s.net,
                next_id()
            ));
        } else if labeled.insert(s.net.clone()) {
            shapes.push(format!(
                "N~{:.1}~{:.1}~0~#0000FF~{}~{}~start~0~0~Arial~8pt",
                (ax + bx) * 0.5,
                (ay + by) * 0.5,
                s.net,
                next_id()
            ));
        }
    }
    for ((jx, jy), count) in deg {
        if count >= 3 {
            shapes.push(format!("J~{jx}.0~{jy}.0~2.5~#CC0000~{}~0", next_id()));
        }
    }

    // 3. 文本标注（T）
    for t in &scene.texts {
        let hex = format!("#{:06X}", t.style.color.unwrap_or(0x1E293B));
        let weight = if t.style.bold { "bold" } else { "normal" };
        shapes.push(format!(
            "T~L~{:.1}~{:.1}~0~{hex}~Arial~{:.0}pt~{weight}~normal~start~{}~0~{}~0~0",
            sc(t.x),
            sc(t.y),
            t.style.font_size,
            t.text.replace('~', "-"),
            next_id()
        ));
    }

    let doc = serde_json::json!({
        "docType": "1",
        "editorVersion": "6.5.40",
        "generator": "zhul-simulation",
        "head": {
            "docType": "1",
            "x": 0,
            "y": 0,
            "c_para": {}
        },
        "canvas": "CA~1000~1000~#FFFFFF~yes~#CCCCCC~10~1000~1000~line~10~pixel~5~0~0",
        "shape": shapes,
        "BBox": { "x": 0, "y": 0, "width": sc(scene.sheet.w), "height": sc(scene.sheet.h) }
    });
    serde_json::to_string_pretty(&doc).map_err(|e| format!("序列化 EasyEDA JSON 失败：{e}"))
}

/// 导出为 **SPICE 网表（`.cir`，兼容 LTspice / ngspice / KiCad SPICE）**。
pub fn export_spice_netlist(scene: &Scene, lib: &Library) -> String {
    let mut out = String::from("* SPICE Netlist generated by zhul-simulation\n");
    let spice_node = |n: &str| -> String {
        if n.eq_ignore_ascii_case("GND") {
            "0".to_string()
        } else {
            n.replace(' ', "_")
        }
    };
    let mut has_led = false;
    for el in &scene.elements {
        let sym = lib.symbol_for(el);
        let pin_net = |idx: usize| -> String {
            sym.pins
                .get(idx)
                .and_then(|p| el.pins.get(&p.id))
                .map(|n| spice_node(n))
                .unwrap_or_else(|| format!("NC_{}_{idx}", el.id))
        };
        match el.component.as_str() {
            "dc-source" => {
                let v = el.params.get("voltage").copied().unwrap_or(3.3);
                out.push_str(&format!("{} {} {} DC {v}\n", el.id, pin_net(0), pin_net(1)));
            }
            "resistor" => {
                let r = el.params.get("resistance").copied().unwrap_or(1000.0);
                out.push_str(&format!("{} {} {} {r}\n", el.id, pin_net(0), pin_net(1)));
            }
            "capacitor" => {
                let c = el.params.get("capacitance").copied().unwrap_or(1e-7);
                out.push_str(&format!("{} {} {} {c}\n", el.id, pin_net(0), pin_net(1)));
            }
            "inductor" => {
                let l = el.params.get("inductance").copied().unwrap_or(1e-3);
                out.push_str(&format!("{} {} {} {l}\n", el.id, pin_net(0), pin_net(1)));
            }
            "led" => {
                has_led = true;
                out.push_str(&format!("{} {} {} D_LED\n", el.id, pin_net(0), pin_net(1)));
            }
            _ => {
                let conns: Vec<String> = el.pins.iter().map(|(p, n)| format!("{p}={}", spice_node(n))).collect();
                out.push_str(&format!("* Digital/IC {}: {} [{}]\n", el.id, el.component, conns.join(", ")));
            }
        }
    }
    if has_led {
        out.push_str(".model D_LED D(Is=1e-18 N=2.0 Rs=10)\n");
    }
    out.push_str(".op\n.end\n");
    out
}

/// 导出为 **BOM 物料清单 CSV（`.bom.csv`）**。
pub fn export_bom_csv(scene: &Scene, lib: &Library) -> String {
    let mut groups: BTreeMap<(String, String, String, String), (Vec<String>, usize)> = BTreeMap::new();
    for el in &scene.elements {
        let val = elem_value_str(el, lib);
        let fp = el.footprint.clone().unwrap_or_default();
        let lcsc = el.lcsc.clone().unwrap_or_default();
        let sym = lib.symbol_for(el);
        let entry = groups
            .entry((el.component.clone(), val, fp, lcsc))
            .or_insert_with(|| (Vec::new(), sym.pins.len()));
        entry.0.push(el.id.clone());
    }
    let mut out = String::from("Designators,Component,Value,Footprint,LCSC,Pins,Quantity\n");
    for ((comp, val, fp, lcsc), (mut refs, pins)) in groups {
        refs.sort();
        let qty = refs.len();
        let refs_s = refs.join(" ");
        let val_esc = val.replace('"', "\"\"");
        let fp_esc = fp.replace('"', "\"\"");
        let lcsc_esc = lcsc.replace('"', "\"\"");
        out.push_str(&format!("\"{refs_s}\",\"{comp}\",\"{val_esc}\",\"{fp_esc}\",\"{lcsc_esc}\",{pins},{qty}\n"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kicad_easyeda_spice_bom_export_on_real_example() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
        let lib = Library::load(&root);
        let scene = Scene::load(&root.join("examples/stm32-chaser/circuit.zsch.json")).expect("load");

        let kicad = export_kicad_sch(&scene, &lib);
        assert!(kicad.starts_with("(kicad_sch"), "应为 KiCad S-expression");
        assert!(kicad.contains("(version 20231120)"));
        assert!(kicad.contains("(lib_symbols"));
        assert!(kicad.contains("(property \"Reference\" \"U1\""));
        assert!(kicad.contains("(wire (pts "));
        assert!(kicad.contains("(label \"V33\""));

        let easyeda = export_easyeda_json(&scene, &lib).expect("easyeda");
        let parsed: serde_json::Value = serde_json::from_str(&easyeda).expect("valid json");
        assert_eq!(parsed["docType"], "1");
        let shapes = parsed["shape"].as_array().unwrap();
        assert!(shapes.len() >= 10);
        let libs: Vec<&str> = shapes
            .iter()
            .filter_map(|v| v.as_str())
            .filter(|s| s.starts_with("LIB~"))
            .collect();
        assert_eq!(libs.len(), scene.elements.len(), "每个元件都应导出 LIB");
        for l in &libs {
            assert!(l.contains("#@$"), "LIB 与子图元必须以 #@$ 分隔：{l}");
            assert!(l.contains("#@$T~P~"), "LIB 必须包含位号 T~P：{l}");
            let pin = l.split("#@$").find(|p| p.starts_with("P~show~")).expect("LIB 必须包含引脚 P~show~");
            assert_eq!(pin.split("^^").count(), 7, "EasyEDA 引脚必须是标准 7 段 ^^ 格式：{pin}");
        }

        let spice = export_spice_netlist(&scene, &lib);
        assert!(spice.contains("V1 V33 0 DC 3.3"));
        assert!(spice.contains("D_LED"));
        assert!(spice.ends_with(".end\n"));

        let bom = export_bom_csv(&scene, &lib);
        assert!(bom.contains("Designators,Component,Value,Footprint,LCSC,Pins,Quantity"));
        assert!(bom.contains("resistor"));
        assert!(bom.contains("led"));
    }
}
