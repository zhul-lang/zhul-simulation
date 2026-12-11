//! 画布命中测试与几何查询（只读）：元件/引脚/线/手柄/标签/子图/总线命中，线段与折线推导。
//!
//! 从 `state.rs` 按职责拆出（行为不变，测试守护）。

use crate::prelude::*;

impl Editor {
    pub(crate) fn hit(&self, world: (f32, f32)) -> Option<usize> {
        self.scene
            .elements
            .iter()
            .enumerate()
            .rev()
            .find_map(|(i, el)| {
                let sym = self.lib.symbol_for(el);
                let (x0, y0, x1, y1) = el.bbox(&sym, self.scene.sheet.scale());
                (world.0 >= x0 && world.0 <= x1 && world.1 >= y0 && world.1 <= y1).then_some(i)
            })
    }

    /// 找到光标附近（屏幕 `tol_px` 内）的引脚：走缓存引脚表 + 点索引（与线性扫描逐点一致）。
    pub(crate) fn pin_at(&self, world: (f32, f32), tol_px: f32) -> Option<(usize, String, (f32, f32))> {
        let (pins, ix) = self.pins_shared();
        crate::model::pin_query::pin_at_indexed(&pins, &ix, world, tol_px / self.zoom).map(|p| (p.el, p.pin.clone(), p.pos))
    }

    /// 全场景引脚表与点索引（按场景签名缓存；元件移动/旋转/增删即重建）。
    pub(crate) fn pins_shared(&self) -> (std::rc::Rc<Vec<crate::model::pin_query::PinPos>>, std::rc::Rc<crate::engine::SegIndex>) {
        let sig = crate::app::render_cache::scene_signature(&self.scene);
        if let Some((k, p, ix)) = self.pin_cache.borrow().as_ref() {
            if *k == sig {
                return (p.clone(), ix.clone());
            }
        }
        let pins = std::rc::Rc::new(crate::model::pin_query::scene_pins(&self.scene, &self.lib));
        let ix = std::rc::Rc::new(crate::model::pin_query::index_pins(&pins));
        *self.pin_cache.borrow_mut() = Some((sig, pins.clone(), ix.clone()));
        (pins, ix)
    }

    /// 命中引脚引用：返回 (网名, 引脚引用 `ID.pin`)。
    pub(crate) fn pin_ref_at(&self, w: (f32, f32), tol_px: f32) -> Option<(String, String)> {
        let tol = tol_px / self.zoom;
        let scale = self.scene.sheet.scale();
        let mut best: Option<(f32, String, String)> = None;
        for (net, refs) in &self.scene.nets {
            for r in refs {
                let (id, pin) = r.split_once('.')?;
                let Some(el) = self.scene.elements.iter().find(|e| e.id == id) else { continue };
                let sym = match self.lib.symbol_ref(el) {
                    Some(s) => std::borrow::Cow::Borrowed(s),
                    None => std::borrow::Cow::Owned(crate::model::library::builtin_mcu_symbol(el)),
                };
                let Some(pos) = el.pin_world(&sym, pin, scale) else { continue };
                let d = ((pos.0 - w.0).powi(2) + (pos.1 - w.1).powi(2)).sqrt();
                if d <= tol && best.as_ref().map(|b| d < b.0).unwrap_or(true) {
                    best = Some((d, net.clone(), r.clone()));
                }
            }
        }
        best.map(|(_, n, r)| (n, r))
    }

    /// 世界坐标处命中的具体线段（用于单段选中与单段删除）。
    pub(crate) fn seg_at_world(&self, w: (f32, f32), tol: f32) -> Option<crate::model::routing::Seg> {
        let segs = self.segs_shared();
        let mut best: Option<(f32, crate::model::routing::Seg)> = None;
        for s in segs.iter() {
            let (vx, vy) = (s.b.0 - s.a.0, s.b.1 - s.a.1);
            let l2 = vx * vx + vy * vy;
            let t = if l2 > 1e-6 { (((w.0 - s.a.0) * vx + (w.1 - s.a.1) * vy) / l2).clamp(0.0, 1.0) } else { 0.0 };
            let (px, py) = (s.a.0 + t * vx, s.a.1 + t * vy);
            let d = ((w.0 - px).powi(2) + (w.1 - py).powi(2)).sqrt();
            if d <= tol && best.as_ref().map(|b| d < b.0).unwrap_or(true) {
                best = Some((d, s.clone()));
            }
        }
        best.map(|(_, s)| s)
    }

