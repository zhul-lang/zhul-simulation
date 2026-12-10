//! `zmodel/1` —— **元件包协议**（外部模型宿主）。
//!
//! 设计依据：[`docs/22-轻量原理图标准（草案）`](../../docs/22-轻量原理图标准（草案）.md)§3.5 与
//! 本轮讨论的三条硬规矩：
//!
//! 1. **包只算数值，引擎做 stamping**：包返回的是线性化伴随模型 `(gd, ieq)`，
//!    不是"整个解"。矩阵装配、LU、收敛判定永远在引擎里——否则每个包都要自己实现一遍求解器。
//! 2. **常驻进程 + 批处理**：一条消息带**所有实例**，不是一实例一条。
//!    按每实例一次消息算，一万步 × 十几个非线性元件 = 几十万次 IPC，秒级开销；
//!    批处理把它压到"每步一条"。
//! 3. **失败即中止**：包报错、超时、答复不合法，一律显式失败，不猜。
//!
//! ## 协议（每条一行 JSON，UTF-8，LF 结尾）
//!
//! ```text
//! 引擎 → 包: {"op":"hello"}
//! 包 → 引擎: {"ok":true,"protocol":"zmodel/1","requires":"zs-net/1"}
//!
//! 引擎 → 包: {"op":"init","instances":[{"id":"D1","params":{"is_a":1e-12}}]}
//! 包 → 引擎: {"ok":true}
//!
//! 引擎 → 包: {"op":"eval","t_us":100,"items":[{"id":"D1","v":0.65}]}
//! 包 → 引擎: {"ok":true,"items":[{"id":"D1","i":0.0012,"gd":0.046,"ieq":-0.0288}]}
//!
//! 引擎 → 包: {"op":"snapshot"}  → {"ok":true,"blob":{…}}
//! 引擎 → 包: {"op":"restore","blob":{…}} → {"ok":true}
//! 引擎 → 包: {"op":"bye"}
//! ```
//!
//! `eval` 返回的伴随模型语义是 `i = gd·v + ieq`（诺顿等效），`v` 为**引脚 0 相对引脚 1** 的电压。
//! `brightness`（可选，0..1）供 LED 类元件直接给出光强。

use crate::json::{self, Json};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

/// 协议版本。**改了就要换版本号**，并让新引擎拒绝旧包（反之亦然）。
pub const PROTOCOL: &str = "zmodel/1";

/// 外部模型实例的初始化参数。
#[derive(Debug, Clone, PartialEq)]
pub struct ModelInstance {
    pub id: String,
    /// 参数名 → 值（闭集由模型自己定义，引擎只负责透传）。
    pub params: Vec<(String, f64)>,
}

/// 一次 `eval` 的请求项。
#[derive(Debug, Clone, PartialEq)]
pub struct EvalItem {
    pub id: String,
    /// 引脚 0 相对引脚 1 的电压。
    pub v: f64,
}

/// 一次 `eval` 的答复项（**线性化伴随模型**）。
#[derive(Debug, Clone, PartialEq)]
pub struct Companion {
    pub id: String,
    /// 等效电导（S）。
    pub gd: f64,
    /// 等效电流源（A），语义 `i = gd·v + ieq`。
    pub ieq: f64,
    /// 该瞬间的电流（供观测量/诊断用）。
    pub i: f64,
    /// LED 类元件的归一化亮度。
    pub brightness: Option<f64>,
}

/// 外部模型宿主：启动一个包进程并按协议通信。
pub struct ModelHost {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    /// 已调用的 eval 次数（用于报告"批处理到底省了多少"）。
    evals: u64,
    /// 已求值的实例次数（用于对比：若一实例一条消息，会是多少次 IPC）。
    item_evals: u64,
    name: String,
}

impl std::fmt::Debug for ModelHost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ModelHost")
            .field("name", &self.name)
            .field("evals", &self.evals)
            .field("item_evals", &self.item_evals)
            .finish()
    }
}

impl ModelHost {
    /// 启动包进程并完成握手。`cmd` 是命令行（第一段是可执行文件）。
    pub fn spawn(cmd: &[String]) -> Result<Self, String> {
        if cmd.is_empty() {
            return Err("模型命令为空".into());
        }
        let mut child = Command::new(&cmd[0])
            .args(&cmd[1..])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .map_err(|e| format!("启动模型包 `{}` 失败：{e}", cmd[0]))?;
        let stdin = child.stdin.take().ok_or("拿不到模型包的 stdin")?;
        let stdout = BufReader::new(child.stdout.take().ok_or("拿不到模型包的 stdout")?);
        let mut host = Self {
            child,
            stdin,
            stdout,
            evals: 0,
            item_evals: 0,
            name: cmd[0].clone(),
        };
        // 握手：确认协议版本
        let r = host.request("{\"op\":\"hello\"}")?;
        if !r.get("ok").and_then(|v| v.as_bool()).unwrap_or(false) {
            return Err("模型包握手失败（hello 返回 ok=false）".into());
        }
        let proto = r.get("protocol").and_then(|v| v.as_str()).unwrap_or("");
        if proto != PROTOCOL {
            return Err(format!(
                "模型包协议是 `{proto}`，引擎要求 `{PROTOCOL}`；不匹配不能猜"
            ));
        }
        Ok(host)
    }

