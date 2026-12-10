//! 组件共用的导入表：GPUI 基础类型 + 编辑器类型 + 主题 token。
//!
//! 让各 UI 组件文件只写 `use crate::prelude::*;`，避免重复 import 噪音。

pub(crate) use gpui_kit::prelude::*;
pub(crate) use gpui_kit::{ElementId, Role, SharedString};
pub(crate) use gpui_kit::{
    canvas, div, point, px, rgb, Context, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Render, ScrollDelta, ScrollEvent, Styled, Window,
};

pub(crate) use crate::app::commands::UndoCmd;
pub(crate) use crate::app::editor::Editor;
pub(crate) use crate::app::events::EditorEvent;
pub(crate) use crate::app::types::{Menu, Tool};
pub(crate) use crate::model::{CircuitTrace, Library, Scene};
pub(crate) use crate::theme as t;
