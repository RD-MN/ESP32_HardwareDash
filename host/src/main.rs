#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod assets;
mod config;
mod protocol;
mod sensor;
mod serial;
mod tray;
mod web;

use crate::config::{load_config, resolve_config_path, AppConfig};
use crate::protocol::TickMsg;
use crate::sensor::lhm_sidecar::LhmSidecarProvider;
use crate::sensor::network::NetworkTracker;
use crate::sensor::rtss::read_rtss_fps;
use crate::sensor::{PollMode, SensorSnapshot};
use crate::serial::{spawn_serial_worker, DeviceStatus, SerialCommand};
use crate::web::{build_router, AppState, WsEvent};
use chrono::Local;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::{broadcast, mpsc, RwLock};
use tracing::{error, info, warn};
use tracing_subscriber::EnvFilter;

fn format_slot(val: f64, fmt: &str) -> String {
    if fmt.contains("{}") {
        fmt.replace("{}", &format!("{}", val.round() as i64))
    } else {
        fmt.to_string()
    }
}

fn insert_s1_key(
    cfg: &AppConfig,
    snap: &SensorSnapshot,
    s1: &mut HashMap<String, serde_json::Value>,
    key: &str,
) {
    if key.is_empty() || s1.contains_key(key) {
        return;
    }
    if let Some(mapping) = cfg.slot_mappings.get(key) {
        if mapping.source == "STATIC_TEXT" {
            s1.insert(key.to_string(), serde_json::json!(mapping.format));
        } else {
            let v = snap.values.get(&mapping.source).copied().unwrap_or(0.0);
            s1.insert(
                key.to_string(),
                serde_json::json!(format_slot(v, &mapping.format).replace('|', "")),
            );
        }
    } else if let Some(v) = snap.values.get(key) {
        s1.insert(key.to_string(), serde_json::json!(v));
    }
}

fn build_s1_payload(
    cfg: &AppConfig,
    preview: Option<&crate::protocol::Layout>,
    snap: &SensorSnapshot,
) -> HashMap<String, serde_json::Value> {
    let mut s1 = HashMap::new();
    for w in &cfg.layout.widgets {
        if let Some(key) = w.sensor.as_deref() {
            insert_s1_key(cfg, snap, &mut s1, key);
        }
    }
    if let Some(p) = preview {
        for w in &p.widgets {
            if let Some(key) = w.sensor.as_deref() {
                insert_s1_key(cfg, snap, &mut s1, key);
            }
        }
    }
    s1
}

fn build_s2_payload(cfg: &AppConfig, snap: &SensorSnapshot) -> Vec<[String; 2]> {
    cfg.pinned_sensors
        .iter()
        .take(crate::protocol::MAX_S2_ROWS)
        .map(|p| {
            let val = snap.values.get(&p.key).copied().unwrap_or(0.0);
            let txt = if val.fract().abs() < 0.05 {
                format!("{} {}", val.round() as i64, p.unit).trim().to_string()
            } else {
                format!("{:.1} {}", val, p.unit).trim().to_string()
            };
            [p.label.clone(), txt]
        })
        .collect()
}

fn is_core_sensor_key(key: &str) -> bool {
    matches!(
        key,
        "cpu_percent"
            | "cpu_temp"
            | "cpu_watt"
            | "gpu_percent"
            | "gpu_temp"
            | "gpu_watt"
            | "fps"
            | "ram_used"
            | "vram_used"
            | "gpu_clock"
            | "cpu_rpm"
            | "gpu_rpm"
            | "case_rpm"
            | "slot1"
            | "slot2"
            | "slot3"
            | "slot4"
            | "slot5"
            | "slot6"
    ) || key.starts_with("total_memory_")
        || key.starts_with("ethernet_")
        || key.starts_with("wi-fi_")
}

