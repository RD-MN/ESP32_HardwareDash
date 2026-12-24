use serde::{Deserialize, Serialize, Serializer};
use std::collections::HashMap;

pub const PROTO_VERSION: u8 = 2;
pub const MAX_S1_WIDGETS: usize = 24;
pub const MAX_S2_ROWS: usize = 24;

/// CRC8-MAXIM (poly 0x31, reflected 0x8C, init 0x00, xorout 0x00).
/// Matches firmware/src/protocol/crc8.h byte-for-byte.
pub fn crc8_maxim(data: &[u8]) -> u8 {
    let mut crc: u8 = 0x00;
    for &b in data {
        crc ^= b;
        for _ in 0..8 {
            if crc & 0x01 != 0 {
                crc = (crc >> 1) ^ 0x8C;
            } else {
                crc >>= 1;
            }
        }
    }
    crc
}

/// Serializes `msg` (without a `crc` field) and appends `,"crc":<u8>}` so
/// firmware `verify_frame_crc` hashes the identical JSON bytes after removing `crc`.
pub fn frame_with_crc<T: Serialize>(msg: &T) -> serde_json::Result<String> {
    let raw = serde_json::to_string(msg)?;
    let crc = crc8_maxim(raw.as_bytes());
    let Some(stripped) = raw.strip_suffix('}') else {
        return Err(serde::ser::Error::custom("expected JSON object"));
    };
    Ok(format!("{stripped},\"crc\":{crc}}}"))
}

