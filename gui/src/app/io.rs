//! 文件读写与导出：保存 / 自动保存恢复 / znet/1 / SVG / PDF / 波形 HTML。
//!
//! 从 `state.rs` 按职责拆出（行为不变，测试守护）。

use crate::app::events::EditorEvent;
use crate::prelude::*;

impl Editor {
    /// 打开任意磁盘路径的原理图场景（`.zsch.json` 或包含 `.zsch.json` 的项目目录），自动加载同目录 `.circuit.jsonl` 并记入最近项目。
    pub(crate) fn open_scene_file(&mut self, path: std::path::PathBuf, label: Option<&str>, cx: &mut Context<Self>) {
        let path = if path.is_dir() {
            let direct = path.join("circuit.zsch.json");
            if direct.is_file() {
                direct
            } else {
                std::fs::read_dir(&path)
                    .ok()
                    .and_then(|rd| {
                        rd.flatten()
                            .map(|e| e.path())
                            .find(|p| p.is_file() && p.to_string_lossy().ends_with(".zsch.json"))
                    })
                    .unwrap_or(direct)
            }
        } else {
            path
        };
        match crate::model::Scene::load(&path) {
            Ok(scene) => {
                self.scene = scene;
                self.scene_path = path.clone();
                self.selected.clear();
                self.selected_nets.clear();
                self.selected_seg = None;
                self.undo.clear();
                self.redo.clear();
                self.probes.clear();
                self.firmware_summaries.clear();
                self.sim_running = false;
                self.sim_duration_ms = self.scene.sim_duration_ms.unwrap_or(self.settings.sim_duration_ms.max(1));
                self.sim_step_us = self.scene.sim_step_us.unwrap_or(self.settings.sim_step_us.max(1));
                self.dirty = false;
                self.playing = false;
                self.examples_open = false;
                let stem = path
                    .file_name()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_default()
                    .trim_end_matches(".zsch.json")
                    .trim_end_matches(".json")
                    .to_string();
                let trace_path = path.with_file_name(format!("{stem}.circuit.jsonl"));
                self.trace = if trace_path.exists() {
                    crate::model::CircuitTrace::load(&trace_path).unwrap_or_default()
                } else {
                    crate::model::CircuitTrace::default()
                };
                self.sample_idx = self.trace.samples.len().saturating_sub(1);
                self.settings.push_recent(&path);
                crate::app::settings::save(&self.settings);
                self.fit_view(cx);
                let disp = label
                    .map(str::to_string)
                    .unwrap_or_else(|| path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or(stem));
                self.status = format!("已打开项目 {disp}");
                cx.emit(EditorEvent::SceneEdited);
                cx.notify();
            }
            Err(e) => {
                self.status = e;
                self.examples_open = false;
                cx.notify();
            }
        }
    }

    /// 弹出系统原生文件选择框打开本地原理图项目（`.zsch.json` 或项目目录）。
    pub(crate) fn pick_scene_file(&mut self, cx: &mut Context<Self>) {
        self.examples_open = false;
        let rx = cx.prompt_for_paths(gpui_kit::PathPromptOptions {
            files: true,
            directories: true,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else { return };
            let Some(chosen) = paths.into_iter().next() else { return };
            let _ = this.update(cx, |ed, cx| {
                ed.open_scene_file(chosen, None, cx);
            });
        })
        .detach();
    }

