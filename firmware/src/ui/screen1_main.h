#ifndef SCREEN1_MAIN_H
#define SCREEN1_MAIN_H

#include "../config.h"
#include <ArduinoJson.h>
#include <lvgl.h>
#include <stdint.h>

class Screen1Main {
public:
    lv_obj_t* init();
    bool apply_layout(const JsonDocument& layout_doc);
    void update_telemetry(JsonObjectConst s1_data);
    void update_clock(uint8_t hour, uint8_t minute);

private:
    enum class WidgetKind : uint8_t { LABEL, ARC, BAR, SPARKLINE, CLOCK, PANEL };

    struct Threshold {
        float gt = 0.0f;
        uint32_t color = 0xFFFFFF;
    };

    struct WidgetBinding {
        lv_obj_t* obj = nullptr;
        lv_chart_series_t* series = nullptr;
        WidgetKind kind = WidgetKind::LABEL;
        char sensor[32]{};
        char fmt[32]{};
        char static_text[32]{};
        uint32_t base_color = 0xFFFFFF;
        uint8_t thresh_count = 0;
        Threshold thresholds[3]{};
    };

    lv_obj_t* screen_ = nullptr;
    lv_obj_t* bg_img_ = nullptr;
    WidgetBinding bindings_[MAX_S1_WIDGETS]{};
    uint8_t binding_count_ = 0;
    uint8_t last_hour_ = 255;
    uint8_t last_min_ = 255;

    void clear_widgets();
    static uint32_t parse_hex_color(const char* hex, uint32_t fallback);
    static const lv_font_t* select_font(int size);
    static lv_text_align_t select_align(const char* align);
    uint32_t resolve_threshold_color(const WidgetBinding& b, float val) const;
    static void format_value(const char* fmt, JsonVariantConst val, char* out, size_t out_len);
};

#endif // SCREEN1_MAIN_H
