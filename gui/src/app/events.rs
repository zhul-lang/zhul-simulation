//! 编辑器事件总线：组件之间不互相直接调用，而是通过事件同步状态。
//!
//! `Editor` 实现 `EventEmitter<EditorEvent>`；`EditorContext` 持有事件日志。
//! UI 组件 mutate 之后发事件，Editor 订阅自己把事件记进 `ui.events`（最后 N 条），
//! 方便状态栏/调试/未来的撤销可视化复用。

/// 编辑器对外事件（"发生了什么"），UI 组件之间用它解耦。
#[derive(Debug, Clone, PartialEq)]
pub enum EditorEvent {
    /// 场景被修改（移动/旋转/删除/连线/放置）
    SceneEdited,
    /// 选择集变化
    SelectionChanged(usize),
    /// 工具切换
    ToolChanged(&'static str),
    /// 保存成功
    Saved,
    /// 导出网表成功（路径）
    Exported(String),
    /// 时间轴样本切换
    TraceSample(usize),
    /// 打开右键菜单（屏幕坐标）
    ContextMenu((f32, f32)),
    /// 通用状态消息
    Status(String),
}

impl EditorEvent {
    /// 按语言输出事件描述（状态栏"最后事件"用）。
    #[allow(dead_code)]
    pub fn label_lang(&self, lang: crate::app::settings::Lang) -> String {
        let t = |zh: &str| crate::i18n::t(lang, zh);
        match self {
            EditorEvent::SceneEdited => t("场景已修改"),
            EditorEvent::SelectionChanged(n) => format!("{} {n}", t("选中")),
            EditorEvent::ToolChanged(tool) => format!("{} {}", t("工具"), t(tool)),
            EditorEvent::Saved => t("已保存"),
            EditorEvent::Exported(p) => format!("{} {p}", t("已导出")),
            EditorEvent::TraceSample(i) => format!("{} #{}", t("样本"), i + 1),
            EditorEvent::ContextMenu((x, y)) => format!("{} ({x:.0}, {y:.0})", t("右键菜单")),
            EditorEvent::Status(s) => crate::i18n::localize(lang, s),
        }
    }

}

