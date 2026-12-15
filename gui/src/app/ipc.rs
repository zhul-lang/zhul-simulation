//! `zs-gui --cli` 本地 AI 操控与窗口截图 IPC 协议（零外部依赖，纯 `std::net` + JSON）。
//!
//! - `zs-gui` 启动后自动在 `127.0.0.1:47892`（可通过 `ZS_GUI_ADDR` 覆盖）监听单行 JSON 指令；
//! - `zs-gui --cli <subcommand> [args...]` 作为轻量客户端连接正在运行的 `zs-gui` 实例，执行 UI 操控或窗口截图并输出 JSON。

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use serde_json::{json, Value};

use crate::app::editor::WorkspaceMode;
use crate::prelude::*;

pub fn ipc_addr() -> String {
    std::env::var("ZS_GUI_ADDR").unwrap_or_else(|_| "127.0.0.1:47892".to_string())
}

pub struct IpcRequest {
    pub payload: Value,
    pub reply: Sender<Value>,
}

/// 启动后台 IPC 监听线程，返回供 GPUI 主线程轮询的指令接收端。
pub fn start_ipc_server() -> Receiver<IpcRequest> {
    let (tx, rx) = mpsc::channel::<IpcRequest>();
    std::thread::spawn(move || {
        let addr = ipc_addr();
        let Ok(listener) = TcpListener::bind(&addr) else {
            return;
        };
        for stream in listener.incoming().flatten() {
            let tx_c = tx.clone();
            std::thread::spawn(move || handle_tcp_client(stream, tx_c));
        }
    });
    rx
}

fn handle_tcp_client(mut stream: TcpStream, tx: Sender<IpcRequest>) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(15)));
    let mut reader = BufReader::new(match stream.try_clone() {
        Ok(s) => s,
        Err(_) => return,
    });
    let mut line = String::new();
    if reader.read_line(&mut line).is_err() || line.trim().is_empty() {
        return;
    }
    let payload: Value = match serde_json::from_str(line.trim()) {
        Ok(v) => v,
        Err(e) => {
            let _ = writeln!(stream, "{}", json!({"ok": false, "error": format!("invalid json: {e}")}));
            return;
        }
    };
    let (rtx, rrx) = mpsc::channel();
    if tx.send(IpcRequest { payload, reply: rtx }).is_err() {
        let _ = writeln!(stream, "{}", json!({"ok": false, "error": "gui main loop closed"}));
        return;
    }
    let mut resp = match rrx.recv_timeout(Duration::from_secs(15)) {
        Ok(v) => v,
        Err(_) => json!({"ok": false, "error": "gui command timed out"}),
    };
    // 若为窗口截图命令：在后台线程等待 180ms 让 GPUI 完成 Metal 帧提交后截取本进程窗口
    if let Some(out_path) = resp.get("__screenshot_out").and_then(|v| v.as_str()).map(|s| s.to_string()) {
        std::thread::sleep(Duration::from_millis(180));
        resp = capture_own_window_png(&out_path);
    }
    let _ = writeln!(stream, "{resp}");
    let _ = stream.flush();
}

