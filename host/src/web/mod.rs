pub use crate::config::validate_app_config;
use crate::config::{save_config, validate_ui_settings, write_file_atomic, AppConfig, UiSettings};
use crate::protocol::{
    default_v1_layout, validate_layout, CfgSetMsg, Layout, Screen3Data,
};
use crate::sensor::HardwareNode;
use crate::serial::{list_available_ports, DeviceStatus, PortInfo, SerialCommand};
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{ConnectInfo, DefaultBodyLimit, Path, Query, Request, State};
use axum::http::{header, HeaderValue, Method, StatusCode, Uri};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use base64::Engine;
use rust_embed::RustEmbed;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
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
    pub preview_layout: RwLock<Option<Layout>>,
    pub config_write_lock: tokio::sync::Mutex<()>,
    pub fonts: Arc<crate::assets::fonts::FontCatalog>,
    pub sensor_tree: RwLock<Vec<HardwareNode>>,
    pub nics_available: RwLock<Vec<String>>,
    pub device_status: Arc<RwLock<DeviceStatus>>,
    pub serial_tx: mpsc::Sender<SerialCommand>,
    pub ws_tx: broadcast::Sender<WsEvent>,
    pub all_sensors_subs: AtomicUsize,
    pub pin_failures: Mutex<HashMap<IpAddr, (u32, Instant)>>,
    pub shutdown_tx: tokio::sync::watch::Sender<bool>,
}

#[derive(RustEmbed)]
#[folder = "../web/dist"]
struct WebAssets;

pub fn build_router(state: Arc<AppState>) -> Router {
    let protected = Router::new()
        .route("/api/status", get(get_status))
        .route("/api/config", get(get_config).put(put_config))
        .route("/api/ui", get(get_ui).put(put_ui))
        .route(
            "/api/ui/background",
            get(get_webui_background)
                .post(post_webui_background)
                .delete(delete_webui_background)
                .layer(DefaultBodyLimit::max(15 * 1024 * 1024)),
        )
        .route("/api/layout", get(get_layout).put(put_layout))
        .route("/api/layout/reset", post(post_layout_reset))
        .route("/api/screen", post(post_screen))
        .route("/api/sensors", get(get_sensors))
        .route("/api/sd/logs", get(get_sd_logs))
        .route("/api/sd/logs/{name}", get(get_sd_log_file))
        .route("/api/sd/wipe", post(post_sd_wipe))
        .route("/api/backgrounds", get(get_backgrounds).post(post_background).layer(DefaultBodyLimit::max(15 * 1024 * 1024)))
        .route("/api/backgrounds/{name}", delete(delete_background))
        .route("/api/backgrounds/{name}/preview", get(get_background_preview))
        .route("/api/fonts", get(get_fonts))
        .route("/api/fonts/file/{face_key}", get(get_font_file))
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

const MAX_PIN_FAILURES: u32 = 5;
const PIN_LOCKOUT_SECS: u64 = 60;

pub fn content_type_for_sd_file(name: &str) -> &'static str {
    if name.ends_with(".log") {
        "text/plain; charset=utf-8"
    } else {
        "text/csv; charset=utf-8"
    }
}

fn split_host_and_port(authority: &str) -> Option<(&str, Option<u16>)> {
    if authority.is_empty() || authority.bytes().any(|b| b.is_ascii_whitespace() || b.is_ascii_control()) {
        return None;
    }
    if let Some(rest) = authority.strip_prefix('[') {
        let end = rest.find(']')?;
        let host = &authority[..=end + 1]; // include brackets for IPv6
        let tail = &rest[end + 1..];
        if tail.is_empty() {
            return Some((host, None));
        }
        let port = tail.strip_prefix(':')?.parse::<u16>().ok()?;
        return Some((host, Some(port)));
    }
    if let Some((host, port_str)) = authority.rsplit_once(':') {
        if host.is_empty() || host.contains(':') {
            return None;
        }
        let port = port_str.parse::<u16>().ok()?;
        return Some((host, Some(port)));
    }
    Some((authority, None))
}

fn is_loopback_hostname(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost") || host == "127.0.0.1" || host == "[::1]"
}

