//! 连接点（junction，实心点）判定：底图要在哪些世界坐标画实心节点。
//!
//! 从 `render/prim.rs` 抽出的纯函数（不依赖 GPUI），便于单测：
//! * **主干网**（≥3 引脚且 `Scene.net_trunks` 有记录）：连接点 = `engine::trunk_branch` 输出的 T 形点
//!   （分支接在主干内部、或主干端点被 ≥2 条分支共用）。引脚处不画点——引脚只是分支末端；
//! * **其它网**：沿用旧规则（保证截图基线不变）——≥3 引脚或带手动走线的网，在每个引脚处画点。
//!
//! 返回 `(网名, 世界坐标)`，按网名（BTreeMap 顺序）再按点顺序输出，保证可复现。

use crate::model::Scene;

/// 计算全部连接点。`pin_pos` 把 `"元件.引脚"` 引用解析为世界坐标（解析失败返回 `None`，该引脚被跳过）。
pub fn net_junctions(scene: &Scene, pin_pos: impl Fn(&str) -> Option<(f32, f32)>) -> Vec<(String, (f32, f32))> {
    let mut out = Vec::new();
    for (net, refs) in &scene.nets {
        // 主干网：只在 T 形接点画点
        if refs.len() >= 3 {
            if let Some(trunk) = scene.net_trunks.get(net) {
                let pts: Vec<crate::engine::Point> =
                    refs.iter().filter_map(|r| pin_pos(r)).map(|p| crate::engine::Point::new(p.0, p.1)).collect();
                if pts.len() >= 2 {
                    for j in crate::engine::trunk_branch(&pts, *trunk).junctions {
                        out.push((net.clone(), (j.x, j.y)));
                    }
                    continue;
                }
            }
        }
        // 旧规则：端点不足 3 且无手动走线 → 不画（也免去查坐标）
        let routed = scene.net_routes.get(net).map(|r| r.len() >= 2).unwrap_or(false);
        if refs.len() < 3 && !routed {
            continue;
        }
        let pts: Vec<(f32, f32)> = refs.iter().filter_map(|r| pin_pos(r)).collect();
        if pts.len() >= 3 || routed {
            out.extend(pts.into_iter().map(|p| (net.clone(), p)));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 三端网 N1（引脚 (0,40)/(200,160)/(400,40)），可选水平主干 y=100。
    fn scene(with_trunk: bool) -> Scene {
        let mut v = serde_json::json!({
            "format": "zsch/1",
            "sheet": {"w": 800.0, "h": 600.0, "grid": 20.0},
            "elements": [],
            "nets": {"N1": ["A.p", "B.p", "C.p"], "N2": ["D.p", "E.p"]}
        });
        if with_trunk {
            v["net_trunks"] = serde_json::json!({"N1": {"axis": "Horizontal", "coord": 100.0}});
        }
        serde_json::from_value(v).expect("测试场景")
    }

    fn pins(r: &str) -> Option<(f32, f32)> {
        match r {
            "A.p" => Some((0.0, 40.0)),
            "B.p" => Some((200.0, 160.0)),
            "C.p" => Some((400.0, 40.0)),
            "D.p" => Some((0.0, 300.0)),
            "E.p" => Some((100.0, 300.0)),
            _ => None,
        }
    }

    #[test]
    fn trunk_net_dots_only_at_tee() {
        let j = net_junctions(&scene(true), pins);
        assert_eq!(j, vec![("N1".to_string(), (200.0, 100.0))], "主干网只在 T 点画点，引脚不画");
    }

    #[test]
    fn legacy_rule_kept_without_trunk() {
        // 无主干的三端网：旧规则在每个引脚画点；两端无手动走线的 N2 不画
        let j = net_junctions(&scene(false), pins);
        assert_eq!(j.len(), 3, "{j:?}");
        assert!(j.iter().all(|(n, _)| n == "N1"));
    }
}
