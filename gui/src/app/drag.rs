//! 统一拖拽生命周期：开始 → 预览（只改预览态）→ 释放提交（一步一撤销）/ Esc 取消（恢复快照）。
//!
//! 七种 intent：`Drag`（Move / Rubber / Pan）+ `NetDrag`（Segment / Corner / Endpoint）+ 连线工具 Wire（input.rs）。
//! 不变量（drag_tests.rs 守护）：
//! * 死区按**屏幕像素**计（[`DRAG_DEADZONE_PX`]），与 zoom 无关；越过后 `started/moved` 在本次拖动内永久为真；
//! * 预览期间写入场景的几何都能由按下时快照恢复（[`Editor::cancel_drag`]）；
//! * 释放时最终几何与快照相同 → 不写撤销；端点编辑作用于**端点下的引脚**（按下时记录）；
//! * 元件移动时与其引脚相连的手动走线随之重锚（`app/route_follow.rs`），与 Move 合为一步撤销。

use crate::app::events::EditorEvent;
use crate::app::route_follow::group_move;
use crate::app::types::{Drag, DragKind, DragSession, NetDrag, WireGrab};
use crate::engine::edit::Grab;
use crate::engine::{Point, RouteDrag};
use crate::prelude::*;

/// 点击/拖动分界（屏幕像素）。
pub const DRAG_DEADZONE_PX: f32 = 5.0;

fn past_deadzone(a: (f32, f32), b: (f32, f32)) -> bool {
    (a.0 - b.0).hypot(a.1 - b.1) >= DRAG_DEADZONE_PX
}

fn engine_grab(g: WireGrab) -> Grab {
    match g {
        WireGrab::Corner { idx } => Grab::Corner { idx },
        WireGrab::Segment { idx, horizontal } => Grab::Segment { idx, horizontal },
        WireGrab::Endpoint { idx } => Grab::Endpoint { idx },
    }
}

/// 方向键 → 单位方向（GPUI 键名为 left/right/up/down，兼容 arrow* 写法）。
pub(crate) fn arrow_dir(k: &str) -> Option<(f32, f32)> {
    match k {
        "left" | "arrowleft" => Some((-1.0, 0.0)),
        "right" | "arrowright" => Some((1.0, 0.0)),
        "up" | "arrowup" => Some((0.0, -1.0)),
        "down" | "arrowdown" => Some((0.0, 1.0)),
        _ => None,
    }
}

impl Drag {
    pub fn new(kind: DragKind, s: (f32, f32), w: (f32, f32)) -> Self {
        Drag {
            kind,
            last: s,
            press: s,
            grab: (0.0, 0.0),
            origin: Vec::new(),
            start_world: w,
            moved: false,
            routes0: Default::default(),
            pin: None,
        }
    }
}

impl Editor {
    /// 建立线拖拽会话（不改几何）；端点抓取时记录端点下的引脚引用。
    pub(crate) fn make_net_drag(&self, net: String, grab: WireGrab, s: (f32, f32), points: Vec<(f32, f32)>) -> NetDrag {
        let end_ref = match grab {
            WireGrab::Endpoint { idx } => points.get(idx).and_then(|p| self.nearest_net_ref(&net, *p)),
            _ => None,
        };
        // 推挤快照须在 net 移入结构体之前计算
        // 多端网（≥3 引脚）绝不能落入两端网的 RouteDrag（多分支串成单折线会反复插肘点产生“梳子状多根线”）：
        // 已有主干时拖主干；尚无主干（例如手写/导入的示例场景）时按所抓线段方向自动派生主干，使任意多端网都能直接拖拽！
        let is_multi_pin = self.scene.nets.get(&net).map(|r| r.len() >= 3).unwrap_or(false);
        let multi = !matches!(grab, WireGrab::Endpoint { .. }) && is_multi_pin;
        let had_trunk = multi && self.is_trunk_net(&net);
        let trunk0 = if had_trunk {
            self.trunk_grab(&net, self.s2w(s))
        } else if multi {
            let w = self.s2w(s);
            let derived = match grab {
                WireGrab::Segment { idx, horizontal } if idx + 1 < points.len() => {
                    let a = points[idx];
                    if horizontal {
                        crate::engine::Trunk { axis: crate::engine::TrunkAxis::Horizontal, coord: a.1 }
                    } else {
                        crate::engine::Trunk { axis: crate::engine::TrunkAxis::Vertical, coord: a.0 }
                    }
                }
                _ => crate::engine::Trunk { axis: crate::engine::TrunkAxis::Horizontal, coord: w.1 },
            };
            Some(derived)
        } else {
            None
        };
        let shove0 = match (grab, multi) {
            (WireGrab::Endpoint { .. }, _) => Default::default(),
            (_, true) if trunk0.is_none() => Default::default(),
            _ => self.shove_snapshot(&net),
        };
        NetDrag {
            before: self.scene.net_routes.get(&net).cloned(),
            net,
            last: s,
            press: s,
            origin: points.clone(),
            points,
            grab,
            started: false,
            shove0,
            end_ref,
            multi,
            trunk0,
            had_trunk,
        }
    }

