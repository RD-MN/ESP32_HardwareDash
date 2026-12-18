use crate::config::{save_config, AppConfig};
use crate::protocol::{
    default_v1_layout, validate_layout, CfgSetMsg, Layout, Screen3Data,
};
use crate::sensor::{HardwareNode, SensorSnapshot};
use crate::serial::{list_available_ports, DeviceStatus, PortInfo, SerialCommand};
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{ConnectInfo, Path, Request, State};
use axum::http::{header, HeaderValue, StatusCode, Uri};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use rust_embed::RustEmbed;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use tokio::sync::{broadcast, mpsc, oneshot, RwLock};

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum WsEvent {
    Telemetry {
        values: HashMap<String, f64>,
        s1: HashMap<String, serde_json::Value>,
        s2: Vec<[String; 2]>,
        s3: Screen3Data,
        scr: u8,
    },
    Status(DeviceStatus),
    Screen {
        id: u8,
    },
}

pub struct AppState {
    pub config_path: PathBuf,
    pub config: Arc<RwLock<AppConfig>>,
    pub snapshot: RwLock<SensorSnapshot>,
    pub latest_s1: RwLock<HashMap<String, serde_json::Value>>,
    pub latest_s2: RwLock<Vec<[String; 2]>>,
    pub latest_s3: RwLock<Screen3Data>,
    pub nics_available: RwLock<Vec<String>>,
    pub device_status: Arc<RwLock<DeviceStatus>>,
    pub serial_tx: mpsc::Sender<SerialCommand>,
    pub ws_tx: broadcast::Sender<WsEvent>,
    pub all_sensors_subs: AtomicUsize,
}

#[derive(RustEmbed)]
#[folder = "../web/dist"]
struct WebAssets;

pub fn build_router(state: Arc<AppState>) -> Router {
    let protected = Router::new()
        .route("/api/status", get(get_status))
        .route("/api/config", get(get_config).put(put_config))
        .route("/api/layout", get(get_layout).put(put_layout))
        .route("/api/layout/reset", post(post_layout_reset))
        .route("/api/screen", post(post_screen))
        .route("/api/sensors", get(get_sensors))
        .route("/api/sd/logs", get(get_sd_logs))
        .route("/api/sd/logs/{name}", get(get_sd_log_file))
        .route("/api/sd/wipe", post(post_sd_wipe))
        .route("/ws", get(ws_handler))
        .layer(middleware::from_fn_with_state(state.clone(), pin_auth_middleware))
        .with_state(state);

    protected.fallback(serve_static)
}

