//! 命令/撤销栈条目。

use crate::model::Element;

#[derive(Clone)]
pub enum UndoCmd {
    Move { idx: Vec<usize>, from: Vec<(f32, f32)>, to: Vec<(f32, f32)> },
    Add { idx: usize, elem: Element },
    Delete { idx: usize, elem: Element },
    Rotate { idx: usize, from: i32, to: i32 },
    /// 手动路由中点变化（拖拽连线）。
    Route { net: String, before: Option<Vec<(f32, f32)>>, after: Option<Vec<(f32, f32)>> },
    /// 元件参数（覆盖值）修改。
    Param { idx: usize, key: String, from: Option<f64>, to: Option<f64> },
    /// 图纸属性（尺寸/网格）。
    Sheet { before: crate::model::Sheet, after: crate::model::Sheet },
    /// 总线增删（整体快照）。
    Buses { before: Vec<crate::model::Bus>, after: Vec<crate::model::Bus> },
    /// 网络标签增删（整体快照）。
    Labels { before: Vec<crate::model::NetLabel>, after: Vec<crate::model::NetLabel> },
    /// 镜像（X/Y 轴）。
    Mirror { idx: Vec<usize>, from: Vec<bool>, to: Vec<bool> },
    /// 网名重命名。
    RenameNet { before: String, after: String },
    /// 连线状态整体快照（网表 + 手动走线 + 45° 标记）：连线/删网/脱线/改接统一用它，三者同进同退。
    Wiring { before: WiringState, after: WiringState },
    /// 单个多端网主干变化（拖主干 / 主干被推挤）。只动这一条网的 `net_trunks` 记录，
    /// 可以安全地和 `Route` 合进同一个 `Group`（整体 `Wiring` 快照会覆盖同组的走线变化）。
    Trunk { net: String, before: Option<crate::engine::Trunk>, after: Option<crate::engine::Trunk> },
    /// 网名标签沿线拖动后的位置（None = 自动布局）。
    LabelPos { net: String, before: Option<(f32, f32)>, after: Option<(f32, f32)> },
    /// 画布独立文本元素增删改移（整体快照）。
    Texts { before: Vec<crate::model::TextItem>, after: Vec<crate::model::TextItem> },
    /// 一次交互产生的多个命令（一步撤销，逆序回滚）。
    Group(Vec<UndoCmd>),
    /// 全部手动路由（自动布线命令）。
    RoutesAll {
        before: std::collections::BTreeMap<String, Vec<(f32, f32)>>,
        after: std::collections::BTreeMap<String, Vec<(f32, f32)>>,
    },
    /// 整场景快照（自动重编号 / 不连接标记 / 工程图框等原子变更）。
    SceneSnapshot { before: Box<crate::model::Scene>, after: Box<crate::model::Scene> },
}

/// 连线状态：网表、手动走线、45° 网集合。任何连线编辑都必须作为整体快照撤销，
/// 否则撤销只恢复网表、走线残留或丢失（`undo_tests.rs` 守护）。
#[derive(Clone, PartialEq, Default)]
pub struct WiringState {
    pub nets: std::collections::BTreeMap<String, Vec<String>>,
    pub routes: std::collections::BTreeMap<String, Vec<(f32, f32)>>,
    pub wire_45: std::collections::BTreeSet<String>,
    /// 多端网主干（与网表/走线一起快照，撤销时整体恢复）
    pub trunks: std::collections::BTreeMap<String, crate::engine::Trunk>,
}
