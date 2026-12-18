#include "storage_manager.h"
#include <LittleFS.h>

namespace {
constexpr const char* LAYOUT_PATH = "/layout.json";
constexpr const char* LAYOUT_TMP = "/layout.tmp";
constexpr const char* LAYOUT_BAK = "/layout.bak";
constexpr const char* CONFIG_PATH = "/config.json";
constexpr const char* CONFIG_TMP = "/config.tmp";
constexpr const char* CONFIG_BAK = "/config.bak";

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
