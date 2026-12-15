//! 自动保存 / 崩溃恢复：把当前场景周期性写到用户配置目录的 autosave 文件。
//!
//! * 路径：`<config>/autosave-<场景文件名>.json`（`ZS_GUI_AUTOSAVE` 可覆盖，测试用）；
//! * 恢复：`load()`；`is_newer_than(scene)` 判断是否比磁盘场景新（启动时提示/菜单恢复）。

use std::path::{Path, PathBuf};

use crate::model::Scene;

pub fn path_for(scene_path: &Path) -> PathBuf {
    if let Ok(p) = std::env::var("ZS_GUI_AUTOSAVE") {
        return PathBuf::from(p);
    }
    let stem = scene_path
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "scene.zsch.json".into());
    let base = crate::app::settings::config_path()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(std::env::temp_dir);
    base.join(format!("autosave-{stem}"))
}

pub fn save(scene_path: &Path, scene: &Scene) {
    let path = path_for(scene_path);
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(text) = serde_json::to_string_pretty(scene) {
        let _ = std::fs::write(path, text);
    }
}

pub fn load(scene_path: &Path) -> Option<Scene> {
    let text = std::fs::read_to_string(path_for(scene_path)).ok()?;
    serde_json::from_str(&text).ok()
}

#[allow(dead_code)] // 供外部/测试查询
pub fn exists(scene_path: &Path) -> bool {
    path_for(scene_path).is_file()
}

/// autosave 是否比磁盘场景更新（有可恢复内容）。
pub fn is_newer_than(scene_path: &Path) -> bool {
    let auto = std::fs::metadata(path_for(scene_path)).and_then(|m| m.modified()).ok();
    let disk = std::fs::metadata(scene_path).and_then(|m| m.modified()).ok();
    match (auto, disk) {
        (Some(a), Some(d)) => a > d,
        (Some(_), None) => true,
        _ => false,
    }
}

/// 清理 autosave（恢复/保存成功后调用）。
pub fn clear(scene_path: &Path) {
    let _ = std::fs::remove_file(path_for(scene_path));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Scene, Sheet};

    fn scene() -> Scene {
        Scene {
            format: "zsch/1".into(),
            sheet: Sheet { w: 100.0, h: 100.0, grid: 20.0, symbol_scale: None },
            elements: Vec::new(),
            nets: Default::default(),
            values: Default::default(),
            io_v: Some(3.3),
            net_routes: Default::default(),
            wire_45: Default::default(),
            net_trunks: Default::default(),
            net_labels: Default::default(),
            buses: Default::default(),
            subsheets: Default::default(),
            sim_duration_ms: None,
            sim_step_us: None,
            no_connects: std::collections::BTreeSet::new(),
            title_block: None,
            modules: Vec::new(),
            page_name: "主图".into(),
            extra_pages: Vec::new(),
            label_nets: Default::default(),
            net_port_pos: Default::default(),
            net_label_pos: Default::default(),
            texts: Default::default(),
        }
    }

    #[test]
    fn save_load_roundtrip() {
        let dir = std::env::temp_dir().join("zs-gui-autosave-test");
        std::fs::create_dir_all(&dir).unwrap();
        std::env::set_var("ZS_GUI_AUTOSAVE", dir.join("auto.json"));
        let sp = dir.join("scene.zsch.json");
        std::fs::write(&sp, "{}").unwrap();
        save(&sp, &scene());
        assert!(exists(&sp));
        let loaded = load(&sp).expect("应能恢复");
        assert_eq!(loaded.io_v, Some(3.3));
        clear(&sp);
        assert!(!exists(&sp));
        std::env::remove_var("ZS_GUI_AUTOSAVE");
    }
}