/// 截取当前 `zs-gui` 进程主窗口为 PNG（macOS 精确按 CGWindowID 截取，不混入桌面背景）。
fn capture_own_window_png(out_path: &str) -> Value {
    let out = PathBuf::from(out_path);
    if let Some(parent) = out.parent() {
        if !parent.as_os_str().is_empty() {
            let _ = std::fs::create_dir_all(parent);
        }
    }
    let pid = std::process::id();
    #[cfg(target_os = "macos")]
    {
        // 用系统自带 CoreGraphics 通过 python/swift 查找本进程最大窗口的 CGWindowID
        let wid_out = std::process::Command::new("swift")
            .args([
                "-e",
                &format!(
                    "import CoreGraphics\n\
                     let list = CGWindowListCopyWindowInfo(.optionOnScreenOnly, kCGNullWindowID) as? [[String: Any]] ?? []\n\
                     var best: (Int, Double) = (0, 0)\n\
                     for w in list {{\n\
                       if let p = w[kCGWindowOwnerPID as String] as? Int, p == {pid},\n\
                          let num = w[kCGWindowNumber as String] as? Int,\n\
                          let b = w[kCGWindowBounds as String] as? [String: Double] {{\n\
                         let area = (b[\"Width\"] ?? 0) * (b[\"Height\"] ?? 0)\n\
                         if area > best.1 {{ best = (num, area) }}\n\
                       }}\n\
                     }}\n\
                     if best.0 > 0 {{ print(best.0) }}"
                ),
            ])
            .output();
        let wid = wid_out
            .ok()
            .and_then(|o| String::from_utf8(o.stdout).ok())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        let status = if let Some(ref w) = wid {
            std::process::Command::new("screencapture")
                .args(["-l", w, "-x", "-o", out_path])
                .status()
        } else {
            std::process::Command::new("screencapture")
                .args(["-x", out_path])
                .status()
        };
        match status {
            Ok(st) if st.success() => {
                let bytes = std::fs::metadata(&out).map(|m| m.len()).unwrap_or(0);
                json!({
                    "ok": true,
                    "path": out_path,
                    "window_id": wid,
                    "bytes": bytes
                })
            }
            Ok(st) => json!({"ok": false, "error": format!("screencapture exited with {st}")}),
            Err(e) => json!({"ok": false, "error": format!("screencapture failed: {e}")}),
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = pid;
        json!({"ok": false, "error": "window screenshot is currently implemented on macOS"})
    }
}

/// `zs-gui --cli ...` 客户端入口（不启动新窗口，直接操控已运行的 `zs-gui` 并打印 JSON）。
pub fn run_cli_client(args: &[String]) -> i32 {
    if args.is_empty() || matches!(args[0].as_str(), "help" | "--help" | "-h") {
        println!(
            "zs-gui --cli <command> [args...]  (Control live zs-gui window via {})\n\n\
             Commands:\n\
               status                                          Query active file, view, PCB & DRC summary\n\
               open <file.zsch.json>                           Open schematic file in live window\n\
               view <schematic|sim|pcb|3d>                     Switch view mode (Cmd+1/2/3/4)\n\
               sheet <index>                                   Switch schematic page tab (0-based)\n\
               pcb-sync                                        Sync schematic to PCB\n\
               pcb-autoplace [--keep-size]                     Run modular / dual-sided PCB auto-placement\n\
               pcb-autoroute                                   Run 2L/4L autorouter & check DRC\n\
               pcb-drc                                         Run PCB DRC and return all issues\n\
               pcb-export [dir]                                Export gerber.zip, BOM_JLC.csv, CPL.csv, board_3d.obj\n\
               camera3d [--side top|bottom|iso] [--yaw R] [--pitch R] [--zoom Z]\n\
                                                               Set 3D camera orientation & zoom\n\
               screenshot <out.png>                            Capture live zs-gui window to PNG",
            ipc_addr()
        );
        return 0;
    }

    let cmd = args[0].as_str();
    let payload = match cmd {
        "status" => json!({"cmd": "status"}),
        "erc" => json!({"cmd": "erc"}),
        "open" => {
            let Some(p) = args.get(1) else {
                eprintln!("{}", json!({"ok": false, "error": "usage: zs-gui --cli open <file.zsch.json>"}));
                return 2;
            };
            let abs = std::fs::canonicalize(p).unwrap_or_else(|_| PathBuf::from(p));
            json!({"cmd": "open", "path": abs.to_string_lossy()})
        }
        "view" => {
            let Some(m) = args.get(1) else {
                eprintln!("{}", json!({"ok": false, "error": "usage: zs-gui --cli view <schematic|sim|pcb|3d>"}));
                return 2;
            };
            json!({"cmd": "view", "mode": m})
        }
        "sheet" => {
            let idx = args.get(1).and_then(|s| s.parse::<usize>().ok()).unwrap_or(0);
            json!({"cmd": "sheet", "index": idx})
        }
        "pcb-sync" => json!({"cmd": "pcb_sync"}),
        "pcb-autoplace" => {
            let compact = !args.iter().any(|a| a == "--keep-size");
            json!({"cmd": "pcb_autoplace", "compact": compact})
        }
        "pcb-autoroute" => json!({"cmd": "pcb_autoroute"}),
        "pcb-drc" => json!({"cmd": "pcb_drc"}),
        "pcb-export" => json!({"cmd": "pcb_export", "dir": args.get(1)}),
        "camera3d" => {
            let mut obj = serde_json::Map::new();
            obj.insert("cmd".into(), Value::String("camera3d".into()));
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--side" => {
                        if let Some(v) = args.get(i + 1) {
                            obj.insert("side".into(), Value::String(v.clone()));
                            i += 1;
                        }
                    }
                    "--yaw" => {
                        if let Some(v) = args.get(i + 1).and_then(|s| s.parse::<f64>().ok()) {
                            obj.insert("yaw".into(), json!(v));
                            i += 1;
                        }
                    }
                    "--pitch" => {
                        if let Some(v) = args.get(i + 1).and_then(|s| s.parse::<f64>().ok()) {
                            obj.insert("pitch".into(), json!(v));
                            i += 1;
                        }
                    }
                    "--zoom" => {
                        if let Some(v) = args.get(i + 1).and_then(|s| s.parse::<f64>().ok()) {
                            obj.insert("zoom".into(), json!(v));
                            i += 1;
                        }
                    }
                    _ => {}
                }
                i += 1;
            }
            Value::Object(obj)
        }
        "screenshot" => {
            let Some(out) = args.get(1) else {
                eprintln!("{}", json!({"ok": false, "error": "usage: zs-gui --cli screenshot <out.png>"}));
                return 2;
            };
            let abs = if PathBuf::from(out).is_absolute() {
                PathBuf::from(out)
            } else {
                std::env::current_dir().unwrap_or_default().join(out)
            };
            json!({"cmd": "screenshot", "out": abs.to_string_lossy()})
        }
        other => {
            eprintln!("{}", json!({"ok": false, "error": format!("unknown --cli subcommand: {other}")}));
            return 2;
        }
    };

    let addr = ipc_addr();
    let mut stream = match TcpStream::connect(&addr) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("{}", json!({"ok": false, "error": format!("cannot connect to running zs-gui at {addr}: {e}")}));
            return 1;
        }
    };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(20)));
    if writeln!(stream, "{payload}").is_err() || stream.flush().is_err() {
        eprintln!("{}", json!({"ok": false, "error": "failed to send command to zs-gui"}));
        return 1;
    }
    let mut reader = BufReader::new(stream);
    let mut resp = String::new();
    if reader.read_line(&mut resp).is_err() {
        eprintln!("{}", json!({"ok": false, "error": "failed to read reply from zs-gui"}));
        return 1;
    }
    print!("{resp}");
    let ok = serde_json::from_str::<Value>(resp.trim())
        .ok()
        .and_then(|v| v.get("ok").and_then(|b| b.as_bool()))
        .unwrap_or(false);
    if ok { 0 } else { 1 }
}