fn serialize_clean_number<S: Serializer>(val: &f32, ser: S) -> Result<S::Ok, S::Error> {
    if val.fract() == 0.0 && *val >= i64::MIN as f32 && *val <= i64::MAX as f32 {
        ser.serialize_i64(*val as i64)
    } else {
        ser.serialize_f32(*val)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Threshold {
    #[serde(serialize_with = "serialize_clean_number")]
    pub gt: f32,
    pub color: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Widget {
    pub id: String,
    #[serde(rename = "type")]
    pub widget_type: String,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sensor: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fmt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_family: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bold: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub italic: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_bin: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub align: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub track: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vertical: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opa: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius: Option<u8>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub thresholds: Vec<Threshold>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Layout {
    pub ver: u16,
    pub bg: String,
    pub bg_color: String,
    pub widgets: Vec<Widget>,
}

pub fn is_valid_hex_color(s: &str) -> bool {
    s.len() == 7 && s.starts_with('#') && s.as_bytes()[1..].iter().all(|b| b.is_ascii_hexdigit())
}

pub fn validate_layout(layout: &Layout) -> Result<(), String> {
    let valid_bg = matches!(layout.bg.as_str(), "none" | "slate" | "obsidian_gold")
        || layout
            .bg
            .strip_prefix("sd:")
            .is_some_and(crate::assets::bg::is_valid_asset_name);
    if !valid_bg {
        return Err(format!("unsupported background preset '{}'", layout.bg));
    }
    if !is_valid_hex_color(&layout.bg_color) {
        return Err(format!("invalid bg_color '{}'", layout.bg_color));
    }
    if layout.widgets.len() > MAX_S1_WIDGETS {
        return Err(format!(
            "too many widgets ({} > max {})",
            layout.widgets.len(),
            MAX_S1_WIDGETS
        ));
    }
    for w in &layout.widgets {
        if w.id.is_empty() || w.id.len() > 40 {
            return Err(format!("invalid widget id length for '{}'", w.id));
        }
        if !matches!(
            w.widget_type.as_str(),
            "label" | "arc" | "bar" | "sparkline" | "clock" | "panel"
        ) {
            return Err(format!("invalid widget type '{}'", w.widget_type));
        }
        if let Some(f) = w.font {
            if !(8..=64).contains(&f) {
                return Err(format!("unsupported font size {f} (expected 8..=64)"));
            }
        }
        if let Some(ref fam) = w.font_family {
            if fam.len() > 64 || fam.bytes().any(|b| b.is_ascii_control()) {
                return Err(format!("widget '{}' invalid font_family", w.id));
            }
        }
        if let Some(ref fid) = w.font_bin {
            if !crate::assets::bg::is_valid_asset_name(fid) {
                return Err(format!("widget '{}' invalid font_bin '{fid}'", w.id));
            }
        }
        let x_end = w
            .x
            .checked_add(w.w)
            .ok_or_else(|| format!("widget '{}' x+w overflow", w.id))?;
        let y_end = w
            .y
            .checked_add(w.h)
            .ok_or_else(|| format!("widget '{}' y+h overflow", w.id))?;
        if w.x < 0 || w.y < 0 || w.w <= 0 || w.h <= 0 || x_end > 320 || y_end > 226 {
            return Err(format!(
                "widget '{}' ({},{} {}x{}) exceeds 320x226 safe area",
                w.id, w.x, w.y, w.w, w.h
            ));
        }
        if w.sensor.as_deref().is_some_and(|s| s.len() > 128) {
            return Err(format!("widget '{}' sensor name too long", w.id));
        }
        if w.fmt.as_deref().is_some_and(|s| s.len() > 64) {
            return Err(format!("widget '{}' fmt too long", w.id));
        }
        if w.text.as_deref().is_some_and(|s| s.len() > 64) {
            return Err(format!("widget '{}' text too long", w.id));
        }
        if let Some(a) = w.align.as_deref() {
            if !matches!(a, "left" | "center" | "right") {
                return Err(format!("widget '{}' invalid align '{a}'", w.id));
            }
        }
        if let Some(c) = w.color.as_deref() {
            if !is_valid_hex_color(c) {
                return Err(format!("widget '{}' invalid color '{c}'", w.id));
            }
        }
        if let Some(c) = w.track.as_deref() {
            if !is_valid_hex_color(c) {
                return Err(format!("widget '{}' invalid track color '{c}'", w.id));
            }
        }
        if w.border.is_some_and(|b| b > 16) {
            return Err(format!("widget '{}' border must be <= 16", w.id));
        }
        if w.radius.is_some_and(|r| r > 64) {
            return Err(format!("widget '{}' radius must be <= 64", w.id));
        }
        if w.width.is_some_and(|lw| !(1..=64).contains(&lw)) {
            return Err(format!("widget '{}' width must be 1..=64", w.id));
        }
        if let (Some(min), Some(max)) = (w.min, w.max) {
            if min >= max {
                return Err(format!("widget '{}' min must be < max", w.id));
            }
        }
        if w.thresholds.len() > 8 {
            return Err(format!("widget '{}' has too many thresholds", w.id));
        }
        for th in &w.thresholds {
            if !th.gt.is_finite() {
                return Err(format!("widget '{}' threshold gt must be finite", w.id));
            }
            if !is_valid_hex_color(&th.color) {
                return Err(format!(
                    "widget '{}' invalid threshold color '{}'",
                    w.id, th.color
                ));
            }
        }
    }
    Ok(())
}

pub fn default_v1_layout() -> Layout {
    serde_json::from_str(
        r##"{
  "ver": 3,
  "bg": "obsidian_gold",
  "bg_color": "#0F1115",
  "widgets": [
    {"id":"w_cpu_title","type":"label","x":58,"y":5,"w":54,"h":20,"text":"CPU","font":18,"align":"center","color":"#00A0FF"},
    {"id":"w_gpu_title","type":"label","x":206,"y":4,"w":54,"h":20,"text":"GPU","font":18,"align":"center","color":"#00A0FF"},
    {"id":"w_fps","type":"label","x":120,"y":12,"w":84,"h":22,"sensor":"fps","fmt":"{} FPS","font":20,"align":"center","color":"#ff0000"},
    {"id":"w_cpu_temp","type":"label","x":1,"y":5,"w":60,"h":20,"sensor":"cpu_temp","fmt":"{:.1}°C","font":18,"align":"left","color":"#FFFFFF","thresholds":[{"gt":75,"color":"#FF0000"},{"gt":65,"color":"#FFFF00"}]},
    {"id":"w_gpu_temp","type":"label","x":256,"y":5,"w":60,"h":20,"sensor":"gpu_temp","fmt":"{:.1}°C","font":18,"align":"right","color":"#FFFFFF","thresholds":[{"gt":70,"color":"#FF0000"},{"gt":60,"color":"#FFFF00"}]},
    {"id":"w_cpu_bar","type":"bar","x":12,"y":34,"w":10,"h":80,"sensor":"cpu_temp","min":0,"max":100,"vertical":true,"color":"#00FFFF","track":"#333A45","thresholds":[{"gt":75,"color":"#FF0000"},{"gt":65,"color":"#FFFF00"}]},
    {"id":"w_gpu_bar","type":"bar","x":298,"y":34,"w":10,"h":80,"sensor":"gpu_temp","min":0,"max":100,"vertical":true,"color":"#00FFFF","track":"#333A45","thresholds":[{"gt":70,"color":"#FF0000"},{"gt":60,"color":"#FFFF00"}]},
    {"id":"w_cpu_arc","type":"arc","x":38,"y":28,"w":84,"h":84,"sensor":"cpu_percent","min":0,"max":100,"width":10,"color":"#00A0FF","track":"#515151"},
    {"id":"w_gpu_arc","type":"arc","x":198,"y":28,"w":84,"h":84,"sensor":"gpu_percent","min":0,"max":100,"width":10,"color":"#00A0FF","track":"#515151"},
    {"id":"w_cpu_pct","type":"label","x":46,"y":59,"w":68,"h":22,"sensor":"cpu_percent","fmt":"{}%","font":18,"align":"center","color":"#00A0FF"},
    {"id":"w_gpu_pct","type":"label","x":206,"y":59,"w":68,"h":22,"sensor":"gpu_percent","fmt":"{}%","font":18,"align":"center","color":"#00A0FF"},
    {"id":"w_cpu_w","type":"label","x":38,"y":108,"w":84,"h":22,"sensor":"cpu_watt","fmt":"{} W","font":20,"align":"center","color":"#00A0FF"},
    {"id":"w_gpu_w","type":"label","x":198,"y":108,"w":84,"h":22,"sensor":"gpu_watt","fmt":"{} W","font":20,"align":"center","color":"#00A0FF"},
    {"id":"w_slot1","type":"label","x":10,"y":138,"w":144,"h":20,"sensor":"slot1","fmt":"{}","font":18,"align":"left","color":"#FF9200"},
    {"id":"w_slot2","type":"label","x":166,"y":138,"w":144,"h":20,"sensor":"slot2","fmt":"{}","font":18,"align":"right","color":"#FF9200"},
    {"id":"w_slot3","type":"label","x":10,"y":160,"w":152,"h":20,"sensor":"slot3","fmt":"{}","font":18,"align":"left","color":"#00FF86"},
    {"id":"w_slot4","type":"label","x":162,"y":160,"w":148,"h":20,"sensor":"slot4","fmt":"{}","font":18,"align":"right","color":"#ff0000"},
    {"id":"w_slot5","type":"label","x":10,"y":182,"w":152,"h":20,"sensor":"slot5","fmt":"{}","font":18,"align":"left","color":"#00FF86"},
    {"id":"w_slot6","type":"label","x":10,"y":204,"w":152,"h":20,"sensor":"slot6","fmt":"{}","font":18,"align":"left","color":"#FF9200"},
    {"id":"w_clock","type":"clock","x":196,"y":182,"w":114,"h":40,"font":36,"align":"right","color":"#0040ff"}
  ]
}"##,
    )
    .expect("valid built-in v3 default layout")
}

#[derive(Debug, Clone, Serialize)]
pub struct HelloMsg {
    pub t: &'static str,
    pub v: u8,
    pub ts: u64,
    pub tz: i32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct HelloAck {
    pub t: String,
    pub v: u8,
    pub fw: String,
    pub board: String,
    pub scr: u8,
    pub sd: bool,
    pub sd_mb: u32,
    pub layout_ver: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Screen3Data {
    pub nic: String,
    pub down: u64,
    pub up: u64,
    pub down_pk: u64,
    pub up_pk: u64,
    pub unit: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct TickMsg<'a> {
    pub t: &'static str,
    pub ts: u64,
    pub tz: i32,
    #[serde(skip_serializing_if = "HashMap::is_empty")]
    pub s1: &'a HashMap<String, serde_json::Value>,
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    pub s2: &'a [[String; 2]],
    pub s3: &'a Screen3Data,
    pub sd: [serde_json::Value; 11],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScrMsg {
    pub t: String,
    pub id: u8,
}

#[derive(Debug, Clone, Serialize)]
pub struct LayoutSetMsg<'a> {
    pub t: &'static str,
    pub seq: u16,
    pub save: bool,
    pub layout: &'a Layout,
}

#[derive(Debug, Clone, Serialize)]
pub struct LayoutResetMsg {
    pub t: &'static str,
    pub seq: u16,
}

#[derive(Debug, Clone, Serialize)]
pub struct CfgSetMsg {
    pub t: &'static str,
    pub seq: u16,
    pub baud: u32,
    pub dim_sec: u16,
    pub off_sec: u16,
    pub bri: u8,
    pub dim_bri: u8,
    pub sd_sec: u16,
}

#[derive(Debug, Clone, Serialize)]
pub struct SdLsMsg {
    pub t: &'static str,
}

#[derive(Debug, Clone, Serialize)]
pub struct SdWipeMsg {
    pub t: &'static str,
    pub seq: u16,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct SdFileEntry {
    pub n: String,
    pub b: u64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SdLsRes {
    pub t: String,
    pub sd: bool,
    #[serde(default)]
    pub files: Vec<SdFileEntry>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SdGetMsg<'a> {
    pub t: &'static str,
    pub f: &'a str,
    pub off: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tail: Option<u32>,
    pub seq: u16,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SdChunkMsg {
    pub t: String,
    pub seq: u16,
    pub off: u64,
    #[serde(default)]
    pub sz: Option<u64>,
    pub d: String,
    pub crc: u8,
}

#[derive(Debug, Clone, Serialize)]
pub struct BgLsMsg {
    pub t: &'static str,
}

#[derive(Debug, Clone, Deserialize)]
pub struct BgLsRes {
    pub t: String,
    pub sd: bool,
    #[serde(default)]
    pub items: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BgPutStartMsg<'a> {
    pub t: &'static str,
    pub seq: u16,
    pub name: &'a str,
    pub size: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct BgPutChunkMsg<'a> {
    pub t: &'static str,
    pub seq: u16,
    pub off: usize,
    pub d: &'a str,
}

#[derive(Debug, Clone, Serialize)]
pub struct BgPutEndMsg<'a> {
    pub t: &'static str,
    pub seq: u16,
    pub name: &'a str,
}

#[derive(Debug, Clone, Serialize)]
pub struct BgDelMsg<'a> {
    pub t: &'static str,
    pub seq: u16,
    pub name: &'a str,
}

#[derive(Debug, Clone, Serialize)]
pub struct FontLsMsg {
    pub t: &'static str,
}

#[derive(Debug, Clone, Deserialize)]
pub struct FontLsRes {
    pub t: String,
    #[serde(default)]
    pub ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct FontPutStartMsg<'a> {
    pub t: &'static str,
    pub seq: u16,
    pub id: &'a str,
    pub size: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct FontPutChunkMsg<'a> {
    pub t: &'static str,
    pub seq: u16,
    pub off: usize,
    pub d: &'a str,
}

#[derive(Debug, Clone, Serialize)]
pub struct FontPutEndMsg<'a> {
    pub t: &'static str,
    pub seq: u16,
    pub id: &'a str,
}

#[derive(Debug, Clone, Serialize)]
pub struct FontPruneMsg<'a> {
    pub t: &'static str,
    pub seq: u16,
    pub keep: &'a [String],
}

#[derive(Debug, Clone, Deserialize)]
pub struct AckMsg {
    pub t: String,
    #[serde(default)]
    pub seq: u16,
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub err: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc8_maxim_vectors() {
        assert_eq!(crc8_maxim(b""), 0x00);
        assert_eq!(crc8_maxim(b"123456789"), 0xA1);
    }

    #[test]
    fn frame_with_crc_roundtrip() {
        let cfg = CfgSetMsg {
            t: "cfg_set",
            seq: 7,
            baud: 460_800,
            dim_sec: 30,
            off_sec: 60,
            bri: 100,
            dim_bri: 15,
            sd_sec: 5,
        };
        let framed = frame_with_crc(&cfg).unwrap();
        let val: serde_json::Value = serde_json::from_str(&framed).unwrap();
        let got_crc = val.get("crc").unwrap().as_u64().unwrap() as u8;
        // ArduinoJson preserves insertion order on parse + remove("crc"), matching struct order
        let expected_raw = serde_json::to_string(&cfg).unwrap();
        assert_eq!(got_crc, crc8_maxim(expected_raw.as_bytes()));
    }

    #[test]
    fn default_layout_is_valid_and_clean_threshold_numbers() {
        let layout = default_v1_layout();
        assert!(validate_layout(&layout).is_ok());
        assert!(layout.widgets.len() <= MAX_S1_WIDGETS);
        let framed = frame_with_crc(&LayoutSetMsg {
            t: "layout_set",
            seq: 1,
            save: true,
            layout: &layout,
        })
        .unwrap();
        // Whole numbers must not emit `.0` so raw slice CRC8 matches
        assert!(framed.contains(r#""gt":75,"#));
        assert!(!framed.contains(r#""gt":75.0"#));

        // Verify firmware's zero-stack raw prefix + '}' CRC8 calculation
        let tag_pos = framed.rfind(",\"crc\":").unwrap();
        let mut stripped = framed.as_bytes()[..tag_pos].to_vec();
        stripped.push(b'}');
        let got_crc = framed[tag_pos + 7..framed.len() - 1].parse::<u8>().unwrap();
        assert_eq!(got_crc, crc8_maxim(&stripped));
    }

    #[test]
    fn validate_layout_rejects_overflow_and_invalid_fields() {
        let mut l = default_v1_layout();
        l.widgets[0].x = i32::MAX;
        l.widgets[0].w = 10;
        assert!(validate_layout(&l).is_err());

        let mut l = default_v1_layout();
        l.widgets[0].y = i32::MAX;
        l.widgets[0].h = 10;
        assert!(validate_layout(&l).is_err());

        let mut l = default_v1_layout();
        l.bg_color = "red".into();
        assert!(validate_layout(&l).is_err());

        let mut l = default_v1_layout();
        l.widgets[0].min = Some(100);
        l.widgets[0].max = Some(100);
        assert!(validate_layout(&l).is_err());

        let mut l = default_v1_layout();
        l.widgets[0].thresholds.push(Threshold {
            gt: f32::NAN,
            color: "#FF0000".into(),
        });
        assert!(validate_layout(&l).is_err());

        let mut l = default_v1_layout();
        l.widgets[0].sensor = Some("s".repeat(90));
        assert!(validate_layout(&l).is_ok());

        let mut l = default_v1_layout();
        l.widgets[0].sensor = Some("s".repeat(129));
        assert!(validate_layout(&l).is_err());
    }
}
