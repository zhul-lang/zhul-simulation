//! 左侧器件库（搜索 + 真实矢量符号微缩图预览 + 引脚数标签 + 拖拽/点击放置）。

use gpui_kit::{Bounds, PathBuilder, Pixels, fill, point};

use crate::model::{rotate, Layer, Symbol};
use crate::prelude::*;
use crate::render::{paint_prims, Prim};

fn preview_fill_tri(w: &mut Window, pts: [(f32, f32); 3], color: u32, alpha: f32) {
    let cx = (pts[0].0 + pts[1].0 + pts[2].0) * (1.0 / 3.0);
    let cy = (pts[0].1 + pts[1].1 + pts[2].1) * (1.0 / 3.0);
    let bleed = 0.40f32;
    let exp = pts.map(|(x, y)| {
        let dx = x - cx;
        let dy = y - cy;
        let d = dx.hypot(dy).max(1e-3);
        (x + dx / d * bleed, y + dy / d * bleed)
    });
    let mut pb = PathBuilder::fill();
    pb.move_to(point(px(exp[0].0), px(exp[0].1)));
    pb.line_to(point(px(exp[1].0), px(exp[1].1)));
    pb.line_to(point(px(exp[2].0), px(exp[2].1)));
    pb.close();
    if let Ok(path) = pb.build() {
        let mut c: gpui_kit::Hsla = rgb(color).into();
        c.a = alpha;
        w.paint_path(path, c);
    }
}

fn preview_fill_quad(w: &mut Window, pts: [(f32, f32); 4], color: u32, alpha: f32) {
    let mut pb = PathBuilder::fill();
    pb.move_to(point(px(pts[0].0), px(pts[0].1)));
    pb.line_to(point(px(pts[1].0), px(pts[1].1)));
    pb.line_to(point(px(pts[2].0), px(pts[2].1)));
    pb.line_to(point(px(pts[3].0), px(pts[3].1)));
    pb.close();
    if let Ok(path) = pb.build() {
        let mut c: gpui_kit::Hsla = rgb(color).into();
        c.a = alpha;
        w.paint_path(path, c);
    }
}

fn preview_stroke_line(w: &mut Window, a: (f32, f32), b: (f32, f32), width: f32, color: u32, alpha: f32) {
    let mut pb = PathBuilder::stroke(px(width.max(1.0)));
    pb.move_to(point(px(a.0), px(a.1)));
    pb.line_to(point(px(b.0), px(b.1)));
    if let Ok(path) = pb.build() {
        let mut c: gpui_kit::Hsla = rgb(color).into();
        c.a = alpha;
        w.paint_path(path, c);
    }
}

fn preview_shade_rgb(rgb_hex: u32, factor: f32) -> u32 {
    let r = (((rgb_hex >> 16) & 0xFF) as f32 * factor).clamp(0.0, 255.0) as u32;
    let g = (((rgb_hex >> 8) & 0xFF) as f32 * factor).clamp(0.0, 255.0) as u32;
    let b = ((rgb_hex & 0xFF) as f32 * factor).clamp(0.0, 255.0) as u32;
    (r << 16) | (g << 8) | b
}

/// 把组件包的真实 `Symbol` 缩放居中编译成缩略图绘制指令（36×26 逻辑像素）。
fn symbol_thumbnail_prims(sym: &Symbol, w: f32, h: f32) -> Vec<Prim> {
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for g in &sym.graphic {
        for &(x, y) in &g.points {
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
        }
    }
    for pin in &sym.pins {
        if pin.hidden {
            continue;
        }
        let len = if pin.length > 0.0 { pin.length } else { 12.0 };
        let dir = rotate((len, 0.0), pin.rotation);
        for (x, y) in [pin.at, (pin.at.0 + dir.0, pin.at.1 + dir.1)] {
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
        }
    }
    if !min_x.is_finite() {
        return Vec::new();
    }
    let bw = (max_x - min_x).max(1.0);
    let bh = (max_y - min_y).max(1.0);
    let pad = 4.0;
    let s = ((w - pad * 2.0) / bw).min((h - pad * 2.0) / bh);
    let cx = (min_x + max_x) * 0.5;
    let cy = (min_y + max_y) * 0.5;
    let map = |p: (f32, f32)| (w * 0.5 + (p.0 - cx) * s, h * 0.5 + (p.1 - cy) * s);

    let mut out = Vec::new();
    for g in &sym.graphic {
        if g.points.len() >= 3 && g.closed && g.layer == Layer::Body {
            let pts: Vec<(f32, f32)> = g.points.iter().map(|p| map(*p)).collect();
            let mut c = rgb(t::ACCENT());
            c.a = 0.14;
            out.push(Prim::Fill { pts, color: c });
        }
    }
    for g in &sym.graphic {
        if g.points.len() < 2 {
            continue;
        }
        let color = match g.layer {
            Layer::Body => rgb(t::BODY()),
            Layer::Background => rgb(t::LINE2()),
            Layer::Foreground => rgb(t::SIGNAL()),
        };
        let pts: Vec<(f32, f32)> = g.points.iter().map(|p| map(*p)).collect();
        out.push(Prim::Stroke { pts, w: 1.4, color, dashed: false, closed: g.closed });
    }
    for pin in &sym.pins {
        if pin.hidden {
            continue;
        }
        let len = if pin.length > 0.0 { pin.length } else { 12.0 };
        let dir = rotate((len, 0.0), pin.rotation);
        let a = map(pin.at);
        let b = map((pin.at.0 + dir.0, pin.at.1 + dir.1));
        out.push(Prim::Stroke { pts: vec![a, b], w: 1.2, color: rgb(t::PIN_PAD()), dashed: false, closed: false });
    }
    out
}

