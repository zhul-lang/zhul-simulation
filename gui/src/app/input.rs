//! 鼠标/键盘输入：指针事件 → 编辑命令。

use crate::app::events::EditorEvent;
use crate::app::types::{Drag, DragKind, DragSession, Tool};
use crate::prelude::*;

impl Editor {
    pub(crate) fn on_down(&mut self, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.ui.focus, cx);
        if self.editing_field.is_some() {
            self.commit_field_edit(cx);
        }
        if self.uart_cmd_editing.is_some() {
            self.commit_uart_cmd_edit(false, cx);
        }
        if self.renaming_net.is_some() {
            self.apply_rename(window, cx);
        }
        self.ui.menu = None;
        self.examples_open = false;
        self.export_open = false;
        self.context_menu = None;
        let s = (f32::from(ev.position.x), f32::from(ev.position.y));
        if s.0 < t::canvas_x() || s.1 < t::canvas_y() {
            return;
        }
        let w = self.s2w(s);
        let shift = ev.modifiers.shift;
        let wire_selected = self
            .net_at_world(w, 5.0)
            .map(|n| self.selected_nets == vec![n])
            .unwrap_or(false);
        let mods = crate::app::interaction::InputMods {
            alt: ev.modifiers.alt,
            shift,
            double_click: ev.click_count >= 2,
            wire_selected,
        };
        // 空格 + 左键 = 临时平移（与工具无关）
        if self.space_held {
            self.drag_session = Some(DragSession::Element(Drag::new(DragKind::Pan, s, w)));
            return;
        }
        // 工具动作（放置/连线/平移）先处理；选择工具走命中状态机
        match self.tool {
            Tool::Place => {
                let dir = self.lib.packages.first().map(|p| p.dir.clone()).unwrap_or_default();
                self.add_package(&dir, w, cx);
                self.tool = Tool::Select;
                cx.notify();
                return;
            }
            Tool::Wire => {
                match self.pin_at(w, 14.0) {
                    Some((ei, pin, pos)) => match self.wire_from.clone() {
                        None => {
                            self.status = format!("连线起点 {}·{pin}，再点目标引脚", self.scene.elements[ei].id);
                            self.wire_from = Some((ei, pin, pos));
                        }
                        Some((si, sp, _spos)) => {
                            if si != ei {
                                self.connect((si, sp), (ei, pin.clone()), cx);
                                // 连续布线：把刚连上的目标引脚作为下一段起点（Esc 结束）
                                self.wire_from = Some((ei, pin.clone(), pos));
                                self.status = format!(
                                    "已连到 {}·{pin}；继续点下一引脚（Esc 结束）",
                                    self.scene.elements[ei].id
                                );
                            } else {
                                self.status = "同一元件内两引脚相连：暂不支持（请跨元件连线）".into();
                                self.wire_from = None;
                            }
                        }
                    },
                    None => {
                        self.wire_from = None;
                        self.status = "连线已取消（点引脚开始）".into();
                    }
                }
                cx.notify();
                return;
            }
            Tool::Pan => {
                self.drag_session = Some(DragSession::Element(Drag::new(DragKind::Pan, s, w)));
                cx.notify();
                return;
            }
            Tool::ModuleBox => {
                let sw = (self.snap(w.0), self.snap(w.1));
                self.drag_session = Some(DragSession::Module(crate::app::types::ModuleDrag::Draw {
                    start_world: sw,
                    cur_world: sw,
                }));
                cx.notify();
                return;
            }
            Tool::NetLabel => {
                if let Some((ei, pin, _pos)) = self.pin_at(w, 16.0) {
                    let pin_ref = format!("{}.{}", self.scene.elements[ei].id, pin);
                    // 查找该引脚是否已归属某网络；若未连接则新建独立标签网并自动进入无痕命名（输入同名即无线并网）
                    let existing_net = self
                        .scene
                        .nets
                        .iter()
                        .find(|(_, refs)| refs.iter().any(|r| r == &pin_ref))
                        .map(|(n, _)| n.clone());
                    let net = if let Some(n) = existing_net {
                        self.scene.label_nets.insert(n.clone());
                        n
                    } else {
                        let before = self.wiring();
                        // 自动递增标号建议（如上次输入 D0 → 本次自动建议 D1，ROW3 → ROW4）
                        let auto_inc = self.last_net_label.as_deref().and_then(|prev| {
                            let trim_idx = prev.trim_end_matches(|c: char| c.is_ascii_digit()).len();
                            if trim_idx < prev.len() {
                                let prefix = &prev[..trim_idx];
                                let num: usize = prev[trim_idx..].parse().ok()?;
                                Some(format!("{prefix}{}", num + 1))
                            } else {
                                None
                            }
                        });
                        let new_name = if let Some(cand) = auto_inc.filter(|c| !self.scene.nets.contains_key(c)) {
                            cand
                        } else {
                            let mut k = 1usize;
                            loop {
                                let cand = format!("LBL_{k}");
                                if !self.scene.nets.contains_key(&cand) {
                                    break cand;
                                }
                                k += 1;
                            }
                        };
                        self.scene.nets.insert(new_name.clone(), vec![pin_ref.clone()]);
                        self.scene.label_nets.insert(new_name.clone());
                        self.commit_wiring(before, cx);
                        new_name
                    };
                    self.selected_nets = vec![net.clone()];
                    self.dirty = true;
                    self.begin_field_edit(crate::app::editor::EditField::NetName(net.clone()), net, window, cx);
                } else {
                    self.status = self.t("请点击元件引脚放置无线标签（Esc 退出）");
                }
                cx.notify();
                return;
            }
            Tool::Select => {}
        }

