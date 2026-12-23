#ifndef UI_MANAGER_H
#define UI_MANAGER_H

#include "../config.h"
#include "screen1_main.h"
#include "screen2_sensors.h"
#include "screen3_network.h"
#include <ArduinoJson.h>
#include <lvgl.h>
#include <stdint.h>

using ScreenChangeCallback = void (*)(uint8_t new_screen_id);

class SdRingLogger;
class StorageManager;

class UiManager {
public:
    void init(const JsonDocument& layout_doc, ScreenChangeCallback on_local_change, SdRingLogger* sd = nullptr, StorageManager* storage = nullptr);
    void switch_screen(uint8_t idx, bool notify_host);
    void step_screen(int8_t delta); // +1 or -1 wrapping 0<->1<->2
    uint8_t active_screen() const { return active_idx_; }

    bool apply_screen1_layout(JsonObjectConst layout_obj);
    void invalidate_sd_bg(const char* name_or_null);
    void update_tick(JsonObjectConst tick_doc);
    void update_clock(uint8_t hour, uint8_t minute);

private:
    Screen1Main s1_{};
    Screen2Sensors s2_{};
    Screen3Network s3_{};
    lv_obj_t* screens_[SCREEN_COUNT]{};
    lv_obj_t* dots_[SCREEN_COUNT]{};
    uint8_t active_idx_ = 0;
    ScreenChangeCallback on_local_change_ = nullptr;

    void create_page_dots();
    void refresh_dots();
    static void dot_click_cb(lv_event_t* e);
};

#endif // UI_MANAGER_H