pub(crate) fn library_group_of(cat: &str, id: &str, dir: &str) -> String {
    let c = cat.trim().to_ascii_lowercase();
    if c == "mcu" || dir.starts_with("mcu.") {
        "微控制器 MCU".into()
    } else if c == "instrument" || id.starts_with("instrument.") {
        "协议仿真与仪器".into()
    } else if c == "display" || dir == "ov2640" {
        "显示与视觉".into()
    } else if c == "sensor" {
        "传感器".into()
    } else if c == "audio" {
        "音频外设".into()
    } else if matches!(c.as_str(), "comms" | "rf" | "wireless") {
        "通信与无线".into()
    } else if matches!(c.as_str(), "interface" | "io" | "logic" | "memory" | "analog") {
        "逻辑与接口".into()
    } else if matches!(c.as_str(), "input" | "interactive" | "indicator") {
        "交互与指示".into()
    } else if matches!(c.as_str(), "semiconductor" | "isolation") {
        "分立半导体".into()
    } else if matches!(c.as_str(), "power" | "actuator") || id == "passive.dc_source" {
        "电源管理".into()
    } else if c == "connector" {
        "接插件".into()
    } else if c.is_empty() || matches!(c.as_str(), "passive" | "protection") {
        "基础无源器件".into()
    } else {
        // 第三方上传的自定义分类：直接按 component.yaml 的 category 原样建组
        cat.trim().to_string()
    }
}

