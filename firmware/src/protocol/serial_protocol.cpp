#include "serial_protocol.h"
#include "crc8.h"
#include "frame_crc.h"
#include <Arduino.h>
#include <mbedtls/base64.h>
#include <stdio.h>
#include <string.h>

namespace {
// Shared 1024 B transfer buffer across sd_get, bg_put_chunk, and font_put_chunk (single-threaded loopTask)
uint8_t g_xfer_raw_buf[1024];
} // namespace

void SerialProtocol::init(RuntimeConfig* cfg, BacklightFsm* bl, StorageManager* storage, SdRingLogger* sd, UiManager* ui) {
    cfg_ = cfg;
    bl_ = bl;
    storage_ = storage;
    sd_ = sd;
    ui_ = ui;
}

uint32_t SerialProtocol::current_unix_ts(uint32_t now_ms) const {
    if (base_unix_ts_ == 0) return 0;
    return base_unix_ts_ + ((now_ms - sync_millis_) / 1000UL);
}

void SerialProtocol::local_hm(uint32_t now_ms, uint8_t& hour, uint8_t& minute) const {
    uint32_t uts = current_unix_ts(now_ms);
    if (uts == 0) {
        hour = 0;
        minute = 0;
        return;
    }
    int64_t local_sec = static_cast<int64_t>(uts) + tz_offset_sec_;
    int64_t day_sec = ((local_sec % 86400) + 86400) % 86400;
    hour = static_cast<uint8_t>(day_sec / 3600);
    minute = static_cast<uint8_t>((day_sec % 3600) / 60);
}

void SerialProtocol::poll(uint32_t now_ms) {
    constexpr size_t MAX_BYTES_PER_POLL = 4096;
    constexpr uint8_t MAX_FRAMES_PER_POLL = 4;
    size_t bytes_read = 0;
    uint8_t frames_handled = 0;

    while (Serial.available() > 0 && bytes_read < MAX_BYTES_PER_POLL && frames_handled < MAX_FRAMES_PER_POLL) {
        int c = Serial.read();
        if (c < 0) break;
        ++bytes_read;
        if (c == '\r') continue;
        if (c == '\n') {
            if (rx_overflow_) {
                rx_overflow_ = false;
                rx_len_ = 0;
                continue;
            }
            if (rx_len_ > 0) {
                rx_buf_[rx_len_] = '\0';
                handle_line(rx_buf_, rx_len_, now_ms);
                rx_len_ = 0;
                ++frames_handled;
            }
        } else if (rx_overflow_) {
            continue;
        } else if (rx_len_ < sizeof(rx_buf_) - 1) {
            rx_buf_[rx_len_++] = static_cast<char>(c);
        } else {
            // Line overflow: drop entire frame until next newline
            rx_overflow_ = true;
            rx_len_ = 0;
        }
    }
}

bool SerialProtocol::verify_frame_crc(const char* raw, size_t len, JsonDocument& doc) {
    if (!doc["crc"].is<uint8_t>()) return false;
    uint8_t expected = doc["crc"].as<uint8_t>();
    return verify_raw_frame_crc(raw, len, expected);
}

void SerialProtocol::send_ack(const char* type, uint16_t seq, bool ok, const char* err) {
    JsonDocument out;
    out["t"] = type;
    out["seq"] = seq;
    out["ok"] = ok;
    if (err) out["err"] = err;
    serializeJson(out, Serial);
    Serial.write('\n');
}

void SerialProtocol::send_screen_changed(uint8_t scr_id) {
    JsonDocument out;
    out["t"] = "scr";
    out["id"] = scr_id;
    serializeJson(out, Serial);
    Serial.write('\n');
}

