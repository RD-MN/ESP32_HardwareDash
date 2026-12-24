use crate::assets::fonts::FontCatalog;
use crate::config::AppConfig;
use crate::protocol::{
    crc8_maxim, frame_with_crc, AckMsg, BgDelMsg, BgLsMsg, BgLsRes, BgPutChunkMsg, BgPutEndMsg,
    BgPutStartMsg, CfgSetMsg, FontLsMsg, FontLsRes, FontPruneMsg, FontPutChunkMsg, FontPutEndMsg,
    FontPutStartMsg, HelloAck, HelloMsg, Layout, LayoutResetMsg, LayoutSetMsg, ScrMsg, SdChunkMsg,
    SdFileEntry, SdGetMsg, SdLsMsg, SdLsRes, SdWipeMsg, PROTO_VERSION,
};
use base64::Engine;
use chrono::Local;
use serde::{Deserialize, Serialize};
use serialport::{SerialPort, SerialPortType};
use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{BufRead, BufReader, Write};
use std::sync::atomic::{AtomicBool, Ordering};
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

#[derive(Debug, Clone)]
pub struct SdDownloadResult {
    pub data: Vec<u8>,
    pub start_offset: u64,
    pub file_size: u64,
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
        offset: u64,
        tail: Option<u32>,
        reply: oneshot::Sender<Result<SdDownloadResult, String>>,
    },
    WipeSd(oneshot::Sender<Result<(), String>>),
    ListSdBackgrounds(oneshot::Sender<Result<(bool, Vec<String>), String>>),
    UploadSdBackground {
        name: String,
        bin: Vec<u8>,
        reply: oneshot::Sender<Result<(), String>>,
    },
    DeleteSdBackground {
        name: String,
        reply: oneshot::Sender<Result<(), String>>,
    },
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

    if !p1.is_empty() || !p2.is_empty() {
        p1.extend(p2);
        return p1;
    }
    p3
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
const MAX_SERIAL_LINE_BYTES: usize = 16 * 1024;
const PORT_PROBE_COOLDOWN: Duration = Duration::from_secs(15);
const HANDSHAKE_RETRY_MS: u64 = 500;
const HANDSHAKE_TOTAL_MS: u64 = 2500;
const SERIAL_POLL_TIMEOUT_MS: u64 = 20;

/// Reads a single line capped at `max_bytes` to prevent unbounded heap growth
/// on noisy or non-ESP32 serial ports. Returns `InvalidData` if oversized.
fn read_line_bounded<R: BufRead>(
    reader: &mut R,
    out: &mut String,
    max_bytes: usize,
) -> std::io::Result<usize> {
    out.clear();
    let mut raw = Vec::new();
    let mut total = 0usize;
    let mut overflowed = false;
    loop {
        let avail = reader.fill_buf()?;
        if avail.is_empty() {
            break;
        }
        if let Some(pos) = avail.iter().position(|&b| b == b'\n') {
            let take = pos + 1;
            if !overflowed && raw.len().saturating_add(take) <= max_bytes {
                raw.extend_from_slice(&avail[..take]);
            } else {
                overflowed = true;
            }
            total = total.saturating_add(take);
            reader.consume(take);
            break;
        }
        let len = avail.len();
        if !overflowed && raw.len().saturating_add(len) <= max_bytes {
            raw.extend_from_slice(avail);
        } else {
            overflowed = true;
        }
        total = total.saturating_add(len);
        reader.consume(len);
        if total > max_bytes.saturating_mul(2) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "serial line exceeded maximum length",
            ));
        }
    }
    if overflowed {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "serial line exceeded maximum length",
        ));
    }
    if total == 0 {
        return Ok(0);
    }
    *out = String::from_utf8_lossy(&raw).into_owned();
    Ok(out.len())
}

fn handle_inbound_scr(
    trimmed: &str,
    status: &Arc<RwLock<DeviceStatus>>,
    on_screen_from_device: &tokio::sync::broadcast::Sender<u8>,
) {
    if let Ok(scr) = serde_json::from_str::<ScrMsg>(trimmed) {
        if scr.t == "scr" {
            status.blocking_write().active_screen = scr.id;
            let _ = on_screen_from_device.send(scr.id);
        }
    }
}

fn sleep_or_shutdown(dur: Duration, shutdown: &AtomicBool) -> bool {
    let deadline = Instant::now() + dur;
    while Instant::now() < deadline {
        if shutdown.load(Ordering::Relaxed) {
            return true;
        }
        let rem = deadline.saturating_duration_since(Instant::now());
        std::thread::sleep(rem.min(Duration::from_millis(100)));
    }
    shutdown.load(Ordering::Relaxed)
}

fn alternate_baud(baud: u32) -> u32 {
    if baud == 115_200 {
        460_800
    } else {
        115_200
    }
}

fn open_and_handshake(
    port_name: &str,
    baud: u32,
    shutdown: &AtomicBool,
) -> Result<(Box<dyn SerialPort>, HelloAck), String> {
    let mut port = serialport::new(port_name, baud)
        .timeout(Duration::from_millis(HANDSHAKE_RETRY_MS))
        .open()
        .map_err(|e| format!("open {port_name}: {e}"))?;

    // Brief settle for USB-UART auto-reset
    if sleep_or_shutdown(Duration::from_millis(150), shutdown) {
        return Err("shutting down".into());
    }
    let _ = port.clear(serialport::ClearBuffer::All);

    let mut reader = BufReader::new(port.try_clone().map_err(|e| e.to_string())?);
    let deadline = Instant::now() + Duration::from_millis(HANDSHAKE_TOTAL_MS);
    let mut last_send = Instant::now() - Duration::from_secs(10);
    let mut buf = String::new();
    while Instant::now() < deadline && !shutdown.load(Ordering::Relaxed) {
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

        match read_line_bounded(&mut reader, &mut buf, MAX_SERIAL_LINE_BYTES) {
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
            Err(e) if e.kind() == std::io::ErrorKind::InvalidData => continue,
            Err(e) => return Err(e.to_string()),
        }
    }

    Err(format!("{port_name}: hello_ack timeout"))
}