impl Editor {
    pub(crate) fn library(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let lang = self.settings.lang();
        let query = self.ui.search.read(cx).value().to_string().to_lowercase();
        let theme_id: u8 = match self.settings.theme() {
            crate::theme::ThemeKind::Dark => 0,
            crate::theme::ThemeKind::Light => 1,
            crate::theme::ThemeKind::HighContrast => 2,
        };
        const GROUP_ORDER: &[&str] = &[
            "微控制器 MCU",
            "基础无源器件",
            "分立半导体",
            "电源管理",
            "显示与视觉",
            "传感器",
            "通信与无线",
            "逻辑与接口",
            "音频外设",
            "交互与指示",
            "接插件",
            "协议仿真与仪器",
        ];
        // 先只收集索引与展示元数据，折叠分组零开销跳过缩略图与 DOM 构造
        let mut grouped: std::collections::BTreeMap<String, Vec<usize>> = std::collections::BTreeMap::new();
        for (idx, p) in self.lib.packages.iter().enumerate() {
            if !query.is_empty() {
                let disp = p.display_name(lang).to_lowercase();
                let zh = p.display_name(crate::app::settings::Lang::Zh).to_lowercase();
                if !(disp.contains(&query)
                    || zh.contains(&query)
                    || p.name.to_lowercase().contains(&query)
                    || p.id.to_lowercase().contains(&query)
                    || p.dir.to_lowercase().contains(&query)
                    || p.category.to_lowercase().contains(&query))
                {
                    continue;
                }
            }
            let g = library_group_of(&p.category, &p.id, &p.dir);
            grouped.entry(g).or_default().push(idx);
        }
        // 内置标准分类按固定顺序排列，第三方自定义分类自动追加在后
        let mut ordered_keys: Vec<String> = GROUP_ORDER
            .iter()
            .filter(|&&k| grouped.contains_key(k))
            .map(|&k| k.to_string())
            .collect();
        for k in grouped.keys() {
            if !GROUP_ORDER.contains(&k.as_str()) {
                ordered_keys.push(k.clone());
            }
        }
        let mut list = div().flex().flex_col().gap_1();
        for g_key in ordered_keys {
            let Some(indices) = grouped.remove(&g_key) else { continue };
            if indices.is_empty() {
                continue;
            }
            // 默认全部收起：仅在用户主动展开或输入搜索词时展开
            let expanded = !query.is_empty() || self.lib_expanded.contains(&g_key);
            let count = indices.len();
            let g_label = GROUP_ORDER
                .iter()
                .find(|&&k| k == g_key)
                .map(|&k| self.t(k).to_string())
                .unwrap_or_else(|| g_key.clone());
            let g_key_click = g_key.clone();
            list = list.child(
                div()
                    .px_2()
                    .py(px(4.0))
                    .mt(px(2.0))
                    .rounded(px(t::R_SM))
                    .bg(rgb(t::BG2()))
                    .flex()
                    .items_center()
                    .justify_between()
                    .cursor(gpui_kit::CursorStyle::PointingHand)
                    .hover(|s| s.bg(rgb(t::BG3())))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev: &MouseDownEvent, _w, cx| {
                            if !this.lib_expanded.remove(&g_key_click) {
                                this.lib_expanded.insert(g_key_click.clone());
                            }
                            cx.notify();
                        }),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .text_size(px(t::fs(t::FS_XS)))
                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                            .text_color(rgb(t::TEXT2()))
                            .child(if expanded { "▾" } else { "▸" })
                            .child(g_label),
                    )
                    .child(div().text_size(px(t::fs(t::FS_XS))).text_color(rgb(t::TEXT3())).child(format!("{count}"))),
            );
            if !expanded {
                continue;
            }
            for idx in indices {
                let (dir, name, id, pin_count, thumb_prims) = {
                    let p = &self.lib.packages[idx];
                    let dir = p.dir.clone();
                    let name = p.display_name(lang);
                    let id = p.id.clone();
                    let pin_count = p.pins.len();
                    let prims = self
                        .lib_thumb_cache
                        .entry((dir.clone(), theme_id))
                        .or_insert_with(|| std::sync::Arc::new(symbol_thumbnail_prims(&p.symbol, 36.0, 26.0)))
                        .clone();
                    (dir, name, id, pin_count, prims)
                };
            let d = dir.clone();
            let drag_name = name.clone();
            let thumb = div()
                .w(px(36.0))
                .h(px(26.0))
                .flex_shrink_0()
                .rounded(px(t::R_SM))
                .bg(rgb(t::BG0()))
                .border_1()
                .border_color(rgb(t::LINE()))
                .overflow_hidden()
                .child(
                    canvas(|_, _, _| {}, move |bounds, _, window: &mut Window, _| {
                        let ox = f32::from(bounds.origin.x);
                        let oy = f32::from(bounds.origin.y);
                        let shifted: Vec<Prim> = thumb_prims
                            .iter()
                            .map(|p| match p {
                                Prim::Stroke { pts, w, color, dashed, closed } => Prim::Stroke {
                                    pts: pts.iter().map(|(x, y)| (x + ox, y + oy)).collect(),
                                    w: *w,
                                    color: *color,
                                    dashed: *dashed,
                                    closed: *closed,
                                },
                                Prim::Fill { pts, color } => Prim::Fill {
                                    pts: pts.iter().map(|(x, y)| (x + ox, y + oy)).collect(),
                                    color: *color,
                                },
                                Prim::Rect { x, y, w, h, color } => Prim::Rect { x: x + ox, y: y + oy, w: *w, h: *h, color: *color },
                                Prim::Text { x, y, size, color, text } => Prim::Text { x: x + ox, y: y + oy, size: *size, color: *color, text: text.clone() },
                            })
                            .collect();
                        paint_prims(window, &shifted);
                    })
                    .size_full(),
                );
            let is_sel = self.lib_selected.as_deref() == Some(dir.as_str());
            let obj_rel_click = self.lib.packages[idx]
                .model_3d
                .as_ref()
                .map(|m| format!("components/{}/{}", dir, m.file));
            let col_click = self.lib.packages[idx]
                .model_3d
                .as_ref()
                .and_then(|m| u32::from_str_radix(m.color.trim().trim_start_matches('#'), 16).ok())
                .unwrap_or(0x334155);
            list = list.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_2()
                    .py_1()
                    .rounded(px(t::R_SM))
                    .border_1()
                    .bg(if is_sel { gpui_kit::Hsla::from(rgb(t::ACCENT_SOFT())) } else { gpui_kit::transparent_black() })
                    .border_color(if is_sel { gpui_kit::Hsla::from(rgb(t::ACCENT())) } else { gpui_kit::transparent_black() })
                    .hover(|s| s.bg(rgb(t::BG3())).border_color(rgb(t::LINE2())))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener({
                            let d = d.clone();
                            let drag_name = drag_name.clone();
                            let obj_rel_click = obj_rel_click.clone();
                            move |this, _ev: &MouseDownEvent, _w, cx| {
                                if this.lib_selected.as_deref() != Some(d.as_str()) {
                                    this.lib_selected = Some(d.clone());
                                    this.lib_preview_variant = None;
                                }
                                this.ensure_mesh_cached(&d, obj_rel_click.as_deref(), col_click);
                                this.lib_drag = Some(d.clone());
                                this.status = this.t_fmt("拖到画布放置 {}", &[&drag_name]);
                                cx.notify();
                            }
                        }),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .items_center()
                            .gap_2()
                            .child(thumb)
                            .child(
                                div()
                                    .flex()
                                    .flex_1()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .flex_col()
                                    .child(
                                        div()
                                            .overflow_hidden()
                                            .whitespace_nowrap()
                                            .text_ellipsis()
                                            .text_size(px(t::fs(t::FS_BASE)))
                                            .text_color(rgb(t::TEXT()))
                                            .child(name.clone()),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .min_w_0()
                                            .overflow_hidden()
                                            .gap_1()
                                            .child(
                                                div()
                                                    .min_w_0()
                                                    .overflow_hidden()
                                                    .whitespace_nowrap()
                                                    .text_ellipsis()
                                                    .text_size(px(t::fs(t::FS_XS)))
                                                    .text_color(rgb(t::TEXT3()))
                                                    .child(id),
                                            )
                                            .child(
                                                div()
                                                    .flex_shrink_0()
                                                    .px_1()
                                                    .rounded(px(3.0))
                                                    .bg(rgb(t::BG0()))
                                                    .text_size(px(9.5))
                                                    .text_color(rgb(t::TEXT3()))
                                                    .child(format!("{pin_count}P")),
                                            ),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .id(ElementId::Name(SharedString::from(format!("place-{dir}"))))
                            .role(Role::Button)
                            .aria_label(format!("{} {}", self.t("放置"), name))
                            .flex_shrink_0()
                            .ml_1()
                            .px_1()
                            .rounded(px(t::R_SM))
                            .text_color(rgb(t::TEXT3()))
                            .cursor_pointer()
                            .hover(|s| s.text_color(rgb(t::ACCENT())).bg(rgb(t::ACCENT_SOFT())))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _ev: &MouseDownEvent, _w, cx| {
                                    // 阻止冒泡到父行（避免同时触发 lib_drag 导致下一次点画布又多放一个元件）
                                    cx.stop_propagation();
                                    this.lib_drag = None;
                                    // 优先放在光标处（画布内），否则放在可视画布中心
                                    let at = this.hover.unwrap_or_else(|| {
                                        this.s2w((
                                            Self::content_x() + t::canvas_w() * 0.5,
                                            Self::content_y() + t::canvas_h() * 0.5,
                                        ))
                                    });
                                    this.add_package(&d, at, cx);
                                    this.tool = crate::app::types::Tool::Select;
                                    cx.notify();
                                }),
                            )
                            .child("+"),
                    ),
            );
            }
        }
        div()
            .w(px(self.left_w))
            .h_full()
            .flex()
            .flex_col()
            .bg(rgb(t::BG1()))
            .border_r_1()
            .border_color(rgb(t::LINE()))
            .child(
                div()
                    .px_2()
                    .h(px(30.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .border_b_1()
                    .border_color(rgb(t::LINE()))
                    .child(div().text_size(px(t::fs(t::FS_SM))).text_color(rgb(t::TEXT2())).child(self.t("器件库")))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(
                                div()
                                    .id("import-pkg")
                                    .px_1()
                                    .rounded(px(t::R_SM))
                                    .text_size(px(t::fs(t::FS_XS)))
                                    .text_color(rgb(t::TEXT3()))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(rgb(t::BG3())).text_color(rgb(t::TEXT())))
                                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _ev: &MouseDownEvent, _w, cx| {
                                        cx.stop_propagation();
                                        this.pick_and_import_component_package(cx);
                                    }))
                                    .child(self.t("导入")),
                            )
                            .child(
                                div()
                                    .id("reload-lib")
                                    .px_1()
                                    .rounded(px(t::R_SM))
                                    .text_size(px(t::fs(t::FS_XS)))
                                    .text_color(rgb(t::TEXT3()))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(rgb(t::BG3())).text_color(rgb(t::TEXT())))
                                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _ev: &MouseDownEvent, _w, cx| {
                                        cx.stop_propagation();
                                        this.reload_component_library(cx);
                                    }))
                                    .child(self.t("重载")),
                            )
                            .when(!self.lib_expanded.is_empty(), |d| {
                                let lbl = self.t("收起");
                                d.child(
                                    div()
                                        .px_1()
                                        .rounded(px(t::R_SM))
                                        .text_size(px(t::fs(t::FS_XS)))
                                        .text_color(rgb(t::TEXT3()))
                                        .cursor_pointer()
                                        .hover(|s| s.bg(rgb(t::BG3())).text_color(rgb(t::TEXT())))
                                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _ev: &MouseDownEvent, _w, cx| {
                                            this.lib_expanded.clear();
                                            cx.notify();
                                        }))
                                        .child(lbl),
                                )
                            })
                            .child(div().text_size(px(t::fs(t::FS_XS))).text_color(rgb(t::TEXT3())).child(format!("{}", self.lib.packages.len())))
                            .child(
                                div()
                                    .id("close-library")
                                    .px_1()
                                    .rounded(px(t::R_SM))
                                    .text_size(px(t::fs(t::FS_SM)))
                                    .text_color(rgb(t::TEXT3()))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(rgb(t::BG3())).text_color(rgb(t::TEXT())))
                                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _ev: &MouseDownEvent, _w, cx| {
                                        this.toggle_library(cx);
                                    }))
                                    .child("×"),
                            ),
                    ),
            )
            .child(
                div().px_2().py_2().child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .px_2()
                        .h(px(26.0))
                        .rounded(px(t::R_SM))
                        .bg(rgb(t::BG0()))
                        .border_1()
                        .border_color(rgb(t::LINE()))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _ev: &MouseDownEvent, _w, cx| {
                                if this.editing_field.is_some() {
                                    this.commit_field_edit(cx);
                                }
                                cx.stop_propagation();
                            }),
                        )
                        .child(self.icon(gpui_kit::assets::IconName::Search, 13.0))
                        .child(div().flex_1().child(gpui_kit::base::input::Input::new(&self.ui.search))),
                ),
            )
            .child(div().id("library-scroll").flex_1().min_h_0().px_2().overflow_y_scroll().child(list))
            .when_some(self.lib_selected.clone(), |d, sel_dir| {
                d.child(self.library_preview_card(&sel_dir, cx))
            })
            .when(self.lib_selected.is_none(), |d| {
                d.child(
                    div()
                        .px_3()
                        .py_2()
                        .text_size(px(t::fs(t::FS_XS)))
                        .text_color(rgb(t::TEXT3()))
                        .border_t_1()
                        .border_color(rgb(t::LINE()))
                        .child(self.t("点击器件可预览原理图 / PCB / 3D")),
                )
            })
    }

    /// 左侧器件库底部 3-in-1 预览卡片：实时矢量查看 原理图符号 / PCB 焊盘封装 / 3D 矢量模型，支持封装变体切换与一键添加。
    fn library_preview_card(&mut self, sel_dir: &str, cx: &mut Context<Self>) -> impl IntoElement {
        let lang = self.settings.lang();
        let Some(pkg) = self.lib.packages.iter().find(|p| p.dir == sel_dir).cloned() else {
            return div().into_any_element();
        };
        let disp_name = pkg.display_name(lang);
        let active_tab = self.lib_preview_tab;
        let yaw = self.lib_preview_yaw;
        let selected_var = self.lib_preview_variant.clone();

        // 解析当前预览的 PCB 焊盘、板体尺寸与变体列表
        let mut variants: Vec<String> = Vec::new();
        let mut fp_name = String::new();
        let lcsc = String::new();
        let mut body_mm = [6.0f32, 4.0f32];
        let mut size_3d = pkg
            .model_3d
            .as_ref()
            .map(|m| m.size_mm)
            .unwrap_or([6.0, 4.0, 1.6]);
        let color_3d = pkg
            .model_3d
            .as_ref()
            .and_then(|m| u32::from_str_radix(m.color.trim().trim_start_matches('#'), 16).ok())
            .unwrap_or(0x334155);
        // (x, y, w, h, is_bottom, drill_mm)
        let mut pads: Vec<(f32, f32, f32, f32, bool, f32)> = Vec::new();

        if let Some(pcb) = &pkg.pcb {
            variants = pcb.variants.iter().map(|v| v.footprint.clone()).collect();
            if let Some(var) = selected_var
                .as_deref()
                .and_then(|vn| pcb.variants.iter().find(|v| v.footprint == vn))
            {
                fp_name = var.footprint.clone();
                body_mm = var.body_mm;
                if let Some(s3) = var.size_3d_mm {
                    size_3d = s3;
                }
                for pd in &var.pads {
                    pads.push((pd.x, pd.y, pd.w, pd.h, pd.layer.eq_ignore_ascii_case("bottom"), pd.drill));
                }
            } else {
                fp_name = pcb.footprint.clone();
                body_mm = pcb.body_mm;
                for pd in &pcb.pads {
                    pads.push((pd.x, pd.y, pd.w, pd.h, pd.layer.eq_ignore_ascii_case("bottom"), pd.drill));
                }
            }
        } else if let Some((fp_real, bw, bh, mcu_pads, sz3)) = crate::app::pcb_view::load_mcu_real_footprint(
            &self.roots,
            &pkg.dir,
            &std::collections::BTreeMap::new(),
        ) {
            fp_name = fp_real;
            body_mm = [bw, bh];
            size_3d = sz3;
            for pd in mcu_pads {
                pads.push((pd.x, pd.y, pd.w, pd.h, pd.layer == zs_pcb::PadLayer::Bottom, pd.drill_mm));
            }
        }

        let base_mesh = self.pcb.mesh_cache.get(sel_dir).cloned();
        let pad_xys: Vec<(f32, f32)> = pads.iter().map(|p| (p.0, p.1)).collect();
        let conn_mesh = zs_pcb::connectors::ConnectorKind::detect_from_name(&fp_name).map(|kind| {
            let pcb_pads: Vec<zs_pcb::PcbPad> = pads
                .iter()
                .enumerate()
                .map(|(i, &(px, py, pw, ph, is_bot, drill))| zs_pcb::PcbPad {
                    pin: format!("p{}", i + 1),
                    net: String::new(),
                    x: px,
                    y: py,
                    w: pw,
                    h: ph,
                    layer: if drill > 0.05 {
                        zs_pcb::PadLayer::Through
                    } else if is_bot {
                        zs_pcb::PadLayer::Bottom
                    } else {
                        zs_pcb::PadLayer::Top
                    },
                    drill_mm: drill,
                    slot_len_mm: 0.0,
                })
                .collect();
            std::rc::Rc::new(crate::app::pcb_view::build_connector_mesh_3d(kind, body_mm, &pcb_pads))
        });
        let mesh_opt = conn_mesh
            .or_else(|| {
                crate::app::pcb_view::build_variant_mesh_3d(
                    &fp_name,
                    body_mm,
                    size_3d,
                    &pad_xys,
                    base_mesh.as_deref(),
                )
                .map(std::rc::Rc::new)
            })
            .or(base_mesh);
        let sym_clone = pkg.symbol.clone();
        let pad_count = pads.len();
        let pads_for_pcb = pads.clone();
        let pads_for_3d = pads;
        let dir_add = sel_dir.to_string();
        let dir_add_pcb = sel_dir.to_string();
        let var_for_add = selected_var.clone();

        let tab_btn = |id: &'static str, label: String, tab_idx: u8, active: bool, cx: &mut Context<Self>| {
            div()
                .id(id)
                .flex_1()
                .py(px(3.0))
                .rounded(px(t::R_SM))
                .text_center()
                .text_size(px(t::fs(t::FS_XS)))
                .cursor_pointer()
                .bg(if active { rgb(t::ACCENT()) } else { rgb(t::BG2()) })
                .text_color(if active { rgb(0xffffff) } else { rgb(t::TEXT2()) })
                .hover(|s| if active { s } else { s.bg(rgb(t::BG3())).text_color(rgb(t::TEXT())) })
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _ev: &MouseDownEvent, _w, cx| {
                        cx.stop_propagation();
                        this.lib_preview_tab = tab_idx;
                        cx.notify();
                    }),
                )
                .child(label)
        };

        let meta_txt = if !fp_name.is_empty() {
            if !lcsc.is_empty() {
                format!("{fp_name} · {lcsc}")
            } else {
                format!("{fp_name} · {pad_count}P")
            }
        } else {
            format!("{}P", pkg.pins.len())
        };

        let preview_canvas = div()
            .id("lib-preview-canvas")
            .relative()
            .w_full()
            .h(px(138.0))
            .rounded(px(t::R_SM))
            .border_1()
            .border_color(rgb(t::LINE()))
            .overflow_hidden()
            .bg(if active_tab == 0 {
                rgb(t::BG0())
            } else if active_tab == 1 {
                rgb(0x0b111b)
            } else {
                rgb(0x0d1422)
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &MouseDownEvent, _w, cx| {
                    cx.stop_propagation();
                    if this.lib_preview_tab == 2 {
                        this.lib_preview_drag = Some(f32::from(ev.position.x));
                    }
                }),
            )
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _w, cx| {
                if let Some(px0) = this.lib_preview_drag {
                    let nx = f32::from(ev.position.x);
                    this.lib_preview_yaw += (nx - px0) * 0.015;
                    this.lib_preview_drag = Some(nx);
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _ev: &MouseUpEvent, _w, _cx| {
                    this.lib_preview_drag = None;
                }),
            )
            .child(
                canvas(|_, _, _| {}, move |bounds: Bounds<Pixels>, _, w: &mut Window, _| {
                    let ox = f32::from(bounds.origin.x);
                    let oy = f32::from(bounds.origin.y);
                    let cw = f32::from(bounds.size.width).max(40.0);
                    let ch = f32::from(bounds.size.height).max(40.0);

                    if active_tab == 0 {
                        // 1) 原理图符号高精矢量预览
                        let prims = symbol_thumbnail_prims(&sym_clone, cw, ch);
                        let shifted: Vec<Prim> = prims
                            .into_iter()
                            .map(|p| match p {
                                Prim::Stroke { pts, w, color, dashed, closed } => Prim::Stroke {
                                    pts: pts.into_iter().map(|(x, y)| (x + ox, y + oy)).collect(),
                                    w: (w * 1.15).max(1.4),
                                    color,
                                    dashed,
                                    closed,
                                },
                                Prim::Fill { pts, color } => Prim::Fill {
                                    pts: pts.into_iter().map(|(x, y)| (x + ox, y + oy)).collect(),
                                    color,
                                },
                                Prim::Rect { x, y, w, h, color } => Prim::Rect { x: x + ox, y: y + oy, w, h, color },
                                Prim::Text { x, y, size, color, text } => Prim::Text { x: x + ox, y: y + oy, size, color, text },
                            })
                            .collect();
                        paint_prims(w, &shifted);
                    } else if active_tab == 1 {
                        // 2) PCB 封装真实焊盘 + 丝印框矢量预览
                        let mut min_x = -body_mm[0] * 0.5;
                        let mut max_x = body_mm[0] * 0.5;
                        let mut min_y = -body_mm[1] * 0.5;
                        let mut max_y = body_mm[1] * 0.5;
                        for &(px0, py0, pw, ph, _, _) in &pads_for_pcb {
                            min_x = min_x.min(px0 - pw * 0.5);
                            max_x = max_x.max(px0 + pw * 0.5);
                            min_y = min_y.min(py0 - ph * 0.5);
                            max_y = max_y.max(py0 + ph * 0.5);
                        }
                        let span_x = (max_x - min_x).max(1.0);
                        let span_y = (max_y - min_y).max(1.0);
                        let scale = ((cw - 28.0) / span_x).min((ch - 28.0) / span_y).clamp(1.5, 42.0);
                        let pcx = (min_x + max_x) * 0.5;
                        let pcy = (min_y + max_y) * 0.5;
                        let to_s = |x: f32, y: f32| (ox + cw * 0.5 + (x - pcx) * scale, oy + ch * 0.5 + (y - pcy) * scale);

                        // 绿色阻焊基板底框
                        let bx0 = ox + cw * 0.5 - (span_x * 0.5 + 1.2) * scale;
                        let by0 = oy + ch * 0.5 - (span_y * 0.5 + 1.2) * scale;
                        let bw_px = (span_x + 2.4) * scale;
                        let bh_px = (span_y + 2.4) * scale;
                        w.paint_quad(fill(
                            Bounds { origin: point(px(bx0), px(by0)), size: gpui_kit::size(px(bw_px), px(bh_px)) },
                            rgb(0x10281c),
                        ));
                        // 封装丝印外框
                        let (sx0, sy0) = to_s(-body_mm[0] * 0.5, -body_mm[1] * 0.5);
                        let (sx1, sy1) = to_s(body_mm[0] * 0.5, body_mm[1] * 0.5);
                        for (a, b) in [((sx0, sy0), (sx1, sy0)), ((sx1, sy0), (sx1, sy1)), ((sx1, sy1), (sx0, sy1)), ((sx0, sy1), (sx0, sy0))] {
                            preview_stroke_line(w, a, b, 1.3, 0xe2e8f0, 0.9);
                        }
                        // 金色焊盘 + 钻孔
                        for &(px0, py0, pw, ph, is_bot, drill) in &pads_for_pcb {
                            let (cxp, cyp) = to_s(px0, py0);
                            let pw_px = (pw * scale).max(2.5);
                            let ph_px = (ph * scale).max(2.5);
                            w.paint_quad(fill(
                                Bounds {
                                    origin: point(px(cxp - pw_px * 0.5), px(cyp - ph_px * 0.5)),
                                    size: gpui_kit::size(px(pw_px), px(ph_px)),
                                },
                                rgb(if is_bot { 0x60a5fa } else { 0xeab308 }),
                            ));
                            if drill > 0.05 {
                                let d_px = (drill * scale).max(1.8);
                                w.paint_quad(fill(
                                    Bounds {
                                        origin: point(px(cxp - d_px * 0.5), px(cyp - d_px * 0.5)),
                                        size: gpui_kit::size(px(d_px), px(d_px)),
                                    },
                                    rgb(0x0b111b),
                                ));
                            }
                        }
                    } else {
                        // 3) 3D 矢量 OBJ 模型交互预览（含底座绿板与金色焊盘）
                        let pitch = 0.78f32;
                        let (sy, cy) = yaw.sin_cos();
                        let (sp, cp) = pitch.sin_cos();
                        let ref_sz = mesh_opt
                            .as_ref()
                            .map(|m| m.size_mm[0].max(m.size_mm[1]).max(m.size_mm[2]))
                            .unwrap_or_else(|| size_3d[0].max(size_3d[1]).max(size_3d[2]))
                            .max(1.2);
                        let z_scale = (cw.min(ch) * 0.62 / ref_sz).clamp(2.0, 48.0);
                        let cam_d = ref_sz * 4.5 + 30.0;
                        let cx_s = ox + cw * 0.5;
                        let cy_s = oy + ch * 0.56;
                        let proj = |x: f32, y: f32, z: f32| -> ((f32, f32), f32) {
                            let rx = x * cy - y * sy;
                            let ry = x * sy + y * cy;
                            let sy2 = ry * cp - z * sp;
                            let cz = ry * sp + z * cp;
                            let persp = cam_d / (cam_d - cz).max(10.0);
                            ((cx_s + rx * z_scale * persp, cy_s + sy2 * z_scale * persp), cz)
                        };

                        // 底部迷你 FR-4 基板
                        let bh = ref_sz * 0.72;
                        let bpts = [
                            proj(-bh, -bh, 0.0).0,
                            proj(bh, -bh, 0.0).0,
                            proj(bh, bh, 0.0).0,
                            proj(-bh, bh, 0.0).0,
                        ];
                        preview_fill_quad(w, bpts, 0x14532d, 0.95);
                        // 焊盘
                        for &(px0, py0, pw, ph, _, _) in &pads_for_3d {
                            let q = [
                                proj(px0 - pw * 0.5, py0 - ph * 0.5, 0.03).0,
                                proj(px0 + pw * 0.5, py0 - ph * 0.5, 0.03).0,
                                proj(px0 + pw * 0.5, py0 + ph * 0.5, 0.03).0,
                                proj(px0 - pw * 0.5, py0 + ph * 0.5, 0.03).0,
                            ];
                            preview_fill_quad(w, q, 0xeab308, 0.95);
                        }

                        if let Some(mesh) = &mesh_opt {
                            let lx = 0.36f32;
                            let ly = -0.44f32;
                            let lz = 0.82f32;
                            let pv: Vec<((f32, f32), f32)> = mesh
                                .verts
                                .iter()
                                .map(|&[vx, vy, vz]| proj(vx, vy, 0.04 + vz))
                                .collect();
                            let mut vis: Vec<(u8, f32, [(f32, f32); 3], u32)> = Vec::new();
                            for &([i0, i1, i2], base_col, [nx, ny, nz], tier) in &mesh.tris {
                                let (pa, za) = pv[i0 as usize];
                                let (pb, zb) = pv[i1 as usize];
                                let (pc, zc) = pv[i2 as usize];
                                let area = (pb.0 - pa.0) * (pc.1 - pa.1) - (pb.1 - pa.1) * (pc.0 - pa.0);
                                if area <= 0.12 {
                                    continue;
                                }
                                let ndl = (nx * lx + ny * ly + nz * lz).clamp(-0.3, 1.0);
                                let factor = (0.56 + 0.50 * ndl.max(0.0)).clamp(0.45, 1.12);
                                vis.push((tier, (za + zb + zc) / 3.0, [pa, pb, pc], preview_shade_rgb(base_col, factor)));
                            }
                            vis.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal)));
                            for (_, _, tri_pts, lit) in vis {
                                preview_fill_tri(w, tri_pts, lit, 1.0);
                            }
                        } else {
                            // 无独立 OBJ 时的 3D 长方体回退
                            let hw = size_3d[0] * 0.5;
                            let hd = size_3d[1] * 0.5;
                            let hh = size_3d[2].max(0.6);
                            let local = [(-hw, -hd), (hw, -hd), (hw, hd), (-hw, hd)];
                            let bot_p: [(f32, f32); 4] = local.map(|(x, y)| proj(x, y, 0.05).0);
                            let top_p: [(f32, f32); 4] = local.map(|(x, y)| proj(x, y, 0.05 + hh).0);
                            let faces = [
                                ([top_p[0], top_p[1], top_p[2], top_p[3]], color_3d),
                                ([bot_p[0], bot_p[1], top_p[1], top_p[0]], preview_shade_rgb(color_3d, 0.78)),
                                ([bot_p[1], bot_p[2], top_p[2], top_p[1]], preview_shade_rgb(color_3d, 0.66)),
                                ([bot_p[2], bot_p[3], top_p[3], top_p[2]], preview_shade_rgb(color_3d, 0.85)),
                                ([bot_p[3], bot_p[0], top_p[0], top_p[3]], preview_shade_rgb(color_3d, 0.72)),
                            ];
                            for (q, col) in faces {
                                let ax = q[1].0 - q[0].0;
                                let ay = q[1].1 - q[0].1;
                                let bx = q[2].0 - q[0].0;
                                let by = q[2].1 - q[0].1;
                                if ax * by - ay * bx > 0.2 {
                                    preview_fill_quad(w, q, col, 1.0);
                                }
                            }
                        }
                    }
                })
                .size_full(),
            );

        let mut card = div()
            .flex()
            .flex_col()
            .gap(px(5.0))
            .p_2()
            .bg(rgb(t::BG1()))
            .border_t_1()
            .border_color(rgb(t::LINE2()))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_1()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .min_w_0()
                            .flex_1()
                            .child(
                                div()
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .text_size(px(t::fs(t::FS_SM)))
                                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                    .text_color(rgb(t::TEXT()))
                                    .child(disp_name),
                            )
                            .child(
                                div()
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .text_size(px(10.0))
                                    .text_color(rgb(t::TEXT3()))
                                    .child(meta_txt),
                            ),
                    )
                    .child(
                        div()
                            .id("close-lib-preview")
                            .px_1()
                            .rounded(px(t::R_SM))
                            .text_size(px(t::fs(t::FS_SM)))
                            .text_color(rgb(t::TEXT3()))
                            .cursor_pointer()
                            .hover(|s| s.bg(rgb(t::BG3())).text_color(rgb(t::TEXT())))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _ev: &MouseDownEvent, _w, cx| {
                                    cx.stop_propagation();
                                    this.lib_selected = None;
                                    cx.notify();
                                }),
                            )
                            .child("×"),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(tab_btn("lib-tab-sch", self.t("原理图").to_string(), 0, active_tab == 0, cx))
                    .child(tab_btn("lib-tab-pcb", "PCB".to_string(), 1, active_tab == 1, cx))
                    .child(tab_btn("lib-tab-3d", "3D".to_string(), 2, active_tab == 2, cx)),
            )
            .child(preview_canvas);

        // 封装变体可滚动容器（支持任意数量变体，如 0201..1210 / 圆柱直插 CP_Radial / 贴片铝电解，绝不溢出）
        if !variants.is_empty() {
            let mut vrow = div().flex().flex_wrap().gap_1();
            for vname in variants {
                let active_v = selected_var.as_deref() == Some(vname.as_str())
                    || (selected_var.is_none() && vname == fp_name);
                let v_click = vname.clone();
                vrow = vrow.child(
                    div()
                        .id(ElementId::Name(SharedString::from(format!("lib-var-{vname}"))))
                        .px(px(5.0))
                        .py(px(1.5))
                        .rounded(px(3.0))
                        .border_1()
                        .border_color(if active_v { rgb(t::ACCENT()) } else { rgb(t::LINE()) })
                        .bg(if active_v { rgb(t::ACCENT_SOFT()) } else { rgb(t::BG0()) })
                        .text_size(px(10.0))
                        .text_color(if active_v { rgb(t::ACCENT()) } else { rgb(t::TEXT2()) })
                        .cursor_pointer()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev: &MouseDownEvent, _w, cx| {
                                cx.stop_propagation();
                                this.lib_preview_variant = Some(v_click.clone());
                                cx.notify();
                            }),
                        )
                        .child(vname),
                );
            }
            card = card.child(
                div()
                    .id("lib-var-scroll")
                    .w_full()
                    .max_h(px(58.0))
                    .overflow_y_scroll()
                    .child(vrow),
            );
        }

        // 底部快捷操作栏：添加到原理图 + 同步到 PCB
        card = card.child(
            div()
                .flex()
                .items_center()
                .gap_1()
                .child(
                    div()
                        .id("lib-add-sch")
                        .flex_1()
                        .py(px(4.0))
                        .rounded(px(t::R_SM))
                        .bg(rgb(t::ACCENT()))
                        .text_center()
                        .text_size(px(t::fs(t::FS_XS)))
                        .text_color(rgb(0xffffff))
                        .cursor_pointer()
                        .hover(|s| s.opacity(0.9))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev: &MouseDownEvent, _w, cx| {
                                cx.stop_propagation();
                                this.lib_drag = None;
                                let at = this.s2w((
                                    Self::content_x() + t::canvas_w() * 0.5,
                                    Self::content_y() + t::canvas_h() * 0.5,
                                ));
                                this.add_package(&dir_add, at, cx);
                                if let Some(ref vf) = var_for_add {
                                    if let Some(el) = this.scene.elements.last_mut() {
                                        el.footprint = Some(vf.clone());
                                    }
                                }
                                this.tool = crate::app::types::Tool::Select;
                                cx.notify();
                            }),
                        )
                        .child(format!("+ {}", self.t("添加到原理图"))),
                )
                .child(
                    div()
                        .id("lib-add-pcb")
                        .px(px(8.0))
                        .py(px(4.0))
                        .rounded(px(t::R_SM))
                        .border_1()
                        .border_color(rgb(t::LINE2()))
                        .bg(rgb(t::BG2()))
                        .text_size(px(t::fs(t::FS_XS)))
                        .text_color(rgb(t::TEXT()))
                        .cursor_pointer()
                        .hover(|s| s.bg(rgb(t::BG3())))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev: &MouseDownEvent, _w, cx| {
                                cx.stop_propagation();
                                this.lib_drag = None;
                                let at = this.s2w((
                                    Self::content_x() + t::canvas_w() * 0.5,
                                    Self::content_y() + t::canvas_h() * 0.5,
                                ));
                                this.add_package(&dir_add_pcb, at, cx);
                                this.sync_pcb_from_schematic(cx);
                                this.set_view_mode(crate::app::editor::WorkspaceMode::Pcb, cx);
                                cx.notify();
                            }),
                        )
                        .child("+ PCB"),
                ),
        );

        card.into_any_element()
    }
}
