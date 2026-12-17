#ifndef SCREEN3_NETWORK_H
#define SCREEN3_NETWORK_H

#include "../config.h"
#include <ArduinoJson.h>
#include <lvgl.h>
#include <stdint.h>

class Screen3Network {
public:
    lv_obj_t* init();
    void update(JsonObjectConst s3_data);

private:
    struct NetCard {
        lv_obj_t* card = nullptr;
        lv_obj_t* val_lbl = nullptr;
        lv_obj_t* unit_lbl = nullptr;
        lv_obj_t* pk_lbl = nullptr;
        lv_obj_t* nic_lbl = nullptr;
        lv_obj_t* cap_lbl = nullptr;
        lv_obj_t* chart = nullptr;
        lv_chart_series_t* series = nullptr;
        uint32_t history[NET_HISTORY_POINTS]{};
        uint8_t count = 0;
    };

    lv_obj_t* screen_ = nullptr;
    NetCard down_card_{};
    NetCard up_card_{};

    void build_card(NetCard& c, int32_t y, const char* title, uint32_t accent_hex);
    void push_sample(NetCard& c, uint32_t bps, uint32_t peak_bps, const char* nic, const char* unit_pref);
    static uint32_t pick_nice_cap_kbps(uint32_t max_kbps);
    static void format_rate(uint32_t bps, const char* unit_pref, char* num_out, size_t num_len, char* unit_out, size_t unit_len);
};

#endif // SCREEN3_NETWORK_H
