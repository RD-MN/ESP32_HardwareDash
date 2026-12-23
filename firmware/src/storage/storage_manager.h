#ifndef STORAGE_MANAGER_H
#define STORAGE_MANAGER_H

#include "../config.h"
#include <ArduinoJson.h>

class StorageManager {
public:
    bool init();
    bool load_config(RuntimeConfig& cfg);
    bool save_config(const RuntimeConfig& cfg);
    bool load_layout(JsonDocument& doc);
    bool save_layout(const JsonDocument& doc);
    bool seed_default_layout(JsonDocument& doc);
    uint16_t layout_version() const { return layout_ver_; }

    bool list_fonts(JsonArray out);
    bool font_exists(const char* id) const;
    bool begin_font_write(const char* id, uint32_t expected_size, const char*& err_out);
    bool write_font_chunk(uint32_t offset, const uint8_t* data, size_t len, const char*& err_out);
    bool finish_font_write(const char*& err_out);
    void abort_font_write();
    bool prune_fonts(JsonArrayConst keep_ids);

private:
    bool ready_ = false;
    uint16_t layout_ver_ = 1;
    char font_tx_id_[28]{};
    uint32_t font_tx_written_ = 0;
    uint32_t font_tx_expected_ = 0;
    bool atomic_write_json(const char* path, const char* tmp_path, const char* bak_path, const JsonDocument& doc);
};

#endif // STORAGE_MANAGER_H
