#![allow(dead_code)] // 引擎是独立算法层：部分 API 供测试/外部复用

//! Schematic Routing Engine —— 与 UI/渲染完全解耦的原理图布线引擎。
//!
//! 设计参考 KiCad / Horizon EDA / OpenPCB 的交互式布线：
//! * 网格吸附（grid snapping）
//! * 曼哈顿正交布线（Manhattan routing）
//! * A* 避障（障碍 = 元件包围盒 + 间距）
//! * 连接图 + 并查集（连通性判断）
//! * 线段编辑（拖段/拖拐点/插入拐点，保持正交）
//! * 空间索引（R-tree 的简化：均匀网格索引）
//! * 推挤布线（拖线时把平行邻居推到安全间距外，单遍）
//!
//! 本模块**不依赖 GPUI**，只做几何/图算法，可单独测试或抽成 crate。

pub mod dsu;
pub mod edit;
pub mod geom;
pub mod index;
pub mod router;
pub mod seg_index;
pub mod shove;
pub mod topology;

#[allow(unused_imports)] // 引擎 API：GUI 只用一部分，其余留给测试/后续/外部复用
pub use dsu::{Connectivity, UnionFind};
#[allow(unused_imports)]
pub use edit::{RouteEditor, RouteDrag};
#[allow(unused_imports)]
pub use geom::{count_bends, dist_to_segment, orthogonalize, simplify, snap, Point, Rect};
#[allow(unused_imports)]
pub use index::RectIndex;
pub use seg_index::SegIndex;
pub use router::{route_manhattan, route_or_elbow, RouteOptions};
#[allow(unused_imports)]
pub use shove::{segment_shift, shove, shove_cascade, ShoveParams, Shoved};
// 多端网主干-分支拓扑（P1-4）
pub use topology::{auto_trunk, trunk_branch, Trunk, TrunkAxis, TrunkLayout};

#[cfg(test)]
mod tests;
