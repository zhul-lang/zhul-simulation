//! 图纸对象编辑：层级图纸进出、图纸属性（网格/尺寸）、总线、网络标签。
//!
//! 从 `state.rs` 按职责拆出（行为不变，测试守护）。

use crate::app::commands::UndoCmd;
use crate::app::events::EditorEvent;
use crate::prelude::*;

impl Editor {
    /// 进入子图（层级图纸）：加载子场景，当前场景压栈。
    pub(crate) fn open_sheet(&mut self, idx: usize, cx: &mut Context<Self>) {
        let Some(sh) = self.scene.subsheets.get(idx).cloned() else { return };
        let child = self
            .scene_path
            .parent()
            .map(|d| d.join(&sh.path))
            .unwrap_or_else(|| std::path::PathBuf::from(&sh.path));
        match crate::model::Scene::load(&child) {
            Ok(scene) => {
                self.sheet_stack.push((self.scene_path.clone(), self.scene.clone()));
                self.scene_path = child;
                self.scene = scene;
                self.selected.clear();
                self.selected_nets.clear();
                self.undo.clear();
                self.redo.clear();
                self.dirty = false;
                self.undo.clear();
                self.status = format!("进入子图 {}（文件→返回上级图纸）", sh.name);
                cx.emit(EditorEvent::SceneEdited);
                cx.notify();
            }
            Err(e) => {
                self.status = format!("打开子图失败：{e}");
                cx.notify();
            }
        }
    }

    /// 返回上级图纸。
    pub(crate) fn back_to_parent(&mut self, cx: &mut Context<Self>) {
        let Some((path, scene)) = self.sheet_stack.pop() else {
            self.status = self.t("已经是顶层图纸");
            cx.notify();
            return;
        };
        self.scene_path = path;
        self.scene = scene;
        self.selected.clear();
        self.selected_nets.clear();
        self.undo.clear();
        self.redo.clear();
        self.dirty = false;
        self.status = format!("返回上级图纸（层级 {} 层）", self.sheet_stack.len());
        cx.emit(EditorEvent::SceneEdited);
        cx.notify();
    }

    /// 图纸网格调整（每次 ±5，范围 5..=100，可撤销；UI 的 stepper 负责 notify）。
    pub(crate) fn set_sheet_grid(&mut self, delta: f32) {
        let before = self.scene.sheet.clone();
        let g = (self.scene.sheet.grid + delta * 5.0).clamp(5.0, 100.0);
        if (g - self.scene.sheet.grid).abs() < 0.01 {
            return;
        }
        self.scene.sheet.grid = g;
        let after = self.scene.sheet.clone();
        self.push_undo(UndoCmd::Sheet { before, after });
        self.dirty = true;
        self.status = format!("网格 = {g:.0}");
    }

    /// 图纸尺寸调整（每次 ±20，范围 200..=4000，可撤销）。
    pub(crate) fn set_sheet_size(&mut self, dw: f32, dh: f32) {
        let before = self.scene.sheet.clone();
        let w = (self.scene.sheet.w + dw * 20.0).clamp(200.0, 4000.0);
        let h = (self.scene.sheet.h + dh * 20.0).clamp(200.0, 4000.0);
        if (w - self.scene.sheet.w).abs() < 0.01 && (h - self.scene.sheet.h).abs() < 0.01 {
            return;
        }
        self.scene.sheet.w = w;
        self.scene.sheet.h = h;
        let after = self.scene.sheet.clone();
        self.push_undo(UndoCmd::Sheet { before, after });
        self.dirty = true;
        self.status = format!("图纸 = {w:.0} × {h:.0}");
    }

    /// 放置一条总线（默认水平 160px，名字 BUS{n}）。
    pub(crate) fn add_bus(&mut self, at: (f32, f32), cx: &mut Context<Self>) {
        let before = self.scene.buses.clone();
        let name = format!("BUS{}", self.scene.buses.len() + 1);
        let a = (self.snap(at.0), self.snap(at.1));
        let b = (a.0 + 160.0, a.1);
        self.scene.buses.push(crate::model::Bus::new(name.clone(), a, b));
        let after = self.scene.buses.clone();
        self.push_undo(UndoCmd::Buses { before, after });
        self.dirty = true;
        self.status = format!("已放置总线 {name}");
        cx.emit(EditorEvent::SceneEdited);
        cx.notify();
    }

    /// 删除选中的总线。
    pub(crate) fn delete_selected_bus(&mut self, cx: &mut Context<Self>) {
        let Some(i) = self.selected_bus.take() else { return };
        if i >= self.scene.buses.len() {
            return;
        }
        let before = self.scene.buses.clone();
        let name = self.scene.buses.remove(i).name;
        let after = self.scene.buses.clone();
        self.push_undo(UndoCmd::Buses { before, after });
        self.dirty = true;
        self.status = format!("已删除总线 {name}");
        cx.emit(EditorEvent::SceneEdited);
        cx.notify();
    }

    /// 给选中的网放置网络标签（local / global）。
    pub(crate) fn add_net_label(&mut self, kind: crate::model::LabelKind, at: (f32, f32), cx: &mut Context<Self>) {
        let Some(net) = self.selected_nets.first().cloned() else {
            self.status = "先选中一条线，再放网络标签".into();
            cx.notify();
            return;
        };
        let before = self.scene.net_labels.clone();
        self.scene.net_labels.push(crate::model::NetLabel { net: net.clone(), text: net.clone(), kind, x: at.0, y: at.1 });
        let after = self.scene.net_labels.clone();
        self.push_undo(UndoCmd::Labels { before, after });
        self.dirty = true;
        self.status = format!("已放置{}网络标签 {net}", if kind.is_global() { "全局" } else { "本地" });
        cx.emit(EditorEvent::SceneEdited);
        cx.notify();
    }

    /// 切换指定网络的「远程标签接线 / 实体走线」模式（模块化原理图）。
    pub(crate) fn toggle_net_label_mode(&mut self, net: &str, cx: &mut Context<Self>) {
        if self.scene.label_nets.contains(net) {
            self.scene.label_nets.remove(net);
            self.status = format!("已切换为实体走线：{net}");
        } else {
            self.scene.label_nets.insert(net.to_string());
            self.scene.net_routes.remove(net);
            self.status = format!("已切换为远程标签接线：{net}");
        }
        self.dirty = true;
        cx.emit(EditorEvent::SceneEdited);
        cx.notify();
    }

    /// 一键切换整张图纸的「模块化远程标签接线 / 全部实体走线」模式。
    pub(crate) fn toggle_all_nets_label_mode(&mut self, cx: &mut Context<Self>) {
        if self.scene.label_nets.is_empty() {
            for (net, refs) in &self.scene.nets {
                if refs.len() >= 2 {
                    self.scene.label_nets.insert(net.clone());
                }
            }
            self.scene.net_routes.clear();
            self.status = self.t("已切换为模块化远程标签接线");
        } else {
            self.scene.label_nets.clear();
            self.status = self.t("已切换为全部实体走线");
        }
        self.dirty = true;
        cx.emit(EditorEvent::SceneEdited);
        cx.notify();
    }
}