void SerialProtocol::handle_line(const char* line, size_t len, uint32_t now_ms) {
    JsonDocument doc;
    DeserializationError err = deserializeJson(doc, line, len);
    if (err) return;

    const char* t = doc["t"] | "";
    if (!t[0]) return;

    if (strcmp(t, "tick") == 0) {
        bl_->on_serial_rx(now_ms);
        handle_tick(doc, now_ms);
    } else if (strcmp(t, "hello") == 0) {
        bl_->on_serial_rx(now_ms);
        handle_hello(doc, now_ms);
    } else if (strcmp(t, "scr") == 0) {
        bl_->on_serial_rx(now_ms);
        uint8_t id = doc["id"] | 0;
        ui_->switch_screen(id, false);
    } else if (strcmp(t, "layout_set") == 0) {
        handle_layout_set(line, len, doc);
    } else if (strcmp(t, "layout_reset") == 0) {
        uint16_t seq = doc["seq"] | 0;
        if (!verify_frame_crc(line, len, doc)) {
            send_ack("layout_ack", seq, false, "bad_crc");
            return;
        }
        bl_->on_serial_rx(now_ms);
        JsonDocument def_doc;
        if (storage_->seed_default_layout(def_doc)) {
            ui_->apply_screen1_layout(def_doc.as<JsonObjectConst>());
            if (has_time_sync()) {
                uint8_t hh = 0, mm = 0;
                local_hm(now_ms, hh, mm);
                ui_->update_clock(hh, mm);
            }
            sd_->log_event("INFO", "layout_reset", current_unix_ts(now_ms));
            send_ack("layout_ack", seq, true);
        } else {
            send_ack("layout_ack", seq, false, "seed_failed");
        }
    } else if (strcmp(t, "cfg_set") == 0) {
        handle_cfg_set(line, len, doc);
    } else if (strcmp(t, "sd_ls") == 0) {
        bl_->on_serial_rx(now_ms);
        JsonDocument out;
        out["t"] = "sd_ls_res";
        out["sd"] = sd_->is_ok();
        JsonArray files = out["files"].to<JsonArray>();
        sd_->list_logs(files);
        serializeJson(out, Serial);
        Serial.write('\n');
    } else if (strcmp(t, "sd_get") == 0) {
        bl_->on_serial_rx(now_ms);
        handle_sd_get(doc);
    } else if (strcmp(t, "sd_wipe") == 0) {
        uint16_t seq = doc["seq"] | 0;
        if (!verify_frame_crc(line, len, doc)) {
            send_ack("sd_wipe_ack", seq, false, "bad_crc");
            return;
        }
        bl_->on_serial_rx(now_ms);
        ui_->invalidate_sd_bg(nullptr);
        const char* err_msg = nullptr;
        bool ok = sd_->wipe_card(current_unix_ts(now_ms), err_msg);
        send_ack("sd_wipe_ack", seq, ok, ok ? nullptr : err_msg);
    } else if (strcmp(t, "bg_ls") == 0) {
        bl_->on_serial_rx(now_ms);
        JsonDocument out;
        out["t"] = "bg_ls_res";
        out["sd"] = sd_->is_ok();
        JsonArray items = out["items"].to<JsonArray>();
        sd_->list_backgrounds(items);
        serializeJson(out, Serial);
        Serial.write('\n');
    } else if (strcmp(t, "bg_put_start") == 0) {
        uint16_t seq = doc["seq"] | 0;
        if (!verify_frame_crc(line, len, doc)) {
            send_ack("bg_ack", seq, false, "bad_crc");
            return;
        }
        bl_->on_serial_rx(now_ms);
        const char* err_msg = nullptr;
        bool ok = sd_->begin_bg_write(doc["name"] | "", doc["size"] | 0U, err_msg);
        send_ack("bg_ack", seq, ok, ok ? nullptr : err_msg);
    } else if (strcmp(t, "bg_put_chunk") == 0) {
        uint16_t seq = doc["seq"] | 0;
        if (!verify_frame_crc(line, len, doc)) {
            send_ack("bg_ack", seq, false, "bad_crc");
            return;
        }
        bl_->on_serial_rx(now_ms);
        const char* b64 = doc["d"] | "";
        size_t decoded_len = 0;
        int rc = mbedtls_base64_decode(
            g_xfer_raw_buf,
            sizeof(g_xfer_raw_buf),
            &decoded_len,
            reinterpret_cast<const unsigned char*>(b64),
            strlen(b64)
        );
        if (rc != 0 || decoded_len == 0) {
            sd_->abort_bg_write();
            send_ack("bg_ack", seq, false, "bad_b64");
            return;
        }
        const char* err_msg = nullptr;
        bool ok = sd_->write_bg_chunk(doc["off"] | 0U, g_xfer_raw_buf, decoded_len, err_msg);
        send_ack("bg_ack", seq, ok, ok ? nullptr : err_msg);
    } else if (strcmp(t, "bg_put_end") == 0) {
        uint16_t seq = doc["seq"] | 0;
        if (!verify_frame_crc(line, len, doc)) {
            send_ack("bg_ack", seq, false, "bad_crc");
            return;
        }
        bl_->on_serial_rx(now_ms);
        ui_->invalidate_sd_bg(doc["name"] | "");
        const char* err_msg = nullptr;
        bool ok = sd_->finish_bg_write(err_msg);
        send_ack("bg_ack", seq, ok, ok ? nullptr : err_msg);
    } else if (strcmp(t, "bg_del") == 0) {
        uint16_t seq = doc["seq"] | 0;
        if (!verify_frame_crc(line, len, doc)) {
            send_ack("bg_ack", seq, false, "bad_crc");
            return;
        }
        bl_->on_serial_rx(now_ms);
        const char* name = doc["name"] | "";
        ui_->invalidate_sd_bg(name);
        const char* err_msg = nullptr;
        bool ok = sd_->delete_bg(name, err_msg);
        send_ack("bg_ack", seq, ok, ok ? nullptr : err_msg);
    } else if (strcmp(t, "font_ls") == 0) {
        bl_->on_serial_rx(now_ms);
        JsonDocument out;
        out["t"] = "font_ls_res";
        JsonArray ids = out["ids"].to<JsonArray>();
        storage_->list_fonts(ids);
        serializeJson(out, Serial);
        Serial.write('\n');
    } else if (strcmp(t, "font_put_start") == 0) {
        uint16_t seq = doc["seq"] | 0;
        if (!verify_frame_crc(line, len, doc)) {
            send_ack("font_ack", seq, false, "bad_crc");
            return;
        }
        bl_->on_serial_rx(now_ms);
        const char* err_msg = nullptr;
        bool ok = storage_->begin_font_write(doc["id"] | "", doc["size"] | 0U, err_msg);
        send_ack("font_ack", seq, ok, ok ? nullptr : err_msg);
    } else if (strcmp(t, "font_put_chunk") == 0) {
        uint16_t seq = doc["seq"] | 0;
        if (!verify_frame_crc(line, len, doc)) {
            send_ack("font_ack", seq, false, "bad_crc");
            return;
        }
        bl_->on_serial_rx(now_ms);
        const char* b64 = doc["d"] | "";
        size_t decoded_len = 0;
        int rc = mbedtls_base64_decode(
            g_xfer_raw_buf,
            sizeof(g_xfer_raw_buf),
            &decoded_len,
            reinterpret_cast<const unsigned char*>(b64),
            strlen(b64)
        );
        if (rc != 0 || decoded_len == 0) {
            storage_->abort_font_write();
            send_ack("font_ack", seq, false, "bad_b64");
            return;
        }
        const char* err_msg = nullptr;
        bool ok = storage_->write_font_chunk(doc["off"] | 0U, g_xfer_raw_buf, decoded_len, err_msg);
        send_ack("font_ack", seq, ok, ok ? nullptr : err_msg);
    } else if (strcmp(t, "font_put_end") == 0) {
        uint16_t seq = doc["seq"] | 0;
        if (!verify_frame_crc(line, len, doc)) {
            send_ack("font_ack", seq, false, "bad_crc");
            return;
        }
        bl_->on_serial_rx(now_ms);
        const char* err_msg = nullptr;
        bool ok = storage_->finish_font_write(err_msg);
        send_ack("font_ack", seq, ok, ok ? nullptr : err_msg);
    } else if (strcmp(t, "font_prune") == 0) {
        uint16_t seq = doc["seq"] | 0;
        if (!verify_frame_crc(line, len, doc)) {
            send_ack("font_ack", seq, false, "bad_crc");
            return;
        }
        bl_->on_serial_rx(now_ms);
        bool ok = storage_->prune_fonts(doc["keep"].as<JsonArrayConst>());
        send_ack("font_ack", seq, ok, ok ? nullptr : "prune_failed");
    }
}

