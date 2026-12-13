//! 编辑器纯逻辑层：几何、命中、选择/编辑、撤销、导出、播放。
//!
//! 这一层不渲染；UI 只是调用它并把结果画出来。

use crate::app::commands::UndoCmd;
use crate::app::events::EditorEvent;

use crate::model::Element;
use crate::prelude::*;

/// 重命名网：同时改 `nets` 与 `net_routes` 的键（保持值/顺序）。
pub(crate) fn rename_net_in(scene: &mut Scene, from: &str, to: &str) {
    if from == to || !scene.nets.contains_key(from) || scene.nets.contains_key(to) {
        return;
    }
    let nets = std::mem::take(&mut scene.nets);
    scene.nets = nets
        .into_iter()
        .map(|(k, v)| if k == from { (to.to_string(), v) } else { (k, v) })
        .collect();
    if let Some(route) = scene.net_routes.remove(from) {
        scene.net_routes.insert(to.to_string(), route);
    }
    if scene.wire_45.remove(from) {
        scene.wire_45.insert(to.to_string());
    }
    if let Some(t) = scene.net_trunks.remove(from) {
        scene.net_trunks.insert(to.to_string(), t);
    }
    if scene.label_nets.remove(from) {
        scene.label_nets.insert(to.to_string());
    }
    if let Some(p) = scene.net_label_pos.remove(from) {
        scene.net_label_pos.insert(to.to_string(), p);
    }
    for el in scene.elements.iter_mut() {
        for v in el.pins.values_mut() {
            if v == from {
                *v = to.to_string();
            }
        }
    }
    for l in scene.net_labels.iter_mut() {
        if l.net == from {
            l.net = to.to_string();
        }
        if l.text == from {
            l.text = to.to_string();
        }
    }
}

impl Editor {
    // ── 几何 ────────────────────────────────────────────────────────
    pub(crate) fn content_x() -> f32 {
        t::canvas_x() + t::RULER
    }
    pub(crate) fn content_y() -> f32 {
        t::canvas_y() + t::RULER
    }
    pub(crate) fn w2s(&self, w: (f32, f32)) -> (f32, f32) {
        (Self::content_x() + (w.0 - self.cam.0) * self.zoom, Self::content_y() + (w.1 - self.cam.1) * self.zoom)
    }
    pub(crate) fn s2w(&self, s: (f32, f32)) -> (f32, f32) {
        ((s.0 - Self::content_x()) / self.zoom + self.cam.0, (s.1 - Self::content_y()) / self.zoom + self.cam.1)
    }
    pub(crate) fn grid(&self) -> f32 {
        self.scene.sheet.grid.max(1.0)
    }
    pub(crate) fn snap(&self, v: f32) -> f32 {
        (v / self.grid()).round() * self.grid()
    }
    pub(crate) fn selected_one(&self) -> Option<usize> {
        if self.selected.len() == 1 {
            Some(self.selected[0])
        } else {
            None
        }
    }
    pub(crate) fn add_package(&mut self, dir: &str, at: (f32, f32), cx: &mut Context<Self>) {
        let Some(pkg) = self.lib.get(dir) else { return };
        let prefix = crate::model::prefix_for(dir);
        let id = crate::model::next_refdes(self.scene.elements.iter().map(|e| e.id.as_str()), prefix);
        let el = Element {
            id,
            component: dir.to_string(),
            symbol: pkg.symbol.name.clone(),
            x: self.snap(at.0),
            y: self.snap(at.1),
            rotation: 0,
            mirror: false,
            pins: Default::default(),
            params: Default::default(),
            pin_drives: Default::default(),
            firmware: None,
            footprint: None,
            lcsc: None,
        };
        let disp = pkg.display_name(self.settings.lang());
        self.scene.elements.push(el.clone());
        let idx = self.scene.elements.len() - 1;
        self.push_undo(UndoCmd::Add { idx, elem: el.clone() });
        self.selected = vec![idx];
        self.dirty = true;
        self.status = format!("已放置 {disp}");
        cx.emit(EditorEvent::SceneEdited);
        cx.notify();
    }
    pub(crate) fn select_all(&mut self, cx: &mut Context<Self>) {
        self.selected = (0..self.scene.elements.len()).collect();
        cx.notify();
    }
    pub(crate) fn fit_view(&mut self, cx: &mut Context<Self>) {
        if self.scene.elements.is_empty() {
            self.zoom = 1.0;
            self.cam = (0.0, 0.0);
            cx.notify();
            return;
        }
        let scale = self.scene.sheet.scale();
        let (mut x0, mut y0, mut x1, mut y1) = (f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY);
        for el in &self.scene.elements {
            let (a, b, c, d) = el.bbox(&self.lib.symbol_for(el), scale);
            x0 = x0.min(a);
            y0 = y0.min(b);
            x1 = x1.max(c);
            y1 = y1.max(d);
        }
        let cw = (if cfg!(test) { t::CANVAS_W } else { t::canvas_w() }) - t::RULER * 2.0;
        let ch = (if cfg!(test) { t::CANVAS_H } else { t::canvas_h() }) - t::RULER * 2.0;
        let z = ((cw / (x1 - x0).max(1.0)).min(ch / (y1 - y0).max(1.0)) * 0.85).clamp(0.2, 4.0);
        let target_cam = ((x0 + x1) / 2.0 - cw / (2.0 * z), (y0 + y1) / 2.0 - ch / (2.0 * z));
        self.status = self.t("适合窗口");
        self.animate_view_to(target_cam, z, cx);
    }

