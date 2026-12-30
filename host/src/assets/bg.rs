use crate::protocol::is_valid_hex_color;
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{ImageFormat, ImageReader, Limits, Rgb, RgbImage};
use std::io::Cursor;
use std::path::{Path, PathBuf};

pub const BG_WIDTH: u32 = 320;
pub const BG_HEIGHT: u32 = 240;
pub const BG_BIN_SIZE: usize = 12 + (BG_WIDTH as usize) * (BG_HEIGHT as usize) * 2;
pub const MAX_BG_UPLOAD_BYTES: usize = 10 * 1024 * 1024;

pub const WEBUI_BG_MAX_W: u32 = 1920;
pub const WEBUI_BG_MAX_H: u32 = 1080;
const WEBUI_BG_MAX_DECODE_DIM: u32 = 8192;
const WEBUI_BG_MAX_DECODE_ALLOC: u64 = 128 * 1024 * 1024;

// LVGL v9 little-endian lv_image_header_t: magic=0x19, cf=RGB565(0x12), flags=0, w=320, h=240, stride=640, reserved_2=0
const LVGL_BG_HEADER: [u8; 12] = [
    0x19, 0x12, 0x00, 0x00, 0x40, 0x01, 0xF0, 0x00, 0x80, 0x02, 0x00, 0x00,
];

pub fn is_valid_asset_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 24
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
}

pub fn sanitize_bg_name(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    let stem = match trimmed.rsplit_once('.') {
        Some((base, ext)) if !base.is_empty() && ext.len() <= 5 => base,
        _ => trimmed,
    };
    let mut out = String::with_capacity(24);
    let mut prev_sep = false;
    for ch in stem.chars() {
        let low = ch.to_ascii_lowercase();
        if low.is_ascii_lowercase() || low.is_ascii_digit() {
            out.push(low);
            prev_sep = false;
        } else if (low == '-' || low == '_' || low.is_whitespace() || low == '.')
            && !out.is_empty()
            && !prev_sep
        {
            out.push(if low == '-' { '-' } else { '_' });
            prev_sep = true;
        }
        if out.len() >= 24 {
            break;
        }
    }
    let clean = out.trim_matches(|c| c == '_' || c == '-').to_string();
    if !is_valid_asset_name(&clean) {
        return Err("background name must contain at least one letter or digit".into());
    }
    Ok(clean)
}

fn parse_rgb(hex: &str) -> Rgb<u8> {
    if !is_valid_hex_color(hex) {
        return Rgb([0x0F, 0x11, 0x15]);
    }
    let r = u8::from_str_radix(&hex[1..3], 16).unwrap_or(0x0F);
    let g = u8::from_str_radix(&hex[3..5], 16).unwrap_or(0x11);
    let b = u8::from_str_radix(&hex[5..7], 16).unwrap_or(0x15);
    Rgb([r, g, b])
}

