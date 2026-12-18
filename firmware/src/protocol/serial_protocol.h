#ifndef SERIAL_PROTOCOL_H
#define SERIAL_PROTOCOL_H

#include "../config.h"
#include "../display/backlight_fsm.h"
#include "../storage/sd_logger.h"
#include "../storage/storage_manager.h"
#include "../ui/ui_manager.h"
#include <ArduinoJson.h>
#include <stdint.h>

class SerialProtocol {
public:
    void init(RuntimeConfig* cfg, BacklightFsm* bl, StorageManager* storage, SdRingLogger* sd, UiManager* ui);
    void poll(uint32_t now_ms);
    void send_screen_changed(uint8_t scr_id);
    uint32_t current_unix_ts(uint32_t now_ms) const;
    void local_hm(uint32_t now_ms, uint8_t& hour, uint8_t& minute) const;
    bool has_time_sync() const { return base_unix_ts_ > 0; }

private:
    RuntimeConfig* cfg_ = nullptr;
    BacklightFsm* bl_ = nullptr;
    StorageManager* storage_ = nullptr;
    SdRingLogger* sd_ = nullptr;
    UiManager* ui_ = nullptr;

    char rx_buf_[SERIAL_LINE_MAX]{};
    size_t rx_len_ = 0;
    bool rx_overflow_ = false;

    uint32_t base_unix_ts_ = 0;
    uint32_t sync_millis_ = 0;
    int32_t tz_offset_sec_ = 0;
    uint32_t last_sd_log_ms_ = 0;

    void handle_line(const char* line, size_t len, uint32_t now_ms);
    bool verify_frame_crc(const char* line, size_t len, JsonDocument& doc);
    void handle_hello(JsonDocument& doc, uint32_t now_ms);
    void handle_tick(JsonDocument& doc, uint32_t now_ms);
    void handle_layout_set(const char* raw, size_t len, JsonDocument& doc);
    void handle_cfg_set(const char* raw, size_t len, JsonDocument& doc);
    void handle_sd_get(JsonDocument& doc);
    void send_ack(const char* type, uint16_t seq, bool ok, const char* err = nullptr);
};

#endif // SERIAL_PROTOCOL_H
