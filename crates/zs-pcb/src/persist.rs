//! 零外部依赖 `.zpcb.json` 工程持久化（保存/恢复完整 PCB 板框、异形顶点、镂空槽、铺铜、叠层、封装、走线与过孔）。

use crate::{
    BoardMaterial, BoardShape, Model3DSpec, PadLayer, PcbBoard, PcbFootprint, PcbLayer, PcbPad,
    PcbRules, PcbSilkText, PcbTrack, PcbVia, SurfaceFinish,
};
use std::collections::BTreeMap;
use std::fmt::Write as _;

fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for ch in s.chars() {
        match ch {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn opt_str(s: &Option<String>) -> String {
    match s {
        Some(v) => esc(v),
        None => "null".into(),
    }
}

fn layer_str(l: PcbLayer) -> &'static str {
    match l {
        PcbLayer::Top => "Top",
        PcbLayer::Inner1 => "Inner1",
        PcbLayer::Inner2 => "Inner2",
        PcbLayer::Bottom => "Bottom",
    }
}

fn parse_layer(s: &str) -> PcbLayer {
    match s {
        "Bottom" | "B.Cu" => PcbLayer::Bottom,
        "Inner1" | "In1.Cu" => PcbLayer::Inner1,
        "Inner2" | "In2.Cu" => PcbLayer::Inner2,
        _ => PcbLayer::Top,
    }
}

fn pad_layer_str(l: PadLayer) -> &'static str {
    match l {
        PadLayer::Top => "Top",
        PadLayer::Bottom => "Bottom",
        PadLayer::Through => "Through",
    }
}

fn parse_pad_layer(s: &str) -> PadLayer {
    match s {
        "Bottom" => PadLayer::Bottom,
        "Through" => PadLayer::Through,
        _ => PadLayer::Top,
    }
}

fn shape_str(s: BoardShape) -> &'static str {
    match s {
        BoardShape::Rectangle => "Rectangle",
        BoardShape::RoundedRect => "RoundedRect",
        BoardShape::Circle => "Circle",
        BoardShape::Stadium => "Stadium",
        BoardShape::Octagon => "Octagon",
        BoardShape::LShape => "LShape",
    }
}

fn parse_shape(s: &str) -> BoardShape {
    match s {
        "Rectangle" => BoardShape::Rectangle,
        "Circle" => BoardShape::Circle,
        "Stadium" => BoardShape::Stadium,
        "Octagon" => BoardShape::Octagon,
        "LShape" => BoardShape::LShape,
        _ => BoardShape::RoundedRect,
    }
}

fn mat_str(m: BoardMaterial) -> &'static str {
    match m {
        BoardMaterial::Fr4 => "Fr4",
        BoardMaterial::Aluminum => "Aluminum",
        BoardMaterial::Rogers => "Rogers",
        BoardMaterial::FlexPolyimide => "FlexPolyimide",
    }
}

fn parse_mat(s: &str) -> BoardMaterial {
    match s {
        "Aluminum" => BoardMaterial::Aluminum,
        "Rogers" => BoardMaterial::Rogers,
        "FlexPolyimide" => BoardMaterial::FlexPolyimide,
        _ => BoardMaterial::Fr4,
    }
}

fn fin_str(f: SurfaceFinish) -> &'static str {
    match f {
        SurfaceFinish::EnigGold => "EnigGold",
        SurfaceFinish::HaslSilver => "HaslSilver",
        SurfaceFinish::OspCopper => "OspCopper",
    }
}

fn parse_fin(s: &str) -> SurfaceFinish {
    match s {
        "HaslSilver" => SurfaceFinish::HaslSilver,
        "OspCopper" => SurfaceFinish::OspCopper,
        _ => SurfaceFinish::EnigGold,
    }
}

