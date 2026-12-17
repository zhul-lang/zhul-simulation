//! 编辑器 UI 类型：工具、菜单、拖拽状态、布线模式。

/// 布线模式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WireStyle {
    /// 90° 正交
    Orthogonal,
    /// 45° 斜走 + 直走
    FortyFive,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tool {
    Select,
    Place,
    Wire,
    Pan,
    /// 手绘模块分区框（按住左键拖拽拉框，快捷键 `B`）
    ModuleBox,
    /// 放置无线网络标签（点击引脚定义标签名，同名自动无线连通，快捷键 `L`）
    NetLabel,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Menu {
    File,
    Edit,
    View,
    Help,
}

/// 一次可撤销的编辑。
#[derive(Clone, Copy, PartialEq)]
pub enum DragKind {
    Move,
    Pan,
    Rubber,
    /// 选择工具下从引脚拉出新连线（松在另一引脚上连接）
    Wire,
}

pub struct Drag {
    pub kind: DragKind,
    pub last: (f32, f32),
    /// 按下点（屏幕坐标）：死区判定基准
    pub press: (f32, f32),
    pub grab: (f32, f32),
    /// 拖动开始时每个选中元件的 (下标, 原位置)。
    pub origin: Vec<(usize, (f32, f32))>,
    pub start_world: (f32, f32),
    pub moved: bool,
    /// Move：按下时与被移动元件相连的手动走线快照（预览重锚 / Esc 恢复 / 提交撤销）。
    pub routes0: std::collections::BTreeMap<String, Vec<(f32, f32)>>,
    /// Wire：拉线起点引脚 (元件下标, 引脚 id, 世界坐标)。
    pub pin: Option<(usize, String, (f32, f32))>,
}


/// 线拖拽的抓取方式：整段平移（垂直方向）或拐点自由移动。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WireGrab {
    /// 抓住第 i 段：水平段沿 y 平移、竖直段沿 x 平移
    Segment { idx: usize, horizontal: bool },
    /// 抓住第 i 个拐点：两轴自由移动，自动正交化
    Corner { idx: usize },
    /// 抓住线的端点（0 = 起点引脚，末点 = 终点引脚）：拖离引脚=脱线，拖到别的引脚=改接
    Endpoint { idx: usize },
}

/// 线拖拽状态：保存拖动前的完整折线，便于撤销与任意移动。
pub struct NetDrag {
    pub net: String,
    pub last: (f32, f32),
    /// 按下点（屏幕坐标）：小于阈值视为"点击"，不改走线
    pub press: (f32, f32),
    pub before: Option<Vec<(f32, f32)>>,
    /// 拖动开始时的原始折线（位移基于它计算，避免吸附跳动）
    pub origin: Vec<(f32, f32)>,
    /// 当前工作折线（= origin + 位移后正交化）
    #[allow(dead_code)]
    pub points: Vec<(f32, f32)>,
    pub grab: WireGrab,
    pub started: bool,
    /// 端点抓取时，端点下的引脚引用（脱线/改接作用对象）
    pub end_ref: Option<String>,
    /// 推挤快照：按下时可被推开的邻居网（端点拖拽为空）
    pub shove0: crate::app::shove_drag::ShoveSnap,
    /// 多端网（主干-分支渲染）的非端点拖拽：几何只由主干决定，不走 RouteDrag / 推挤
    pub multi: bool,
    /// 按在主干上时的主干快照（拖动基准 / Esc 恢复 / 撤销 before）；按在分支上为 None（拖动不改几何）
    pub trunk0: Option<crate::engine::Trunk>,
    /// 按下前该网是否已有显式主干记录（false 表示首次拖多端网时临时派生，Esc/撤销应移除）
    pub had_trunk: bool,
}

/// 统一拖拽会话：同一时刻 `Editor` 至多持有一个，由类型系统保证
/// “元件/框选/拉线”（`Drag`）与“既有连线改形”（`NetDrag`）互斥，取代此前两个并列 `Option` 字段的约定。
pub enum DragSession {
    /// 元件移动 / 框选 / 平移 / 从选择工具拉新线
    Element(Drag),
    /// 既有连线的拖拽改形（段/拐点/端点脱线改接）
    Net(NetDrag),
    /// 网名标签沿所属导线滑动（标签始终吸附在线上）
    Label(LabelDrag),
    /// 远程标签接线端口旗标拖动（自由吸附到网格，短线桩正交跟随）
    RemotePort(RemotePortDrag),
    /// 画布独立文本元素拖动
    Text(TextDrag),
    /// 模块分区框手绘 / 移动 / 右下角缩放
    Module(ModuleDrag),
}

/// 模块分区框拖拽模式：手绘新框、拖动边框平移、拖动右下角手柄缩放。
pub enum ModuleDrag {
    Draw {
        start_world: (f32, f32),
        cur_world: (f32, f32),
    },
    Move {
        idx: usize,
        press: (f32, f32),
        origin: (f32, f32),
        before: Vec<crate::model::scene::ModuleBox>,
        started: bool,
    },
    Resize {
        idx: usize,
        press: (f32, f32),
        origin_wh: (f32, f32),
        before: Vec<crate::model::scene::ModuleBox>,
        started: bool,
    },
}

/// 远程标签接线端口旗标拖拽状态。
pub struct RemotePortDrag {
    pub pin_ref: String,
    pub net: String,
    pub press: (f32, f32),
    pub origin: (f32, f32),
    pub before: Option<(f32, f32)>,
    pub started: bool,
}

/// 画布独立文本元素拖拽状态。
pub struct TextDrag {
    pub idx: usize,
    pub press: (f32, f32),
    pub origin: (f32, f32),
    pub before: Vec<crate::model::TextItem>,
    pub started: bool,
}

/// 网名标签拖拽状态。
pub struct LabelDrag {
    pub net: String,
    /// 按下点（屏幕坐标）：死区判定基准
    pub press: (f32, f32),
    /// 按下前的手动位置（None = 自动布局），Esc / 撤销恢复用
    pub before: Option<(f32, f32)>,
    pub started: bool,
}

impl DragSession {
    pub fn as_element(&self) -> Option<&Drag> {
        match self {
            DragSession::Element(d) => Some(d),
            DragSession::Net(_)
            | DragSession::Label(_)
            | DragSession::RemotePort(_)
            | DragSession::Text(_)
            | DragSession::Module(_) => None,
        }
    }

    pub fn as_net(&self) -> Option<&NetDrag> {
        match self {
            DragSession::Net(n) => Some(n),
            DragSession::Element(_)
            | DragSession::Label(_)
            | DragSession::RemotePort(_)
            | DragSession::Text(_)
            | DragSession::Module(_) => None,
        }
    }
}
