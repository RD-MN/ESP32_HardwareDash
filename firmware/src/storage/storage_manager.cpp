#include "storage_manager.h"
#include "sd_filename.h"
#include <LittleFS.h>
#include <stdio.h>
#include <string.h>

namespace {
File g_font_tx_file;
constexpr const char* LAYOUT_PATH = "/layout.json";
constexpr const char* LAYOUT_TMP = "/layout.tmp";
constexpr const char* LAYOUT_BAK = "/layout.bak";
constexpr const char* CONFIG_PATH = "/config.json";
constexpr const char* CONFIG_TMP = "/config.tmp";
constexpr const char* CONFIG_BAK = "/config.bak";
constexpr const char* FONTS_DIR = "/fonts";
constexpr const char* FONT_TMP_PATH = "/fonts/_upload.tmp";
constexpr uint32_t MAX_FONT_BIN_BYTES = 160U * 1024U;
constexpr uint32_t MIN_LITTLEFS_FREE_RESERVE = 32U * 1024U;

bool strip_font_bin_ext(const char* raw_name, char* out, size_t out_len) {
    if (!raw_name || out_len == 0) return false;
    const char* base = strrchr(raw_name, '/');
    base = base ? base + 1 : raw_name;
    size_t len = strlen(base);
    if (len <= 4 || strcmp(base + len - 4, ".bin") != 0) return false;
    size_t stem_len = len - 4;
    if (stem_len >= out_len) return false;
    memcpy(out, base, stem_len);
    out[stem_len] = '\0';
    return is_safe_asset_name(out);
}

// Seed layout (v3: obsidian_gold preset, promoted Screen 1 layout)
constexpr const char* DEFAULT_LAYOUT_JSON = R"JSON({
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
})JSON";
} // namespace

bool StorageManager::init() {
    ready_ = LittleFS.begin(true);
    return ready_;
}

bool StorageManager::atomic_write_json(const char* path, const char* tmp_path, const char* bak_path, const JsonDocument& doc) {
    if (!ready_) return false;
    size_t expected = measureJson(doc);
    if (expected == 0) return false;

    File f = LittleFS.open(tmp_path, FILE_WRITE);
    if (!f) return false;
    size_t written = serializeJson(doc, f);
    f.flush();
    f.close();
    if (written != expected) {
        LittleFS.remove(tmp_path);
        return false;
    }

    bool had_prev = LittleFS.exists(path);
    if (had_prev) {
        if (LittleFS.exists(bak_path)) {
            LittleFS.remove(bak_path);
        }
        if (!LittleFS.rename(path, bak_path)) {
            LittleFS.remove(tmp_path);
            return false;
        }
    }

    if (!LittleFS.rename(tmp_path, path)) {
        if (had_prev) {
            LittleFS.rename(bak_path, path);
        }
        LittleFS.remove(tmp_path);
        return false;
    }
    return true;
}

static bool load_json_file(const char* path, JsonDocument& doc) {
    if (!LittleFS.exists(path)) return false;
    File f = LittleFS.open(path, FILE_READ);
    if (!f) return false;
    DeserializationError err = deserializeJson(doc, f);
    f.close();
    return !err;
}

bool StorageManager::load_config(RuntimeConfig& cfg) {
    if (!ready_) return false;
    JsonDocument doc;
    if (!load_json_file(CONFIG_PATH, doc) && !load_json_file(CONFIG_BAK, doc)) {
        return false;
    }

    uint32_t b = doc["baud"] | cfg.baud;
    if (is_valid_serial_baud(b)) cfg.baud = b;
    cfg.dim_sec = doc["dim_sec"] | cfg.dim_sec;
    cfg.off_sec = doc["off_sec"] | cfg.off_sec;
    cfg.bri = doc["bri"] | cfg.bri;
    if (cfg.bri > 100) cfg.bri = 100;
    cfg.dim_bri = doc["dim_bri"] | cfg.dim_bri;
    if (cfg.dim_bri > 100) cfg.dim_bri = 100;
    cfg.sd_sec = doc["sd_sec"] | cfg.sd_sec;
    cfg.tx_min = doc["tx_min"] | cfg.tx_min;
    cfg.tx_max = doc["tx_max"] | cfg.tx_max;
    cfg.ty_min = doc["ty_min"] | cfg.ty_min;
    cfg.ty_max = doc["ty_max"] | cfg.ty_max;
    return true;
}

