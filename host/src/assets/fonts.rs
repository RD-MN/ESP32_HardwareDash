use crate::assets::bg::is_valid_asset_name;
use crate::protocol::Layout;
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub const MAX_FONT_BIN_BYTES: usize = 160 * 1024;

pub const CURATED_WINDOWS_FONTS: &[&str] = &[
    "Segoe UI",
    "Consolas",
    "Cascadia Code",
    "Cascadia Mono",
    "Arial",
    "Bahnschrift",
    "Calibri",
    "Cambria",
    "Candara",
    "Comic Sans MS",
    "Corbel",
    "Courier New",
    "Franklin Gothic Medium",
    "Gabriola",
    "Georgia",
    "Impact",
    "Ink Free",
    "Lucida Console",
    "Palatino Linotype",
    "Segoe Print",
    "Segoe Script",
    "Tahoma",
    "Times New Roman",
    "Trebuchet MS",
    "Verdana",
];

#[derive(Debug, Clone, Default, Serialize)]
pub struct FontFaces {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub regular: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bold: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub italic: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bold_italic: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct FontFamilyInfo {
    pub id: String,
    pub name: String,
    pub curated: bool,
    pub faces: FontFaces,
}

#[derive(Debug, Clone)]
struct FaceEntry {
    path: PathBuf,
    is_otf: bool,
}

#[derive(Debug, Default)]
struct FamilyRecord {
    id: String,
    name: String,
    curated: bool,
    regular: Option<String>,
    bold: Option<String>,
    italic: Option<String>,
    bold_italic: Option<String>,
}

pub struct FontCatalog {
    items: Vec<FontFamilyInfo>,
    by_id: HashMap<String, FontFaces>,
    face_paths: HashMap<String, FaceEntry>,
    bin_cache: Mutex<HashMap<String, Vec<u8>>>,
}

pub type FontBinList = Vec<(String, Vec<u8>)>;

impl FontCatalog {
    #[cfg(test)]
    pub fn empty() -> Self {
        Self {
            items: Vec::new(),
            by_id: HashMap::new(),
            face_paths: HashMap::new(),
            bin_cache: Mutex::new(HashMap::new()),
        }
    }

    pub fn scan_system() -> Self {
        let mut dirs = Vec::new();
        if let Ok(windir) = std::env::var("WINDIR") {
            dirs.push(PathBuf::from(windir).join("Fonts"));
        } else {
            dirs.push(PathBuf::from(r"C:\Windows\Fonts"));
        }
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            dirs.push(PathBuf::from(local).join("Microsoft").join("Windows").join("Fonts"));
        }
        Self::scan_dirs(&dirs)
    }