fn is_allowed_host(host: &str, lan_enabled: bool) -> bool {
    if is_loopback_hostname(host) {
        return true;
    }
    if !lan_enabled {
        return false;
    }
    let bare = host
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(host);
    if bare.parse::<IpAddr>().is_ok() {
        return true;
    }
    let lower = host.to_ascii_lowercase();
    if lower.ends_with(".local") || lower.ends_with(".lan") {
        return true;
    }
    // Single-label LAN hostname (no dots)
    !host.contains('.')
        && host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

fn origin_matches_host(origin: &str, host_hdr: Option<&str>, lan_enabled: bool, cfg_port: u16) -> bool {
    let rest = origin
        .strip_prefix("http://")
        .or_else(|| origin.strip_prefix("https://"));
    let Some(authority) = rest else {
        return false;
    };
    if authority.contains('/') || authority.contains('?') || authority.contains('#') {
        return false;
    }
    let Some((orig_host, orig_port)) = split_host_and_port(authority) else {
        return false;
    };
    let eff_orig_port = orig_port.unwrap_or(if origin.starts_with("https://") { 443 } else { 80 });
    if let Some(h) = host_hdr {
        let Some((req_host, req_port)) = split_host_and_port(h) else {
            return false;
        };
        let eff_req_port = req_port.unwrap_or(cfg_port);
        if orig_host.eq_ignore_ascii_case(req_host) && eff_orig_port == eff_req_port {
            return true;
        }
        return !lan_enabled
            && is_loopback_hostname(orig_host)
            && is_loopback_hostname(req_host)
            && eff_orig_port == eff_req_port;
    }
    is_loopback_hostname(orig_host) && eff_orig_port == cfg_port
}

fn is_mutating_method(method: &Method) -> bool {
    matches!(
        *method,
        Method::POST | Method::PUT | Method::DELETE | Method::PATCH
    )
}

fn check_pin_lockout(map: &Mutex<HashMap<IpAddr, (u32, Instant)>>, ip: IpAddr, now: Instant) -> bool {
    let Ok(mut guard) = map.lock() else {
        return false;
    };
    if guard.len() > 256 {
        guard.retain(|_, (_, ts)| now.duration_since(*ts) < Duration::from_secs(PIN_LOCKOUT_SECS));
    }
    if let Some((fails, last)) = guard.get(&ip) {
        if *fails >= MAX_PIN_FAILURES && now.duration_since(*last) < Duration::from_secs(PIN_LOCKOUT_SECS) {
            return true;
        }
    }
    false
}

fn record_pin_result(map: &Mutex<HashMap<IpAddr, (u32, Instant)>>, ip: IpAddr, ok: bool, now: Instant) {
    let Ok(mut guard) = map.lock() else {
        return;
    };
    if ok {
        guard.remove(&ip);
    } else {
        let entry = guard.entry(ip).or_insert((0, now));
        if now.duration_since(entry.1) >= Duration::from_secs(PIN_LOCKOUT_SECS) {
            entry.0 = 0;
        }
        entry.0 = entry.0.saturating_add(1);
        entry.1 = now;
    }
}

pub async fn pin_auth_middleware(
    State(state): State<Arc<AppState>>,
    req: Request,
    next: Next,
) -> Response {
    let (lan_enabled, lan_pin, cfg_port) = {
        let c = state.config.read().await;
        (c.lan_enabled, c.lan_pin.clone(), c.port)
    };

    // 1) Host header validation (DNS rebinding guard)
    let host_hdr = req.headers().get(header::HOST).and_then(|v| v.to_str().ok());
    if let Some(h) = host_hdr {
        let Some((host_only, _)) = split_host_and_port(h) else {
            return (StatusCode::FORBIDDEN, "Invalid Host header").into_response();
        };
        if !is_allowed_host(host_only, lan_enabled) {
            return (StatusCode::FORBIDDEN, "Host not allowed").into_response();
        }
    }

    let path = req.uri().path();
    let mutating = is_mutating_method(req.method());

    // 2) Origin check on /ws and mutating routes (CSWSH / CSRF guard)
    if (path == "/ws" || mutating) && req.headers().contains_key(header::ORIGIN) {
        let origin = req
            .headers()
            .get(header::ORIGIN)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        if !origin_matches_host(origin, host_hdr, lan_enabled, cfg_port) {
            return (StatusCode::FORBIDDEN, "Cross-origin request rejected").into_response();
        }
    }

    // 3) Custom CSRF header check on mutating API routes
    if mutating {
        let xrw = req
            .headers()
            .get("x-requested-with")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        if !xrw.eq_ignore_ascii_case("esp32-hwm") {
            return (StatusCode::FORBIDDEN, "Missing X-Requested-With header").into_response();
        }
    }

    // 4) LAN PIN check for non-loopback peers (fails closed if ConnectInfo is missing)
    if lan_enabled {
        if let Some(expected_pin) = lan_pin.filter(|p| !p.is_empty()) {
            let peer_ip = req
                .extensions()
                .get::<ConnectInfo<SocketAddr>>()
                .map(|ci| ci.0.ip());
            let Some(ip) = peer_ip else {
                return (StatusCode::UNAUTHORIZED, "Invalid or missing LAN PIN").into_response();
            };

            if !ip.is_loopback() {
                let now = Instant::now();
                if check_pin_lockout(&state.pin_failures, ip, now) {
                    return (
                        StatusCode::TOO_MANY_REQUESTS,
                        "Too many invalid PIN attempts; try again later",
                    )
                        .into_response();
                }

                let header_pin = req
                    .headers()
                    .get("x-pin")
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("");
                let query_pin = if path == "/ws" {
                    req.uri()
                        .query()
                        .and_then(|q| {
                            q.split('&')
                                .filter_map(|kv| kv.split_once('='))
                                .find(|(k, _)| *k == "pin")
                                .map(|(_, v)| v)
                        })
                        .unwrap_or("")
                } else {
                    ""
                };

                let supplied_pin = !header_pin.is_empty() || !query_pin.is_empty();
                let ok = ct_eq(header_pin, &expected_pin)
                    || (!query_pin.is_empty() && ct_eq(query_pin, &expected_pin));
                if ok || supplied_pin {
                    record_pin_result(&state.pin_failures, ip, ok, now);
                }
                if !ok {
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
    let ports = tokio::task::spawn_blocking(list_available_ports)
        .await
        .unwrap_or_default();
    Json(StatusResponse {
        device,
        ports,
        nics,
    })
}

#[derive(Serialize)]
struct ConfigResponse {
    #[serde(flatten)]
    config: AppConfig,
    lan_pin_set: bool,
}

fn redacted_config_response(cfg: &AppConfig) -> ConfigResponse {
    let lan_pin_set = cfg.lan_pin.as_deref().is_some_and(|p| !p.is_empty());
    let mut redacted = cfg.clone();
    redacted.lan_pin = None;
    ConfigResponse {
        config: redacted,
        lan_pin_set,
    }
}

async fn get_config(State(state): State<Arc<AppState>>) -> Json<ConfigResponse> {
    Json(redacted_config_response(&*state.config.read().await))
}

async fn put_config(
    State(state): State<Arc<AppState>>,
    Json(mut new_cfg): Json<AppConfig>,
) -> Result<Json<ConfigResponse>, (StatusCode, String)> {
    let _write_guard = state.config_write_lock.lock().await;
    let (reconnect_serial, startup_changed, existing_pin, existing_ui) = {
        let cur = state.config.read().await;
        (
            cur.com_port != new_cfg.com_port || cur.baud_rate != new_cfg.baud_rate,
            cur.run_on_startup != new_cfg.run_on_startup,
            cur.lan_pin.clone(),
            cur.ui.clone(),
        )
    };
    new_cfg.ui = existing_ui;
    match new_cfg.lan_pin.as_deref() {
        None => new_cfg.lan_pin = existing_pin,
        Some("") => new_cfg.lan_pin = None,
        Some(_) => {}
    }
    if let Err(e) = validate_app_config(&new_cfg) {
        return Err((StatusCode::BAD_REQUEST, e));
    }
    if startup_changed {
        let enable = new_cfg.run_on_startup;
        let res = tokio::task::spawn_blocking(move || crate::tray::set_run_on_startup(enable))
            .await
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("autostart task failed: {e}")))?;
        if let Err(e) = res {
            return Err((StatusCode::INTERNAL_SERVER_ERROR, format!("autostart failed: {e}")));
        }
    }
    if new_cfg.pinned_sensors.len() > crate::protocol::MAX_S2_ROWS {
        new_cfg.pinned_sensors.truncate(crate::protocol::MAX_S2_ROWS);
    }

    let cfg_path = state.config_path.clone();
    let cfg_to_save = new_cfg.clone();
    tokio::task::spawn_blocking(move || save_config(&cfg_path, &cfg_to_save))
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    let fw_cfg = CfgSetMsg {
        t: "cfg_set",
        seq: 0,
        baud: new_cfg.baud_rate,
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

    Ok(Json(redacted_config_response(&new_cfg)))
}

#[derive(Deserialize)]
struct UiUpdateReq {
    theme: String,
    density: String,
    bg_scrim: u8,
    #[serde(default)]
    corners: Option<String>,
    #[serde(default)]
    card_opacity: Option<u8>,
}

async fn get_ui(State(state): State<Arc<AppState>>) -> Json<UiSettings> {
    Json(state.config.read().await.ui.clone())
}

async fn put_ui(
    State(state): State<Arc<AppState>>,
    Json(req): Json<UiUpdateReq>,
) -> Result<Json<UiSettings>, (StatusCode, String)> {
    let _write_guard = state.config_write_lock.lock().await;
    let mut cfg_to_save = state.config.read().await.clone();
    let next_ui = UiSettings {
        theme: req.theme,
        density: req.density,
        bg_scrim: req.bg_scrim,
        bg_rev: cfg_to_save.ui.bg_rev,
        corners: req
            .corners
            .unwrap_or_else(|| cfg_to_save.ui.corners.clone()),
        card_opacity: req.card_opacity.unwrap_or(cfg_to_save.ui.card_opacity),
    };
    if let Err(e) = validate_ui_settings(&next_ui) {
        return Err((StatusCode::BAD_REQUEST, e));
    }
    cfg_to_save.ui = next_ui.clone();
    let cfg_path = state.config_path.clone();
    tokio::task::spawn_blocking(move || save_config(&cfg_path, &cfg_to_save))
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    state.config.write().await.ui = next_ui.clone();
    Ok(Json(next_ui))
}

#[derive(Deserialize)]
struct WebUiBgUploadReq {
    data_b64: String,
}

async fn get_webui_background(State(state): State<Arc<AppState>>) -> Result<Response, StatusCode> {
    let bg_path = crate::assets::bg::webui_bg_path(&state.config_path);
    let bytes = tokio::task::spawn_blocking(move || std::fs::read(bg_path))
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .map_err(|_| StatusCode::NOT_FOUND)?;
    let mut resp = bytes.into_response();
    resp.headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static("image/jpeg"));
    resp.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    resp.headers_mut()
        .insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    Ok(resp)
}

async fn post_webui_background(
    State(state): State<Arc<AppState>>,
    Json(req): Json<WebUiBgUploadReq>,
) -> Result<Json<UiSettings>, (StatusCode, String)> {
    let raw = base64::engine::general_purpose::STANDARD
        .decode(req.data_b64.trim())
        .map_err(|e| (StatusCode::BAD_REQUEST, format!("invalid base64: {e}")))?;
    let jpeg = tokio::task::spawn_blocking(move || crate::assets::bg::convert_image_to_webui_bg(&raw))
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .map_err(|e| (StatusCode::BAD_REQUEST, e))?;

    let _write_guard = state.config_write_lock.lock().await;
    let bg_path = crate::assets::bg::webui_bg_path(&state.config_path);
    tokio::task::spawn_blocking(move || write_file_atomic(&bg_path, &jpeg))
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    let mut cfg_to_save = state.config.read().await.clone();
    cfg_to_save.ui.bg_rev = cfg_to_save.ui.bg_rev.saturating_add(1).max(1);
    let next_ui = cfg_to_save.ui.clone();
    let cfg_path = state.config_path.clone();
    tokio::task::spawn_blocking(move || save_config(&cfg_path, &cfg_to_save))
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    state.config.write().await.ui = next_ui.clone();
    Ok(Json(next_ui))
}

async fn delete_webui_background(
    State(state): State<Arc<AppState>>,
) -> Result<Json<UiSettings>, (StatusCode, String)> {
    let _write_guard = state.config_write_lock.lock().await;
    let bg_path = crate::assets::bg::webui_bg_path(&state.config_path);
    tokio::task::spawn_blocking(move || match std::fs::remove_file(bg_path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    })
    .await
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    let mut cfg_to_save = state.config.read().await.clone();
    cfg_to_save.ui.bg_rev = 0;
    let next_ui = cfg_to_save.ui.clone();
    let cfg_path = state.config_path.clone();
    tokio::task::spawn_blocking(move || save_config(&cfg_path, &cfg_to_save))
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    state.config.write().await.ui = next_ui.clone();
    Ok(Json(next_ui))
}

async fn get_layout(State(state): State<Arc<AppState>>) -> Json<Layout> {
    Json(state.config.read().await.layout.clone())
}

async fn put_layout(
    State(state): State<Arc<AppState>>,
    Json(layout): Json<Layout>,
) -> Result<Json<Layout>, (StatusCode, String)> {
    validate_layout(&layout).map_err(|e| (StatusCode::BAD_REQUEST, e))?;
    let fonts = state.fonts.clone();
    let layout_chk = layout.clone();
    tokio::task::spawn_blocking(move || fonts.prepare_layout(&layout_chk))
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .map_err(|e| (StatusCode::BAD_REQUEST, e))?;
    let _write_guard = state.config_write_lock.lock().await;
    let mut cfg_to_save = state.config.read().await.clone();
    cfg_to_save.layout = layout.clone();
    let cfg_path = state.config_path.clone();
    tokio::task::spawn_blocking(move || save_config(&cfg_path, &cfg_to_save))
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    state.config.write().await.layout = layout.clone();
    *state.preview_layout.write().await = None;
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
    let _write_guard = state.config_write_lock.lock().await;
    let mut cfg_to_save = state.config.read().await.clone();
    cfg_to_save.layout = def.clone();
    let cfg_path = state.config_path.clone();
    tokio::task::spawn_blocking(move || save_config(&cfg_path, &cfg_to_save))
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    state.config.write().await.layout = def.clone();
    *state.preview_layout.write().await = None;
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
    let _ = state.serial_tx.try_send(SerialCommand::SwitchScreen(req.id));
    let _ = state.ws_tx.send(WsEvent::Screen { id: req.id });
    Ok(StatusCode::NO_CONTENT)
}

async fn get_sensors(State(state): State<Arc<AppState>>) -> Json<Vec<HardwareNode>> {
    Json(state.sensor_tree.read().await.clone())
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
        && !name.starts_with('.')
        && !name.contains("..")
        && !name.contains('/')
        && !name.contains('\\')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.' || c == '-')
}

#[derive(Deserialize, Default)]
struct SdLogQuery {
    offset: Option<u64>,
    tail: Option<u32>,
}

async fn get_sd_log_file(
    State(state): State<Arc<AppState>>,
    Path(name): Path<String>,
    Query(q): Query<SdLogQuery>,
) -> Result<Response, (StatusCode, String)> {
    if !is_safe_sd_filename(&name) {
        return Err((StatusCode::BAD_REQUEST, "invalid filename".into()));
    }
    let offset = q.offset.unwrap_or(0);
    let tail = q.tail.filter(|&t| t > 0).map(|t| t.min(4 * 1024 * 1024));
    let (tx, rx) = oneshot::channel();
    state
        .serial_tx
        .send(SerialCommand::DownloadSdLog {
            filename: name.clone(),
            offset,
            tail,
            reply: tx,
        })
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    let dl = match rx.await {
        Ok(Ok(d)) => d,
        Ok(Err(e)) => return Err((StatusCode::BAD_GATEWAY, e)),
        Err(e) => return Err((StatusCode::INTERNAL_SERVER_ERROR, e.to_string())),
    };

    let disp = format!("attachment; filename=\"{name}\"");
    let mut resp = dl.data.into_response();
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static(content_type_for_sd_file(&name)),
    );
    resp.headers_mut().insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    if let Ok(hv) = HeaderValue::from_str(&dl.file_size.to_string()) {
        resp.headers_mut().insert("x-sd-file-size", hv);
    }
    if let Ok(hv) = HeaderValue::from_str(&dl.start_offset.to_string()) {
        resp.headers_mut().insert("x-sd-start-offset", hv);
    }
    if let Ok(hv) = HeaderValue::from_str(&disp) {
        resp.headers_mut().insert(header::CONTENT_DISPOSITION, hv);
    }
    Ok(resp)
}

async fn reset_active_sd_bg_if_matching(
    state: &Arc<AppState>,
    deleted_name: Option<&str>,
) -> Result<Option<Layout>, (StatusCode, String)> {
    let _write_guard = state.config_write_lock.lock().await;
    let matches = {
        let cur = state.config.read().await;
        match cur.layout.bg.strip_prefix("sd:") {
            Some(active) => deleted_name.is_none_or(|n| active == n),
            None => false,
        }
    };
    if !matches {
        return Ok(None);
    }

    let mut cfg_to_save = state.config.read().await.clone();
    cfg_to_save.layout.bg = "obsidian_gold".into();
    cfg_to_save.layout.ver = cfg_to_save.layout.ver.saturating_add(1);
    let updated_layout = cfg_to_save.layout.clone();
    let cfg_path = state.config_path.clone();
    tokio::task::spawn_blocking(move || save_config(&cfg_path, &cfg_to_save))
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    state.config.write().await.layout = updated_layout.clone();
    let _ = state
        .serial_tx
        .send(SerialCommand::PushLayout(updated_layout.clone()))
        .await;
    Ok(Some(updated_layout))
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
        Ok(Ok(())) => {
            let cache = crate::assets::bg::bg_cache_dir(&state.config_path);
            let _ = tokio::task::spawn_blocking(move || {
                if let Ok(rd) = std::fs::read_dir(&cache) {
                    for entry in rd.flatten() {
                        let p = entry.path();
                        if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("png")) {
                            let _ = std::fs::remove_file(p);
                        }
                    }
                }
            })
            .await;
            let layout = reset_active_sd_bg_if_matching(&state, None).await?;
            Ok(Json(serde_json::json!({ "ok": true, "layout": layout })))
        }
        Ok(Err(e)) => Err((StatusCode::BAD_GATEWAY, e)),
        Err(e) => Err((StatusCode::INTERNAL_SERVER_ERROR, e.to_string())),
    }
}

