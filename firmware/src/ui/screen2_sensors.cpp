#include "screen2_sensors.h"

lv_obj_t* Screen2Sensors::init() {
    screen_ = lv_obj_create(nullptr);
    lv_obj_set_scrollable(screen_, false);
    lv_obj_set_style_bg_color(screen_, lv_color_hex(0x0D0F14), 0);
    lv_obj_set_style_bg_opa(screen_, LV_OPA_COVER, 0);
    lv_obj_set_style_pad_all(screen_, 0, 0);
    lv_obj_set_style_border_width(screen_, 0, 0);

    // Header
    lv_obj_t* hdr = lv_label_create(screen_);
    lv_label_set_text(hdr, "ALL / KEY SENSORS");
    lv_obj_set_pos(hdr, 10, 6);
    lv_obj_set_style_text_font(hdr, &lv_font_montserrat_12, 0);
    lv_obj_set_style_text_color(hdr, lv_color_hex(0x38BDF8), 0);

    lv_obj_t* div = lv_obj_create(screen_);
    lv_obj_set_pos(div, 10, 23);
    lv_obj_set_size(div, SCREEN_W - 20, 1);
    lv_obj_set_style_bg_color(div, lv_color_hex(0x262A33), 0);
    lv_obj_set_style_border_width(div, 0, 0);

    list_ = lv_obj_create(screen_);
    lv_obj_set_pos(list_, 6, 26);
    lv_obj_set_size(list_, SCREEN_W - 12, SCREEN_H - 26 - PAGE_DOTS_H - 2);
    lv_obj_set_flex_flow(list_, LV_FLEX_FLOW_COLUMN);
    lv_obj_set_style_bg_opa(list_, LV_OPA_TRANSP, 0);
    lv_obj_set_style_border_width(list_, 0, 0);
    lv_obj_set_style_pad_all(list_, 2, 0);
    lv_obj_set_style_pad_row(list_, 3, 0);

    for (uint8_t i = 0; i < MAX_S2_ROWS; ++i) {
        lv_obj_t* row = lv_obj_create(list_);
        lv_obj_set_scrollable(row, false);
        lv_obj_set_width(row, lv_pct(100));
        lv_obj_set_height(row, 22);
        lv_obj_set_style_bg_color(row, lv_color_hex(0x16181D), 0);
        lv_obj_set_style_bg_opa(row, LV_OPA_COVER, 0);
        lv_obj_set_style_border_width(row, 0, 0);
        lv_obj_set_style_radius(row, 4, 0);
        lv_obj_set_style_pad_hor(row, 8, 0);
        lv_obj_set_style_pad_ver(row, 2, 0);
        lv_obj_set_hidden(row, true);

        lv_obj_t* nl = lv_label_create(row);
        lv_obj_align(nl, LV_ALIGN_LEFT_MID, 0, 0);
        lv_obj_set_width(nl, 174);
        lv_label_set_long_mode(nl, LV_LABEL_LONG_DOT);
        lv_obj_set_style_text_font(nl, &lv_font_montserrat_14, 0);
        lv_obj_set_style_text_color(nl, lv_color_hex(0x9CA3AF), 0);

        lv_obj_t* vl = lv_label_create(row);
        lv_obj_align(vl, LV_ALIGN_RIGHT_MID, 0, 0);
        lv_obj_set_width(vl, 110);
        lv_label_set_long_mode(vl, LV_LABEL_LONG_DOT);
        lv_obj_set_style_text_align(vl, LV_TEXT_ALIGN_RIGHT, 0);
        lv_obj_set_style_text_font(vl, &lv_font_montserrat_14, 0);
        lv_obj_set_style_text_color(vl, lv_color_hex(0xF3F4F6), 0);

        rows_[i].container = row;
        rows_[i].name_lbl = nl;
        rows_[i].val_lbl = vl;
    }

    empty_lbl_ = lv_label_create(screen_);
    lv_label_set_text(empty_lbl_, "Waiting for pinned sensors...");
    lv_obj_align(empty_lbl_, LV_ALIGN_CENTER, 0, 0);
    lv_obj_set_style_text_color(empty_lbl_, lv_color_hex(0x6B7280), 0);

    return screen_;
}

void Screen2Sensors::update_rows(JsonArrayConst rows) {
    uint8_t idx = 0;
    for (JsonVariantConst item : rows) {
        if (idx >= MAX_S2_ROWS) break;
        JsonArrayConst pair = item.as<JsonArrayConst>();
        if (pair.isNull() || pair.size() < 2) continue;

        const char* name = pair[0] | "";
        const char* val = pair[1] | "";
        lv_label_set_text(rows_[idx].name_lbl, name);
        lv_label_set_text(rows_[idx].val_lbl, val);
        lv_obj_set_hidden(rows_[idx].container, false);
        idx++;
    }

    for (uint8_t i = idx; i < active_rows_; ++i) {
        lv_obj_set_hidden(rows_[i].container, true);
    }
    if (idx < active_rows_) {
        lv_obj_scroll_to_y(list_, 0, LV_ANIM_OFF);
    }
    active_rows_ = idx;

    lv_obj_set_hidden(empty_lbl_, idx != 0);
}
