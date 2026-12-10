//! `zs net` —— 无头电气网络求解。
//!
//! 与 `zs run` / `zs test` 的分工：那两条跑**固件**，这一条跑**电路**。
//! 同一个二进制、同一套退出码约定，无头、无 GUI、无外部依赖。
//!
//! 支持的档位：直流工作点 / 瞬态（`--tran`，后向欧拉）；
//! 参数误差：`--mode worst`（两个最坏角）/ `--mode mc`（蒙特卡洛，可复现）。

use std::path::PathBuf;
use std::process::ExitCode;
use zs_net::{Netlist, VarConfig, VarMode};

const USAGE: &str = "用法：zs net <网表.json> [选项]

网表格式 znet/1（参考 spec/conformance/divider.net.json）

分析：
  （默认）            直流工作点（电容开路、电感短路）
  --tran              瞬态（后向欧拉，固定步长）
  --dt <时长>         步长，如 1us（--tran 必填）
  --tstop <时长>      时长，如 1ms（--tran 必填）
  --probe <名字>      探针：节点名取电压 / 元件 id 取电流（可重复）
  --snapshot-out <文件>  把瞬态末态快照（zsnap/1）写盘，供断点续跑
  --snapshot-in <文件>   从快照继续（--tstop 表示「再跑多久」）
  --model <命令>      外部元件包（zmodel/1）；网表里有 kind:external 时必填

