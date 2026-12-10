//! 编辑器上下文：把跨组件共享的东西集中在一处（焦点、搜索输入、菜单、事件日志）。
//!
//! 组件只通过 `EditorContext` 拿共享服务，避免每个 UI 组件自己塞一堆字段。

use gpui_kit::FocusHandle;
use gpui_kit::base::input::InputState;
use gpui_kit::Entity;

use crate::app::events::EditorEvent;
use crate::app::types::Menu;

pub struct EditorContext {
    pub focus: FocusHandle,
    pub search: Entity<InputState>,
    pub menu: Option<Menu>,
    /// 最近的事件（事件总线日志，最多 64 条）
    pub events: Vec<EditorEvent>,
}

impl EditorContext {
    pub fn new(focus: FocusHandle, search: Entity<InputState>) -> Self {
        Self { focus, search, menu: None, events: Vec::new() }
    }

    pub fn log(&mut self, ev: EditorEvent) {
        self.events.push(ev);
        if self.events.len() > 64 {
            self.events.remove(0);
        }
    }
}
