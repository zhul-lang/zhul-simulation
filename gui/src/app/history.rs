//! 命令历史：撤销/重做栈。每个命令都是可逆快照；`Group` 把一次交互的多个命令合成一步撤销。

use crate::app::events::EditorEvent;
use crate::app::state::rename_net_in;
use crate::prelude::*;

const HISTORY_LIMIT: usize = 200;

/// forward 取 after，否则取 before。
fn pick<'a, T: ?Sized>(forward: bool, before: &'a T, after: &'a T) -> &'a T {
    if forward { after } else { before }
}

impl Editor {
    pub(crate) fn push_undo(&mut self, cmd: UndoCmd) {
        self.undo.push(cmd);
        self.redo.clear();
        if self.undo.len() > HISTORY_LIMIT {
            self.undo.remove(0);
        }
    }

    pub(crate) fn undo(&mut self, cx: &mut Context<Self>) {
        let Some(cmd) = self.undo.pop() else {
            self.status = self.t("没有可撤销的操作");
            cx.notify();
            return;
        };
        self.apply_cmd(&cmd, false);
        self.selected_seg = None;
        self.redo.push(cmd);
        self.dirty = true;
        self.status = self.t("已撤销");
        cx.emit(EditorEvent::SceneEdited);
        cx.notify();
    }

    pub(crate) fn redo(&mut self, cx: &mut Context<Self>) {
        let Some(cmd) = self.redo.pop() else {
            self.status = self.t("没有可重做的操作");
            cx.notify();
            return;
        };
        self.apply_cmd(&cmd, true);
        self.selected_seg = None;
        self.undo.push(cmd);
        self.dirty = true;
        self.status = self.t("已重做");
        cx.emit(EditorEvent::SceneEdited);
        cx.notify();
    }

    /// forward=true 重做（应用 after），false 撤销（恢复 before）。
    fn apply_cmd(&mut self, cmd: &UndoCmd, forward: bool) {
        match cmd {
            UndoCmd::Move { idx, from, to } => {
                let pos = pick(forward, from, to);
                for (k, i) in idx.iter().enumerate() {
                    if let Some(el) = self.scene.elements.get_mut(*i) {
                        el.x = pos[k].0;
                        el.y = pos[k].1;
                    }
                }
            }
            UndoCmd::Add { idx, elem } => self.insert_or_remove(*idx, elem, forward),
            UndoCmd::Delete { idx, elem } => self.insert_or_remove(*idx, elem, !forward),
            UndoCmd::Rotate { idx, from, to } => {
                if let Some(el) = self.scene.elements.get_mut(*idx) {
                    el.rotation = *pick(forward, from, to);
                }
            }
            UndoCmd::Param { idx, key, from, to } => {
                if let Some(el) = self.scene.elements.get_mut(*idx) {
                    match pick(forward, from, to) {
                        Some(v) => {
                            el.params.insert(key.clone(), *v);
                        }
                        None => {
                            el.params.remove(key);
                        }
                    }
                }
            }
            UndoCmd::Sheet { before, after } => self.scene.sheet = pick(forward, before, after).clone(),
            UndoCmd::Buses { before, after } => self.scene.buses = pick(forward, before, after).clone(),
            UndoCmd::Labels { before, after } => self.scene.net_labels = pick(forward, before, after).clone(),
            UndoCmd::LabelPos { net, before, after } => match pick(forward, before, after) {
                Some(p) => {
                    self.scene.net_label_pos.insert(net.clone(), *p);
                }
                None => {
                    self.scene.net_label_pos.remove(net);
                }
            },
            UndoCmd::Texts { before, after } => self.scene.texts = pick(forward, before, after).clone(),
            UndoCmd::Mirror { idx, from, to } => {
                let m = pick(forward, from, to);
                for (k, i) in idx.iter().enumerate() {
                    if let Some(el) = self.scene.elements.get_mut(*i) {
                        el.mirror = m[k];
                    }
                }
            }
            UndoCmd::RoutesAll { before, after } => self.scene.net_routes = pick(forward, before, after).clone(),
            UndoCmd::RenameNet { before, after } => {
                if forward {
                    rename_net_in(&mut self.scene, before, after);
                } else {
                    rename_net_in(&mut self.scene, after, before);
                }
            }
            UndoCmd::Route { net, before, after } => match pick(forward, before, after) {
                Some(pts) => {
                    self.scene.net_routes.insert(net.clone(), pts.clone());
                }
                None => {
                    self.scene.net_routes.remove(net);
                }
            },
            // 单网主干：None 表示该网原本没有主干记录
            UndoCmd::Trunk { net, before, after } => match pick(forward, before, after) {
                Some(t) => {
                    self.scene.net_trunks.insert(net.clone(), *t);
                }
                None => {
                    self.scene.net_trunks.remove(net);
                }
            },
            UndoCmd::Wiring { before, after } => {
                let w = pick(forward, before, after).clone();
                self.scene.nets = w.nets;
                self.scene.net_routes = w.routes;
                self.scene.wire_45 = w.wire_45;
                self.scene.net_trunks = w.trunks;
            }
            UndoCmd::Group(cmds) => {
                if forward {
                    cmds.iter().for_each(|c| self.apply_cmd(c, true));
                } else {
                    cmds.iter().rev().for_each(|c| self.apply_cmd(c, false));
                }
            }
            UndoCmd::SceneSnapshot { before, after } => {
                self.scene = (**pick(forward, before, after)).clone();
            }
        }
    }

    fn insert_or_remove(&mut self, idx: usize, elem: &crate::model::Element, insert: bool) {
        if insert {
            self.scene.elements.insert(idx.min(self.scene.elements.len()), elem.clone());
        } else if idx < self.scene.elements.len() {
            self.scene.elements.remove(idx);
        }
    }
}