/// Converts any supported image into `(lvgl_rgb565_bin, preview_png)`.
pub fn convert_image_to_lvgl_bg(
    bytes: &[u8],
    fit: &str,
    fill_hex: &str,
) -> Result<(Vec<u8>, Vec<u8>), String> {
    if bytes.is_empty() || bytes.len() > MAX_BG_UPLOAD_BYTES {
        return Err(format!(
            "image size must be between 1 byte and {} MiB",
            MAX_BG_UPLOAD_BYTES / (1024 * 1024)
        ));
    }
    let img = image::load_from_memory(bytes).map_err(|e| format!("failed to decode image: {e}"))?;
    let canvas: RgbImage = if fit == "contain" {
        let resized = img.resize(BG_WIDTH, BG_HEIGHT, FilterType::Lanczos3).to_rgb8();
        let bg = parse_rgb(fill_hex);
        let mut out = RgbImage::from_pixel(BG_WIDTH, BG_HEIGHT, bg);
        let ox = (BG_WIDTH.saturating_sub(resized.width())) / 2;
        let oy = (BG_HEIGHT.saturating_sub(resized.height())) / 2;
        for (x, y, px) in resized.enumerate_pixels() {
            out.put_pixel(ox + x, oy + y, *px);
        }
        out
    } else {
        img.resize_to_fill(BG_WIDTH, BG_HEIGHT, FilterType::Lanczos3)
            .to_rgb8()
    };

    let mut bin = Vec::with_capacity(BG_BIN_SIZE);
    bin.extend_from_slice(&LVGL_BG_HEADER);
    for px in canvas.pixels() {
        let r = px[0] as u16;
        let g = px[1] as u16;
        let b = px[2] as u16;
        let rgb565 = ((r & 0xF8) << 8) | ((g & 0xFC) << 3) | (b >> 3);
        bin.extend_from_slice(&rgb565.to_le_bytes());
    }
    debug_assert_eq!(bin.len(), BG_BIN_SIZE);

    let mut png = Vec::new();
    canvas
        .write_to(&mut Cursor::new(&mut png), ImageFormat::Png)
        .map_err(|e| format!("failed to encode preview PNG: {e}"))?;
    Ok((bin, png))
}

pub fn bg_cache_dir(config_path: &Path) -> PathBuf {
    config_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
        .join("backgrounds")
}

pub fn webui_bg_path(config_path: &Path) -> PathBuf {
    config_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
        .join("webui-bg.jpg")
}