fn required_extra_hw(cfg: &AppConfig, preview: Option<&crate::protocol::Layout>) -> Vec<String> {
    let mut extra = vec!["Motherboard".to_string()];
    let mut needs_extra = cfg.pinned_sensors.iter().any(|p| {
        p.key.contains("nvme")
            || p.key.contains("ssd")
            || p.key.contains("hdd")
            || p.key.contains("disk")
    });
    if !needs_extra {
        let preview_widgets = preview.map(|l| l.widgets.as_slice()).unwrap_or(&[]);
        needs_extra = cfg
            .layout
            .widgets
            .iter()
            .chain(preview_widgets.iter())
            .filter_map(|w| w.sensor.as_deref())
            .filter(|k| !k.is_empty())
            .any(|k| !is_core_sensor_key(k));
    }
    if needs_extra {
        extra.push("Storage".to_string());
        extra.push("Controller".to_string());
    }
    extra
}

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env().add_directive("info".parse().unwrap()))
        .init();

    let headless = std::env::args().any(|a| a == "--headless");
    let cfg_path = resolve_config_path();
    let mut cfg_val = load_config(&cfg_path);
    let _instance_lock = if !headless {
        match tray::try_acquire_instance_lock() {
            Some(lock) => Some(lock),
            None => {
                tray::open_dashboard_in_browser(cfg_val.port);
                return;
            }
        }
    } else {
        None
    };
    tray::reconcile_startup_task(&cfg_path, &mut cfg_val);
    let allow_lan = cfg_val.lan_enabled
        && cfg_val
            .lan_pin
            .as_deref()
            .is_some_and(crate::config::is_valid_lan_pin);
    if cfg_val.lan_enabled && !allow_lan {
        error!("refusing to bind 0.0.0.0 without a valid 4-8 digit lan_pin; binding 127.0.0.1");
    }
    let bind_ip = if allow_lan {
        [0, 0, 0, 0]
    } else {
        [127, 0, 0, 1]
    };
    let port = cfg_val.port;

    let shared_cfg = Arc::new(RwLock::new(cfg_val));
    let shared_status = Arc::new(RwLock::new(DeviceStatus::default()));
    let shutdown = Arc::new(AtomicBool::new(false));
    let (serial_tx, serial_rx) = mpsc::channel::<SerialCommand>(32);
    let (ws_tx, _) = broadcast::channel::<WsEvent>(64);
    let (scr_tx, mut scr_rx) = broadcast::channel::<u8>(16);
    let (shutdown_tx, _) = tokio::sync::watch::channel(false);

    let font_catalog = Arc::new(crate::assets::fonts::FontCatalog::scan_system());
    let state = Arc::new(AppState {
        config_path: cfg_path.clone(),
        config: shared_cfg.clone(),
        preview_layout: RwLock::new(None),
        config_write_lock: tokio::sync::Mutex::new(()),
        fonts: font_catalog.clone(),
        sensor_tree: RwLock::new(Vec::new()),
        nics_available: RwLock::new(Vec::new()),
        device_status: shared_status.clone(),
        serial_tx: serial_tx.clone(),
        ws_tx: ws_tx.clone(),
        all_sensors_subs: AtomicUsize::new(0),
        pin_failures: std::sync::Mutex::new(HashMap::new()),
        shutdown_tx: shutdown_tx.clone(),
    });

    let serial_handle = spawn_serial_worker(
        shared_cfg.clone(),
        shared_status.clone(),
        font_catalog,
        serial_rx,
        scr_tx,
        ws_tx.clone(),
        shutdown.clone(),
    );

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("build tokio runtime");

    let shutdown_rt = shutdown.clone();
    let state_rt = state.clone();
    let server_handle = std::thread::spawn(move || {
        rt.block_on(async move {
            // Forward device-initiated screen switches to WebSocket mirror
            {
                let st = state_rt.clone();
                tokio::spawn(async move {
                    while let Ok(id) = scr_rx.recv().await {
                        let _ = st.ws_tx.send(WsEvent::Screen { id });
                    }
                });
            }

            // Two-tier telemetry polling loop
            {
                let st = state_rt.clone();
                let sd_poll = shutdown_rt.clone();
                tokio::spawn(async move {
                    let mut provider = LhmSidecarProvider::new();
                    let mut net_tracker = NetworkTracker::default();
                    while !sd_poll.load(Ordering::Relaxed) {
                        let preview_snap = st.preview_layout.read().await.clone();
                        let (poll_ms, extra_hw) = {
                            let cfg = st.config.read().await;
                            (cfg.poll_ms, required_extra_hw(&cfg, preview_snap.as_ref()))
                        };
                        let active_scr = st.device_status.read().await.active_screen;
                        let ws_subs = st.all_sensors_subs.load(Ordering::Relaxed);
                        let poll_mode = if ws_subs > 0 {
                            PollMode::FullTree
                        } else if active_scr == 1 {
                            PollMode::AllValues
                        } else {
                            PollMode::Fast
                        };

                        match provider.poll(poll_mode, &extra_hw).await {
                            Ok(mut snap) => {
                                if snap.derived.fps == 0 {
                                    if let Some(rtss_fps) = read_rtss_fps() {
                                        snap.derived.fps = rtss_fps;
                                        snap.values.insert("fps".into(), rtss_fps as f64);
                                    }
                                }

                                let (s1, s2, s3) = {
                                    let cfg = st.config.read().await;
                                    (
                                        build_s1_payload(&cfg, preview_snap.as_ref(), &snap),
                                        build_s2_payload(&cfg, &snap),
                                        net_tracker.select(&snap.nics, &cfg.nic_mode, &cfg.net_unit),
                                    )
                                };
                                let nic_names = NetworkTracker::physical_nic_names(&snap.nics);
                                let sd_row = [
                                    serde_json::json!(snap.derived.cpu_percent),
                                    serde_json::json!(snap.derived.cpu_temp),
                                    serde_json::json!(snap.derived.cpu_watt),
                                    serde_json::json!(snap.derived.gpu_percent),
                                    serde_json::json!(snap.derived.gpu_temp),
                                    serde_json::json!(snap.derived.gpu_watt),
                                    serde_json::json!(snap.derived.fps),
                                    serde_json::json!(snap.derived.ram_used),
                                    serde_json::json!(snap.derived.vram_used),
                                    serde_json::json!(s3.down),
                                    serde_json::json!(s3.up),
                                ];

                                let ts = SystemTime::now()
                                    .duration_since(UNIX_EPOCH)
                                    .map(|d| d.as_secs())
                                    .unwrap_or(0);
                                let tz = Local::now().offset().local_minus_utc();

                                let tick = TickMsg {
                                    t: "tick",
                                    ts,
                                    tz,
                                    s1: &s1,
                                    s2: if active_scr == 1 { &s2 } else { &[] },
                                    s3: &s3,
                                    sd: sd_row,
                                };
                                if let Ok(line) = serde_json::to_string(&tick) {
                                    let _ = st.serial_tx.try_send(SerialCommand::SendTick(line));
                                }

                                if st.ws_tx.receiver_count() > 0 {
                                    let _ = st.ws_tx.send(WsEvent::Telemetry {
                                        values: snap.values,
                                        s1,
                                        s2,
                                        s3,
                                        scr: active_scr,
                                    });
                                }

                                if *st.nics_available.read().await != nic_names {
                                    *st.nics_available.write().await = nic_names;
                                }
                                if !snap.tree.is_empty() {
                                    *st.sensor_tree.write().await = snap.tree;
                                }
                            }
                            Err(e) => {
                                warn!("sensor poll error: {e}");
                            }
                        }

                        tokio::time::sleep(Duration::from_millis(poll_ms.max(250))).await;
                    }
                });
            }

            let addr = SocketAddr::from((bind_ip, port));
            let app = build_router(state_rt).into_make_service_with_connect_info::<SocketAddr>();
            info!("listening on http://{addr}");
            let listener = match tokio::net::TcpListener::bind(addr).await {
                Ok(l) => l,
                Err(e) => {
                    error!("failed to bind web listener on {addr}: {e}");
                    shutdown_rt.store(true, Ordering::Relaxed);
                    return;
                }
            };

            let shutdown_tx_rt = shutdown_tx.clone();
            let sd_flag = shutdown_rt.clone();
            if let Err(e) = axum::serve(listener, app)
                .with_graceful_shutdown(async move {
                    let ctrl_c = tokio::signal::ctrl_c();
                    tokio::pin!(ctrl_c);
                    loop {
                        tokio::select! {
                            _ = &mut ctrl_c => {
                                sd_flag.store(true, Ordering::Relaxed);
                                break;
                            }
                            _ = tokio::time::sleep(Duration::from_millis(150)) => {
                                if sd_flag.load(Ordering::Relaxed) {
                                    break;
                                }
                            }
                        }
                    }
                    let _ = shutdown_tx_rt.send(true);
                    info!("shutting down");
                })
                .await
            {
                error!("axum serve error: {e}");
                shutdown_rt.store(true, Ordering::Relaxed);
                let _ = shutdown_tx.send(true);
            }
        });
    });

    if headless {
        let _ = server_handle.join();
    } else {
        tray::run_tray_loop(cfg_path, shared_cfg, shared_status, shutdown.clone());
        let _ = server_handle.join();
    }
    shutdown.store(true, Ordering::Relaxed);
    let _ = serial_handle.join();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{default_v1_layout, Widget};

    #[test]
    fn preview_layout_sensors_included_in_s1_and_extra_hw() {
        let cfg = AppConfig::default();
        let mut preview = default_v1_layout();
        preview.widgets.push(Widget {
            id: "w_nvme_test".into(),
            widget_type: "label".into(),
            x: 0,
            y: 0,
            w: 60,
            h: 20,
            sensor: Some("samsung_ssd_980_pro_temperature".into()),
            text: None,
            fmt: Some("{:.1}°C".into()),
            font: Some(14),
            font_family: None,
            bold: None,
            italic: None,
            font_bin: None,
            align: None,
            color: None,
            track: None,
            min: None,
            max: None,
            width: None,
            vertical: None,
            opa: None,
            border: None,
            radius: None,
            thresholds: Vec::new(),
        });

        let extra = required_extra_hw(&cfg, Some(&preview));
        assert!(extra.contains(&"Storage".to_string()));
        assert!(extra.contains(&"Controller".to_string()));

        let mut snap = SensorSnapshot::default();
        snap.values
            .insert("samsung_ssd_980_pro_temperature".into(), 43.5);
        let s1 = build_s1_payload(&cfg, Some(&preview), &snap);
        assert_eq!(
            s1.get("samsung_ssd_980_pro_temperature"),
            Some(&serde_json::json!(43.5))
        );
    }
}