async fn serve_static(uri: Uri) -> Response {
    let raw_path = uri.path().trim_start_matches('/');
    let path = if raw_path.is_empty() { "index.html" } else { raw_path };
    let file = WebAssets::get(path).or_else(|| WebAssets::get("index.html"));
    match file {
        Some(content) => {
            let mime = mime_guess::from_path(if WebAssets::get(path).is_some() { path } else { "index.html" })
                .first_or_octet_stream();
            (
                [(header::CONTENT_TYPE, mime.as_ref().to_string())],
                content.data,
            )
                .into_response()
        }
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

fn ct_eq(a: &str, b: &str) -> bool {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    if ab.len() != bb.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in ab.iter().zip(bb.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub fn validate_app_config(cfg: &AppConfig) -> Result<(), String> {
    validate_layout(&cfg.layout)?;
    if cfg.port == 0 {
        return Err("port must be non-zero".into());
    }
    if !matches!(cfg.baud_rate, 115_200 | 460_800) {
        return Err(format!("unsupported baud_rate {}", cfg.baud_rate));
    }
    if !(250..=60_000).contains(&cfg.poll_ms) {
        return Err("poll_ms must be between 250 and 60000".into());
    }
    if cfg.bri > 100 || cfg.dim_bri > 100 {
        return Err("brightness percentages must be <= 100".into());
    }
    if let Some(pin) = cfg.lan_pin.as_deref().filter(|p| !p.is_empty()) {
        if !(4..=8).contains(&pin.len()) || !pin.chars().all(|c| c.is_ascii_digit()) {
            return Err("lan_pin must be 4-8 digits".into());
        }
    }
    Ok(())
}

pub fn content_type_for_sd_file(name: &str) -> &'static str {
    if name.ends_with(".log") {
        "text/plain; charset=utf-8"
    } else {
        "text/csv; charset=utf-8"
    }
}

pub async fn pin_auth_middleware(
    State(state): State<Arc<AppState>>,
    req: Request,
    next: Next,
) -> Response {
    let (lan_enabled, lan_pin) = {
        let c = state.config.read().await;
        (c.lan_enabled, c.lan_pin.clone())
    };

    if lan_enabled {
        if let Some(expected_pin) = lan_pin.filter(|p| !p.is_empty()) {
            // Fail closed if peer address is missing
            let is_loopback = req
                .extensions()
                .get::<ConnectInfo<SocketAddr>>()
                .map(|ci| ci.0.ip().is_loopback())
                .unwrap_or(false);

            if !is_loopback {
                let header_pin = req
                    .headers()
                    .get("x-pin")
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("");
                let query_pin = req
                    .uri()
                    .query()
                    .and_then(|q| {
                        q.split('&')
                            .filter_map(|kv| kv.split_once('='))
                            .find(|(k, _)| *k == "pin")
                            .map(|(_, v)| v)
                    })
                    .unwrap_or("");

                if !ct_eq(header_pin, &expected_pin) && !ct_eq(query_pin, &expected_pin) {
                    return (StatusCode::UNAUTHORIZED, "Invalid or missing LAN PIN").into_response();
                }
            }
        }
    }

    next.run(req).await
}

#[derive(Serialize)]
struct StatusResponse {
    device: DeviceStatus,
    ports: Vec<PortInfo>,
    nics: Vec<String>,
}

async fn get_status(State(state): State<Arc<AppState>>) -> Json<StatusResponse> {
    let device = state.device_status.read().await.clone();
    let nics = state.nics_available.read().await.clone();
    Json(StatusResponse {
        device,
        ports: list_available_ports(),
        nics,
    })
}

async fn get_config(State(state): State<Arc<AppState>>) -> Json<AppConfig> {
    Json(state.config.read().await.clone())
}

async fn put_config(
    State(state): State<Arc<AppState>>,
    Json(mut new_cfg): Json<AppConfig>,
) -> Result<Json<AppConfig>, (StatusCode, String)> {
    if let Err(e) = validate_app_config(&new_cfg) {
        return Err((StatusCode::BAD_REQUEST, e));
    }
    let (reconnect_serial, startup_changed) = {
        let cur = state.config.read().await;
        (
            cur.com_port != new_cfg.com_port || cur.baud_rate != new_cfg.baud_rate,
            cur.run_on_startup != new_cfg.run_on_startup,
        )
    };
    if startup_changed {
        if let Err(e) = crate::tray::set_run_on_startup(new_cfg.run_on_startup) {
            return Err((StatusCode::INTERNAL_SERVER_ERROR, format!("autostart failed: {e}")));
        }
    }
    if new_cfg.pinned_sensors.len() > crate::protocol::MAX_S2_ROWS {
        new_cfg.pinned_sensors.truncate(crate::protocol::MAX_S2_ROWS);
    }

    save_config(&state.config_path, &new_cfg)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    let fw_cfg = CfgSetMsg {
        t: "cfg_set",
        seq: 0,
        dim_sec: new_cfg.dim_sec,
        off_sec: new_cfg.off_sec,
        bri: new_cfg.bri,
        dim_bri: new_cfg.dim_bri,
        sd_sec: new_cfg.sd_sec,
    };
    *state.config.write().await = new_cfg.clone();
    let _ = state.serial_tx.send(SerialCommand::PushConfig(fw_cfg)).await;
    if reconnect_serial {
        let _ = state.serial_tx.send(SerialCommand::Reconnect).await;
    }

    Ok(Json(new_cfg))
}

async fn get_layout(State(state): State<Arc<AppState>>) -> Json<Layout> {
    Json(state.config.read().await.layout.clone())
}

async fn put_layout(
    State(state): State<Arc<AppState>>,
    Json(layout): Json<Layout>,
) -> Result<Json<Layout>, (StatusCode, String)> {
    validate_layout(&layout).map_err(|e| (StatusCode::BAD_REQUEST, e))?;
    {
        let mut cfg = state.config.write().await;
        cfg.layout = layout.clone();
        save_config(&state.config_path, &cfg)
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    }
    let _ = state
        .serial_tx
        .send(SerialCommand::PushLayout(layout.clone()))
        .await;
    Ok(Json(layout))
}

async fn post_layout_reset(
    State(state): State<Arc<AppState>>,
) -> Result<Json<Layout>, (StatusCode, String)> {
    let def = default_v1_layout();
    {
        let mut cfg = state.config.write().await;
        cfg.layout = def.clone();
        save_config(&state.config_path, &cfg)
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    }
    let _ = state.serial_tx.send(SerialCommand::ResetLayout).await;
    Ok(Json(def))
}

#[derive(Deserialize)]
struct ScreenReq {
    id: u8,
}

async fn post_screen(
    State(state): State<Arc<AppState>>,
    Json(req): Json<ScreenReq>,
) -> Result<StatusCode, StatusCode> {
    if req.id >= 3 {
        return Err(StatusCode::BAD_REQUEST);
    }
    state.device_status.write().await.active_screen = req.id;
    let _ = state.serial_tx.send(SerialCommand::SwitchScreen(req.id)).await;
    let _ = state.ws_tx.send(WsEvent::Screen { id: req.id });
    Ok(StatusCode::NO_CONTENT)
}

async fn get_sensors(State(state): State<Arc<AppState>>) -> Json<Vec<HardwareNode>> {
    Json(state.snapshot.read().await.tree.clone())
}

async fn get_sd_logs(
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<crate::protocol::SdFileEntry>>, (StatusCode, String)> {
    let (tx, rx) = oneshot::channel();
    state
        .serial_tx
        .send(SerialCommand::ListSdLogs(tx))
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    match rx.await {
        Ok(Ok(files)) => Ok(Json(files)),
        Ok(Err(e)) => Err((StatusCode::BAD_GATEWAY, e)),
        Err(e) => Err((StatusCode::INTERNAL_SERVER_ERROR, e.to_string())),
    }
}

pub fn is_safe_sd_filename(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 40
        && !name.contains("..")
        && !name.contains('/')
        && !name.contains('\\')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.' || c == '-')
}

async fn get_sd_log_file(
    State(state): State<Arc<AppState>>,
    Path(name): Path<String>,
) -> Result<Response, (StatusCode, String)> {
    if !is_safe_sd_filename(&name) {
        return Err((StatusCode::BAD_REQUEST, "invalid filename".into()));
    }
    let (tx, rx) = oneshot::channel();
    state
        .serial_tx
        .send(SerialCommand::DownloadSdLog {
            filename: name.clone(),
            reply: tx,
        })
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    let data = match rx.await {
        Ok(Ok(d)) => d,
        Ok(Err(e)) => return Err((StatusCode::BAD_GATEWAY, e)),
        Err(e) => return Err((StatusCode::INTERNAL_SERVER_ERROR, e.to_string())),
    };

    let disp = format!("attachment; filename=\"{name}\"");
    let mut resp = data.into_response();
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static(content_type_for_sd_file(&name)),
    );
    resp.headers_mut().insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    if let Ok(hv) = HeaderValue::from_str(&disp) {
        resp.headers_mut().insert(header::CONTENT_DISPOSITION, hv);
    }
    Ok(resp)
}

async fn post_sd_wipe(
    State(state): State<Arc<AppState>>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let (tx, rx) = oneshot::channel();
    state
        .serial_tx
        .send(SerialCommand::WipeSd(tx))
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    match rx.await {
        Ok(Ok(())) => Ok(Json(serde_json::json!({ "ok": true }))),
        Ok(Err(e)) => Err((StatusCode::BAD_GATEWAY, e)),
        Err(e) => Err((StatusCode::INTERNAL_SERVER_ERROR, e.to_string())),
    }
}

#[derive(Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
enum WsInbound {
    SubAll { en: bool },
    Scr { id: u8 },
    LayoutPreview { layout: Layout },
}

async fn ws_handler(
    ws: WebSocketUpgrade,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_ws(socket, state))
}

async fn handle_ws(mut socket: WebSocket, state: Arc<AppState>) {
    let mut rx = state.ws_tx.subscribe();
    let mut sub_all = false;

    // Send initial status + telemetry snapshot immediately
    let init_status = WsEvent::Status(state.device_status.read().await.clone());
    if let Ok(txt) = serde_json::to_string(&init_status) {
        let _ = socket.send(Message::Text(txt.into())).await;
    }

    loop {
        tokio::select! {
            evt = rx.recv() => {
                match evt {
                    Ok(ev) => {
                        if let Ok(txt) = serde_json::to_string(&ev) {
                            if socket.send(Message::Text(txt.into())).await.is_err() {
                                break;
                            }
                        }
                    }
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(_) => break,
                }
            }
            msg = socket.recv() => {
                match msg {
                    Some(Ok(Message::Text(txt))) => {
                        if let Ok(cmd) = serde_json::from_str::<WsInbound>(&txt) {
                            match cmd {
                                WsInbound::SubAll { en } => {
                                    if en && !sub_all {
                                        sub_all = true;
                                        state.all_sensors_subs.fetch_add(1, Ordering::Relaxed);
                                    } else if !en && sub_all {
                                        sub_all = false;
                                        state.all_sensors_subs.fetch_sub(1, Ordering::Relaxed);
                                    }
                                }
                                WsInbound::Scr { id } if id < 3 => {
                                    state.device_status.write().await.active_screen = id;
                                    let _ = state.serial_tx.send(SerialCommand::SwitchScreen(id)).await;
                                    let _ = state.ws_tx.send(WsEvent::Screen { id });
                                }
                                WsInbound::LayoutPreview { layout }
                                    if validate_layout(&layout).is_ok() =>
                                {
                                    let _ = state.serial_tx.send(SerialCommand::PreviewLayout(layout)).await;
                                }
                                _ => {}
                            }
                        }
                    }
                    Some(Ok(Message::Close(_))) | None => break,
                    _ => {}
                }
            }
        }
    }

    if sub_all {
        state.all_sensors_subs.fetch_sub(1, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use tower::ServiceExt;

    fn test_state(lan_enabled: bool, lan_pin: Option<&str>) -> Arc<AppState> {
        let cfg = AppConfig {
            lan_enabled,
            lan_pin: lan_pin.map(str::to_string),
            ..Default::default()
        };
        let (serial_tx, _) = mpsc::channel(8);
        let (ws_tx, _) = broadcast::channel(8);
        Arc::new(AppState {
            config_path: std::env::temp_dir().join("esp32_hwm_test_cfg.json"),
            config: Arc::new(RwLock::new(cfg)),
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
            device_status: Arc::new(RwLock::new(DeviceStatus::default())),
            serial_tx,
            ws_tx,
            all_sensors_subs: AtomicUsize::new(0),
        })
    }

    #[test]
    fn filename_validation_blocks_traversal() {
        assert!(is_safe_sd_filename("log_000001.csv"));
        assert!(is_safe_sd_filename("events.log"));
        assert!(!is_safe_sd_filename("../config.json"));
        assert!(!is_safe_sd_filename("sub/file.csv"));
        assert!(!is_safe_sd_filename("sub\\file.csv"));
        assert!(!is_safe_sd_filename(""));
    }

    #[test]
    fn layout_validation_rejects_over_24_widgets() {
        let mut layout = default_v1_layout();
        while layout.widgets.len() <= 24 {
            layout.widgets.push(layout.widgets[0].clone());
        }
        assert!(validate_layout(&layout).is_err());
    }

    #[tokio::test]
    async fn pin_guard_blocks_remote_without_pin_and_allows_with_pin() {
        let state = test_state(true, Some("4242"));
        let app = build_router(state);

        let mut req_no_pin = Request::builder().uri("/api/config").body(Body::empty()).unwrap();
        req_no_pin
            .extensions_mut()
            .insert(ConnectInfo(SocketAddr::from(([192, 168, 1, 50], 50000))));
        let res1 = app.clone().oneshot(req_no_pin).await.unwrap();
        assert_eq!(res1.status(), StatusCode::UNAUTHORIZED);

        let mut req_ok_pin = Request::builder()
            .uri("/api/config")
            .header("x-pin", "4242")
            .body(Body::empty())
            .unwrap();
        req_ok_pin
            .extensions_mut()
            .insert(ConnectInfo(SocketAddr::from(([192, 168, 1, 50], 50000))));
        let res2 = app.clone().oneshot(req_ok_pin).await.unwrap();
        assert_eq!(res2.status(), StatusCode::OK);

        let mut req_index = Request::builder().uri("/").body(Body::empty()).unwrap();
        req_index
            .extensions_mut()
            .insert(ConnectInfo(SocketAddr::from(([192, 168, 1, 50], 50000))));
        let res3 = app.clone().oneshot(req_index).await.unwrap();
        assert_eq!(res3.status(), StatusCode::OK);

        let mut req_wipe_no_pin = Request::builder()
            .method("POST")
            .uri("/api/sd/wipe")
            .body(Body::empty())
            .unwrap();
        req_wipe_no_pin
            .extensions_mut()
            .insert(ConnectInfo(SocketAddr::from(([192, 168, 1, 50], 50000))));
        let res4 = app.clone().oneshot(req_wipe_no_pin).await.unwrap();
        assert_eq!(res4.status(), StatusCode::UNAUTHORIZED);

        // Missing ConnectInfo fails closed (401)
        let req_missing_ci = Request::builder().uri("/api/config").body(Body::empty()).unwrap();
        let res5 = app.oneshot(req_missing_ci).await.unwrap();
        assert_eq!(res5.status(), StatusCode::UNAUTHORIZED);
    }

    #[test]
    fn config_validation_and_sd_mime_checks() {
        let valid = AppConfig::default();
        assert!(validate_app_config(&valid).is_ok());

        let bad_port = AppConfig { port: 0, ..AppConfig::default() };
        assert!(validate_app_config(&bad_port).is_err());

        let bad_bri = AppConfig { bri: 101, ..AppConfig::default() };
        assert!(validate_app_config(&bad_bri).is_err());

        let bad_poll = AppConfig { poll_ms: 100, ..AppConfig::default() };
        assert!(validate_app_config(&bad_poll).is_err());

        let bad_baud = AppConfig { baud_rate: 9600, ..AppConfig::default() };
        assert!(validate_app_config(&bad_baud).is_err());

        let bad_pin = AppConfig { lan_pin: Some("12ab".into()), ..AppConfig::default() };
        assert!(validate_app_config(&bad_pin).is_err());

        let ok_pin = AppConfig { lan_pin: Some("123456".into()), ..AppConfig::default() };
        assert!(validate_app_config(&ok_pin).is_ok());

        assert_eq!(content_type_for_sd_file("events.log"), "text/plain; charset=utf-8");
        assert_eq!(content_type_for_sd_file("events.prev.log"), "text/plain; charset=utf-8");
        assert_eq!(content_type_for_sd_file("log_000001.csv"), "text/csv; charset=utf-8");
    }
}
