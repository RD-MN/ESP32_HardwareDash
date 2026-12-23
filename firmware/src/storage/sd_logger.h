#ifndef SD_LOGGER_H
#define SD_LOGGER_H

#include "../config.h"
#include <ArduinoJson.h>
#include <stdint.h>
#include <stddef.h>

struct SdTelemetrySample {
    uint32_t unix_ts;
    uint8_t cpu_pct;
    float cpu_temp;
    uint16_t cpu_w;
    uint8_t gpu_pct;
    float gpu_temp;
    uint16_t gpu_w;
    uint16_t fps;
    uint32_t ram_mb;
    uint32_t vram_mb;
    uint32_t net_down_bps;
    uint32_t net_up_bps;
};

class SdRingLogger {
public:
    bool init();
    bool is_ok() const { return sd_ok_; }
    uint32_t total_mb() const { return static_cast<uint32_t>(total_bytes_ / (1024ULL * 1024ULL)); }

    void append_telemetry(const SdTelemetrySample& s, uint32_t now_ms);
    void tick_flush(uint32_t now_ms);
    void flush();
    void log_event(const char* level, const char* msg, uint32_t unix_ts = 0);

    bool list_logs(JsonArray out);
    int read_chunk(const char* filename, uint32_t offset, uint32_t tail_bytes,
                   uint8_t* out_buf, size_t max_len,
                   uint32_t& actual_off_out, uint32_t& file_size_out);
    bool wipe_card(uint32_t unix_ts, const char*& err_out);

    bool list_backgrounds(JsonArray out);
    bool bg_exists(const char* name) const;
    bool begin_bg_write(const char* name, uint32_t expected_size, const char*& err_out);
    bool write_bg_chunk(uint32_t offset, const uint8_t* data, size_t len, const char*& err_out);
    bool finish_bg_write(const char*& err_out);
    void abort_bg_write();
    bool delete_bg(const char* name, const char*& err_out);

private:
    bool sd_ok_ = false;
    uint32_t min_idx_ = 1;
    uint32_t max_idx_ = 1;
    uint64_t total_bytes_ = 0;
    uint64_t quota_bytes_ = SD_QUOTA_BYTES;
    uint32_t active_size_ = 0;
    uint32_t last_flush_ms_ = 0;
    uint8_t flush_fail_count_ = 0;
    char bg_tx_name_[28]{};
    uint32_t bg_tx_written_ = 0;
    uint32_t bg_tx_expected_ = 0;
    char read_path_[64]{};
    uint32_t read_pos_ = 0;
    uint32_t read_size_ = 0;
    uint32_t read_last_ms_ = 0;

    char ram_buf_[4096]{};
    size_t ram_len_ = 0;

    void close_read_cache();
    void update_quota();
    void scan_existing();
    void ensure_active_chunk();
    void enforce_quota(uint32_t needed_bytes);
    void rotate_chunk();
    static bool is_safe_filename(const char* name);
};

#endif // SD_LOGGER_H