impl Editor {
    /// 在 GPUI 主线程执行来自 `zs-gui --cli` 的操控指令。
    pub(crate) fn handle_ipc_command(&mut self, payload: &Value, cx: &mut Context<Self>) -> Value {
        let cmd = payload.get("cmd").and_then(|v| v.as_str()).unwrap_or("");
        match cmd {
            "status" => {
                let mode = match self.view_mode {
                    WorkspaceMode::Schematic => "schematic",
                    WorkspaceMode::Simulation => "sim",
                    WorkspaceMode::Pcb => "pcb",
                    WorkspaceMode::View3D => "3d",
                };
                json!({
                    "ok": true,
                    "scene": self.scene_path.to_string_lossy(),
                    "view": mode,
                    "page": self.scene.page_name,
                    "page_count": self.scene.extra_pages.len() + 1,
                    "elements": self.scene.elements.len(),
                    "pcb": {
                        "width_mm": self.pcb.board.width_mm,
                        "height_mm": self.pcb.board.height_mm,
                        "layers": self.pcb.board.layer_count,
                        "footprints": self.pcb.board.footprints.len(),
                        "tracks": self.pcb.board.tracks.len(),
                        "vias": self.pcb.board.vias.len(),
                        "drc_issues": self.pcb.drc_issues.len(),
                        "routed_links": self.pcb.board.last_route_stats.as_ref().map(|s| s.routed_links),
                        "total_links": self.pcb.board.last_route_stats.as_ref().map(|s| s.total_links),
                    }
                })
            }
            "open" => {
                let Some(path_s) = payload.get("path").and_then(|v| v.as_str()) else {
                    return json!({"ok": false, "error": "missing path"});
                };
                let p = PathBuf::from(path_s);
                if !p.is_file() {
                    return json!({"ok": false, "error": format!("file not found: {path_s}")});
                }
                self.open_scene_file(p, None, cx);
                self.pcb.board.footprints.clear();
                cx.notify();
                json!({"ok": true, "scene": self.scene_path.to_string_lossy(), "elements": self.scene.elements.len()})
            }
            "view" => {
                let m = payload.get("mode").and_then(|v| v.as_str()).unwrap_or("");
                let mode = match m.to_ascii_lowercase().as_str() {
                    "schematic" | "sch" => WorkspaceMode::Schematic,
                    "sim" | "simulation" => WorkspaceMode::Simulation,
                    "pcb" => WorkspaceMode::Pcb,
                    "3d" | "view3d" => WorkspaceMode::View3D,
                    _ => return json!({"ok": false, "error": format!("unknown view mode: {m}")}),
                };
                self.set_view_mode(mode, cx);
                cx.notify();
                json!({"ok": true, "view": m})
            }
            "sheet" => {
                let idx = payload.get("index").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
                json!({"ok": true, "page": self.scene.page_name, "requested": idx, "page_count": self.scene.extra_pages.len() + 1})
            }
            "pcb_sync" => {
                self.sync_pcb_from_schematic(cx);
                json!({
                    "ok": true,
                    "width_mm": self.pcb.board.width_mm,
                    "height_mm": self.pcb.board.height_mm,
                    "layers": self.pcb.board.layer_count,
                    "footprints": self.pcb.board.footprints.len(),
                    "ratsnest": self.pcb.board.ratsnest.len()
                })
            }
            "pcb_autoplace" => {
                let compact = payload.get("compact").and_then(|v| v.as_bool()).unwrap_or(true);
                self.run_pcb_autoplace(compact, cx);
                json!({
                    "ok": true,
                    "width_mm": self.pcb.board.width_mm,
                    "height_mm": self.pcb.board.height_mm,
                    "footprints": self.pcb.board.footprints.len(),
                    "drc_issues": self.pcb.drc_issues.len()
                })
            }
            "pcb_autoroute" => {
                self.run_pcb_autoroute(cx);
                let st = self.pcb.board.last_route_stats.as_ref();
                json!({
                    "ok": true,
                    "routed": st.map(|s| s.routed_links).unwrap_or(0),
                    "total": st.map(|s| s.total_links).unwrap_or(0),
                    "tracks": self.pcb.board.tracks.len(),
                    "vias": self.pcb.board.vias.len(),
                    "drc_issues": self.pcb.drc_issues.len()
                })
            }
            "erc" => {
                let issues = self.filtered_erc_issues();
                let list: Vec<Value> = issues
                    .iter()
                    .map(|i| json!({"severity": format!("{:?}", i.severity), "msg": i.msg}))
                    .collect();
                json!({"ok": true, "count": list.len(), "issues": list})
            }
            "pcb_drc" => {
                self.run_pcb_drc(cx);
                let list: Vec<Value> = self
                    .pcb
                    .drc_issues
                    .iter()
                    .map(|i| json!({"severity": i.severity, "msg": i.msg, "at": i.at}))
                    .collect();
                json!({"ok": true, "count": list.len(), "issues": list})
            }
            "pcb_export" => {
                if let Some(dir_s) = payload.get("dir").and_then(|v| v.as_str()) {
                    let dir = PathBuf::from(dir_s);
                    let _ = std::fs::create_dir_all(&dir);
                    let _ = std::fs::write(dir.join("gerber.zip"), zs_pcb::export::export_gerber_zip(&self.pcb.board));
                    let _ = std::fs::write(dir.join("BOM_JLC.csv"), zs_pcb::export::export_bom_jlc_csv(&self.pcb.board));
                    let _ = std::fs::write(dir.join("CPL.csv"), zs_pcb::export::export_cpl_csv(&self.pcb.board));
                    let _ = std::fs::write(dir.join("board_3d.obj"), zs_pcb::export::export_board_obj(&self.pcb.board));
                    json!({"ok": true, "dir": dir_s})
                } else {
                    self.export_pcb_manufacturing(cx);
                    json!({"ok": true, "status": self.status})
                }
            }
            "camera3d" => {
                if let Some(side) = payload.get("side").and_then(|v| v.as_str()) {
                    match side.to_ascii_lowercase().as_str() {
                        "top" | "front" => { self.pcb.yaw = 0.0; self.pcb.pitch = 0.05; }
                        "bottom" | "back" => { self.pcb.yaw = 0.0; self.pcb.pitch = std::f32::consts::PI - 0.05; }
                        "iso" | "isometric" => { self.pcb.yaw = -0.45; self.pcb.pitch = 0.68; }
                        _ => {}
                    }
                }
                if let Some(y) = payload.get("yaw").and_then(|v| v.as_f64()) { self.pcb.yaw = y as f32; }
                if let Some(p) = payload.get("pitch").and_then(|v| v.as_f64()) { self.pcb.pitch = p as f32; }
                if let Some(z) = payload.get("zoom").and_then(|v| v.as_f64()) { self.pcb.zoom_3d = (z as f32).clamp(1.2, 24.0); }
                cx.notify();
                json!({"ok": true, "yaw": self.pcb.yaw, "pitch": self.pcb.pitch, "zoom": self.pcb.zoom_3d})
            }
            "screenshot" => {
                let Some(out) = payload.get("out").and_then(|v| v.as_str()) else {
                    return json!({"ok": false, "error": "missing out path"});
                };
                cx.notify();
                json!({"ok": true, "__screenshot_out": out})
            }
            _ => json!({"ok": false, "error": format!("unknown cmd: {cmd}")}),
        }
    }
}