    /// 初始化实例表（一次消息带全部实例）。
    pub fn init(&mut self, instances: &[ModelInstance]) -> Result<(), String> {
        let mut s = String::from("{\"op\":\"init\",\"instances\":[");
        for (i, m) in instances.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            s.push_str("{\"id\":");
            s.push_str(&json::str_to_json(&m.id));
            s.push_str(",\"params\":{");
            for (j, (k, v)) in m.params.iter().enumerate() {
                if j > 0 {
                    s.push(',');
                }
                s.push_str(&json::str_to_json(k));
                s.push(':');
                s.push_str(&json::num_to_json(*v));
            }
            s.push_str("}}");
        }
        s.push_str("]}");
        let r = self.request(&s)?;
        if !r.get("ok").and_then(|v| v.as_bool()).unwrap_or(false) {
            return Err(format!("模型包 init 失败：{}", err_text(&r)));
        }
        Ok(())
    }

    /// **批量求值**：一条消息带所有实例（这是性能的关键）。
    pub fn eval(&mut self, t_us: u64, items: &[EvalItem]) -> Result<Vec<Companion>, String> {
        if items.is_empty() {
            return Ok(Vec::new());
        }
        let mut s = format!("{{\"op\":\"eval\",\"t_us\":{t_us},\"items\":[");
        for (i, it) in items.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            s.push_str("{\"id\":");
            s.push_str(&json::str_to_json(&it.id));
            s.push_str(",\"v\":");
            s.push_str(&json::num_to_json(it.v));
            s.push('}');
        }
        s.push_str("]}");
        let r = self.request(&s)?;
        self.evals += 1;
        self.item_evals += items.len() as u64;
        if !r.get("ok").and_then(|v| v.as_bool()).unwrap_or(false) {
            return Err(format!(
                "模型包 eval 失败（第 {} 次）：{}",
                self.evals,
                err_text(&r)
            ));
        }
        let arr = r
            .get("items")
            .and_then(|v| v.as_arr())
            .ok_or("模型包 eval 答复缺少 items 数组")?;
        if arr.len() != items.len() {
            return Err(format!(
                "模型包 eval 答复条数不对：请求 {} 条，返回 {} 条",
                items.len(),
                arr.len()
            ));
        }
        let mut out = Vec::with_capacity(arr.len());
        for (req, it) in items.iter().zip(arr) {
            let id = it.get("id").and_then(|v| v.as_str()).unwrap_or("");
            if id != req.id {
                return Err(format!(
                    "模型包 eval 答复顺序不对：请求 `{}`，返回 `{id}`",
                    req.id
                ));
            }
            let gd = it
                .get("gd")
                .and_then(|v| v.as_finite())
                .ok_or_else(|| format!("实例 `{id}` 的答复缺少有效 `gd`"))?;
            let ieq = it
                .get("ieq")
                .and_then(|v| v.as_finite())
                .ok_or_else(|| format!("实例 `{id}` 的答复缺少有效 `ieq`"))?;
            let i = it
                .get("i")
                .and_then(|v| v.as_finite())
                .unwrap_or(gd * req.v + ieq);
            let brightness = it.get("brightness").and_then(|v| v.as_finite());
            out.push(Companion {
                id: id.to_string(),
                gd,
                ieq,
                i,
                brightness,
            });
        }
        Ok(out)
    }

    pub fn evals(&self) -> u64 {
        self.evals
    }
    pub fn item_evals(&self) -> u64 {
        self.item_evals
    }

    fn request(&mut self, line: &str) -> Result<Json, String> {
        writeln!(self.stdin, "{line}").map_err(|e| format!("写模型包失败：{e}"))?;
        self.stdin
            .flush()
            .map_err(|e| format!("刷新模型包管道失败：{e}"))?;
        let mut buf = String::new();
        let n = self
            .stdout
            .read_line(&mut buf)
            .map_err(|e| format!("读模型包答复失败：{e}"))?;
        if n == 0 {
            return Err("模型包进程意外关闭（没等到答复）".into());
        }
        json::parse(buf.trim())
            .map_err(|e| format!("模型包答复不是合法 JSON：{e}（原文：{}）", buf.trim()))
    }
}

impl Drop for ModelHost {
    fn drop(&mut self) {
        // 先礼后兵：发 `bye`，然后**限时**结束进程。
        //
        // **不能只 `wait()`**：包可能不理会 `bye`（或根本不是一个合规的包），
        // 那样 `wait()` 会永久阻塞——测试里就踩到过，整个 `cargo test` 挂死。
        // 宿主的责任是"一定能退出"，而不是"相信对方会配合"。
        let _ = writeln!(self.stdin, "{{\"op\":\"bye\"}}");
        let _ = self.stdin.flush();
        // 给 100 ms 体面退出的机会，然后强制杀掉。
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(100);
        loop {
            match self.child.try_wait() {
                Ok(Some(_)) => return,
                Ok(None) => {
                    if std::time::Instant::now() >= deadline {
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                Err(_) => break,
            }
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn err_text(j: &Json) -> String {
    j.get("error")
        .and_then(|v| v.as_str())
        .unwrap_or("（包没有给出 error 字段）")
        .to_string()
}