void SerialProtocol::handle_hello(JsonDocument& doc, uint32_t now_ms) {
    uint32_t ts = doc["ts"] | 0U;
    if (ts > 0) {
        base_unix_ts_ = ts;
        sync_millis_ = now_ms;
        tz_offset_sec_ = doc["tz"] | 0;
    }

    JsonDocument out;
    out["t"] = "hello_ack";
    out["v"] = PROTO_VERSION;
    out["fw"] = FW_VERSION;
    out["board"] = BOARD_NAME;
    out["scr"] = ui_->active_screen();
    out["sd"] = sd_->is_ok();
    out["sd_mb"] = sd_->total_mb();
    out["layout_ver"] = storage_->layout_version();
    serializeJson(out, Serial);
    Serial.write('\n');

    sd_->log_event("INFO", "host_hello", current_unix_ts(now_ms));
}

void SerialProtocol::handle_tick(JsonDocument& doc, uint32_t now_ms) {
    if (doc["ts"].is<uint32_t>()) {
        uint32_t ts = doc["ts"] | 0U;
        if (ts > 0) {
            bool need_clock_update = (base_unix_ts_ == 0);
            int32_t new_tz = doc["tz"] | tz_offset_sec_;
            if (new_tz != tz_offset_sec_) {
                need_clock_update = true;
            }
            base_unix_ts_ = ts;
            sync_millis_ = now_ms;
            tz_offset_sec_ = new_tz;
            if (need_clock_update) {
                uint8_t hh = 0, mm = 0;
                local_hm(now_ms, hh, mm);
                ui_->update_clock(hh, mm);
            }
        }
    }

    ui_->update_tick(doc.as<JsonObjectConst>());

    // Log to SD at configured interval
    if (sd_->is_ok() && cfg_->sd_sec > 0 && doc["sd"].is<JsonArrayConst>()) {
        uint32_t interval_ms = static_cast<uint32_t>(cfg_->sd_sec) * 1000UL;
        if (now_ms - last_sd_log_ms_ >= interval_ms) {
            last_sd_log_ms_ = now_ms;
            JsonArrayConst arr = doc["sd"].as<JsonArrayConst>();
            if (arr.size() >= 11) {
                SdTelemetrySample s{};
                s.unix_ts = current_unix_ts(now_ms);
                s.cpu_pct = arr[0] | 0;
                s.cpu_temp = arr[1] | 0.0f;
                s.cpu_w = arr[2] | 0;
                s.gpu_pct = arr[3] | 0;
                s.gpu_temp = arr[4] | 0.0f;
                s.gpu_w = arr[5] | 0;
                s.fps = arr[6] | 0;
                s.ram_mb = arr[7] | 0U;
                s.vram_mb = arr[8] | 0U;
                s.net_down_bps = arr[9] | 0U;
                s.net_up_bps = arr[10] | 0U;
                sd_->append_telemetry(s, now_ms);
            }
        }
    }
}