bool StorageManager::save_config(const RuntimeConfig& cfg) {
    JsonDocument doc;
    doc["baud"] = is_valid_serial_baud(cfg.baud) ? cfg.baud : SERIAL_BAUD;
    doc["dim_sec"] = cfg.dim_sec;
    doc["off_sec"] = cfg.off_sec;
    doc["bri"] = cfg.bri;
    doc["dim_bri"] = cfg.dim_bri;
    doc["sd_sec"] = cfg.sd_sec;
    doc["tx_min"] = cfg.tx_min;
    doc["tx_max"] = cfg.tx_max;
    doc["ty_min"] = cfg.ty_min;
    doc["ty_max"] = cfg.ty_max;
    return atomic_write_json(CONFIG_PATH, CONFIG_TMP, CONFIG_BAK, doc);
}

bool StorageManager::load_layout(JsonDocument& doc) {
    if (ready_) {
        const char* paths[2] = { LAYOUT_PATH, LAYOUT_BAK };
        for (const char* p : paths) {
            doc.clear();
            if (load_json_file(p, doc) && doc["widgets"].is<JsonArray>()) {
                uint16_t ver = doc["ver"] | 1;
                if (ver >= 3) {
                    layout_ver_ = ver;
                    return true;
                }
            }
        }
    }
    return seed_default_layout(doc);
}

bool StorageManager::save_layout(const JsonDocument& doc) {
    layout_ver_ = doc["ver"] | (layout_ver_ + 1);
    return atomic_write_json(LAYOUT_PATH, LAYOUT_TMP, LAYOUT_BAK, doc);
}

bool StorageManager::seed_default_layout(JsonDocument& doc) {
    DeserializationError err = deserializeJson(doc, DEFAULT_LAYOUT_JSON);
    if (err) return false;
    layout_ver_ = doc["ver"] | 1;
    if (ready_) {
        atomic_write_json(LAYOUT_PATH, LAYOUT_TMP, LAYOUT_BAK, doc);
    }
    return true;
}

bool StorageManager::list_fonts(JsonArray out) {
    if (!ready_) return false;
    File dir = LittleFS.open(FONTS_DIR);
    if (!dir || !dir.isDirectory()) {
        if (dir) dir.close();
        return true;
    }

    File entry = dir.openNextFile();
    while (entry) {
        if (!entry.isDirectory()) {
            char stem[28];
            if (strip_font_bin_ext(entry.name(), stem, sizeof(stem))) {
                out.add(stem);
            }
        }
        entry.close();
        entry = dir.openNextFile();
    }
    dir.close();
    return true;
}

bool StorageManager::font_exists(const char* id) const {
    if (!ready_ || !is_safe_asset_name(id)) return false;
    char path[48];
    snprintf(path, sizeof(path), "%s/%s.bin", FONTS_DIR, id);
    return LittleFS.exists(path);
}

void StorageManager::abort_font_write() {
    if (g_font_tx_file) {
        g_font_tx_file.close();
    }
    if (ready_ && LittleFS.exists(FONT_TMP_PATH)) {
        LittleFS.remove(FONT_TMP_PATH);
    }
    font_tx_id_[0] = '\0';
    font_tx_written_ = 0;
    font_tx_expected_ = 0;
}

