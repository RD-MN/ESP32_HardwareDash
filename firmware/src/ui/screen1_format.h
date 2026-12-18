#ifndef SCREEN1_FORMAT_H
#define SCREEN1_FORMAT_H

#include <cmath>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

inline uint32_t parse_hex_color_strict(const char* hex, uint32_t fallback) {
    if (!hex || hex[0] != '#' || strlen(hex) != 7) return fallback;
    char* endptr = nullptr;
    unsigned long val = strtoul(hex + 1, &endptr, 16);
    if (!endptr || endptr != hex + 7) return fallback;
    return static_cast<uint32_t>(val);
}

inline int32_t safe_float_to_i32(float f, bool round_val) {
    if (!std::isfinite(f)) return 0;
    // Clamp within exact float-representable int32 bounds to prevent UB
    constexpr float F_MIN = -2147483520.0f;
    constexpr float F_MAX = 2147483520.0f;
    if (f <= F_MIN) return static_cast<int32_t>(F_MIN);
    if (f >= F_MAX) return static_cast<int32_t>(F_MAX);
    if (round_val) {
        return static_cast<int32_t>(f + (f >= 0.0f ? 0.5f : -0.5f));
    }
    return static_cast<int32_t>(f);
}

inline void copy_str_safe(char* dst, const char* src, size_t dst_len) {
    if (!dst || dst_len == 0) return;
    if (!src) {
        dst[0] = '\0';
        return;
    }
    size_t n = strlen(src);
    if (n >= dst_len) n = dst_len - 1;
    memcpy(dst, src, n);
    dst[n] = '\0';
}

inline void format_str_value(const char* fmt, const char* s, char* out, size_t out_len) {
    if (!out || out_len == 0) return;
    if (!fmt) fmt = "{}";
    if (!s) s = "";
    const char* ph1 = strstr(fmt, "{:.1}");
    if (ph1) {
        size_t prefix_len = static_cast<size_t>(ph1 - fmt);
        snprintf(out, out_len, "%.*s%s%s", static_cast<int>(prefix_len), fmt, s, ph1 + 5);
        return;
    }
    const char* ph0 = strstr(fmt, "{}");
    if (ph0) {
        size_t prefix_len = static_cast<size_t>(ph0 - fmt);
        snprintf(out, out_len, "%.*s%s%s", static_cast<int>(prefix_len), fmt, s, ph0 + 2);
        return;
    }
    copy_str_safe(out, s, out_len);
}

inline void format_float_value(const char* fmt, float f, char* out, size_t out_len) {
    if (!out || out_len == 0) return;
    if (!fmt) fmt = "{}";
    if (!std::isfinite(f)) {
        format_str_value(fmt, "--", out, out_len);
        return;
    }
    const char* ph1 = strstr(fmt, "{:.1}");
    if (ph1) {
        size_t prefix_len = static_cast<size_t>(ph1 - fmt);
        snprintf(out, out_len, "%.*s%.1f%s", static_cast<int>(prefix_len), fmt, static_cast<double>(f), ph1 + 5);
        return;
    }
    const char* ph0 = strstr(fmt, "{}");
    if (ph0) {
        size_t prefix_len = static_cast<size_t>(ph0 - fmt);
        snprintf(out, out_len, "%.*s%ld%s", static_cast<int>(prefix_len), fmt, static_cast<long>(safe_float_to_i32(f, true)), ph0 + 2);
        return;
    }
    copy_str_safe(out, fmt, out_len);
}

#endif // SCREEN1_FORMAT_H