void SerialProtocol::handle_layout_set(const char* raw, size_t len, JsonDocument& doc) {
    uint16_t seq = doc["seq"] | 0;
    if (!verify_frame_crc(raw, len, doc)) {
        send_ack("layout_ack", seq, false, "bad_crc");
        return;
    }
    JsonObjectConst layout_obj = doc["layout"].as<JsonObjectConst>();
    if (layout_obj.isNull() || !layout_obj["widgets"].is<JsonArrayConst>()) {
        send_ack("layout_ack", seq, false, "bad_schema");
        return;
    }
    if (layout_obj["widgets"].as<JsonArrayConst>().size() > MAX_S1_WIDGETS) {
        send_ack("layout_ack", seq, false, "too_many_widgets");
        return;
    }

    bool save = doc["save"] | true;
    uint32_t now_ms = millis();
    bl_->on_serial_rx(now_ms);
    ui_->apply_screen1_layout(layout_obj);
    if (has_time_sync()) {
        uint8_t hh = 0, mm = 0;
        local_hm(now_ms, hh, mm);
        ui_->update_clock(hh, mm);
    }

    bool saved = true;
    if (save) {
        JsonDocument layout_doc;
        layout_doc.set(layout_obj);
        if ((layout_doc["ver"] | 0U) < 3U) {
            layout_doc["ver"] = 3;
        }
        saved = storage_->save_layout(layout_doc);
        sd_->log_event("INFO", saved ? "layout_saved" : "layout_save_fail", current_unix_ts(now_ms));
    }
    send_ack("layout_ack", seq, saved, saved ? nullptr : "flash_write_err");
}

