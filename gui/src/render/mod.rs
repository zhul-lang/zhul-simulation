//! 渲染层：Prim 指令、场景编译、标尺、SVG 预览、PDF 导出。

pub mod components;
pub mod label_layout;
pub mod pdf;
pub mod pixel_diff;
pub mod prim;
pub mod ruler;
pub mod surface;
pub mod svg;

pub use prim::{build_prims, net_color, paint_prims, rgba_u32};
#[allow(unused_imports)]
pub use prim::Prim;
#[allow(unused_imports)]
pub use svg::prims_to_svg;
pub use svg::render_svg_preview;
