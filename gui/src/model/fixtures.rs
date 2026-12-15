//! 测试/演示用场景生成器。

use crate::model::library::Library;
use crate::model::scene::{Element, Scene, Sheet};

/// 生成 N 个元件的压力场景（P4 性能基准/压力截图用）。
pub fn perf_scene(roots: &std::path::Path, n: usize) -> (Library, Scene) {
    let lib = Library::load(roots);
    let mut scene = Scene {
        format: "zsch/1".into(),
        sheet: Sheet { w: 1080.0, h: 760.0, grid: 20.0, symbol_scale: None },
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
    };
    let cols = 32usize;
    for k in 0..n {
        let (x, y) = ((k % cols) as f32 * 150.0 + 80.0, (k / cols) as f32 * 120.0 + 80.0);
        let id = format!("R{k}");
        scene.nets.insert(format!("N{k}"), vec![format!("{id}.a"), format!("{id}.b")]);
        scene.elements.push(Element {
            id,
            component: "resistor".into(),
            symbol: "resistor.iec".into(),
            x,
            y,
            rotation: if k % 2 == 0 { 0 } else { 90 },
            mirror: false,
            pins: std::collections::BTreeMap::from([
                ("a".to_string(), format!("N{k}")),
                ("b".to_string(), format!("N{k}")),
            ]),
            params: Default::default(),
            pin_drives: Default::default(),
            firmware: None,
            footprint: None,
            lcsc: None,
        });
    }
    (lib, scene)
}