        // 双击子图：进入层级图纸
        if ev.click_count >= 2 {
            if let Some(i) = self.sheet_at(w) {
                self.open_sheet(i, cx);
                return;
            }
        }
        // 独立文本元素命中：点击选中并可拖拽，双击直接进入文本编辑
        if let Some(ti) = self.text_at(w) {
            self.selected.clear();
            self.selected_nets.clear();
            self.selected_seg = None;
            self.selected_bus = None;
            self.selected_text = Some(ti);
            if ev.click_count >= 2 {
                let txt = self.scene.texts[ti].text.clone();
                self.begin_field_edit(crate::app::editor::EditField::TextContent(ti), txt, window, cx);
            } else {
                let item = &self.scene.texts[ti];
                self.drag_session = Some(DragSession::Text(crate::app::types::TextDrag {
                    idx: ti,
                    press: s,
                    origin: (item.x, item.y),
                    before: self.scene.texts.clone(),
                    started: false,
                }));
                cx.notify();
            }
            return;
        }
        self.selected_text = None;
        // 模块分区框手柄/标题条/边框命中（仅框边，绝不抢框内元件）：支持拖移、拖右下角缩放、双击就地改名
        if let Some((mi, is_resize)) = self.module_hit_at(w) {
            let m = &self.scene.modules[mi];
            let inside_part = self.hit(w).is_some() || self.pin_at(w, 10.0).is_some();
            if is_resize || !inside_part {
                self.selected.clear();
                self.selected_nets.clear();
                self.selected_seg = None;
                self.selected_bus = None;
                self.selected_module = Some(mi);
                if !is_resize && ev.click_count >= 2 {
                    let init = m.title.clone();
                    self.begin_field_edit(crate::app::editor::EditField::ModuleTitle(mi), init, window, cx);
                } else if is_resize {
                    self.drag_session = Some(DragSession::Module(crate::app::types::ModuleDrag::Resize {
                        idx: mi,
                        press: s,
                        origin_wh: (m.w, m.h),
                        before: self.scene.modules.clone(),
                        started: false,
                    }));
                } else {
                    self.drag_session = Some(DragSession::Module(crate::app::types::ModuleDrag::Move {
                        idx: mi,
                        press: s,
                        origin: (m.x, m.y),
                        before: self.scene.modules.clone(),
                        started: false,
                    }));
                }
                cx.notify();
                return;
            }
        }
        self.selected_module = None;
        // 候选命中 → 统一优先级（手柄 > 标签 > 引脚 > 线 > 元件 > 空白）
        let mut pin = self.pin_ref_at(w, 12.0);
        if !mods.alt {
            pin = None; // 非 Alt 时，引脚不抢元件本体
        }
        let pin_start = if mods.alt { None } else { self.pin_at(w, crate::app::pin_wire::PIN_START_TOL_PX) };
        let pin_start_nets = pin_start.as_ref().map(|p| self.nets_of_pin(p.0, &p.1)).unwrap_or_default();
        let candidates = crate::app::interaction::HitCandidates {
            handle: self.handle_at(w),
            label: self.net_label_at(w),
            pin,
            // 非 Alt：按在引脚端点上 = 拉线起点（半径小于元件本体，元件仍可抓）
            pin_start,
            pin_start_nets,
            wire: self.net_at_world(w, if mods.alt { 9.0 } else { 5.0 }),
            element: self.hit(w),
            bus: self.bus_at(w, 6.0),
        };
        let hit = crate::app::interaction::resolve(candidates);
        let intent = crate::app::interaction::classify(Tool::Select, hit, mods);
        match intent {
            crate::app::interaction::Intent::DetachPin { net, pin_ref } => {
                self.detach_pin_ref(&net, &pin_ref, cx);
            }
            crate::app::interaction::Intent::RenameNet(net) => {
                self.renaming_net = Some(net.clone());
                self.rename_buffer = net.clone();
                self.selected_nets = vec![net.clone()];
                self.rename_anchor = self.overlay_label_position(&net);
                self.status = "重命名连线：输入新网名，回车确认".into();
                cx.notify();
            }
            crate::app::interaction::Intent::DragWire { net, grab } => {
                match grab {
                    Some(g) => self.begin_net_drag_grab(net, g, s, w, cx),
                    None => self.start_net_drag(net, s, w, shift, cx),
                }
                cx.emit(EditorEvent::SelectionChanged(self.selected_nets.len()));
                cx.notify();
            }
            crate::app::interaction::Intent::DragLabel(net) => {
                self.selected.clear();
                self.selected_seg = None;
                self.selected_bus = None;
                self.selected_nets = vec![net.clone()];
                self.drag_session = Some(DragSession::Label(crate::app::types::LabelDrag {
                    net: net.clone(),
                    press: s,
                    before: self.scene.net_label_pos.get(&net).copied(),
                    started: false,
                }));
                self.status = format!("选中连线 {net}（拖动网名可沿导线滑动）");
                cx.emit(EditorEvent::SelectionChanged(self.selected_nets.len()));
                cx.notify();
            }
            crate::app::interaction::Intent::StartWire { elem, pin, pos } => {
                self.begin_pin_wire((elem, pin, pos), s, w, cx);
                cx.notify();
            }
            crate::app::interaction::Intent::Pin { .. } => {
                // 选择工具点引脚：按元件本体处理（下面走 Element/Rubber）
            }
            crate::app::interaction::Intent::Bus(i) => {
                self.selected.clear();
                self.selected_nets.clear();
            self.selected_seg = None;
                self.selected_bus = Some(i);
                self.status = format!(
                    "选中总线 {}（Delete 删除）",
                    self.scene.buses.get(i).map(|b| b.name.clone()).unwrap_or_default()
                );
                cx.notify();
            }
            crate::app::interaction::Intent::Element(i) => {
                self.select_element_at(i, s, w, shift, cx);
                cx.notify();
            }
            crate::app::interaction::Intent::RubberBand => {
                if let Some(i) = self.hit(w) {
                    self.select_element_at(i, s, w, shift, cx);
                    cx.notify();
                    return;
                }
                if !shift {
                    self.selected.clear();
                    self.selected_nets.clear();
            self.selected_seg = None;
                }
                self.drag_session = Some(DragSession::Element(Drag::new(DragKind::Rubber, s, w)));
                cx.notify();
            }
        }
    }

    /// 选中元件并准备拖动（多点选/Shift 加减选）。
    fn select_element_at(&mut self, i: usize, s: (f32, f32), w: (f32, f32), shift: bool, cx: &mut Context<Self>) {
        if shift {
            if let Some(pos) = self.selected.iter().position(|x| *x == i) {
                self.selected.remove(pos);
            } else {
                self.selected.push(i);
            }
        } else if !self.selected.contains(&i) {
            self.selected = vec![i];
        }
        self.selected_nets.clear();
        let origin: Vec<(usize, (f32, f32))> = self
            .selected
            .iter()
            .filter_map(|k| self.scene.elements.get(*k).map(|e| (*k, (e.x, e.y))))
            .collect();
        let moving: Vec<usize> = origin.iter().map(|(k, _)| *k).collect();
        let routes0 = self.routes_touching(&moving);
        self.drag_session = Some(DragSession::Element(Drag {
            kind: DragKind::Move,
            last: s,
            press: s,
            grab: w,
            origin,
            start_world: w,
            moved: false,
            routes0,
            pin: None,
        }));
        cx.emit(EditorEvent::SelectionChanged(self.selected.len()));
    }

    /// 从可见手柄（拐点/段中点/端点）开始拖线。
    pub(crate) fn begin_net_drag_grab(
        &mut self,
        net: String,
        grab: crate::app::types::WireGrab,
        s: (f32, f32),
        w: (f32, f32),
        cx: &mut Context<Self>,
    ) {
        let mut points = self.net_polyline(&net);
        if points.len() < 2 {
            points = vec![w, w];
        }
        self.selected.clear();
        self.selected_nets = vec![net.clone()];
        self.drag_session = Some(DragSession::Net(self.make_net_drag(net.clone(), grab, s, points)));
        self.status = format!("拖动连线 {net}（端点手柄可脱线/改接）");
        cx.notify();
    }

    /// 开始拖线：记录按下点/原始折线/抓取方式（点击有死区，不会一按就飞）。
    pub(crate) fn start_net_drag(&mut self, net: String, s: (f32, f32), w: (f32, f32), shift: bool, cx: &mut Context<Self>) {
        self.selected.clear();
        self.selected_seg = self
            .seg_at_world(w, 8.0 / self.zoom)
            .filter(|seg| seg.net == net)
            .map(|seg| (seg.net, seg.a, seg.b));
        self.selected_nets = if shift {
            if let Some(pos) = self.selected_nets.iter().position(|n| n == &net) {
                self.selected_nets.remove(pos);
            } else {
                self.selected_nets.push(net.clone());
            }
            self.selected_nets.clone()
        } else {
            vec![net.clone()]
        };
        let mut points = self.net_polyline(&net);
        if points.len() < 2 {
            points = vec![w, w];
        }
        // 抓线本体只会是拐点或段：端点（脱线/改接）只能经由可见端点手柄（handle_at）进入，
        // 避免按在线身靠近引脚处被误判为端点、松手即脱线。首/末段拖动由引擎钉住端点。
        let mut grab = None;
        for (i, p) in points.iter().enumerate() {
            if i == 0 || i + 1 == points.len() {
                continue;
            }
            if (p.0 - w.0).abs() <= 10.0 / self.zoom && (p.1 - w.1).abs() <= 10.0 / self.zoom {
                grab = Some(crate::app::types::WireGrab::Corner { idx: i });
                break;
            }
        }
        if grab.is_none() {
            let mut best: Option<(f32, usize, bool)> = None;
            for i in 0..points.len() - 1 {
                let d = crate::model::routing::dist_to_segment(w, points[i], points[i + 1]);
                if best.as_ref().map(|b| d < b.0).unwrap_or(true) {
                    let horizontal = (points[i].1 - points[i + 1].1).abs() < 0.5;
                    best = Some((d, i, horizontal));
                }
            }
            if let Some((_, idx, horizontal)) = best {
                grab = Some(crate::app::types::WireGrab::Segment { idx, horizontal });
            }
        }
        let Some(grab) = grab else { return };
        self.drag_session = Some(DragSession::Net(self.make_net_drag(net.clone(), grab, s, points)));
        self.status = format!("选中连线 {net}（拖动改走线：拖段/拖拐点，Delete 断开）");
        cx.notify();
    }

    pub(crate) fn on_move(&mut self, ev: &MouseMoveEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let s = (f32::from(ev.position.x), f32::from(ev.position.y));
        if s.0 >= t::canvas_x() && s.1 >= t::canvas_y() {
            let world = self.s2w(s);
            self.hover = Some(world);
            // 悬停引脚（连线/选择工具都显示吸附环）
            self.hover_pin = self.pin_at(world, 14.0).map(|(_, _, pos)| pos);
            // 悬停网（非拖拽时）
            if self.drag_session.is_none() {
                self.hover_net = self.net_at_world(world, 7.0);
            }
        }
        // 拖拽预览统一交给 app/drag.rs（屏幕像素死区 + 快照 + 相对位移）
        self.drag_update(s);
        cx.notify();
    }

    /// 键盘抬起（空格退出临时平移）。
    pub(crate) fn on_key_up(&mut self, ev: &gpui_kit::KeyUpEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if ev.keystroke.key == "space" {
            self.space_held = false;
            cx.notify();
        }
    }

    /// 右键：选中对象并打开上下文菜单（屏幕坐标）。
    pub(crate) fn on_right_down(&mut self, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.ui.focus, cx);
        let s = (f32::from(ev.position.x), f32::from(ev.position.y));
        if s.0 < t::canvas_x() || s.1 < t::canvas_y() {
            return;
        }
        let w = self.s2w(s);
        self.wire_from = None;
        match self.hit(w) {
            Some(i) => {
                self.selected = vec![i];
                self.selected_nets.clear();
            self.selected_seg = None;
            }
            None => {
                self.selected_nets = self.net_at_world(w, 7.0).map(|n| vec![n]).unwrap_or_default();
                self.selected_seg = self
                    .seg_at_world(w, 8.0 / self.zoom)
                    .map(|seg| (seg.net, seg.a, seg.b));
                self.selected.clear();
            }
        }
        self.context_menu = Some(s);
        cx.emit(EditorEvent::ContextMenu(s));
        cx.notify();
    }

    /// 中键拖拽 = 平移（不依赖工具选择，符合 CAD/EDA 习惯）。
    pub(crate) fn on_middle_down(&mut self, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.ui.focus, cx);
        // 单会话不变量：已有拖拽（元件/框选/拖线）进行中时不开新会话，避免覆盖其快照
        if self.drag_session.is_some() {
            return;
        }
        let s = (f32::from(ev.position.x), f32::from(ev.position.y));
        self.drag_session = Some(DragSession::Element(Drag::new(DragKind::Pan, s, self.s2w(s))));
        cx.notify();
    }

    pub(crate) fn on_middle_up(&mut self, ev: &MouseUpEvent, _window: &mut Window, cx: &mut Context<Self>) {
        // 只结束中键自己开的 Pan 会话，经统一提交路径；左键会话不受影响
        if self.drag_session.as_ref().and_then(DragSession::as_element).map(|d| d.kind == DragKind::Pan).unwrap_or(false) {
            let s = (f32::from(ev.position.x), f32::from(ev.position.y));
            self.drag_commit(s, cx);
            cx.notify();
        }
    }

    pub(crate) fn on_up(&mut self, _ev: &MouseUpEvent, _window: &mut Window, cx: &mut Context<Self>) {
        // 器件库拖放：在画布上松手即放置
        if let Some(dir) = self.lib_drag.take() {
            let s = (f32::from(_ev.position.x), f32::from(_ev.position.y));
            if s.0 >= t::canvas_x() && s.1 >= t::canvas_y() {
                let w = self.s2w(s);
                self.add_package(&dir, w, cx);
                self.tool = Tool::Select;
            } else {
                self.status = "已取消拖放".into();
            }
            cx.notify();
            return;
        }
        // 拖拽提交统一交给 app/drag.rs（一步一撤销；点击零变化）
        let s = (f32::from(_ev.position.x), f32::from(_ev.position.y));
        self.drag_commit(s, cx);
        cx.notify();
    }

    pub(crate) fn on_wheel(&mut self, ev: &ScrollEvent, _window: &mut Window, cx: &mut Context<Self>) {
        self.cancel_camera_anim();
        let dy = match ev.delta {
            ScrollDelta::Pixels(p) => f32::from(p.y),
            ScrollDelta::Lines(p) => p.y * 24.0,
        };
        let s = (f32::from(ev.position.x), f32::from(ev.position.y));
        let before = self.s2w(s);
        self.zoom = (self.zoom * (dy * 0.0015).exp()).clamp(0.2, 6.0);
        let after = self.s2w(s);
        self.cam.0 += before.0 - after.0;
        self.cam.1 += before.1 - after.1;
        cx.notify();
    }

    pub(crate) fn on_key(&mut self, ev: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let m = ev.keystroke.modifiers;
        let k = ev.keystroke.key.as_str();
        let cmd = m.platform || m.control;
        // 查找模式：自管输入缓冲
        if self.find_open {
            match k {
                "escape" => {
                    self.find_open = false;
                }
                "enter" => {
                    if let Some(m) = self.find_matches().first().cloned() {
                        self.goto_match(m.kind, cx);
                    }
                }
                "backspace" => {
                    self.find_buffer.pop();
                }
                _ if !cmd && k.chars().count() == 1 => {
                    if let Some(ch) = k.chars().next() {
                        self.find_buffer.push(ch);
                    }
                }
                _ => {}
            }
            cx.notify();
            return;
        }
        // UART1 命令内联输入模式（ASCII + 回车发送到 MCU UART0 RX FIFO）
        if self.uart_cmd_editing.is_some() {
            cx.stop_propagation();
            let push_undo = |ed: &mut Self| {
                if ed.edit_undo.last() != Some(&ed.edit_buffer) {
                    ed.edit_undo.push(ed.edit_buffer.clone());
                    if ed.edit_undo.len() > 64 {
                        ed.edit_undo.remove(0);
                    }
                }
                ed.edit_redo.clear();
            };
            if cmd {
                match k {
                    "a" => {
                        self.edit_select_all = true;
                        cx.notify();
                    }
                    "c" => {
                        cx.write_to_clipboard(gpui_kit::gpui::ClipboardItem::new_string(self.edit_buffer.clone()));
                    }
                    "x" => {
                        cx.write_to_clipboard(gpui_kit::gpui::ClipboardItem::new_string(self.edit_buffer.clone()));
                        push_undo(self);
                        self.edit_buffer.clear();
                        self.edit_select_all = false;
                        cx.notify();
                    }
                    "v" => {
                        if let Some(item) = cx.read_from_clipboard() {
                            if let Some(text) = item.text() {
                                let clean: String = text.chars().filter(|c| c.is_ascii() && !c.is_control()).collect();
                                if !clean.is_empty() {
                                    push_undo(self);
                                    if self.edit_select_all {
                                        self.edit_buffer.clear();
                                        self.edit_select_all = false;
                                    }
                                    self.edit_buffer.push_str(&clean);
                                    cx.notify();
                                }
                            }
                        }
                    }
                    "z" if m.shift => {
                        if let Some(next) = self.edit_redo.pop() {
                            self.edit_undo.push(std::mem::replace(&mut self.edit_buffer, next));
                            self.edit_select_all = false;
                            cx.notify();
                        }
                    }
                    "z" => {
                        if let Some(prev) = self.edit_undo.pop() {
                            self.edit_redo.push(std::mem::replace(&mut self.edit_buffer, prev));
                            self.edit_select_all = false;
                            cx.notify();
                        }
                    }
                    _ => {}
                }
                return;
            }
            match k {
                "enter" => self.commit_uart_cmd_edit(true, cx),
                "escape" => self.cancel_uart_cmd_edit(cx),
                "backspace" => {
                    push_undo(self);
                    if self.edit_select_all {
                        self.edit_buffer.clear();
                        self.edit_select_all = false;
                    } else {
                        self.edit_buffer.pop();
                    }
                    cx.notify();
                }
                _ => {
                    let typed = ev.keystroke.key_char.as_deref().unwrap_or(k);
                    if !typed.is_empty() && typed.chars().all(|c| c.is_ascii() && !c.is_control()) {
                        push_undo(self);
                        if self.edit_select_all {
                            self.edit_buffer.clear();
                            self.edit_select_all = false;
                        }
                        self.edit_buffer.push_str(typed);
                        cx.notify();
                    }
                }
            }
            return;
        }
        // 无痕内联输入模式（数值 / 文本 / 网络名）：自管输入缓冲与文本快捷键（Cmd+Z/A/C/V/X），绝不透传给画布
        if let Some(ref field) = self.editing_field.clone() {
            cx.stop_propagation();
            let push_undo = |ed: &mut Self| {
                if ed.edit_undo.last() != Some(&ed.edit_buffer) {
                    ed.edit_undo.push(ed.edit_buffer.clone());
                    if ed.edit_undo.len() > 64 {
                        ed.edit_undo.remove(0);
                    }
                }
                ed.edit_redo.clear();
            };
            if cmd {
                match k {
                    "a" => {
                        self.edit_select_all = true;
                        self.reset_cursor_blink(cx);
                        cx.notify();
                    }
                    "c" => {
                        cx.write_to_clipboard(gpui_kit::gpui::ClipboardItem::new_string(self.edit_buffer.clone()));
                    }
                    "x" => {
                        cx.write_to_clipboard(gpui_kit::gpui::ClipboardItem::new_string(self.edit_buffer.clone()));
                        push_undo(self);
                        self.edit_buffer.clear();
                        self.edit_select_all = false;
                        self.reset_cursor_blink(cx);
                        cx.notify();
                    }
                    "v" => {
                        if let Some(item) = cx.read_from_clipboard() {
                            if let Some(text) = item.text() {
                                let clean: String = text.chars().filter(|c| !c.is_control()).collect();
                                if !clean.is_empty() {
                                    push_undo(self);
                                    if self.edit_select_all {
                                        self.edit_buffer.clear();
                                        self.edit_select_all = false;
                                    }
                                    self.edit_buffer.push_str(&clean);
                                    self.reset_cursor_blink(cx);
                                    cx.notify();
                                }
                            }
                        }
                    }
                    "z" if m.shift => {
                        if let Some(next) = self.edit_redo.pop() {
                            self.edit_undo.push(std::mem::replace(&mut self.edit_buffer, next));
                            self.edit_select_all = false;
                            self.reset_cursor_blink(cx);
                            cx.notify();
                        }
                    }
                    "z" => {
                        if let Some(prev) = self.edit_undo.pop() {
                            self.edit_redo.push(std::mem::replace(&mut self.edit_buffer, prev));
                            self.edit_select_all = false;
                            self.reset_cursor_blink(cx);
                            cx.notify();
                        }
                    }
                    _ => {}
                }
                return;
            }
            match k {
                "enter" => self.commit_field_edit(cx),
                "escape" => self.cancel_field_edit(cx),
                "backspace" => {
                    push_undo(self);
                    if self.edit_select_all {
                        self.edit_buffer.clear();
                        self.edit_select_all = false;
                    } else {
                        self.edit_buffer.pop();
                    }
                    self.reset_cursor_blink(cx);
                    cx.notify();
                }
                _ => {
                    let typed = ev.keystroke.key_char.as_deref().unwrap_or(k);
                    let accept = match field {
                        crate::app::editor::EditField::TextContent(_)
                        | crate::app::editor::EditField::ModuleTitle(_)
                        | crate::app::editor::EditField::WifiUrl
                        | crate::app::editor::EditField::ElemFootprint(_)
                        | crate::app::editor::EditField::ElemLcsc(_) => {
                            !typed.is_empty() && typed.chars().all(|c| !c.is_control())
                        }
                        crate::app::editor::EditField::NetName(_) => {
                            !typed.is_empty()
                                && typed.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '+' | '.' | '/'))
                        }
                        _ => {
                            typed.chars().count() == 1
                                && typed.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+' | 'µ' | 'μ'))
                        }
                    };
                    if accept {
                        push_undo(self);
                        if self.edit_select_all {
                            self.edit_buffer.clear();
                            self.edit_select_all = false;
                        }
                        self.edit_buffer.push_str(typed);
                        self.reset_cursor_blink(cx);
                        cx.notify();
                    }
                }
            }
            return;
        }
        // 重命名模式：自管输入缓冲（不吃全局快捷键）
        if self.renaming_net.is_some() {
            match k {
                "enter" => self.apply_rename(_window, cx),
                "escape" => self.cancel_rename(_window, cx),
                "backspace" => self.rename_backspace(cx),
                _ if !cmd && k.chars().count() == 1 => {
                    if let Some(ch) = k.chars().next() {
                        self.rename_append(ch, cx);
                    }
                }
                _ => {}
            }
            return;
        }
        // 焦点不在画布（例如左侧器件库搜索输入框）时，所有按键（含 Cmd+Z/A/C/V/X）归输入框处理，画布绝不抢占
        if let Some(focused) = _window.focused(cx) {
            if focused != self.ui.focus {
                return;
            }
        }
        if k == "space" {
            self.space_held = true;
            return;
        }
        if cmd && k == "s" {
            self.save(cx);
        } else if cmd && k == "o" {
            self.pick_scene_file(cx);
        } else if cmd && k == "z" && m.shift {
            if matches!(self.view_mode, crate::app::editor::WorkspaceMode::Pcb | crate::app::editor::WorkspaceMode::View3D) {
                self.pcb_redo(cx);
            } else {
                self.redo(cx);
            }
        } else if cmd && k == "z" {
            if matches!(self.view_mode, crate::app::editor::WorkspaceMode::Pcb | crate::app::editor::WorkspaceMode::View3D) {
                self.pcb_undo(cx);
            } else {
                self.undo(cx);
            }
        } else if cmd && k == "a" {
            self.select_all(cx);
        } else if cmd && k == "c" {
            self.copy_selected_json(cx);
        } else if cmd && k == "v" {
            self.paste_clipboard(cx);
        } else if cmd && k == "b" {
            self.toggle_library(cx);
        } else if cmd && k == "i" {
            self.toggle_inspector(cx);
        } else if cmd && k == "j" {
            self.toggle_waves(cx);
        } else if cmd && k == "1" {
            self.set_view_mode(crate::app::editor::WorkspaceMode::Schematic, cx);
        } else if cmd && k == "2" {
            self.set_view_mode(crate::app::editor::WorkspaceMode::Simulation, cx);
        } else if cmd && k == "3" {
            self.set_view_mode(crate::app::editor::WorkspaceMode::Pcb, cx);
        } else if cmd && k == "4" {
            self.set_view_mode(crate::app::editor::WorkspaceMode::View3D, cx);
        } else if self.view_mode == crate::app::editor::WorkspaceMode::Pcb {
            // PCB 2D 专属完整快捷键（缩放/居中/旋转/翻面/手动走线/打过孔换层/选层/删走线/方向键微调/栅格/Esc）
            if (cmd && k == "0") || (k == "0" && !cmd) {
                self.pcb_fit_view(cx);
            } else if k == "=" || k == "+" {
                self.pcb.zoom = (self.pcb.zoom * 1.25).clamp(1.2, 24.0);
                cx.notify();
            } else if k == "-" {
                self.pcb.zoom = (self.pcb.zoom / 1.25).clamp(1.2, 24.0);
                cx.notify();
            } else if k == "r" && !cmd {
                self.pcb_rotate_selected(cx);
            } else if k == "f" && m.shift && !cmd {
                self.pcb_toggle_flip_view(cx);
            } else if k == "s" && m.shift && !cmd {
                self.pcb_toggle_solo_layer(cx);
            } else if k == "e" && !cmd {
                self.pcb_toggle_outline_edit(cx);
            } else if k == "k" && !cmd {
                self.pcb_toggle_cutout_draw(cx);
            } else if k == "f" && !cmd {
                if self.pcb.selected_fp.is_some() {
                    self.pcb_flip_selected(cx);
                } else {
                    self.pcb_fit_view(cx);
                }
            } else if k == "w" && m.shift && !cmd {
                self.pcb.route_45 = !self.pcb.route_45;
                let msg = if self.pcb.route_45 {
                    self.t("PCB 走线模式：45° 斜角")
                } else {
                    self.t("PCB 走线模式：自由直连")
                };
                self.show_toast(msg, t::ACCENT(), cx);
                cx.notify();
            } else if (k == "w" || k == "x") && !cmd {
                self.pcb_toggle_route_mode(cx);
            } else if k == "t" && !cmd {
                self.pcb_add_silk_text(cx);
            } else if k == "v" && !cmd {
                self.pcb_drop_via_and_flip_layer(cx);
            } else if k == "g" && !cmd {
                self.pcb_cycle_grid(cx);
            } else if k == "m" && !cmd {
                self.pcb_toggle_measure(cx);
            } else if k == "1" && !cmd {
                self.pcb.active_layer = zs_pcb::PcbLayer::Top;
                self.show_toast(format!("{} F.Cu", self.t("当前走线层")), t::ACCENT(), cx);
                cx.notify();
            } else if k == "2" && !cmd {
                self.pcb.active_layer = zs_pcb::PcbLayer::Bottom;
                self.show_toast(format!("{} B.Cu", self.t("当前走线层")), t::ACCENT(), cx);
                cx.notify();
            } else if k == "3" && !cmd && self.pcb.board.layer_count >= 4 {
                self.pcb.active_layer = zs_pcb::PcbLayer::Inner1;
                self.show_toast(format!("{} In1.Cu", self.t("当前走线层")), t::ACCENT(), cx);
                cx.notify();
            } else if k == "4" && !cmd && self.pcb.board.layer_count >= 4 {
                self.pcb.active_layer = zs_pcb::PcbLayer::Inner2;
                self.show_toast(format!("{} In2.Cu", self.t("当前走线层")), t::ACCENT(), cx);
                cx.notify();
            } else if k == "delete" || k == "backspace" {
                self.pcb_delete_selected(cx);
            } else if k == "escape" {
                if self.pcb.active_trace.is_some() {
                    self.pcb_commit_active_trace(cx);
                } else if self.pcb.routing_mode {
                    self.pcb.routing_mode = false;
                    cx.notify();
                } else if self.pcb.measure_mode {
                    self.pcb.measure_mode = false;
                    self.pcb.measure_pts = None;
                    cx.notify();
                } else if self.pcb.outline_edit_mode || self.pcb.cutout_draw_mode {
                    self.pcb.outline_edit_mode = false;
                    self.pcb.cutout_draw_mode = false;
                    self.pcb.cutout_drag = None;
                    cx.notify();
                } else {
                    self.pcb.selected_fp = None;
                    self.pcb.selected_fps.clear();
                    self.pcb.selected_track = None;
                    self.pcb.highlighted_net = None;
                    cx.notify();
                }
            } else if let Some((ux, uy)) = crate::app::drag::arrow_dir(k) {
                let step = if m.shift { self.pcb.grid_mm * 5.0 } else { self.pcb.grid_mm };
                self.pcb_nudge_selected(ux * step, uy * step, cx);
            } else if cmd && k == "\\" {
                self.toggle_zen(cx);
            } else if (k == "?" || k == "f1") && !cmd {
                self.help_open = !self.help_open;
                cx.notify();
            }
        } else if self.view_mode == crate::app::editor::WorkspaceMode::View3D {
            // 3D 视图专属快捷键（缩放/正背面翻转/方向键旋转/等轴测重置）
            if (cmd && k == "0") || (k == "0" && !cmd) || (k == "r" && !cmd) {
                self.pcb.yaw = -0.55;
                self.pcb.pitch = 0.72;
                self.pcb.zoom_3d = 4.8;
                cx.notify();
            } else if k == "=" || k == "+" {
                self.pcb.zoom_3d = (self.pcb.zoom_3d * 1.2).clamp(1.2, 24.0);
                cx.notify();
            } else if k == "-" {
                self.pcb.zoom_3d = (self.pcb.zoom_3d / 1.2).clamp(1.2, 24.0);
                cx.notify();
            } else if k == "f" && m.shift && !cmd {
                self.pcb_toggle_flip_view(cx);
            } else if k == "s" && m.shift && !cmd {
                self.pcb_toggle_solo_layer(cx);
            } else if k == "e" && !cmd {
                self.pcb_toggle_outline_edit(cx);
            } else if k == "k" && !cmd {
                self.pcb_toggle_cutout_draw(cx);
            } else if k == "f" && !cmd {
                self.pcb.pitch = if self.pcb.pitch.cos() >= 0.0 {
                    std::f32::consts::PI - 0.65
                } else {
                    0.65
                };
                cx.notify();
            } else if k == "x" && !cmd {
                self.pcb_toggle_xray_3d(cx);
            } else if let Some((ux, uy)) = crate::app::drag::arrow_dir(k) {
                self.pcb.yaw += ux * 0.14;
                self.pcb.pitch = (self.pcb.pitch + uy * 0.14).rem_euclid(std::f32::consts::TAU);
                cx.notify();
            } else if cmd && k == "\\" {
                self.toggle_zen(cx);
            } else if (k == "?" || k == "f1") && !cmd {
                self.help_open = !self.help_open;
                cx.notify();
            }
        } else if cmd && k == "0" {
            self.fit_view(cx);
        } else if cmd && (k == "=" || k == "+") {
            let target_z = (self.zoom * 1.25).min(6.0);
            self.animate_view_to(self.cam, target_z, cx);
        } else if cmd && k == "-" {
            let target_z = (self.zoom / 1.25).max(0.2);
            self.animate_view_to(self.cam, target_z, cx);
        } else if k == "tab" && !cmd {
            self.focus_cycle_element(m.shift, cx);
        } else if cmd && k == "\\" {
            self.toggle_zen(cx);
        } else if k == "delete" || k == "backspace" {
            if let Some(mi) = self.selected_module.take() {
                self.delete_module_box(mi, cx);
            } else if self.selected_text.is_some() {
                self.delete_selected_text(cx);
            } else if self.selected_bus.is_some() {
                self.delete_selected_bus(cx);
            } else if !self.selected_nets.is_empty() {
                if self.selected_nets.len() == 1 && !m.shift && self.selected_seg.is_some() {
                    self.delete_selected_segment(cx);
                } else {
                    self.delete_selected_nets(cx);
                }
            } else {
                self.delete_selected(cx);
            }
        } else if k == "e" && !cmd {
            // KiCad 风格统一编辑快捷键 E：无痕进入文本、模块框标题或网络名就地编辑
            if let Some(mi) = self.selected_module {
                if let Some(m) = self.scene.modules.get(mi) {
                    let init = m.title.clone();
                    self.begin_field_edit(crate::app::editor::EditField::ModuleTitle(mi), init, _window, cx);
                }
            } else if let Some(ti) = self.selected_text {
                if let Some(item) = self.scene.texts.get(ti) {
                    let init = item.text.clone();
                    self.begin_field_edit(crate::app::editor::EditField::TextContent(ti), init, _window, cx);
                }
            } else if let Some(net) = self.selected_nets.first().cloned() {
                self.begin_field_edit(crate::app::editor::EditField::NetName(net.clone()), net, _window, cx);
            }
        } else if k == "b" && !cmd {
            // 手绘模块分区框工具（B）：左键在画布任意拖拽拉框
            self.tool = if self.tool == Tool::ModuleBox { Tool::Select } else { Tool::ModuleBox };
            self.status = if self.tool == Tool::ModuleBox {
                self.t("手绘模块框：左键在画布拖拽拉框（Esc 退出）")
            } else {
                self.t("选择工具")
            };
            cx.notify();
        } else if k == "l" && !cmd {
            // KiCad 经典快捷键 L：放置无线网络标签（同名自动无线连通）
            self.tool = if self.tool == Tool::NetLabel { Tool::Select } else { Tool::NetLabel };
            self.status = if self.tool == Tool::NetLabel {
                self.t("无线标签：点击引脚定义网名，同名自动无线连通（Esc 退出）")
            } else {
                self.t("选择工具")
            };
            cx.notify();
        } else if k == "a" && !cmd {
            // KiCad 经典快捷键 A：打开/展开左侧器件库
            self.show_library = true;
            cx.notify();
        } else if k == "t" && !cmd {
            let at = self.hover.unwrap_or_else(|| {
                self.s2w((Self::content_x() + t::canvas_w() * 0.5, Self::content_y() + t::canvas_h() * 0.5))
            });
            self.add_text_item(at, cx);
        } else if k == "q" && !cmd {
            self.toggle_no_connect_at_cursor(cx);
        } else if k == "`" && !cmd {
            self.toggle_net_focus(cx);
        } else if k == "r" && !cmd {
            if self.view_mode == crate::app::editor::WorkspaceMode::Pcb {
                self.pcb_rotate_selected(cx);
            } else {
                self.rotate_selected(cx);
            }
        } else if k == "f" && !cmd && self.view_mode == crate::app::editor::WorkspaceMode::Pcb {
            self.pcb_flip_selected(cx);
        } else if k == "f" && !cmd {
            self.fit_view(cx);
        } else if k == "v" && !cmd {
            self.tool = Tool::Select;
            cx.emit(EditorEvent::ToolChanged("选择"));
            cx.notify();
        } else if k == "w" && m.shift && !cmd {
            self.wire_style = if self.wire_style == crate::app::types::WireStyle::Orthogonal {
                crate::app::types::WireStyle::FortyFive
            } else {
                crate::app::types::WireStyle::Orthogonal
            };
            self.status = match self.wire_style {
                crate::app::types::WireStyle::FortyFive => "布线模式：45°".into(),
                _ => "布线模式：正交".into(),
            };
            cx.notify();
        } else if k == "w" && !cmd {
            self.tool = Tool::Wire;
            cx.emit(EditorEvent::ToolChanged("连线"));
            cx.notify();
        } else if (k == "?" || k == "f1") && !cmd {
            self.help_open = !self.help_open;
            cx.notify();
        } else if (k == "=" || k == "+") && !cmd {
            self.zoom = (self.zoom * 1.25).min(6.0);
            cx.notify();
        } else if k == "-" && !cmd {
            self.zoom = (self.zoom / 1.25).max(0.2);
            cx.notify();
        } else if k == "0" && !cmd {
            self.zoom = 1.0;
            self.cam = (0.0, 0.0);
            cx.notify();
        } else if cmd && k == "e" {
            self.export(cx);
        } else if k == "g" && !cmd {
            self.show_grid = !self.show_grid;
            self.status = if self.show_grid { "显示网格".into() } else { "隐藏网格".into() };
            cx.notify();
        } else if k == "x" && !cmd {
            self.mirror_selected(cx);
        } else if cmd && m.alt && k == "r" {
            self.auto_route_all(cx);
        } else if cmd && (k == "," || k == "comma") {
            self.settings_open = !self.settings_open;
            cx.notify();
        } else if cmd && k == "f" {
            self.find_open = true;
            self.find_buffer.clear();
        } else if cmd && k == "d" {
            self.duplicate_selected(cx);
        } else if k == "escape" && self.cancel_drag() {
            // 拖拽中 Esc：只取消拖拽（恢复快照），保留选择
            self.status = self.t("已取消拖动");
            cx.notify();
        } else if k == "escape" {
            self.selected.clear();
            self.selected_nets.clear();
            self.selected_seg = None;
            self.selected_bus = None;
            self.selected_module = None;
            self.settings_open = false;
            self.tool = Tool::Select;
            self.ui.menu = None;
            self.wire_from = None;
            self.context_menu = None;
            self.help_open = false;
            self.drag_session = None;
            self.hover_net = None;
            cx.notify();
        } else if let Some((ux, uy)) = crate::app::drag::arrow_dir(k) {
            let step = if m.shift { self.grid() * 5.0 } else { self.grid() };
            self.nudge_selected(ux * step, uy * step, cx);
        }
    }

    // ── UI 片段 ─────────────────────────────────────────────────────

}

