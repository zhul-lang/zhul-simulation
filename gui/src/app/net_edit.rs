//! 网表与走线编辑：连线/脱线/改接/删网/选网/A* 自动布线/网名重命名（均可撤销）。
//!
//! 从 `state.rs` 按职责拆出（行为不变，测试守护）。

use crate::app::commands::{UndoCmd, WiringState};
use crate::app::events::EditorEvent;
use crate::app::state::rename_net_in;
use crate::prelude::*;

impl Editor {
    /// 当前连线状态快照。
    pub(crate) fn wiring(&self) -> WiringState {
        WiringState {
            nets: self.scene.nets.clone(),
            routes: self.scene.net_routes.clone(),
            wire_45: self.scene.wire_45.clone(),
            trunks: self.scene.net_trunks.clone(),
        }
    }

    /// 连线编辑统一提交：与 `before` 比较，有变化则压**一条** `UndoCmd::Wiring`。返回是否有变化。
    pub(crate) fn commit_wiring(&mut self, before: WiringState, cx: &mut Context<Self>) -> bool {
        let after = self.wiring();
        if after == before {
            return false;
        }
        self.push_undo(UndoCmd::Wiring { before, after });
        self.dirty = true;
        cx.emit(EditorEvent::SceneEdited);
        true
    }

    /// 连接两个引脚：复用/新建网，记录 undo。
    pub(crate) fn connect(&mut self, a: (usize, String), b: (usize, String), cx: &mut Context<Self>) {
        if a == b {
            self.status = self.t("不能把引脚连到自己");
            cx.notify();
            return;
        }
        let ra = format!("{}.{}", self.scene.elements[a.0].id, a.1);
        let rb = format!("{}.{}", self.scene.elements[b.0].id, b.1);
        let before = self.wiring();
        let (after, name) = crate::model::connect_refs(&before.nets, &ra, &rb);
        self.scene.nets = after;
        // 实体连线工具（W / 拖引脚）始终绘制真实导线，绝不自动隐藏为无线标签（无线连通请使用 L 无线标签工具显式定义）
        self.scene.label_nets.remove(&name);
        if self.wire_style == crate::app::types::WireStyle::FortyFive {
            if let (Some(pa), Some(pb)) = (self.pin_world_ref(&ra), self.pin_world_ref(&rb)) {
                let pts: Vec<(f32, f32)> = crate::engine::geom::route_45(
                    crate::engine::Point::new(pa.0, pa.1),
                    crate::engine::Point::new(pb.0, pb.1),
                )
                .into_iter()
                .map(|p| (p.x, p.y))
                .collect();
                self.scene.net_routes.insert(name.clone(), pts);
                self.scene.wire_45.insert(name.clone());
            }
        } else if self.scene.nets.get(&name).map(|r| r.len()) == Some(2) && !self.scene.net_routes.contains_key(&name) {
            // 正交模式新建两端网：按拉线预览同一避让函数写入走线，保证"松手所见 = 预览所见"。
            // 多端网（并入已有网）保持原自动路由，不写手动走线（手动走线只作用于首对引脚）。
            let refs = self.scene.nets[&name].clone();
            let elem_of = |r: &str| {
                let id = r.split('.').next().unwrap_or("");
                self.scene.elements.iter().position(|e| e.id == id)
            };
            if let (Some(pa), Some(pb), Some(ea), Some(eb)) =
                (self.pin_world_ref(&refs[0]), self.pin_world_ref(&refs[1]), elem_of(&refs[0]), elem_of(&refs[1]))
            {
                let pts = self.avoid_route(ea, pa, Some(eb), pb);
                self.scene.net_routes.insert(name.clone(), pts);
            }
        }
        // 并网后 ≥3 引脚：自动建主干（与网表同一步撤销）；45° 模式保持斜线走线语义，不建主干
        if self.wire_style != crate::app::types::WireStyle::FortyFive {
            self.ensure_trunk(&name);
        }
        self.commit_wiring(before, cx);
        self.status = format!("已连线 → 网 {name}");
        cx.notify();
    }

    /// 从网里脱开一个引脚（引脚级断开），可撤销。
    pub(crate) fn detach_pin_ref(&mut self, net: &str, r: &str, cx: &mut Context<Self>) {
        let before = self.wiring();
        if !crate::app::ops::detach_ref(&mut self.scene.nets, net, r) {
            return;
        }
        self.scene.net_routes.remove(net);
        self.commit_wiring(before, cx);
        self.status = format!("已脱线：{r} 从网 {net} 断开");
        cx.notify();
    }

