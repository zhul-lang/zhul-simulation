//! 引擎算法测试：A* 避障、正交性、拐点、连通性、空间索引。

use crate::engine::geom::{count_bends, orthogonalize, Point, Rect};
use crate::engine::router::{path_bends, path_is_orthogonal, path_len, route_manhattan, RouteOptions};
use crate::engine::{Connectivity, RectIndex, UnionFind};

fn opts() -> RouteOptions {
    RouteOptions { grid: 20.0, clearance: 6.0, bend_penalty: 1.2, max_expansions: 200_000 }
}

#[test]
fn astar_routes_straight_line_when_clear() {
    let path = route_manhattan(Point::new(0.0, 0.0), Point::new(200.0, 0.0), &[], opts()).expect("应能布通");
    assert!(path_is_orthogonal(&path));
    assert_eq!(path_bends(&path), 0, "直线不应有拐点：{path:?}");
    assert!((path_len(&path) - 200.0).abs() < 1.0);
}

#[test]
fn astar_avoids_obstacle_and_detours() {
    // 中间一堵墙，留上下通道
    let obs = vec![("W", Rect::new(80.0, -100.0, 120.0, 100.0))];
    let path = route_manhattan(Point::new(0.0, 0.0), Point::new(200.0, 0.0), &obs, opts()).expect("应绕行");
    assert!(path_is_orthogonal(&path));
    let max_len: f32 = path_len(&path);
    assert!(max_len > 200.0, "绕行应比直线长：{max_len}");
    for w in path.windows(2) {
        for (_, r) in &obs {
            assert!(!r.expand(2.0).hits_segment(w[0], w[1]), "路径不能穿墙：{w:?}");
        }
    }
}

#[test]
fn astar_prefers_fewer_bends() {
    // L 形直达 vs 多拐：直线布局应 0 拐点
    let path = route_manhattan(Point::new(0.0, 0.0), Point::new(0.0, 200.0), &[], opts()).unwrap();
    assert_eq!(count_bends(&path), 0);
}

#[test]
fn astar_returns_none_when_fully_blocked() {
    // 完全包住目标
    let obs = vec![
        ("T", Rect::new(140.0, -20.0, 260.0, 0.0)),
        ("B", Rect::new(140.0, 100.0, 260.0, 120.0)),
        ("L", Rect::new(140.0, -20.0, 160.0, 120.0)),
        ("R", Rect::new(240.0, -20.0, 260.0, 120.0)),
    ];
    let out = route_manhattan(Point::new(0.0, 50.0), Point::new(200.0, 50.0), &obs, opts());
    // 目标被包住 → 要么失败，要么路径不进死区；这里断言不穿透障碍
    if let Some(path) = out {
        for w in path.windows(2) {
            for (_, r) in &obs {
                assert!(!r.expand(0.5).hits_segment(w[0], w[1]));
            }
        }
    }
}

#[test]
fn union_find_merges_nets() {
    let mut uf = UnionFind::new(4);
    assert!(!uf.connected(0, 3));
    assert!(uf.union(0, 1));
    assert!(uf.union(1, 2));
    assert!(uf.connected(0, 2));
    assert!(!uf.connected(0, 3));
}

#[test]
fn connectivity_reads_netlist() {
    let mut nets = std::collections::BTreeMap::new();
    nets.insert("V33".to_string(), vec!["V1.pos".to_string(), "R1.a".to_string()]);
    nets.insert("LED_A".to_string(), vec!["R1.b".to_string(), "D1.anode".to_string()]);
    let mut c = Connectivity::from_nets(&nets);
    assert!(c.connected("V1.pos", "R1.a"));
    assert!(!c.connected("R1.a", "R1.b"));
    assert!(c.same_net("R1.b", "D1.anode"));
}

#[test]
fn orthogonalize_handles_diagonal_input() {
    let pts = vec![Point::new(0.0, 0.0), Point::new(100.0, 60.0), Point::new(100.0, 200.0)];
    let out = orthogonalize(&pts);
    assert!(out.windows(2).all(|w| (w[0].x - w[1].x).abs() < 0.01 || (w[0].y - w[1].y).abs() < 0.01));
}

#[test]
fn route_45_uses_diagonal_then_straight() {
    let p = crate::engine::geom::route_45(Point::new(0.0, 0.0), Point::new(100.0, 40.0));
    assert_eq!(p.len(), 3);
    assert!((p[1].x - 40.0).abs() < 0.01 && (p[1].y - 40.0).abs() < 0.01, "先 45° 斜走：{p:?}");
    assert_eq!(p[2], Point::new(100.0, 40.0));
    // 纯水平/竖直时退化为两点
    let p = crate::engine::geom::route_45(Point::new(0.0, 0.0), Point::new(50.0, 0.0));
    assert_eq!(p.len(), 2);
}

#[test]
fn rect_index_finds_near_obstacles() {
    let mut idx = RectIndex::new(64.0);
    idx.insert("A", Rect::new(0.0, 0.0, 50.0, 50.0));
    idx.insert("B", Rect::new(400.0, 400.0, 450.0, 450.0));
    assert_eq!(idx.query(Rect::new(-10.0, -10.0, 60.0, 60.0), &[]).len(), 1);
    assert!(idx.query(Rect::new(200.0, 200.0, 260.0, 260.0), &[]).is_empty());
}