    /// 引脚引用的世界坐标（`ID.pin`）。
    pub(crate) fn pin_world_ref(&self, r: &str) -> Option<(f32, f32)> {
        let (id, pin) = r.split_once('.')?;
        let el = self.scene.elements.iter().find(|e| e.id == id)?;
        let scale = self.scene.sheet.scale();
        let sym = match self.lib.symbol_ref(el) {
            Some(s) => std::borrow::Cow::Borrowed(s),
            None => std::borrow::Cow::Owned(crate::model::library::builtin_mcu_symbol(el)),
        };
        el.pin_world(&sym, pin, scale)
    }

    /// 选中网的拖拽手柄：(网名, 抓取方式, 世界坐标)。
    pub(crate) fn wire_handles(&self) -> Vec<(String, crate::app::types::WireGrab, (f32, f32))> {
        let mut out = Vec::new();
        for net in &self.selected_nets {
            let pts = self.net_polyline(net);
            for (i, p) in pts.iter().enumerate() {
                if i > 0 && i + 1 < pts.len() {
                    out.push((net.clone(), crate::app::types::WireGrab::Corner { idx: i }, *p));
                }
            }
            if pts.len() >= 2 {
                out.push((net.clone(), crate::app::types::WireGrab::Endpoint { idx: 0 }, pts[0]));
                let last = pts.len() - 1;
                out.push((net.clone(), crate::app::types::WireGrab::Endpoint { idx: last }, pts[last]));
            }
            for i in 0..pts.len().saturating_sub(1) {
                let horizontal = (pts[i].1 - pts[i + 1].1).abs() < 0.5;
                let mid = ((pts[i].0 + pts[i + 1].0) / 2.0, (pts[i].1 + pts[i + 1].1) / 2.0);
                out.push((net.clone(), crate::app::types::WireGrab::Segment { idx: i, horizontal }, mid));
            }
        }
        out
    }

    /// 命中拖拽手柄（8px 内，随缩放换算）。
    pub(crate) fn handle_at(&self, w: (f32, f32)) -> Option<(String, crate::app::types::WireGrab)> {
        let tol = 8.0 / self.zoom;
        let mut best: Option<(f32, String, crate::app::types::WireGrab)> = None;
        for (net, grab, p) in self.wire_handles() {
            let d = ((p.0 - w.0).powi(2) + (p.1 - w.1).powi(2)).sqrt();
            if d <= tol && best.as_ref().map(|b| d < b.0).unwrap_or(true) {
                best = Some((d, net, grab));
            }
        }
        best.map(|(_, n, g)| (n, g))
    }

    /// 命中网名标签（画布叠加文本的矩形区域）。
    pub(crate) fn net_label_at(&self, w: (f32, f32)) -> Option<String> {
        let s = self.w2s(w);
        for (x, y, txt, _, _, _, net) in self.overlay_labels_with_net() {
            let Some(net) = net else { continue };
            let (l, t) = (x + t::canvas_x(), y + t::canvas_y());
            let (ww, hh) = (txt.chars().count() as f32 * 7.0 + 8.0, 16.0);
            if s.0 >= l - 2.0 && s.0 <= l + ww && s.1 >= t - 2.0 && s.1 <= t + hh {
                return Some(net);
            }
        }
        None
    }

    /// 命中子图（在 sheet 矩形内）。
    pub(crate) fn sheet_at(&self, w: (f32, f32)) -> Option<usize> {
        self.scene.subsheets.iter().position(|sh| sh.contains(w))
    }

