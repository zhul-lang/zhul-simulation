//! 元件移动后手动走线跟随引脚（端点重锚）。
//!
//! `Scene::net_routes` 存绝对折线，且只作用于网的首对引脚 `(refs[0], refs[1])`。
//! 元件移动/微调时：按下时对相关走线拍快照 → 预览期以快照 + 新引脚位置调用
//! `engine::edit::RouteEditor::reanchor` 重算 → 提交时与 `Move` 打包为一个 `UndoCmd::Group`
//! （一步撤销）→ Esc 时恢复快照。几何算法在 engine，这里只做场景读写。

use std::collections::BTreeMap;

use crate::app::commands::UndoCmd;
use crate::engine::edit::RouteEditor;
use crate::engine::Point;
use crate::prelude::*;

/// 网名 → 按下时的手动折线。
pub type RouteSnapshot = BTreeMap<String, Vec<(f32, f32)>>;

impl Editor {
    /// 首对引脚属于 `idx` 中任一元件的手动走线（快照）。
    pub(crate) fn routes_touching(&self, idx: &[usize]) -> RouteSnapshot {
        let ids: Vec<&str> = idx.iter().filter_map(|i| self.scene.elements.get(*i)).map(|e| e.id.as_str()).collect();
        if ids.is_empty() {
            return RouteSnapshot::new();
        }
        let owned = |r: &String| r.split('.').next().map(|id| ids.contains(&id)).unwrap_or(false);
        self.scene
            .net_routes
            .iter()
            .filter(|(net, pts)| {
                pts.len() >= 2 && self.scene.nets.get(*net).map(|refs| refs.iter().take(2).any(owned)).unwrap_or(false)
            })
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect()
    }

    /// 以快照为基准，把走线端点重锚到当前引脚位置（预览期每帧调用，幂等）。
    pub(crate) fn reanchor_routes(&mut self, snap: &RouteSnapshot) {
        for (net, pts) in snap {
            let Some(refs) = self.scene.nets.get(net).cloned() else { continue };
            if refs.len() < 2 {
                continue;
            }
            let (Some(a), Some(b)) = (self.pin_world_ref(&refs[0]), self.pin_world_ref(&refs[1])) else { continue };
            let origin: Vec<Point> = pts.iter().map(|p| Point::new(p.0, p.1)).collect();
            let diagonal = self.scene.wire_45.contains(net);
            let route: Vec<(f32, f32)> = RouteEditor::reanchor(&origin, Point::new(a.0, a.1), Point::new(b.0, b.1), diagonal)
                .iter()
                .map(|p| (p.x, p.y))
                .collect();
            self.scene.net_routes.insert(net.clone(), route);
        }
    }

    /// 恢复快照（Esc / 无效拖动）。
    pub(crate) fn restore_routes(&mut self, snap: &RouteSnapshot) {
        for (net, pts) in snap {
            self.scene.net_routes.insert(net.clone(), pts.clone());
        }
    }

    /// 快照 → 当前的走线变化命令（未变化的网不产生命令）。
    pub(crate) fn route_follow_cmds(&self, snap: &RouteSnapshot) -> Vec<UndoCmd> {
        snap.iter()
            .filter_map(|(net, before)| {
                let after = self.scene.net_routes.get(net).cloned();
                (after.as_ref() != Some(before))
                    .then(|| UndoCmd::Route { net: net.clone(), before: Some(before.clone()), after })
            })
            .collect()
    }
}

/// Move + 走线跟随 → 一条撤销（无跟随时保持单条 Move）。
pub(crate) fn group_move(mv: UndoCmd, follow: Vec<UndoCmd>) -> UndoCmd {
    if follow.is_empty() {
        mv
    } else {
        let mut v = vec![mv];
        v.extend(follow);
        UndoCmd::Group(v)
    }
}