pub fn spawn_serial_worker(
    cfg: Arc<RwLock<AppConfig>>,
    status: Arc<RwLock<DeviceStatus>>,
    fonts: Arc<FontCatalog>,
    mut rx: mpsc::Receiver<SerialCommand>,
    on_screen_from_device: tokio::sync::broadcast::Sender<u8>,
    ws_tx: tokio::sync::broadcast::Sender<crate::web::WsEvent>,
    shutdown: Arc<AtomicBool>,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let mut seq: u16 = 1;
        let mut probe_cooldowns: HashMap<String, Instant> = HashMap::new();
        while !shutdown.load(Ordering::Relaxed) {
            let (preferred_port, baud, layout, cfg_snapshot) = {
                let c = cfg.blocking_read();
                (
                    c.com_port.clone(),
                    c.baud_rate,
                    c.layout.clone(),
                    CfgSetMsg {
                        t: "cfg_set",
                        seq: 0,
                        baud: c.baud_rate,
                        dim_sec: c.dim_sec,
                        off_sec: c.off_sec,
                        bri: c.bri,
                        dim_bri: c.dim_bri,
                        sd_sec: c.sd_sec,
                    },
                )
            };

            let candidates = find_candidate_ports(preferred_port.as_deref());
            let mut connected_session: Option<(Box<dyn SerialPort>, HelloAck, String, u32)> = None;
            let now = Instant::now();
            probe_cooldowns.retain(|_, until| *until > now);

            for port_name in candidates {
                if shutdown.load(Ordering::Relaxed) {
                    return;
                }
                if preferred_port.is_none() && probe_cooldowns.get(&port_name).is_some_and(|&u| u > now) {
                    continue;
                }
                let alt_baud = alternate_baud(baud);
                let probe_res = match open_and_handshake(&port_name, baud, &shutdown) {
                    Ok((port, ack)) => Ok((port, ack, baud)),
                    Err(e1) => {
                        debug!("probe at {baud} failed on {port_name}: {e1}; trying {alt_baud}");
                        if shutdown.load(Ordering::Relaxed) {
                            return;
                        }
                        open_and_handshake(&port_name, alt_baud, &shutdown)
                            .map(|(port, ack)| (port, ack, alt_baud))
                    }
                };
                match probe_res {
                    Ok((port, ack, found_baud)) => {
                        probe_cooldowns.remove(&port_name);
                        info!(
                            "connected to {} on {} @ {found_baud} baud (fw {})",
                            ack.board, port_name, ack.fw
                        );
                        connected_session = Some((port, ack, port_name, found_baud));
                        break;
                    }
                    Err(e) => {
                        debug!("probe skipped: {e}");
                        if preferred_port.is_none() {
                            probe_cooldowns.insert(port_name, Instant::now() + PORT_PROBE_COOLDOWN);
                        }
                    }
                }
            }

            let Some((mut port, ack, port_name, connected_baud)) = connected_session else {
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
                        SerialCommand::ListSdBackgrounds(tx) => {
                            let _ = tx.send(Ok((false, Vec::new())));
                        }
                        SerialCommand::UploadSdBackground { reply, .. } => {
                            let _ = reply.send(Err("ESP32 not connected".into()));
                        }
                        SerialCommand::DeleteSdBackground { reply, .. } => {
                            let _ = reply.send(Err("ESP32 not connected".into()));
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
                if sleep_or_shutdown(Duration::from_secs(3), &shutdown) {
                    return;
                }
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

            let Ok(clone) = port.try_clone() else {
                warn!("failed to clone serial port handle for {port_name}");
                let status_snap = {
                    let mut st = status.blocking_write();
                    st.connected = false;
                    st.port = None;
                    st.clone()
                };
                let _ = ws_tx.send(crate::web::WsEvent::Status(status_snap));
                if sleep_or_shutdown(Duration::from_secs(3), &shutdown) {
                    return;
                }
                continue;
            };
            let mut reader = BufReader::new(clone);

            // Sync runtime config on connect (and await ack so baud changes finish cleanly)
            seq = seq.wrapping_add(1);
            let mut init_cfg = cfg_snapshot;
            init_cfg.seq = seq;
            if let Ok(line) = frame_with_crc(&init_cfg) {
                if writeln!(port, "{line}").is_ok() && port.flush().is_ok() {
                    match await_ack(
                        &mut reader,
                        "cfg_ack",
                        seq,
                        Duration::from_millis(1500),
                        &status,
                        &on_screen_from_device,
                    ) {
                        Ok(Ok(())) => {
                            if connected_baud != baud {
                                info!("migrated ESP32 baud from {connected_baud} to {baud}; reconnecting");
                                drop(reader);
                                drop(port);
                                if sleep_or_shutdown(Duration::from_millis(100), &shutdown) {
                                    return;
                                }
                                continue;
                            }
                        }
                        Ok(Err(e)) => {
                            warn!("initial cfg_set rejected: {e}");
                        }
                        Err(e) => {
                            warn!("initial cfg_set ack error: {e}");
                        }
                    }
                }
            }
            if connected_baud != baud {
                warn!("could not confirm baud switch from {connected_baud} to {baud}; continuing at {connected_baud}");
            }
            let mut device_fonts: HashSet<String> = exec_font_ls(
                &mut port,
                &mut reader,
                &status,
                &on_screen_from_device,
            )
            .unwrap_or_default()
            .into_iter()
            .collect();
            // Treat all currently stored fonts as potentially open by LVGL until a layout_ack confirms replacement.
            let mut active_device_fonts: HashSet<String> = device_fonts.clone();
            let mut broken = false;

            if layout.ver != ack.layout_ver
                || layout.widgets.iter().any(|w| {
                    w.font_family.as_deref().is_some_and(|s| !s.is_empty() && s != "montserrat")
                        || w.bold.unwrap_or(false)
                        || w.italic.unwrap_or(false)
                        || w.font.is_some_and(|sz| !matches!(sz, 12 | 14 | 16 | 18 | 20 | 22 | 28 | 36))
                })
            {
                let pushed = match sync_fonts_for_layout(
                    &mut port,
                    &mut reader,
                    &fonts,
                    &layout,
                    &mut device_fonts,
                    &active_device_fonts,
                    &mut seq,
                    &status,
                    &on_screen_from_device,
                ) {
                    Ok(r) => r,
                    Err(e) => {
                        warn!("initial font sync error: {e}; pushing layout without custom font_bin");
                        strip_layout_font_bins(&layout)
                    }
                };
                seq = seq.wrapping_add(1);
                if let Ok(line) = frame_with_crc(&LayoutSetMsg {
                    t: "layout_set",
                    seq,
                    save: true,
                    layout: &pushed,
                }) {
                    if writeln!(port, "{line}").is_err() || port.flush().is_err() {
                        broken = true;
                    } else {
                        match await_ack(
                            &mut reader,
                            "layout_ack",
                            seq,
                            Duration::from_secs(3),
                            &status,
                            &on_screen_from_device,
                        ) {
                            Ok(Ok(())) => {
                                active_device_fonts = layout_font_ids(&pushed);
                                status.blocking_write().layout_ver = pushed.ver;
                            }
                            Ok(Err(e)) => {
                                warn!("initial layout_set rejected: {e}");
                            }
                            Err(io_err) => {
                                warn!("initial layout_set serial error: {io_err}");
                                broken = true;
                            }
                        }
                    }
                }
            }
            let mut last_rtc_sync = Instant::now();
            let mut last_tick_json: Option<String> = None;
            let mut deferred_cmds: VecDeque<SerialCommand> = VecDeque::new();
            let mut line_buf = String::new();

            while !broken && !shutdown.load(Ordering::Relaxed) {
                // 1) Drain incoming lines from ESP32 (20ms read timeout acts as idle pace)
                let mut had_read_timeout = false;
                loop {
                    match read_line_bounded(&mut reader, &mut line_buf, MAX_SERIAL_LINE_BYTES) {
                        Ok(0) => {
                            broken = true;
                            break;
                        }
                        Ok(_) => {
                            handle_inbound_scr(line_buf.trim(), &status, &on_screen_from_device);
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::TimedOut => {
                            had_read_timeout = true;
                            break;
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::InvalidData => {
                            warn!("discarding oversized serial line on {port_name}");
                            continue;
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
                while let Some(cmd) = deferred_cmds.pop_front() {
                    match cmd {
                        SerialCommand::SendTick(json) => pending_tick = Some(json),
                        SerialCommand::PreviewLayout(l) => pending_preview = Some(l),
                        cmd => other_cmds.push(cmd),
                    }
                }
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
                    let resolved = sync_fonts_for_layout(
                        &mut port,
                        &mut reader,
                        &fonts,
                        &l,
                        &mut device_fonts,
                        &active_device_fonts,
                        &mut seq,
                        &status,
                        &on_screen_from_device,
                    )
                    .unwrap_or_else(|e| {
                        warn!("font sync error before preview: {e}");
                        strip_layout_font_bins(&l)
                    });
                    seq = seq.wrapping_add(1);
                    if let Ok(line) = frame_with_crc(&LayoutSetMsg {
                        t: "layout_set",
                        seq,
                        save: false,
                        layout: &resolved,
                    }) {
                        if writeln!(port, "{line}").is_err() {
                            break;
                        }
                        if let Some(ref tick) = last_tick_json {
                            let _ = writeln!(port, "{tick}");
                        }
                        if port.flush().is_err() {
                            break;
                        }
                        match await_ack(
                            &mut reader,
                            "layout_ack",
                            seq,
                            Duration::from_secs(2),
                            &status,
                            &on_screen_from_device,
                        ) {
                            Ok(Ok(())) => {
                                active_device_fonts = layout_font_ids(&resolved);
                            }
                            Ok(Err(e)) => {
                                warn!("preview layout_set rejected: {e}");
                            }
                            Err(io_err) => {
                                warn!("preview layout_set serial error: {io_err}");
                                break;
                            }
                        }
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
                            let resolved = sync_fonts_for_layout(
                                &mut port,
                                &mut reader,
                                &fonts,
                                &l,
                                &mut device_fonts,
                                &active_device_fonts,
                                &mut seq,
                                &status,
                                &on_screen_from_device,
                            )
                            .unwrap_or_else(|e| {
                                warn!("font sync error before save: {e}");
                                strip_layout_font_bins(&l)
                            });
                            let keep_set = layout_font_ids(&resolved);
                            let keep: Vec<String> = keep_set.iter().cloned().collect();
                            seq = seq.wrapping_add(1);
                            if let Ok(line) = frame_with_crc(&LayoutSetMsg {
                                t: "layout_set",
                                seq,
                                save: true,
                                layout: &resolved,
                            }) {
                                if writeln!(port, "{line}").is_err() {
                                    broken = true;
                                    break;
                                }
                                if let Some(ref tick) = last_tick_json {
                                    let _ = writeln!(port, "{tick}");
                                }
                                if port.flush().is_err() {
                                    broken = true;
                                    break;
                                }
                                match await_ack(
                                    &mut reader,
                                    "layout_ack",
                                    seq,
                                    Duration::from_secs(3),
                                    &status,
                                    &on_screen_from_device,
                                ) {
                                    Ok(Ok(())) => {
                                        active_device_fonts = keep_set.clone();
                                        status.blocking_write().layout_ver = resolved.ver;
                                        if exec_font_prune(
                                            &mut port,
                                            &mut reader,
                                            &keep,
                                            &mut seq,
                                            &status,
                                            &on_screen_from_device,
                                        )
                                        .is_ok()
                                        {
                                            device_fonts = keep_set;
                                        }
                                    }
                                    Ok(Err(e)) => {
                                        warn!("layout_set save rejected: {e}; skipping font prune");
                                    }
                                    Err(io_err) => {
                                        warn!("layout_set save serial error: {io_err}");
                                        broken = true;
                                        break;
                                    }
                                }
                            }
                        }
                        SerialCommand::ResetLayout => {
                            seq = seq.wrapping_add(1);
                            if let Ok(line) = frame_with_crc(&LayoutResetMsg {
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
                                if port.flush().is_err() {
                                    broken = true;
                                    break;
                                }
                                match await_ack(
                                    &mut reader,
                                    "layout_ack",
                                    seq,
                                    Duration::from_secs(3),
                                    &status,
                                    &on_screen_from_device,
                                ) {
                                    Ok(Ok(())) => {
                                        // Firmware has called clear_widgets() and closed open LittleFS font handles.
                                        active_device_fonts.clear();
                                        status.blocking_write().layout_ver = 3;
                                        if exec_font_prune(
                                            &mut port,
                                            &mut reader,
                                            &[],
                                            &mut seq,
                                            &status,
                                            &on_screen_from_device,
                                        )
                                        .is_ok()
                                        {
                                            device_fonts.clear();
                                        }
                                    }
                                    Ok(Err(e)) => {
                                        warn!("layout_reset rejected: {e}; skipping font prune");
                                    }
                                    Err(io_err) => {
                                        warn!("layout_reset serial error: {io_err}");
                                        broken = true;
                                        break;
                                    }
                                }
                            }
                        }
                        SerialCommand::PushConfig(mut c) => {
                            seq = seq.wrapping_add(1);
                            c.seq = seq;
                            if let Ok(line) = frame_with_crc(&c) {
                                if writeln!(port, "{line}").is_err() || port.flush().is_err() {
                                    broken = true;
                                    break;
                                }
                                match await_ack(
                                    &mut reader,
                                    "cfg_ack",
                                    seq,
                                    Duration::from_millis(1500),
                                    &status,
                                    &on_screen_from_device,
                                ) {
                                    Ok(Ok(())) => {}
                                    Ok(Err(e)) => warn!("cfg_set rejected: {e}"),
                                    Err(io_err) => {
                                        warn!("cfg_set serial error: {io_err}");
                                        broken = true;
                                        break;
                                    }
                                }
                            }
                        }
                        SerialCommand::ListSdLogs(reply) => {
                            match exec_sd_ls(&mut port, &mut reader, &status, &on_screen_from_device) {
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
                        SerialCommand::DownloadSdLog {
                            filename,
                            offset,
                            tail,
                            reply,
                        } => {
                            let res = exec_sd_download(
                                &mut port,
                                &mut reader,
                                &filename,
                                offset,
                                tail,
                                &mut seq,
                                &status,
                                &on_screen_from_device,
                                &reply,
                                &mut rx,
                                &mut deferred_cmds,
                                &mut last_tick_json,
                            );
                            match res {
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
                            match exec_sd_wipe(&mut port, &mut reader, &mut seq, &status, &on_screen_from_device) {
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
                        SerialCommand::ListSdBackgrounds(reply) => {
                            match exec_bg_ls(&mut port, &mut reader, &status, &on_screen_from_device) {
                                Ok(res) => {
                                    if let Ok((sd_ok, _)) = &res {
                                        let mut st = status.blocking_write();
                                        if st.sd_ok != *sd_ok {
                                            st.sd_ok = *sd_ok;
                                            let _ = ws_tx.send(crate::web::WsEvent::Status(st.clone()));
                                        }
                                    }
                                    let _ = reply.send(res);
                                }
                                Err(io_err) => {
                                    broken = true;
                                    let _ = reply.send(Err(io_err));
                                    break;
                                }
                            }
                        }
                        SerialCommand::UploadSdBackground { name, bin, reply } => {
                            match exec_bg_upload(&mut port, &mut reader, &name, &bin, &mut seq, &status, &on_screen_from_device) {
                                Ok(res) => {
                                    let _ = reply.send(res);
                                }
                                Err(io_err) => {
                                    broken = true;
                                    let _ = reply.send(Err(io_err));
                                    break;
                                }
                            }
                        }
                        SerialCommand::DeleteSdBackground { name, reply } => {
                            match exec_bg_delete(&mut port, &mut reader, &name, &mut seq, &status, &on_screen_from_device) {
                                Ok(res) => {
                                    let _ = reply.send(res);
                                }
                                Err(io_err) => {
                                    broken = true;
                                    let _ = reply.send(Err(io_err));
                                    break;
                                }
                            }
                        }
                        SerialCommand::Reconnect => {
                            let _ = sleep_or_shutdown(Duration::from_millis(100), &shutdown);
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
            if sleep_or_shutdown(Duration::from_secs(3), &shutdown) {
                return;
            }
        }
    })
}

fn exec_sd_ls(
    port: &mut Box<dyn SerialPort>,
    reader: &mut BufReader<Box<dyn SerialPort>>,
    status: &Arc<RwLock<DeviceStatus>>,
    on_screen_from_device: &tokio::sync::broadcast::Sender<u8>,
) -> Result<Result<Vec<SdFileEntry>, String>, String> {
    let req = serde_json::to_string(&SdLsMsg { t: "sd_ls" }).map_err(|e| e.to_string())?;
    writeln!(port, "{req}").map_err(|e| e.to_string())?;
    port.flush().map_err(|e| e.to_string())?;

    let deadline = Instant::now() + Duration::from_secs(3);
    let mut line = String::new();
    while Instant::now() < deadline {
        match read_line_bounded(reader, &mut line, MAX_SERIAL_LINE_BYTES) {
            Ok(0) => return Err("serial closed".into()),
            Ok(_) => {
                let trimmed = line.trim();
                if let Ok(res) = serde_json::from_str::<SdLsRes>(trimmed) {
                    if res.t == "sd_ls_res" {
                        if !res.sd {
                            return Ok(Err("SD card not inserted or unmounted".into()));
                        }
                        return Ok(Ok(res.files));
                    }
                } else {
                    handle_inbound_scr(trimmed, status, on_screen_from_device);
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::TimedOut => continue,
            Err(e) if e.kind() == std::io::ErrorKind::InvalidData => continue,
            Err(e) => return Err(e.to_string()),
        }
    }
    Ok(Err("sd_ls timeout".into()))
}

#[allow(clippy::too_many_arguments)]
fn exec_sd_download_io<W, R, F, C, T>(
    writer: &mut W,
    reader: &mut R,
    filename: &str,
    initial_offset: u64,
    tail: Option<u32>,
    seq: &mut u16,
    mut on_other_line: F,
    mut should_cancel: C,
    mut on_tick_window: T,
) -> Result<Result<SdDownloadResult, String>, String>
where
    W: Write,
    R: BufRead,
    F: FnMut(&str),
    C: FnMut() -> bool,
    T: FnMut(&mut W) -> std::io::Result<()>,
{
    let mut out = Vec::new();
    let mut offset: u64 = initial_offset;
    let mut start_offset: u64 = initial_offset;
    let mut file_size: u64 = 0;
    let mut first_chunk = true;

    loop {
        if should_cancel() {
            return Ok(Err("download cancelled".into()));
        }
        on_tick_window(writer).map_err(|e| e.to_string())?;

        *seq = seq.wrapping_add(1);
        let req_tail = if first_chunk { tail } else { None };
        let req = serde_json::to_string(&SdGetMsg {
            t: "sd_get",
            f: filename,
            off: offset,
            tail: req_tail,
            seq: *seq,
        })
        .map_err(|e| e.to_string())?;
        writeln!(writer, "{req}").map_err(|e| e.to_string())?;
        writer.flush().map_err(|e| e.to_string())?;

        let deadline = Instant::now() + Duration::from_secs(3);
        let mut line = String::new();
        let mut got_chunk = false;

        while Instant::now() < deadline {
            if should_cancel() {
                return Ok(Err("download cancelled".into()));
            }
            match read_line_bounded(reader, &mut line, MAX_SERIAL_LINE_BYTES) {
                Ok(0) => return Err("serial closed".into()),
                Ok(_) => {
                    let trimmed = line.trim();
                    if let Ok(chunk) = serde_json::from_str::<SdChunkMsg>(trimmed) {
                        let off_ok = chunk.off == offset
                            || (first_chunk && req_tail.is_some() && chunk.off >= offset);
                        if chunk.t == "sd_chunk" && chunk.seq == *seq && off_ok {
                            if first_chunk {
                                start_offset = chunk.off;
                                offset = chunk.off;
                                first_chunk = false;
                            }
                            if let Some(sz) = chunk.sz {
                                file_size = sz;
                            }
                            let bytes = match base64::engine::general_purpose::STANDARD.decode(&chunk.d) {
                                Ok(b) => b,
                                Err(e) => return Ok(Err(format!("base64 error: {e}"))),
                            };
                            if bytes.is_empty() {
                                return Ok(Err("empty sd_chunk".into()));
                            }
                            if crc8_maxim(&bytes) != chunk.crc {
                                return Ok(Err("chunk CRC8 mismatch".into()));
                            }
                            if out.len().saturating_add(bytes.len()) > MAX_SD_DOWNLOAD_BYTES {
                                return Ok(Err("SD file exceeds 8 MiB transfer limit".into()));
                            }
                            offset += bytes.len() as u64;
                            out.extend_from_slice(&bytes);
                            if file_size > 0 && offset >= file_size {
                                return Ok(Ok(SdDownloadResult {
                                    data: out,
                                    start_offset,
                                    file_size,
                                }));
                            }
                            got_chunk = true;
                            break;
                        }
                    } else if let Ok(v) = serde_json::from_str::<serde_json::Value>(trimmed) {
                        if v.get("t").and_then(|t| t.as_str()) == Some("sd_eof") {
                            let eof_sz = v
                                .get("sz")
                                .and_then(|s| s.as_u64())
                                .unwrap_or(file_size.max(offset));
                            if first_chunk {
                                start_offset = offset;
                            }
                            return Ok(Ok(SdDownloadResult {
                                data: out,
                                start_offset,
                                file_size: eof_sz,
                            }));
                        }
                        if v.get("t").and_then(|t| t.as_str()) == Some("sd_err") {
                            if let Ok(ack) = serde_json::from_value::<AckMsg>(v) {
                                if ack.t == "sd_err" && ack.seq == *seq && !ack.ok {
                                    return Ok(Err(ack.err.unwrap_or_else(|| "sd_err".into())));
                                }
                            }
                        } else {
                            on_other_line(trimmed);
                        }
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::TimedOut => continue,
                Err(e) if e.kind() == std::io::ErrorKind::InvalidData => continue,
                Err(e) => return Err(e.to_string()),
            }
        }

        if !got_chunk {
            return Ok(Err("sd_get chunk timeout".into()));
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn exec_sd_download(
    port: &mut Box<dyn SerialPort>,
    reader: &mut BufReader<Box<dyn SerialPort>>,
    filename: &str,
    initial_offset: u64,
    tail: Option<u32>,
    seq: &mut u16,
    status: &Arc<RwLock<DeviceStatus>>,
    on_screen_from_device: &tokio::sync::broadcast::Sender<u8>,
    reply: &oneshot::Sender<Result<SdDownloadResult, String>>,
    rx: &mut mpsc::Receiver<SerialCommand>,
    deferred_cmds: &mut VecDeque<SerialCommand>,
    last_tick_json: &mut Option<String>,
) -> Result<Result<SdDownloadResult, String>, String> {
    let mut last_interleave = Instant::now();
    exec_sd_download_io(
        port,
        reader,
        filename,
        initial_offset,
        tail,
        seq,
        |trimmed| {
            handle_inbound_scr(trimmed, status, on_screen_from_device);
        },
        || reply.is_closed(),
        |writer| {
            if last_interleave.elapsed() < Duration::from_millis(500) {
                return Ok(());
            }
            last_interleave = Instant::now();
            let mut latest_tick: Option<String> = None;
            loop {
                match rx.try_recv() {
                    Ok(SerialCommand::SendTick(json)) => latest_tick = Some(json),
                    Ok(cmd) => deferred_cmds.push_back(cmd),
                    Err(mpsc::error::TryRecvError::Empty) | Err(mpsc::error::TryRecvError::Disconnected) => {
                        break;
                    }
                }
            }
            if let Some(json) = latest_tick {
                writeln!(writer, "{json}")?;
                writer.flush()?;
                *last_tick_json = Some(json);
            }
            Ok(())
        },
    )
}

fn exec_sd_wipe(
    port: &mut Box<dyn SerialPort>,
    reader: &mut BufReader<Box<dyn SerialPort>>,
    seq: &mut u16,
    status: &Arc<RwLock<DeviceStatus>>,
    on_screen_from_device: &tokio::sync::broadcast::Sender<u8>,
) -> Result<Result<(), String>, String> {
    *seq = seq.wrapping_add(1);
    let req = frame_with_crc(&SdWipeMsg {
        t: "sd_wipe",
        seq: *seq,
    })
    .map_err(|e| e.to_string())?;
    writeln!(port, "{req}").map_err(|e| e.to_string())?;
    port.flush().map_err(|e| e.to_string())?;

    let deadline = Instant::now() + Duration::from_secs(15);
    let mut line = String::new();
    while Instant::now() < deadline {
        match read_line_bounded(reader, &mut line, MAX_SERIAL_LINE_BYTES) {
            Ok(0) => return Err("serial closed".into()),
            Ok(_) => {
                let trimmed = line.trim();
                if let Ok(ack) = serde_json::from_str::<AckMsg>(trimmed) {
                    if ack.t == "sd_wipe_ack" && ack.seq == *seq {
                        if ack.ok {
                            return Ok(Ok(()));
                        }
                        return Ok(Err(ack.err.unwrap_or_else(|| "sd_wipe_failed".into())));
                    }
                } else {
                    handle_inbound_scr(trimmed, status, on_screen_from_device);
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::TimedOut => continue,
            Err(e) if e.kind() == std::io::ErrorKind::InvalidData => continue,
            Err(e) => return Err(e.to_string()),
        }
    }
    Ok(Err("sd_wipe timeout".into()))
}

const UPLOAD_CHUNK_BYTES: usize = 1024;

fn await_ack(
    reader: &mut BufReader<Box<dyn SerialPort>>,
    expected_t: &str,
    expected_seq: u16,
    timeout: Duration,
    status: &Arc<RwLock<DeviceStatus>>,
    on_screen_from_device: &tokio::sync::broadcast::Sender<u8>,
) -> Result<Result<(), String>, String> {
    let deadline = Instant::now() + timeout;
    let mut line = String::new();
    while Instant::now() < deadline {
        match read_line_bounded(reader, &mut line, MAX_SERIAL_LINE_BYTES) {
            Ok(0) => return Err("serial closed".into()),
            Ok(_) => {
                let trimmed = line.trim();
                if let Ok(ack) = serde_json::from_str::<AckMsg>(trimmed) {
                    if ack.t == expected_t && ack.seq == expected_seq {
                        if ack.ok {
                            return Ok(Ok(()));
                        }
                        return Ok(Err(ack.err.unwrap_or_else(|| format!("{expected_t}_failed"))));
                    }
                } else {
                    handle_inbound_scr(trimmed, status, on_screen_from_device);
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::TimedOut => continue,
            Err(e) if e.kind() == std::io::ErrorKind::InvalidData => continue,
            Err(e) => return Err(e.to_string()),
        }
    }
    Ok(Err(format!("{expected_t} timeout")))
}

fn exec_bg_ls(
    port: &mut Box<dyn SerialPort>,
    reader: &mut BufReader<Box<dyn SerialPort>>,
    status: &Arc<RwLock<DeviceStatus>>,
    on_screen_from_device: &tokio::sync::broadcast::Sender<u8>,
) -> Result<Result<(bool, Vec<String>), String>, String> {
    let req = serde_json::to_string(&BgLsMsg { t: "bg_ls" }).map_err(|e| e.to_string())?;
    writeln!(port, "{req}").map_err(|e| e.to_string())?;
    port.flush().map_err(|e| e.to_string())?;

    let deadline = Instant::now() + Duration::from_secs(3);
    let mut line = String::new();
    while Instant::now() < deadline {
        match read_line_bounded(reader, &mut line, MAX_SERIAL_LINE_BYTES) {
            Ok(0) => return Err("serial closed".into()),
            Ok(_) => {
                let trimmed = line.trim();
                if let Ok(res) = serde_json::from_str::<BgLsRes>(trimmed) {
                    if res.t == "bg_ls_res" {
                        return Ok(Ok((res.sd, res.items)));
                    }
                } else {
                    handle_inbound_scr(trimmed, status, on_screen_from_device);
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::TimedOut => continue,
            Err(e) if e.kind() == std::io::ErrorKind::InvalidData => continue,
            Err(e) => return Err(e.to_string()),
        }
    }
    Ok(Err("bg_ls timeout".into()))
}

fn exec_bg_upload(
    port: &mut Box<dyn SerialPort>,
    reader: &mut BufReader<Box<dyn SerialPort>>,
    name: &str,
    bin: &[u8],
    seq: &mut u16,
    status: &Arc<RwLock<DeviceStatus>>,
    on_screen_from_device: &tokio::sync::broadcast::Sender<u8>,
) -> Result<Result<(), String>, String> {
    *seq = seq.wrapping_add(1);
    let start = frame_with_crc(&BgPutStartMsg {
        t: "bg_put_start",
        seq: *seq,
        name,
        size: bin.len(),
    })
    .map_err(|e| e.to_string())?;
    writeln!(port, "{start}").map_err(|e| e.to_string())?;
    port.flush().map_err(|e| e.to_string())?;
    match await_ack(reader, "bg_ack", *seq, Duration::from_secs(3), status, on_screen_from_device)? {
        Ok(()) => {}
        Err(e) => return Ok(Err(e)),
    }

    let mut off = 0usize;
    while off < bin.len() {
        let end = (off + UPLOAD_CHUNK_BYTES).min(bin.len());
        let b64 = base64::engine::general_purpose::STANDARD.encode(&bin[off..end]);
        *seq = seq.wrapping_add(1);
        let chunk = frame_with_crc(&BgPutChunkMsg {
            t: "bg_put_chunk",
            seq: *seq,
            off,
            d: &b64,
        })
        .map_err(|e| e.to_string())?;
        writeln!(port, "{chunk}").map_err(|e| e.to_string())?;
        port.flush().map_err(|e| e.to_string())?;
        match await_ack(reader, "bg_ack", *seq, Duration::from_secs(3), status, on_screen_from_device)? {
            Ok(()) => {}
            Err(e) => return Ok(Err(e)),
        }
        off = end;
    }

    *seq = seq.wrapping_add(1);
    let fin = frame_with_crc(&BgPutEndMsg {
        t: "bg_put_end",
        seq: *seq,
        name,
    })
    .map_err(|e| e.to_string())?;
    writeln!(port, "{fin}").map_err(|e| e.to_string())?;
    port.flush().map_err(|e| e.to_string())?;
    await_ack(reader, "bg_ack", *seq, Duration::from_secs(3), status, on_screen_from_device)
}

fn exec_bg_delete(
    port: &mut Box<dyn SerialPort>,
    reader: &mut BufReader<Box<dyn SerialPort>>,
    name: &str,
    seq: &mut u16,
    status: &Arc<RwLock<DeviceStatus>>,
    on_screen_from_device: &tokio::sync::broadcast::Sender<u8>,
) -> Result<Result<(), String>, String> {
    *seq = seq.wrapping_add(1);
    let req = frame_with_crc(&BgDelMsg {
        t: "bg_del",
        seq: *seq,
        name,
    })
    .map_err(|e| e.to_string())?;
    writeln!(port, "{req}").map_err(|e| e.to_string())?;
    port.flush().map_err(|e| e.to_string())?;
    await_ack(reader, "bg_ack", *seq, Duration::from_secs(3), status, on_screen_from_device)
}

fn exec_font_ls(
    port: &mut Box<dyn SerialPort>,
    reader: &mut BufReader<Box<dyn SerialPort>>,
    status: &Arc<RwLock<DeviceStatus>>,
    on_screen_from_device: &tokio::sync::broadcast::Sender<u8>,
) -> Result<Vec<String>, String> {
    let req = serde_json::to_string(&FontLsMsg { t: "font_ls" }).map_err(|e| e.to_string())?;
    writeln!(port, "{req}").map_err(|e| e.to_string())?;
    port.flush().map_err(|e| e.to_string())?;

    let deadline = Instant::now() + Duration::from_secs(3);
    let mut line = String::new();
    while Instant::now() < deadline {
        match read_line_bounded(reader, &mut line, MAX_SERIAL_LINE_BYTES) {
            Ok(0) => return Err("serial closed".into()),
            Ok(_) => {
                let trimmed = line.trim();
                if let Ok(res) = serde_json::from_str::<FontLsRes>(trimmed) {
                    if res.t == "font_ls_res" {
                        return Ok(res.ids);
                    }
                } else {
                    handle_inbound_scr(trimmed, status, on_screen_from_device);
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::TimedOut => continue,
            Err(e) if e.kind() == std::io::ErrorKind::InvalidData => continue,
            Err(e) => return Err(e.to_string()),
        }
    }
    Err("font_ls timeout".into())
}

#[allow(clippy::too_many_arguments)]
fn exec_font_upload(
    port: &mut Box<dyn SerialPort>,
    reader: &mut BufReader<Box<dyn SerialPort>>,
    id: &str,
    bin: &[u8],
    seq: &mut u16,
    status: &Arc<RwLock<DeviceStatus>>,
    on_screen_from_device: &tokio::sync::broadcast::Sender<u8>,
) -> Result<(), String> {
    *seq = seq.wrapping_add(1);
    let start = frame_with_crc(&FontPutStartMsg {
        t: "font_put_start",
        seq: *seq,
        id,
        size: bin.len(),
    })
    .map_err(|e| e.to_string())?;
    writeln!(port, "{start}").map_err(|e| e.to_string())?;
    port.flush().map_err(|e| e.to_string())?;
    await_ack(reader, "font_ack", *seq, Duration::from_secs(3), status, on_screen_from_device)??;

    let mut off = 0usize;
    while off < bin.len() {
        let end = (off + UPLOAD_CHUNK_BYTES).min(bin.len());
        let b64 = base64::engine::general_purpose::STANDARD.encode(&bin[off..end]);
        *seq = seq.wrapping_add(1);
        let chunk = frame_with_crc(&FontPutChunkMsg {
            t: "font_put_chunk",
            seq: *seq,
            off,
            d: &b64,
        })
        .map_err(|e| e.to_string())?;
        writeln!(port, "{chunk}").map_err(|e| e.to_string())?;
        port.flush().map_err(|e| e.to_string())?;
        await_ack(reader, "font_ack", *seq, Duration::from_secs(3), status, on_screen_from_device)??;
        off = end;
    }

    *seq = seq.wrapping_add(1);
    let fin = frame_with_crc(&FontPutEndMsg {
        t: "font_put_end",
        seq: *seq,
        id,
    })
    .map_err(|e| e.to_string())?;
    writeln!(port, "{fin}").map_err(|e| e.to_string())?;
    port.flush().map_err(|e| e.to_string())?;
    await_ack(reader, "font_ack", *seq, Duration::from_secs(3), status, on_screen_from_device)??;
    Ok(())
}

fn exec_font_prune(
    port: &mut Box<dyn SerialPort>,
    reader: &mut BufReader<Box<dyn SerialPort>>,
    keep: &[String],
    seq: &mut u16,
    status: &Arc<RwLock<DeviceStatus>>,
    on_screen_from_device: &tokio::sync::broadcast::Sender<u8>,
) -> Result<(), String> {
    *seq = seq.wrapping_add(1);
    let req = frame_with_crc(&FontPruneMsg {
        t: "font_prune",
        seq: *seq,
        keep,
    })
    .map_err(|e| e.to_string())?;
    writeln!(port, "{req}").map_err(|e| e.to_string())?;
    port.flush().map_err(|e| e.to_string())?;
    await_ack(reader, "font_ack", *seq, Duration::from_secs(3), status, on_screen_from_device)??;
    Ok(())
}

fn layout_font_ids(layout: &Layout) -> HashSet<String> {
    layout
        .widgets
        .iter()
        .filter_map(|w| w.font_bin.clone())
        .collect()
}

fn compute_flash_full_keep_list(active: &HashSet<String>, target: &Layout) -> Vec<String> {
    let mut keep = active.clone();
    keep.extend(layout_font_ids(target));
    keep.into_iter().collect()
}

fn strip_layout_font_bins(layout: &Layout) -> Layout {
    let mut out = layout.clone();
    for w in &mut out.widgets {
        w.font_bin = None;
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn sync_fonts_for_layout(
    port: &mut Box<dyn SerialPort>,
    reader: &mut BufReader<Box<dyn SerialPort>>,
    fonts: &FontCatalog,
    layout: &Layout,
    device_fonts: &mut HashSet<String>,
    active_device_fonts: &HashSet<String>,
    seq: &mut u16,
    status: &Arc<RwLock<DeviceStatus>>,
    on_screen_from_device: &tokio::sync::broadcast::Sender<u8>,
) -> Result<Layout, String> {
    let (resolved, needed) = fonts.prepare_layout(layout)?;
    for (id, bin) in needed {
        if device_fonts.contains(&id) {
            continue;
        }
        if let Err(e) = exec_font_upload(port, reader, &id, &bin, seq, status, on_screen_from_device) {
            warn!("font upload failed for {id}: {e}");
            if e == "flash_full" {
                let keep = compute_flash_full_keep_list(active_device_fonts, &resolved);
                if exec_font_prune(port, reader, &keep, seq, status, on_screen_from_device).is_ok() {
                    device_fonts.retain(|x| keep.contains(x));
                }
                exec_font_upload(port, reader, &id, &bin, seq, status, on_screen_from_device)?;
            } else {
                return Err(e);
            }
        }
        device_fonts.insert(id);
    }
    Ok(resolved)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn flash_full_keep_list_preserves_active_and_target_fonts_and_strip_clears() {
        let mut target = crate::protocol::default_v1_layout();
        target.widgets[0].font_bin = Some("f_new_1".into());
        target.widgets[1].font_bin = Some("f_shared".into());

        let active: HashSet<String> = ["f_open_old".into(), "f_shared".into()].into_iter().collect();
        let keep: HashSet<String> = compute_flash_full_keep_list(&active, &target)
            .into_iter()
            .collect();
        assert_eq!(keep.len(), 3);
        assert!(keep.contains("f_open_old"));
        assert!(keep.contains("f_shared"));
        assert!(keep.contains("f_new_1"));

        let stripped = strip_layout_font_bins(&target);
        assert!(stripped.widgets.iter().all(|w| w.font_bin.is_none()));
    }

    #[test]
    fn read_line_bounded_enforces_cap() {
        let mut ok_reader = Cursor::new(b"hello\nworld\n".to_vec());
        let mut buf = String::new();
        assert_eq!(read_line_bounded(&mut ok_reader, &mut buf, 16).unwrap(), 6);
        assert_eq!(buf, "hello\n");

        let mut big_reader = Cursor::new(vec![b'a'; 100]);
        let err = read_line_bounded(&mut big_reader, &mut buf, 32).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);
    }

    #[test]
    fn exec_sd_download_rejects_zero_byte_chunk() {
        let mut writer = Vec::new();
        let mut reader = Cursor::new(
            br#"{"t":"sd_chunk","seq":2,"off":0,"d":"","crc":0}
"#
            .to_vec(),
        );
        let mut seq = 1u16;
        let res = exec_sd_download_io(
            &mut writer,
            &mut reader,
            "events.log",
            0,
            None,
            &mut seq,
            |_| {},
            || false,
            |_| Ok(()),
        )
        .expect("io ok");
        assert_eq!(res.unwrap_err(), "empty sd_chunk");
    }

    #[test]
    fn exec_sd_download_happy_path_and_scr_forwarding() {
        let payload = b"ok\n";
        let b64 = base64::engine::general_purpose::STANDARD.encode(payload);
        let crc = crc8_maxim(payload);
        let stream = format!(
            "{{\"t\":\"scr\",\"id\":2}}\n{{\"t\":\"sd_chunk\",\"seq\":2,\"off\":0,\"d\":\"{b64}\",\"crc\":{crc}}}\n{{\"t\":\"sd_eof\",\"f\":\"events.log\"}}\n"
        );
        let mut writer = Vec::new();
        let mut reader = Cursor::new(stream.into_bytes());
        let mut seq = 1u16;
        let mut seen = Vec::new();
        let res = exec_sd_download_io(
            &mut writer,
            &mut reader,
            "events.log",
            0,
            None,
            &mut seq,
            |line| {
                seen.push(line.to_string());
            },
            || false,
            |_| Ok(()),
        )
        .expect("io ok")
        .expect("proto ok");
        assert_eq!(res.data, payload);
        assert_eq!(res.start_offset, 0);
        assert_eq!(res.file_size, payload.len() as u64);
        assert_eq!(seen.len(), 1);
    }

    #[test]
    fn exec_sd_download_tail_completes_on_sz_and_supports_cancel_and_ticks() {
        let payload = b"tail_row\n";
        let b64 = base64::engine::general_purpose::STANDARD.encode(payload);
        let crc = crc8_maxim(payload);
        let stream = format!(
            "{{\"t\":\"sd_chunk\",\"seq\":2,\"off\":120,\"sz\":129,\"d\":\"{b64}\",\"crc\":{crc}}}\n"
        );
        let mut writer = Vec::new();
        let mut reader = Cursor::new(stream.into_bytes());
        let mut seq = 1u16;
        let mut tick_calls = 0usize;
        let res = exec_sd_download_io(
            &mut writer,
            &mut reader,
            "log_000001.csv",
            0,
            Some(64),
            &mut seq,
            |_| {},
            || false,
            |w| {
                tick_calls += 1;
                writeln!(w, "{{\"t\":\"tick\"}}")
            },
        )
        .expect("io ok")
        .expect("proto ok");
        assert_eq!(tick_calls, 1);
        assert_eq!(res.data, payload);
        assert_eq!(res.start_offset, 120);
        assert_eq!(res.file_size, 129);
        let written = String::from_utf8(writer).unwrap();
        assert!(written.contains("\"tail\":64"));
        assert!(written.contains("{\"t\":\"tick\"}"));

        // Cancelled before sending sd_get
        let mut writer2 = Vec::new();
        let mut reader2 = Cursor::new(Vec::<u8>::new());
        let mut seq2 = 1u16;
        let cancelled = exec_sd_download_io(
            &mut writer2,
            &mut reader2,
            "events.log",
            0,
            None,
            &mut seq2,
            |_| {},
            || true,
            |_| Ok(()),
        )
        .expect("io ok");
        assert_eq!(cancelled.unwrap_err(), "download cancelled");
        assert!(writer2.is_empty());
    }
}
