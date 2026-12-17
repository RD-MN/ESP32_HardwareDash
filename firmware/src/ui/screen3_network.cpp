#include "screen3_network.h"
#include <stdio.h>
#include <string.h>

namespace {
constexpr uint32_t NICE_CAPS_KBPS[] = {1000, 5000, 10000, 25000, 50000, 100000, 250000, 500000, 1000000, 2500000};
}

lv_obj_t* Screen3Network::init() {
    screen_ = lv_obj_create(nullptr);
    lv_obj_set_scrollable(screen_, false);
    lv_obj_set_style_bg_color(screen_, lv_color_hex(0x0D0F14), 0);
    lv_obj_set_style_bg_opa(screen_, LV_OPA_COVER, 0);
    lv_obj_set_style_pad_all(screen_, 0, 0);
    lv_obj_set_style_border_width(screen_, 0, 0);

    build_card(down_card_, 4, "Download", 0x38BDF8);
    build_card(up_card_, 112, "Upload", 0xA855F7);
    return screen_;
}

void Screen3Network::build_card(NetCard& c, int32_t y, const char* title, uint32_t accent_hex) {
    c.card = lv_obj_create(screen_);
    lv_obj_set_scrollable(c.card, false);
    lv_obj_set_pos(c.card, 6, y);
    lv_obj_set_size(c.card, 308, 104);
    lv_obj_set_style_bg_color(c.card, lv_color_hex(0x16181D), 0);
    lv_obj_set_style_bg_opa(c.card, LV_OPA_COVER, 0);
    lv_obj_set_style_border_color(c.card, lv_color_hex(0x262A33), 0);
    lv_obj_set_style_border_width(c.card, 1, 0);
    lv_obj_set_style_radius(c.card, 8, 0);
    lv_obj_set_style_pad_all(c.card, 0, 0);

    // Colored dot + Title
    lv_obj_t* dot = lv_obj_create(c.card);
    lv_obj_set_scrollable(dot, false);
    lv_obj_set_pos(dot, 10, 12);
    lv_obj_set_size(dot, 8, 8);
    lv_obj_set_style_radius(dot, LV_RADIUS_CIRCLE, 0);
    lv_obj_set_style_bg_color(dot, lv_color_hex(accent_hex), 0);
    lv_obj_set_style_border_width(dot, 0, 0);

    lv_obj_t* ttl = lv_label_create(c.card);
    lv_label_set_text(ttl, title);
    lv_obj_set_pos(ttl, 23, 8);
    lv_obj_set_style_text_font(ttl, &lv_font_montserrat_14, 0);
    lv_obj_set_style_text_color(ttl, lv_color_hex(0xE5E7EB), 0);

    // Large numeric readout + unit on left
    c.val_lbl = lv_label_create(c.card);
    lv_label_set_text(c.val_lbl, "0.0");
    lv_obj_set_pos(c.val_lbl, 10, 30);
    lv_obj_set_width(c.val_lbl, 80);
    lv_obj_set_style_text_font(c.val_lbl, &lv_font_montserrat_28, 0);
    lv_obj_set_style_text_color(c.val_lbl, lv_color_hex(0xF9FAFB), 0);

    c.unit_lbl = lv_label_create(c.card);
    lv_label_set_text(c.unit_lbl, "Mbps");
    lv_obj_set_pos(c.unit_lbl, 90, 42);
    lv_obj_set_style_text_font(c.unit_lbl, &lv_font_montserrat_12, 0);
    lv_obj_set_style_text_color(c.unit_lbl, lv_color_hex(0x9CA3AF), 0);

    // Secondary muted stats (Peak + NIC name on separate non-clipping lines)
    c.pk_lbl = lv_label_create(c.card);
    lv_label_set_text(c.pk_lbl, "Pk 0.0 Mbps");
    lv_obj_set_pos(c.pk_lbl, 10, 68);
    lv_obj_set_size(c.pk_lbl, 120, 15);
    lv_label_set_long_mode(c.pk_lbl, LV_LABEL_LONG_CLIP);
    lv_obj_set_style_text_font(c.pk_lbl, &lv_font_montserrat_12, 0);
    lv_obj_set_style_text_color(c.pk_lbl, lv_color_hex(0x9CA3AF), 0);

    c.nic_lbl = lv_label_create(c.card);
    lv_label_set_text(c.nic_lbl, "--");
    lv_obj_set_pos(c.nic_lbl, 10, 84);
    lv_obj_set_size(c.nic_lbl, 120, 15);
    lv_label_set_long_mode(c.nic_lbl, LV_LABEL_LONG_DOT);
    lv_obj_set_style_text_font(c.nic_lbl, &lv_font_montserrat_12, 0);
    lv_obj_set_style_text_color(c.nic_lbl, lv_color_hex(0x6B7280), 0);

    // Right side: top scale label + subtle rule + smooth line chart
    c.cap_lbl = lv_label_create(c.card);
    lv_label_set_text(c.cap_lbl, "10 Mbps");
    lv_obj_set_pos(c.cap_lbl, 134, 6);
    lv_obj_set_width(c.cap_lbl, 164);
    lv_obj_set_style_text_align(c.cap_lbl, LV_TEXT_ALIGN_RIGHT, 0);
    lv_obj_set_style_text_font(c.cap_lbl, &lv_font_montserrat_12, 0);
    lv_obj_set_style_text_color(c.cap_lbl, lv_color_hex(0x6B7280), 0);

    lv_obj_t* rule = lv_obj_create(c.card);
    lv_obj_set_pos(rule, 134, 23);
    lv_obj_set_size(rule, 164, 1);
    lv_obj_set_style_bg_color(rule, lv_color_hex(0x2E3440), 0);
    lv_obj_set_style_border_width(rule, 0, 0);

    c.chart = lv_chart_create(c.card);
    lv_obj_set_clickable(c.chart, false);
    lv_obj_set_pos(c.chart, 132, 24);
    lv_obj_set_size(c.chart, 168, 72);
    lv_chart_set_type(c.chart, LV_CHART_TYPE_LINE);
    lv_chart_set_point_count(c.chart, NET_HISTORY_POINTS);
    lv_chart_set_range(c.chart, LV_CHART_AXIS_PRIMARY_Y, 0, 10000);
    lv_chart_set_update_mode(c.chart, LV_CHART_UPDATE_MODE_SHIFT);
    lv_chart_set_div_line_count(c.chart, 0, 0);
    lv_obj_set_style_bg_opa(c.chart, LV_OPA_TRANSP, LV_PART_MAIN);
    lv_obj_set_style_border_width(c.chart, 0, LV_PART_MAIN);
    lv_obj_set_style_pad_all(c.chart, 0, LV_PART_MAIN);
    lv_obj_set_style_size(c.chart, 0, 0, LV_PART_INDICATOR);
    lv_obj_set_style_line_width(c.chart, 2, LV_PART_ITEMS);
    c.series = lv_chart_add_series(c.chart, lv_color_hex(accent_hex), LV_CHART_AXIS_PRIMARY_Y);

    for (uint8_t i = 0; i < NET_HISTORY_POINTS; ++i) {
        lv_chart_set_next_value(c.chart, c.series, 0);
    }
}

