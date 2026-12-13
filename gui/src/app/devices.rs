//! 硬件在环（HIL）交互外设桥接：
//! - 4×4 矩阵键盘按键交互与 PIN 缓冲
//! - RC522 RFID/NFC 卡片测试数据（支持从 JSON/CSV/TXT 文件加载并一键靠近触发）
//! - 蜂鸣器系统发声（纯 Rust 生成 16-bit PCM WAV + macOS `afplay` 异步播放）
//! - INMP441 麦克风调用系统麦克风实时采集（macOS `AVAudioEngine` Swift 采集流 → 实时 RMS/峰值）
//! - ESP32-S3 Wi-Fi HTTP 网络调用测试

use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;
use std::process::{ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use crate::model::mcu_catalog::is_mcu_component;
use crate::prelude::*;
use crate::runtime::protocol::{
    decode_can_frame, decode_i2c_event, decode_rs485_bytes, decode_spi_event, decode_uart_line,
    fmt_hex, parse_hex_bytes, BusProtocol, DecodedFrame, FrameDir, ProtocolTopology,
};

pub const KEYPAD_LAYOUT: [[&str; 4]; 4] = [
    ["1", "2", "3", "A"],
    ["4", "5", "6", "B"],
    ["7", "8", "9", "C"],
    ["*", "0", "#", "D"],
];

#[derive(Debug, Clone)]
pub struct RfidCard {
    pub uid: String,
    pub label: String,
}

pub struct DeviceState {
    /// 4×4 键盘最近按下的键与对应矩阵行列（如 `("5", "R2-C2")`）
    pub keypad_last: Option<(String, String)>,
    /// 4×4 键盘累计输入缓冲（最多保留 16 位）
    pub keypad_buf: String,
    /// RC522 可触发的 IC/NFC 卡片测试数据列表
    pub rfid_cards: Vec<RfidCard>,
    /// RC522 当前靠近/刚触发的卡片 `(uid, label)`
    pub rfid_active: Option<(String, String)>,
    /// 已加载的外部卡片测试文件路径
    pub rfid_file: Option<String>,
    /// 蜂鸣器是否启用系统声音鸣响（默认开启）
    pub buzzer_enabled: bool,
    /// 蜂鸣器上一次发声时刻（避免仿真高频步进重复叠加）
    pub buzzer_last_ms: u64,
    /// 麦克风系统采集是否开启
    pub mic_active: bool,
    /// 麦克风实时归一化 RMS 电平（f32 bits, 0.0..1.0）
    pub mic_level: Arc<AtomicU32>,
    /// 麦克风峰值电平（f32 bits, 0.0..1.0）
    pub mic_peak: Arc<AtomicU32>,
    /// 麦克风采集停止信号
    pub mic_stop: Option<Arc<AtomicBool>>,
    /// 麦克风状态文本
    pub mic_status: String,
    /// 摄像头系统采集是否开启（OV2640）
    pub cam_active: bool,
    /// 摄像头最新一帧已解码的 GPUI 内存帧（BGRA RenderImage，零异步加载延迟、彻底消除闪烁）
    pub cam_image: Arc<std::sync::Mutex<Option<Arc<gpui_kit::gpui::RenderImage>>>>,
    /// 摄像头采集停止信号
    pub cam_stop: Option<Arc<AtomicBool>>,
    /// 摄像头状态文本
    pub cam_status: String,
    /// ESP32-S3 Wi-Fi 网络调用目标 URL
    pub wifi_url: String,
    /// 最近一次网络调用结果摘要
    pub wifi_status: String,
    pub wifi_busy: bool,
    /// 协议仿真器（UART / RS-485 / RS-232 / CAN / I²C / SPI）收发帧日志
    pub proto_log: Vec<String>,
    /// UART1 实时滚动终端行（MCU TX + UART1 TX）
    pub uart_terminal_lines: Vec<String>,
    /// UART1 可编辑命令输入缓冲（如 `UNLOCK` / `STATUS`）
    #[allow(dead_code)]
    pub uart_cmd_input: String,
    /// 离线模式下待注入 MCU UART0 RX FIFO 的字节队列
    pub uart_rx_queue: Vec<u8>,
    /// 正在运行的 `zs` 子进程标准输入管道（`ZS_UART_STDIN=1`）
    pub sim_stdin: Arc<Mutex<Option<ChildStdin>>>,
    /// 按元件 ID / 协议标签索引的已解码总线帧
    pub decoded_bus_frames: BTreeMap<String, Vec<DecodedFrame>>,
}

impl Default for DeviceState {
    fn default() -> Self {
        Self {
            keypad_last: None,
            keypad_buf: String::new(),
            rfid_cards: vec![
                RfidCard { uid: "04:A1:2B:9C".into(), label: "白名单门禁卡".into() },
                RfidCard { uid: "DE:AD:BE:EF".into(), label: "访客临时卡".into() },
                RfidCard { uid: "11:22:33:44".into(), label: "未授权测试卡".into() },
            ],
            rfid_active: None,
            rfid_file: None,
            buzzer_enabled: true,
            buzzer_last_ms: 0,
            mic_active: false,
            mic_level: Arc::new(AtomicU32::new(0)),
            mic_peak: Arc::new(AtomicU32::new(0)),
            mic_stop: None,
            mic_status: String::new(),
            cam_active: false,
            cam_image: Arc::new(std::sync::Mutex::new(None)),
            cam_stop: None,
            cam_status: String::new(),
            wifi_url: "http://127.0.0.1:8090/api/status".into(),
            wifi_status: String::new(),
            wifi_busy: false,
            proto_log: Vec::new(),
            uart_terminal_lines: Vec::new(),
            uart_cmd_input: "UNLOCK".into(),
            uart_rx_queue: Vec::new(),
            sim_stdin: Arc::new(Mutex::new(None)),
            decoded_bus_frames: BTreeMap::new(),
        }
    }
}

impl DeviceState {
    pub fn mic_level_f32(&self) -> f32 {
        f32::from_bits(self.mic_level.load(Ordering::Relaxed)).clamp(0.0, 1.0)
    }

    #[allow(dead_code)]
    pub fn mic_peak_f32(&self) -> f32 {
        f32::from_bits(self.mic_peak.load(Ordering::Relaxed)).clamp(0.0, 1.0)
    }

    pub fn push_uart_line(&mut self, t_us: u64, port: &str, text: &str) {
        let t_ms = t_us as f64 / 1000.0;
        let line = format!("[{t_ms:>6.1}ms] [{port}] {text}");
        self.uart_terminal_lines.push(line.clone());
        if self.uart_terminal_lines.len() > 120 {
            let excess = self.uart_terminal_lines.len() - 120;
            self.uart_terminal_lines.drain(0..excess);
        }
        self.proto_log.push(line);
        if self.proto_log.len() > 120 {
            let excess = self.proto_log.len() - 120;
            self.proto_log.drain(0..excess);
        }
    }

    pub fn push_decoded_frame(&mut self, key: &str, frame: DecodedFrame) {
        let log_line = format!(
            "[{} {}] {}",
            frame.protocol.tag(),
            frame.dir.as_str(),
            frame.summary
        );
        let list = self.decoded_bus_frames.entry(key.to_string()).or_default();
        list.push(frame);
        if list.len() > 120 {
            let excess = list.len() - 120;
            list.drain(0..excess);
        }
        self.proto_log.push(log_line);
        if self.proto_log.len() > 120 {
            let excess = self.proto_log.len() - 120;
            self.proto_log.drain(0..excess);
        }
    }

    pub fn clear_sim_stdin(&self) {
        if let Ok(mut g) = self.sim_stdin.lock() {
            *g = None;
        }
    }
}

/// 纯 Rust 合成 16-bit PCM WAV（2700Hz 压电蜂鸣器提示音）并异步调用系统音频播放。
pub fn play_system_buzzer(freq_hz: f32, dur_ms: u32) {
    let sample_rate: u32 = 22_050;
    let n_samples = (sample_rate * dur_ms / 1000).max(200) as usize;
    let data_bytes = (n_samples * 2) as u32;
    let mut wav = Vec::with_capacity(44 + data_bytes as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    wav.extend_from_slice(b"WAVE");
    wav.extend_from_slice(b"fmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav.extend_from_slice(&1u16.to_le_bytes()); // mono
    wav.extend_from_slice(&sample_rate.to_le_bytes());
    wav.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_bytes.to_le_bytes());
    let fade = (n_samples / 12).max(1);
    for i in 0..n_samples {
        let t = i as f32 / sample_rate as f32;
        let env = if i < fade {
            i as f32 / fade as f32
        } else if i + fade > n_samples {
            (n_samples - i) as f32 / fade as f32
        } else {
            1.0
        };
        // 压电蜂鸣器音色：基波 + 轻微三次谐波
        let w = std::f32::consts::TAU * freq_hz * t;
        let s = (w.sin() * 0.78 + (3.0 * w).sin() * 0.18) * env * 0.42;
        let v = (s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
        wav.extend_from_slice(&v.to_le_bytes());
    }
    let dir = std::env::temp_dir().join("zs-gui-sim");
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("buzzer_tone.wav");
    if std::fs::write(&path, &wav).is_ok() {
        std::thread::spawn(move || {
            #[cfg(target_os = "macos")]
            {
                let _ = Command::new("afplay")
                    .arg(&path)
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
            }
            #[cfg(target_os = "linux")]
            {
                let _ = Command::new("aplay")
                    .arg("-q")
                    .arg(&path)
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
            }
        });
    }
}

/// 解析外部 RFID/NFC 卡片测试文件（支持 JSON 数组、CSV、纯文本每行 `UID,名称`）。
pub fn parse_rfid_cards_file(path: &Path) -> Result<Vec<RfidCard>, String> {
    let raw = std::fs::read_to_string(path).map_err(|e| format!("读取失败：{e}"))?;
    let trimmed = raw.trim();
    if trimmed.starts_with('[') {
        if let Ok(arr) = serde_json::from_str::<Vec<serde_json::Value>>(trimmed) {
            let mut out = Vec::new();
            for (i, item) in arr.into_iter().enumerate() {
                if let Some(uid) = item.as_str() {
                    out.push(RfidCard { uid: uid.trim().to_string(), label: format!("Card #{}", i + 1) });
                } else if let Some(obj) = item.as_object() {
                    let uid = obj.get("uid").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
                    if !uid.is_empty() {
                        let label = obj
                            .get("label")
                            .or_else(|| obj.get("name"))
                            .and_then(|v| v.as_str())
                            .unwrap_or("NFC Card")
                            .trim()
                            .to_string();
                        out.push(RfidCard { uid, label });
                    }
                }
            }
            if !out.is_empty() {
                return Ok(out);
            }
        }
    }
    let mut out = Vec::new();
    for (i, line) in raw.lines().enumerate() {
        let l = line.trim();
        if l.is_empty() || l.starts_with('#') || l.to_ascii_lowercase().starts_with("uid") {
            continue;
        }
        let mut parts = l.splitn(2, [',', '\t', ' ']);
        let uid = parts.next().unwrap_or("").trim().to_string();
        if uid.is_empty() {
            continue;
        }
        let label = parts.next().map(str::trim).filter(|s| !s.is_empty()).unwrap_or("IC/NFC 卡").to_string();
        out.push(RfidCard { uid, label: if label.is_empty() { format!("Card #{}", i + 1) } else { label } });
    }
    if out.is_empty() {
        Err("文件里未解析到任何有效卡片 UID".into())
    } else {
        Ok(out)
    }
}

/// macOS `AVAudioEngine` 实时系统麦克风采集脚本（输出 `MIC_RMS <0..1>` 每 ~60ms）。
const MACOS_MIC_SWIFT: &str = r#"
import Foundation
import AVFoundation

let engine = AVAudioEngine()
let input = engine.inputNode
let fmt = input.outputFormat(forBus: 0)
if fmt.channelCount == 0 || fmt.sampleRate == 0 {
    fputs("MIC_ERR no_input_device\n", stderr)
    exit(2)
}
input.installTap(onBus: 0, bufferSize: 1024, format: fmt) { buffer, _ in
    guard let data = buffer.floatChannelData?[0] else { return }
    let n = Int(buffer.frameLength)
    if n == 0 { return }
    var sum: Float = 0
    for i in 0..<n {
        let s = data[i]
        sum += s * s
    }
    let rms = sqrt(sum / Float(n))
    let norm = min(1.0, rms * 6.0)
    print(String(format: "MIC_RMS %.4f", norm))
    fflush(stdout)
}
do {
    try engine.start()
    print("MIC_READY")
    fflush(stdout)
    RunLoop.main.run()
} catch {
    fputs("MIC_ERR \(error.localizedDescription)\n", stderr)
    exit(1)
}
"#;

/// macOS `AVCaptureSession` 零落盘实时二进制视频隧道（stdout 直接输出 `ZCAM` + u16 w + u16 h + 原始 BGRA 像素流）。
const MACOS_CAM_SWIFT: &str = r##"
import Foundation
import AVFoundation
import CoreVideo

class CamGrabber: NSObject, AVCaptureVideoDataOutputSampleBufferDelegate {
    var lastTs: TimeInterval = 0
    let dstW = 160
    let dstH = 120
    let out = FileHandle.standardOutput
    func captureOutput(_ output: AVCaptureOutput, didOutput sampleBuffer: CMSampleBuffer, from connection: AVCaptureConnection) {
        let now = Date().timeIntervalSince1970
        if now - lastTs < 0.066 { return }
        lastTs = now
        guard let pb = CMSampleBufferGetImageBuffer(sampleBuffer) else { return }
        CVPixelBufferLockBaseAddress(pb, .readOnly)
        defer { CVPixelBufferUnlockBaseAddress(pb, .readOnly) }
        let srcW = CVPixelBufferGetWidth(pb)
        let srcH = CVPixelBufferGetHeight(pb)
        let bpr = CVPixelBufferGetBytesPerRow(pb)
        guard srcW > 0, srcH > 0, let base = CVPixelBufferGetBaseAddress(pb) else { return }
        let src = base.assumingMemoryBound(to: UInt8.self)
        var packet = Data(capacity: 8 + dstW * dstH * 4)
        packet.append(contentsOf: [0x5A, 0x43, 0x41, 0x4D]) // "ZCAM"
        var wLE = UInt16(dstW).littleEndian
        var hLE = UInt16(dstH).littleEndian
        withUnsafeBytes(of: &wLE) { packet.append(contentsOf: $0) }
        withUnsafeBytes(of: &hLE) { packet.append(contentsOf: $0) }
        var rowBuf = [UInt8](repeating: 255, count: dstW * 4)
        for y in 0..<dstH {
            let sy = y * srcH / dstH
            let rowPtr = src.advanced(by: sy * bpr)
            for x in 0..<dstW {
                let sx = (x * srcW / dstW) * 4
                let dx = x * 4
                rowBuf[dx]     = rowPtr[sx]
                rowBuf[dx + 1] = rowPtr[sx + 1]
                rowBuf[dx + 2] = rowPtr[sx + 2]
                rowBuf[dx + 3] = 255
            }
            packet.append(contentsOf: rowBuf)
        }
        out.write(packet)
    }
}

let session = AVCaptureSession()
session.sessionPreset = .low
guard let dev = AVCaptureDevice.default(for: .video),
      let input = try? AVCaptureDeviceInput(device: dev),
      session.canAddInput(input) else {
    fputs("CAM_ERR no_camera_device\n", stderr)
    exit(2)
}
session.addInput(input)
let output = AVCaptureVideoDataOutput()
output.videoSettings = [kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA]
let grabber = CamGrabber()
let q = DispatchQueue(label: "zs.cam")
output.setSampleBufferDelegate(grabber, queue: q)
if session.canAddOutput(output) {
    session.addOutput(output)
}
session.startRunning()
RunLoop.main.run()
"##;

impl Editor {
    /// 4×4 矩阵键盘按键触发（点击画布按键格或属性面板按键）。
    pub(crate) fn press_keypad_key(&mut self, row: usize, col: usize, cx: &mut Context<Self>) {
        if row >= 4 || col >= 4 {
            return;
        }
        let key = KEYPAD_LAYOUT[row][col];
        let rc = format!("R{}-C{}", row + 1, col + 1);
        self.record_scenario_action(crate::app::scenario::ScenarioAction::KeypadPress { row, col });
        self.devices.keypad_last = Some((key.to_string(), rc.clone()));
        if key == "*" || key == "B" {
            self.devices.keypad_buf.clear();
        } else {
            if self.devices.keypad_buf.len() >= 16 {
                self.devices.keypad_buf.clear();
            }
            self.devices.keypad_buf.push_str(key);
        }
        if self.devices.buzzer_enabled {
            play_system_buzzer(1800.0, 45);
        }
        self.status = format!("键盘按下 {key} ({rc}) · 输入缓冲：{}", self.devices.keypad_buf);
        cx.notify();
    }

    /// 触发 RC522 RFID/NFC 卡片靠近读取事件。
    pub(crate) fn trigger_rfid_card(&mut self, idx: usize, cx: &mut Context<Self>) {
        let Some(card) = self.devices.rfid_cards.get(idx).cloned() else { return };
        self.record_scenario_action(crate::app::scenario::ScenarioAction::RfidCard { card_idx: idx });
        self.devices.rfid_active = Some((card.uid.clone(), card.label.clone()));
        if self.devices.buzzer_enabled {
            play_system_buzzer(2400.0, 90);
        }
        self.status = format!("RC522 刷卡触发：{} ({})", card.uid, card.label);
        cx.notify();
    }

    /// 从本地 JSON/CSV/TXT 文件加载 RC522 IC/NFC 卡片测试数据。
    pub(crate) fn pick_rfid_cards_file(&mut self, cx: &mut Context<Self>) {
        let start_dir = self
            .scene_path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| self.roots.clone());
        cx.spawn(async move |this, cx| {
            let picked = cx
                .background_executor()
                .spawn(async move {
                    #[cfg(target_os = "macos")]
                    {
                        let script = format!(
                            "POSIX path of (choose file with prompt \"选择 IC/NFC 卡片测试数据文件 (.json/.csv/.txt)\" default location POSIX file \"{}\")",
                            start_dir.display().to_string().replace('"', "\\\"")
                        );
                        let out = Command::new("osascript").args(["-e", &script]).output().ok()?;
                        if !out.status.success() {
                            return None;
                        }
                        let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
                        (!s.is_empty()).then(|| std::path::PathBuf::from(s))
                    }
                    #[cfg(not(target_os = "macos"))]
                    {
                        let _ = start_dir;
                        None::<std::path::PathBuf>
                    }
                })
                .await;
            if let Some(path) = picked {
                let parsed = parse_rfid_cards_file(&path);
                let _ = this.update(cx, |ed, cx| {
                    match parsed {
                        Ok(cards) => {
                            let n = cards.len();
                            ed.devices.rfid_cards = cards;
                            ed.devices.rfid_file = Some(
                                path.file_name()
                                    .and_then(|s| s.to_str())
                                    .unwrap_or("cards")
                                    .to_string(),
                            );
                            ed.status = format!("已加载 {n} 张 IC/NFC 卡片测试数据");
                        }
                        Err(e) => {
                            ed.status = format!("加载卡片数据失败：{e}");
                        }
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// 蜂鸣器立即鸣响测试（带节流，避免重叠爆音）。
    pub(crate) fn trigger_buzzer_beep(&mut self, freq_hz: f32, dur_ms: u32) {
        if !self.devices.buzzer_enabled {
            return;
        }
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        if now_ms.saturating_sub(self.devices.buzzer_last_ms) < 180 {
            return;
        }
        self.devices.buzzer_last_ms = now_ms;
        play_system_buzzer(freq_hz, dur_ms);
    }

    /// 开启/关闭系统麦克风实时采集（供 INMP441 获取真实音频电平）。
    pub(crate) fn toggle_system_mic(&mut self, cx: &mut Context<Self>) {
        if self.devices.mic_active {
            if let Some(stop) = self.devices.mic_stop.take() {
                stop.store(true, Ordering::Relaxed);
            }
            self.devices.mic_active = false;
            self.devices.mic_level.store(0, Ordering::Relaxed);
            self.devices.mic_status = "麦克风采集已停止".into();
            cx.notify();
            return;
        }

        let stop = Arc::new(AtomicBool::new(false));
        let stop_bg = stop.clone();
        let lvl_bg = self.devices.mic_level.clone();
        let peak_bg = self.devices.mic_peak.clone();
        self.devices.mic_stop = Some(stop);
        self.devices.mic_active = true;
        self.devices.mic_status = "正在启动系统麦克风…".into();
        cx.notify();

        let dir = std::env::temp_dir().join("zs-gui-sim");
        let _ = std::fs::create_dir_all(&dir);
        let swift_path = dir.join("mic_capture.swift");
        let _ = std::fs::write(&swift_path, MACOS_MIC_SWIFT);

        std::thread::spawn(move || {
            use std::io::{BufRead, BufReader};
            let Ok(mut child) = Command::new("swift")
                .arg(&swift_path)
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
            else {
                return;
            };
            if let Some(so) = child.stdout.take() {
                let reader = BufReader::new(so);
                for line in reader.lines().map_while(Result::ok) {
                    if stop_bg.load(Ordering::Relaxed) {
                        break;
                    }
                    if let Some(rest) = line.strip_prefix("MIC_RMS ") {
                        if let Ok(v) = rest.trim().parse::<f32>() {
                            let c = v.clamp(0.0, 1.0);
                            lvl_bg.store(c.to_bits(), Ordering::Relaxed);
                            let old_p = f32::from_bits(peak_bg.load(Ordering::Relaxed));
                            let next_p = c.max(old_p * 0.94);
                            peak_bg.store(next_p.to_bits(), Ordering::Relaxed);
                        }
                    }
                }
            }
            let _ = child.kill();
            let _ = child.wait();
            lvl_bg.store(0, Ordering::Relaxed);
        });

        // 定时刷新 UI 电平表与画布音频表面
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(std::time::Duration::from_millis(75)).await;
                let keep = this
                    .update(cx, |ed, cx| {
                        if !ed.devices.mic_active {
                            return false;
                        }
                        let lv = ed.devices.mic_level_f32();
                        let db = if lv > 0.001 { 20.0 * lv.log10() } else { -60.0 };
                        ed.devices.mic_status = format!("实时采集中 · {:.0}% ({:.1} dBFS)", lv * 100.0, db);
                        cx.notify();
                        true
                    })
                    .unwrap_or(false);
                if !keep {
                    break;
                }
            }
        })
        .detach();
    }

    /// 开启/关闭系统摄像头实时采集（后台直接解码成内存 RenderImage，零闪烁渲染在画布与属性面板）。
    pub(crate) fn toggle_system_cam(&mut self, cx: &mut Context<Self>) {
        if self.devices.cam_active {
            if let Some(stop) = self.devices.cam_stop.take() {
                stop.store(true, Ordering::Relaxed);
            }
            self.devices.cam_active = false;
            if let Ok(mut g) = self.devices.cam_image.lock() {
                *g = None;
            }
            self.devices.cam_status = "摄像头采集已停止".into();
            cx.notify();
            return;
        }

        let stop = Arc::new(AtomicBool::new(false));
        let stop_bg = stop.clone();
        let img_bg = self.devices.cam_image.clone();
        self.devices.cam_stop = Some(stop);
        self.devices.cam_active = true;
        self.devices.cam_status = "正在启动系统摄像头…".into();
        cx.notify();

        let dir = std::env::temp_dir().join("zs-gui-sim/cam");
        let _ = std::fs::create_dir_all(&dir);
        let swift_path = dir.join("cam_capture.swift");
        let _ = std::fs::write(&swift_path, MACOS_CAM_SWIFT);

        std::thread::spawn(move || {
            use std::io::Read;
            let Ok(mut child) = Command::new("swift")
                .arg(&swift_path)
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
            else {
                return;
            };
            if let Some(mut so) = child.stdout.take() {
                let mut hdr = [0u8; 8];
                while !stop_bg.load(Ordering::Relaxed) {
                    if so.read_exact(&mut hdr).is_err() {
                        break;
                    }
                    if &hdr[0..4] != b"ZCAM" {
                        break;
                    }
                    let w = u16::from_le_bytes([hdr[4], hdr[5]]) as u32;
                    let h = u16::from_le_bytes([hdr[6], hdr[7]]) as u32;
                    let bytes_len = (w as usize) * (h as usize) * 4;
                    if w == 0 || h == 0 || bytes_len > 2 * 1024 * 1024 {
                        break;
                    }
                    let mut buf = vec![0u8; bytes_len];
                    if so.read_exact(&mut buf).is_err() {
                        break;
                    }
                    // 原始流已是 BGRA，与 GPUI Metal RenderImage 通道顺序完全一致，零转换零落盘
                    if let Some(bgra) = image::RgbaImage::from_raw(w, h, buf) {
                        let render = Arc::new(gpui_kit::gpui::RenderImage::new(vec![image::Frame::new(bgra)]));
                        if let Ok(mut g) = img_bg.lock() {
                            *g = Some(render);
                        }
                    }
                }
            }
            let _ = child.kill();
            let _ = child.wait();
        });

        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(std::time::Duration::from_millis(66)).await;
                let keep = this
                    .update(cx, |ed, cx| {
                        if !ed.devices.cam_active {
                            return false;
                        }
                        let has_frame = ed.devices.cam_image.lock().map(|g| g.is_some()).unwrap_or(false);
                        if has_frame {
                            ed.devices.cam_status = "系统摄像头真彩实时推流中".into();
                        }
                        cx.notify();
                        true
                    })
                    .unwrap_or(false);
                if !keep {
                    break;
                }
            }
        })
        .detach();
    }

    /// UART1 命令发送（如 `UNLOCK` / `STATUS`）→ 实时注入 MCU `UART0 RX FIFO` 并记录双向终端日志。
    #[allow(dead_code)]
    pub(crate) fn send_uart_command(&mut self, el_id: &str, cmd: &str, cx: &mut Context<Self>) {
        let trimmed = cmd.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            return;
        }
        self.record_scenario_action(crate::app::scenario::ScenarioAction::UartSend {
            el_id: el_id.to_string(),
            cmd: trimmed.to_string(),
        });
        let bytes = if cmd.ends_with('\n') {
            cmd.as_bytes().to_vec()
        } else {
            format!("{trimmed}\r\n").into_bytes()
        };
        let log_line = format!("[UART1 -> UART0] {trimmed}");
        self.devices.uart_terminal_lines.push(log_line.clone());
        if self.devices.uart_terminal_lines.len() > 120 {
            let excess = self.devices.uart_terminal_lines.len() - 120;
            self.devices.uart_terminal_lines.drain(0..excess);
        }
        self.devices.proto_log.push(log_line);
        if self.devices.proto_log.len() > 120 {
            let excess = self.devices.proto_log.len() - 120;
            self.devices.proto_log.drain(0..excess);
        }

        let target_key = if el_id.is_empty() { "UART1" } else { el_id };
        let frame = DecodedFrame {
            t_us: 0,
            protocol: BusProtocol::Uart,
            dir: FrameDir::Tx,
            summary: format!("[UART1 TX] {trimmed}"),
            raw_hex: fmt_hex(&bytes),
        };
        let list = self.devices.decoded_bus_frames.entry(target_key.to_string()).or_default();
        list.push(frame);
        if list.len() > 120 {
            let excess = list.len() - 120;
            list.drain(0..excess);
        }

        let tail: Vec<String> = self
            .devices
            .uart_terminal_lines
            .iter()
            .rev()
            .take(5)
            .cloned()
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        if !el_id.is_empty() {
            self.runtime.set_terminal_lines(el_id, tail.clone());
        }
        for e in &self.scene.elements {
            if e.component == "uart-sim" && e.id != el_id {
                self.runtime.set_terminal_lines(&e.id, tail.clone());
            }
        }

        if self.sim_running {
            let mut wrote = false;
            if let Ok(mut guard) = self.devices.sim_stdin.lock() {
                if let Some(ref mut stdin) = *guard {
                    if stdin.write_all(&bytes).is_ok() && stdin.flush().is_ok() {
                        wrote = true;
                    } else {
                        *guard = None;
                    }
                }
            }
            if !wrote {
                self.devices.uart_rx_queue.extend_from_slice(&bytes);
            }
            self.status = format!("[UART1 -> UART0] {trimmed}");
            cx.notify();
            return;
        }

        self.devices.uart_rx_queue.extend_from_slice(&bytes);
        let topo = ProtocolTopology::from_scene(&self.scene);
        let preferred_mcu = topo
            .uart_links
            .iter()
            .find(|l| el_id.is_empty() || l.el_id == el_id)
            .and_then(|l| l.mcu_ids.first().cloned());
        let mcu_idx = preferred_mcu
            .and_then(|mid| {
                self.scene
                    .elements
                    .iter()
                    .position(|e| e.id == mid && e.firmware.as_deref().is_some_and(|s| !s.is_empty()))
            })
            .or_else(|| {
                self.scene.elements.iter().position(|e| {
                    is_mcu_component(&e.component)
                        && e.firmware.as_deref().is_some_and(|s| !s.is_empty())
                })
            });

        if let Some(idx) = mcu_idx {
            let rx_bytes = std::mem::take(&mut self.devices.uart_rx_queue);
            self.run_mcu_firmware_with_rx(idx, rx_bytes, cx);
        } else {
            self.status = format!("[UART1] Queued: {trimmed}");
            cx.notify();
        }
    }

    /// 协议仿真器（UART / RS-485 / RS-232 / CAN / I²C / SPI）注入测试帧并记录收发日志、解码帧与联动注入。
    pub(crate) fn send_proto_frame(&mut self, proto: &str, frame: &str, cx: &mut Context<Self>) {
        let entry = format!("[{proto} TX] {frame}");
        let topo = ProtocolTopology::from_scene(&self.scene);
        let mut rx_to_inject: Option<Vec<u8>> = None;

        let (decoded, matching_comp) = match proto {
            "RS485" => {
                let bytes = parse_hex_bytes(frame);
                let payload = if bytes.is_empty() { frame.as_bytes().to_vec() } else { bytes };
                if !topo.rs485_links.is_empty() {
                    rx_to_inject = Some(payload.clone());
                }
                (decode_rs485_bytes(0, &payload, true), "rs485-sim")
            }
            "CAN" => {
                let mut id = 0x123u32;
                let data_part = if let Some(idx) = frame.find('[') {
                    let head = &frame[..idx];
                    if let Some(hex_s) = head.split("0x").nth(1).or_else(|| head.split("0X").nth(1)) {
                        let tok = hex_s.split_whitespace().next().unwrap_or("");
                        if let Ok(v) = u32::from_str_radix(tok, 16) {
                            id = v;
                        }
                    }
                    &frame[idx..]
                } else {
                    frame
                };
                let bytes = parse_hex_bytes(data_part);
                (decode_can_frame(0, id, &bytes), "can-sim")
            }
            "I2C" => {
                let is_read = frame.contains(" R ") || frame.ends_with(" R");
                let bytes = parse_hex_bytes(frame);
                let addr = bytes.first().copied().unwrap_or(0x3C);
                let byte = bytes.get(1).copied().unwrap_or(0x00);
                (decode_i2c_event(0, addr, byte, true, is_read), "i2c-analyzer")
            }
            "SPI" => {
                let bytes = parse_hex_bytes(frame);
                let is_rx = frame.contains("RX");
                let df = if is_rx {
                    decode_spi_event(0, true, &[], &bytes)
                } else {
                    decode_spi_event(0, true, &bytes, &[])
                };
                (df, "spi-analyzer")
            }
            "RS232" => {
                let mut df = decode_uart_line(0, "RS232", frame);
                df.protocol = BusProtocol::Rs232;
                df.dir = FrameDir::Tx;
                if !topo.rs232_links.is_empty() {
                    rx_to_inject = Some(frame.as_bytes().to_vec());
                }
                (df, "rs232-sim")
            }
            _ => {
                let mut df = decode_uart_line(0, "UART1", frame);
                df.dir = FrameDir::Tx;
                df.summary = format!("[UART1 TX] {frame}");
                self.devices.uart_terminal_lines.push(entry.clone());
                if self.devices.uart_terminal_lines.len() > 120 {
                    let excess = self.devices.uart_terminal_lines.len() - 120;
                    self.devices.uart_terminal_lines.drain(0..excess);
                }
                rx_to_inject = Some(frame.as_bytes().to_vec());
                (df, "uart-sim")
            }
        };

        self.devices.push_decoded_frame(proto, decoded.clone());
        let mut matched_any = false;
        for el in &self.scene.elements {
            if el.component == matching_comp {
                matched_any = true;
                let list = self.devices.decoded_bus_frames.entry(el.id.clone()).or_default();
                list.push(decoded.clone());
                if list.len() > 120 {
                    let excess = list.len() - 120;
                    list.drain(0..excess);
                }
                let lines: Vec<String> = list.iter().rev().take(4).rev().map(|f| f.summary.clone()).collect();
                self.runtime.set_terminal_lines(&el.id, lines);
            }
        }
        let _ = matched_any;

        if let Some(rx_bytes) = rx_to_inject {
            if self.sim_running {
                if let Ok(mut guard) = self.devices.sim_stdin.lock() {
                    if let Some(ref mut stdin) = *guard {
                        let _ = stdin.write_all(&rx_bytes);
                        let _ = stdin.flush();
                    }
                }
            } else {
                self.devices.uart_rx_queue.extend_from_slice(&rx_bytes);
            }
        }

        self.status = format!("协议仿真器已发送：{entry}");
        cx.notify();
    }

    /// ESP32-S3 Wi-Fi HTTP 网络调用测试（非阻塞，支持 GET / POST）。
    pub(crate) fn trigger_wifi_request(&mut self, method: &'static str, body: Option<String>, cx: &mut Context<Self>) {
        let url = self.devices.wifi_url.trim().to_string();
        if url.is_empty() {
            return;
        }
        self.devices.wifi_busy = true;
        self.devices.wifi_status = format!("正在请求 {method} {url}…");
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let mut cmd = Command::new("curl");
                    cmd.args(["-sS", "-m", "3", "-X", method, "-w", "\nHTTP %{http_code}"]);
                    if let Some(b) = body {
                        cmd.args(["-H", "Content-Type: application/json", "-d", &b]);
                    }
                    cmd.arg(&url);
                    match cmd.output() {
                        Ok(out) => {
                            let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
                            let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
                            if out.status.success() {
                                let short: String = stdout.chars().take(140).collect();
                                Ok(short)
                            } else {
                                Err(if !stderr.is_empty() { stderr } else { stdout })
                            }
                        }
                        Err(e) => Err(format!("curl 执行失败：{e}")),
                    }
                })
                .await;
            let _ = this.update(cx, |ed, cx| {
                ed.devices.wifi_busy = false;
                ed.devices.wifi_status = match result {
                    Ok(resp) => format!("响应：{resp}"),
                    Err(err) => format!("连接失败：{err}"),
                };
                ed.status = ed.devices.wifi_status.clone();
                cx.notify();
            });
        })
        .detach();
    }
}
