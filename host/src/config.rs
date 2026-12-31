use crate::protocol::{default_v1_layout, Layout};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

static SAVE_LOCK: Mutex<()> = Mutex::new(());
static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SlotMapping {
    pub source: String,
    pub format: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PinnedSensor {
    pub key: String,
    pub label: String,
    #[serde(default)]
    pub unit: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct UiSettings {
    pub theme: String,
    pub density: String,
    pub bg_scrim: u8,
    pub bg_rev: u64,
    pub corners: String,
    pub card_opacity: u8,
}

impl Default for UiSettings {
    fn default() -> Self {
        Self {
            theme: "slate_dark".into(),
            density: "comfortable".into(),
            bg_scrim: 75,
            bg_rev: 0,
            corners: "rounded".into(),
            card_opacity: 100,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub poll_ms: u64,
    pub baud_rate: u32,
    pub com_port: Option<String>,
    pub nic_mode: String,
    pub net_unit: String,
    pub dim_sec: u16,
    pub off_sec: u16,
    pub bri: u8,
    pub dim_bri: u8,
    pub sd_sec: u16,
    pub lan_enabled: bool,
    pub lan_pin: Option<String>,
    pub port: u16,
    pub run_on_startup: bool,
    pub ui: UiSettings,
    pub pinned_sensors: Vec<PinnedSensor>,
    pub slot_mappings: HashMap<String, SlotMapping>,
    pub layout: Layout,
}

impl Default for AppConfig {
    fn default() -> Self {
        let mut slot_mappings = HashMap::new();
        slot_mappings.insert(
            "slot1".into(),
            SlotMapping {
                source: "cpu_rpm".into(),
                format: "{} RPM".into(),
            },
        );
        slot_mappings.insert(
            "slot2".into(),
            SlotMapping {
                source: "gpu_rpm".into(),
                format: "{} RPM".into(),
            },
        );
        slot_mappings.insert(
            "slot3".into(),
            SlotMapping {
                source: "ram_used".into(),
                format: "Ram: {} mb".into(),
            },
        );
        slot_mappings.insert(
            "slot4".into(),
            SlotMapping {
                source: "gpu_clock".into(),
                format: "Clock: {} MHz".into(),
            },
        );
        slot_mappings.insert(
            "slot5".into(),
            SlotMapping {
                source: "vram_used".into(),
                format: "VRam: {} mb".into(),
            },
        );
        slot_mappings.insert(
            "slot6".into(),
            SlotMapping {
                source: "case_rpm".into(),
                format: "Case: {} RPM".into(),
            },
        );

        let pinned_sensors = vec![
            PinnedSensor { key: "cpu_percent".into(), label: "CPU Load".into(), unit: "%".into() },
            PinnedSensor { key: "cpu_temp".into(), label: "CPU Temp".into(), unit: "°C".into() },
            PinnedSensor { key: "cpu_watt".into(), label: "CPU Power".into(), unit: "W".into() },
            PinnedSensor { key: "gpu_percent".into(), label: "GPU Load".into(), unit: "%".into() },
            PinnedSensor { key: "gpu_temp".into(), label: "GPU Temp".into(), unit: "°C".into() },
            PinnedSensor { key: "gpu_watt".into(), label: "GPU Power".into(), unit: "W".into() },
            PinnedSensor { key: "gpu_clock".into(), label: "GPU Clock".into(), unit: "MHz".into() },
            PinnedSensor { key: "fps".into(), label: "FPS".into(), unit: "FPS".into() },
            PinnedSensor { key: "ram_used".into(), label: "RAM Used".into(), unit: "MB".into() },
            PinnedSensor { key: "vram_used".into(), label: "VRAM Used".into(), unit: "MB".into() },
            PinnedSensor { key: "cpu_rpm".into(), label: "CPU Fan".into(), unit: "RPM".into() },
            PinnedSensor { key: "case_rpm".into(), label: "Case Fan".into(), unit: "RPM".into() },
        ];

        Self {
            poll_ms: 1000,
            baud_rate: 460_800,
            com_port: None,
            nic_mode: "auto".into(),
            net_unit: "Mbps".into(),
            dim_sec: 30,
            off_sec: 60,
            bri: 100,
            dim_bri: 15,
            sd_sec: 5,
            lan_enabled: false,
            lan_pin: None,
            port: 8787,
            run_on_startup: false,
            ui: UiSettings::default(),
            pinned_sensors,
            slot_mappings,
            layout: default_v1_layout(),
        }
    }
}

pub fn resolve_config_path_with(exe_dir: &Path, appdata_dir: Option<&Path>) -> PathBuf {
    let portable = exe_dir.join("config.json");
    if portable.exists() {
        return portable;
    }
    if let Some(app) = appdata_dir {
        return app.join("ESP32HardwareMonitor").join("config.json");
    }
    portable
}

pub fn resolve_config_path() -> PathBuf {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."));
    let appdata = dirs::config_dir();
    resolve_config_path_with(&exe_dir, appdata.as_deref())
}

pub fn is_valid_com_port(port: &str) -> bool {
    #[cfg(windows)]
    {
        if port.len() < 4 || port.len() > 6 {
            return false;
        }
        let Some(rest) = port.get(3..) else {
            return false;
        };
        if !port[..3].eq_ignore_ascii_case("COM") {
            return false;
        }
        rest.bytes().all(|b| b.is_ascii_digit())
            && rest.parse::<u16>().is_ok_and(|n| n > 0)
    }
    #[cfg(not(windows))]
    {
        port.starts_with("/dev/tty")
            && port.len() <= 64
            && port
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'/' || b == b'_' || b == b'-' || b == b'.')
    }
}

pub fn is_valid_lan_pin(pin: &str) -> bool {
    (4..=8).contains(&pin.len()) && pin.bytes().all(|b| b.is_ascii_digit())
}

pub fn is_valid_ui_theme(theme: &str) -> bool {
    matches!(
        theme,
        "slate_dark" | "clean_light" | "obsidian_gold" | "nord_graphite" | "high_contrast"
    )
}

pub fn is_valid_ui_density(density: &str) -> bool {
    matches!(density, "comfortable" | "compact")
}

pub fn is_valid_ui_corners(corners: &str) -> bool {
    matches!(corners, "sharp" | "rounded" | "soft")
}

pub fn validate_ui_settings(ui: &UiSettings) -> Result<(), String> {
    if !is_valid_ui_theme(&ui.theme) {
        return Err(format!("invalid ui.theme '{}'", ui.theme));
    }
    if !is_valid_ui_density(&ui.density) {
        return Err(format!("invalid ui.density '{}'", ui.density));
    }
    if !(40..=95).contains(&ui.bg_scrim) {
        return Err("ui.bg_scrim must be between 40 and 95".into());
    }
    if !is_valid_ui_corners(&ui.corners) {
        return Err(format!("invalid ui.corners '{}'", ui.corners));
    }
    if !(55..=100).contains(&ui.card_opacity) {
        return Err("ui.card_opacity must be between 55 and 100".into());
    }
    Ok(())
}

pub fn validate_app_config(cfg: &AppConfig) -> Result<(), String> {
    crate::protocol::validate_layout(&cfg.layout)?;
    validate_ui_settings(&cfg.ui)?;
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
    // dim_sec, off_sec, and sd_sec are u16 (0..=65535 < 86400s).
    if let Some(p) = cfg.com_port.as_deref().filter(|s| !s.is_empty()) {
        if !is_valid_com_port(p) {
            return Err(format!("invalid com_port '{p}'"));
        }
    }
    if !matches!(cfg.net_unit.as_str(), "Mbps" | "MB/s") {
        return Err(format!("invalid net_unit '{}'", cfg.net_unit));
    }
    if cfg.nic_mode.is_empty() || cfg.nic_mode.len() > 128 {
        return Err("invalid nic_mode".into());
    }
    if cfg.slot_mappings.len() > 32 {
        return Err("too many slot_mappings (max 32)".into());
    }
    for (k, v) in &cfg.slot_mappings {
        if k.is_empty() || k.len() > 32 || v.source.len() > 128 || v.format.len() > 64 {
            return Err(format!("invalid slot_mapping '{k}'"));
        }
    }
    if cfg.pinned_sensors.len() > crate::protocol::MAX_S2_ROWS {
        return Err(format!(
            "too many pinned_sensors (max {})",
            crate::protocol::MAX_S2_ROWS
        ));
    }
    for p in &cfg.pinned_sensors {
        if p.key.is_empty() || p.key.len() > 128 || p.label.len() > 64 || p.unit.len() > 16 {
            return Err(format!("invalid pinned_sensor '{}'", p.key));
        }
    }
    let pin_opt = cfg.lan_pin.as_deref().filter(|p| !p.is_empty());
    if let Some(pin) = pin_opt {
        if !is_valid_lan_pin(pin) {
            return Err("lan_pin must be 4-8 digits".into());
        }
    }
    if cfg.lan_enabled && pin_opt.is_none() {
        return Err("lan_pin (4-8 digits) is required when Allow LAN is enabled".into());
    }
    Ok(())
}

pub fn load_config(path: &Path) -> AppConfig {
    let bak = path.with_extension("json.bak");
    match std::fs::read_to_string(path) {
        Ok(raw) => match serde_json::from_str::<AppConfig>(&raw) {
            Ok(mut cfg) => {
                let mut migrated = false;
                if cfg.layout.ver < 3 {
                    let _ = std::fs::copy(path, &bak);
                    cfg.layout = default_v1_layout();
                    migrated = true;
                }
                if cfg.pinned_sensors.len() > crate::protocol::MAX_S2_ROWS {
                    cfg.pinned_sensors.truncate(crate::protocol::MAX_S2_ROWS);
                }
                if cfg.lan_enabled
                    && !cfg.lan_pin.as_deref().is_some_and(is_valid_lan_pin)
                {
                    tracing::error!(
                        "lan_enabled is true in {} without a valid 4-8 digit lan_pin; disabling LAN mode",
                        path.display()
                    );
                    cfg.lan_enabled = false;
                    migrated = true;
                }
                if let Err(e) = validate_app_config(&cfg) {
                    tracing::warn!(
                        "invalid config in {}: {e}; backing up to {} and using defaults",
                        path.display(),
                        bak.display()
                    );
                    let _ = std::fs::rename(path, &bak);
                    return AppConfig::default();
                }
                if migrated {
                    let _ = save_config(path, &cfg);
                }
                return cfg;
            }
            Err(e) => {
                tracing::warn!(
                    "failed to parse {}: {e}; backing up to {} and using defaults",
                    path.display(),
                    bak.display()
                );
                let _ = std::fs::rename(path, &bak);
            }
        },
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            tracing::warn!("failed to read {}: {e}; using defaults", path.display());
        }
        Err(_) => {}
    }
    AppConfig::default()
}

#[cfg(windows)]
fn atomic_replace(tmp: &Path, dst: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{
        MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
    };
    let tmp_w: Vec<u16> = tmp.as_os_str().encode_wide().chain(Some(0)).collect();
    let dst_w: Vec<u16> = dst.as_os_str().encode_wide().chain(Some(0)).collect();
    let ok = unsafe {
        MoveFileExW(
            tmp_w.as_ptr(),
            dst_w.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if ok == 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(not(windows))]
fn atomic_replace(tmp: &Path, dst: &Path) -> std::io::Result<()> {
    std::fs::rename(tmp, dst)
}

pub fn write_file_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent)?;

    let stem = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("file");
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = parent.join(format!("{stem}.{}.{seq}.tmp", std::process::id()));

    {
        let mut f = std::fs::File::create(&tmp)?;
        if let Err(e) = f.write_all(bytes).and_then(|()| f.sync_all()) {
            drop(f);
            let _ = std::fs::remove_file(&tmp);
            return Err(e);
        }
    }

    if let Err(e) = atomic_replace(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(())
}

pub fn save_config(path: &Path, cfg: &AppConfig) -> std::io::Result<()> {
    let _guard = SAVE_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let data = serde_json::to_string_pretty(cfg)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    write_file_atomic(path, data.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn portable_config_takes_precedence_over_appdata() {
        let uniq = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("esp32_hwm_cfg_{uniq}"));
        let exe_dir = dir.join("exe");
        let app_dir = dir.join("appdata");
        std::fs::create_dir_all(&exe_dir).unwrap();
        std::fs::create_dir_all(&app_dir).unwrap();

        // Without portable file, resolves to appdata
        let p1 = resolve_config_path_with(&exe_dir, Some(&app_dir));
        assert_eq!(p1, app_dir.join("ESP32HardwareMonitor").join("config.json"));

        // With portable file next to exe, resolves to portable
        let portable = exe_dir.join("config.json");
        std::fs::write(&portable, "{}").unwrap();
        let p2 = resolve_config_path_with(&exe_dir, Some(&app_dir));
        assert_eq!(p2, portable);

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn default_config_roundtrips() {
        let cfg = AppConfig::default();
        let raw = serde_json::to_string(&cfg).unwrap();
        let parsed: AppConfig = serde_json::from_str(&raw).unwrap();
        assert_eq!(parsed.baud_rate, 460_800);
        assert_eq!(parsed.pinned_sensors.len(), 12);
        assert_eq!(parsed.layout.bg, "obsidian_gold");
    }

    #[test]
    fn save_config_is_atomic_and_load_backs_up_corrupt() {
        let uniq = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("esp32_hwm_atomic_{uniq}"));
        let cfg_path = dir.join("config.json");

        let mut cfg = AppConfig { bri: 80, ..AppConfig::default() };
        save_config(&cfg_path, &cfg).unwrap();
        cfg.bri = 55;
        save_config(&cfg_path, &cfg).unwrap();
        let loaded = load_config(&cfg_path);
        assert_eq!(loaded.bri, 55);

        // Corrupt file gets backed up to config.json.bak
        std::fs::write(&cfg_path, "{broken json").unwrap();
        let fallback = load_config(&cfg_path);
        assert_eq!(fallback.bri, 100);
        assert!(dir.join("config.json.bak").exists());

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn legacy_config_without_ui_gets_defaults_and_validates_ui() {
        let legacy: AppConfig = serde_json::from_str(r#"{"bri":90}"#).unwrap();
        assert_eq!(legacy.ui, UiSettings::default());
        assert_eq!(legacy.ui.theme, "slate_dark");
        assert_eq!(legacy.ui.density, "comfortable");
        assert_eq!(legacy.ui.bg_scrim, 75);
        assert_eq!(legacy.ui.bg_rev, 0);
        assert_eq!(legacy.ui.corners, "rounded");
        assert_eq!(legacy.ui.card_opacity, 100);

        let bad_theme = UiSettings {
            theme: "neon_purple".into(),
            ..UiSettings::default()
        };
        assert!(validate_ui_settings(&bad_theme).is_err());

        let bad_density = UiSettings {
            density: "huge".into(),
            ..UiSettings::default()
        };
        assert!(validate_ui_settings(&bad_density).is_err());

        let low_scrim = UiSettings {
            bg_scrim: 39,
            ..UiSettings::default()
        };
        assert!(validate_ui_settings(&low_scrim).is_err());

        let high_scrim = UiSettings {
            bg_scrim: 96,
            ..UiSettings::default()
        };
        assert!(validate_ui_settings(&high_scrim).is_err());

        let valid = UiSettings {
            theme: "obsidian_gold".into(),
            density: "compact".into(),
            bg_scrim: 95,
            bg_rev: 2,
            corners: "soft".into(),
            card_opacity: 80,
        };
        assert!(validate_ui_settings(&valid).is_ok());

        let bad_corners = UiSettings {
            corners: "pill".into(),
            ..UiSettings::default()
        };
        assert!(validate_ui_settings(&bad_corners).is_err());

        let low_opacity = UiSettings {
            card_opacity: 54,
            ..UiSettings::default()
        };
        assert!(validate_ui_settings(&low_opacity).is_err());

        let high_opacity = UiSettings {
            card_opacity: 101,
            ..UiSettings::default()
        };
        assert!(validate_ui_settings(&high_opacity).is_err());
    }
}
