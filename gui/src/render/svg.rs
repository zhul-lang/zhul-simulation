//! 无窗口 SVG 预览（设计评审/CI 用；与画布共用 Prim 管道）。

use gpui_kit::{rgb, Rgba};

use crate::model::{Library, Scene};
use crate::render::prim::{build_prims, Prim};
use crate::theme as t;
// ── 无窗口 SVG 预览（设计评审/CI 用；与画布共用 Prim）────────────────
pub fn prims_to_svg(prims: &[Prim], viewport: (f32, f32, f32, f32)) -> String {
    let (vx, vy, vw, vh) = viewport;
    let mut s = String::new();
    s.push_str(&format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{vw}" height="{vh}" viewBox="{vx} {vy} {vw} {vh}"><rect x="{vx}" y="{vy}" width="{vw}" height="{vh}" fill="{}"/>"#,
        hex(&rgb(t::BG2()))
    ));
    for p in prims {
        match p {
            Prim::Rect { x, y, w, h, color } => {
                if *w <= 0.0 || *h <= 0.0 {
                    continue;
                }
                s.push_str(&format!(
                    r#"<rect x="{x:.1}" y="{y:.1}" width="{w:.1}" height="{h:.1}" fill="{}"/>"#,
                    hex(color)
                ));
            }
            Prim::Fill { pts, color } => {
                if pts.len() < 3 {
                    continue;
                }
                let d: Vec<String> = pts.iter().map(|p| format!("{:.1},{:.1}", p.0, p.1)).collect();
                s.push_str(&format!(
                    r#"<polygon points="{}" fill="{}" fill-opacity="{:.2}"/>"#,
                    d.join(" "),
                    hex(color),
                    color.a
                ));
            }
            Prim::Text { x, y, size, color, text } => {
                let esc = text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
                s.push_str(&format!(
                    r#"<text x="{x:.1}" y="{y:.1}" fill="{}" font-size="{size}" font-family="'PingFang SC','Helvetica Neue',Arial,sans-serif">{esc}</text>"#,
                    hex(color)
                ));
            }
            Prim::Stroke { pts, w, color, dashed, closed } => {
                if pts.len() < 2 {
                    continue;
                }
                let d: Vec<String> = pts.iter().map(|p| format!("{:.1},{:.1}", p.0, p.1)).collect();
                let dash = if *dashed { r#" stroke-dasharray="6 4""# } else { "" };
                let tag = if *closed { "polygon" } else { "polyline" };
                s.push_str(&format!(
                    r#"<{tag} points="{}" fill="none" stroke="{}" stroke-width="{w}"{dash} stroke-linejoin="round"/>"#,
                    d.join(" "),
                    hex(color)
                ));
            }
        }
    }
    s.push_str("</svg>\n");
    s
}

fn hex(c: &Rgba) -> String {
    let r = (c.r * 255.0).round() as u8;
    let g = (c.g * 255.0).round() as u8;
    let b = (c.b * 255.0).round() as u8;
    format!("#{r:02x}{g:02x}{b:02x}")
}

pub fn render_svg_preview(scene_path: &std::path::Path, roots: &std::path::Path, out: &std::path::Path) -> Result<(), String> {
    let lib = Library::load(roots);
    let scene = Scene::load(scene_path)?;
    let prims = build_prims(&crate::render::prim::PrimsInput {
        lib: &lib,
        scene: &scene,
        cam: (0.0, 0.0),
        zoom: 1.0,
        selected: &[],
        rubber: None,
        ghost: &[],
        wire_preview: None,
        values: None,
        pins: &Default::default(),
        nodes: &Default::default(),
        selected_nets: &[],
        hover_net: None,
        hover_pin: None,
        erc_marks: &[],
        probes: &[],
        show_grid: true,
        cull: false,
        segs: None,
        seg_index: None,
    });
    std::fs::write(out, prims_to_svg(&prims, (t::CANVAS_X, t::CANVAS_Y, t::CANVAS_W, t::CANVAS_H)))
        .map_err(|e| format!("写 {}: {e}", out.display()))
}

/// 把场景直接导出为 SVG（与画布共用 Prim 管线；供文件菜单「导出 SVG」）。
pub fn export_scene_svg(
    scene: &Scene,
    lib: &Library,
    out: &std::path::Path,
) -> Result<(), String> {
    let prims = sheet_prims(scene, lib);
    let viewport = (0.0, 0.0, scene.sheet.w.max(100.0), scene.sheet.h.max(100.0));
    let svg = prims_to_svg(&prims, viewport);
    std::fs::write(out, svg).map_err(|e| format!("写 SVG 失败：{e}"))
}

/// 导出用的整张图纸 Prim（SVG / PDF 共用）：相机原点、缩放 1、无选中/悬停/预览等交互态，
/// 只保留图纸本身的内容（元件、走线、标签、网格）。
///
/// 坐标系：`build_prims` 输出的是**窗口屏幕坐标**（世界坐标经 `w2s` 叠加了画布原点
/// `(CANVAS_X + RULER, CANVAS_Y + RULER)`）。导出视口是图纸世界坐标 `(0, 0, sheet.w, sheet.h)`，
/// 所以这里统一减去画布原点，把所有图元平移回世界坐标；否则整张图会向右下偏移 (250, 92)，
/// 右侧/底部内容被页面裁掉（守护测试：`cull_tests::sheet_export_prims_use_world_coordinates`）。
pub(crate) fn sheet_prims(scene: &Scene, lib: &Library) -> Vec<Prim> {
    let pins = Default::default();
    let nodes = Default::default();
    let prims = build_prims(&crate::render::prim::PrimsInput {
        lib,
        scene,
        cam: (0.0, 0.0),
        zoom: 1.0,
        selected: &[],
        rubber: None,
        ghost: &[],
        wire_preview: None,
        values: None,
        pins: &pins,
        nodes: &nodes,
        selected_nets: &[],
        hover_net: None,
        hover_pin: None,
        erc_marks: &[],
        probes: &[],
        show_grid: true,
        cull: false,
        segs: None,
        seg_index: None,
    });
    // cam = (0,0)、zoom = 1 时 w2s(w) = w + 画布原点，逆变换就是整体平移负的画布原点
    let mut out = translate_prims(prims, -(t::canvas_x() + t::RULER), -(t::canvas_y() + t::RULER));
    for item in &scene.texts {
        out.push(Prim::Text {
            x: item.x,
            y: item.y + item.style.font_size,
            size: item.style.font_size,
            color: rgb(item.style.color.unwrap_or_else(t::TEXT)),
            text: item.text.clone(),
        });
    }
    out
}

/// 把一组图元整体平移 (dx, dy)：只改位置坐标，线宽、字号、颜色等属性保持不变。
///
/// * `prims`：待平移的图元（按值接收，原地修改后返回，避免额外分配）。
/// * 返回：平移后的同一组图元。
fn translate_prims(mut prims: Vec<Prim>, dx: f32, dy: f32) -> Vec<Prim> {
    for p in &mut prims {
        match p {
            // 折线 / 填充多边形：逐点平移
            Prim::Stroke { pts, .. } | Prim::Fill { pts, .. } => {
                for q in pts.iter_mut() {
                    q.0 += dx;
                    q.1 += dy;
                }
            }
            // 矩形与文字：只有锚点位置需要平移（宽高 / 字号与坐标系原点无关）
            Prim::Rect { x, y, .. } | Prim::Text { x, y, .. } => {
                *x += dx;
                *y += dy;
            }
        }
    }
    prims
}