/// 将完整 `PcbBoard` 序列化为可读的 `.zpcb.json` 字符串（零外部依赖）。
pub fn to_zpcb_json(b: &PcbBoard) -> String {
    let mut s = String::with_capacity(4096);
    let _ = writeln!(s, "{{");
    let _ = writeln!(s, "  \"format\": \"zpcb/1\",");
    let _ = writeln!(s, "  \"name\": {},", esc(&b.name));
    let _ = writeln!(s, "  \"width_mm\": {:.3},", b.width_mm);
    let _ = writeln!(s, "  \"height_mm\": {:.3},", b.height_mm);
    let _ = writeln!(s, "  \"thickness_mm\": {:.3},", b.thickness_mm);
    let _ = writeln!(s, "  \"layer_count\": {},", b.layer_count);
    let _ = writeln!(s, "  \"inner1_plane_net\": {},", opt_str(&b.inner1_plane_net));
    let _ = writeln!(s, "  \"inner2_plane_net\": {},", opt_str(&b.inner2_plane_net));
    let _ = writeln!(s, "  \"top_pour_net\": {},", opt_str(&b.top_pour_net));
    let _ = writeln!(s, "  \"bottom_pour_net\": {},", opt_str(&b.bottom_pour_net));
    let _ = writeln!(s, "  \"teardrops\": {},", b.teardrops);
    let _ = writeln!(s, "  \"skip_gnd_pour\": {},", b.skip_gnd_pour);
    let _ = writeln!(s, "  \"material\": {},", esc(mat_str(b.material)));
    let _ = writeln!(s, "  \"finish\": {},", esc(fin_str(b.finish)));
    let _ = writeln!(s, "  \"shape\": {},", esc(shape_str(b.shape)));
    let _ = writeln!(s, "  \"corner_radius_mm\": {:.3},", b.corner_radius_mm);
    let _ = writeln!(s, "  \"mounting_holes\": {},", b.mounting_holes);
    let _ = writeln!(s, "  \"mounting_hole_drill_mm\": {:.3},", b.mounting_hole_drill_mm);
    let _ = writeln!(
        s,
        "  \"rules\": {{\"track_width_mm\":{:.3},\"power_track_width_mm\":{:.3},\"clearance_mm\":{:.3},\"via_outer_mm\":{:.3},\"via_drill_mm\":{:.3},\"grid_mm\":{:.3}}},",
        b.rules.track_width_mm,
        b.rules.power_track_width_mm,
        b.rules.clearance_mm,
        b.rules.via_outer_mm,
        b.rules.via_drill_mm,
        b.rules.grid_mm
    );
    // custom_outline
    let _ = write!(s, "  \"custom_outline\": [");
    for (i, &(x, y)) in b.custom_outline.iter().enumerate() {
        if i > 0 { let _ = write!(s, ","); }
        let _ = write!(s, "[{x:.3},{y:.3}]");
    }
    let _ = writeln!(s, "],");
    // cutouts
    let _ = write!(s, "  \"cutouts\": [");
    for (ci, poly) in b.cutouts.iter().enumerate() {
        if ci > 0 { let _ = write!(s, ","); }
        let _ = write!(s, "[");
        for (pi, &(x, y)) in poly.iter().enumerate() {
            if pi > 0 { let _ = write!(s, ","); }
            let _ = write!(s, "[{x:.3},{y:.3}]");
        }
        let _ = write!(s, "]");
    }
    let _ = writeln!(s, "],");
    // footprints
    let _ = writeln!(s, "  \"footprints\": [");
    for (fi, fp) in b.footprints.iter().enumerate() {
        let _ = write!(
            s,
            "    {{\"refdes\":{},\"component\":{},\"footprint\":{},\"lcsc\":{},\"x\":{:.3},\"y\":{:.3},\"rotation_deg\":{:.2},\"side\":{},\"body_w\":{:.3},\"body_h\":{:.3},\"model_3d\":{{\"shape\":{},\"size_mm\":[{:.3},{:.3},{:.3}],\"color_rgb\":{},\"obj_rel_path\":{}}},\"pads\":[",
            esc(&fp.refdes),
            esc(&fp.component),
            esc(&fp.footprint),
            esc(&fp.lcsc),
            fp.x,
            fp.y,
            fp.rotation_deg,
            esc(layer_str(fp.side)),
            fp.body_w,
            fp.body_h,
            esc(&fp.model_3d.shape),
            fp.model_3d.size_mm[0],
            fp.model_3d.size_mm[1],
            fp.model_3d.size_mm[2],
            fp.model_3d.color_rgb,
            opt_str(&fp.model_3d.obj_rel_path),
        );
        for (pi, p) in fp.pads.iter().enumerate() {
            if pi > 0 { let _ = write!(s, ","); }
            let _ = write!(
                s,
                "{{\"pin\":{},\"net\":{},\"x\":{:.3},\"y\":{:.3},\"w\":{:.3},\"h\":{:.3},\"layer\":{},\"drill_mm\":{:.3},\"slot_len_mm\":{:.3}}}",
                esc(&p.pin),
                esc(&p.net),
                p.x,
                p.y,
                p.w,
                p.h,
                esc(pad_layer_str(p.layer)),
                p.drill_mm,
                p.slot_len_mm
            );
        }
        let comma = if fi + 1 < b.footprints.len() { "," } else { "" };
        let _ = writeln!(s, "]}}{comma}");
    }
    let _ = writeln!(s, "  ],");
    // tracks
    let _ = writeln!(s, "  \"tracks\": [");
    for (ti, tr) in b.tracks.iter().enumerate() {
        let _ = write!(
            s,
            "    {{\"net\":{},\"layer\":{},\"width_mm\":{:.3},\"points\":[",
            esc(&tr.net),
            esc(layer_str(tr.layer)),
            tr.width_mm
        );
        for (pi, &(x, y)) in tr.points.iter().enumerate() {
            if pi > 0 { let _ = write!(s, ","); }
            let _ = write!(s, "[{x:.3},{y:.3}]");
        }
        let comma = if ti + 1 < b.tracks.len() { "," } else { "" };
        let _ = writeln!(s, "]}}{comma}");
    }
    let _ = writeln!(s, "  ],");
    // vias
    let _ = writeln!(s, "  \"vias\": [");
    for (vi, v) in b.vias.iter().enumerate() {
        let comma = if vi + 1 < b.vias.len() { "," } else { "" };
        let _ = writeln!(
            s,
            "    {{\"net\":{},\"x\":{:.3},\"y\":{:.3},\"outer_mm\":{:.3},\"drill_mm\":{:.3}}}{comma}",
            esc(&v.net),
            v.x,
            v.y,
            v.outer_mm,
            v.drill_mm
        );
    }
    let _ = writeln!(s, "  ],");
    // silk_texts
    let _ = writeln!(s, "  \"silk_texts\": [");
    for (si, st) in b.silk_texts.iter().enumerate() {
        let comma = if si + 1 < b.silk_texts.len() { "," } else { "" };
        let _ = writeln!(
            s,
            "    {{\"text\":{},\"x\":{:.3},\"y\":{:.3},\"size_mm\":{:.3},\"layer\":{}}}{comma}",
            esc(&st.text),
            st.x,
            st.y,
            st.size_mm,
            esc(layer_str(st.layer))
        );
    }
    let _ = writeln!(s, "  ]");
    let _ = writeln!(s, "}}");
    s
}