    /// 改接：把网里的旧引脚引用换到新引脚（新引脚已在别的网则并网），可撤销。
    pub(crate) fn reattach_pin_ref(&mut self, net: &str, old: &str, new: &str, cx: &mut Context<Self>) {
        let before = self.wiring();
        if !crate::app::ops::reattach_ref(&mut self.scene.nets, net, old, new) {
            return;
        }
        self.scene.net_routes.remove(net);
        // 并网后消失的网：其走线一并移除
        let gone: Vec<String> = before.nets.keys().filter(|k| !self.scene.nets.contains_key(*k)).cloned().collect();
        for id in &gone {
            self.scene.net_routes.remove(id);
        }
        self.commit_wiring(before, cx);
        self.status = format!("已改接 {old} → {new}");
        cx.notify();
    }

    /// 仅删除当前点中的单段连线（多端网只断开该分支引脚，保留其余连接；两端网则移除该连线；一步可撤销）。
    pub(crate) fn delete_selected_segment(&mut self, cx: &mut Context<Self>) {
        let Some((net, sa, sb)) = self.selected_seg.take() else {
            self.delete_selected_nets(cx);
            return;
        };
        let Some(refs) = self.scene.nets.get(&net).cloned() else {
            self.selected_nets.retain(|n| n != &net);
            cx.notify();
            return;
        };
        if refs.len() <= 2 {
            self.selected_nets = vec![net];
            self.delete_selected_nets(cx);
            return;
        }
        // 多端网：优先找直接落在该线段端点（sa / sb）的引脚；否则取距该段中点最近的引脚
        let mid = ((sa.0 + sb.0) * 0.5, (sa.1 + sb.1) * 0.5);
        let dist2 = |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).powi(2) + (a.1 - b.1).powi(2);
        let target_ref = refs
            .iter()
            .filter_map(|r| {
                let p = self.pin_world_ref(r)?;
                let end_d = dist2(p, sa).min(dist2(p, sb));
                let mid_d = dist2(p, mid);
                let score = if end_d < 9.0 { end_d } else { 1e6 + mid_d };
                Some((score, r.clone()))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, r)| r);
        let Some(r) = target_ref else {
            self.selected_nets = vec![net];
            self.delete_selected_nets(cx);
            return;
        };
        let before = self.wiring();
        if !crate::app::ops::detach_ref(&mut self.scene.nets, &net, &r) {
            return;
        }
        self.scene.net_routes.remove(&net);
        self.scene.net_trunks.remove(&net);
        if self.scene.nets.get(&net).map(|v| v.len()).unwrap_or(0) >= 3
            && self.wire_style != crate::app::types::WireStyle::FortyFive
        {
            self.ensure_trunk(&net);
        }
        self.selected_nets.retain(|n| n != &net);
        self.commit_wiring(before, cx);
        self.status = format!("已脱线：{r} 从网 {net} 断开");
        cx.notify();
    }

    /// 删除选中的连线（支持多选，一次撤销）。
    pub(crate) fn delete_selected_nets(&mut self, cx: &mut Context<Self>) {
        self.selected_seg = None;
        let nets = std::mem::take(&mut self.selected_nets);
        if nets.is_empty() {
            return;
        }
        let before = self.wiring();
        for net in &nets {
            self.scene.nets.remove(net);
            self.scene.net_routes.remove(net);
            self.scene.wire_45.remove(net);
            self.scene.net_trunks.remove(net);
        }
        self.commit_wiring(before, cx);
        self.status = format!("已断开 {} 条连线", nets.len());
        cx.notify();
    }

    /// 选中一个网并把它居中（波形行点击/外部调用）。
    pub(crate) fn select_net(&mut self, net: &str, cx: &mut Context<Self>) {
        self.selected.clear();
        self.selected_nets = vec![net.to_string()];
        let segs = self.segs();
        if let Some(seg) = segs.iter().find(|s| s.net == net) {
            let (x, y) = ((seg.a.0 + seg.b.0) / 2.0, (seg.a.1 + seg.b.1) / 2.0);
            self.cam = (x - t::CANVAS_W / 2.0 + t::RULER * 0.5, y - t::CANVAS_H / 2.0 + t::RULER * 0.5);
        }
        self.status = format!("选中连线 {net}");
        cx.emit(EditorEvent::SelectionChanged(1));
        cx.notify();
    }

    /// A* 自动布线（全部网）：用引擎的曼哈顿 A* 避障，结果写入 net_routes（可撤销）。
    pub(crate) fn auto_route_all(&mut self, cx: &mut Context<Self>) {
        let before = self.scene.net_routes.clone();
        let scale = self.scene.sheet.scale();
        let obstacles: Vec<(String, crate::engine::Rect)> = self
            .scene
            .elements
            .iter()
            .filter_map(|el| {
                let sym = self.lib.symbol_ref(el)?;
                let (x0, y0, x1, y1) = el.bbox(sym, scale);
                Some((el.id.clone(), crate::engine::Rect::new(x0, y0, x1, y1)))
            })
            .collect();
        let opts = crate::engine::RouteOptions { grid: self.grid(), ..Default::default() };
        let mut routed = 0usize;
        let mut failed = 0usize;
        let mut new_routes: std::collections::BTreeMap<String, Vec<(f32, f32)>> = Default::default();
        for (net, refs) in &self.scene.nets {
            if refs.len() < 2 {
                continue;
            }
            let pts: Vec<(f32, f32)> = refs
                .iter()
                .filter_map(|r| {
                    let (id, pin) = r.split_once('.')?;
                    let el = self.scene.elements.iter().find(|e| e.id == id)?;
                    let sym = match self.lib.symbol_ref(el) {
                        Some(s) => std::borrow::Cow::Borrowed(s),
                        None => std::borrow::Cow::Owned(crate::model::library::builtin_mcu_symbol(el)),
                    };
                    el.pin_world(&sym, pin, scale)
                })
                .collect();
            let Some(first) = pts.first().copied() else { continue };
            let Some(last) = pts.last().copied() else { continue };
            let obs: Vec<(&str, crate::engine::Rect)> = obstacles
                .iter()
                .filter(|(id, _)| {
                    let a = refs[0].split('.').next().unwrap_or("");
                    let b = refs[refs.len() - 1].split('.').next().unwrap_or("");
                    id != a && id != b
                })
                .map(|(id, r)| (id.as_str(), *r))
                .collect();
            match crate::engine::route_manhattan(
                crate::engine::Point::new(first.0, first.1),
                crate::engine::Point::new(last.0, last.1),
                &obs,
                opts,
            ) {
                Some(path) => {
                    let pts: Vec<(f32, f32)> = path.iter().map(|p| (p.x, p.y)).collect();
                    new_routes.insert(net.clone(), pts);
                    routed += 1;
                }
                None => failed += 1,
            }
        }
        if new_routes.is_empty() {
            self.status = "自动布线：没有可布的网".into();
        } else {
            self.scene.net_routes = new_routes;
            self.push_undo(UndoCmd::RoutesAll { before, after: self.scene.net_routes.clone() });
            self.dirty = true;
            self.status = format!("A* 自动布线完成：{routed} 条，{failed} 条失败");
            cx.emit(EditorEvent::SceneEdited);
        }
        cx.notify();
    }

    /// 应用重命名（回车/按钮）。
    pub(crate) fn apply_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(old) = self.renaming_net.take() else { return };
        self.rename_anchor = None;
        let new = self.rename_buffer.trim().to_string();
        if new.is_empty() {
            self.status = "网名不能为空".into();
        } else if new != old && self.scene.nets.contains_key(&new) {
            self.status = format!("网名 {new} 已存在");
        } else if new != old {
            rename_net_in(&mut self.scene, &old, &new);
            self.selected_nets = vec![new.clone()];
            self.push_undo(UndoCmd::RenameNet { before: old.clone(), after: new.clone() });
            self.dirty = true;
            self.status = format!("已重命名 {old} → {new}");
            cx.emit(EditorEvent::SceneEdited);
        }
        window.focus(&self.ui.focus, cx);
        cx.notify();
    }

    pub(crate) fn rename_append(&mut self, ch: char, cx: &mut Context<Self>) {
        if self.rename_buffer.chars().count() < 32 {
            self.rename_buffer.push(ch);
            cx.notify();
        }
    }

    pub(crate) fn rename_backspace(&mut self, cx: &mut Context<Self>) {
        self.rename_buffer.pop();
        cx.notify();
    }

    pub(crate) fn cancel_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.renaming_net = None;
        self.rename_anchor = None;
        window.focus(&self.ui.focus, cx);
        cx.notify();
    }
}
