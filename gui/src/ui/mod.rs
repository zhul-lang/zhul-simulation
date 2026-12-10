//! UI 组件：每个文件一个界面区域（菜单/工具栏/器件库/画布/属性/时间轴/状态栏）。
//!
//! 组件以 `impl Editor` 的形式分文件挂载（同一类型、不同关注点），
//! 共享服务走 `app::context::EditorContext`，组件间通信走 `app::events` 事件总线。

pub mod canvas;
pub mod find_panel;
pub mod inspector;
pub mod lib_menu_placeholder;
pub mod library;
pub mod menu_bar;
pub mod overlays;
pub mod settings_panel;
pub mod status_bar;
pub mod timeline;
pub mod toolbar;
pub mod wave_panel;
pub mod widgets;