    /// 加载仓库内置示例场景（自动沿组件根目录、可执行文件目录和当前场景目录向上查找）。
    pub(crate) fn open_example(&mut self, rel_path: &str, label: &str, cx: &mut Context<Self>) {
        let mut resolved = self.roots.join(rel_path);
        if !resolved.is_file() {
            'outer: for start in [
                Some(self.roots.clone()),
                std::env::current_exe().ok().and_then(|p| p.parent().map(std::path::Path::to_path_buf)),
                self.scene_path.parent().map(std::path::Path::to_path_buf),
            ]
            .into_iter()
            .flatten()
            {
                let mut cur = Some(start.as_path());
                for _ in 0..5 {
                    let Some(dir) = cur else { break };
                    let cand = dir.join(rel_path);
                    if cand.is_file() {
                        resolved = cand;
                        break 'outer;
                    }
                    cur = dir.parent();
                }
            }
        }
        self.open_scene_file(resolved, Some(label), cx);
    }

    pub(crate) fn save(&mut self, cx: &mut Context<Self>) {
        match self.scene.save(&self.scene_path) {
            Ok(()) => {
                self.save_pcb_file();
                self.dirty = false;
                self.status = self.t("已保存");
            }
            Err(e) => {
                self.status = e;
                cx.emit(EditorEvent::Status(self.status.clone()));
            }
        }
        crate::app::autosave::clear(&self.scene_path);
        cx.emit(EditorEvent::Saved);
        cx.notify();
    }

    /// 从自动保存恢复场景（崩溃恢复）。
    pub(crate) fn restore_autosave(&mut self, cx: &mut Context<Self>) {
        let Some(scene) = crate::app::autosave::load(&self.scene_path) else {
            self.status = "没有可恢复的自动保存".into();
            cx.notify();
            return;
        };
        self.scene = scene;
        self.selected.clear();
        self.selected_nets.clear();
        self.dirty = true;
        self.status = "已从自动保存恢复（建议另存/保存场景）".into();
        cx.emit(EditorEvent::SceneEdited);
        cx.notify();
    }

    pub(crate) fn export_znet(&self) -> Result<String, String> {
        let merged = crate::model::labels::merge_global(&self.scene.nets, &self.scene.net_labels);
        let mut scene = self.scene.clone();
        scene.nets = merged;
        let io_v = self.scene.io_v.unwrap_or(3.3);
        let json = crate::model::export_znet_json(&scene, &self.lib, io_v)?;
        let stem = self
            .scene_path
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default()
            .trim_end_matches(".zsch.json")
            .trim_end_matches(".json")
            .to_string();
        let path = self.scene_path.with_file_name(format!("{stem}.znet.json"));
        std::fs::write(&path, json).map_err(|e| format!("写 {} 失败：{e}", path.display()))?;
        Ok(path.display().to_string())
    }

    /// 弹出系统原生「另存为」对话框选择导出路径（测试模式下直接写入默认路径）。
    pub(crate) fn prompt_export_path(
        &mut self,
        default_path: std::path::PathBuf,
        cx: &mut Context<Self>,
        on_path: impl FnOnce(&mut Self, std::path::PathBuf, &mut Context<Self>) + 'static,
    ) {
        if cfg!(test) {
            on_path(self, default_path, cx);
            return;
        }
        let dir = default_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| std::path::Path::new("."))
            .to_path_buf();
        let suggested = default_path
            .file_name()
            .and_then(|s| s.to_str())
            .map(|s| s.to_string());
        let rx = cx.prompt_for_new_path(&dir, suggested.as_deref());
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(chosen))) = rx.await else { return };
            let _ = this.update(cx, |ed, cx| on_path(ed, chosen, cx));
        })
        .detach();
    }

    pub(crate) fn export(&mut self, cx: &mut Context<Self>) {
        let default_out = self.export_path_with_suffix(".znet.json");
        self.prompt_export_path(default_out, cx, |ed, out, cx| {
            let merged = crate::model::labels::merge_global(&ed.scene.nets, &ed.scene.net_labels);
            let mut scene = ed.scene.clone();
            scene.nets = merged;
            let io_v = ed.scene.io_v.unwrap_or(3.3);
            match crate::model::export_znet_json(&scene, &ed.lib, io_v)
                .and_then(|j| std::fs::write(&out, j).map_err(|e| format!("写 {} 失败：{e}", out.display())))
            {
                Ok(()) => {
                    let p = out.display().to_string();
                    ed.status = format!("已导出网表 {p}");
                    cx.emit(EditorEvent::Exported(p));
                }
                Err(e) => {
                    ed.status = e;
                    cx.emit(EditorEvent::Status(ed.status.clone()));
                }
            }
            cx.notify();
        });
    }

    /// 导出当前场景为 SVG（系统「另存为」对话框）。
    pub(crate) fn export_svg(&mut self, cx: &mut Context<Self>) {
        let default_out = if cfg!(test) {
            self.scene_path.with_extension("svg")
        } else {
            self.export_path_with_suffix(".svg")
        };
        self.prompt_export_path(default_out, cx, |ed, out, cx| {
            match crate::render::svg::export_scene_svg(&ed.scene, &ed.lib, &out) {
                Ok(()) => {
                    ed.status = format!("已导出 SVG {}", out.display());
                    cx.emit(EditorEvent::Exported(out.display().to_string()));
                }
                Err(e) => ed.status = e,
            }
            cx.notify();
        });
    }

    /// 导出当前场景为单页 PDF（系统「另存为」对话框，可直接打印）。
    pub(crate) fn export_pdf(&mut self, cx: &mut Context<Self>) {
        let default_out = if cfg!(test) {
            self.scene_path.with_extension("pdf")
        } else {
            self.export_path_with_suffix(".pdf")
        };
        self.prompt_export_path(default_out, cx, |ed, out, cx| {
            match crate::render::pdf::export_scene_pdf(&ed.scene, &ed.lib, &out) {
                Ok(()) => {
                    ed.status = format!("已导出 PDF {}", out.display());
                    cx.emit(EditorEvent::Exported(out.display().to_string()));
                }
                Err(e) => ed.status = e,
            }
            cx.notify();
        });
    }

    pub(crate) fn export_path_with_suffix(&self, suffix: &str) -> std::path::PathBuf {
        let stem = self
            .scene_path
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "schematic".into())
            .trim_end_matches(".zsch.json")
            .trim_end_matches(".json")
            .to_string();
        self.scene_path.with_file_name(format!("{stem}{suffix}"))
    }

    /// 导出为 KiCad 7/8/9 原理图（`.kicad_sch`，系统「另存为」对话框）。
    pub(crate) fn export_kicad(&mut self, cx: &mut Context<Self>) {
        let default_out = self.export_path_with_suffix(".kicad_sch");
        self.prompt_export_path(default_out, cx, |ed, out, cx| {
            let text = crate::model::eda_export::export_kicad_sch(&ed.scene, &ed.lib);
            match std::fs::write(&out, text) {
                Ok(()) => {
                    ed.status = format!("已导出 KiCad {}", out.display());
                    cx.emit(EditorEvent::Exported(out.display().to_string()));
                }
                Err(e) => ed.status = format!("写 {} 失败：{e}", out.display()),
            }
            cx.notify();
        });
    }

    /// 导出为立创EDA / EasyEDA 原理图 JSON（`.easyeda.json`，系统「另存为」对话框）。
    pub(crate) fn export_easyeda(&mut self, cx: &mut Context<Self>) {
        let default_out = self.export_path_with_suffix(".easyeda.json");
        self.prompt_export_path(default_out, cx, |ed, out, cx| {
            match crate::model::eda_export::export_easyeda_json(&ed.scene, &ed.lib)
                .and_then(|j| std::fs::write(&out, j).map_err(|e| format!("写 {} 失败：{e}", out.display())))
            {
                Ok(()) => {
                    ed.status = format!("已导出 EasyEDA {}", out.display());
                    cx.emit(EditorEvent::Exported(out.display().to_string()));
                }
                Err(e) => ed.status = e,
            }
            cx.notify();
        });
    }

    /// 导出为 SPICE 网表（`.cir`，系统「另存为」对话框；若含子图自动展平）。
    pub(crate) fn export_spice(&mut self, cx: &mut Context<Self>) {
        let default_out = self.export_path_with_suffix(".cir");
        self.prompt_export_path(default_out, cx, |ed, out, cx| {
            let base = ed.scene_path.parent().unwrap_or_else(|| std::path::Path::new("."));
            let scene = crate::model::sheet::flatten_hierarchy(&ed.scene, base).unwrap_or_else(|_| ed.scene.clone());
            let text = crate::model::eda_export::export_spice_netlist(&scene, &ed.lib);
            match std::fs::write(&out, text) {
                Ok(()) => {
                    ed.status = format!("已导出 SPICE {}", out.display());
                    cx.emit(EditorEvent::Exported(out.display().to_string()));
                }
                Err(e) => ed.status = format!("写 {} 失败：{e}", out.display()),
            }
            cx.notify();
        });
    }

    /// 导出为 BOM 物料清单（`.bom.csv`，系统「另存为」对话框；若含子图自动展平）。
    pub(crate) fn export_bom(&mut self, cx: &mut Context<Self>) {
        let default_out = self.export_path_with_suffix(".bom.csv");
        self.prompt_export_path(default_out, cx, |ed, out, cx| {
            let base = ed.scene_path.parent().unwrap_or_else(|| std::path::Path::new("."));
            let scene = crate::model::sheet::flatten_hierarchy(&ed.scene, base).unwrap_or_else(|_| ed.scene.clone());
            let text = crate::model::eda_export::export_bom_csv(&scene, &ed.lib);
            match std::fs::write(&out, text) {
                Ok(()) => {
                    ed.status = format!("已导出 BOM {}", out.display());
                    cx.emit(EditorEvent::Exported(out.display().to_string()));
                }
                Err(e) => ed.status = format!("写 {} 失败：{e}", out.display()),
            }
            cx.notify();
        });
    }

    /// 导出探针波形为 CSV（`.wave.csv`，系统「另存为」对话框）。
    pub(crate) fn export_waves_csv(&mut self, cx: &mut Context<Self>) {
        let series = self.probe_series();
        if series.is_empty() {
            self.status = self.t("还没有探针：右键网络 → 添加仿真探针");
            cx.notify();
            return;
        }
        let times: Vec<f64> = self.trace.samples.iter().map(|s| s.t_us as f64).collect();
        let csv = crate::app::wave_export::render_csv(&times, &series);
        let default_out = self.export_path_with_suffix(".wave.csv");
        self.prompt_export_path(default_out, cx, move |ed, out, cx| {
            match std::fs::write(&out, &csv) {
                Ok(()) => {
                    let msg = format!("{} {}", ed.t("已导出波形 CSV"), out.display());
                    ed.status = msg.clone();
                    ed.show_toast(msg, t::OK(), cx);
                    cx.emit(EditorEvent::Exported(out.display().to_string()));
                }
                Err(e) => ed.status = format!("写 {} 失败：{e}", out.display()),
            }
            cx.notify();
        });
    }

    /// 导出探针波形为自包含 HTML（内嵌 ECharts，系统「另存为」对话框）。
    pub(crate) fn export_waves_html(&mut self, cx: &mut Context<Self>) {
        let series = self.probe_series();
        if series.is_empty() {
            self.status = self.t("还没有探针：右键网络 → 添加仿真探针");
            cx.notify();
            return;
        }
        let Some(js_path) = crate::paths::asset_file("viz/echarts.min.js") else {
            self.status = format!("找不到 ECharts 资源：{}", "assets/viz/echarts.min.js");
            cx.notify();
            return;
        };
        let js = std::fs::read_to_string(&js_path).unwrap_or_default();
        let times: Vec<f64> = self.trace.samples.iter().map(|s| s.t_us as f64).collect();
        let title = self
            .scene_path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let html = crate::app::wave_export::render_html(&title, &times, &series, &js);
        let default_out = if cfg!(test) {
            self.scene_path.with_extension("waves.html")
        } else {
            self.export_path_with_suffix(".waves.html")
        };
        self.prompt_export_path(default_out, cx, move |ed, out, cx| {
            match std::fs::write(&out, html) {
                Ok(()) => {
                    ed.status = format!("已导出波形 {}", out.display());
                    cx.emit(EditorEvent::Exported(out.display().to_string()));
                }
                Err(e) => ed.status = format!("写波形失败：{e}"),
            }
            cx.notify();
        });
    }

    /// 热重载器件库（包含 `roots/components/*` 及用户通过 GUI 导入的 `custom_pkg_dirs`）。
    pub(crate) fn reload_component_library(&mut self, cx: &mut Context<Self>) {
        self.lib = crate::model::Library::load_with_extras(&self.roots, &self.custom_pkg_dirs);
        self.lib_thumb_cache.clear();
        self.runtime.instances.clear();
        self.prim_cache = crate::app::render_cache::PrimsCache::new();
        self.seg_cache.borrow_mut().take();
        self.seg_index_cache.borrow_mut().take();
        self.pin_cache.borrow_mut().take();
        self.status = format!("{} ({})", self.t("已重新加载器件库"), self.lib.packages.len());
        cx.emit(EditorEvent::SceneEdited);
        cx.notify();
    }

    /// 校验并导入第三方/本地元器件包目录，立即热重载器件库并展开其所在分类。
    pub(crate) fn import_component_package(&mut self, pkg_dir: std::path::PathBuf, cx: &mut Context<Self>) -> Result<(), String> {
        let pkg = crate::model::Library::validate_package_dir(&pkg_dir)?;
        if !self.custom_pkg_dirs.contains(&pkg_dir) {
            self.custom_pkg_dirs.push(pkg_dir);
        }
        self.reload_component_library(cx);
        let group_key = crate::ui::library::library_group_of(&pkg.category, &pkg.id, &pkg.dir);
        self.lib_expanded.insert(group_key);
        let disp = pkg.display_name(self.settings.lang());
        self.status = format!("{} {disp}", self.t("已导入元器件包"));
        cx.notify();
        Ok(())
    }

    /// 弹出目录选择器导入自定义元器件包。
    pub(crate) fn pick_and_import_component_package(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(gpui_kit::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else { return };
            let Some(chosen) = paths.into_iter().next() else { return };
            let _ = this.update(cx, |ed, cx| {
                if let Err(e) = ed.import_component_package(chosen, cx) {
                    ed.status = format!("{}: {e}", ed.t("导入元器件包失败"));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn apply_imported_scene(&mut self, scene: crate::model::Scene, label: &str, status_prefix: &'static str, cx: &mut Context<Self>) {
        self.scene = scene;
        self.selected.clear();
        self.selected_nets.clear();
        self.selected_seg = None;
        self.selected_bus = None;
        self.selected_text = None;
        self.undo.clear();
        self.redo.clear();
        self.probes.clear();
        self.firmware_summaries.clear();
        self.sim_running = false;
        self.playing = false;
        self.trace = crate::model::CircuitTrace::default();
        self.sample_idx = 0;
        self.dirty = true;
        self.prim_cache = crate::app::render_cache::PrimsCache::new();
        self.seg_cache.borrow_mut().take();
        self.seg_index_cache.borrow_mut().take();
        self.pin_cache.borrow_mut().take();
        self.fit_view(cx);
        self.status = format!("{} {label}", self.t(status_prefix));
        cx.emit(EditorEvent::SceneEdited);
        cx.notify();
    }

    /// 从文本导入 KiCad `.kicad_sch` 原理图到当前编辑器。
    pub(crate) fn import_kicad_str(&mut self, src: &str, label: &str, cx: &mut Context<Self>) -> Result<(), String> {
        let scene = crate::model::eda_import::import_kicad_sch(src, &self.lib)?;
        self.apply_imported_scene(scene, label, "已导入 KiCad", cx);
        Ok(())
    }

    /// 从文本导入立创EDA `.easyeda.json` 原理图到当前编辑器。
    pub(crate) fn import_easyeda_str(&mut self, src: &str, label: &str, cx: &mut Context<Self>) -> Result<(), String> {
        let scene = crate::model::eda_import::import_easyeda_json(src, &self.lib)?;
        self.apply_imported_scene(scene, label, "已导入立创EDA", cx);
        Ok(())
    }

    /// 弹出文件选择框导入 KiCad `.kicad_sch` 原理图。
    pub(crate) fn pick_and_import_kicad(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(gpui_kit::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else { return };
            let Some(chosen) = paths.into_iter().next() else { return };
            let name = chosen.file_name().and_then(|s| s.to_str()).unwrap_or("kicad_sch").to_string();
            let res = std::fs::read_to_string(&chosen).map_err(|e| format!("读取失败：{e}"));
            let _ = this.update(cx, |ed, cx| match res.and_then(|s| ed.import_kicad_str(&s, &name, cx)) {
                Ok(()) => {}
                Err(e) => {
                    ed.status = format!("{}: {e}", ed.t("导入 KiCad 失败"));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// 弹出文件选择框导入立创EDA `.easyeda.json` 原理图。
    pub(crate) fn pick_and_import_easyeda(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(gpui_kit::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else { return };
            let Some(chosen) = paths.into_iter().next() else { return };
            let name = chosen.file_name().and_then(|s| s.to_str()).unwrap_or("easyeda.json").to_string();
            let res = std::fs::read_to_string(&chosen).map_err(|e| format!("读取失败：{e}"));
            let _ = this.update(cx, |ed, cx| match res.and_then(|s| ed.import_easyeda_str(&s, &name, cx)) {
                Ok(()) => {}
                Err(e) => {
                    ed.status = format!("{}: {e}", ed.t("导入立创EDA 失败"));
                    cx.notify();
                }
            });
        })
        .detach();
    }
}
