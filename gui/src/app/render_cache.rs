//! 渲染缓存：按"场景签名 + 视图"缓存底图 Prim，叠加层每帧重建。
//!
//! 脏区/增量渲染的第一步：底图（元件/连线/网格/子图/标签）只在几何或视图变化时重建；
//! 选中框、悬停高亮、ERC 标注、拖拽 ghost 等叠加层每帧重建（代价小且频繁变化）。

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use crate::model::Scene;
use crate::render::Prim;

/// 场景内容签名（忽略与渲染无关的字段；用于判断底图是否可复用）。
pub fn scene_signature(scene: &Scene) -> u64 {
    let mut h = DefaultHasher::new();
    scene.format.hash(&mut h);
    scene.sheet.w.to_bits().hash(&mut h);
    scene.sheet.h.to_bits().hash(&mut h);
    scene.sheet.grid.to_bits().hash(&mut h);
    scene.sheet.scale().to_bits().hash(&mut h);
    scene.elements.len().hash(&mut h);
    for el in &scene.elements {
        el.id.hash(&mut h);
        el.component.hash(&mut h);
        el.symbol.hash(&mut h);
        el.x.to_bits().hash(&mut h);
        el.y.to_bits().hash(&mut h);
        el.rotation.hash(&mut h);
        el.mirror.hash(&mut h);
        for (k, v) in &el.params {
            k.hash(&mut h);
            v.to_bits().hash(&mut h);
        }
        el.pin_drives.hash(&mut h);
    }
    for (net, refs) in &scene.nets {
        net.hash(&mut h);
        refs.hash(&mut h);
    }
    // ZS_SIG_V2：底图绘制的每个字段都进签名（不能只哈希数量，否则移动/改值后缓存显示旧画面）
    for (id, v) in &scene.values {
        id.hash(&mut h);
        v.voltage_v.to_bits().hash(&mut h);
        v.current_a.to_bits().hash(&mut h);
        v.brightness.map(f32::to_bits).hash(&mut h);
    }
    scene.io_v.map(f64::to_bits).hash(&mut h);
    scene.wire_45.hash(&mut h);
    // 多端网主干影响底图走线，必须进签名（否则拖主干后缓存显示旧画面）
    for (net, t) in &scene.net_trunks {
        net.hash(&mut h);
        (t.axis == crate::engine::TrunkAxis::Horizontal).hash(&mut h);
        t.coord.to_bits().hash(&mut h);
    }
    for (net, pts) in &scene.net_routes {
        net.hash(&mut h);
        for p in pts {
            p.0.to_bits().hash(&mut h);
            p.1.to_bits().hash(&mut h);
        }
    }
    scene.label_nets.len().hash(&mut h);
    for n in &scene.label_nets {
        n.hash(&mut h);
    }
    scene.net_port_pos.len().hash(&mut h);
    for (k, p) in &scene.net_port_pos {
        k.hash(&mut h);
        p.0.to_bits().hash(&mut h);
        p.1.to_bits().hash(&mut h);
    }
    scene.net_labels.len().hash(&mut h);
    for l in &scene.net_labels {
        l.net.hash(&mut h);
        l.text.hash(&mut h);
        std::mem::discriminant(&l.kind).hash(&mut h);
        l.x.to_bits().hash(&mut h);
        l.y.to_bits().hash(&mut h);
    }
    scene.buses.len().hash(&mut h);
    for b in &scene.buses {
        b.name.hash(&mut h);
        b.members.hash(&mut h);
        b.points.len().hash(&mut h);
        for p in &b.points {
            p.0.to_bits().hash(&mut h);
            p.1.to_bits().hash(&mut h);
        }
    }
    scene.subsheets.len().hash(&mut h);
    for s in &scene.subsheets {
        s.id.hash(&mut h);
        s.name.hash(&mut h);
        s.path.hash(&mut h);
        for f in [s.x, s.y, s.w, s.h] {
            f.to_bits().hash(&mut h);
        }
        for port in &s.ports {
            port.name.hash(&mut h);
            port.net.hash(&mut h);
            std::mem::discriminant(&port.side).hash(&mut h);
            port.offset.to_bits().hash(&mut h);
        }
    }
    scene.modules.len().hash(&mut h);
    for m in &scene.modules {
        m.title.hash(&mut h);
        m.subtitle.hash(&mut h);
        m.color.hash(&mut h);
        m.dashed.hash(&mut h);
        for f in [m.x, m.y, m.w, m.h] {
            f.to_bits().hash(&mut h);
        }
    }
    if let Some(ref tb) = scene.title_block {
        1u8.hash(&mut h);
        tb.title.hash(&mut h);
        tb.company.hash(&mut h);
        tb.comment.hash(&mut h);
        tb.rev.hash(&mut h);
        tb.date.hash(&mut h);
        tb.author.hash(&mut h);
        tb.paper.hash(&mut h);
    } else {
        0u8.hash(&mut h);
    }
    scene.page_name.hash(&mut h);
    scene.extra_pages.len().hash(&mut h);
    h.finish()
}

