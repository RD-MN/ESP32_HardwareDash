use crate::config::AppConfig;
use crate::protocol::{
    crc8_maxim, frame_with_crc, AckMsg, CfgSetMsg, HelloAck, HelloMsg, Layout, LayoutResetMsg,
    LayoutSetMsg, ScrMsg, SdChunkMsg, SdFileEntry, SdGetMsg, SdLsMsg, SdLsRes, SdWipeMsg,
    PROTO_VERSION,
};
use base64::Engine;
use chrono::Local;
use serde::{Deserialize, Serialize};
use serialport::{SerialPort, SerialPortType};
use std::io::{BufRead, BufReader, Write};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::{mpsc, oneshot, RwLock};
use tracing::{debug, info, warn};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DeviceStatus {
    pub connected: bool,
    pub port: Option<String>,
    pub fw: Option<String>,
    pub board: Option<String>,
    pub active_screen: u8,
    pub sd_ok: bool,
    pub sd_mb: u32,
    pub layout_ver: u16,
}

#[derive(Debug)]
pub enum SerialCommand {
    SendTick(String),
    SwitchScreen(u8),
    PreviewLayout(Layout),
    PushLayout(Layout),
    ResetLayout,
    PushConfig(CfgSetMsg),
    ListSdLogs(oneshot::Sender<Result<Vec<SdFileEntry>, String>>),
    DownloadSdLog {
        filename: String,
        reply: oneshot::Sender<Result<Vec<u8>, String>>,
    },
    WipeSd(oneshot::Sender<Result<(), String>>),
    Reconnect,
}

#[derive(Debug, Clone, Serialize)]
pub struct PortInfo {
    pub name: String,
    pub desc: String,
}

pub fn list_available_ports() -> Vec<PortInfo> {
    let Ok(ports) = serialport::available_ports() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for p in ports {
        let desc = match &p.port_type {
            SerialPortType::UsbPort(usb) => format!(
                "{} {}",
                usb.manufacturer.as_deref().unwrap_or(""),
                usb.product.as_deref().unwrap_or("")
            )
            .trim()
            .to_string(),
            SerialPortType::BluetoothPort => "Bluetooth".into(),
            _ => "Serial Port".into(),
        };
        out.push(PortInfo {
            name: p.port_name,
            desc,
        });
    }
    out
}

/// Orders candidate ports using v1 USB-UART priority:
/// 1) arduino / ch340 / cp210 / ftdi
/// 2) usb + serial
/// 3) non-bluetooth ports
pub fn find_candidate_ports(preferred: Option<&str>) -> Vec<String> {
    if let Some(port) = preferred.filter(|s| !s.trim().is_empty()) {
        return vec![port.to_string()];
    }

    let ports = list_available_ports();
    let mut p1 = Vec::new();
    let mut p2 = Vec::new();
    let mut p3 = Vec::new();

    for p in ports {
        let low = p.desc.to_ascii_lowercase();
        if ["arduino", "ch340", "cp210", "ftdi"]
            .iter()
            .any(|k| low.contains(k))
        {
            p1.push(p.name);
        } else if low.contains("usb") && low.contains("serial") {
            p2.push(p.name);
        } else if !low.contains("bluetooth") {
            p3.push(p.name);
        }
    }

    p1.extend(p2);
    p1.extend(p3);
    p1
}

fn unix_now_and_tz() -> (u64, i32) {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let tz = Local::now().offset().local_minus_utc();
    (ts, tz)
}

const MAX_SD_DOWNLOAD_BYTES: usize = 8 * 1024 * 1024;
const HANDSHAKE_RETRY_MS: u64 = 500;
const HANDSHAKE_TOTAL_MS: u64 = 2500;
const SERIAL_POLL_TIMEOUT_MS: u64 = 20;