    pub fn scan_dirs(dirs: &[PathBuf]) -> Self {
        let curated_rank: HashMap<String, usize> = CURATED_WINDOWS_FONTS
            .iter()
            .enumerate()
            .map(|(i, name)| (sanitize_family_id(name), i))
            .collect();

        let mut families: BTreeMap<String, FamilyRecord> = BTreeMap::new();
        let mut face_paths: HashMap<String, FaceEntry> = HashMap::new();

        for dir in dirs {
            let Ok(rd) = std::fs::read_dir(dir) else {
                continue;
            };
            for entry in rd.flatten() {
                let path = entry.path();
                let ext = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|s| s.to_ascii_lowercase());
                let is_otf = match ext.as_deref() {
                    Some("ttf") => false,
                    Some("otf") => true,
                    _ => continue,
                };
                let Some((family, subfamily)) = read_sfnt_names_from_file(&path) else {
                    continue;
                };
                let fam_trim = family.trim();
                if fam_trim.is_empty()
                    || fam_trim.starts_with('@')
                    || fam_trim.to_ascii_lowercase().contains("symbol")
                    || fam_trim.to_ascii_lowercase().contains("wingdings")
                    || fam_trim.to_ascii_lowercase().contains("webdings")
                    || fam_trim.to_ascii_lowercase().contains("marlett")
                    || fam_trim.to_ascii_lowercase().contains("emoji")
                {
                    continue;
                }
                let id = sanitize_family_id(fam_trim);
                if id.is_empty() || id == "montserrat" {
                    continue;
                }

                let sub_low = subfamily.to_ascii_lowercase();
                let is_bold = sub_low.contains("bold")
                    || sub_low.contains("semibold")
                    || sub_low.contains("demibold")
                    || sub_low.contains("black")
                    || sub_low.contains("heavy");
                let is_italic = sub_low.contains("italic") || sub_low.contains("oblique");
                let slot = match (is_bold, is_italic) {
                    (false, false) => "r",
                    (true, false) => "b",
                    (false, true) => "i",
                    (true, true) => "bi",
                };
                let face_key = format!("{id}__{slot}");

                let rec = families.entry(id.clone()).or_insert_with(|| FamilyRecord {
                    id: id.clone(),
                    name: fam_trim.to_string(),
                    curated: curated_rank.contains_key(&id),
                    ..FamilyRecord::default()
                });

                let target = match slot {
                    "r" => &mut rec.regular,
                    "b" => &mut rec.bold,
                    "i" => &mut rec.italic,
                    _ => &mut rec.bold_italic,
                };
                // Prefer regular TTF over variable/alternate weight names when already filled
                let exact_match = matches!(
                    sub_low.trim(),
                    "regular" | "normal" | "book" | "bold" | "italic" | "bold italic"
                );
                if target.is_none() || exact_match {
                    *target = Some(face_key.clone());
                    face_paths.insert(face_key, FaceEntry { path, is_otf });
                }
            }
        }

        let mut items: Vec<FontFamilyInfo> = families
            .into_values()
            .filter(|r| {
                r.regular.is_some()
                    || r.bold.is_some()
                    || r.italic.is_some()
                    || r.bold_italic.is_some()
            })
            .map(|r| FontFamilyInfo {
                id: r.id,
                name: r.name,
                curated: r.curated,
                faces: FontFaces {
                    regular: r.regular,
                    bold: r.bold,
                    italic: r.italic,
                    bold_italic: r.bold_italic,
                },
            })
            .collect();