    /// 网中离 p 最近的引脚引用。
    fn nearest_net_ref(&self, net: &str, p: (f32, f32)) -> Option<String> {
        self.scene
            .nets
            .get(net)?
            .iter()
            .filter_map(|r| self.pin_world_ref(r).map(|q| (r, (q.0 - p.0).hypot(q.1 - p.1))))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(r, _)| r.clone())
    }

    fn restore_route(&mut self, net: &str, before: Option<Vec<(f32, f32)>>) {
        match before {
            Some(p) => {
                self.scene.net_routes.insert(net.to_string(), p);
            }
            None => {
                self.scene.net_routes.remove(net);
            }
        }
    }

    /// 指针移动 → 更新预览。返回是否有拖拽在进行。
    pub(crate) fn drag_update(&mut self, s: (f32, f32)) -> bool {
        match self.drag_session.take() {
            Some(DragSession::Net(nd)) => {
                self.drag_session = Some(DragSession::Net(self.net_drag_update(nd, s)));
                true
            }
            Some(DragSession::Element(drag)) => {
                let drag = self.element_drag_update(drag, s);
                self.drag_session = Some(DragSession::Element(drag));
                true
            }
            Some(DragSession::Label(mut ld)) => {
                if ld.started || past_deadzone(s, ld.press) {
                    ld.started = true;
                    let w = self.s2w(s);
                    let segs: Vec<crate::render::label_layout::WSeg> =
                        self.segs_shared().iter().filter(|g| g.net == ld.net).map(|g| (g.a, g.b)).collect();
                    if let Some(p) = crate::render::label_layout::project_onto_segs(w, &segs) {
                        self.scene.net_label_pos.insert(ld.net.clone(), p);
                    }
                }
                self.drag_session = Some(DragSession::Label(ld));
                true
            }
            Some(DragSession::RemotePort(mut rp)) => {
                if rp.started || past_deadzone(s, rp.press) {
                    rp.started = true;
                    let dx = (s.0 - rp.press.0) / self.zoom;
                    let dy = (s.1 - rp.press.1) / self.zoom;
                    let nx = self.snap(rp.origin.0 + dx);
                    let ny = self.snap(rp.origin.1 + dy);
                    self.scene.net_port_pos.insert(rp.pin_ref.clone(), (nx, ny));
                    *self.seg_cache.borrow_mut() = None;
                }
                self.drag_session = Some(DragSession::RemotePort(rp));
                true
            }
            Some(DragSession::Text(mut td)) => {
                if td.started || past_deadzone(s, td.press) {
                    td.started = true;
                    let dx = (s.0 - td.press.0) / self.zoom;
                    let dy = (s.1 - td.press.1) / self.zoom;
                    let nx = self.snap(td.origin.0 + dx);
                    let ny = self.snap(td.origin.1 + dy);
                    if let Some(item) = self.scene.texts.get_mut(td.idx) {
                        item.x = nx;
                        item.y = ny;
                    }
                }
                self.drag_session = Some(DragSession::Text(td));
                true
            }
            Some(DragSession::Module(mut md)) => {
                match &mut md {
                    crate::app::types::ModuleDrag::Draw { cur_world, .. } => {
                        let w = self.s2w(s);
                        *cur_world = (self.snap(w.0), self.snap(w.1));
                    }
                    crate::app::types::ModuleDrag::Move { idx, press, origin, started, .. } => {
                        if *started || past_deadzone(s, *press) {
                            *started = true;
                            let dx = (s.0 - press.0) / self.zoom;
                            let dy = (s.1 - press.1) / self.zoom;
                            let nx = self.snap(origin.0 + dx);
                            let ny = self.snap(origin.1 + dy);
                            if let Some(m) = self.scene.modules.get_mut(*idx) {
                                m.x = nx;
                                m.y = ny;
                            }
                        }
                    }
                    crate::app::types::ModuleDrag::Resize { idx, press, origin_wh, started, .. } => {
                        if *started || past_deadzone(s, *press) {
                            *started = true;
                            let dx = (s.0 - press.0) / self.zoom;
                            let dy = (s.1 - press.1) / self.zoom;
                            let nw = self.snap((origin_wh.0 + dx).max(120.0));
                            let nh = self.snap((origin_wh.1 + dy).max(80.0));
                            if let Some(m) = self.scene.modules.get_mut(*idx) {
                                m.w = nw;
                                m.h = nh;
                            }
                        }
                    }
                }
                self.drag_session = Some(DragSession::Module(md));
                true
            }
            None => false,
        }
    }

    /// `DragSession::Net` 分支的预览更新（原 `drag_update` 的 net_drag 处理逻辑，行为不变）。
    fn net_drag_update(&mut self, mut nd: NetDrag, s: (f32, f32)) -> NetDrag {
        if !nd.started && past_deadzone(s, nd.press) {
            nd.started = true;
            if self.drag_frozen_segs.is_none() {
                let mut affected = std::collections::HashSet::new();
                affected.insert(nd.net.clone());
                for (k, ..) in &nd.shove0.routes {
                    affected.insert(k.clone());
                }
                for (k, ..) in &nd.shove0.trunks {
                    affected.insert(k.clone());
                }
                let frozen: Vec<crate::model::routing::Seg> = self
                    .segs_shared()
                    .iter()
                    .filter(|seg| !affected.contains(&seg.net))
                    .cloned()
                    .collect();
                self.drag_frozen_segs = Some((affected, frozen));
            }
        }
        if nd.started && nd.multi {
            // 多端网：按在主干上 → 只改主干坐标；按在分支上 → 几何不变
            if let Some(t0) = nd.trunk0 {
                let (pw, w) = (self.s2w(nd.press), self.s2w(s));
                let coord = self.preview_trunk(&nd.net, t0, pw, w);
                // 主干新线段作为被拖线推开邻居（两端网级联 + 其它主干单波），以快照为基准幂等
                let seg = self.trunk_segment(&nd.net);
                if seg.len() >= 2 {
                    self.selected_seg = Some((nd.net.clone(), seg[0], seg[1]));
                }
                let pushed = self.apply_shove(&nd.shove0, &seg);
                self.dirty = true;
                self.status = if pushed > 0 {
                    format!("移动主干 {} → {coord:.0}，推开 {pushed} 条相邻走线", nd.net)
                } else {
                    format!("移动主干 {} → {coord:.0}", nd.net)
                };
            } else {
                self.status = format!("多端网 {}：拖动主干改变走线（分支随主干）", nd.net);
            }
            nd.last = s;
            return nd;
        }
        if nd.started {
            let (grid, pw, w) = (self.grid(), self.s2w(nd.press), self.s2w(s));
            let origin: Vec<Point> = nd.origin.iter().map(|p| Point::new(p.0, p.1)).collect();
            // 死区已在屏幕空间判定，这里 deadzone=0：基于按下时原始折线 + 相对位移
            let mut rd = RouteDrag::new(origin, engine_grab(nd.grab), Point::new(pw.0, pw.1), 0.0);
            let route: Vec<(f32, f32)> = rd.update(Point::new(w.0, w.1), grid).iter().map(|p| (p.x, p.y)).collect();
            nd.points = route.clone();
            self.sync_selected_seg(&nd.net, &route, nd.grab, w);
            self.scene.net_routes.insert(nd.net.clone(), route);
            let pushed = self.apply_shove(&nd.shove0, &nd.points);
            self.dirty = true;
            self.status = if pushed > 0 {
                format!("移动连线 {} → ({:.0}, {:.0})，推开 {pushed} 条相邻走线", nd.net, w.0, w.1)
            } else {
                format!("移动连线 {} → ({:.0}, {:.0})", nd.net, w.0, w.1)
            };
        }
        nd.last = s;
        nd
    }

    /// 拖线预览时让 `selected_seg` 同步跟随当前被拖动的线段，避免高亮条滞留在旧位置。
    fn sync_selected_seg(
        &mut self,
        net: &str,
        route: &[(f32, f32)],
        grab: crate::app::types::WireGrab,
        cursor: (f32, f32),
    ) {
        let horizontal_pref = match grab {
            crate::app::types::WireGrab::Segment { horizontal, .. } => Some(horizontal),
            crate::app::types::WireGrab::Corner { .. } => None,
            _ => {
                self.selected_seg = None;
                return;
            }
        };
        let mut best_pref: Option<(f32, (f32, f32), (f32, f32))> = None;
        let mut best_any: Option<(f32, (f32, f32), (f32, f32))> = None;
        for w in route.windows(2) {
            let (a, b) = (w[0], w[1]);
            if (a.0 - b.0).abs() < 0.5 && (a.1 - b.1).abs() < 0.5 {
                continue;
            }
            let d = crate::model::routing::dist_to_segment(cursor, a, b);
            if best_any.map(|x| d < x.0).unwrap_or(true) {
                best_any = Some((d, a, b));
            }
            if let Some(want_h) = horizontal_pref {
                let is_h = (a.1 - b.1).abs() < 0.5;
                if is_h == want_h && best_pref.map(|x| d < x.0).unwrap_or(true) {
                    best_pref = Some((d, a, b));
                }
            }
        }
        if let Some((_, a, b)) = best_pref.or(best_any) {
            self.selected_seg = Some((net.to_string(), a, b));
        }
    }

    /// `DragSession::Element` 分支的预览更新（原 `drag_update` 的 drag 处理逻辑，行为不变）。
    /// 返回更新后的 `drag`：调用方负责写回 `self.drag_session`（取值传递，避免借用冲突）。
    fn element_drag_update(&mut self, mut drag: Drag, s: (f32, f32)) -> Drag {
        let (grid, w, zoom) = (self.grid(), self.s2w(s), self.zoom);
        let (dx, dy) = (s.0 - drag.last.0, s.1 - drag.last.1);
        if !drag.moved && past_deadzone(s, drag.press) {
            drag.moved = true;
            if drag.kind == DragKind::Move && self.drag_frozen_segs.is_none() {
                let moved_ids: std::collections::HashSet<&str> = drag
                    .origin
                    .iter()
                    .filter_map(|(i, _)| self.scene.elements.get(*i).map(|e| e.id.as_str()))
                    .collect();
                let mut affected = std::collections::HashSet::new();
                for (net, refs) in &self.scene.nets {
                    if refs.iter().any(|r| r.split('.').next().map(|id| moved_ids.contains(id)).unwrap_or(false)) {
                        affected.insert(net.clone());
                    }
                }
                let frozen: Vec<crate::model::routing::Seg> = self
                    .segs_shared()
                    .iter()
                    .filter(|seg| !affected.contains(&seg.net))
                    .cloned()
                    .collect();
                self.drag_frozen_segs = Some((affected, frozen));
            }
        }
        let mut follow = false;
        let mut wire_pin = None;
        match drag.kind {
            DragKind::Wire if drag.moved => {
                // 越过死区才出预览：点一下引脚只选中元件
                wire_pin = drag.pin.clone();
            }
            DragKind::Move if drag.moved => {
                // 相对按下点位移（不把元件吸到光标格，避免第一像素跳格）
                let delta = (w.0 - drag.grab.0, w.1 - drag.grab.1);
                for (idx, (x0, y0)) in &drag.origin {
                    if let Some(el) = self.scene.elements.get_mut(*idx) {
                        el.x = ((x0 + delta.0) / grid).round() * grid;
                        el.y = ((y0 + delta.1) / grid).round() * grid;
                    }
                }
                self.dirty = true;
                follow = !drag.routes0.is_empty();
            }
            DragKind::Pan => {
                self.cam.0 -= dx / zoom;
                self.cam.1 -= dy / zoom;
            }
            _ => {}
        }
        drag.last = s;
        if let Some(p) = wire_pin {
            let id = self.scene.elements.get(p.0).map(|e| e.id.clone()).unwrap_or_default();
            self.status = format!("从 {id}·{} 拉线：松在目标引脚上连接（Esc 取消）", p.1);
            self.wire_from = Some(p);
        }
        if follow {
            // 手动走线跟随引脚：以按下时快照为基准重锚（幂等，不累积误差）
            let snap = std::mem::take(&mut drag.routes0);
            self.reanchor_routes(&snap);
            drag.routes0 = snap;
        }
        drag
    }

    /// 释放 → 提交。返回是否有拖拽被处理。
    pub(crate) fn drag_commit(&mut self, s: (f32, f32), cx: &mut Context<Self>) -> bool {
        self.drag_frozen_segs = None;
        *self.seg_cache.borrow_mut() = None;
        match self.drag_session.take() {
            Some(DragSession::Net(nd)) => {
                self.commit_net_drag(nd, cx);
                true
            }
            Some(DragSession::Element(drag)) => {
                self.commit_element_drag(drag, s, cx);
                true
            }
            Some(DragSession::Label(ld)) => {
                if ld.started {
                    let after = self.scene.net_label_pos.get(&ld.net).copied();
                    if after != ld.before {
                        self.push_undo(UndoCmd::LabelPos { net: ld.net.clone(), before: ld.before, after });
                        self.dirty = true;
                        cx.emit(EditorEvent::SceneEdited);
                    }
                }
                cx.notify();
                true
            }
            Some(DragSession::RemotePort(rp)) => {
                if rp.started {
                    let after = self.scene.net_port_pos.get(&rp.pin_ref).copied();
                    if after != rp.before {
                        self.dirty = true;
                        self.status = format!("已移动远程标签 {}", rp.net);
                        cx.emit(EditorEvent::SceneEdited);
                    }
                }
                cx.notify();
                true
            }
            Some(DragSession::Text(td)) => {
                if td.started {
                    let after = self.scene.texts.clone();
                    if after != td.before {
                        self.push_undo(UndoCmd::Texts { before: td.before, after });
                        self.dirty = true;
                        cx.emit(EditorEvent::SceneEdited);
                    }
                }
                cx.notify();
                true
            }
            Some(DragSession::Module(md)) => {
                match md {
                    crate::app::types::ModuleDrag::Draw { start_world, cur_world } => {
                        let x0 = start_world.0.min(cur_world.0);
                        let y0 = start_world.1.min(cur_world.1);
                        let w = (cur_world.0 - start_world.0).abs();
                        let h = (cur_world.1 - start_world.1).abs();
                        if w >= 60.0 && h >= 40.0 {
                            let idx = self.scene.modules.len();
                            self.scene.modules.push(crate::model::scene::ModuleBox {
                                title: format!("{}. MODULE {}", idx + 1, idx + 1),
                                subtitle: String::new(),
                                x: x0,
                                y: y0,
                                w,
                                h,
                                color: "#334155".into(),
                                dashed: false,
                            });
                            self.selected_module = Some(idx);
                            self.tool = Tool::Select;
                            self.dirty = true;
                            self.show_toast(self.t("已手绘模块框（双击或按 E 改名，拖右下角缩放）"), t::OK(), cx);
                            cx.emit(EditorEvent::SceneEdited);
                        }
                    }
                    crate::app::types::ModuleDrag::Move { started, .. }
                    | crate::app::types::ModuleDrag::Resize { started, .. } => {
                        if started {
                            self.dirty = true;
                            cx.emit(EditorEvent::SceneEdited);
                        }
                    }
                }
                cx.notify();
                true
            }
            None => false,
        }
    }

    /// `DragSession::Element` 分支的提交逻辑（原 `drag_commit` 的 drag 处理逻辑，行为不变）。
    fn commit_element_drag(&mut self, drag: Drag, s: (f32, f32), cx: &mut Context<Self>) {
        match drag.kind {
            DragKind::Move if drag.moved => {
                let idx: Vec<usize> = drag.origin.iter().map(|(i, _)| *i).collect();
                let from: Vec<(f32, f32)> = drag.origin.iter().map(|(_, p)| *p).collect();
                let to: Vec<(f32, f32)> =
                    idx.iter().filter_map(|i| self.scene.elements.get(*i).map(|e| (e.x, e.y))).collect();
                if to != from {
                    let follow = self.route_follow_cmds(&drag.routes0);
                    self.push_undo(group_move(UndoCmd::Move { idx, from, to }, follow));
                    cx.emit(EditorEvent::SceneEdited);
                } else {
                    // 拖回原位：走线也回到快照，不写撤销
                    self.restore_routes(&drag.routes0);
                }
            }
            DragKind::Rubber if drag.moved => {
                let cur = self.s2w(s);
                let crossing = cur.0 < drag.start_world.0; // 右→左 = 交叉选
                let (x0, x1) = (drag.start_world.0.min(cur.0), drag.start_world.0.max(cur.0));
                let (y0, y1) = (drag.start_world.1.min(cur.1), drag.start_world.1.max(cur.1));
                let scale = self.scene.sheet.scale();
                let mut sel = Vec::new();
                for (i, el) in self.scene.elements.iter().enumerate() {
                    let (a, b, c, d) = el.bbox(&self.lib.symbol_for(el), scale);
                    let hit = if crossing {
                        c >= x0 && a <= x1 && d >= y0 && b <= y1
                    } else {
                        a >= x0 && c <= x1 && b >= y0 && d <= y1
                    };
                    if hit {
                        sel.push(i);
                    }
                }
                self.selected = sel;
                self.status = if crossing { "交叉选择（右→左）".into() } else { "窗选（左→右）".into() };
                cx.emit(EditorEvent::SelectionChanged(self.selected.len()));
            }
            DragKind::Wire => {
                self.wire_from = None;
                if drag.moved {
                    if let Some(from) = drag.pin.clone() {
                        let release = self.s2w(s);
                        self.finish_pin_wire(from, release, cx);
                    }
                }
            }
            _ => {}
        }
    }

    fn commit_net_drag(&mut self, nd: NetDrag, cx: &mut Context<Self>) {
        if !nd.started {
            return; // 点击：几何零变化
        }
        if nd.multi {
            // 多端网：主干变化 + 被推开的邻居合成一步撤销；分支拖拽（空快照、无 trunk0）不产生任何记录
            let mut cmds: Vec<UndoCmd> = if nd.had_trunk {
                nd.trunk0.and_then(|t0| self.trunk_cmd(&nd.net, t0)).into_iter().collect()
            } else {
                let after = self.scene.net_trunks.get(&nd.net).copied();
                if after.is_some() {
                    vec![UndoCmd::Trunk { net: nd.net.clone(), before: None, after }]
                } else {
                    Vec::new()
                }
            };
            cmds.extend(self.shove_cmds(&nd.shove0));
            if !cmds.is_empty() {
                let cmd = if cmds.len() == 1 { cmds.pop().expect("len 1") } else { UndoCmd::Group(cmds) };
                self.push_undo(cmd);
                self.dirty = true;
                cx.emit(EditorEvent::SceneEdited);
            }
            return;
        }
        if let WireGrab::Endpoint { .. } = nd.grab {
            // 预览走线先回到快照；网表编辑命令自己负责走线与撤销
            self.restore_route(&nd.net, nd.before.clone());
            let release = self.s2w(nd.last);
            let new_ref = self.pin_at(release, 14.0).map(|(ei, pin, _)| format!("{}.{}", self.scene.elements[ei].id, pin));
            let Some(old) = nd.end_ref.clone() else { return };
            match new_ref {
                Some(n) if n == old => self.status = "端点回到原引脚：无变化".into(),
                Some(n) => self.reattach_pin_ref(&nd.net, &old, &n, cx),
                None => self.detach_pin_ref(&nd.net, &old, cx),
            }
            return;
        }
        let after = self.scene.net_routes.get(&nd.net).cloned();
        let mut cmds = Vec::new();
        if nd.before != after {
            cmds.push(UndoCmd::Route { net: nd.net.clone(), before: nd.before, after });
        }
        // 被推开的邻居与被拖网合成一步撤销
        cmds.extend(self.shove_cmds(&nd.shove0));
        if !cmds.is_empty() {
            let cmd = if cmds.len() == 1 { cmds.pop().expect("len 1") } else { UndoCmd::Group(cmds) };
            self.push_undo(cmd);
            self.dirty = true;
            cx.emit(EditorEvent::SceneEdited);
        }
    }

    /// Esc：取消进行中的拖拽并恢复按下时快照（不写撤销）。返回是否有拖拽被取消。
    pub(crate) fn cancel_drag(&mut self) -> bool {
        self.drag_frozen_segs = None;
        *self.seg_cache.borrow_mut() = None;
        match self.drag_session.take() {
            Some(DragSession::Net(nd)) => {
                if nd.started {
                    if let Some(t0) = nd.trunk0 {
                        if nd.had_trunk {
                            self.restore_trunk(&nd.net, t0);
                        } else {
                            self.scene.net_trunks.remove(&nd.net);
                        }
                    }
                    self.restore_shove(&nd.shove0);
                    self.restore_route(&nd.net, nd.before);
                    self.selected_seg = None;
                }
                true
            }
            Some(DragSession::Element(d)) => {
                if d.kind == DragKind::Wire {
                    self.wire_from = None; // 拉线预览只是预览态，网表未改
                }
                if d.kind == DragKind::Move && d.moved {
                    for (i, (x, y)) in &d.origin {
                        if let Some(el) = self.scene.elements.get_mut(*i) {
                            el.x = *x;
                            el.y = *y;
                        }
                    }
                    self.restore_routes(&d.routes0);
                }
                true
            }
            Some(DragSession::Label(ld)) => {
                match ld.before {
                    Some(p) => {
                        self.scene.net_label_pos.insert(ld.net.clone(), p);
                    }
                    None => {
                        self.scene.net_label_pos.remove(&ld.net);
                    }
                }
                true
            }
            Some(DragSession::RemotePort(rp)) => {
                match rp.before {
                    Some(p) => {
                        self.scene.net_port_pos.insert(rp.pin_ref, p);
                    }
                    None => {
                        self.scene.net_port_pos.remove(&rp.pin_ref);
                    }
                }
                true
            }
            Some(DragSession::Text(td)) => {
                self.scene.texts = td.before;
                true
            }
            Some(DragSession::Module(md)) => {
                match md {
                    crate::app::types::ModuleDrag::Draw { .. } => {}
                    crate::app::types::ModuleDrag::Move { before, .. }
                    | crate::app::types::ModuleDrag::Resize { before, .. } => {
                        self.scene.modules = before;
                    }
                }
                true
            }
            None => false,
        }
    }

    /// 方向键微调选中元件（可撤销；相连手动走线随之重锚，一步撤销）。
    pub(crate) fn nudge_selected(&mut self, dx: f32, dy: f32, cx: &mut Context<Self>) {
        let idx: Vec<usize> = self.selected.iter().copied().filter(|i| *i < self.scene.elements.len()).collect();
        if idx.is_empty() || (dx == 0.0 && dy == 0.0) {
            return;
        }
        let from: Vec<(f32, f32)> = idx.iter().map(|i| (self.scene.elements[*i].x, self.scene.elements[*i].y)).collect();
        let to: Vec<(f32, f32)> = from.iter().map(|p| (p.0 + dx, p.1 + dy)).collect();
        let snap = self.routes_touching(&idx);
        for (k, i) in idx.iter().enumerate() {
            self.scene.elements[*i].x = to[k].0;
            self.scene.elements[*i].y = to[k].1;
        }
        self.reanchor_routes(&snap);
        let follow = self.route_follow_cmds(&snap);
        self.push_undo(group_move(UndoCmd::Move { idx, from, to }, follow));
        self.dirty = true;
        cx.emit(EditorEvent::SceneEdited);
        cx.notify();
    }
}