/// Decodes an uploaded Web UI wallpaper, enforces decode limits, downscales
/// proportionally to at most 1920x1080 (never upscaling), flattens alpha onto
/// #111318, and re-encodes to JPEG (stripping EXIF and ancillary metadata).
pub fn convert_image_to_webui_bg(bytes: &[u8]) -> Result<Vec<u8>, String> {
    if bytes.is_empty() || bytes.len() > MAX_BG_UPLOAD_BYTES {
        return Err(format!(
            "image size must be between 1 byte and {} MiB",
            MAX_BG_UPLOAD_BYTES / (1024 * 1024)
        ));
    }
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| format!("failed to detect image format: {e}"))?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(WEBUI_BG_MAX_DECODE_DIM);
    limits.max_image_height = Some(WEBUI_BG_MAX_DECODE_DIM);
    limits.max_alloc = Some(WEBUI_BG_MAX_DECODE_ALLOC);
    reader.limits(limits);

    let img = reader
        .decode()
        .map_err(|e| format!("failed to decode image: {e}"))?;
    let scaled = if img.width() > WEBUI_BG_MAX_W || img.height() > WEBUI_BG_MAX_H {
        img.resize(WEBUI_BG_MAX_W, WEBUI_BG_MAX_H, FilterType::Lanczos3)
    } else {
        img
    };

    let rgba = scaled.to_rgba8();
    let (w, h) = rgba.dimensions();
    let mut flat = RgbImage::new(w, h);
    let bg = [0x11u16, 0x13u16, 0x18u16];
    for (x, y, px) in rgba.enumerate_pixels() {
        let a = px[3] as u16;
        let inv = 255 - a;
        let r = ((px[0] as u16 * a) + (bg[0] * inv) + 127) / 255;
        let g = ((px[1] as u16 * a) + (bg[1] * inv) + 127) / 255;
        let b = ((px[2] as u16 * a) + (bg[2] * inv) + 127) / 255;
        flat.put_pixel(x, y, Rgb([r as u8, g as u8, b as u8]));
    }

    let mut out = Vec::new();
    let mut encoder = JpegEncoder::new_with_quality(&mut out, 88);
    encoder
        .encode_image(&flat)
        .map_err(|e| format!("failed to encode JPEG: {e}"))?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_solid_png(w: u32, h: u32, rgb: [u8; 3]) -> Vec<u8> {
        let img = RgbImage::from_pixel(w, h, Rgb(rgb));
        let mut out = Vec::new();
        img.write_to(&mut Cursor::new(&mut out), ImageFormat::Png)
            .expect("encode png");
        out
    }

    #[test]
    fn name_validation_and_sanitization() {
        assert!(is_valid_asset_name("dark_wave-01"));
        assert!(!is_valid_asset_name(""));
        assert!(!is_valid_asset_name("Upper"));
        assert!(!is_valid_asset_name("../bad"));
        assert!(!is_valid_asset_name("a/b"));
        assert!(!is_valid_asset_name(&"a".repeat(25)));

        assert_eq!(sanitize_bg_name("My Cool BG.png").unwrap(), "my_cool_bg");
        assert_eq!(sanitize_bg_name("  neon-grid.webp ").unwrap(), "neon-grid");
        assert!(sanitize_bg_name("...").is_err());
    }

    #[test]
    fn converts_cover_and_contain_with_exact_lvgl_header() {
        let red_png = make_solid_png(640, 240, [255, 0, 0]);
        let (bin, preview) = convert_image_to_lvgl_bg(&red_png, "cover", "#000000").unwrap();
        assert_eq!(bin.len(), BG_BIN_SIZE);
        assert_eq!(&bin[..12], &LVGL_BG_HEADER);
        // Pure red in RGB565 LE = 0xF800 -> [0x00, 0xF8]
        assert_eq!(&bin[12..14], &[0x00, 0xF8]);
        assert!(!preview.is_empty());

        // Tall 100x400 green image in contain mode gets blue sidebars
        let green_png = make_solid_png(100, 400, [0, 255, 0]);
        let (bin2, _) = convert_image_to_lvgl_bg(&green_png, "contain", "#0000FF").unwrap();
        assert_eq!(bin2.len(), BG_BIN_SIZE);
        // Top-left corner pixel is fill color blue (0x001F LE -> [0x1F, 0x00])
        assert_eq!(&bin2[12..14], &[0x1F, 0x00]);
        // Center pixel (x=160, y=120) is pure green (0x07E0 LE -> [0xE0, 0x07])
        let center_off = 12 + (120 * 320 + 160) * 2;
        assert_eq!(&bin2[center_off..center_off + 2], &[0xE0, 0x07]);
    }

    #[test]
    fn webui_bg_downscales_preserves_small_and_strips_exif() {
        // Large image downscales proportionally to fit within 1920x1080
        let big_png = make_solid_png(2400, 1600, [40, 80, 120]);
        let jpg = convert_image_to_webui_bg(&big_png).unwrap();
        let decoded = image::load_from_memory(&jpg).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (1620, 1080));

        // Small image is never upscaled
        let small_png = make_solid_png(640, 360, [20, 30, 40]);
        let small_jpg = convert_image_to_webui_bg(&small_png).unwrap();
        let decoded_small = image::load_from_memory(&small_jpg).unwrap();
        assert_eq!((decoded_small.width(), decoded_small.height()), (640, 360));

        // Re-encoded JPEG contains no EXIF APP1 payload
        let mut with_exif = Vec::with_capacity(small_jpg.len() + 18);
        with_exif.extend_from_slice(&small_jpg[..2]); // SOI
        with_exif.extend_from_slice(&[0xFF, 0xE1, 0x00, 0x10]); // APP1 length 16
        with_exif.extend_from_slice(b"Exif\0\0DUMMYHDR");
        with_exif.extend_from_slice(&small_jpg[2..]);
        let stripped = convert_image_to_webui_bg(&with_exif).unwrap();
        assert!(!stripped.windows(6).any(|w| w == b"Exif\0\0"));

        // Size guards reject empty and > 10 MiB payloads
        assert!(convert_image_to_webui_bg(&[]).is_err());
        let oversized = vec![0u8; MAX_BG_UPLOAD_BYTES + 1];
        assert!(convert_image_to_webui_bg(&oversized).is_err());
    }
}