        items.sort_by(|a, b| match (a.curated, b.curated) {
            (true, false) => std::cmp::Ordering::Less,
            (false, true) => std::cmp::Ordering::Greater,
            (true, true) => {
                let ra = curated_rank.get(&a.id).copied().unwrap_or(usize::MAX);
                let rb = curated_rank.get(&b.id).copied().unwrap_or(usize::MAX);
                ra.cmp(&rb).then_with(|| a.name.cmp(&b.name))
            }
            (false, false) => a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()),
        });

        let by_id = items
            .iter()
            .map(|it| (it.id.clone(), it.faces.clone()))
            .collect();

        Self {
            items,
            by_id,
            face_paths,
            bin_cache: Mutex::new(HashMap::new()),
        }
    }

    pub fn list(&self) -> &[FontFamilyInfo] {
        &self.items
    }

    pub fn get_face_file(&self, face_key: &str) -> Option<(PathBuf, &'static str)> {
        let entry = self.face_paths.get(face_key)?;
        let mime = if entry.is_otf { "font/otf" } else { "font/ttf" };
        Some((entry.path.clone(), mime))
    }

    fn resolve_face(
        &self,
        family_id: &str,
        bold: bool,
        italic: bool,
    ) -> Option<(PathBuf, bool, bool)> {
        let faces = self
            .by_id
            .get(family_id)
            .or_else(|| self.by_id.get("segoe_ui"))
            .or_else(|| self.by_id.get("arial"))
            .or_else(|| self.items.first().map(|f| &f.faces))?;

        let (key, synth_bold, synth_italic) = match (bold, italic) {
            (true, true) => {
                if let Some(k) = faces.bold_italic.as_deref() {
                    (k, false, false)
                } else if let Some(k) = faces.bold.as_deref() {
                    (k, false, true)
                } else if let Some(k) = faces.italic.as_deref() {
                    (k, true, false)
                } else {
                    (faces.regular.as_deref()?, true, true)
                }
            }
            (true, false) => {
                if let Some(k) = faces.bold.as_deref() {
                    (k, false, false)
                } else if let Some(k) = faces.regular.as_deref() {
                    (k, true, false)
                } else if let Some(k) = faces.bold_italic.as_deref() {
                    (k, false, false)
                } else {
                    (faces.italic.as_deref()?, true, false)
                }
            }
            (false, true) => {
                if let Some(k) = faces.italic.as_deref() {
                    (k, false, false)
                } else if let Some(k) = faces.regular.as_deref() {
                    (k, false, true)
                } else if let Some(k) = faces.bold_italic.as_deref() {
                    (k, false, false)
                } else {
                    (faces.bold.as_deref()?, false, true)
                }
            }
            (false, false) => {
                let k = faces
                    .regular
                    .as_deref()
                    .or(faces.bold.as_deref())
                    .or(faces.italic.as_deref())
                    .or(faces.bold_italic.as_deref())?;
                (k, false, false)
            }
        };

        let entry = self.face_paths.get(key)?;
        Some((entry.path.clone(), synth_bold, synth_italic))
    }

    /// Resolves every label/clock widget in `layout` to either built-in Montserrat (`font_bin = None`)
    /// or a deterministic LittleFS binfont ID, returning `(resolved_layout, needed_bins)`.
    pub fn prepare_layout(&self, layout: &Layout) -> Result<(Layout, FontBinList), String> {
        let mut resolved = layout.clone();
        let mut needed: HashMap<String, Vec<u8>> = HashMap::new();

        for w in &mut resolved.widgets {
            if w.widget_type != "label" && w.widget_type != "clock" {
                w.font_bin = None;
                continue;
            }
            let size = w
                .font
                .unwrap_or(if w.widget_type == "clock" { 36 } else { 14 })
                .clamp(8, 64);
            let bold = w.bold.unwrap_or(false);
            let italic = w.italic.unwrap_or(false);
            let fam = w.font_family.as_deref().unwrap_or("").trim();
            let is_builtin_size = matches!(size, 12 | 14 | 16 | 18 | 20 | 22 | 28 | 36);

            if (fam.is_empty() || fam == "montserrat") && !bold && !italic && is_builtin_size {
                w.font_bin = None;
                continue;
            }

            let target_fam = if fam.is_empty() || fam == "montserrat" {
                if self.by_id.contains_key("segoe_ui") {
                    "segoe_ui"
                } else if self.by_id.contains_key("arial") {
                    "arial"
                } else {
                    self.items.first().map(|f| f.id.as_str()).unwrap_or("")
                }
            } else {
                fam
            };

            if target_fam.is_empty() {
                w.font_bin = None;
                continue;
            }

            let id = font_bin_id(target_fam, size, bold, italic);
            debug_assert!(is_valid_asset_name(&id));
            if !needed.contains_key(&id) {
                let cached = self.bin_cache.lock().ok().and_then(|c| c.get(&id).cloned());
                let bin = if let Some(b) = cached {
                    b
                } else {
                    let Some((path, synth_bold, synth_italic)) =
                        self.resolve_face(target_fam, bold, italic)
                    else {
                        w.font_bin = None;
                        continue;
                    };
                    let ttf = std::fs::read(&path)
                        .map_err(|e| format!("failed to read font {}: {e}", path.display()))?;
                    let generated = encode_lvgl_binfont(&ttf, size, synth_bold, synth_italic)?;
                    if let Ok(mut c) = self.bin_cache.lock() {
                        if c.len() > 64 {
                            c.clear();
                        }
                        c.insert(id.clone(), generated.clone());
                    }
                    generated
                };
                needed.insert(id.clone(), bin);
            }
            w.font_bin = Some(id);
        }

        Ok((resolved, needed.into_iter().collect()))
    }
}

