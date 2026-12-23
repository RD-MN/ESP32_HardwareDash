#ifndef SD_FILENAME_H
#define SD_FILENAME_H

#include <stdint.h>
#include <string.h>

inline bool is_safe_sd_filename(const char* name) {
    if (!name || !name[0]) return false;
    size_t len = strlen(name);
    if (len > 40) return false;
    if (name[0] == '.') return false;
    if (strstr(name, "..") || strchr(name, '/') || strchr(name, '\\')) return false;
    for (size_t i = 0; i < len; ++i) {
        char c = name[i];
        bool ok = (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') ||
                  (c >= '0' && c <= '9') || c == '_' || c == '.' || c == '-';
        if (!ok) return false;
    }
    return true;
}

inline bool parse_sd_chunk_index(const char* name, uint32_t& idx_out) {
    if (!name) return false;
    const char* base = strrchr(name, '/');
    base = base ? base + 1 : name;
    if (strncmp(base, "log_", 4) != 0) return false;

    const char* p = base + 4;
    size_t digits = 0;
    uint32_t val = 0;
    while (*p >= '0' && *p <= '9') {
        if (digits >= 9) return false;
        val = val * 10U + static_cast<uint32_t>(*p - '0');
        ++p;
        ++digits;
    }
    if (digits == 0 || strcmp(p, ".csv") != 0) return false;
    idx_out = val;
    return true;
}

inline bool is_safe_asset_name(const char* name) {
    if (!name || !name[0]) return false;
    size_t len = strlen(name);
    if (len > 24) return false;
    for (size_t i = 0; i < len; ++i) {
        char c = name[i];
        bool ok = (c >= 'a' && c <= 'z') || (c >= '0' && c <= '9') || c == '_' || c == '-';
        if (!ok) return false;
    }
    return true;
}

#endif // SD_FILENAME_H