    /// 命中总线（世界坐标，6px 容差）。
    pub(crate) fn bus_at(&self, w: (f32, f32), tol_px: f32) -> Option<usize> {
        let tol = tol_px / self.zoom;
        let mut best: Option<(f32, usize)> = None;
        for (i, b) in self.scene.buses.iter().enumerate() {
            for pair in b.points.windows(2) {
                let d = crate::engine::dist_to_segment(
                    crate::engine::Point::new(w.0, w.1),
                    crate::engine::Point::new(pair[0].0, pair[0].1),
                    crate::engine::Point::new(pair[1].0, pair[1].1),
                );
                if d <= tol && best.as_ref().map(|x| d < x.0).unwrap_or(true) {
                    best = Some((d, i));
                }
            }
        }
        best.map(|(_, i)| i)
    }

    /// 当前场景所有正交线段（按场景签名缓存；场景任何走线相关字段变化即重算）。
    pub(crate) fn segs_shared(&self) -> std::rc::Rc<Vec<crate::model::routing::Seg>> {
        let sig = crate::app::render_cache::scene_signature(&self.scene);
        if let Some((k, v)) = self.seg_cache.borrow().as_ref() {
            if *k == sig {
                return v.clone();
            }
        }
        let segs = if let Some((affected, frozen)) = &self.drag_frozen_segs {
            crate::model::routing::scene_segments_partial(&self.scene, &self.lib, affected, frozen)
        } else {
            crate::model::routing::scene_segments(&self.scene, &self.lib)
        };
        let v = std::rc::Rc::new(segs);
        *self.seg_cache.borrow_mut() = Some((sig, v.clone()));
        v
    }

    /// 当前线段的空间索引（与 `segs_shared` 同一份线段；线段缓存换代即重建）。
    pub(crate) fn seg_index_shared(&self) -> std::rc::Rc<crate::engine::SegIndex> {
        let segs = self.segs_shared();
        if let Some((k, v)) = self.seg_index_cache.borrow().as_ref() {
            if std::rc::Rc::ptr_eq(k, &segs) {
                return v.clone();
            }
        }
        let v = std::rc::Rc::new(crate::model::seg_query::index_segments(&segs));
        *self.seg_index_cache.borrow_mut() = Some((segs, v.clone()));
        v
    }

    /// 当前场景所有正交线段（拥有所有权的副本；热路径用 `segs_shared`）。
    pub(crate) fn segs(&self) -> Vec<crate::model::routing::Seg> {
        (*self.segs_shared()).clone()
    }

    pub(crate) fn net_at_world(&self, world: (f32, f32), tol_px: f32) -> Option<String> {
        let segs = self.segs_shared();
        let ix = self.seg_index_shared();
        crate::model::routing::net_at_indexed(&segs, &ix, world, tol_px / self.zoom)
    }

    /// 某个网当前的正交折线（按线段顺序串起来；用于拖拽/正交化）。
    pub(crate) fn net_polyline(&self, net: &str) -> Vec<(f32, f32)> {
        let segs: Vec<_> = self.segs().into_iter().filter(|s| s.net == net).collect();
        if segs.is_empty() {
            return Vec::new();
        }
        let mut pts = vec![segs[0].a];
        for s in &segs {
            let last = *pts.last().unwrap();
            if (last.0 - s.a.0).abs() > 0.5 || (last.1 - s.a.1).abs() > 0.5 {
                pts.push(s.a);
            }
            pts.push(s.b);
        }
        pts
    }

    /// 选中网的主干中点（拖拽时用；无手动路由则用两端中点）。
    #[allow(dead_code)]
    pub(crate) fn net_mid(&self, net: &str) -> Option<(f32, f32)> {
        if let Some(v) = self.scene.net_routes.get(net).and_then(|v| v.first()) {
            return Some(*v);
        }
        let segs = self.segs();
        let mut pts: Vec<(f32, f32)> = Vec::new();
        for s in &segs {
            if s.net == net {
                pts.push(s.a);
                pts.push(s.b);
            }
        }
        if pts.is_empty() {
            return None;
        }
        let (mut x0, mut y0, mut x1, mut y1) = (f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY);
        for p in &pts {
            x0 = x0.min(p.0);
            y0 = y0.min(p.1);
            x1 = x1.max(p.0);
            y1 = y1.max(p.1);
        }
        Some(((x0 + x1) / 2.0, (y0 + y1) / 2.0))
    }
}