#[derive(Serialize)]
struct BgItem {
    name: String,
}

#[derive(Serialize)]
struct BgListResponse {
    sd_ok: bool,
    items: Vec<BgItem>,
}

async fn get_backgrounds(
    State(state): State<Arc<AppState>>,
) -> Result<Json<BgListResponse>, (StatusCode, String)> {
    let connected = state.device_status.read().await.connected;
    if !connected {
        return Ok(Json(BgListResponse {
            sd_ok: false,
            items: Vec::new(),
        }));
    }
    let (tx, rx) = oneshot::channel();
    state
        .serial_tx
        .send(SerialCommand::ListSdBackgrounds(tx))
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    match rx.await {
        Ok(Ok((sd_ok, names))) => {
            let items = names.into_iter().map(|name| BgItem { name }).collect();
            Ok(Json(BgListResponse { sd_ok, items }))
        }
        Ok(Err(e)) => Err((StatusCode::BAD_GATEWAY, e)),
        Err(e) => Err((StatusCode::INTERNAL_SERVER_ERROR, e.to_string())),
    }
}

#[derive(Deserialize)]
struct BgUploadReq {
    name: String,
    fit: Option<String>,
    bg_color: Option<String>,
    data_b64: String,
}

async fn post_background(
    State(state): State<Arc<AppState>>,
    Json(req): Json<BgUploadReq>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let name = crate::assets::bg::sanitize_bg_name(&req.name)
        .map_err(|e| (StatusCode::BAD_REQUEST, e))?;
    let fit = match req.fit.as_deref() {
        Some("contain") => "contain".to_string(),
        _ => "cover".to_string(),
    };
    let fill = req
        .bg_color
        .clone()
        .unwrap_or_else(|| "#0F1115".to_string());
    let raw = base64::engine::general_purpose::STANDARD
        .decode(req.data_b64.trim())
        .map_err(|e| (StatusCode::BAD_REQUEST, format!("invalid base64: {e}")))?;

    let (bin, png) = tokio::task::spawn_blocking(move || {
        crate::assets::bg::convert_image_to_lvgl_bg(&raw, &fit, &fill)
    })
    .await
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
    .map_err(|e| (StatusCode::BAD_REQUEST, e))?;

    let (tx, rx) = oneshot::channel();
    state
        .serial_tx
        .send(SerialCommand::UploadSdBackground {
            name: name.clone(),
            bin,
            reply: tx,
        })
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    match rx.await {
        Ok(Ok(())) => {}
        Ok(Err(e)) => return Err((StatusCode::BAD_GATEWAY, e)),
        Err(e) => return Err((StatusCode::INTERNAL_SERVER_ERROR, e.to_string())),
    }

    let cache = crate::assets::bg::bg_cache_dir(&state.config_path);
    let preview_path = cache.join(format!("{name}.png"));
    let _ = tokio::task::spawn_blocking(move || {
        std::fs::create_dir_all(&cache)?;
        std::fs::write(&preview_path, &png)
    })
    .await;

    Ok(Json(serde_json::json!({ "ok": true, "name": name })))
}