bool StorageManager::begin_font_write(const char* id, uint32_t expected_size, const char*& err_out) {
    abort_font_write();
    if (!ready_) {
        err_out = "littlefs_not_ready";
        return false;
    }
    if (!is_safe_asset_name(id)) {
        err_out = "bad_font_id";
        return false;
    }
    if (expected_size < 48 || expected_size > MAX_FONT_BIN_BYTES) {
        err_out = "bad_font_size";
        return false;
    }
    size_t total = LittleFS.totalBytes();
    size_t used = LittleFS.usedBytes();
    size_t free_bytes = total > used ? (total - used) : 0;
    if (free_bytes < static_cast<size_t>(expected_size) + MIN_LITTLEFS_FREE_RESERVE) {
        err_out = "flash_full";
        return false;
    }
    if (!LittleFS.exists(FONTS_DIR) && !LittleFS.mkdir(FONTS_DIR)) {
        err_out = "mkdir_fonts_failed";
        return false;
    }
    g_font_tx_file = LittleFS.open(FONT_TMP_PATH, FILE_WRITE);
    if (!g_font_tx_file) {
        err_out = "open_tmp_failed";
        return false;
    }
    strlcpy(font_tx_id_, id, sizeof(font_tx_id_));
    font_tx_written_ = 0;
    font_tx_expected_ = expected_size;
    err_out = nullptr;
    return true;
}

bool StorageManager::write_font_chunk(uint32_t offset, const uint8_t* data, size_t len, const char*& err_out) {
    if (!g_font_tx_file || !font_tx_id_[0]) {
        err_out = "no_active_upload";
        return false;
    }
    if (offset != font_tx_written_) {
        err_out = "bad_offset";
        return false;
    }
    if (len == 0 || font_tx_written_ + len > font_tx_expected_) {
        err_out = "overflow";
        return false;
    }
    size_t wrote = g_font_tx_file.write(data, len);
    if (wrote != len) {
        abort_font_write();
        err_out = "write_failed";
        return false;
    }
    font_tx_written_ += static_cast<uint32_t>(wrote);
    err_out = nullptr;
    return true;
}

bool StorageManager::finish_font_write(const char*& err_out) {
    if (!g_font_tx_file || !font_tx_id_[0]) {
        err_out = "no_active_upload";
        return false;
    }
    g_font_tx_file.flush();
    g_font_tx_file.close();
    if (font_tx_written_ != font_tx_expected_) {
        abort_font_write();
        err_out = "size_mismatch";
        return false;
    }
    char target[48];
    snprintf(target, sizeof(target), "%s/%s.bin", FONTS_DIR, font_tx_id_);
    if (LittleFS.exists(target) && !LittleFS.remove(target)) {
        abort_font_write();
        err_out = "replace_failed";
        return false;
    }
    if (!LittleFS.rename(FONT_TMP_PATH, target)) {
        abort_font_write();
        err_out = "rename_failed";
        return false;
    }
    font_tx_id_[0] = '\0';
    font_tx_written_ = 0;
    font_tx_expected_ = 0;
    err_out = nullptr;
    return true;
}

bool StorageManager::prune_fonts(JsonArrayConst keep_ids) {
    if (!ready_) return false;
    File dir = LittleFS.open(FONTS_DIR);
    if (!dir || !dir.isDirectory()) {
        if (dir) dir.close();
        return true;
    }

    char to_remove[32][28];
    uint8_t remove_count = 0;
    File entry = dir.openNextFile();
    while (entry && remove_count < 32) {
        if (!entry.isDirectory()) {
            char stem[28];
            if (strip_font_bin_ext(entry.name(), stem, sizeof(stem))) {
                bool keep = false;
                for (JsonVariantConst v : keep_ids) {
                    const char* k = v.as<const char*>();
                    if (k && strcmp(k, stem) == 0) {
                        keep = true;
                        break;
                    }
                }
                if (!keep) {
                    strlcpy(to_remove[remove_count++], stem, sizeof(to_remove[0]));
                }
            }
        }
        entry.close();
        entry = dir.openNextFile();
    }
    if (entry) entry.close();
    dir.close();

    for (uint8_t i = 0; i < remove_count; ++i) {
        char path[48];
        snprintf(path, sizeof(path), "%s/%s.bin", FONTS_DIR, to_remove[i]);
        LittleFS.remove(path);
    }
    return true;
}
