//! 快捷键表：既是运行时提示（帮助面板），也是测试断言的真源。
//!
//! 约定：`Cmd` 在 macOS 是 Command、其他平台是 Ctrl（GPUI 的 `platform` 修饰键已做映射）。

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shortcut {
    pub keys: &'static str,
    pub action: &'static str,
    pub group: &'static str,
}

pub const SHORTCUTS: &[Shortcut] = &[
    Shortcut { keys: "V", action: "选择工具", group: "工具" },
    Shortcut { keys: "A", action: "打开左侧器件库", group: "工具" },
    Shortcut { keys: "P", action: "放置工具（点画布放器件）", group: "工具" },
    Shortcut { keys: "W", action: "连线工具（点/拖引脚）", group: "工具" },
    Shortcut { keys: "L", action: "无线标签（点引脚定义网名，同名自动无线连通）", group: "工具" },
    Shortcut { keys: "B", action: "手绘模块框（左键拖拽拉框，拖右下角缩放）", group: "工具" },
    Shortcut { keys: "PCB: W / V", action: "PCB 手动走线 / 打过孔换层（F.Cu ↔ B.Cu）", group: "工具" },
    Shortcut { keys: "空格 + 拖", action: "临时平移", group: "工具" },
    Shortcut { keys: "中键拖", action: "平移画布", group: "工具" },
    Shortcut { keys: "滚轮", action: "以光标为中心缩放", group: "视图" },
    Shortcut { keys: "=", action: "放大", group: "视图" },
    Shortcut { keys: "-", action: "缩小", group: "视图" },
    Shortcut { keys: "0", action: "缩放 100%", group: "视图" },
    Shortcut { keys: "F", action: "适合窗口", group: "视图" },
    Shortcut { keys: "PCB: 1-4 / G", action: "PCB 切换铜层 / 吸附栅格（0.25/0.5/1mm）", group: "视图" },
    Shortcut { keys: "Cmd+S", action: "保存场景", group: "文件" },
    Shortcut { keys: "Cmd+E", action: "导出网表 znet/1", group: "文件" },
    Shortcut { keys: "Cmd+Z", action: "撤销", group: "编辑" },
    Shortcut { keys: "Cmd+Shift+Z", action: "重做", group: "编辑" },
    Shortcut { keys: "Cmd+A", action: "全选", group: "编辑" },
    Shortcut { keys: "Cmd+D", action: "复制选中元件", group: "编辑" },
    Shortcut { keys: "E", action: "就地编辑文本 / 模块框标题 / 网名", group: "编辑" },
    Shortcut { keys: "Delete", action: "删除选中元件/连线", group: "编辑" },
    Shortcut { keys: "R", action: "旋转 90°", group: "编辑" },
    Shortcut { keys: "PCB: 拖角点", action: "拖拽板框右下角手柄实时调整 PCB 尺寸", group: "编辑" },
    Shortcut { keys: "方向键", action: "微调 1 格（Shift ×5）", group: "编辑" },
    Shortcut { keys: "Esc", action: "取消选择/取消连线", group: "编辑" },
    Shortcut { keys: "?", action: "显示/隐藏快捷键帮助", group: "帮助" },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcut_table_is_complete_and_unique() {
        let mut keys: Vec<&str> = SHORTCUTS.iter().map(|s| s.keys).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), SHORTCUTS.len(), "快捷键不应重复");
        for must in ["V", "W", "R", "Delete", "Cmd+Z", "Cmd+S", "F", "Esc", "?"] {
            assert!(SHORTCUTS.iter().any(|s| s.keys == must), "缺少快捷键 {must}");
        }
        assert!(SHORTCUTS.iter().all(|s| !s.action.is_empty() && !s.group.is_empty()));
    }
}