/// 底图缓存：key = 场景签名 ^ 视图（cam/zoom）。
pub struct PrimsCache {
    key: u64,
    base: std::rc::Rc<Vec<Prim>>,
    pub hits: u64,
    pub misses: u64,
}

impl Default for PrimsCache {
    fn default() -> Self {
        Self::new()
    }
}

impl PrimsCache {
    pub fn new() -> Self {
        Self { key: u64::MAX, base: std::rc::Rc::new(Vec::new()), hits: 0, misses: 0 }
    }

    pub fn base(&mut self, key: u64, build: impl FnOnce() -> Vec<Prim>) -> std::rc::Rc<Vec<Prim>> {
        if self.key == key {
            self.hits += 1;
            return self.base.clone();
        }
        self.key = key;
        self.base = std::rc::Rc::new(build());
        self.misses += 1;
        self.base.clone()
    }
}

pub fn view_key(scene_sig: u64, cam: (f32, f32), zoom: f32, flags: u64) -> u64 {
    let mut h = DefaultHasher::new();
    scene_sig.hash(&mut h);
    cam.0.to_bits().hash(&mut h);
    cam.1.to_bits().hash(&mut h);
    zoom.to_bits().hash(&mut h);
    flags.hash(&mut h);
    h.finish()
}

/// 底图样式标志：主题与字号会被烘进底图颜色/字号，切换后必须让缓存失效。
/// 纯函数（取编辑器 settings 的值，不读全局），便于并行测试。
pub fn style_flags(theme: crate::theme::ThemeKind, font_scale: f32) -> u64 {
    let t = match theme {
        crate::theme::ThemeKind::Dark => 0u64,
        crate::theme::ThemeKind::Light => 1,
        crate::theme::ThemeKind::HighContrast => 2,
    };
    (t << 32) | u64::from(font_scale.to_bits())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Element, Scene, Sheet};

    fn scene() -> Scene {
        Scene {
            format: "zsch/1".into(),
            sheet: Sheet { w: 100.0, h: 100.0, grid: 20.0, symbol_scale: None },
            elements: vec![Element {
                id: "R1".into(),
                component: "resistor".into(),
                symbol: "resistor.iec".into(),
                x: 10.0,
                y: 20.0,
                rotation: 0,
                mirror: false,
                pins: Default::default(),
                params: Default::default(),
                pin_drives: Default::default(),
                firmware: None,
            footprint: None,
            lcsc: None,
            }],
            nets: Default::default(),
            values: Default::default(),
            io_v: None,
            net_routes: Default::default(),
            wire_45: Default::default(),
            net_trunks: Default::default(),
            net_labels: Default::default(),
            buses: Default::default(),
            subsheets: Default::default(),
            sim_duration_ms: None,
            sim_step_us: None,
            no_connects: std::collections::BTreeSet::new(),
            title_block: None,
            modules: Vec::new(),
            page_name: "主图".into(),
            extra_pages: Vec::new(),
            label_nets: Default::default(),
            net_port_pos: Default::default(),
            net_label_pos: Default::default(),
            texts: Default::default(),
        }
    }

    #[test]
    fn signature_changes_on_edit_and_stable_otherwise() {
        let mut s = scene();
        let a = scene_signature(&s);
        assert_eq!(a, scene_signature(&s), "未修改时签名稳定");
        s.elements[0].x += 20.0;
        assert_ne!(a, scene_signature(&s), "元件移动后签名变化");
    }

    /// 底图实际绘制的每个字段变化都必须改变签名，否则缓存会显示旧画面。
    #[test]
    fn signature_covers_every_base_layer_field() {
        use crate::model::scene::ElemValue;
        use crate::model::{Bus, LabelKind, NetLabel};
        let mut base = scene();
        base.net_labels.push(NetLabel { net: "N1".into(), text: "N1".into(), kind: LabelKind::default(), x: 10.0, y: 10.0 });
        base.buses.push(Bus { name: "D".into(), members: vec!["D0".into()], points: vec![(0.0, 0.0), (40.0, 0.0)] });
        base.values.insert("R1".into(), ElemValue { voltage_v: 1.0, current_a: 0.1, brightness: Some(0.2) });
        let a = scene_signature(&base);
        type Edit = (&'static str, Box<dyn Fn(&mut Scene)>);
        let edits: Vec<Edit> = vec![
            ("移动网络标签", Box::new(|s: &mut Scene| s.net_labels[0].x += 20.0)),
            ("改标签文本", Box::new(|s: &mut Scene| s.net_labels[0].text = "GND".into())),
            ("改标签类型", Box::new(|s: &mut Scene| s.net_labels[0].kind = LabelKind::Global)),
            ("移动总线顶点", Box::new(|s: &mut Scene| s.buses[0].points[1].1 += 20.0)),
            ("改总线成员", Box::new(|s: &mut Scene| s.buses[0].members.push("D1".into()))),
            ("改元件读数", Box::new(|s: &mut Scene| s.values.get_mut("R1").unwrap().brightness = Some(0.9))),
            ("改 io_v", Box::new(|s: &mut Scene| s.io_v = Some(5.0))),
            ("改元件参数", Box::new(|s: &mut Scene| { s.elements[0].params.insert("r".into(), 1000.0); })),
        ];
        for (what, edit) in edits {
            let mut s = base.clone();
            edit(&mut s);
            assert_ne!(a, scene_signature(&s), "{what} 后签名应变化");
        }
    }

    #[test]
    fn style_flags_change_with_theme_and_font_scale() {
        use crate::theme::ThemeKind;
        let base = style_flags(ThemeKind::Dark, 1.0);
        assert_eq!(base, style_flags(ThemeKind::Dark, 1.0), "相同主题/字号应稳定");
        for k in [ThemeKind::Light, ThemeKind::HighContrast] {
            assert_ne!(base, style_flags(k, 1.0), "切换主题 {k:?} 应让底图缓存失效");
        }
        assert_ne!(base, style_flags(ThemeKind::Dark, 1.15), "改字号应让底图缓存失效");
        let k0 = view_key(7, (0.0, 0.0), 1.0, base);
        assert_ne!(k0, view_key(7, (0.0, 0.0), 1.0, style_flags(ThemeKind::Light, 1.0)));
    }

    #[test]
    fn cache_hits_same_key_and_misses_on_change() {
        let mut c = PrimsCache::new();
        let k = view_key(1, (0.0, 0.0), 1.0, 0);
        let _ = c.base(k, Vec::new);
        let _ = c.base(k, || panic!("同一 key 不应重建"));
        assert_eq!((c.hits, c.misses), (1, 1));
        let _ = c.base(view_key(2, (0.0, 0.0), 1.0, 0), Vec::new);
        assert_eq!(c.misses, 2);
    }
}
