//! 资源路径解析：开发运行（gui/ 下）和 .app 打包运行（Contents/Resources）都能找到
//! 组件包（components/）与场景（scenes/）。
//!
//! `cargo run` 时以 `CARGO_MANIFEST_DIR/..`（= zhul-simulation 根）为准；
//! .app 双击/`open` 时 cwd 通常是 `/`，则以可执行文件旁的 `Contents/Resources` 为准。

use std::path::{Path, PathBuf};

fn has_components(dir: &Path) -> bool {
    dir.join("components").is_dir()
}

/// .app 包内的 Resources 目录（可执行文件在 Contents/MacOS/）。
pub fn resources_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?.parent()?.join("Resources");
    dir.is_dir().then_some(dir)
}

/// 仓库/分发包根目录（含 components/ 与 scenes/ 的那一层）。
pub fn repo_root() -> PathBuf {
    if let Ok(p) = std::env::var("ZS_REPO_ROOT") {
        let p = PathBuf::from(p);
        if has_components(&p) {
            return p;
        }
    }
    if let Some(res) = resources_dir().filter(|r| has_components(r)) {
        return res;
    }
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let mut cur = Some(manifest.as_path());
    while let Some(dir) = cur {
        if has_components(dir) {
            return dir.to_path_buf();
        }
        cur = dir.parent();
    }
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let mut cur = Some(cwd.as_path());
    while let Some(dir) = cur {
        if has_components(dir) {
            return dir.to_path_buf();
        }
        cur = dir.parent();
    }
    PathBuf::from("../")
}

/// 组件包根目录（`Library::load` 接受"含 components/ 的目录"）。
pub fn roots() -> PathBuf {
    repo_root()
}

/// 找场景文件：显式参数 → 根目录相对 → 打包 Resources 相对 → 默认 led 场景。
pub fn resolve_scene(arg: Option<&str>) -> PathBuf {
    let root = repo_root();
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(a) = arg {
        candidates.push(PathBuf::from(a));
        if let Some(res) = resources_dir() {
            candidates.push(res.join(a));
        }
        candidates.push(root.join(a));
        candidates.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(a));
    }
    if let Some(res) = resources_dir() {
        candidates.push(res.join("scenes/led.zsch.json"));
    }
    candidates.push(root.join("scenes/led.zsch.json"));
    candidates.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("scenes/led.zsch.json"));
    candidates
        .iter()
        .find(|p| p.is_file())
        .cloned()
        .unwrap_or_else(|| PathBuf::from("scenes/led.zsch.json"))
}

/// 查找随程序分发的静态资源（如 `viz/echarts.min.js`）：
/// 仓库根 `assets/` → `.app/Contents/Resources/assets/` → 编译期 manifest 的 `../assets/`。
pub fn asset_file(rel: &str) -> Option<PathBuf> {
    let mut candidates = vec![repo_root().join("assets").join(rel)];
    if let Some(res) = resources_dir() {
        candidates.push(res.join("assets").join(rel));
    }
    candidates.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../assets").join(rel));
    candidates.into_iter().find(|p| p.is_file())
}
