//! `zmodel/1` 协议与**真实包进程**的端到端测试。
//!
//! 用工作区里的参考包 `zs-model-diode`（指数律二极管）跑一遍：
//! 握手 → init → 批量 eval → 求解 → 结果自洽。
//! 这是"元件是任意语言的可执行包"这条架构的可执行证据。

use zs_net::{model::ModelHost, Netlist};

fn model_bin() -> String {
    env!("CARGO_BIN_EXE_zs-model-diode").to_string()
}

const NETLIST: &str = r#"{"format":"znet/1","ground":"GND","elements":[
    {"id":"V1","kind":"vsource","pins":["V33","GND"],"voltage_v":3.3},
    {"id":"R1","kind":"resistor","pins":["V33","A"],"resistance_ohm":330},
    {"id":"D1","kind":"external","pins":["A","GND"],"model":"behavioral_diode",
     "params":{"is_a":1e-12,"emission_n":1.8,"thermal_v":0.025852}}
]}"#;

/// 握手必须校验协议版本；用参考包跑通 init + 批量 eval。
#[test]
fn protocol_handshake_init_and_batched_eval() {
    let nl = Netlist::parse(NETLIST).unwrap();
    let insts = nl.external_instances();
    assert_eq!(insts.len(), 1);
    assert_eq!(insts[0].id, "D1");

    let mut host = ModelHost::spawn(&[model_bin()]).expect("握手要成功");
    host.init(&insts).expect("init 要成功");

    // 一次消息求两个工作点（批量）：说明 0.65V 与 0.70V 的电流方向正确
    let items = vec![
        zs_net::model::EvalItem {
            id: "D1".into(),
            v: 0.65,
        },
        zs_net::model::EvalItem {
            id: "D1".into(),
            v: 0.70,
        },
    ];
    let r = host.eval(0, &items).expect("eval 要成功");
    assert_eq!(r.len(), 2, "批量答复条数要对应");
    assert!(r[0].gd > 0.0 && r[1].gd > 0.0, "电导必须为正");
    assert!(r[1].i > r[0].i, "电压更高时电流必须更大");
    // 伴随模型自洽：gd·v + ieq 应当等于包给出的 i
    for (item, c) in items.iter().zip(&r) {
        let recomputed = c.gd * item.v + c.ieq;
        assert!(
            (recomputed - c.i).abs() < 1e-12,
            "伴随模型不自洽：gd·v+ieq={recomputed} i={}",
            c.i
        );
    }
    assert_eq!(host.evals(), 1, "两次求值应只发一条消息（批量）");
    assert_eq!(host.item_evals(), 2);
}

/// 参考包能把整条电路解出来，且**解与电阻电流自洽**（KCL）。
#[test]
fn solver_uses_the_package_and_satisfies_kcl() {
    let nl = Netlist::parse(NETLIST).unwrap();
    let mut host = ModelHost::spawn(&[model_bin()]).expect("握手要成功");
    host.init(&nl.external_instances()).expect("init");
    let s = nl.solve_op_with(Some(&mut host)).expect("求解要成功");
    let d = s.elem("D1").unwrap();
    let r = s.elem("R1").unwrap();
    assert!(
        (d.current_a - r.current_a).abs() < 1e-9,
        "KCL 不成立：二极管 {:.6} A vs 电阻 {:.6} A",
        d.current_a,
        r.current_a
    );
    assert!(
        (0.9..=1.2).contains(&d.voltage_v),
        "导通压降应在 0.9~1.2V（该参数组），实际 {}",
        d.voltage_v
    );
    // 包调用次数 = 牛顿轮数，远小于"实例数 × 轮数 × 2"那种朴素实现
    assert!(
        host.evals() >= 3 && host.evals() <= 60,
        "批量求值次数应在个位到几十：{}",
        host.evals()
    );
}

/// 协议版本不匹配必须报错（拿一个 echo 型假包模拟）。
#[test]
fn wrong_protocol_version_is_rejected() {
    // 用 `sh -c` 造一个"假包"：hello 返回别的协议版本
    let host = ModelHost::spawn(&[
        "sh".to_string(),
        "-c".to_string(),
        r#"while read -r l; do echo '{"ok":true,"protocol":"zmodel/0"}'; done"#.to_string(),
    ]);
    // spawn 内部会握手 → 必须失败
    assert!(host.is_err(), "协议版本不匹配必须拒绝");
    let msg = host.unwrap_err();
    assert!(
        msg.contains("zmodel/0") || msg.contains("协议"),
        "报错要点明版本：{msg}"
    );
}