uint32_t Screen3Network::pick_nice_cap_kbps(uint32_t max_kbps) {
    for (uint32_t cap : NICE_CAPS_KBPS) {
        if (max_kbps <= cap) return cap;
    }
    return 10000000;
}

void Screen3Network::format_rate(uint32_t bps, const char* unit_pref, char* num_out, size_t num_len, char* unit_out, size_t unit_len) {
    bool use_mbs = (unit_pref && strcmp(unit_pref, "MB/s") == 0);
    if (use_mbs) {
        float mb_s = static_cast<float>(bps) / (8.0f * 1024.0f * 1024.0f);
        if (mb_s < 1.0f) {
            float kb_s = static_cast<float>(bps) / (8.0f * 1024.0f);
            snprintf(num_out, num_len, "%.0f", kb_s);
            strlcpy(unit_out, "KB/s", unit_len);
        } else {
            snprintf(num_out, num_len, mb_s >= 100.0f ? "%.0f" : "%.1f", mb_s);
            strlcpy(unit_out, "MB/s", unit_len);
        }
    } else {
        float mbps = static_cast<float>(bps) / 1000000.0f;
        if (mbps < 1.0f) {
            float kbps = static_cast<float>(bps) / 1000.0f;
            snprintf(num_out, num_len, "%.0f", kbps);
            strlcpy(unit_out, "Kbps", unit_len);
        } else {
            snprintf(num_out, num_len, mbps >= 100.0f ? "%.0f" : "%.1f", mbps);
            strlcpy(unit_out, "Mbps", unit_len);
        }
    }
}

void Screen3Network::push_sample(NetCard& c, uint32_t bps, uint32_t peak_bps, const char* nic, const char* unit_pref) {
    uint32_t kbps = bps / 1000U;
    if (c.count < NET_HISTORY_POINTS) {
        c.history[c.count++] = kbps;
    } else {
        memmove(c.history, c.history + 1, sizeof(uint32_t) * (NET_HISTORY_POINTS - 1));
        c.history[NET_HISTORY_POINTS - 1] = kbps;
    }

    uint32_t max_kbps = 1000;
    for (uint8_t i = 0; i < c.count; ++i) {
        if (c.history[i] > max_kbps) max_kbps = c.history[i];
    }
    uint32_t cap_kbps = pick_nice_cap_kbps(max_kbps);
    lv_chart_set_range(c.chart, LV_CHART_AXIS_PRIMARY_Y, 0, static_cast<int32_t>(cap_kbps));
    lv_chart_set_next_value(c.chart, c.series, static_cast<int32_t>(kbps));

    char num[16], unit[12];
    format_rate(bps, unit_pref, num, sizeof(num), unit, sizeof(unit));
    lv_label_set_text(c.val_lbl, num);
    lv_label_set_text(c.unit_lbl, unit);

    char pk_num[16], pk_unit[12], pk_buf[32];
    format_rate(peak_bps, unit_pref, pk_num, sizeof(pk_num), pk_unit, sizeof(pk_unit));
    snprintf(pk_buf, sizeof(pk_buf), "Pk %s %s", pk_num, pk_unit);
    lv_label_set_text(c.pk_lbl, pk_buf);
    lv_label_set_text(c.nic_lbl, nic ? nic : "--");

    char cap_buf[20];
    if (unit_pref && strcmp(unit_pref, "MB/s") == 0) {
        snprintf(cap_buf, sizeof(cap_buf), "%.1f MB/s", static_cast<float>(cap_kbps) / 8000.0f);
    } else {
        snprintf(cap_buf, sizeof(cap_buf), "%lu Mbps", static_cast<unsigned long>(cap_kbps / 1000U));
    }
    lv_label_set_text(c.cap_lbl, cap_buf);
}

void Screen3Network::update(JsonObjectConst s3_data) {
    uint32_t down = s3_data["down"] | 0U;
    uint32_t up = s3_data["up"] | 0U;
    uint32_t down_pk = s3_data["down_pk"] | down;
    uint32_t up_pk = s3_data["up_pk"] | up;
    const char* nic = s3_data["nic"] | "NIC";
    const char* unit = s3_data["unit"] | "Mbps";

    push_sample(down_card_, down, down_pk, nic, unit);
    push_sample(up_card_, up, up_pk, nic, unit);
}
