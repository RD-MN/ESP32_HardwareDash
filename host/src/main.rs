#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod assets;
mod config;
mod protocol;
mod sensor;
mod serial;
mod tray;
mod web;

use crate::config::{load_config, resolve_config_path, AppConfig};
use crate::protocol::{Screen3Data, TickMsg};
use crate::sensor::lhm_sidecar::LhmSidecarProvider;
use crate::sensor::network::NetworkTracker;
use crate::sensor::rtss::read_rtss_fps;
use crate::sensor::{SensorProvider, SensorSnapshot};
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

fn build_s1_payload(cfg: &AppConfig, snap: &SensorSnapshot) -> HashMap<String, serde_json::Value> {
    let mut s1 = HashMap::new();
    for w in &cfg.layout.widgets {
        let Some(key) = w.sensor.as_deref().filter(|s| !s.is_empty()) else {
            continue;
        };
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

fn required_extra_hw(cfg: &AppConfig) -> Vec<String> {
    let mut extra = vec!["Memory".to_string(), "Motherboard".to_string()];
    let uses_storage = cfg.pinned_sensors.iter().any(|p| {
        p.key.contains("nvme")
            || p.key.contains("ssd")
            || p.key.contains("hdd")
            || p.key.contains("disk")
    });
    if uses_storage {
        extra.push("Storage".to_string());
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
        config_write_lock: tokio::sync::Mutex::new(()),
        fonts: font_catalog.clone(),
        snapshot: RwLock::new(SensorSnapshot::default()),
        latest_s1: RwLock::new(HashMap::new()),
        latest_s2: RwLock::new(Vec::new()),
        latest_s3: RwLock::new(Screen3Data {
            nic: "NIC".into(),
            down: 0,
            up: 0,
            down_pk: 0,
            up_pk: 0,
            unit: "Mbps".into(),
        }),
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
                        let cfg_snap = st.config.read().await.clone();
                        let active_scr = st.device_status.read().await.active_screen;
                        let ws_subs = st.all_sensors_subs.load(Ordering::Relaxed);
                        let need_full_tree = ws_subs > 0 || active_scr == 1;
                        let extra_hw = required_extra_hw(&cfg_snap);

                        match provider.poll(need_full_tree, &extra_hw).await {
                            Ok(mut snap) => {
                                if snap.derived.fps == 0 {
                                    if let Some(rtss_fps) = read_rtss_fps() {
                                        snap.derived.fps = rtss_fps;
                                        snap.values.insert("fps".into(), rtss_fps as f64);
                                    }
                                }

                                let s1 = build_s1_payload(&cfg_snap, &snap);
                                let s2 = build_s2_payload(&cfg_snap, &snap);
                                let s3 = net_tracker.select(&snap.nics, &cfg_snap.nic_mode, &cfg_snap.net_unit);
                                let nic_names = NetworkTracker::physical_nic_names(&snap.nics);
                                let sd_row = vec![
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
                                    s1: s1.clone(),
                                    s2: if active_scr == 1 { s2.clone() } else { Vec::new() },
                                    s3: s3.clone(),
                                    sd: sd_row,
                                };
                                if let Ok(line) = serde_json::to_string(&tick) {
                                    let _ = st.serial_tx.try_send(SerialCommand::SendTick(line));
                                }

                                let _ = st.ws_tx.send(WsEvent::Telemetry {
                                    values: snap.values.clone(),
                                    s1: s1.clone(),
                                    s2: s2.clone(),
                                    s3: s3.clone(),
                                    scr: active_scr,
                                });

                                *st.nics_available.write().await = nic_names;
                                *st.latest_s1.write().await = s1;
                                *st.latest_s2.write().await = s2;
                                *st.latest_s3.write().await = s3;
                                if !snap.tree.is_empty() {
                                    st.snapshot.write().await.tree = snap.tree.clone();
                                }
                                st.snapshot.write().await.derived = snap.derived;
                                st.snapshot.write().await.values = snap.values;
                                st.snapshot.write().await.nics = snap.nics;
                            }
                            Err(e) => {
                                warn!("sensor poll error: {e}");
                            }
                        }

                        tokio::time::sleep(Duration::from_millis(cfg_snap.poll_ms.max(250))).await;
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