参数误差（元件参数写成 {\"nominal\":…, \"tolerance\":0.01, \"dist\":\"uniform\"}）：
  --mode nominal|worst|mc   默认 nominal；worst=两角；mc=蒙特卡洛
  --seed <N>               蒙特卡洛种子（同网表+同种子 → 逐字节相同）
  --samples <N>            蒙特卡洛样本数（默认 100）

输出：
  --out <文件>        把 zres/1 JSON 写进文件
  --json              把 zres/1 JSON 打到标准输出

退出码：0 求解成功 ｜ 1 求解失败（诊断） ｜ 2 用法或输入错误";

/// 解析 `1us` / `10ms` / `2.5s` 这类时长，返回秒。
fn parse_secs(s: &str) -> Option<f64> {
    let s = s.trim();
    let (num, mul) = if let Some(v) = s.strip_suffix("us") {
        (v, 1e-6)
    } else if let Some(v) = s.strip_suffix("ns") {
        (v, 1e-9)
    } else if let Some(v) = s.strip_suffix("ms") {
        (v, 1e-3)
    } else if let Some(v) = s.strip_suffix('s') {
        (v, 1.0)
    } else {
        (s, 1.0)
    };
    num.trim().parse::<f64>().ok().map(|v| v * mul)
}

fn usage(msg: &str) -> ExitCode {
    eprintln!("error: {msg}\n{USAGE}");
    ExitCode::from(2)
}

pub fn cmd_net(args: &[String]) -> ExitCode {
    let mut path: Option<PathBuf> = None;
    let mut out: Option<PathBuf> = None;
    let mut json_stdout = false;
    let mut tran = false;
    let mut dt: Option<f64> = None;
    let mut tstop: Option<f64> = None;
    let mut probes: Vec<String> = Vec::new();
    let mut snap_out: Option<PathBuf> = None;
    let mut snap_in: Option<PathBuf> = None;
    let mut model_cmd: Option<String> = None;
    let mut vcfg = VarConfig::default();

    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        match a.as_str() {
            "--out" => {
                i += 1;
                match args.get(i) {
                    Some(v) => out = Some(PathBuf::from(v)),
                    None => return usage("--out 需要文件路径"),
                }
            }
            "--json" => json_stdout = true,
            "--model" => {
                i += 1;
                match args.get(i) {
                    Some(v) => model_cmd = Some(v.clone()),
                    None => return usage("--model 需要命令行，如 \"zs-model-diode\""),
                }
            }
            "--snapshot-out" => {
                i += 1;
                match args.get(i) {
                    Some(v) => snap_out = Some(PathBuf::from(v)),
                    None => return usage("--snapshot-out 需要文件路径"),
                }
            }
            "--snapshot-in" => {
                i += 1;
                match args.get(i) {
                    Some(v) => snap_in = Some(PathBuf::from(v)),
                    None => return usage("--snapshot-in 需要文件路径"),
                }
            }
            "--tran" => tran = true,
            "--dt" => {
                i += 1;
                match args.get(i).and_then(|s| parse_secs(s)) {
                    Some(v) => dt = Some(v),
                    None => return usage("--dt 需要时长，如 1us"),
                }
            }
            "--tstop" => {
                i += 1;
                match args.get(i).and_then(|s| parse_secs(s)) {
                    Some(v) => tstop = Some(v),
                    None => return usage("--tstop 需要时长，如 1ms"),
                }
            }
            "--probe" => {
                i += 1;
                match args.get(i) {
                    Some(v) => probes.push(v.clone()),
                    None => return usage("--probe 需要节点名或元件 id"),
                }
            }
            "--mode" => {
                i += 1;
                match args.get(i).and_then(|s| VarMode::parse(s)) {
                    Some(m) => vcfg.mode = m,
                    None => return usage("--mode 只支持 nominal / worst / mc"),
                }
            }
            "--seed" => {
                i += 1;
                match args.get(i).and_then(|s| s.parse::<u64>().ok()) {
                    Some(v) => vcfg.seed = v,
                    None => return usage("--seed 需要非负整数"),
                }
            }
            "--samples" => {
                i += 1;
                match args.get(i).and_then(|s| s.parse::<usize>().ok()) {
                    Some(v) if v >= 1 => vcfg.samples = v,
                    _ => return usage("--samples 需要 ≥1 的整数"),
                }
            }
            other if other.starts_with('-') => return usage(&format!("未知选项 `{other}`")),
            other => path = Some(PathBuf::from(other)),
        }
        i += 1;
    }

    let Some(path) = path else {
        return usage("缺少网表路径");
    };
    let src = match std::fs::read_to_string(&path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("error: 读取网表 {} 失败：{e}", path.display());
            return ExitCode::from(2);
        }
    };

    let netlist = match Netlist::parse(&src) {
        Ok(n) => n,
        Err(d) => {
            eprintln!("{}", d.render_text());
            return ExitCode::from(2);
        }
    };

    // 有外部包元件时：启动包进程、init、求解、报告调用次数
    let mut model_host: Option<zs_net::model::ModelHost> = None;
    if !netlist.external_instances().is_empty() && !tran {
        let cmd = match &model_cmd {
            Some(c) => c.clone(),
            None => {
                eprintln!(
                    "error: 网表里有 `kind: external` 元件，需要 `--model <命令>` 指定模型包"
                );
                return ExitCode::from(2);
            }
        };
        let parts: Vec<String> = cmd.split_whitespace().map(|s| s.to_string()).collect();
        let mut host = match zs_net::model::ModelHost::spawn(&parts) {
            Ok(h) => h,
            Err(e) => {
                eprintln!("error: {e}");
                return ExitCode::from(2);
            }
        };
        let insts = netlist.external_instances();
        if let Err(e) = host.init(&insts) {
            eprintln!("error: {e}");
            return ExitCode::from(1);
        }
        model_host = Some(host);
    }

    let (rendered_text, rendered_json) = if tran {
        let (Some(dt), Some(tstop)) = (dt, tstop) else {
            return usage("--tran 需要同时给 --dt 与 --tstop");
        };
        if probes.is_empty() {
            return usage("--tran 需要至少一个 --probe（节点名或元件 id）");
        }
        if vcfg.mode == VarMode::Nominal {
            // 快照续跑：从 `--snapshot-in` 的时刻再跑 `--tstop`
            let tran_res = match &snap_in {
                None => netlist.solve_tran(dt, tstop, &probes),
                Some(path) => match std::fs::read_to_string(path) {
                    Ok(s) => match zs_net::Snapshot::from_json(&s) {
                        Ok(snap) => netlist.solve_tran_continue(dt, tstop, &probes, &snap),
                        Err(d) => {
                            eprintln!("{}", d.render_text());
                            return ExitCode::from(2);
                        }
                    },
                    Err(e) => {
                        eprintln!("error: 读取快照 {} 失败：{e}", path.display());
                        return ExitCode::from(2);
                    }
                },
            };
            match tran_res {
                Ok(t) => {
                    if let Some(dest) = &snap_out {
                        if let Err(e) = std::fs::write(dest, t.state.to_json()) {
                            eprintln!("error: 写快照 {} 失败：{e}", dest.display());
                            return ExitCode::from(2);
                        }
                        println!("已写出快照：{}（第 {} 步）", dest.display(), t.state.step);
                    }
                    (t.render_text(), t.to_json())
                }
                Err(d) => {
                    eprintln!("{}", d.render_text());
                    return ExitCode::from(1);
                }
            }
        } else {
            match netlist.solve_tran_varied(dt, tstop, &probes, &vcfg) {
                Ok(r) => {
                    for w in &r.warnings {
                        eprintln!("提示：{w}");
                    }
                    (r.render_text("tran"), r.to_json("tran"))
                }
                Err(d) => {
                    eprintln!("{}", d.render_text());
                    return ExitCode::from(1);
                }
            }
        }
    } else if model_host.is_some() {
        let mut host = model_host.take().unwrap();
        let evals_before = host.evals();
        match netlist.solve_op_with(Some(&mut host)) {
            Ok(s) => {
                let stats = format!(
                    "外部模型包：已调用 {} 次批量求值（共 {} 个实例次）",
                    host.evals() - evals_before,
                    host.item_evals()
                );
                (format!("{}\n{stats}\n", s.render_text()), s.to_json())
            }
            Err(d) => {
                eprintln!("{}", d.render_text());
                return ExitCode::from(1);
            }
        }
    } else {
        match netlist.solve_op_varied(&vcfg) {
            Ok(r) => {
                for w in &r.warnings {
                    eprintln!("提示：{w}");
                }
                (r.render_text("op"), r.to_json("op"))
            }
            Err(d) => {
                eprintln!("{}", d.render_text());
                return ExitCode::from(1);
            }
        }
    };

    if let Some(dest) = &out {
        if let Err(e) = std::fs::write(dest, &rendered_json) {
            eprintln!("error: 写 {} 失败：{e}", dest.display());
            return ExitCode::from(2);
        }
        println!("已写出求解结果：{}", dest.display());
    }
    if json_stdout {
        print!("{rendered_json}");
    } else if out.is_none() {
        print!("{rendered_text}");
    }
    ExitCode::SUCCESS
}
