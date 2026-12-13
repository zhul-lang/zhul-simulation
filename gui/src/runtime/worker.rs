//! L3 常驻外部可执行插件桥接（NDJSON stdio 管道，事件驱动唤醒，不每步 fork）。

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize)]
pub struct WorkerRequest<'a> {
    pub t_us: u64,
    pub pins: &'a BTreeMap<String, f64>,
    pub params: &'a BTreeMap<String, f64>,
    pub controls: &'a BTreeMap<String, f64>,
}

#[derive(Debug, Deserialize, Default)]
pub struct WorkerResponse {
    #[serde(default)]
    pub pins_out: BTreeMap<String, f64>,
    #[serde(default)]
    #[allow(dead_code)]
    pub next_wakeup_us: Option<u64>,
}

/// 常驻子进程句柄：仿真开始时按需拉起一次，析构时自动清理。
pub struct StdioWorker {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

impl StdioWorker {
    pub fn spawn(cmd_argv: &[String], cwd: &Path) -> Result<Self, String> {
        let Some((prog, args)) = cmd_argv.split_first() else {
            return Err("worker exec 为空".into());
        };
        let mut child = Command::new(prog)
            .args(args)
            .current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("无法启动插件进程 {prog}: {e}"))?;
        let stdin = child.stdin.take().ok_or("无法接管 worker stdin")?;
        let stdout = BufReader::new(child.stdout.take().ok_or("无法接管 worker stdout")?);
        Ok(Self { child, stdin, stdout })
    }

    pub fn step(&mut self, req: &WorkerRequest<'_>) -> Result<WorkerResponse, String> {
        let line = serde_json::to_string(req).map_err(|e| e.to_string())?;
        writeln!(self.stdin, "{line}").map_err(|e| format!("写入 worker 失败: {e}"))?;
        self.stdin.flush().map_err(|e| format!("刷新 worker 失败: {e}"))?;
        let mut resp = String::new();
        self.stdout.read_line(&mut resp).map_err(|e| format!("读取 worker 失败: {e}"))?;
        serde_json::from_str::<WorkerResponse>(resp.trim()).map_err(|e| format!("解析 worker 响应失败: {e}"))
    }
}

impl Drop for StdioWorker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