pub fn sanitize_family_id(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut prev_sep = false;
    for ch in raw.chars() {
        let low = ch.to_ascii_lowercase();
        if low.is_ascii_lowercase() || low.is_ascii_digit() {
            out.push(low);
            prev_sep = false;
        } else if !out.is_empty() && !prev_sep {
            out.push('_');
            prev_sep = true;
        }
        if out.len() >= 48 {
            break;
        }
    }
    out.trim_matches('_').to_string()
}

pub fn font_bin_id(family: &str, size: u8, bold: bool, italic: bool) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let key = format!(
        "{}|{}|{}|{}",
        family.to_ascii_lowercase(),
        size,
        bold as u8,
        italic as u8
    );
    for &b in key.as_bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("f_{:010x}", h & 0xFF_FFFF_FFFF)
}

fn read_u16_be(data: &[u8], off: usize) -> Option<u16> {
    Some(u16::from_be_bytes([*data.get(off)?, *data.get(off + 1)?]))
}

fn read_u32_be(data: &[u8], off: usize) -> Option<u32> {
    Some(u32::from_be_bytes([
        *data.get(off)?,
        *data.get(off + 1)?,
        *data.get(off + 2)?,
        *data.get(off + 3)?,
    ]))
}

fn parse_name_table(name_buf: &[u8]) -> Option<(String, String)> {
    let count = read_u16_be(name_buf, 2)? as usize;
    let str_storage = read_u16_be(name_buf, 4)? as usize;

    let mut fam1 = None;
    let mut sub2 = None;
    let mut fam16 = None;
    let mut sub17 = None;

    for i in 0..count {
        let rec = 6 + i * 12;
        let platform = read_u16_be(name_buf, rec)?;
        let encoding = read_u16_be(name_buf, rec + 2)?;
        let lang = read_u16_be(name_buf, rec + 4)?;
        let name_id = read_u16_be(name_buf, rec + 6)?;
        let len = read_u16_be(name_buf, rec + 8)? as usize;
        let off = read_u16_be(name_buf, rec + 10)? as usize;
        if !matches!(name_id, 1 | 2 | 16 | 17) {
            continue;
        }
        let start = str_storage.checked_add(off)?;
        let end = start.checked_add(len)?;
        let Some(slice) = name_buf.get(start..end) else {
            continue;
        };
        let is_win_en = platform == 3 && encoding == 1 && (lang == 0x0409 || lang == 0);
        let is_win_any = platform == 3 && encoding == 1;
        let is_mac = platform == 1 && encoding == 0 && lang == 0;
        if !(is_win_en || is_win_any || is_mac) {
            continue;
        }

        let decoded = if platform == 3 {
            let u16s: Vec<u16> = slice
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| u16::from_be_bytes([c[0], c[1]]))
                .collect();
            String::from_utf16(&u16s).ok()
        } else {
            Some(slice.iter().map(|&b| b as char).collect())
        };
        let Some(txt) = decoded.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) else {
            continue;
        };

        let slot = match name_id {
            1 => &mut fam1,
            2 => &mut sub2,
            16 => &mut fam16,
            _ => &mut sub17,
        };
        if slot.is_none() || is_win_en {
            *slot = Some(txt);
        }
    }

    let family = fam16.or(fam1)?;
    let subfamily = sub17.or(sub2).unwrap_or_else(|| "Regular".into());
    Some((family, subfamily))
}

fn read_sfnt_names_from_file(path: &Path) -> Option<(String, String)> {
    const MAX_NAME_TABLE_BYTES: usize = 256 * 1024;
    let mut f = std::fs::File::open(path).ok()?;
    let mut hdr = [0u8; 12];
    f.read_exact(&mut hdr).ok()?;
    let sfnt = read_u32_be(&hdr, 0)?;
    if !matches!(sfnt, 0x0001_0000 | 0x4F54_544F | 0x7472_7565) {
        return None;
    }
    let num_tables = read_u16_be(&hdr, 4)? as usize;
    if num_tables == 0 || num_tables > 256 {
        return None;
    }
    let mut dir = vec![0u8; num_tables * 16];
    f.read_exact(&mut dir).ok()?;
    let mut name_loc: Option<(u32, usize)> = None;
    for i in 0..num_tables {
        let rec = i * 16;
        if dir.get(rec..rec + 4)? == b"name" {
            let off = read_u32_be(&dir, rec + 8)?;
            let len = read_u32_be(&dir, rec + 12)? as usize;
            if (6..=MAX_NAME_TABLE_BYTES).contains(&len) {
                name_loc = Some((off, len));
            }
            break;
        }
    }
    let (name_off, name_len) = name_loc?;
    f.seek(SeekFrom::Start(name_off as u64)).ok()?;
    let mut name_buf = vec![0u8; name_len];
    f.read_exact(&mut name_buf).ok()?;
    parse_name_table(&name_buf)
}