fn open_and_handshake(port_name: &str, baud: u32) -> Result<(Box<dyn SerialPort>, HelloAck), String> {
    let mut port = serialport::new(port_name, baud)
        .timeout(Duration::from_millis(HANDSHAKE_RETRY_MS))
        .open()
        .map_err(|e| format!("open {port_name}: {e}"))?;

    // Brief settle for USB-UART auto-reset
    std::thread::sleep(Duration::from_millis(150));
    let _ = port.clear(serialport::ClearBuffer::All);

    let mut reader = BufReader::new(port.try_clone().map_err(|e| e.to_string())?);
    let deadline = Instant::now() + Duration::from_millis(HANDSHAKE_TOTAL_MS);
    let mut last_send = Instant::now() - Duration::from_secs(10);
    let mut buf = String::new();
    while Instant::now() < deadline {
        if last_send.elapsed() >= Duration::from_millis(HANDSHAKE_RETRY_MS) {
            let (ts, tz) = unix_now_and_tz();
            let hello = HelloMsg {
                t: "hello",
                v: PROTO_VERSION,
                ts,
                tz,
            };
            let line = serde_json::to_string(&hello).map_err(|e| e.to_string())?;
            port.write_all(line.as_bytes()).map_err(|e| e.to_string())?;
            port.write_all(b"\n").map_err(|e| e.to_string())?;
            port.flush().map_err(|e| e.to_string())?;
            last_send = Instant::now();
        }

        buf.clear();
        match reader.read_line(&mut buf) {
            Ok(0) => break,
            Ok(_) => {
                if let Ok(ack) = serde_json::from_str::<HelloAck>(buf.trim()) {
                    if ack.t == "hello_ack" && ack.v == PROTO_VERSION && ack.board == "ESP32-2432S028R" {
                        let _ = port.set_timeout(Duration::from_millis(SERIAL_POLL_TIMEOUT_MS));
                        return Ok((port, ack));
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::TimedOut => continue,
            Err(e) => return Err(e.to_string()),
        }
    }

    Err(format!("{port_name}: hello_ack timeout"))
}

pub fn spawn_serial_worker(
    cfg: Arc<RwLock<AppConfig>>,
    status: Arc<RwLock<DeviceStatus>>,
    mut rx: mpsc::Receiver<SerialCommand>,
    on_screen_from_device: tokio::sync::broadcast::Sender<u8>,
    ws_tx: tokio::sync::broadcast::Sender<crate::web::WsEvent>,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let mut seq: u16 = 1;
        loop {
            let (preferred_port, baud, layout, cfg_snapshot) = {
                let c = cfg.blocking_read();
                (
                    c.com_port.clone(),
                    c.baud_rate,
                    c.layout.clone(),
                    CfgSetMsg {
                        t: "cfg_set",
                        seq: 0,
                        dim_sec: c.dim_sec,
                        off_sec: c.off_sec,
                        bri: c.bri,
                        dim_bri: c.dim_bri,
                        sd_sec: c.sd_sec,
                    },
                )
            };

            let candidates = find_candidate_ports(preferred_port.as_deref());
            let mut connected_session: Option<(Box<dyn SerialPort>, HelloAck, String)> = None;

            for port_name in candidates {
                match open_and_handshake(&port_name, baud) {
                    Ok((port, ack)) => {
                        info!("connected to {} on {} (fw {})", ack.board, port_name, ack.fw);
                        connected_session = Some((port, ack, port_name));
                        break;
                    }
                    Err(e) => {
                        debug!("probe skipped: {e}");
                    }
                }
            }

            let Some((mut port, ack, port_name)) = connected_session else {
                // Drain queued commands safely while disconnected
                while let Ok(cmd) = rx.try_recv() {
                    match cmd {
                        SerialCommand::ListSdLogs(tx) => {
                            let _ = tx.send(Err("ESP32 not connected".into()));
                        }
                        SerialCommand::DownloadSdLog { reply, .. } => {
                            let _ = reply.send(Err("ESP32 not connected".into()));
                        }
                        SerialCommand::WipeSd(tx) => {
                            let _ = tx.send(Err("ESP32 not connected".into()));
                        }
                        _ => {}
                    }
                }
                let status_snap = {
                    let mut st = status.blocking_write();
                    st.connected = false;
                    st.port = None;
                    st.clone()
                };
                let _ = ws_tx.send(crate::web::WsEvent::Status(status_snap));
                std::thread::sleep(Duration::from_secs(3));
                continue;
            };

            let status_snap = {
                let mut st = status.blocking_write();
                st.connected = true;
                st.port = Some(port_name.clone());
                st.fw = Some(ack.fw.clone());
                st.board = Some(ack.board.clone());
                st.active_screen = ack.scr;
                st.sd_ok = ack.sd;
                st.sd_mb = ack.sd_mb;
                st.layout_ver = ack.layout_ver;
                st.clone()
            };
            let _ = ws_tx.send(crate::web::WsEvent::Status(status_snap));
            let _ = on_screen_from_device.send(ack.scr);

            // Sync runtime config on connect, and push host layout if newer/different
            seq = seq.wrapping_add(1);
            let mut init_cfg = cfg_snapshot;
            init_cfg.seq = seq;
            if let Ok(line) = frame_with_crc(&init_cfg) {
                let _ = writeln!(port, "{line}");
            }
            if layout.ver != ack.layout_ver {
                seq = seq.wrapping_add(1);
                if let Ok(line) = frame_with_crc(&LayoutSetMsg {
                    t: "layout_set",
                    seq,
                    save: true,
                    layout: &layout,
                }) {
                    let _ = writeln!(port, "{line}");
                }
            }

            let Ok(clone) = port.try_clone() else {
                continue;
            };
            let mut reader = BufReader::new(clone);
            let mut last_rtc_sync = Instant::now();
            let mut last_tick_json: Option<String> = None;
            let mut line_buf = String::new();
            let mut broken = false;

            while !broken {
                // 1) Drain incoming lines from ESP32 (20ms read timeout acts as idle pace)
                let mut had_read_timeout = false;
                loop {
                    line_buf.clear();
                    match reader.read_line(&mut line_buf) {
                        Ok(0) => {
                            broken = true;
                            break;
                        }
                        Ok(_) => {
                            let trimmed = line_buf.trim();
                            if let Ok(scr) = serde_json::from_str::<ScrMsg>(trimmed) {
                                if scr.t == "scr" {
                                    status.blocking_write().active_screen = scr.id;
                                    let _ = on_screen_from_device.send(scr.id);
                                }
                            }
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::TimedOut => {
                            had_read_timeout = true;
                            break;
                        }
                        Err(e) => {
                            warn!("serial read error on {port_name}: {e}");
                            broken = true;
                            break;
                        }
                    }
                }
                if broken {
                    break;
                }

                // 2) Hourly RTC resync
                if last_rtc_sync.elapsed() >= Duration::from_secs(3600) {
                    last_rtc_sync = Instant::now();
                    let (ts, tz) = unix_now_and_tz();
                    if let Ok(line) = serde_json::to_string(&HelloMsg {
                        t: "hello",
                        v: PROTO_VERSION,
                        ts,
                        tz,
                    }) {
                        if writeln!(port, "{line}").is_err() {
                            break;
                        }
                    }
                }

                // 3) Drain all queued host commands, coalescing ticks and live previews
                let mut pending_tick: Option<String> = None;
                let mut pending_preview: Option<Layout> = None;
                let mut other_cmds: Vec<SerialCommand> = Vec::new();
                loop {
                    match rx.try_recv() {
                        Ok(SerialCommand::SendTick(json)) => pending_tick = Some(json),
                        Ok(SerialCommand::PreviewLayout(l)) => pending_preview = Some(l),
                        Ok(cmd) => other_cmds.push(cmd),
                        Err(mpsc::error::TryRecvError::Empty) => break,
                        Err(mpsc::error::TryRecvError::Disconnected) => return,
                    }
                }

                let processed_any =
                    pending_tick.is_some() || pending_preview.is_some() || !other_cmds.is_empty();

                if let Some(json) = pending_tick {
                    if writeln!(port, "{json}").is_err() || port.flush().is_err() {
                        break;
                    }
                    last_tick_json = Some(json);
                }

                if let Some(l) = pending_preview {
                    seq = seq.wrapping_add(1);
                    if let Ok(line) = frame_with_crc(&LayoutSetMsg {
                        t: "layout_set",
                        seq,
                        save: false,
                        layout: &l,
                    }) {
                        if writeln!(port, "{line}").is_err() {
                            break;
                        }
                        if let Some(ref tick) = last_tick_json {
                            let _ = writeln!(port, "{tick}");
                        }
                        let _ = port.flush();
                    }
                }

                for cmd in other_cmds {
                    match cmd {
                        SerialCommand::SwitchScreen(id) => {
                            status.blocking_write().active_screen = id;
                            if let Ok(line) = serde_json::to_string(&ScrMsg {
                                t: "scr".into(),
                                id,
                            }) {
                                if writeln!(port, "{line}").is_err() {
                                    broken = true;
                                    break;
                                }
                            }
                        }
                        SerialCommand::PushLayout(l) => {
                            seq = seq.wrapping_add(1);
                            if let Ok(line) = frame_with_crc(&LayoutSetMsg {
                                t: "layout_set",
                                seq,
                                save: true,
                                layout: &l,
                            }) {
                                if writeln!(port, "{line}").is_err() {
                                    broken = true;
                                    break;
                                }
                                if let Some(ref tick) = last_tick_json {
                                    let _ = writeln!(port, "{tick}");
                                }
                                let _ = port.flush();
                                status.blocking_write().layout_ver = l.ver;
                            }
                        }
                        SerialCommand::ResetLayout => {
                            seq = seq.wrapping_add(1);
                            if let Ok(line) = serde_json::to_string(&LayoutResetMsg {
                                t: "layout_reset",
                                seq,
                            }) {
                                if writeln!(port, "{line}").is_err() {
                                    broken = true;
                                    break;
                                }
                                if let Some(ref tick) = last_tick_json {
                                    let _ = writeln!(port, "{tick}");
                                }
                                let _ = port.flush();
                            }
                        }
                        SerialCommand::PushConfig(mut c) => {
                            seq = seq.wrapping_add(1);
                            c.seq = seq;
                            if let Ok(line) = frame_with_crc(&c) {
                                if writeln!(port, "{line}").is_err() {
                                    broken = true;
                                    break;
                                }
                            }
                        }
                        SerialCommand::ListSdLogs(reply) => {
                            match exec_sd_ls(&mut port, &mut reader) {
                                Ok(proto_res) => {
                                    if proto_res.is_err() {
                                        let mut st = status.blocking_write();
                                        st.sd_ok = false;
                                        let _ = ws_tx.send(crate::web::WsEvent::Status(st.clone()));
                                    }
                                    let _ = reply.send(proto_res);
                                }
                                Err(io_err) => {
                                    broken = true;
                                    let _ = reply.send(Err(io_err));
                                    break;
                                }
                            }
                        }
                        SerialCommand::DownloadSdLog { filename, reply } => {
                            match exec_sd_download(&mut port, &mut reader, &filename, &mut seq) {
                                Ok(proto_res) => {
                                    let _ = reply.send(proto_res);
                                }
                                Err(io_err) => {
                                    broken = true;
                                    let _ = reply.send(Err(io_err));
                                    break;
                                }
                            }
                        }
                        SerialCommand::WipeSd(reply) => {
                            match exec_sd_wipe(&mut port, &mut reader, &mut seq) {
                                Ok(Ok(())) => {
                                    let mut st = status.blocking_write();
                                    st.sd_ok = true;
                                    st.sd_mb = 0;
                                    let _ = ws_tx.send(crate::web::WsEvent::Status(st.clone()));
                                    let _ = reply.send(Ok(()));
                                }
                                Ok(Err(proto_err)) => {
                                    if proto_err == "sd_not_mounted" {
                                        let mut st = status.blocking_write();
                                        st.sd_ok = false;
                                        let _ = ws_tx.send(crate::web::WsEvent::Status(st.clone()));
                                    }
                                    let _ = reply.send(Err(proto_err));
                                }
                                Err(io_err) => {
                                    broken = true;
                                    let _ = reply.send(Err(io_err));
                                    break;
                                }
                            }
                        }
                        SerialCommand::Reconnect => {
                            broken = true;
                            break;
                        }
                        SerialCommand::SendTick(_) | SerialCommand::PreviewLayout(_) => {}
                    }
                }

                if !broken && !processed_any && !had_read_timeout {
                    std::thread::sleep(Duration::from_millis(5));
                }
            }

            let status_snap = {
                let mut st = status.blocking_write();
                st.connected = false;
                st.port = None;
                st.clone()
            };
            let _ = ws_tx.send(crate::web::WsEvent::Status(status_snap));
            drop(reader);
            drop(port);
            std::thread::sleep(Duration::from_secs(3));
        }
    })
}

fn exec_sd_ls(
    port: &mut Box<dyn SerialPort>,
    reader: &mut BufReader<Box<dyn SerialPort>>,
) -> Result<Result<Vec<SdFileEntry>, String>, String> {
    let req = serde_json::to_string(&SdLsMsg { t: "sd_ls" }).map_err(|e| e.to_string())?;
    writeln!(port, "{req}").map_err(|e| e.to_string())?;
    port.flush().map_err(|e| e.to_string())?;

    let deadline = Instant::now() + Duration::from_secs(3);
    let mut line = String::new();
    while Instant::now() < deadline {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) => return Err("serial closed".into()),
            Ok(_) => {
                if let Ok(res) = serde_json::from_str::<SdLsRes>(line.trim()) {
                    if res.t == "sd_ls_res" {
                        if !res.sd {
                            return Ok(Err("SD card not inserted or unmounted".into()));
                        }
                        return Ok(Ok(res.files));
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::TimedOut => continue,
            Err(e) => return Err(e.to_string()),
        }
    }
    Ok(Err("sd_ls timeout".into()))
}

fn exec_sd_download(
    port: &mut Box<dyn SerialPort>,
    reader: &mut BufReader<Box<dyn SerialPort>>,
    filename: &str,
    seq: &mut u16,
) -> Result<Result<Vec<u8>, String>, String> {
    let mut out = Vec::new();
    let mut offset: u64 = 0;

    loop {
        *seq = seq.wrapping_add(1);
        let req = serde_json::to_string(&SdGetMsg {
            t: "sd_get",
            f: filename,
            off: offset,
            seq: *seq,
        })
        .map_err(|e| e.to_string())?;
        writeln!(port, "{req}").map_err(|e| e.to_string())?;
        port.flush().map_err(|e| e.to_string())?;

        let deadline = Instant::now() + Duration::from_secs(3);
        let mut line = String::new();
        let mut got_chunk = false;

        while Instant::now() < deadline {
            line.clear();
            match reader.read_line(&mut line) {
                Ok(0) => return Err("serial closed".into()),
                Ok(_) => {
                    let trimmed = line.trim();
                    if let Ok(chunk) = serde_json::from_str::<SdChunkMsg>(trimmed) {
                        if chunk.t == "sd_chunk" && chunk.seq == *seq && chunk.off == offset {
                            let bytes = match base64::engine::general_purpose::STANDARD.decode(&chunk.d) {
                                Ok(b) => b,
                                Err(e) => return Ok(Err(format!("base64 error: {e}"))),
                            };
                            if crc8_maxim(&bytes) != chunk.crc {
                                return Ok(Err("chunk CRC8 mismatch".into()));
                            }
                            if out.len().saturating_add(bytes.len()) > MAX_SD_DOWNLOAD_BYTES {
                                return Ok(Err("SD file exceeds 8 MiB transfer limit".into()));
                            }
                            offset += bytes.len() as u64;
                            out.extend_from_slice(&bytes);
                            got_chunk = true;
                            break;
                        }
                    } else if let Ok(v) = serde_json::from_str::<serde_json::Value>(trimmed) {
                        if v.get("t").and_then(|t| t.as_str()) == Some("sd_eof") {
                            return Ok(Ok(out));
                        }
                        if v.get("t").and_then(|t| t.as_str()) == Some("sd_err") {
                            if let Ok(ack) = serde_json::from_value::<AckMsg>(v) {
                                if ack.t == "sd_err" && ack.seq == *seq && !ack.ok {
                                    return Ok(Err(ack.err.unwrap_or_else(|| "sd_err".into())));
                                }
                            }
                        }
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::TimedOut => continue,
                Err(e) => return Err(e.to_string()),
            }
        }

        if !got_chunk {
            return Ok(Err("sd_get chunk timeout".into()));
        }
    }
}

fn exec_sd_wipe(
    port: &mut Box<dyn SerialPort>,
    reader: &mut BufReader<Box<dyn SerialPort>>,
    seq: &mut u16,
) -> Result<Result<(), String>, String> {
    *seq = seq.wrapping_add(1);
    let req = serde_json::to_string(&SdWipeMsg {
        t: "sd_wipe",
        seq: *seq,
    })
    .map_err(|e| e.to_string())?;
    writeln!(port, "{req}").map_err(|e| e.to_string())?;
    port.flush().map_err(|e| e.to_string())?;

    let deadline = Instant::now() + Duration::from_secs(15);
    let mut line = String::new();
    while Instant::now() < deadline {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) => return Err("serial closed".into()),
            Ok(_) => {
                if let Ok(ack) = serde_json::from_str::<AckMsg>(line.trim()) {
                    if ack.t == "sd_wipe_ack" && ack.seq == *seq {
                        if ack.ok {
                            return Ok(Ok(()));
                        }
                        return Ok(Err(ack.err.unwrap_or_else(|| "sd_wipe_failed".into())));
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::TimedOut => continue,
            Err(e) => return Err(e.to_string()),
        }
    }
    Err("sd_wipe timeout".into())
}
