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

private:
    bool ready_ = false;
    uint16_t layout_ver_ = 1;
    bool atomic_write_json(const char* path, const char* tmp_path, const char* bak_path, const JsonDocument& doc);
};

#endif // STORAGE_MANAGER_H