struct GlyphBin {
    adv_12_4: u16,
    ofs_x: i8,
    ofs_y: i8,
    box_w: u8,
    box_h: u8,
    packed_4bpp: Vec<u8>,
}

fn apply_synth_styles(
    mut w: usize,
    h: usize,
    mut bmp: Vec<u8>,
    mut adv: f32,
    synth_bold: bool,
    synth_italic: bool,
) -> (usize, usize, Vec<u8>, f32) {
    if w == 0 || h == 0 {
        return (0, 0, Vec::new(), adv);
    }

    if synth_bold {
        let nw = w + 1;
        let mut nb = vec![0u8; nw * h];
        for y in 0..h {
            for x in 0..w {
                let v = bmp[y * w + x];
                if v > nb[y * nw + x] {
                    nb[y * nw + x] = v;
                }
                if v > nb[y * nw + x + 1] {
                    nb[y * nw + x + 1] = v;
                }
            }
        }
        w = nw;
        bmp = nb;
        adv += 1.0;
    }

    if synth_italic {
        let max_shear = ((h as f32) * 0.22).round() as usize;
        let nw = w + max_shear;
        let mut nb = vec![0u8; nw * h];
        for y in 0..h {
            let y_from_bottom = h - 1 - y;
            let shift = ((y_from_bottom as f32) * 0.22).round() as usize;
            for x in 0..w {
                let dst = y * nw + x + shift;
                if dst < nb.len() {
                    nb[dst] = bmp[y * w + x];
                }
            }
        }
        w = nw;
        bmp = nb;
    }

    (w, h, bmp, adv)
}

fn pack_4bpp(alpha_8bpp: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(alpha_8bpp.len().div_ceil(2));
    let mut i = 0;
    while i < alpha_8bpp.len() {
        let hi = alpha_8bpp[i] >> 4;
        let lo = if i + 1 < alpha_8bpp.len() {
            alpha_8bpp[i + 1] >> 4
        } else {
            0
        };
        out.push((hi << 4) | lo);
        i += 2;
    }
    out
}