async fn delete_background(
    State(state): State<Arc<AppState>>,
    Path(name): Path<String>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    if !crate::assets::bg::is_valid_asset_name(&name) {
        return Err((StatusCode::BAD_REQUEST, "invalid background name".into()));
    }
    let (tx, rx) = oneshot::channel();
    state
        .serial_tx
        .send(SerialCommand::DeleteSdBackground {
            name: name.clone(),
            reply: tx,
        })
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    match rx.await {
        Ok(Ok(())) => {}
        Ok(Err(e)) => return Err((StatusCode::BAD_GATEWAY, e)),
        Err(e) => return Err((StatusCode::INTERNAL_SERVER_ERROR, e.to_string())),
    }

    let preview_path = crate::assets::bg::bg_cache_dir(&state.config_path).join(format!("{name}.png"));
    let _ = tokio::task::spawn_blocking(move || std::fs::remove_file(preview_path)).await;
    let layout = reset_active_sd_bg_if_matching(&state, Some(&name)).await?;
    Ok(Json(serde_json::json!({ "ok": true, "layout": layout })))
}

async fn get_background_preview(
    State(state): State<Arc<AppState>>,
    Path(name): Path<String>,
) -> Result<Response, StatusCode> {
    if !crate::assets::bg::is_valid_asset_name(&name) {
        return Err(StatusCode::BAD_REQUEST);
    }
    let preview_path = crate::assets::bg::bg_cache_dir(&state.config_path).join(format!("{name}.png"));
    let bytes = tokio::task::spawn_blocking(move || std::fs::read(preview_path))
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .map_err(|_| StatusCode::NOT_FOUND)?;
    let mut resp = bytes.into_response();
    resp.headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static("image/png"));
    resp.headers_mut()
        .insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    Ok(resp)
}

