//! 右侧属性面板（几何/引脚/电气量/ERC）。

use crate::prelude::*;

impl Editor {
    pub(crate) fn inspector(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut body = div().flex().flex_col().gap_2();
        match self.selected_one().and_then(|i| self.scene.elements.get(i).cloned()) {
            Some(el) => {
                let sym = self.lib.symbol_for(&el);
                let (x0, y0, x1, y1) = el.bbox(&sym, self.scene.sheet.scale());
                let pin_rows: Vec<(String, String)> = el.pins.iter().map(|(p, n)| (p.clone(), n.clone())).collect();
                let reading = self.elem_values().get(&el.id).copied();
                let idx = self.selected[0];
                let lang = self.settings.lang();
                let comp_display = match self.lib.get(&el.component) {
                    Some(pkg) => pkg.display_name(lang),
                    None => crate::i18n::component_name(lang, &el.component, &el.component, None),
                };
                // 参数行：组件包元数据 + 实例覆盖（覆盖值用高亮色）
                let param_rows: Vec<(String, String, String, bool)> = self
                    .param_specs(idx)
                    .into_iter()
                    .filter_map(|(key, spec)| {
                        let value = self.effective_param(idx, &key)?;
                        let label = crate::i18n::param_label(lang, &key, &spec.description);
                        let overridden = self.param_is_override(idx, &key);
                        Some((key, label, crate::app::params::format_param_value(value, &spec.unit), overridden))
                    })
                    .collect();
                let (x, y, rot) = (el.x, el.y, el.rotation);
                body = body
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(div().text_size(px(t::fs(t::FS_MD))).text_color(rgb(t::TEXT())).child(el.id.clone()))
                            .child(div().text_size(px(t::fs(t::FS_XS))).text_color(rgb(t::TEXT3())).child(format!("{}×{}", (x1 - x0).round(), (y1 - y0).round()))),
                    )
                    .child(div().text_size(px(t::fs(t::FS_XS))).text_color(rgb(t::TEXT3())).child(format!("{comp_display} · {}", el.component)))
                    .child(self.editable_stepper(
                        "X",
                        format!("{x:.0}"),
                        crate::app::editor::EditField::ElemX(idx),
                        cx,
                        move |this, d| {
                            let step = this.grid();
                            if let Some(el) = this.scene.elements.get_mut(idx) {
                                el.x = (el.x + d * step).max(0.0);
                                this.dirty = true;
                            }
                        },
                    ))
                    .child(self.editable_stepper(
                        "Y",
                        format!("{y:.0}"),
                        crate::app::editor::EditField::ElemY(idx),
                        cx,
                        move |this, d| {
                            let step = this.grid();
                            if let Some(el) = this.scene.elements.get_mut(idx) {
                                el.y = (el.y + d * step).max(0.0);
                                this.dirty = true;
                            }
                        },
                    ))
                    .child(self.stepper(&self.t("旋转"), format!("{rot}°"), cx, move |this, _d| {
                        if let Some(el) = this.scene.elements.get_mut(idx) {
                            el.rotation = (el.rotation + 90) % 360;
                            this.dirty = true;
                        }
                    }));
                // 若选中元件是 MCU：提供特定芯片型号切换 + 固件上传（.hex/.bin/.elf）+ 一键运行指令仿真
                if crate::model::mcu_catalog::is_mcu_component(&el.component) {
                    let cur_spec = crate::model::mcu_catalog::mcu_spec_for(&el.component);
                    let arch_txt = cur_spec.map(|s| s.arch).unwrap_or("MCU");
                    let fw_display = el
                        .firmware
                        .as_deref()
                        .filter(|s| !s.is_empty())
                        .map(|p| {
                            std::path::Path::new(p)
                                .file_name()
                                .and_then(|s| s.to_str())
                                .unwrap_or(p)
                                .to_string()
                        })
                        .unwrap_or_else(|| self.t("未加载固件"));
                    let fw_summary = self.firmware_summaries.get(&el.id).cloned();
                    let sim_running = self.sim_running;
                    let cur_dir = cur_spec.map(|s| s.dir).unwrap_or("");
                    let mut model_row = div().flex().flex_wrap().gap_1();
                    for spec in crate::model::mcu_catalog::MCU_SPECS {
                        let active = spec.dir == cur_dir;
                        let target_dir = spec.dir;
                        model_row = model_row.child(
                            div()
                                .px_1()
                                .py(px(2.0))
                                .rounded(px(t::R_SM))
                                .bg(rgb(if active { t::ACCENT_SOFT() } else { t::BG0() }))
                                .border_1()
                                .border_color(rgb(if active { t::ACCENT() } else { t::LINE() }))
                                .text_size(px(t::fs(t::FS_XS)))
                                .text_color(rgb(if active { t::TEXT() } else { t::TEXT2() }))
                                .cursor(gpui_kit::CursorStyle::PointingHand)
                                .hover(|s| s.bg(rgb(t::BG3())))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _ev: &MouseDownEvent, _w, cx| {
                                        cx.stop_propagation();
                                        this.set_mcu_model(idx, target_dir, cx);
                                    }),
                                )
                                .child(spec.name),
                        );
                    }
                    let cur_dur = self.sim_duration_ms;
                    let mut dur_row = div().flex().items_center().gap_1();
                    for (ms, label) in [(10u64, "10ms"), (100, "100ms"), (1000, "1s"), (10_000, "10s")] {
                        let active = cur_dur == ms;
                        dur_row = dur_row.child(
                            div()
                                .px_1()
                                .py(px(2.0))
                                .rounded(px(t::R_SM))
                                .bg(rgb(if active { t::ACCENT_SOFT() } else { t::BG0() }))
                                .border_1()
                                .border_color(rgb(if active { t::ACCENT() } else { t::LINE() }))
                                .text_size(px(t::fs(t::FS_XS)))
                                .text_color(rgb(if active { t::TEXT() } else { t::TEXT2() }))
                                .cursor(gpui_kit::CursorStyle::PointingHand)
                                .hover(|s| s.bg(rgb(t::BG3())))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _ev: &MouseDownEvent, _w, cx| {
                                        cx.stop_propagation();
                                        this.sim_duration_ms = ms;
                                        this.scene.sim_duration_ms = Some(ms);
                                        this.settings.sim_duration_ms = ms;
                                        crate::app::settings::save(&this.settings);
                                        this.dirty = true;
                                        cx.emit(crate::app::events::EditorEvent::SceneEdited);
                                        cx.notify();
                                    }),
                                )
                                .child(label),
                        );
                    }
                    let cur_step = self.sim_step_us;
                    let mut step_row = div().flex().items_center().gap_1();
                    for (us, label) in [(1_000u64, "1ms"), (10_000, "10ms"), (100_000, "100ms"), (500_000, "500ms")] {
                        let active = cur_step == us;
                        step_row = step_row.child(
                            div()
                                .px_1()
                                .py(px(2.0))
                                .rounded(px(t::R_SM))
                                .bg(rgb(if active { t::ACCENT_SOFT() } else { t::BG0() }))
                                .border_1()
                                .border_color(rgb(if active { t::ACCENT() } else { t::LINE() }))
                                .text_size(px(t::fs(t::FS_XS)))
                                .text_color(rgb(if active { t::TEXT() } else { t::TEXT2() }))
                                .cursor(gpui_kit::CursorStyle::PointingHand)
                                .hover(|s| s.bg(rgb(t::BG3())))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _ev: &MouseDownEvent, _w, cx| {
                                        cx.stop_propagation();
                                        this.sim_step_us = us;
                                        this.scene.sim_step_us = Some(us);
                                        this.settings.sim_step_us = us;
                                        crate::app::settings::save(&this.settings);
                                        this.dirty = true;
                                        cx.emit(crate::app::events::EditorEvent::SceneEdited);
                                        cx.notify();
                                    }),
                                )
                                .child(label),
                        );
                    }
                    let mut fw_box = div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(div().h(px(1.0)).bg(rgb(t::LINE())).my_1())
                        .child(div().text_size(px(t::fs(t::FS_SM))).text_color(rgb(t::TEXT2())).child(self.t("芯片型号与固件")))
                        .child(div().text_size(px(t::fs(t::FS_XS))).text_color(rgb(t::TEXT3())).child(arch_txt))
                        .child(model_row)
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(div().text_size(px(t::fs(t::FS_XS))).text_color(rgb(t::TEXT2())).child(self.t("仿真时长")))
                                .child(dur_row),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(div().text_size(px(t::fs(t::FS_XS))).text_color(rgb(t::TEXT2())).child(self.t("仿真步长")))
                                .child(step_row),
                        )
                        .child(self.kv(&self.t("固件"), &fw_display))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .child(
                                    div()
                                        .flex_1()
                                        .px_2()
                                        .py_1()
                                        .rounded(px(t::R_SM))
                                        .bg(rgb(t::BG0()))
                                        .border_1()
                                        .border_color(rgb(t::LINE2()))
                                        .text_size(px(t::fs(t::FS_XS)))
                                        .text_color(rgb(t::TEXT()))
                                        .cursor(gpui_kit::CursorStyle::PointingHand)
                                        .hover(|s| s.bg(rgb(t::BG3())))
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(move |this, _ev: &MouseDownEvent, _w, cx| {
                                                cx.stop_propagation();
                                                this.pick_firmware_for_mcu(idx, cx);
                                            }),
                                        )
                                        .child(self.t("上传 .hex/.bin")),
                                )
                                .child(
                                    div()
                                        .px_2()
                                        .py_1()
                                        .rounded(px(t::R_SM))
                                        .bg(rgb(if sim_running { t::BG0() } else { t::ACCENT_SOFT() }))
                                        .border_1()
                                        .border_color(rgb(if sim_running { t::POWER() } else { t::ACCENT() }))
                                        .text_size(px(t::fs(t::FS_XS)))
                                        .text_color(rgb(if sim_running { t::POWER() } else { t::TEXT() }))
                                        .cursor(gpui_kit::CursorStyle::PointingHand)
                                        .hover(|s| s.bg(rgb(t::BG3())))
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(move |this, _ev: &MouseDownEvent, _w, cx| {
                                                cx.stop_propagation();
                                                if this.sim_running {
                                                    this.stop_mcu_firmware(cx);
                                                } else {
                                                    this.run_mcu_firmware(idx, cx);
                                                }
                                            }),
                                        )
                                        .child(self.t(if sim_running { "停止" } else { "运行仿真" })),
                                ),
                        );
                    if let Some((done_us, total_us, insns)) = self.sim_progress {
                        let ratio = if total_us > 0 { (done_us as f32 / total_us as f32).clamp(0.0, 1.0) } else { 0.0 };
                        let pct = (ratio * 100.0).round() as u32;
                        let bar_w = 224.0 * ratio;
                        let done_s = done_us as f64 / 1_000_000.0;
                        let total_s = total_us as f64 / 1_000_000.0;
                        let insn_lbl = if insns >= 100_000_000 {
                            format!("{:.2}亿指令", insns as f64 / 100_000_000.0)
                        } else if insns >= 10_000 {
                            format!("{:.1}万指令", insns as f64 / 10_000.0)
                        } else {
                            format!("{insns} 指令")
                        };
                        fw_box = fw_box.child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .px_2()
                                .py_1()
                                .rounded(px(t::R_SM))
                                .bg(rgb(t::BG0()))
                                .border_1()
                                .border_color(rgb(t::LINE()))
                                .child(
                                    div()
                                        .w(px(224.0))
                                        .h(px(6.0))
                                        .rounded(px(3.0))
                                        .bg(rgb(t::BG3()))
                                        .child(div().w(px(bar_w.max(3.0))).h(px(6.0)).rounded(px(3.0)).bg(rgb(t::ACCENT()))),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .text_size(px(t::fs(t::FS_XS)))
                                        .text_color(rgb(t::TEXT2()))
                                        .child(format!("{pct}% · {done_s:.2}s / {total_s:.2}s"))
                                        .child(insn_lbl),
                                ),
                        );
                    } else if let Some(summary) = fw_summary {
                        fw_box = fw_box.child(
                            div()
                                .px_2()
                                .py_1()
                                .rounded(px(t::R_SM))
                                .bg(rgb(t::BG0()))
                                .text_size(px(t::fs(t::FS_XS)))
                                .text_color(rgb(t::OK()))
                                .child(summary),
                        );
                    }
                    body = body.child(fw_box);
                }
                body = body
                    .child(div().h(px(1.0)).bg(rgb(t::LINE())).my_1())
                    .child(div().text_size(px(t::fs(t::FS_SM))).text_color(rgb(t::TEXT2())).child(self.t("参数")))
                    .child(div().flex().flex_col().gap_1().children(param_rows.into_iter().map(|(key, label, value, overridden)| {
                        let key_minus = key.clone();
                        let key_plus = key.clone();
                        let key_reset = key.clone();
                        let key_edit = key.clone();
                        let field_id = crate::app::editor::EditField::Param(idx, key.clone());
                        let is_editing = self.editing_field.as_ref() == Some(&field_id);
                        let display_txt = if is_editing {
                            format!("{}│", self.edit_buffer)
                        } else {
                            value.clone()
                        };
                        let init_raw = self
                            .effective_param(idx, &key)
                            .map(|v| {
                                if (v - v.round()).abs() < 1e-6 && v.abs() < 1e9 {
                                    format!("{}", v.round() as i64)
                                } else {
                                    format!("{v}")
                                }
                            })
                            .unwrap_or_else(|| value.clone());
                        let btn = |txt: &'static str, enabled: bool| {
                            let mut b = div()
                                .w(px(20.0))
                                .h(px(20.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded(px(t::R_SM))
                                .bg(rgb(t::BG0()))
                                .border_1()
                                .border_color(rgb(t::LINE()))
                                .text_size(px(t::fs(t::FS_SM)))
                                .text_color(rgb(if enabled { t::TEXT2() } else { t::TEXT3() }));
                            if enabled {
                                b = b.cursor(gpui_kit::CursorStyle::PointingHand).hover(|st| st.bg(rgb(t::BG3())));
                            }
                            (b, txt)
                        };
                        let (minus, minus_txt) = btn("−", true);
                        let (plus, plus_txt) = btn("+", true);
                        let (reset, reset_txt) = btn("↺", overridden);
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .overflow_hidden()
                                    .text_size(px(t::fs(t::FS_XS)))
                                    .text_color(rgb(t::TEXT2()))
                                    .child(label),
                            )
                            .child(minus.child(minus_txt).on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _ev: &MouseDownEvent, _w, cx| {
                                    cx.stop_propagation();
                                    this.commit_field_edit(cx);
                                    this.nudge_element_param(idx, &key_minus, -1.0);
                                    cx.notify();
                                }),
                            ))
                            .child(
                                div()
                                    .w(px(72.0))
                                    .h(px(22.0))
                                    .px_1()
                                    .flex()
                                    .items_center()
                                    .rounded(px(t::R_SM))
                                    .bg(rgb(t::BG0()))
                                    .border_1()
                                    .border_color(rgb(if is_editing { t::ACCENT() } else { t::LINE() }))
                                    .text_size(px(t::fs(t::FS_XS)))
                                    .text_color(rgb(if is_editing || overridden { t::ACCENT() } else { t::TEXT() }))
                                    .cursor(gpui_kit::CursorStyle::IBeam)
                                    .hover(|s| s.border_color(rgb(t::ACCENT())))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |this, _ev: &MouseDownEvent, window, cx| {
                                            cx.stop_propagation();
                                            this.begin_field_edit(
                                                crate::app::editor::EditField::Param(idx, key_edit.clone()),
                                                init_raw.clone(),
                                                window,
                                                cx,
                                            );
                                        }),
                                    )
                                    .child(display_txt),
                            )
                            .child(plus.child(plus_txt).on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _ev: &MouseDownEvent, _w, cx| {
                                    cx.stop_propagation();
                                    this.commit_field_edit(cx);
                                    this.nudge_element_param(idx, &key_plus, 1.0);
                                    cx.notify();
                                }),
                            ))
                            .child(
                                if overridden {
                                    reset
                                        .child(reset_txt)
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(move |this, _ev: &MouseDownEvent, _w, cx| {
                                                this.reset_element_param(idx, &key_reset);
                                                cx.notify();
                                            }),
                                        )
                                        .into_any_element()
                                } else {
                                    div().w(px(20.0)).h(px(20.0)).into_any_element()
                                },
                            )
                    })))
                    .child(div().h(px(1.0)).bg(rgb(t::LINE())).my_1())
                    .child(div().text_size(px(t::fs(t::FS_SM))).text_color(rgb(t::TEXT2())).child(self.t("引脚 / 网")))
                    .child(div().flex().flex_col().gap_1().children(pin_rows.into_iter().map(|(p, n)| {
                        let p_disp = crate::i18n::pin_label(lang, &p);
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .px_2()
                            .py_1()
                            .rounded(px(t::R_SM))
                            .bg(rgb(t::BG0()))
                            .child(div().text_size(px(t::fs(t::FS_SM))).text_color(rgb(t::TEXT2())).child(p_disp))
                            .child(div().text_size(px(t::fs(t::FS_SM))).text_color(rgb(t::SIGNAL())).child(n))
                    })))
                    .child(div().h(px(1.0)).bg(rgb(t::LINE())).my_1())
                    .child(div().text_size(px(t::fs(t::FS_SM))).text_color(rgb(t::TEXT2())).child(self.t("电气量（求解快照）")))
                    .child(self.kv(&self.t("电压"), &format!("{:.3} V", reading.map(|r| r.0).unwrap_or(0.0))))
                    .child(self.kv(&self.t("电流"), &format!("{:.3} mA", reading.map(|r| r.1 * 1000.0).unwrap_or(0.0))))
                    .child(self.kv(
                        &self.t("亮度"),
                        &reading
                            .and_then(|r| r.2)
                            .map(|b| format!("{:.0}%", b * 100.0))
                            .unwrap_or_else(|| "—".into()),
                    ));
            }
            None => {
                let n = self.selected.len();
                let issues = self.erc_issues();
                let mut erc_col = div().flex().flex_col().gap_1();
                for issue in issues.iter().take(6) {
                    let color = if issue.severity == "error" { t::POWER() } else { t::WARN() };
                    let at = issue.at.clone();
                    let clickable = at.is_some();
                    let mut row = div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .px_1()
                        .rounded(px(t::R_SM))
                        .child(div().text_size(px(t::fs(t::FS_XS))).text_color(rgb(color)).child(if issue.severity == "error" { "✗" } else { "!" }))
                        .child(div().text_size(px(t::fs(t::FS_XS))).text_color(rgb(t::TEXT2())).child(issue.msg.clone()));
                    if clickable {
                        let at2 = at.clone().unwrap();
                        row = row
                            .cursor(gpui_kit::CursorStyle::PointingHand)
                            .hover(|s| s.bg(rgb(t::BG3())))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _ev: &MouseDownEvent, _w, cx| {
                                    this.goto_erc(&at2, cx);
                                }),
                            );
                    }
                    erc_col = erc_col.child(row);
                }
                if issues.is_empty() {
                    erc_col = erc_col.child(div().text_size(px(t::fs(t::FS_XS))).text_color(rgb(t::OK())).child(self.t("无问题")));
                }
                body = body
                    .child(div().text_size(px(t::fs(t::FS_SM))).text_color(rgb(t::TEXT3())).child(if n > 1 { format!("{} {n}", self.t("已选中")) } else { self.t("未选中元件") }))
                    .child(div().h(px(1.0)).bg(rgb(t::LINE())).my_1())
                    .child(self.kv(&self.t("元件"), &format!("{}", self.scene.elements.len())))
                    .child(self.kv(&self.t("网"), &format!("{}", self.scene.nets.len())))
                    .child(self.kv(&self.t("格式"), &self.scene.format))
                    .child(self.kv(&self.t("场景"), &format!("{} × {}", self.scene.sheet.w, self.scene.sheet.h)))
                    .child(self.stepper(&self.t("网格"), format!("{:.0}", self.scene.sheet.grid), cx, |this, d| {
                        this.set_sheet_grid(d)
                    }))
                    .child(self.stepper(&self.t("宽度"), format!("{:.0}", self.scene.sheet.w), cx, |this, d| {
                        this.set_sheet_size(d, 0.0)
                    }))
                    .child(self.stepper(&self.t("高度"), format!("{:.0}", self.scene.sheet.h), cx, |this, d| {
                        this.set_sheet_size(0.0, d)
                    }))
                    .child(self.kv(&self.t("子图"), &format!("{}", self.scene.subsheets.len())))
                    .child(self.kv(&self.t("标签"), &format!("{}", self.scene.net_labels.len())))
                    .child(self.kv(&self.t("总线"), &format!("{}", self.scene.buses.len())))
                    .child(div().h(px(1.0)).bg(rgb(t::LINE())).my_1())
                    .child(div().flex().items_center().justify_between().child(div().text_size(px(t::fs(t::FS_SM))).text_color(rgb(t::TEXT2())).child("ERC")).child(div().text_size(px(t::fs(t::FS_XS))).text_color(rgb(t::TEXT3())).child(self.t_fmt("{} 项", &[issues.len().to_string().as_str()]))))
                    .child(erc_col);
            }
        }
        div()
            .w(px(t::RIGHT_W))
            .h_full()
            .flex()
            .flex_col()
            .bg(rgb(t::BG1()))
            .border_l_1()
            .border_color(rgb(t::LINE()))
            .child(
                div()
                    .px_3()
                    .h(px(30.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .border_b_1()
                    .border_color(rgb(t::LINE()))
                    .child(div().text_size(px(t::fs(t::FS_SM))).text_color(rgb(t::TEXT2())).child(self.t("属性")))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(self.action_button(self.t("撤销"), Some(gpui_kit::assets::IconName::Undo2), cx, |this, cx| this.undo(cx)))
                            .child(self.action_button(self.t("重做"), Some(gpui_kit::assets::IconName::Redo2), cx, |this, cx| this.redo(cx))),
                    ),
            )
            .child(div().flex_1().p_3().flex().flex_col().gap_2().child(body))
            .child(
                div()
                    .px_3()
                    .py_2()
                    .text_size(px(t::fs(t::FS_XS)))
                    .text_color(rgb(t::TEXT3()))
                    .border_t_1()
                    .border_color(rgb(t::LINE()))
                    .child(self.t("P1：多选/框选/撤销/搜索/菜单已接")),
            )
    }
}
