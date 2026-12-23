#include "ui_manager.h"

namespace {
UiManager* g_ui_mgr = nullptr;
}

void UiManager::dot_click_cb(lv_event_t* e) {
    if (!g_ui_mgr) return;
    uintptr_t idx = reinterpret_cast<uintptr_t>(lv_event_get_user_data(e));
    if (idx < SCREEN_COUNT) {
        g_ui_mgr->switch_screen(static_cast<uint8_t>(idx), true);
    }
}

void UiManager::init(const JsonDocument& layout_doc, ScreenChangeCallback on_local_change, SdRingLogger* sd, StorageManager* storage) {
    g_ui_mgr = this;
    on_local_change_ = on_local_change;

    s1_.set_storage(sd, storage);
    screens_[0] = s1_.init();
    screens_[1] = s2_.init();
    screens_[2] = s3_.init();

    s1_.apply_layout(layout_doc.as<JsonObjectConst>());
    create_page_dots();
    switch_screen(0, false);
}

void UiManager::create_page_dots() {
    lv_obj_t* top = lv_layer_top();
    lv_obj_t* bar = lv_obj_create(top);
    lv_obj_set_scrollable(bar, false);
    lv_obj_set_size(bar, 120, 22);
    lv_obj_align(bar, LV_ALIGN_BOTTOM_MID, 0, 2);
    lv_obj_set_style_bg_opa(bar, LV_OPA_TRANSP, 0);
    lv_obj_set_style_border_width(bar, 0, 0);
    lv_obj_set_style_pad_all(bar, 0, 0);

    for (uint8_t i = 0; i < SCREEN_COUNT; ++i) {
        // Generous 36x22 hit target for reliable resistive touch tapping
        lv_obj_t* hit = lv_button_create(bar);
        lv_obj_set_pos(hit, i * 40, 0);
        lv_obj_set_size(hit, 36, 22);
        lv_obj_set_style_bg_opa(hit, LV_OPA_TRANSP, 0);
        lv_obj_set_style_border_width(hit, 0, 0);
        lv_obj_set_style_shadow_width(hit, 0, 0);
        lv_obj_add_event_cb(hit, dot_click_cb, LV_EVENT_CLICKED, reinterpret_cast<void*>(static_cast<uintptr_t>(i)));

        lv_obj_t* dot = lv_obj_create(hit);
        lv_obj_set_clickable(dot, false);
        lv_obj_set_scrollable(dot, false);
        lv_obj_center(dot);
        lv_obj_set_size(dot, 7, 7);
        lv_obj_set_style_radius(dot, LV_RADIUS_CIRCLE, 0);
        lv_obj_set_style_border_width(dot, 0, 0);
        dots_[i] = dot;
    }
    refresh_dots();
}

void UiManager::refresh_dots() {
    for (uint8_t i = 0; i < SCREEN_COUNT; ++i) {
        if (!dots_[i]) continue;
        if (i == active_idx_) {
            lv_obj_set_size(dots_[i], 14, 6);
            lv_obj_set_style_bg_color(dots_[i], lv_color_hex(0x38BDF8), 0);
            lv_obj_set_style_bg_opa(dots_[i], LV_OPA_COVER, 0);
        } else {
            lv_obj_set_size(dots_[i], 6, 6);
            lv_obj_set_style_bg_color(dots_[i], lv_color_hex(0x6B7280), 0);
            lv_obj_set_style_bg_opa(dots_[i], LV_OPA_70, 0);
        }
    }
}

void UiManager::switch_screen(uint8_t idx, bool notify_host) {
    idx %= SCREEN_COUNT;
    active_idx_ = idx;
    lv_screen_load(screens_[active_idx_]);
    refresh_dots();
    if (notify_host && on_local_change_) {
        on_local_change_(active_idx_);
    }
}

void UiManager::step_screen(int8_t delta) {
    uint8_t next = static_cast<uint8_t>((active_idx_ + SCREEN_COUNT + (delta >= 0 ? 1 : -1)) % SCREEN_COUNT);
    switch_screen(next, true);
}

bool UiManager::apply_screen1_layout(JsonObjectConst layout_obj) {
    return s1_.apply_layout(layout_obj);
}

void UiManager::invalidate_sd_bg(const char* name_or_null) {
    s1_.invalidate_sd_bg(name_or_null);
}

void UiManager::update_tick(JsonObjectConst tick_doc) {
    if (tick_doc["s1"].is<JsonObjectConst>()) {
        s1_.update_telemetry(tick_doc["s1"].as<JsonObjectConst>());
    }
    if (tick_doc["s2"].is<JsonArrayConst>()) {
        s2_.update_rows(tick_doc["s2"].as<JsonArrayConst>());
    }
    if (tick_doc["s3"].is<JsonObjectConst>()) {
        s3_.update(tick_doc["s3"].as<JsonObjectConst>());
    }
}

void UiManager::update_clock(uint8_t hour, uint8_t minute) {
    s1_.update_clock(hour, minute);
}