async fn get_fonts(
    State(state): State<Arc<AppState>>,
) -> Json<Vec<crate::assets::fonts::FontFamilyInfo>> {
    Json(state.fonts.list().to_vec())
}

async fn get_font_file(
    State(state): State<Arc<AppState>>,
    Path(face_key): Path<String>,
) -> Result<Response, StatusCode> {
    let (path, mime) = state.fonts.get_face_file(&face_key).ok_or(StatusCode::NOT_FOUND)?;
    let bytes = tokio::task::spawn_blocking(move || std::fs::read(path))
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .map_err(|_| StatusCode::NOT_FOUND)?;
    let mut resp = bytes.into_response();
    resp.headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static(mime));
    resp.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("public, max-age=86400"));
    resp.headers_mut()
        .insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    Ok(resp)
}

#[derive(Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
enum WsInbound {
    SubAll { en: bool },
    Scr { id: u8 },
    LayoutPreview { layout: Layout },
    LayoutPreviewClear,
}

async fn ws_handler(
    ws: WebSocketUpgrade,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_ws(socket, state))
}

async fn handle_ws(mut socket: WebSocket, state: Arc<AppState>) {
    let mut rx = state.ws_tx.subscribe();
    let mut sd_rx = state.shutdown_tx.subscribe();
    let mut sub_all = false;
    let mut sent_preview = false;

    // Send initial device status immediately
    let init_status = WsEvent::Status(state.device_status.read().await.clone());
    if let Ok(txt) = serde_json::to_string(&init_status) {
        let _ = socket.send(Message::Text(txt.into())).await;
    }

    loop {
        if *sd_rx.borrow() {
            let _ = socket.send(Message::Close(None)).await;
            break;
        }
        tokio::select! {
            _ = sd_rx.changed() => {
                if *sd_rx.borrow() {
                    let _ = socket.send(Message::Close(None)).await;
                    break;
                }
            }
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
                                    let _ = state.serial_tx.try_send(SerialCommand::SwitchScreen(id));
                                    let _ = state.ws_tx.send(WsEvent::Screen { id });
                                }
                                WsInbound::LayoutPreview { layout }
                                    if validate_layout(&layout).is_ok() =>
                                {
                                    sent_preview = true;
                                    *state.preview_layout.write().await = Some(layout.clone());
                                    let _ = state.serial_tx.try_send(SerialCommand::PreviewLayout(layout));
                                }
                                WsInbound::LayoutPreviewClear => {
                                    sent_preview = false;
                                    *state.preview_layout.write().await = None;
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

    if sent_preview {
        *state.preview_layout.write().await = None;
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
        let (shutdown_tx, _) = tokio::sync::watch::channel(false);
        Arc::new(AppState {
            config_path: std::env::temp_dir().join("esp32_hwm_test_cfg.json"),
            config: Arc::new(RwLock::new(cfg)),
            preview_layout: RwLock::new(None),
            config_write_lock: tokio::sync::Mutex::new(()),
            fonts: Arc::new(crate::assets::fonts::FontCatalog::empty()),
            sensor_tree: RwLock::new(Vec::new()),
            nics_available: RwLock::new(Vec::new()),
            device_status: Arc::new(RwLock::new(DeviceStatus::default())),
            serial_tx,
            ws_tx,
            all_sensors_subs: AtomicUsize::new(0),
            pin_failures: Mutex::new(HashMap::new()),
            shutdown_tx,
        })
    }

    #[test]
    fn filename_validation_blocks_traversal() {
        assert!(is_safe_sd_filename("log_000001.csv"));
        assert!(is_safe_sd_filename("events.log"));
        assert!(!is_safe_sd_filename("../config.json"));
        assert!(!is_safe_sd_filename("sub/file.csv"));
        assert!(!is_safe_sd_filename("sub\\file.csv"));
        assert!(!is_safe_sd_filename("."));
        assert!(!is_safe_sd_filename(".hidden"));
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
            .header("x-requested-with", "esp32-hwm")
            .body(Body::empty())
            .unwrap();
        req_wipe_no_pin
            .extensions_mut()
            .insert(ConnectInfo(SocketAddr::from(([192, 168, 1, 50], 50000))));
        let res4 = app.clone().oneshot(req_wipe_no_pin).await.unwrap();
        assert_eq!(res4.status(), StatusCode::UNAUTHORIZED);

        // Missing ConnectInfo fails closed (401)
        let req_missing_ci = Request::builder().uri("/api/config").body(Body::empty()).unwrap();
        let res5 = app.clone().oneshot(req_missing_ci).await.unwrap();
        assert_eq!(res5.status(), StatusCode::UNAUTHORIZED);

        // Query ?pin= rejected on regular HTTP endpoints
        let mut req_query_pin = Request::builder()
            .uri("/api/config?pin=4242")
            .body(Body::empty())
            .unwrap();
        req_query_pin
            .extensions_mut()
            .insert(ConnectInfo(SocketAddr::from(([192, 168, 1, 50], 50000))));
        let res6 = app.clone().oneshot(req_query_pin).await.unwrap();
        assert_eq!(res6.status(), StatusCode::UNAUTHORIZED);

        // GET /api/config redacts raw lan_pin and sets lan_pin_set: true
        let body = http_body_util::BodyExt::collect(res2.into_body())
            .await
            .unwrap()
            .to_bytes();
        let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert!(json.get("lan_pin").is_none() || json.get("lan_pin").unwrap().is_null());
        assert_eq!(json.get("lan_pin_set").and_then(|v| v.as_bool()), Some(true));

        // Cross-origin mutating request returns 403
        let mut req_csrf = Request::builder()
            .method("POST")
            .uri("/api/sd/wipe")
            .header("host", "192.168.1.10:8787")
            .header("origin", "https://evil.example")
            .header("x-requested-with", "esp32-hwm")
            .header("x-pin", "4242")
            .body(Body::empty())
            .unwrap();
        req_csrf
            .extensions_mut()
            .insert(ConnectInfo(SocketAddr::from(([192, 168, 1, 50], 50000))));
        assert_eq!(app.clone().oneshot(req_csrf).await.unwrap().status(), StatusCode::FORBIDDEN);

        // Mutating request without X-Requested-With returns 403
        let mut req_no_xrw = Request::builder()
            .method("POST")
            .uri("/api/sd/wipe")
            .header("x-pin", "4242")
            .body(Body::empty())
            .unwrap();
        req_no_xrw
            .extensions_mut()
            .insert(ConnectInfo(SocketAddr::from(([192, 168, 1, 50], 50000))));
        assert_eq!(app.clone().oneshot(req_no_xrw).await.unwrap().status(), StatusCode::FORBIDDEN);

        // DNS rebinding Host rejected
        let mut req_bad_host = Request::builder()
            .uri("/api/status")
            .header("host", "attacker.example.com:8787")
            .body(Body::empty())
            .unwrap();
        req_bad_host
            .extensions_mut()
            .insert(ConnectInfo(SocketAddr::from(([192, 168, 1, 50], 50000))));
        assert_eq!(app.clone().oneshot(req_bad_host).await.unwrap().status(), StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn pin_rate_limit_locks_out_after_5_failures() {
        let state = test_state(true, Some("4242"));
        let app = build_router(state);
        let ip = SocketAddr::from(([192, 168, 1, 77], 50001));

        for _ in 0..5 {
            let mut req = Request::builder()
                .uri("/api/status")
                .header("x-pin", "0000")
                .body(Body::empty())
                .unwrap();
            req.extensions_mut().insert(ConnectInfo(ip));
            assert_eq!(app.clone().oneshot(req).await.unwrap().status(), StatusCode::UNAUTHORIZED);
        }

        let mut req_locked = Request::builder()
            .uri("/api/status")
            .header("x-pin", "4242")
            .body(Body::empty())
            .unwrap();
        req_locked.extensions_mut().insert(ConnectInfo(ip));
        assert_eq!(app.oneshot(req_locked).await.unwrap().status(), StatusCode::TOO_MANY_REQUESTS);
    }

    #[tokio::test]
    async fn missing_pin_requests_do_not_consume_lockout_attempts() {
        let state = test_state(true, Some("4242"));
        let app = build_router(state);
        let ip = SocketAddr::from(([192, 168, 1, 88], 50002));

        // 10 unauthenticated requests without X-Pin must return 401 and never lock out
        let uris = ["/api/config", "/api/status", "/api/fonts", "/ws"];
        for i in 0..10 {
            let mut req = Request::builder()
                .uri(uris[i % uris.len()])
                .body(Body::empty())
                .unwrap();
            req.extensions_mut().insert(ConnectInfo(ip));
            assert_eq!(app.clone().oneshot(req).await.unwrap().status(), StatusCode::UNAUTHORIZED);
        }

        // 4 wrong non-empty PIN attempts still return 401
        for _ in 0..4 {
            let mut req = Request::builder()
                .uri("/api/status")
                .header("x-pin", "0000")
                .body(Body::empty())
                .unwrap();
            req.extensions_mut().insert(ConnectInfo(ip));
            assert_eq!(app.clone().oneshot(req).await.unwrap().status(), StatusCode::UNAUTHORIZED);
        }

        // Valid PIN succeeds on attempt 5 and resets the counter
        let mut req_ok = Request::builder()
            .uri("/api/status")
            .header("x-pin", "4242")
            .body(Body::empty())
            .unwrap();
        req_ok.extensions_mut().insert(ConnectInfo(ip));
        assert_eq!(app.clone().oneshot(req_ok).await.unwrap().status(), StatusCode::OK);

        // 5 consecutive wrong PIN attempts trigger lockout on the 6th attempt
        for _ in 0..5 {
            let mut req = Request::builder()
                .uri("/api/status")
                .header("x-pin", "9999")
                .body(Body::empty())
                .unwrap();
            req.extensions_mut().insert(ConnectInfo(ip));
            assert_eq!(app.clone().oneshot(req).await.unwrap().status(), StatusCode::UNAUTHORIZED);
        }
        let mut req_locked = Request::builder()
            .uri("/api/status")
            .header("x-pin", "4242")
            .body(Body::empty())
            .unwrap();
        req_locked.extensions_mut().insert(ConnectInfo(ip));
        assert_eq!(app.oneshot(req_locked).await.unwrap().status(), StatusCode::TOO_MANY_REQUESTS);
    }

    #[test]
    fn config_validation_and_sd_mime_checks() {
        let valid = AppConfig::default();
        assert!(validate_app_config(&valid).is_ok());

        let lan_no_pin = AppConfig { lan_enabled: true, lan_pin: None, ..AppConfig::default() };
        assert!(validate_app_config(&lan_no_pin).is_err());

        let lan_with_pin = AppConfig { lan_enabled: true, lan_pin: Some("4242".into()), ..AppConfig::default() };
        assert!(validate_app_config(&lan_with_pin).is_ok());

        let bad_com = AppConfig { com_port: Some(r"\\.\PhysicalDrive0".into()), ..AppConfig::default() };
        assert!(validate_app_config(&bad_com).is_err());

        let ok_com = AppConfig { com_port: Some("COM9".into()), ..AppConfig::default() };
        assert!(validate_app_config(&ok_com).is_ok());

        let bad_unit = AppConfig { net_unit: "Gbps".into(), ..AppConfig::default() };
        assert!(validate_app_config(&bad_unit).is_err());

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

    #[tokio::test]
    async fn sd_wipe_and_delete_bg_clear_cache_and_reset_active_sd_layout() {
        let uniq = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("esp32_hwm_sd_sync_{uniq}"));
        let cfg_path = dir.join("config.json");
        let cache = dir.join("backgrounds");
        std::fs::create_dir_all(&cache).unwrap();
        std::fs::write(cache.join("wave.png"), b"png1").unwrap();
        std::fs::write(cache.join("grid.png"), b"png2").unwrap();

        let mut cfg = AppConfig::default();
        cfg.layout.bg = "sd:wave".into();
        let (serial_tx, mut serial_rx) = mpsc::channel(8);
        let (ws_tx, _) = broadcast::channel(8);
        let (shutdown_tx, _) = tokio::sync::watch::channel(false);
        let state = Arc::new(AppState {
            config_path: cfg_path.clone(),
            config: Arc::new(RwLock::new(cfg)),
            preview_layout: RwLock::new(None),
            config_write_lock: tokio::sync::Mutex::new(()),
            fonts: Arc::new(crate::assets::fonts::FontCatalog::empty()),
            sensor_tree: RwLock::new(Vec::new()),
            nics_available: RwLock::new(Vec::new()),
            device_status: Arc::new(RwLock::new(DeviceStatus::default())),
            serial_tx,
            ws_tx,
            all_sensors_subs: AtomicUsize::new(0),
            pin_failures: Mutex::new(HashMap::new()),
            shutdown_tx,
        });

        let responder = tokio::spawn(async move {
            while let Some(cmd) = serial_rx.recv().await {
                match cmd {
                    SerialCommand::DeleteSdBackground { reply, .. } => {
                        let _ = reply.send(Ok(()));
                    }
                    SerialCommand::WipeSd(reply) => {
                        let _ = reply.send(Ok(()));
                    }
                    _ => {}
                }
            }
        });

        let app = build_router(state.clone());

        // Deleting an unrelated background keeps sd:wave active
        let del_other = Request::builder()
            .method("DELETE")
            .uri("/api/backgrounds/grid")
            .header("x-requested-with", "esp32-hwm")
            .body(Body::empty())
            .unwrap();
        let r1 = app.clone().oneshot(del_other).await.unwrap();
        assert_eq!(r1.status(), StatusCode::OK);
        assert!(!cache.join("grid.png").exists());
        assert_eq!(state.config.read().await.layout.bg, "sd:wave");

        // Deleting the active background resets layout.bg to obsidian_gold and saves config.json
        let del_active = Request::builder()
            .method("DELETE")
            .uri("/api/backgrounds/wave")
            .header("x-requested-with", "esp32-hwm")
            .body(Body::empty())
            .unwrap();
        let r2 = app.clone().oneshot(del_active).await.unwrap();
        assert_eq!(r2.status(), StatusCode::OK);
        assert_eq!(state.config.read().await.layout.bg, "obsidian_gold");
        assert_eq!(crate::config::load_config(&cfg_path).layout.bg, "obsidian_gold");

        // Re-set sd:custom and wipe SD -> removes cached PNGs and resets active layout
        state.config.write().await.layout.bg = "sd:custom".into();
        std::fs::write(cache.join("custom.png"), b"png3").unwrap();
        let wipe_req = Request::builder()
            .method("POST")
            .uri("/api/sd/wipe")
            .header("x-requested-with", "esp32-hwm")
            .body(Body::empty())
            .unwrap();
        let r3 = app.oneshot(wipe_req).await.unwrap();
        assert_eq!(r3.status(), StatusCode::OK);
        assert!(!cache.join("custom.png").exists());
        assert_eq!(state.config.read().await.layout.bg, "obsidian_gold");
        assert_eq!(crate::config::load_config(&cfg_path).layout.bg, "obsidian_gold");

        drop(state);
        let _ = responder.await;
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn ui_endpoints_are_isolated_from_serial_and_sd_wipe_and_pin_protected() {
        let uniq = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("esp32_hwm_ui_api_{uniq}"));
        let cfg_path = dir.join("config.json");
        std::fs::create_dir_all(&dir).unwrap();

        let cfg = AppConfig {
            lan_enabled: true,
            lan_pin: Some("1234".into()),
            ..AppConfig::default()
        };
        let (serial_tx, mut serial_rx) = mpsc::channel(8);
        let (ws_tx, _) = broadcast::channel(8);
        let (shutdown_tx, _) = tokio::sync::watch::channel(false);
        let state = Arc::new(AppState {
            config_path: cfg_path.clone(),
            config: Arc::new(RwLock::new(cfg)),
            preview_layout: RwLock::new(None),
            config_write_lock: tokio::sync::Mutex::new(()),
            fonts: Arc::new(crate::assets::fonts::FontCatalog::empty()),
            sensor_tree: RwLock::new(Vec::new()),
            nics_available: RwLock::new(Vec::new()),
            device_status: Arc::new(RwLock::new(DeviceStatus::default())),
            serial_tx,
            ws_tx,
            all_sensors_subs: AtomicUsize::new(0),
            pin_failures: Mutex::new(HashMap::new()),
            shutdown_tx,
        });
        let app = build_router(state.clone());

        // Remote request without PIN gets 401
        let mut unauth_ui = Request::builder().uri("/api/ui").body(Body::empty()).unwrap();
        unauth_ui
            .extensions_mut()
            .insert(ConnectInfo(SocketAddr::from(([192, 168, 1, 55], 50000))));
        assert_eq!(app.clone().oneshot(unauth_ui).await.unwrap().status(), StatusCode::UNAUTHORIZED);

        let mut unauth_bg = Request::builder().uri("/api/ui/background").body(Body::empty()).unwrap();
        unauth_bg
            .extensions_mut()
            .insert(ConnectInfo(SocketAddr::from(([192, 168, 1, 55], 50000))));
        assert_eq!(app.clone().oneshot(unauth_bg).await.unwrap().status(), StatusCode::UNAUTHORIZED);

        // Mutating /api/ui without X-Requested-With gets 403
        let no_xrw = Request::builder()
            .method("PUT")
            .uri("/api/ui")
            .header("content-type", "application/json")
            .body(Body::from(r#"{"theme":"obsidian_gold","density":"compact","bg_scrim":80}"#))
            .unwrap();
        assert_eq!(app.clone().oneshot(no_xrw).await.unwrap().status(), StatusCode::FORBIDDEN);

        // PUT /api/ui persists and emits zero serial commands
        let mut put_ui_req = Request::builder()
            .method("PUT")
            .uri("/api/ui")
            .header("content-type", "application/json")
            .header("x-requested-with", "esp32-hwm")
            .body(Body::from(r#"{"theme":"obsidian_gold","density":"compact","bg_scrim":82,"corners":"soft","card_opacity":75,"bg_rev":99}"#))
            .unwrap();
        put_ui_req
            .extensions_mut()
            .insert(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 50000))));
        let put_res = app.clone().oneshot(put_ui_req).await.unwrap();
        assert_eq!(put_res.status(), StatusCode::OK);
        let ui_now = state.config.read().await.ui.clone();
        assert_eq!(ui_now.theme, "obsidian_gold");
        assert_eq!(ui_now.density, "compact");
        assert_eq!(ui_now.bg_scrim, 82);
        assert_eq!(ui_now.corners, "soft");
        assert_eq!(ui_now.card_opacity, 75);
        assert_eq!(ui_now.bg_rev, 0); // client cannot spoof bg_rev
        assert!(serial_rx.try_recv().is_err());

        // Reject invalid corners and out-of-range card_opacity
        for bad_body in [
            r#"{"theme":"slate_dark","density":"comfortable","bg_scrim":75,"corners":"bevel","card_opacity":80}"#,
            r#"{"theme":"slate_dark","density":"comfortable","bg_scrim":75,"corners":"rounded","card_opacity":50}"#,
        ] {
            let mut bad_req = Request::builder()
                .method("PUT")
                .uri("/api/ui")
                .header("content-type", "application/json")
                .header("x-requested-with", "esp32-hwm")
                .body(Body::from(bad_body))
                .unwrap();
            bad_req
                .extensions_mut()
                .insert(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 50000))));
            assert_eq!(app.clone().oneshot(bad_req).await.unwrap().status(), StatusCode::BAD_REQUEST);
        }

        // PUT /api/config preserves server ui settings even with stale ui in body
        let stale_cfg = AppConfig {
            bri: 70,
            ui: UiSettings {
                theme: "clean_light".into(),
                density: "comfortable".into(),
                bg_scrim: 45,
                bg_rev: 5,
                corners: "sharp".into(),
                card_opacity: 60,
            },
            ..AppConfig::default()
        };
        let mut put_cfg_req = Request::builder()
            .method("PUT")
            .uri("/api/config")
            .header("content-type", "application/json")
            .header("x-requested-with", "esp32-hwm")
            .body(Body::from(serde_json::to_vec(&stale_cfg).unwrap()))
            .unwrap();
        put_cfg_req
            .extensions_mut()
            .insert(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 50000))));
        let cfg_res = app.clone().oneshot(put_cfg_req).await.unwrap();
        assert_eq!(cfg_res.status(), StatusCode::OK);
        assert_eq!(state.config.read().await.ui, ui_now);
        assert_eq!(state.config.read().await.bri, 70);
        let _ = serial_rx.try_recv(); // drain PushConfig from PUT /api/config

        // POST /api/ui/background -> GET /api/ui/background
        let img = image::RgbImage::from_pixel(32, 32, image::Rgb([10, 20, 30]));
        let mut png = Vec::new();
        img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        let b64 = base64::engine::general_purpose::STANDARD.encode(&png);
        let mut upload_req = Request::builder()
            .method("POST")
            .uri("/api/ui/background")
            .header("content-type", "application/json")
            .header("x-requested-with", "esp32-hwm")
            .body(Body::from(serde_json::json!({ "data_b64": b64 }).to_string()))
            .unwrap();
        upload_req
            .extensions_mut()
            .insert(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 50000))));
        let up_res = app.clone().oneshot(upload_req).await.unwrap();
        assert_eq!(up_res.status(), StatusCode::OK);
        assert_eq!(state.config.read().await.ui.bg_rev, 1);
        let bg_file = crate::assets::bg::webui_bg_path(&cfg_path);
        assert!(bg_file.exists());

        let mut get_bg_req = Request::builder().uri("/api/ui/background").body(Body::empty()).unwrap();
        get_bg_req
            .extensions_mut()
            .insert(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 50000))));
        let get_bg_res = app.clone().oneshot(get_bg_req).await.unwrap();
        assert_eq!(get_bg_res.status(), StatusCode::OK);
        assert_eq!(get_bg_res.headers().get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()), Some("image/jpeg"));

        // POST /api/sd/wipe must leave webui-bg.jpg untouched
        let state_bg_file = bg_file.clone();
        let responder = tokio::spawn(async move {
            if let Some(SerialCommand::WipeSd(reply)) = serial_rx.recv().await {
                let _ = reply.send(Ok(()));
            }
        });
        let mut wipe_req = Request::builder()
            .method("POST")
            .uri("/api/sd/wipe")
            .header("x-requested-with", "esp32-hwm")
            .body(Body::empty())
            .unwrap();
        wipe_req
            .extensions_mut()
            .insert(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 50000))));
        assert_eq!(app.clone().oneshot(wipe_req).await.unwrap().status(), StatusCode::OK);
        let _ = responder.await;
        assert!(state_bg_file.exists());

        // DELETE /api/ui/background removes file and resets bg_rev to 0
        let mut del_req = Request::builder()
            .method("DELETE")
            .uri("/api/ui/background")
            .header("x-requested-with", "esp32-hwm")
            .body(Body::empty())
            .unwrap();
        del_req
            .extensions_mut()
            .insert(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 50000))));
        assert_eq!(app.oneshot(del_req).await.unwrap().status(), StatusCode::OK);
        assert!(!bg_file.exists());
        assert_eq!(state.config.read().await.ui.bg_rev, 0);

        let _ = std::fs::remove_dir_all(dir);
    }
}