/// Encodes a TTF/OTF buffer into an uncompressed 4-bpp LVGL 9.6.1 binary font (`lv_binfont_loader.c`).
pub fn encode_lvgl_binfont(
    ttf_bytes: &[u8],
    size_px: u8,
    synth_bold: bool,
    synth_italic: bool,
) -> Result<Vec<u8>, String> {
    let px = (size_px.clamp(8, 64)) as f32;
    let font = fontdue::Font::from_bytes(ttf_bytes, fontdue::FontSettings::default())
        .map_err(|e| format!("fontdue parse error: {e}"))?;

    let mut codepoints: Vec<char> = (0x20u8..=0x7Eu8).map(|b| b as char).collect();
    codepoints.push('\u{00B0}'); // degree symbol ° (gid 96)
    codepoints.push('\u{00B7}'); // middle dot · (gid 97)

    let metrics = font.horizontal_line_metrics(px);
    let mut ascent: i32 = metrics
        .map(|m| m.ascent.ceil() as i32)
        .unwrap_or_else(|| (px * 0.85).ceil() as i32)
        .max(1);
    let mut descent: i32 = metrics
        .map(|m| m.descent.floor() as i32)
        .unwrap_or_else(|| -(px * 0.2).ceil() as i32)
        .min(0);
    let mut min_y: i32 = descent;
    let mut max_y: i32 = ascent;

    let mut glyphs: Vec<GlyphBin> = Vec::with_capacity(codepoints.len() + 1);
    // gid 0 = empty placeholder
    glyphs.push(GlyphBin {
        adv_12_4: 0,
        ofs_x: 0,
        ofs_y: 0,
        box_w: 0,
        box_h: 0,
        packed_4bpp: Vec::new(),
    });

    for ch in &codepoints {
        let (gm, raw_bmp) = font.rasterize(*ch, px);
        let (w, h, bmp, adv) = apply_synth_styles(
            gm.width,
            gm.height,
            raw_bmp,
            gm.advance_width,
            synth_bold,
            synth_italic,
        );
        let adv_12_4 = (adv * 16.0).round().clamp(0.0, u16::MAX as f32) as u16;
        if w == 0 || h == 0 || w > u8::MAX as usize || h > u8::MAX as usize {
            glyphs.push(GlyphBin {
                adv_12_4,
                ofs_x: 0,
                ofs_y: 0,
                box_w: 0,
                box_h: 0,
                packed_4bpp: Vec::new(),
            });
            continue;
        }
        let oy = gm.ymin.clamp(i8::MIN as i32, i8::MAX as i32);
        let ox = gm.xmin.clamp(i8::MIN as i32, i8::MAX as i32);
        min_y = min_y.min(oy);
        max_y = max_y.max(oy + h as i32);
        ascent = ascent.max(oy + h as i32);
        descent = descent.min(oy);
        glyphs.push(GlyphBin {
            adv_12_4,
            ofs_x: ox as i8,
            ofs_y: oy as i8,
            box_w: w as u8,
            box_h: h as u8,
            packed_4bpp: pack_4bpp(&bmp),
        });
    }

    let loca_count = glyphs.len() as u32;
    let mut out = Vec::with_capacity(4096);

    // 1. head section (48 bytes total: len(4) + "head"(4) + font_header_bin_t(40))
    out.extend_from_slice(&48u32.to_le_bytes());
    out.extend_from_slice(b"head");
    out.extend_from_slice(&1u32.to_le_bytes()); // version
    out.extend_from_slice(&3u16.to_le_bytes()); // tables_count (cmap, loca, glyf)
    out.extend_from_slice(&(size_px as u16).to_le_bytes());
    out.extend_from_slice(&(ascent.clamp(1, u16::MAX as i32) as u16).to_le_bytes());
    out.extend_from_slice(&(descent.clamp(i16::MIN as i32, 0) as i16).to_le_bytes());
    out.extend_from_slice(&(ascent.clamp(1, u16::MAX as i32) as u16).to_le_bytes()); // typo_ascent
    out.extend_from_slice(&(descent.clamp(i16::MIN as i32, 0) as i16).to_le_bytes()); // typo_descent
    out.extend_from_slice(&0u16.to_le_bytes()); // typo_line_gap
    out.extend_from_slice(&(min_y.clamp(i16::MIN as i32, i16::MAX as i32) as i16).to_le_bytes());
    out.extend_from_slice(&(max_y.clamp(i16::MIN as i32, i16::MAX as i32) as i16).to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // default_advance_width
    out.extend_from_slice(&0u16.to_le_bytes()); // kerning_scale
    out.push(1); // index_to_loc_format (1 = u32 offsets)
    out.push(0); // glyph_id_format
    out.push(1); // advance_width_format (1 = 12.4 fixed-point)
    out.push(4); // bits_per_pixel
    out.push(8); // xy_bits
    out.push(8); // wh_bits
    out.push(16); // advance_width_bits
    out.push(0); // compression_id (0 = plain)
    out.push(0); // subpixels_mode
    out.push(0); // padding
    out.extend_from_slice(&(-2i16).to_le_bytes()); // underline_position
    out.extend_from_slice(&1u16.to_le_bytes()); // underline_thickness
    debug_assert_eq!(out.len(), 48);

    // 2. cmap section (48 bytes total: len(4) + "cmap"(4) + count(4) + 2*16 + 2*2)
    out.extend_from_slice(&48u32.to_le_bytes());
    out.extend_from_slice(b"cmap");
    out.extend_from_slice(&2u32.to_le_bytes());
    // Cmap 0: ASCII 0x20..=0x7E -> FORMAT0_TINY (2)
    out.extend_from_slice(&0u32.to_le_bytes()); // data_offset
    out.extend_from_slice(&0x20u32.to_le_bytes()); // range_start
    out.extend_from_slice(&95u16.to_le_bytes()); // range_length
    out.extend_from_slice(&1u16.to_le_bytes()); // glyph_id_start
    out.extend_from_slice(&0u16.to_le_bytes()); // data_entries_count
    out.push(2); // FORMAT0_TINY
    out.push(0); // padding
    // Cmap 1: ° (0x00B0) and · (0x00B7) -> SPARSE_TINY (3)
    out.extend_from_slice(&44u32.to_le_bytes()); // data_offset relative to cmaps_start
    out.extend_from_slice(&0x00B0u32.to_le_bytes()); // range_start
    out.extend_from_slice(&8u16.to_le_bytes()); // range_length
    out.extend_from_slice(&96u16.to_le_bytes()); // glyph_id_start
    out.extend_from_slice(&2u16.to_le_bytes()); // data_entries_count
    out.push(3); // SPARSE_TINY
    out.push(0); // padding
    // Unicode delta list for Cmap 1
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&7u16.to_le_bytes());
    debug_assert_eq!(out.len(), 96);

    // 3. Build glyf body and loca offsets (offsets relative to glyph_start)
    let mut glyf_body = Vec::with_capacity(glyphs.len() * 24);
    let mut offsets = Vec::with_capacity(glyphs.len());
    for g in &glyphs {
        offsets.push(8u32 + glyf_body.len() as u32);
        glyf_body.extend_from_slice(&g.adv_12_4.to_be_bytes());
        glyf_body.push(g.ofs_x as u8);
        glyf_body.push(g.ofs_y as u8);
        glyf_body.push(g.box_w);
        glyf_body.push(g.box_h);
        glyf_body.extend_from_slice(&g.packed_4bpp);
    }

    // loca section
    let loca_len: u32 = 4 + 4 + 4 + loca_count * 4;
    out.extend_from_slice(&loca_len.to_le_bytes());
    out.extend_from_slice(b"loca");
    out.extend_from_slice(&loca_count.to_le_bytes());
    for off in offsets {
        out.extend_from_slice(&off.to_le_bytes());
    }

    // glyf section
    let glyf_len: u32 = 8 + glyf_body.len() as u32;
    out.extend_from_slice(&glyf_len.to_le_bytes());
    out.extend_from_slice(b"glyf");
    out.extend_from_slice(&glyf_body);

    if out.len() > MAX_FONT_BIN_BYTES {
        return Err(format!(
            "encoded font ({} B) exceeds {} B firmware limit",
            out.len(),
            MAX_FONT_BIN_BYTES
        ));
    }

    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn validate_lvgl_binfont(data: &[u8]) {
        assert!(data.len() >= 48);
        let head_len = u32::from_le_bytes(data[0..4].try_into().unwrap()) as usize;
        assert_eq!(head_len, 48);
        assert_eq!(&data[4..8], b"head");
        assert_eq!(u32::from_le_bytes(data[8..12].try_into().unwrap()), 1); // version
        assert_eq!(u16::from_le_bytes(data[12..14].try_into().unwrap()), 3); // tables_count
        let bpp = data[37];
        assert_eq!(bpp, 4);
        assert_eq!(data[38], 8); // xy_bits
        assert_eq!(data[39], 8); // wh_bits
        assert_eq!(data[40], 16); // adv_bits

        let cmaps_start = head_len;
        let cmaps_len = u32::from_le_bytes(data[cmaps_start..cmaps_start + 4].try_into().unwrap()) as usize;
        assert_eq!(&data[cmaps_start + 4..cmaps_start + 8], b"cmap");
        let subtables = u32::from_le_bytes(data[cmaps_start + 8..cmaps_start + 12].try_into().unwrap());
        assert_eq!(subtables, 2);

        let loca_start = cmaps_start + cmaps_len;
        let loca_len = u32::from_le_bytes(data[loca_start..loca_start + 4].try_into().unwrap()) as usize;
        assert_eq!(&data[loca_start + 4..loca_start + 8], b"loca");
        let loca_count = u32::from_le_bytes(data[loca_start + 8..loca_start + 12].try_into().unwrap()) as usize;
        assert_eq!(loca_count, 98);
        assert_eq!(loca_len, 12 + loca_count * 4);

        let glyph_start = loca_start + loca_len;
        let glyph_len = u32::from_le_bytes(data[glyph_start..glyph_start + 4].try_into().unwrap()) as usize;
        assert_eq!(&data[glyph_start + 4..glyph_start + 8], b"glyf");
        assert_eq!(glyph_start + glyph_len, data.len());

        let mut offsets = Vec::with_capacity(loca_count);
        for i in 0..loca_count {
            let p = loca_start + 12 + i * 4;
            offsets.push(u32::from_le_bytes(data[p..p + 4].try_into().unwrap()) as usize);
        }
        for i in 0..loca_count {
            let off = offsets[i];
            let next = if i + 1 < loca_count { offsets[i + 1] } else { glyph_len };
            assert!(next >= off + 6);
            let abs = glyph_start + off;
            let box_w = data[abs + 4] as usize;
            let box_h = data[abs + 5] as usize;
            let bmp_size = next - off - 6;
            if i == 0 || box_w * box_h == 0 {
                assert_eq!(bmp_size, 0);
            } else {
                let expected = (box_w * box_h * 4).div_ceil(8);
                assert!(bmp_size >= expected);
            }
        }
    }

    #[test]
    fn scans_windows_fonts_and_encodes_valid_binfonts() {
        let cat = FontCatalog::scan_system();
        let curated_count = cat.list().iter().filter(|f| f.curated).count();
        assert!(curated_count >= 15, "expected curated Windows fonts, got {curated_count}");

        let (ttf_path, _) = cat
            .list()
            .iter()
            .find_map(|f| f.faces.regular.as_deref().and_then(|k| cat.get_face_file(k)))
            .expect("at least one system font regular face");
        let bytes = std::fs::read(ttf_path).unwrap();

        for (sz, sb, si) in [(10u8, false, false), (17, true, false), (48, false, true), (64, true, true)] {
            let bin = encode_lvgl_binfont(&bytes, sz, sb, si).unwrap();
            assert!(bin.len() <= MAX_FONT_BIN_BYTES);
            validate_lvgl_binfont(&bin);
        }
    }

    #[test]
    fn font_bin_id_is_safe_and_deterministic() {
        let id = font_bin_id("Segoe UI", 23, true, false);
        assert!(is_valid_asset_name(&id));
        assert_eq!(id, font_bin_id("segoe ui", 23, true, false));
        assert_ne!(id, font_bin_id("segoe ui", 24, true, false));
    }

    #[test]
    fn sfnt_lazy_reader_rejects_invalid_and_truncated_files() {
        let uniq = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("esp32_hwm_sfnt_{uniq}"));
        std::fs::create_dir_all(&dir).unwrap();

        let empty = dir.join("empty.ttf");
        std::fs::write(&empty, b"").unwrap();
        assert!(read_sfnt_names_from_file(&empty).is_none());

        let bad_magic = dir.join("bad.ttf");
        std::fs::write(&bad_magic, b"NOT_SFNT_DATA_AT_ALL").unwrap();
        assert!(read_sfnt_names_from_file(&bad_magic).is_none());

        let trunc = dir.join("trunc.ttf");
        let mut buf = vec![0x00, 0x01, 0x00, 0x00, 0x00, 0x05];
        buf.extend_from_slice(&[0u8; 6]);
        std::fs::write(&trunc, buf).unwrap();
        assert!(read_sfnt_names_from_file(&trunc).is_none());

        let _ = std::fs::remove_dir_all(dir);
    }
}
