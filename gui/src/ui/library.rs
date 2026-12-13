//! 左侧器件库（搜索 + 真实矢量符号微缩图预览 + 引脚数标签 + 拖拽/点击放置）。

use crate::model::{rotate, Layer, Symbol};
use crate::prelude::*;
use crate::render::{paint_prims, Prim};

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
            list = list.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_2()
                    .py_1()
                    .rounded(px(t::R_SM))
                    .border_1()
                    .border_color(gpui_kit::transparent_black())
                    .hover(|s| s.bg(rgb(t::BG3())).border_color(rgb(t::LINE2())))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener({
                            let d = d.clone();
                            let drag_name = drag_name.clone();
                            move |this, _ev: &MouseDownEvent, _w, cx| {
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
            .child(
                div()
                    .px_3()
                    .py_2()
                    .text_size(px(t::fs(t::FS_XS)))
                    .text_color(rgb(t::TEXT3()))
                    .border_t_1()
                    .border_color(rgb(t::LINE()))
                    .child(self.t("点 + 放置 · 拖拽元件 · 滚轮缩放")),
            )
    }
}