// ── 轻量零依赖 JSON 解析器 ────────────────────────────────────────────────────

#[derive(Debug, Clone)]
enum JVal {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<JVal>),
    Obj(BTreeMap<String, JVal>),
}

struct Parser<'a> {
    bytes: &'a [u8],
    i: usize,
}

impl<'a> Parser<'a> {
    fn new(s: &'a str) -> Self {
        Self { bytes: s.as_bytes(), i: 0 }
    }
    fn skip_ws(&mut self) {
        while self.i < self.bytes.len() && matches!(self.bytes[self.i], b' ' | b'\t' | b'\n' | b'\r') {
            self.i += 1;
        }
    }
    fn parse_val(&mut self) -> Result<JVal, String> {
        self.skip_ws();
        if self.i >= self.bytes.len() {
            return Err("unexpected EOF".into());
        }
        match self.bytes[self.i] {
            b'{' => self.parse_obj(),
            b'[' => self.parse_arr(),
            b'"' => Ok(JVal::Str(self.parse_str()?)),
            b't' => { self.expect(b"true")?; Ok(JVal::Bool(true)) }
            b'f' => { self.expect(b"false")?; Ok(JVal::Bool(false)) }
            b'n' => { self.expect(b"null")?; Ok(JVal::Null) }
            b'-' | b'0'..=b'9' => self.parse_num(),
            c => Err(format!("unexpected byte '{}' at {}", c as char, self.i)),
        }
    }
    fn expect(&mut self, lit: &[u8]) -> Result<(), String> {
        if self.bytes[self.i..].starts_with(lit) {
            self.i += lit.len();
            Ok(())
        } else {
            Err(format!("expected {:?} at {}", std::str::from_utf8(lit).unwrap_or(""), self.i))
        }
    }
    fn parse_str(&mut self) -> Result<String, String> {
        self.i += 1; // '"'
        let mut out = String::new();
        while self.i < self.bytes.len() {
            let b = self.bytes[self.i];
            self.i += 1;
            if b == b'"' {
                return Ok(out);
            }
            if b == b'\\' && self.i < self.bytes.len() {
                let e = self.bytes[self.i];
                self.i += 1;
                match e {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    other => out.push(other as char),
                }
            } else {
                // Handle UTF-8 slices safely
                let start = self.i - 1;
                while self.i < self.bytes.len() && (self.bytes[self.i] & 0xC0) == 0x80 {
                    self.i += 1;
                }
                if let Ok(ch_str) = std::str::from_utf8(&self.bytes[start..self.i]) {
                    out.push_str(ch_str);
                }
            }
        }
        Err("unterminated string".into())
    }
    fn parse_num(&mut self) -> Result<JVal, String> {
        let start = self.i;
        while self.i < self.bytes.len()
            && matches!(self.bytes[self.i], b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9')
        {
            self.i += 1;
        }
        let s = std::str::from_utf8(&self.bytes[start..self.i]).map_err(|_| "bad utf8")?;
        let n = s.parse::<f64>().map_err(|_| format!("bad number: {s}"))?;
        Ok(JVal::Num(n))
    }
    fn parse_arr(&mut self) -> Result<JVal, String> {
        self.i += 1; // '['
        let mut arr = Vec::new();
        loop {
            self.skip_ws();
            if self.i < self.bytes.len() && self.bytes[self.i] == b']' {
                self.i += 1;
                return Ok(JVal::Arr(arr));
            }
            arr.push(self.parse_val()?);
            self.skip_ws();
            if self.i < self.bytes.len() && self.bytes[self.i] == b',' {
                self.i += 1;
            } else if self.i < self.bytes.len() && self.bytes[self.i] == b']' {
                self.i += 1;
                return Ok(JVal::Arr(arr));
            } else {
                return Err(format!("expected ',' or ']' at {}", self.i));
            }
        }
    }
    fn parse_obj(&mut self) -> Result<JVal, String> {
        self.i += 1; // '{'
        let mut map = BTreeMap::new();
        loop {
            self.skip_ws();
            if self.i < self.bytes.len() && self.bytes[self.i] == b'}' {
                self.i += 1;
                return Ok(JVal::Obj(map));
            }
            let k = self.parse_str()?;
            self.skip_ws();
            if self.i >= self.bytes.len() || self.bytes[self.i] != b':' {
                return Err(format!("expected ':' at {}", self.i));
            }
            self.i += 1;
            let v = self.parse_val()?;
            map.insert(k, v);
            self.skip_ws();
            if self.i < self.bytes.len() && self.bytes[self.i] == b',' {
                self.i += 1;
            } else if self.i < self.bytes.len() && self.bytes[self.i] == b'}' {
                self.i += 1;
                return Ok(JVal::Obj(map));
            } else {
                return Err(format!("expected ',' or '}}' at {}", self.i));
            }
        }
    }
}

fn get_f32(o: &BTreeMap<String, JVal>, k: &str, def: f32) -> f32 {
    match o.get(k) {
        Some(JVal::Num(n)) => *n as f32,
        _ => def,
    }
}
fn get_u32(o: &BTreeMap<String, JVal>, k: &str, def: u32) -> u32 {
    match o.get(k) {
        Some(JVal::Num(n)) => *n as u32,
        _ => def,
    }
}
fn get_bool(o: &BTreeMap<String, JVal>, k: &str, def: bool) -> bool {
    match o.get(k) {
        Some(JVal::Bool(b)) => *b,
        _ => def,
    }
}
fn get_str(o: &BTreeMap<String, JVal>, k: &str, def: &str) -> String {
    match o.get(k) {
        Some(JVal::Str(s)) => s.clone(),
        _ => def.to_string(),
    }
}
fn get_opt_str(o: &BTreeMap<String, JVal>, k: &str) -> Option<String> {
    match o.get(k) {
        Some(JVal::Str(s)) if !s.is_empty() => Some(s.clone()),
        _ => None,
    }
}
fn parse_pt_list(v: &JVal) -> Vec<(f32, f32)> {
    let mut out = Vec::new();
    if let JVal::Arr(arr) = v {
        for item in arr {
            if let JVal::Arr(pair) = item {
                if pair.len() >= 2 {
                    if let (JVal::Num(x), JVal::Num(y)) = (&pair[0], &pair[1]) {
                        out.push((*x as f32, *y as f32));
                    }
                }
            }
        }
    }
    out
}

/// 从 `.zpcb.json` 字符串反序列化完整 `PcbBoard`（零外部依赖）。
pub fn from_zpcb_json(text: &str) -> Result<PcbBoard, String> {
    let root = Parser::new(text).parse_val()?;
    let JVal::Obj(o) = root else {
        return Err("root must be JSON object".into());
    };
    let name = get_str(&o, "name", "zhul-board");
    let mut board = PcbBoard::new(name, get_f32(&o, "width_mm", 100.0), get_f32(&o, "height_mm", 80.0));
    board.thickness_mm = get_f32(&o, "thickness_mm", 1.6);
    board.layer_count = get_u32(&o, "layer_count", 2).clamp(2, 6) as u8;
    board.inner1_plane_net = get_opt_str(&o, "inner1_plane_net");
    board.inner2_plane_net = get_opt_str(&o, "inner2_plane_net");
    board.top_pour_net = get_opt_str(&o, "top_pour_net");
    board.bottom_pour_net = get_opt_str(&o, "bottom_pour_net");
    board.teardrops = get_bool(&o, "teardrops", false);
    board.skip_gnd_pour = get_bool(&o, "skip_gnd_pour", true);
    board.material = parse_mat(&get_str(&o, "material", "Fr4"));
    board.finish = parse_fin(&get_str(&o, "finish", "EnigGold"));
    board.shape = parse_shape(&get_str(&o, "shape", "RoundedRect"));
    board.corner_radius_mm = get_f32(&o, "corner_radius_mm", 3.0);
    board.mounting_holes = get_bool(&o, "mounting_holes", true);
    board.mounting_hole_drill_mm = get_f32(&o, "mounting_hole_drill_mm", 3.2);
    if let Some(JVal::Obj(r)) = o.get("rules") {
        board.rules = PcbRules {
            track_width_mm: get_f32(r, "track_width_mm", 0.25),
            power_track_width_mm: get_f32(r, "power_track_width_mm", 0.50),
            clearance_mm: get_f32(r, "clearance_mm", 0.20),
            via_outer_mm: get_f32(r, "via_outer_mm", 0.60),
            via_drill_mm: get_f32(r, "via_drill_mm", 0.30),
            grid_mm: get_f32(r, "grid_mm", 0.50),
        };
    }
    if let Some(v) = o.get("custom_outline") {
        board.custom_outline = parse_pt_list(v);
    }
    if let Some(JVal::Arr(cs)) = o.get("cutouts") {
        for c in cs {
            let poly = parse_pt_list(c);
            if poly.len() >= 3 {
                board.cutouts.push(poly);
            }
        }
    }
    if let Some(JVal::Arr(fps)) = o.get("footprints") {
        for item in fps {
            if let JVal::Obj(fo) = item {
                let mut pads = Vec::new();
                if let Some(JVal::Arr(ps)) = fo.get("pads") {
                    for p in ps {
                        if let JVal::Obj(po) = p {
                            pads.push(PcbPad {
                                pin: get_str(po, "pin", "1"),
                                net: get_str(po, "net", ""),
                                x: get_f32(po, "x", 0.0),
                                y: get_f32(po, "y", 0.0),
                                w: get_f32(po, "w", 1.0),
                                h: get_f32(po, "h", 1.0),
                                layer: parse_pad_layer(&get_str(po, "layer", "Top")),
                                drill_mm: get_f32(po, "drill_mm", 0.0),
                                slot_len_mm: get_f32(po, "slot_len_mm", 0.0),
                            });
                        }
                    }
                }
                let model_3d = if let Some(JVal::Obj(mo)) = fo.get("model_3d") {
                    let mut sz = [2.0f32, 2.0, 1.2];
                    if let Some(JVal::Arr(sa)) = mo.get("size_mm") {
                        for k in 0..3.min(sa.len()) {
                            if let JVal::Num(n) = sa[k] {
                                sz[k] = n as f32;
                            }
                        }
                    }
                    Model3DSpec {
                        shape: get_str(mo, "shape", "ic_soic"),
                        size_mm: sz,
                        color_rgb: get_u32(mo, "color_rgb", 0x1e293b),
                        obj_rel_path: get_opt_str(mo, "obj_rel_path"),
                    }
                } else {
                    Model3DSpec {
                        shape: "ic_soic".into(),
                        size_mm: [2.0, 2.0, 1.2],
                        color_rgb: 0x1e293b,
                        obj_rel_path: None,
                    }
                };
                board.footprints.push(PcbFootprint {
                    refdes: get_str(fo, "refdes", "U1"),
                    component: get_str(fo, "component", ""),
                    footprint: get_str(fo, "footprint", ""),
                    lcsc: get_str(fo, "lcsc", ""),
                    x: get_f32(fo, "x", 0.0),
                    y: get_f32(fo, "y", 0.0),
                    rotation_deg: get_f32(fo, "rotation_deg", 0.0),
                    side: parse_layer(&get_str(fo, "side", "Top")),
                    body_w: get_f32(fo, "body_w", 2.0),
                    body_h: get_f32(fo, "body_h", 2.0),
                    pads,
                    model_3d,
                });
            }
        }
    }
    if let Some(JVal::Arr(trs)) = o.get("tracks") {
        for item in trs {
            if let JVal::Obj(to) = item {
                let pts = to.get("points").map(parse_pt_list).unwrap_or_default();
                if pts.len() >= 2 {
                    board.tracks.push(PcbTrack {
                        net: get_str(to, "net", ""),
                        layer: parse_layer(&get_str(to, "layer", "Top")),
                        width_mm: get_f32(to, "width_mm", 0.25),
                        points: pts,
                    });
                }
            }
        }
    }
    if let Some(JVal::Arr(vs)) = o.get("vias") {
        for item in vs {
            if let JVal::Obj(vo) = item {
                board.vias.push(PcbVia {
                    net: get_str(vo, "net", ""),
                    x: get_f32(vo, "x", 0.0),
                    y: get_f32(vo, "y", 0.0),
                    outer_mm: get_f32(vo, "outer_mm", 0.6),
                    drill_mm: get_f32(vo, "drill_mm", 0.3),
                });
            }
        }
    }
    if let Some(JVal::Arr(sts)) = o.get("silk_texts") {
        for item in sts {
            if let JVal::Obj(so) = item {
                board.silk_texts.push(PcbSilkText {
                    text: get_str(so, "text", ""),
                    x: get_f32(so, "x", 10.0),
                    y: get_f32(so, "y", 10.0),
                    size_mm: get_f32(so, "size_mm", 1.8),
                    layer: parse_layer(&get_str(so, "layer", "Top")),
                });
            }
        }
    }
    board.rebuild_ratsnest();
    Ok(board)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zpcb_roundtrip_preserves_shape_cutouts_pour_and_tracks() {
        let mut b = PcbBoard::new("test-pcb", 88.5, 44.0);
        b.shape = BoardShape::Octagon;
        b.corner_radius_mm = 4.5;
        b.top_pour_net = Some("GND".into());
        b.bottom_pour_net = Some("GND".into());
        b.custom_outline = vec![(0.0, 0.0), (88.5, 0.0), (88.5, 44.0), (10.0, 44.0), (0.0, 34.0)];
        b.cutouts.push(vec![(30.0, 15.0), (45.0, 15.0), (45.0, 25.0), (30.0, 25.0)]);
        b.tracks.push(PcbTrack {
            net: "SDA".into(),
            layer: PcbLayer::Top,
            width_mm: 0.2,
            points: vec![(10.0, 10.0), (20.0, 10.0), (25.0, 15.0)],
        });
        b.vias.push(PcbVia { net: "SDA".into(), x: 25.0, y: 15.0, outer_mm: 0.6, drill_mm: 0.3 });
        b.silk_texts.push(PcbSilkText { text: "REV 2.0".into(), x: 12.0, y: 6.0, size_mm: 2.0, layer: PcbLayer::Top });
        let stitched = b.add_gnd_via_stitching(12.0);
        assert!(stitched > 0, "expected GND stitching vias");
        let json = to_zpcb_json(&b);
        let b2 = from_zpcb_json(&json).expect("roundtrip parse failed");
        assert_eq!(b2.name, "test-pcb");
        assert_eq!(b2.shape, BoardShape::Octagon);
        assert_eq!(b2.top_pour_net.as_deref(), Some("GND"));
        assert_eq!(b2.custom_outline.len(), 5);
        assert_eq!(b2.cutouts.len(), 1);
        assert_eq!(b2.tracks.len(), 1);
        assert_eq!(b2.vias.len(), 1 + stitched);
        assert_eq!(b2.silk_texts.len(), 1);
        assert_eq!(b2.silk_texts[0].text, "REV 2.0");
    }
}
