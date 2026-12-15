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
                let comp = el.component.as_str();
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
                    .child({
                        let pkg = self.lib.get(&el.component);
                        let (badge_lbl, badge_col) = if crate::model::mcu_catalog::is_mcu_component(&el.component) {
                            (self.t("MCU 指令内核"), t::ACCENT())
                        } else if pkg.and_then(|p| p.behavior.as_ref()).and_then(|b| b.wasm_module.as_ref()).is_some() {
                            (self.t("L2 WASM 沙箱"), t::LED())
                        } else if pkg.and_then(|p| p.behavior.as_ref()).is_some() {
                            (self.t("L1 编译模型"), t::OK())
                        } else {
                            (self.t("模拟基元"), t::TEXT3())
                        };
                        div()
                            .flex()
                            .items_center()
                            .child(
                                div()
                                    .px_2()
                                    .py(px(1.5))
                                    .rounded(px(999.0))
                                    .bg(rgb(t::BG2()))
                                    .border_1()
                                    .border_color(rgb(badge_col))
                                    .text_size(px(t::fs(t::FS_XS)))
                                    .text_color(rgb(badge_col))
                                    .child(badge_lbl),
                            )
                    })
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
                    let spec_txt = match cur_spec {
                        Some(s) => format!("{} · {}", s.name, s.arch),
                        None => "MCU".to_string(),
                    };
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
                    let dur_init = crate::app::params::format_time_compact(self.sim_duration_ms * 1000);
                    let dur_editing = self.editing_field.as_ref() == Some(&crate::app::editor::EditField::SimDuration);
                    let dur_disp = if dur_editing { self.edit_display() } else { dur_init.clone() };
                    let dur_input = div()
                        .w(px(110.0))
                        .h(px(24.0))
                        .px_2()
                        .flex()
                        .items_center()
                        .rounded(px(t::R_SM))
                        .bg(rgb(t::BG0()))
                        .border_1()
                        .border_color(rgb(if dur_editing { t::ACCENT() } else { t::LINE() }))
                        .text_size(px(t::fs(t::FS_XS)))
                        .text_color(rgb(if dur_editing { t::ACCENT() } else { t::TEXT() }))
                        .cursor(gpui_kit::CursorStyle::IBeam)
                        .hover(|s| s.border_color(rgb(t::ACCENT())))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev: &MouseDownEvent, window, cx| {
                                cx.stop_propagation();
                                this.begin_field_edit(crate::app::editor::EditField::SimDuration, dur_init.clone(), window, cx);
                            }),
                        )
                        .child(dur_disp);

                    let step_init = crate::app::params::format_time_compact(self.sim_step_us);
                    let step_editing = self.editing_field.as_ref() == Some(&crate::app::editor::EditField::SimStep);
                    let step_disp = if step_editing { self.edit_display() } else { step_init.clone() };
                    let step_input = div()
                        .w(px(110.0))
                        .h(px(24.0))
                        .px_2()
                        .flex()
                        .items_center()
                        .rounded(px(t::R_SM))
                        .bg(rgb(t::BG0()))
                        .border_1()
                        .border_color(rgb(if step_editing { t::ACCENT() } else { t::LINE() }))
                        .text_size(px(t::fs(t::FS_XS)))
                        .text_color(rgb(if step_editing { t::ACCENT() } else { t::TEXT() }))
                        .cursor(gpui_kit::CursorStyle::IBeam)
                        .hover(|s| s.border_color(rgb(t::ACCENT())))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev: &MouseDownEvent, window, cx| {
                                cx.stop_propagation();
                                this.begin_field_edit(crate::app::editor::EditField::SimStep, step_init.clone(), window, cx);
                            }),
                        )
                        .child(step_disp);

                    let mut fw_box = div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(div().h(px(1.0)).bg(rgb(t::LINE())).my_1())
                        .child(div().text_size(px(t::fs(t::FS_SM))).text_color(rgb(t::TEXT2())).child(self.t("固件与仿真")))
                        .child(div().text_size(px(t::fs(t::FS_XS))).text_color(rgb(t::TEXT3())).child(spec_txt))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(div().text_size(px(t::fs(t::FS_XS))).text_color(rgb(t::TEXT2())).child(self.t("仿真时长")))
                                .child(dur_input),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(div().text_size(px(t::fs(t::FS_XS))).text_color(rgb(t::TEXT2())).child(self.t("仿真步长")))
                                .child(step_input),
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
                    if comp == "mcu.esp32s3" {
                        let url_editing = self.editing_field == Some(crate::app::editor::EditField::WifiUrl);
                        let url_disp = if url_editing {
                            self.edit_display()
                        } else {
                            self.devices.wifi_url.clone()
                        };
                        let url_init = self.devices.wifi_url.clone();
                        let mut wifi_box = div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .mt_1()
                            .p_2()
                            .rounded(px(t::R_SM))
                            .bg(rgb(t::BG2()))
                            .border_1()
                            .border_color(rgb(t::LINE()))
                            .child(div().text_size(px(t::fs(t::FS_SM))).text_color(rgb(t::TEXT())).child(self.t("Wi-Fi / 网络调用")))
                            .child(
                                div()
                                    .w_full()
                                    .px_2()
                                    .py(px(4.0))
                                    .rounded(px(t::R_SM))
                                    .bg(rgb(t::BG0()))
                                    .border_1()
                                    .border_color(rgb(if url_editing { t::ACCENT() } else { t::LINE() }))
                                    .text_size(px(t::fs(t::FS_XS)))
                                    .text_color(rgb(t::TEXT()))
                                    .cursor_text()
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |this, _ev: &MouseDownEvent, window, cx| {
                                            cx.stop_propagation();
                                            this.begin_field_edit(crate::app::editor::EditField::WifiUrl, url_init.clone(), window, cx);
                                        }),
                                    )
                                    .child(url_disp),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .gap_1()
                                    .child(self.action_button(self.t("GET 状态"), None, cx, |this, cx| {
                                        this.trigger_wifi_request("GET", None, cx);
                                    }))
                                    .child(self.action_button(self.t("POST 呼叫"), None, cx, |this, cx| {
                                        this.trigger_wifi_request("POST", Some("{\"event\":\"door.ring\",\"device\":\"DOOR-01\"}".into()), cx);
                                    }))
                                    .child(self.action_button(self.t("POST 开锁"), None, cx, |this, cx| {
                                        this.trigger_wifi_request("POST", Some("{\"event\":\"door.unlock\",\"ms\":1800}".into()), cx);
                                    })),
                            );
                        if !self.devices.wifi_status.is_empty() {
                            wifi_box = wifi_box.child(
                                div()
                                    .text_size(px(t::fs(t::FS_XS)))
                                    .text_color(rgb(t::TEXT2()))
                                    .child(self.devices.wifi_status.clone()),
                            );
                        }
                        body = body.child(wifi_box);
                    }
                } else if comp == "keypad-4x4" {
                    let mut grid = div().flex().flex_col().gap_1();
                    for r in 0..4usize {
                        let mut row_el = div().flex().items_center().gap_1();
                        for c in 0..4usize {
                            let k = crate::app::devices::KEYPAD_LAYOUT[r][c];
                            let active = self.devices.keypad_last.as_ref().map(|(x, _)| x.as_str()) == Some(k);
                            row_el = row_el.child(
                                div()
                                    .w(px(46.0))
                                    .h(px(28.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded(px(t::R_SM))
                                    .bg(rgb(if active { t::ACCENT_SOFT() } else { t::BG0() }))
                                    .border_1()
                                    .border_color(rgb(if active { t::ACCENT() } else { t::LINE() }))
                                    .text_size(px(t::fs(t::FS_SM)))
                                    .text_color(rgb(if active { t::ACCENT() } else { t::TEXT() }))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(rgb(t::BG3())))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |this, _ev: &MouseDownEvent, _w, cx| {
                                            cx.stop_propagation();
                                            this.press_keypad_key(r, c, cx);
                                        }),
                                    )
                                    .child(k),
                            );
                        }
                        grid = grid.child(row_el);
                    }
                    let buf_txt = if self.devices.keypad_buf.is_empty() {
                        "—".to_string()
                    } else {
                        self.devices.keypad_buf.clone()
                    };
                    let last_txt = self
                        .devices
                        .keypad_last
                        .as_ref()
                        .map(|(k, rc)| format!("{k} ({rc})"))
                        .unwrap_or_else(|| "—".into());
                    body = body.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .p_2()
                            .rounded(px(t::R_SM))
                            .bg(rgb(t::BG2()))
                            .border_1()
                            .border_color(rgb(t::LINE()))
                            .child(div().text_size(px(t::fs(t::FS_SM))).text_color(rgb(t::TEXT())).child(self.t("4×4 矩阵键盘交互")))
                            .child(grid)
                            .child(self.kv(&self.t("最近按键"), &last_txt))
                            .child(self.kv(&self.t("输入缓冲"), &buf_txt))
                            .child(self.action_button(self.t("清空输入"), None, cx, |this, cx| {
                                this.devices.keypad_buf.clear();
                                this.devices.keypad_last = None;
                                cx.notify();
                            })),
                    );
                } else if comp == "rc522" {
                    let mut card_list = div().flex().flex_col().gap_1();
                    for (ci, card) in self.devices.rfid_cards.iter().enumerate() {
                        let is_act = self.devices.rfid_active.as_ref().map(|(u, _)| u == &card.uid).unwrap_or(false);
                        card_list = card_list.child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .px_2()
                                .py(px(4.0))
                                .rounded(px(t::R_SM))
                                .bg(rgb(if is_act { t::ACCENT_SOFT() } else { t::BG0() }))
                                .border_1()
                                .border_color(rgb(if is_act { t::ACCENT() } else { t::LINE() }))
                                .cursor_pointer()
                                .hover(|s| s.bg(rgb(t::BG3())))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _ev: &MouseDownEvent, _w, cx| {
                                        cx.stop_propagation();
                                        this.trigger_rfid_card(ci, cx);
                                    }),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .child(div().text_size(px(t::fs(t::FS_XS))).text_color(rgb(t::TEXT())).child(card.uid.clone()))
                                        .child(div().text_size(px(t::fs(t::FS_XS))).text_color(rgb(t::TEXT3())).child(card.label.clone())),
                                )
                                .child(div().text_size(px(t::fs(t::FS_XS))).text_color(rgb(t::ACCENT())).child(self.t("靠近刷卡"))),
                        );
                    }
                    let mut rfid_box = div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .p_2()
                        .rounded(px(t::R_SM))
                        .bg(rgb(t::BG2()))
                        .border_1()
                        .border_color(rgb(t::LINE()))
                        .child(div().text_size(px(t::fs(t::FS_SM))).text_color(rgb(t::TEXT())).child(self.t("RC522 IC/NFC 卡片测试")))
                        .child(self.action_button(self.t("从文件加载卡片测试数据…"), None, cx, |this, cx| {
                            this.pick_rfid_cards_file(cx);
                        }))
                        .child(card_list);
                    if let Some((uid, label)) = &self.devices.rfid_active {
                        rfid_box = rfid_box.child(
                            div()
                                .text_size(px(t::fs(t::FS_XS)))
                                .text_color(rgb(t::OK()))
                                .child(format!("UID: {uid} · {label}")),
                        );
                    }
                    body = body.child(rfid_box);
                } else if comp == "buzzer" {
                    let on = self.devices.buzzer_enabled;
                    body = body.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .p_2()
                            .rounded(px(t::R_SM))
                            .bg(rgb(t::BG2()))
                            .border_1()
                            .border_color(rgb(t::LINE()))
                            .child(div().text_size(px(t::fs(t::FS_SM))).text_color(rgb(t::TEXT())).child(self.t("蜂鸣器系统发声")))
                            .child(self.action_button(
                                if on { self.t("系统声音：已开启") } else { self.t("系统声音：已静音") },
                                None,
                                cx,
                                |this, cx| {
                                    this.devices.buzzer_enabled = !this.devices.buzzer_enabled;
                                    cx.notify();
                                },
                            ))
                            .child(self.action_button(self.t("立即鸣响测试 (2.7kHz)"), None, cx, |this, cx| {
                                this.devices.buzzer_enabled = true;
                                this.trigger_buzzer_beep(2700.0, 220);
                                this.status = this.t("蜂鸣器已通过系统音频鸣响");
                                cx.notify();
                            })),
                    );
                } else if comp == "inmp441" {
                    let mic_on = self.devices.mic_active;
                    let lv = self.devices.mic_level_f32();
                    let bar_w = (lv * 210.0).clamp(2.0, 210.0);
                    let mut mic_box = div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .p_2()
                        .rounded(px(t::R_SM))
                        .bg(rgb(t::BG2()))
                        .border_1()
                        .border_color(rgb(t::LINE()))
                        .child(div().text_size(px(t::fs(t::FS_SM))).text_color(rgb(t::TEXT())).child(self.t("系统麦克风采集")))
                        .child(self.action_button(
                            if mic_on { self.t("停止系统麦克风") } else { self.t("开启系统麦克风采集") },
                            None,
                            cx,
                            |this, cx| this.toggle_system_mic(cx),
                        ))
                        .child(
                            div()
                                .w(px(210.0))
                                .h(px(8.0))
                                .rounded(px(4.0))
                                .bg(rgb(t::BG0()))
                                .child(div().w(px(bar_w)).h(px(8.0)).rounded(px(4.0)).bg(rgb(if mic_on { t::OK() } else { t::LINE2() }))),
                        );
                    if !self.devices.mic_status.is_empty() {
                        mic_box = mic_box.child(
                            div()
                                .text_size(px(t::fs(t::FS_XS)))
                                .text_color(rgb(t::TEXT2()))
                                .child(self.devices.mic_status.clone()),
                        );
                    }
                    body = body.child(mic_box);
                } else if comp == "ov2640" {
                    let cam_on = self.devices.cam_active;
                    let mut cam_box = div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .p_2()
                        .rounded(px(t::R_SM))
                        .bg(rgb(t::BG2()))
                        .border_1()
                        .border_color(rgb(t::LINE()))
                        .child(div().text_size(px(t::fs(t::FS_SM))).text_color(rgb(t::TEXT())).child(self.t("系统摄像头采集")))
                        .child(self.action_button(
                            if cam_on { self.t("停止系统摄像头") } else { self.t("开启系统摄像头采集") },
                            None,
                            cx,
                            |this, cx| this.toggle_system_cam(cx),
                        ));
                    if cam_on {
                        if let Some(frame_img) = self.devices.cam_image.lock().ok().and_then(|g| g.clone()) {
                            cam_box = cam_box.child(
                                div()
                                    .w(px(212.0))
                                    .h(px(158.0))
                                    .rounded(px(t::R_SM))
                                    .overflow_hidden()
                                    .bg(rgb(0x090d14))
                                    .border_1()
                                    .border_color(rgb(t::ACCENT()))
                                    .child(
                                        gpui_kit::gpui::img(frame_img)
                                            .w(px(212.0))
                                            .h(px(158.0))
                                            .object_fit(gpui_kit::gpui::ObjectFit::Cover),
                                    ),
                            );
                        }
                    }
                    if !self.devices.cam_status.is_empty() {
                        cam_box = cam_box.child(
                            div()
                                .text_size(px(t::fs(t::FS_XS)))
                                .text_color(rgb(t::TEXT2()))
                                .child(self.devices.cam_status.clone()),
                        );
                    }
                    body = body.child(cam_box);
                } else if matches!(comp, "uart-sim" | "rs485-sim" | "rs232-sim" | "can-sim" | "i2c-analyzer" | "spi-analyzer") {
                    let (proto_tag, preset_a, preset_b) = match comp {
                        "rs485-sim" => ("RS485", "01 03 00 00 00 02 C4 0B", "01 06 00 01 00 01 19 CA"),
                        "rs232-sim" => ("RS232", "AT+INFO\\r\\n", "STATUS?\\r\\n"),
                        "can-sim" => ("CAN", "ID:0x123 [11 22 33 44]", "ID:0x200 [01 00 FF 55]"),
                        "i2c-analyzer" => ("I2C", "ADDR 0x20 W [0xFF]", "ADDR 0x30 R [0x26 0x42]"),
                        "spi-analyzer" => ("SPI", "CS0 TX [0x76 0x00]", "CS0 RX [0x92 0x00]"),
                        _ => ("UART", "AT+PING\\r\\n", "HELLO ZHUL\\r\\n"),
                    };
                    let el_id_proto = el.id.clone();
                    let el_id_send = el.id.clone();
                    let el_id_unlock = el.id.clone();
                    let el_id_status = el.id.clone();
                    let el_id_clear = el.id.clone();
                    let cmd_editing = self.uart_cmd_editing.as_deref() == Some(el.id.as_str());
                    let cmd_disp = if cmd_editing {
                        self.edit_display()
                    } else {
                        self.devices.uart_cmd_input.clone()
                    };
                    let cmd_now = self.devices.uart_cmd_input.clone();

                    let decoded_frames = self
                        .devices
                        .decoded_bus_frames
                        .get(&el.id)
                        .filter(|v| !v.is_empty())
                        .or_else(|| self.devices.decoded_bus_frames.get(proto_tag))
                        .cloned()
                        .unwrap_or_default();

                    let mut log_col = div().flex().flex_col().gap(px(2.0));
                    if !decoded_frames.is_empty() {
                        for df in decoded_frames.iter().rev().take(6) {
                            let hex_hint = if df.raw_hex.is_empty() {
                                String::new()
                            } else {
                                format!(" [{}]", df.raw_hex)
                            };
                            log_col = log_col.child(
                                div()
                                    .text_size(px(t::fs(t::FS_XS)))
                                    .text_color(rgb(t::OK()))
                                    .child(format!("[{} {}] {}{}", df.protocol.tag(), df.dir.as_str(), df.summary, hex_hint)),
                            );
                        }
                    } else if self.devices.proto_log.is_empty() {
                        log_col = log_col.child(
                            div().text_size(px(t::fs(t::FS_XS))).text_color(rgb(t::TEXT3())).child(self.t("暂无收发帧记录")),
                        );
                    } else {
                        for ln in self.devices.proto_log.iter().rev().take(6) {
                            log_col = log_col.child(
                                div().text_size(px(t::fs(t::FS_XS))).text_color(rgb(t::OK())).child(ln.clone()),
                            );
                        }
                    }
                    body = body.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .p_2()
                            .rounded(px(t::R_SM))
                            .bg(rgb(t::BG2()))
                            .border_1()
                            .border_color(rgb(t::LINE()))
                            .child(div().text_size(px(t::fs(t::FS_SM))).text_color(rgb(t::TEXT())).child(self.t("协议仿真终端")))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w(px(0.0))
                                            .px_2()
                                            .py(px(4.0))
                                            .rounded(px(t::R_SM))
                                            .bg(rgb(t::BG0()))
                                            .border_1()
                                            .border_color(rgb(if cmd_editing { t::ACCENT() } else { t::LINE() }))
                                            .text_size(px(t::fs(t::FS_XS)))
                                            .text_color(rgb(t::TEXT()))
                                            .cursor_text()
                                            .on_mouse_down(
                                                MouseButton::Left,
                                                cx.listener(move |this, _ev: &MouseDownEvent, window, cx| {
                                                    cx.stop_propagation();
                                                    this.begin_uart_cmd_edit(&el_id_proto, window, cx);
                                                }),
                                            )
                                            .child(cmd_disp),
                                    )
                                    .child(self.action_button(self.t("发送"), None, cx, move |this, cx| {
                                        if this.uart_cmd_editing.is_some() {
                                            this.commit_uart_cmd_edit(true, cx);
                                        } else {
                                            this.send_uart_command(&el_id_send, &cmd_now, cx);
                                        }
                                    })),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .gap_1()
                                    .child(self.action_button("UNLOCK", None, cx, move |this, cx| {
                                        this.send_uart_command(&el_id_unlock, "UNLOCK", cx);
                                    }))
                                    .child(self.action_button("STATUS", None, cx, move |this, cx| {
                                        this.send_uart_command(&el_id_status, "STATUS", cx);
                                    }))
                                    .child(self.action_button(self.t("发送测试帧 1"), None, cx, move |this, cx| {
                                        this.send_proto_frame(proto_tag, preset_a, cx);
                                    }))
                                    .child(self.action_button(self.t("发送测试帧 2"), None, cx, move |this, cx| {
                                        this.send_proto_frame(proto_tag, preset_b, cx);
                                    }))
                                    .child(self.action_button(self.t("清空日志"), None, cx, move |this, cx| {
                                        this.devices.proto_log.clear();
                                        this.devices.uart_terminal_lines.clear();
                                        this.devices.decoded_bus_frames.remove(&el_id_clear);
                                        this.devices.decoded_bus_frames.remove(proto_tag);
                                        cx.notify();
                                    })),
                            )
                            .child(log_col),
                    );
                }
                // 通用元器件可执行行为模型交互控件与实时输出引脚面板
                if let Some(model) = self.lib.get(comp).and_then(|p| p.behavior.clone()) {
                    let el_id_rt = self.scene.elements[idx].id.clone();
                    let inst_outs: Vec<(String, f64)> = self
                        .runtime
                        .instances
                        .get(&el_id_rt)
                        .map(|i| i.pin_outputs.iter().map(|(k, v)| (k.clone(), *v)).collect())
                        .unwrap_or_default();
                    if !model.controls.is_empty() || !inst_outs.is_empty() {
                        let mut rt_box = div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .p_2()
                            .rounded(px(t::R_SM))
                            .bg(rgb(t::BG2()))
                            .border_1()
                            .border_color(rgb(t::LINE()))
                            .child(
                                div()
                                    .text_size(px(t::fs(t::FS_SM)))
                                    .text_color(rgb(t::TEXT()))
                                    .child(self.t("实时交互与状态")),
                            );
                        for ctrl in &model.controls {
                            let cur = self.runtime.control_value(&el_id_rt, &ctrl.id, ctrl.default);
                            let eid = el_id_rt.clone();
                            let cid = ctrl.id.clone();
                            match ctrl.kind {
                                crate::runtime::ControlKind::Toggle | crate::runtime::ControlKind::Button => {
                                    let on = cur > 0.5;
                                    let next = if on { 0.0 } else { 1.0 };
                                    rt_box = rt_box.child(self.action_button(
                                        format!("{}: {}", ctrl.label, if on { "ON" } else { "OFF" }),
                                        None,
                                        cx,
                                        move |this, cx| {
                                            this.runtime.set_control(&eid, &cid, next);
                                            cx.notify();
                                        },
                                    ));
                                }
                                crate::runtime::ControlKind::Slider => {
                                    let step = ((ctrl.max - ctrl.min) / 20.0).max(0.05);
                                    let v_dn = (cur - step).clamp(ctrl.min, ctrl.max);
                                    let v_up = (cur + step).clamp(ctrl.min, ctrl.max);
                                    let eid2 = eid.clone();
                                    let cid2 = cid.clone();
                                    rt_box = rt_box.child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .gap_1()
                                            .child(
                                                div()
                                                    .text_size(px(t::fs(t::FS_XS)))
                                                    .text_color(rgb(t::TEXT2()))
                                                    .child(format!("{}: {:.2}", ctrl.label, cur)),
                                            )
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap_1()
                                                    .child(self.action_button("-", None, cx, move |this, cx| {
                                                        this.runtime.set_control(&eid, &cid, v_dn);
                                                        this.record_scenario_action(crate::app::scenario::ScenarioAction::SetControl {
                                                            el_id: eid.clone(),
                                                            ctrl_id: cid.clone(),
                                                            value: v_dn,
                                                        });
                                                        cx.notify();
                                                    }))
                                                    .child(self.action_button("+", None, cx, move |this, cx| {
                                                        this.runtime.set_control(&eid2, &cid2, v_up);
                                                        this.record_scenario_action(crate::app::scenario::ScenarioAction::SetControl {
                                                            el_id: eid2.clone(),
                                                            ctrl_id: cid2.clone(),
                                                            value: v_up,
                                                        });
                                                        cx.notify();
                                                    })),
                                            ),
                                    );
                                }
                            }
                        }
                        if !inst_outs.is_empty() {
                            rt_box = rt_box.child(
                                div()
                                    .text_size(px(t::fs(t::FS_XS)))
                                    .text_color(rgb(t::TEXT3()))
                                    .child(self.t("输出引脚")),
                            );
                            for (pin_name, v) in inst_outs {
                                rt_box = rt_box.child(
                                    div()
                                        .flex()
                                        .justify_between()
                                        .text_size(px(t::fs(t::FS_XS)))
                                        .child(div().text_color(rgb(t::TEXT2())).child(pin_name))
                                        .child(div().text_color(rgb(t::OK())).child(format!("{v:.2} V"))),
                                );
                            }
                        }
                        body = body.child(div().h(px(1.0)).bg(rgb(t::LINE())).my_1()).child(rt_box);
                    }
                }
                // PCB 封装与立创料号（BOM / KiCad / 立创贴片衔接）
                {
                    let fp_init = self.scene.elements[idx].footprint.clone().unwrap_or_default();
                    let lcsc_init = self.scene.elements[idx].lcsc.clone().unwrap_or_default();
                    let fp_editing = self.editing_field == Some(crate::app::editor::EditField::ElemFootprint(idx));
                    let lcsc_editing = self.editing_field == Some(crate::app::editor::EditField::ElemLcsc(idx));
                    let fp_disp = if fp_editing {
                        self.edit_display()
                    } else if fp_init.is_empty() {
                        "—".into()
                    } else {
                        fp_init.clone()
                    };
                    let lcsc_disp = if lcsc_editing {
                        self.edit_display()
                    } else if lcsc_init.is_empty() {
                        "—".into()
                    } else {
                        lcsc_init.clone()
                    };
                    let fp_variants: Vec<String> = self
                        .lib
                        .get(&self.scene.elements[idx].component)
                        .and_then(|p| p.pcb.as_ref())
                        .filter(|pcb| pcb.variants.len() > 1)
                        .map(|pcb| pcb.variants.iter().map(|v| v.footprint.clone()).collect())
                        .unwrap_or_default();
                    let variant_pills: Vec<gpui_kit::Div> = fp_variants
                        .into_iter()
                        .map(|vname| {
                            let active = fp_init.eq_ignore_ascii_case(&vname);
                            let vname_c = vname.clone();
                            div()
                                .px(px(5.0))
                                .py(px(1.5))
                                .rounded(px(t::R_SM))
                                .bg(rgb(if active { t::ACCENT_SOFT() } else { t::BG0() }))
                                .border_1()
                                .border_color(rgb(if active { t::ACCENT() } else { t::LINE() }))
                                .text_size(px(t::fs(t::FS_XS)))
                                .text_color(rgb(if active { t::TEXT() } else { t::TEXT2() }))
                                .cursor_pointer()
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _ev: &MouseDownEvent, _w, cx| {
                                        cx.stop_propagation();
                                        let before = this.scene.clone();
                                        if let Some(el) = this.scene.elements.get_mut(idx) {
                                            el.footprint = Some(vname_c.clone());
                                        }
                                        this.push_undo(UndoCmd::SceneSnapshot {
                                            before: Box::new(before),
                                            after: Box::new(this.scene.clone()),
                                        });
                                        this.dirty = true;
                                        cx.emit(crate::app::events::EditorEvent::SceneEdited);
                                        cx.notify();
                                    }),
                                )
                                .child(vname)
                        })
                        .collect();
                    let fp_init_c = fp_init.clone();
                    let lcsc_init_c = lcsc_init.clone();
                    body = body
                        .child(div().h(px(1.0)).bg(rgb(t::LINE())).my_1())
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap_2()
                                .child(div().text_size(px(t::fs(t::FS_XS))).text_color(rgb(t::TEXT2())).child(self.t("封装")))
                                .child(
                                    div()
                                        .w(px(120.0))
                                        .px_2()
                                        .py(px(2.0))
                                        .rounded(px(t::R_SM))
                                        .bg(rgb(t::BG0()))
                                        .border_1()
                                        .border_color(rgb(if fp_editing { t::ACCENT() } else { t::LINE() }))
                                        .text_size(px(t::fs(t::FS_XS)))
                                        .text_color(rgb(if fp_init.is_empty() && !fp_editing { t::TEXT3() } else { t::TEXT() }))
                                        .cursor(gpui_kit::CursorStyle::IBeam)
                                        .on_mouse_down(MouseButton::Left, cx.listener(move |this, _ev: &MouseDownEvent, window, cx| {
                                            cx.stop_propagation();
                                            this.begin_field_edit(crate::app::editor::EditField::ElemFootprint(idx), fp_init_c.clone(), window, cx);
                                        }))
                                        .child(fp_disp),
                                ),
                        )
                        .when(!variant_pills.is_empty(), |d| {
                            d.child(div().flex().flex_wrap().gap_1().children(variant_pills))
                        })
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap_2()
                                .child(div().text_size(px(t::fs(t::FS_XS))).text_color(rgb(t::TEXT2())).child(self.t("料号 (LCSC)")))
                                .child(
                                    div()
                                        .w(px(120.0))
                                        .px_2()
                                        .py(px(2.0))
                                        .rounded(px(t::R_SM))
                                        .bg(rgb(t::BG0()))
                                        .border_1()
                                        .border_color(rgb(if lcsc_editing { t::ACCENT() } else { t::LINE() }))
                                        .text_size(px(t::fs(t::FS_XS)))
                                        .text_color(rgb(if lcsc_init.is_empty() && !lcsc_editing { t::TEXT3() } else { t::TEXT() }))
                                        .cursor(gpui_kit::CursorStyle::IBeam)
                                        .on_mouse_down(MouseButton::Left, cx.listener(move |this, _ev: &MouseDownEvent, window, cx| {
                                            cx.stop_propagation();
                                            this.begin_field_edit(crate::app::editor::EditField::ElemLcsc(idx), lcsc_init_c.clone(), window, cx);
                                        }))
                                        .child(lcsc_disp),
                                ),
                        );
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
                            self.edit_display()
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
            None if self.selected_text.and_then(|ti| self.scene.texts.get(ti)).is_some() => {
                let ti = self.selected_text.unwrap();
                let item = self.scene.texts[ti].clone();
                let editing = self.editing_field == Some(crate::app::editor::EditField::TextContent(ti));
                let txt_disp = if editing { self.edit_display() } else { item.text.clone() };
                let init_txt = item.text.clone();
                let mut sz_row = div().flex().flex_wrap().gap_1();
                for sz in [10.0_f32, 12.0, 14.0, 18.0, 24.0] {
                    let active = (item.style.font_size - sz).abs() < 0.5;
                    sz_row = sz_row.child(
                        div()
                            .px_2()
                            .py(px(2.0))
                            .rounded(px(t::R_SM))
                            .bg(rgb(if active { t::ACCENT_SOFT() } else { t::BG0() }))
                            .border_1()
                            .border_color(rgb(if active { t::ACCENT() } else { t::LINE() }))
                            .text_size(px(t::fs(t::FS_XS)))
                            .text_color(rgb(if active { t::TEXT() } else { t::TEXT2() }))
                            .cursor_pointer()
                            .on_mouse_down(MouseButton::Left, cx.listener(move |this, _ev: &MouseDownEvent, _w, cx| {
                                cx.stop_propagation();
                                this.update_text_style(ti, |s| s.font_size = sz, cx);
                            }))
                            .child(format!("{sz:.0}")),
                    );
                }
                let mut col_row = div().flex().items_center().gap_2();
                let palette: [(Option<u32>, u32); 6] = [
                    (None, t::TEXT()),
                    (Some(0x2563eb), 0x2563eb),
                    (Some(0xdc2626), 0xdc2626),
                    (Some(0x16a34a), 0x16a34a),
                    (Some(0xd97706), 0xd97706),
                    (Some(0x64748b), 0x64748b),
                ];
                for (opt_c, swatch) in palette {
                    let active = item.style.color == opt_c;
                    col_row = col_row.child(
                        div()
                            .w(px(18.0))
                            .h(px(18.0))
                            .rounded(px(9.0))
                            .bg(rgb(swatch))
                            .border_2()
                            .border_color(rgb(if active { t::ACCENT() } else { t::LINE() }))
                            .cursor_pointer()
                            .on_mouse_down(MouseButton::Left, cx.listener(move |this, _ev: &MouseDownEvent, _w, cx| {
                                cx.stop_propagation();
                                this.update_text_style(ti, |s| s.color = opt_c, cx);
                            })),
                    );
                }
                let bold_on = item.style.bold;
                let box_on = item.style.boxed;
                body = body
                    .child(div().text_size(px(t::fs(t::FS_MD))).text_color(rgb(t::TEXT())).child(format!("{} · {}", self.t("文本元素"), item.id)))
                    .child(div().text_size(px(t::fs(t::FS_XS))).text_color(rgb(t::TEXT2())).child(self.t("文本内容")))
                    .child(
                        div()
                            .w_full()
                            .min_h(px(28.0))
                            .px_2()
                            .py_1()
                            .rounded(px(t::R_SM))
                            .bg(rgb(t::BG0()))
                            .border_1()
                            .border_color(rgb(if editing { t::ACCENT() } else { t::LINE() }))
                            .text_size(px(t::fs(t::FS_SM)))
                            .text_color(rgb(t::TEXT()))
                            .cursor(gpui_kit::CursorStyle::IBeam)
                            .on_mouse_down(MouseButton::Left, cx.listener(move |this, _ev: &MouseDownEvent, window, cx| {
                                cx.stop_propagation();
                                this.begin_field_edit(crate::app::editor::EditField::TextContent(ti), init_txt.clone(), window, cx);
                            }))
                            .child(txt_disp),
                    )
                    .child(self.editable_stepper(
                        "X",
                        format!("{:.0}", item.x),
                        crate::app::editor::EditField::TextX(ti),
                        cx,
                        move |this, d| {
                            let before = this.scene.texts.clone();
                            let g = this.grid();
                            if let Some(t) = this.scene.texts.get_mut(ti) { t.x += d * g; }
                            let after = this.scene.texts.clone();
                            this.push_undo(UndoCmd::Texts { before, after });
                            this.dirty = true;
                        },
                    ))
                    .child(self.editable_stepper(
                        "Y",
                        format!("{:.0}", item.y),
                        crate::app::editor::EditField::TextY(ti),
                        cx,
                        move |this, d| {
                            let before = this.scene.texts.clone();
                            let g = this.grid();
                            if let Some(t) = this.scene.texts.get_mut(ti) { t.y += d * g; }
                            let after = this.scene.texts.clone();
                            this.push_undo(UndoCmd::Texts { before, after });
                            this.dirty = true;
                        },
                    ))
                    .child(div().h(px(1.0)).bg(rgb(t::LINE())).my_1())
                    .child(div().text_size(px(t::fs(t::FS_XS))).text_color(rgb(t::TEXT2())).child(self.t("字号")))
                    .child(sz_row)
                    .child(div().text_size(px(t::fs(t::FS_XS))).text_color(rgb(t::TEXT2())).child(self.t("样式")))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .px_2()
                                    .py(px(2.0))
                                    .rounded(px(t::R_SM))
                                    .bg(rgb(if bold_on { t::ACCENT_SOFT() } else { t::BG0() }))
                                    .border_1()
                                    .border_color(rgb(if bold_on { t::ACCENT() } else { t::LINE() }))
                                    .text_size(px(t::fs(t::FS_XS)))
                                    .text_color(rgb(if bold_on { t::TEXT() } else { t::TEXT2() }))
                                    .cursor_pointer()
                                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, _ev: &MouseDownEvent, _w, cx| {
                                        cx.stop_propagation();
                                        this.update_text_style(ti, |s| s.bold = !s.bold, cx);
                                    }))
                                    .child(self.t("加粗")),
                            )
                            .child(
                                div()
                                    .px_2()
                                    .py(px(2.0))
                                    .rounded(px(t::R_SM))
                                    .bg(rgb(if box_on { t::ACCENT_SOFT() } else { t::BG0() }))
                                    .border_1()
                                    .border_color(rgb(if box_on { t::ACCENT() } else { t::LINE() }))
                                    .text_size(px(t::fs(t::FS_XS)))
                                    .text_color(rgb(if box_on { t::TEXT() } else { t::TEXT2() }))
                                    .cursor_pointer()
                                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, _ev: &MouseDownEvent, _w, cx| {
                                        cx.stop_propagation();
                                        this.update_text_style(ti, |s| s.boxed = !s.boxed, cx);
                                    }))
                                    .child(self.t("边框")),
                            ),
                    )
                    .child(div().text_size(px(t::fs(t::FS_XS))).text_color(rgb(t::TEXT2())).child(self.t("颜色")))
                    .child(col_row)
                    .child(div().h(px(1.0)).bg(rgb(t::LINE())).my_1())
                    .child(self.action_button(self.t("删除"), Some(gpui_kit::assets::IconName::Trash), cx, |this, cx| {
                        this.delete_selected_text(cx);
                    }));
            }
            None if self.selected.is_empty() && self.selected_nets.len() == 1 => {
                let net = self.selected_nets[0].clone();
                let editing = self.editing_field.as_ref() == Some(&crate::app::editor::EditField::NetName(net.clone()));
                let disp_name = if editing { self.edit_display() } else { net.clone() };
                let is_remote = self.scene.label_nets.contains(&net);
                let probed = self.probes.iter().any(|p| p == &net);
                let refs = self.scene.nets.get(&net).cloned().unwrap_or_default();
                let net_for_edit = net.clone();
                let net_for_mode = net.clone();
                let net_for_probe = net.clone();
                let mut pin_list = div().flex().flex_col().gap(px(2.0));
                for r in refs.iter().take(12) {
                    pin_list = pin_list.child(
                        div().text_size(px(t::fs(t::FS_XS))).text_color(rgb(t::TEXT2())).child(r.clone()),
                    );
                }
                body = body
                    .child(div().text_size(px(t::fs(t::FS_MD))).text_color(rgb(t::TEXT())).child(self.t("网络属性")))
                    .child(div().text_size(px(t::fs(t::FS_XS))).text_color(rgb(t::TEXT3())).child(self.t("按 E 或点击下方输入框无痕重命名")))
                    .child(div().h(px(1.0)).bg(rgb(t::LINE())).my_1())
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(div().text_size(px(t::fs(t::FS_XS))).text_color(rgb(t::TEXT2())).child(self.t("网络名称")))
                            .child(
                                div()
                                    .w_full()
                                    .px_2()
                                    .py(px(5.0))
                                    .rounded(px(t::R_SM))
                                    .bg(rgb(t::BG0()))
                                    .border_1()
                                    .border_color(rgb(if editing { t::ACCENT() } else { t::LINE() }))
                                    .text_size(px(t::fs(t::FS_SM)))
                                    .text_color(rgb(t::TEXT()))
                                    .cursor_text()
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |this, _ev: &MouseDownEvent, window, cx| {
                                            cx.stop_propagation();
                                            this.begin_field_edit(
                                                crate::app::editor::EditField::NetName(net_for_edit.clone()),
                                                net_for_edit.clone(),
                                                window,
                                                cx,
                                            );
                                        }),
                                    )
                                    .child(disp_name),
                            ),
                    )
                    .child(div().h(px(1.0)).bg(rgb(t::LINE())).my_1())
                    .child(self.action_button(
                        if is_remote { self.t("切换为实体走线") } else { self.t("切换为远程标签接线") },
                        None,
                        cx,
                        move |this, cx| this.toggle_net_label_mode(&net_for_mode, cx),
                    ))
                    .child(self.action_button(
                        if probed { self.t("移除探针") } else { self.t("添加仿真探针") },
                        None,
                        cx,
                        move |this, cx| this.toggle_probe(&net_for_probe, cx),
                    ))
                    .child(div().h(px(1.0)).bg(rgb(t::LINE())).my_1())
                    .child(div().text_size(px(t::fs(t::FS_XS))).text_color(rgb(t::TEXT2())).child(self.t("连接引脚")))
                    .child(pin_list);
            }
            None => {
                let n = self.selected.len();
                let all_issues = self.erc_issues();
                let issues = self.filtered_erc_issues();
                let limit = if self.erc_expanded { issues.len() } else { 6 };
                let hidden_cnt = issues.len().saturating_sub(limit);
                let mut erc_col = div().flex().flex_col().gap_1();
                for issue in issues.iter().take(limit) {
                    let color = if issue.severity == "error" { t::POWER() } else { t::WARN() };
                    let at = issue.at.clone();
                    let clickable = at.is_some();
                    let issue_key = issue.key();
                    let mut left = div()
                        .flex()
                        .flex_1()
                        .min_w(px(0.0))
                        .items_center()
                        .gap_1()
                        .child(div().text_size(px(t::fs(t::FS_XS))).text_color(rgb(color)).child(if issue.severity == "error" { "✗" } else { "!" }))
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.0))
                                .text_size(px(t::fs(t::FS_XS)))
                                .text_color(rgb(t::TEXT2()))
                                .child(crate::i18n::localize(self.settings.lang(), &issue.msg)),
                        );
                    if clickable {
                        let at2 = at.clone().unwrap();
                        left = left
                            .cursor(gpui_kit::CursorStyle::PointingHand)
                            .hover(|s| s.bg(rgb(t::BG3())))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _ev: &MouseDownEvent, _w, cx| {
                                    this.goto_erc(&at2, cx);
                                }),
                            );
                    }
                    let can_nc = at
                        .as_deref()
                        .map(|s| s.contains('.') && (issue.msg.contains("悬空") || issue.msg.contains("floating") || issue.msg.contains("unconnected")))
                        .unwrap_or(false);
                    let nc_pin = if can_nc { at.clone() } else { None };
                    let mut actions = div().flex().items_center().gap_1();
                    if let Some(pin_ref) = nc_pin {
                        actions = actions.child(
                            div()
                                .px_1()
                                .rounded(px(t::R_SM))
                                .text_size(px(t::fs(t::FS_XS)))
                                .text_color(rgb(t::WARN()))
                                .cursor_pointer()
                                .hover(|s| s.bg(rgb(t::BG3())).text_color(rgb(t::TEXT())))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _ev: &MouseDownEvent, _w, cx| {
                                        cx.stop_propagation();
                                        let before = this.scene.clone();
                                        this.scene.no_connects.insert(pin_ref.clone());
                                        this.push_undo(UndoCmd::SceneSnapshot {
                                            before: Box::new(before),
                                            after: Box::new(this.scene.clone()),
                                        });
                                        this.dirty = true;
                                        let msg = format!("{} {pin_ref}", this.t("已标记不连接 ×"));
                                        this.status = msg.clone();
                                        this.show_toast(msg, t::ACCENT(), cx);
                                        cx.emit(crate::app::events::EditorEvent::SceneEdited);
                                        cx.notify();
                                    }),
                                )
                                .child(self.t("标 ×")),
                        );
                    }
                    actions = actions.child(
                        div()
                            .px_1()
                            .rounded(px(t::R_SM))
                            .text_size(px(t::fs(t::FS_XS)))
                            .text_color(rgb(t::TEXT3()))
                            .cursor_pointer()
                            .hover(|s| s.bg(rgb(t::BG3())).text_color(rgb(t::TEXT())))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _ev: &MouseDownEvent, _w, cx| {
                                    cx.stop_propagation();
                                    this.erc_ignored.insert(issue_key.clone());
                                    cx.notify();
                                }),
                            )
                            .child(self.t("忽略")),
                    );
                    let row = div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_1()
                        .px_1()
                        .rounded(px(t::R_SM))
                        .child(left)
                        .child(actions);
                    erc_col = erc_col.child(row);
                }
                if issues.is_empty() {
                    erc_col = erc_col.child(div().text_size(px(t::fs(t::FS_XS))).text_color(rgb(t::OK())).child(self.t("无问题")));
                }
                let filter_btn = |label: String, target: crate::app::editor::ErcFilter, active: bool| {
                    div()
                        .px(px(6.0))
                        .py(px(2.0))
                        .rounded(px(t::R_SM))
                        .bg(rgb(if active { t::ACCENT_SOFT() } else { t::BG0() }))
                        .border_1()
                        .border_color(rgb(if active { t::ACCENT() } else { t::LINE() }))
                        .text_size(px(t::fs(t::FS_XS)))
                        .text_color(rgb(if active { t::TEXT() } else { t::TEXT2() }))
                        .cursor_pointer()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev: &MouseDownEvent, _w, cx| {
                                cx.stop_propagation();
                                this.erc_filter = target;
                                cx.notify();
                            }),
                        )
                        .child(label)
                };
                let expand_lbl = if self.erc_expanded {
                    self.t("收起")
                } else if hidden_cnt > 0 {
                    format!("{} (+{hidden_cnt})", self.t("展开全部"))
                } else {
                    self.t("展开全部")
                };
                let mut filter_row = div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_1()
                    .child(filter_btn(self.t("全部"), crate::app::editor::ErcFilter::All, self.erc_filter == crate::app::editor::ErcFilter::All))
                    .child(filter_btn(self.t("仅错误"), crate::app::editor::ErcFilter::Error, self.erc_filter == crate::app::editor::ErcFilter::Error))
                    .child(filter_btn(self.t("仅警告"), crate::app::editor::ErcFilter::Warning, self.erc_filter == crate::app::editor::ErcFilter::Warning));
                if !self.erc_ignored.is_empty() {
                    let restore_lbl = format!("{} ({})", self.t("恢复已忽略"), self.erc_ignored.len());
                    filter_row = filter_row.child(
                        div()
                            .px(px(6.0))
                            .py(px(2.0))
                            .rounded(px(t::R_SM))
                            .bg(rgb(t::BG0()))
                            .border_1()
                            .border_color(rgb(t::LINE()))
                            .text_size(px(t::fs(t::FS_XS)))
                            .text_color(rgb(t::ACCENT()))
                            .cursor_pointer()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _ev: &MouseDownEvent, _w, cx| {
                                    cx.stop_propagation();
                                    this.erc_ignored.clear();
                                    cx.notify();
                                }),
                            )
                            .child(restore_lbl),
                    );
                }
                body = body
                    .child(div().text_size(px(t::fs(t::FS_SM))).text_color(rgb(t::TEXT3())).child(if n > 1 { format!("{} {n}", self.t("已选中")) } else { self.t("未选中元件") }))
                    .when(n > 1, |d| {
                        use crate::app::align::{Align, Distribute};
                        let align_btn = |lbl: String, a: Align| {
                            div()
                                .px(px(6.0))
                                .py(px(2.0))
                                .rounded(px(t::R_SM))
                                .bg(rgb(t::BG0()))
                                .border_1()
                                .border_color(rgb(t::LINE()))
                                .text_size(px(t::fs(t::FS_XS)))
                                .text_color(rgb(t::TEXT2()))
                                .cursor_pointer()
                                .hover(|s| s.bg(rgb(t::BG3())).text_color(rgb(t::TEXT())))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _ev: &MouseDownEvent, _w, cx| {
                                        cx.stop_propagation();
                                        this.align_selected(a, cx);
                                    }),
                                )
                                .child(lbl)
                        };
                        let dist_btn = |lbl: String, dist: Distribute| {
                            div()
                                .px(px(6.0))
                                .py(px(2.0))
                                .rounded(px(t::R_SM))
                                .bg(rgb(t::BG0()))
                                .border_1()
                                .border_color(rgb(t::LINE()))
                                .text_size(px(t::fs(t::FS_XS)))
                                .text_color(rgb(t::TEXT2()))
                                .cursor_pointer()
                                .hover(|s| s.bg(rgb(t::BG3())).text_color(rgb(t::TEXT())))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _ev: &MouseDownEvent, _w, cx| {
                                        cx.stop_propagation();
                                        this.distribute_selected(dist, cx);
                                    }),
                                )
                                .child(lbl)
                        };
                        d.child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap_1()
                                .child(align_btn(self.t("左对齐"), Align::Left))
                                .child(align_btn(self.t("水平居中"), Align::CenterX))
                                .child(align_btn(self.t("右对齐"), Align::Right))
                                .child(align_btn(self.t("顶对齐"), Align::Top))
                                .child(align_btn(self.t("垂直居中"), Align::CenterY))
                                .child(align_btn(self.t("底对齐"), Align::Bottom))
                                .when(n >= 3, |row| {
                                    row.child(dist_btn(self.t("水平等距"), Distribute::Horizontal))
                                        .child(dist_btn(self.t("垂直等距"), Distribute::Vertical))
                                }),
                        )
                    })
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
                    .child(self.kv(&self.t("远程标记网"), &format!("{}", self.scene.label_nets.len())))
                    .child(self.kv(&self.t("总线"), &format!("{}", self.scene.buses.len())))
                    .child(self.action_button(
                        if self.scene.label_nets.is_empty() {
                            self.t("模块化远程标签接线")
                        } else {
                            self.t("切换全部实体走线")
                        },
                        None,
                        cx,
                        |this, cx| this.toggle_all_nets_label_mode(cx),
                    ))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_1()
                            .child(self.action_button(
                                if self.scene.title_block.is_some() { self.t("工程图框 ✓") } else { self.t("工程图框") },
                                None,
                                cx,
                                |this, cx| this.toggle_title_block(cx),
                            ))
                            .child(self.action_button(self.t("添加模块框"), None, cx, |this, cx| this.add_module_box(cx)))
                            .child(self.action_button(self.t("自动重编号"), None, cx, |this, cx| this.annotate_schematic(cx))),
                    )
                    .child(div().text_size(px(t::fs(t::FS_XS))).text_color(rgb(t::TEXT3())).child(self.t("自动排布与分页预设")))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_1()
                            .child(self.action_button(self.t("单页共边网格"), None, cx, |this, cx| {
                                this.auto_layout_and_paginate(crate::app::scenario::PaginationPreset::SingleSheetGrid, cx);
                            }))
                            .child(self.action_button(self.t("按功能域分页"), None, cx, |this, cx| {
                                this.auto_layout_and_paginate(crate::app::scenario::PaginationPreset::ByFunctionalDomain, cx);
                            }))
                            .child(self.action_button(self.t("按容量分页(≤10)"), None, cx, |this, cx| {
                                this.auto_layout_and_paginate(crate::app::scenario::PaginationPreset::ByComponentBudget(10), cx);
                            })),
                    )
                    .when(self.scene.title_block.is_some(), |d| {
                        let paper = self.scene.title_block.as_ref().map(|tb| tb.paper.clone()).unwrap_or_else(|| "A4".into());
                        d.child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .child(div().text_size(px(t::fs(t::FS_XS))).text_color(rgb(t::TEXT3())).child(self.t("图幅")))
                                .child(self.action_button(
                                    if paper == "A4" { "A4 ✓" } else { "A4" },
                                    None,
                                    cx,
                                    |this, cx| {
                                        if let Some(ref mut tb) = this.scene.title_block {
                                            tb.paper = "A4".into();
                                            this.dirty = true;
                                            cx.emit(crate::app::events::EditorEvent::SceneEdited);
                                            cx.notify();
                                        }
                                    },
                                ))
                                .child(self.action_button(
                                    if paper == "A3" { "A3 ✓" } else { "A3" },
                                    None,
                                    cx,
                                    |this, cx| {
                                        if let Some(ref mut tb) = this.scene.title_block {
                                            tb.paper = "A3".into();
                                            this.dirty = true;
                                            cx.emit(crate::app::events::EditorEvent::SceneEdited);
                                            cx.notify();
                                        }
                                    },
                                )),
                        )
                    })
                    .when(!self.scene.modules.is_empty(), |d| {
                        let mod_rows: Vec<(usize, String)> = self
                            .scene
                            .modules
                            .iter()
                            .enumerate()
                            .map(|(i, m)| (i, m.title.clone()))
                            .collect();
                        let mut mcol = div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(div().text_size(px(t::fs(t::FS_XS))).text_color(rgb(t::TEXT3())).child(format!("{} ({})", self.t("模块框"), mod_rows.len())));
                        for (mi, mtitle) in mod_rows {
                            mcol = mcol.child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .px_1()
                                    .rounded(px(t::R_SM))
                                    .bg(rgb(t::BG0()))
                                    .child(div().text_size(px(t::fs(t::FS_XS))).text_color(rgb(t::TEXT2())).child(mtitle))
                                    .child(
                                        div()
                                            .px_1()
                                            .text_size(px(t::fs(t::FS_XS)))
                                            .text_color(rgb(t::TEXT3()))
                                            .cursor_pointer()
                                            .hover(|s| s.text_color(rgb(t::POWER())))
                                            .on_mouse_down(
                                                MouseButton::Left,
                                                cx.listener(move |this, _ev: &MouseDownEvent, _w, cx| {
                                                    cx.stop_propagation();
                                                    this.delete_module_box(mi, cx);
                                                }),
                                            )
                                            .child("×"),
                                    ),
                            );
                        }
                        d.child(mcol)
                    })
                    .child(div().h(px(1.0)).bg(rgb(t::LINE())).my_1())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(div().text_size(px(t::fs(t::FS_SM))).text_color(rgb(t::TEXT2())).child("ERC"))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .child(div().text_size(px(t::fs(t::FS_XS))).text_color(rgb(t::TEXT3())).child(format!("{}/{}", issues.len(), all_issues.len())))
                                    .when(issues.len() > 6 || self.erc_expanded, |d| {
                                        d.child(
                                            div()
                                                .px_1()
                                                .rounded(px(t::R_SM))
                                                .text_size(px(t::fs(t::FS_XS)))
                                                .text_color(rgb(t::ACCENT()))
                                                .cursor_pointer()
                                                .hover(|s| s.bg(rgb(t::BG3())))
                                                .on_mouse_down(
                                                    MouseButton::Left,
                                                    cx.listener(|this, _ev: &MouseDownEvent, _w, cx| {
                                                        cx.stop_propagation();
                                                        this.erc_expanded = !this.erc_expanded;
                                                        cx.notify();
                                                    }),
                                                )
                                                .child(expand_lbl),
                                        )
                                    }),
                            ),
                    )
                    .child(filter_row)
                    .child(erc_col);
            }
        }
        div()
            .w(px(self.right_w))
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
                            .child(self.action_button(self.t("重做"), Some(gpui_kit::assets::IconName::Redo2), cx, |this, cx| this.redo(cx)))
                            .child(
                                div()
                                    .id("close-inspector")
                                    .px_1()
                                    .rounded(px(t::R_SM))
                                    .text_size(px(t::fs(t::FS_SM)))
                                    .text_color(rgb(t::TEXT3()))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(rgb(t::BG3())).text_color(rgb(t::TEXT())))
                                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _ev: &MouseDownEvent, _w, cx| {
                                        this.toggle_inspector(cx);
                                    }))
                                    .child("×"),
                            ),
                    ),
            )
            .child(div().id("inspector-scroll").flex_1().min_h_0().overflow_y_scroll().p_3().flex().flex_col().gap_2().child(body))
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