    /// 网是否处于"联动高亮"状态（当前即被选中）。网络标签与波形行共用此判定，保证两处一致。
    pub(crate) fn net_highlighted(&self, net: &str) -> bool {
        self.selected_nets.iter().any(|n| n == net)
    }

    /// 当前查找结果。
    pub(crate) fn find_matches(&self) -> Vec<crate::app::find::Match> {
        // 查询含 "." 时才需要全部符号引脚（用于查悬空引脚）；否则不必遍历器件库
        let extra: Vec<String> = if self.find_buffer.contains('.') {
            self.scene
                .elements
                .iter()
                .flat_map(|el| self.lib.symbol_for(el).pins.iter().map(|p| format!("{}.{}", el.id, p.id)).collect::<Vec<_>>())
                .collect()
        } else {
            Vec::new()
        };
        crate::app::find::find_with_pins(&self.scene, &self.find_buffer, &extra)
    }

    /// 跳到某个查找结果：选中并把该对象移到画布中心。
    pub(crate) fn goto_match(&mut self, kind: crate::app::find::MatchKind, cx: &mut Context<Self>) {
        let target = match kind {
            crate::app::find::MatchKind::Element(i) => {
                self.selected = vec![i];
                self.selected_nets.clear();
                self.scene.elements.get(i).map(|e| (e.x, e.y))
            }
            crate::app::find::MatchKind::Net(net) => {
                self.selected.clear();
                self.selected_nets = vec![net.clone()];
                let segs = self.segs();
                segs.iter()
                    .find(|s| s.net == net)
                    .map(|s| ((s.a.0 + s.b.0) / 2.0, (s.a.1 + s.b.1) / 2.0))
            }
            crate::app::find::MatchKind::Bus(i) => {
                self.selected.clear();
                self.selected_nets.clear();
                self.selected_bus = Some(i);
                self.scene.buses.get(i).and_then(|b| {
                    let a = b.points.first()?;
                    let c = b.points.last()?;
                    Some(((a.0 + c.0) / 2.0, (a.1 + c.1) / 2.0))
                })
            }
            crate::app::find::MatchKind::Label(i) => {
                let net = self.scene.net_labels.get(i).map(|l| l.net.clone());
                if let Some(net) = net {
                    self.selected.clear();
                    self.selected_nets = vec![net.clone()];
                    self.segs().iter().find(|s| s.net == net).map(|s| ((s.a.0 + s.b.0) / 2.0, (s.a.1 + s.b.1) / 2.0))
                } else {
                    None
                }
            }
            crate::app::find::MatchKind::Pin(r) => {
                // 引脚：在网里 → 选中该网（高亮整条连线）；悬空 → 选中所属元件。
                // 吸附环（hover_pin）标出引脚位置，光标下一次移动时按真实悬停刷新。
                let net = self.scene.nets.iter().find(|(_, refs)| refs.contains(&r)).map(|(n, _)| n.clone());
                let elem = r.split('.').next().and_then(|id| self.scene.elements.iter().position(|e| e.id == id));
                self.selected.clear();
                self.selected_nets.clear();
                match (net, elem) {
                    (Some(n), _) => self.selected_nets = vec![n],
                    (None, Some(i)) => self.selected = vec![i],
                    _ => {}
                }
                let pos = self.pin_world_ref(&r);
                self.hover_pin = pos;
                self.status = format!("定位引脚 {r}");
                pos
            }
        };
        if let Some((x, y)) = target {
            self.cam = (x - t::CANVAS_W / 2.0 + t::RULER * 0.5, y - t::CANVAS_H / 2.0 + t::RULER * 0.5);
        }
        self.find_open = false;
        cx.emit(EditorEvent::SelectionChanged(self.selected.len() + self.selected_nets.len()));
        cx.notify();
    }

}