void SerialProtocol::handle_cfg_set(const char* raw, size_t len, JsonDocument& doc) {
    uint16_t seq = doc["seq"] | 0;
    if (!verify_frame_crc(raw, len, doc)) {
        send_ack("cfg_ack", seq, false, "bad_crc");
        return;
    }
    bl_->on_serial_rx(millis());
    uint32_t new_baud = doc["baud"] | cfg_->baud;
    if (!is_valid_serial_baud(new_baud)) {
        new_baud = cfg_->baud;
    }
    bool baud_changed = (new_baud != cfg_->baud);
    cfg_->baud = new_baud;
    cfg_->dim_sec = doc["dim_sec"] | cfg_->dim_sec;
    cfg_->off_sec = doc["off_sec"] | cfg_->off_sec;
    cfg_->bri = doc["bri"] | cfg_->bri;
    if (cfg_->bri > 100) cfg_->bri = 100;
    cfg_->dim_bri = doc["dim_bri"] | cfg_->dim_bri;
    if (cfg_->dim_bri > 100) cfg_->dim_bri = 100;
    cfg_->sd_sec = doc["sd_sec"] | cfg_->sd_sec;

    bl_->configure(cfg_->dim_sec, cfg_->off_sec, cfg_->bri, cfg_->dim_bri);
    bool saved = storage_->save_config(*cfg_);
    send_ack("cfg_ack", seq, saved);
    if (baud_changed && saved) {
        Serial.flush();
        delay(50);
        Serial.updateBaudRate(cfg_->baud);
        rx_len_ = 0;
        rx_overflow_ = false;
    }
}

void SerialProtocol::handle_sd_get(JsonDocument& doc) {
    const char* filename = doc["f"] | "";
    uint32_t offset = doc["off"] | 0U;
    uint32_t tail = doc["tail"] | 0U;
    uint16_t seq = doc["seq"] | 0;

    uint32_t actual_off = offset;
    uint32_t file_size = 0;
    int n = sd_->read_chunk(filename, offset, tail, g_xfer_raw_buf, sizeof(g_xfer_raw_buf), actual_off, file_size);
    if (n < 0) {
        send_ack("sd_err", seq, false, "open_failed");
        return;
    }
    if (n == 0) {
        JsonDocument eof;
        eof["t"] = "sd_eof";
        eof["f"] = filename;
        eof["sz"] = file_size;
        serializeJson(eof, Serial);
        Serial.write('\n');
        return;
    }

    static unsigned char b64[1400];
    size_t b64_len = 0;
    mbedtls_base64_encode(b64, sizeof(b64), &b64_len, g_xfer_raw_buf, static_cast<size_t>(n));
    b64[b64_len] = '\0';

    JsonDocument out;
    out["t"] = "sd_chunk";
    out["seq"] = seq;
    out["off"] = actual_off;
    out["sz"] = file_size;
    out["d"] = reinterpret_cast<const char*>(b64);
    out["crc"] = crc8_maxim(g_xfer_raw_buf, static_cast<size_t>(n));
    serializeJson(out, Serial);
    Serial.write('\n');
}
