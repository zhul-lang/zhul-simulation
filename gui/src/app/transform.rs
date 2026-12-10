//! 选择集变换：旋转 / 镜像 / 对齐 / 分布 / 删除 / 复制。
//!
//! 不变量（`undo_tests.rs` 守护）：
//! * 一个用户动作（含多选）只压**一条**撤销，Cmd+Z 完全恢复；
//! * 会改变引脚位置的动作（旋转/镜像/对齐/分布）让相连手动走线重锚（`app/route_follow.rs`），
//!   并与动作本身合为同一步撤销——统一经 [`Editor::commit_transform`] 提交。

use crate::app::events::EditorEvent;
use crate::app::route_follow::{group_move, RouteSnapshot};
use crate::prelude::*;

/// 多条同类命令 → 一条（单条时不包 Group，保持撤销栈简洁）。
fn one_step(mut cmds: Vec<UndoCmd>) -> Option<UndoCmd> {
    match cmds.len() {
        0 => None,
        1 => cmds.pop(),
        _ => Some(UndoCmd::Group(cmds)),
    }
}

impl Editor {
    /// 有效且去重的选中下标（升序）。
    fn valid_selection(&self) -> Vec<usize> {
        let mut v: Vec<usize> = self.selected.iter().copied().filter(|i| *i < self.scene.elements.len()).collect();
        v.sort_unstable();
        v.dedup();
        v
    }

    /// 统一提交：重锚相连手动走线 → 与动作合成一条撤销 → 事件总线。
    fn commit_transform(&mut self, cmd: UndoCmd, snap: &RouteSnapshot, cx: &mut Context<Self>) {
        self.reanchor_routes(snap);
        let follow = self.route_follow_cmds(snap);
        self.push_undo(group_move(cmd, follow));
        self.dirty = true;
        cx.emit(EditorEvent::SceneEdited);
        cx.notify();
    }

    /// 旋转选中元件 +90°（多选一步撤销；走线跟随）。
    pub(crate) fn rotate_selected(&mut self, cx: &mut Context<Self>) {
        let idx = self.valid_selection();
        let snap = self.routes_touching(&idx);
        let mut cmds = Vec::new();
        for i in &idx {
            let el = &mut self.scene.elements[*i];
            let (from, to) = (el.rotation, (el.rotation + 90) % 360);
            el.rotation = to;
            cmds.push(UndoCmd::Rotate { idx: *i, from, to });
        }
        if let Some(cmd) = one_step(cmds) {
            self.commit_transform(cmd, &snap, cx);
        }
    }

    /// 镜像选中元件（水平=沿 X 翻转；走线跟随）。
    pub(crate) fn mirror_selected(&mut self, cx: &mut Context<Self>) {
        let idx = self.valid_selection();
        if idx.is_empty() {
            self.status = "先选中元件再镜像".into();
            cx.notify();
            return;
        }
        let snap = self.routes_touching(&idx);
        let from: Vec<bool> = idx.iter().map(|i| self.scene.elements[*i].mirror).collect();
        for i in &idx {
            self.scene.elements[*i].mirror = !self.scene.elements[*i].mirror;
        }
        let to: Vec<bool> = idx.iter().map(|i| self.scene.elements[*i].mirror).collect();
        self.status = "已镜像选中元件（X 轴）".into();
        self.commit_transform(UndoCmd::Mirror { idx, from, to }, &snap, cx);
    }

    fn selected_items(&self) -> Vec<crate::app::align::Item> {
        let scale = self.scene.sheet.scale();
        self.selected
            .iter()
            .filter_map(|i| {
                let el = self.scene.elements.get(*i)?;
                let sym = match self.lib.symbol_ref(el) {
                    Some(s) => std::borrow::Cow::Borrowed(s),
                    None => std::borrow::Cow::Owned(crate::model::library::builtin_mcu_symbol(&el.id)),
                };
                let (x0, y0, x1, y1) = el.bbox(&sym, scale);
                Some(((el.x, el.y), (x1 - x0, y1 - y0)))
            })
            .collect()
    }

    /// 对齐选中元件（左/中/右/上/中/下）。
    pub(crate) fn align_selected(&mut self, a: crate::app::align::Align, cx: &mut Context<Self>) {
        let items = self.selected_items();
        if items.len() < 2 {
            self.status = "对齐需要至少选中 2 个元件".into();
            cx.notify();
            return;
        }
        let new_pos = crate::app::align::align(&items, a);
        self.apply_positions(new_pos, cx);
    }

    /// 等距分布选中元件。
    pub(crate) fn distribute_selected(&mut self, d: crate::app::align::Distribute, cx: &mut Context<Self>) {
        let items = self.selected_items();
        if items.len() < 3 {
            self.status = "分布需要至少选中 3 个元件".into();
            cx.notify();
            return;
        }
        let new_pos = crate::app::align::distribute(&items, d);
        self.apply_positions(new_pos, cx);
    }

    /// 按 `selected` 顺序写入新位置（与 `selected_items` 顺序一致；走线跟随）。
    fn apply_positions(&mut self, new_pos: Vec<(f32, f32)>, cx: &mut Context<Self>) {
        let idx: Vec<usize> = self.selected.iter().copied().filter(|i| *i < self.scene.elements.len()).collect();
        let snap = self.routes_touching(&idx);
        let from: Vec<(f32, f32)> = idx.iter().map(|i| (self.scene.elements[*i].x, self.scene.elements[*i].y)).collect();
        for (k, i) in idx.iter().enumerate() {
            if let Some(p) = new_pos.get(k) {
                self.scene.elements[*i].x = p.0;
                self.scene.elements[*i].y = p.1;
            }
        }
        let to: Vec<(f32, f32)> = idx.iter().map(|i| (self.scene.elements[*i].x, self.scene.elements[*i].y)).collect();
        if from != to {
            self.commit_transform(UndoCmd::Move { idx, from, to }, &snap, cx);
        } else {
            cx.notify();
        }
    }

    /// 删除选中元件（多选一步撤销；降序删除，撤销时逆序回插恢复原下标）。
    pub(crate) fn delete_selected(&mut self, cx: &mut Context<Self>) {
        let idx = self.valid_selection();
        let mut cmds = Vec::new();
        for i in idx.into_iter().rev() {
            let elem = self.scene.elements.remove(i);
            cmds.push(UndoCmd::Delete { idx: i, elem });
        }
        self.selected.clear();
        if let Some(cmd) = one_step(cmds) {
            self.push_undo(cmd);
            self.dirty = true;
            cx.emit(EditorEvent::SceneEdited);
        }
        cx.notify();
    }

    /// 复制选中元件（偏移 2 格、自动位号；一步撤销；选中全部副本）。
    pub(crate) fn duplicate_selected(&mut self, cx: &mut Context<Self>) {
        let idx = self.valid_selection();
        let off = self.grid() * 2.0;
        let (mut cmds, mut copies) = (Vec::new(), Vec::new());
        for i in idx {
            let mut el = self.scene.elements[i].clone();
            let prefix = crate::model::prefix_for(&el.component);
            el.id = crate::model::next_refdes(self.scene.elements.iter().map(|e| e.id.as_str()), prefix);
            el.x += off;
            el.y += off;
            self.scene.elements.push(el.clone());
            let n = self.scene.elements.len() - 1;
            cmds.push(UndoCmd::Add { idx: n, elem: el });
            copies.push(n);
        }
        if let Some(cmd) = one_step(cmds) {
            self.selected = copies;
            self.push_undo(cmd);
            self.dirty = true;
            cx.emit(EditorEvent::SceneEdited);
        }
        cx.notify();
    }
}
