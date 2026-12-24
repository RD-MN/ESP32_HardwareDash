#include "screen1_main.h"
#include "screen1_format.h"
#include "../assets/backgrounds.h"
#include "../storage/sd_filename.h"
#include "../storage/sd_logger.h"
#include "../storage/storage_manager.h"
#include <cmath>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

uint32_t Screen1Main::parse_hex_color(const char* hex, uint32_t fallback) {
    return parse_hex_color_strict(hex, fallback);
}

const lv_font_t* Screen1Main::select_font(int size) {
    if (size >= 34) return &lv_font_montserrat_36;
    if (size >= 25) return &lv_font_montserrat_28;
    if (size >= 21) return &lv_font_montserrat_22;
    if (size >= 19) return &lv_font_montserrat_20;
    if (size >= 17) return &lv_font_montserrat_18;
    if (size >= 15) return &lv_font_montserrat_16;
    if (size >= 13) return &lv_font_montserrat_14;
    return &lv_font_montserrat_12;
}

const lv_font_t* Screen1Main::resolve_widget_font(const char* font_bin_id, int size) {
    if (font_bin_id && font_bin_id[0] && is_safe_asset_name(font_bin_id)) {
        for (uint8_t i = 0; i < loaded_font_count_; ++i) {
            if (strcmp(loaded_fonts_[i].id, font_bin_id) == 0 && loaded_fonts_[i].font) {
                return loaded_fonts_[i].font;
            }
        }
        if (loaded_font_count_ < MAX_LOADED_FONTS && storage_ && storage_->font_exists(font_bin_id)) {
            char path[48];
            snprintf(path, sizeof(path), "L:/fonts/%s.bin", font_bin_id);
            lv_binfont_dsc_t dsc{};
            dsc.path = path;
            dsc.dynamic_glyph_load = true;
            lv_font_t* f = lv_binfont_create_ex(&dsc);
            if (f) {
                strlcpy(loaded_fonts_[loaded_font_count_].id, font_bin_id, sizeof(loaded_fonts_[0].id));
                loaded_fonts_[loaded_font_count_].font = f;
                loaded_font_count_++;
                return f;
            }
        }
    }
    return select_font(size);
}

lv_text_align_t Screen1Main::select_align(const char* align) {
    if (!align) return LV_TEXT_ALIGN_LEFT;
    if (strcmp(align, "center") == 0) return LV_TEXT_ALIGN_CENTER;
    if (strcmp(align, "right") == 0) return LV_TEXT_ALIGN_RIGHT;
    return LV_TEXT_ALIGN_LEFT;
}

lv_obj_t* Screen1Main::init() {
    if (!bindings_) {
        bindings_ = static_cast<WidgetBinding*>(calloc(MAX_S1_WIDGETS, sizeof(WidgetBinding)));
    }
    screen_ = lv_obj_create(nullptr);
    lv_obj_set_scrollable(screen_, false);
    lv_obj_set_style_pad_all(screen_, 0, 0);
    lv_obj_set_style_border_width(screen_, 0, 0);
    lv_obj_set_style_bg_color(screen_, lv_color_hex(0x0F1115), 0);
    lv_obj_set_style_bg_opa(screen_, LV_OPA_COVER, 0);

    bg_img_ = lv_image_create(screen_);
    lv_obj_set_pos(bg_img_, 0, 0);
    lv_obj_set_size(bg_img_, SCREEN_W, SCREEN_H);
    lv_obj_set_hidden(bg_img_, true);
    return screen_;
}

void Screen1Main::clear_widgets() {
    if (bindings_) {
        for (uint8_t i = 0; i < binding_count_; ++i) {
            if (bindings_[i].obj) {
                lv_obj_delete(bindings_[i].obj);
                bindings_[i].obj = nullptr;
                bindings_[i].series = nullptr;
            }
        }
    }
    binding_count_ = 0;
    for (uint8_t i = 0; i < loaded_font_count_; ++i) {
        if (loaded_fonts_[i].font) {
            lv_binfont_destroy(loaded_fonts_[i].font);
            loaded_fonts_[i].font = nullptr;
            loaded_fonts_[i].id[0] = '\0';
        }
    }
    loaded_font_count_ = 0;
}

void Screen1Main::invalidate_sd_bg(const char* name_or_null) {
    if (!active_sd_bg_[0]) return;
    if (name_or_null == nullptr || strcmp(active_sd_bg_, name_or_null) == 0) {
        if (bg_img_) {
            lv_image_set_src(bg_img_, nullptr);
            lv_obj_set_hidden(bg_img_, true);
        }
        active_sd_bg_[0] = '\0';
        sd_bg_path_[0] = '\0';
        lv_image_cache_drop(nullptr);
    }
}

bool Screen1Main::apply_layout(JsonObjectConst layout_obj) {
    if (!screen_ || !bindings_ || layout_obj.isNull()) return false;
    JsonArrayConst widgets = layout_obj["widgets"].as<JsonArrayConst>();
    if (widgets.isNull()) return false;

    clear_widgets();

    // Background preset, SD card .bin, or solid color
    const char* bg = layout_obj["bg"] | "slate";
    uint32_t bg_col = parse_hex_color(layout_obj["bg_color"] | "#0F1115", 0x0F1115);
    lv_obj_set_style_bg_color(screen_, lv_color_hex(bg_col), 0);
    active_sd_bg_[0] = '\0';

    if (strcmp(bg, "slate") == 0) {
        lv_image_set_src(bg_img_, &bg_slate);
        lv_obj_set_hidden(bg_img_, false);
    } else if (strcmp(bg, "obsidian_gold") == 0) {
        lv_image_set_src(bg_img_, &bg_obsidian_gold);
        lv_obj_set_hidden(bg_img_, false);
    } else if (strncmp(bg, "sd:", 3) == 0 && sd_ && sd_->bg_exists(bg + 3)) {
        const char* name = bg + 3;
        snprintf(sd_bg_path_, sizeof(sd_bg_path_), "S:/bg/%s.bin", name);
        strlcpy(active_sd_bg_, name, sizeof(active_sd_bg_));
        lv_image_cache_drop(sd_bg_path_);
        lv_image_set_src(bg_img_, sd_bg_path_);
        lv_obj_set_hidden(bg_img_, false);
    } else {
        lv_image_set_src(bg_img_, nullptr);
        lv_obj_set_hidden(bg_img_, true);
    }
    lv_obj_move_background(bg_img_);

    for (JsonObjectConst w : widgets) {
        if (binding_count_ >= MAX_S1_WIDGETS) break;

        WidgetBinding& b = bindings_[binding_count_];
        b = WidgetBinding{};

        const char* type_str = w["type"] | "label";
        int32_t x = w["x"] | 0;
        int32_t y = w["y"] | 0;
        int32_t width = w["w"] | 60;
        int32_t height = w["h"] | 20;
        b.base_color = parse_hex_color(w["color"] | "#FFFFFF", 0xFFFFFF);
        b.last_color = b.base_color;
        uint32_t track_col = parse_hex_color(w["track"] | "#515151", 0x515151);

        strlcpy(b.sensor, w["sensor"] | "", sizeof(b.sensor));
        strlcpy(b.fmt, w["fmt"] | "{}", sizeof(b.fmt));
        strlcpy(b.static_text, w["text"] | "", sizeof(b.static_text));

        JsonArrayConst th_arr = w["thresholds"].as<JsonArrayConst>();
        if (!th_arr.isNull()) {
            for (JsonObjectConst th : th_arr) {
                if (b.thresh_count >= 3) break;
                b.thresholds[b.thresh_count].gt = th["gt"] | 0.0f;
                b.thresholds[b.thresh_count].color = parse_hex_color(th["color"] | "#FFFFFF", 0xFFFFFF);
                b.thresh_count++;
            }
        }

        if (strcmp(type_str, "panel") == 0) {
            b.kind = WidgetKind::PANEL;
            b.obj = lv_obj_create(screen_);
            if (!b.obj) break;
            int32_t opa_raw = w["opa"] | 180;
            if (opa_raw < 0) opa_raw = 0;
            if (opa_raw > 255) opa_raw = 255;
            lv_obj_set_scrollable(b.obj, false);
            lv_obj_set_pos(b.obj, x, y);
            lv_obj_set_size(b.obj, width, height);
            lv_obj_set_style_bg_color(b.obj, lv_color_hex(b.base_color), 0);
            lv_obj_set_style_bg_opa(b.obj, static_cast<lv_opa_t>(opa_raw), 0);
            lv_obj_set_style_border_color(b.obj, lv_color_hex(track_col), 0);
            lv_obj_set_style_border_width(b.obj, w["border"] | 1, 0);
            lv_obj_set_style_radius(b.obj, w["radius"] | 8, 0);
            lv_obj_set_style_pad_all(b.obj, 0, 0);
        } else if (strcmp(type_str, "arc") == 0) {
            b.kind = WidgetKind::ARC;
            b.obj = lv_arc_create(screen_);
            if (!b.obj) break;
            int32_t wmin = w["min"] | 0;
            int32_t wmax = w["max"] | 100;
            if (wmin >= wmax) wmax = wmin + 1;
            lv_obj_set_clickable(b.obj, false);
            lv_obj_set_pos(b.obj, x, y);
            lv_obj_set_size(b.obj, width, height);
            lv_arc_set_range(b.obj, wmin, wmax);
            lv_arc_set_value(b.obj, wmin);
            lv_arc_set_bg_angles(b.obj, 135, 45);
            int32_t arc_w = w["width"] | 10;
            if (arc_w < 1) arc_w = 1;
            if (arc_w > 64) arc_w = 64;
            lv_obj_set_style_arc_width(b.obj, arc_w, LV_PART_MAIN);
            lv_obj_set_style_arc_color(b.obj, lv_color_hex(track_col), LV_PART_MAIN);
            lv_obj_set_style_arc_rounded(b.obj, true, LV_PART_MAIN);
            lv_obj_set_style_arc_width(b.obj, arc_w, LV_PART_INDICATOR);
            lv_obj_set_style_arc_color(b.obj, lv_color_hex(b.base_color), LV_PART_INDICATOR);
            lv_obj_set_style_arc_rounded(b.obj, true, LV_PART_INDICATOR);
            lv_obj_set_style_opa(b.obj, LV_OPA_TRANSP, LV_PART_KNOB);
        } else if (strcmp(type_str, "bar") == 0) {
            b.kind = WidgetKind::BAR;
            b.obj = lv_bar_create(screen_);
            if (!b.obj) break;
            int32_t wmin = w["min"] | 0;
            int32_t wmax = w["max"] | 100;
            if (wmin >= wmax) wmax = wmin + 1;
            lv_obj_set_clickable(b.obj, false);
            lv_obj_set_pos(b.obj, x, y);
            lv_obj_set_size(b.obj, width, height);
            lv_bar_set_range(b.obj, wmin, wmax);
            lv_bar_set_value(b.obj, wmin, LV_ANIM_OFF);
            lv_obj_set_style_bg_color(b.obj, lv_color_hex(track_col), LV_PART_MAIN);
            lv_obj_set_style_bg_opa(b.obj, LV_OPA_COVER, LV_PART_MAIN);
            lv_obj_set_style_bg_color(b.obj, lv_color_hex(b.base_color), LV_PART_INDICATOR);
            lv_obj_set_style_radius(b.obj, 4, LV_PART_MAIN);
            lv_obj_set_style_radius(b.obj, 4, LV_PART_INDICATOR);
        } else if (strcmp(type_str, "sparkline") == 0) {
            b.kind = WidgetKind::SPARKLINE;
            b.obj = lv_chart_create(screen_);
            if (!b.obj) break;
            int32_t wmin = w["min"] | 0;
            int32_t wmax = w["max"] | 100;
            if (wmin >= wmax) wmax = wmin + 1;
            lv_obj_set_clickable(b.obj, false);
            lv_obj_set_pos(b.obj, x, y);
            lv_obj_set_size(b.obj, width, height);
            lv_chart_set_type(b.obj, LV_CHART_TYPE_LINE);
            lv_chart_set_point_count(b.obj, 30);
            lv_chart_set_range(b.obj, LV_CHART_AXIS_PRIMARY_Y, wmin, wmax);
            lv_chart_set_update_mode(b.obj, LV_CHART_UPDATE_MODE_SHIFT);
            lv_chart_set_div_line_count(b.obj, 0, 0);
            lv_obj_set_style_bg_opa(b.obj, LV_OPA_TRANSP, LV_PART_MAIN);
            lv_obj_set_style_border_width(b.obj, 0, LV_PART_MAIN);
            lv_obj_set_style_pad_all(b.obj, 0, LV_PART_MAIN);
            lv_obj_set_style_size(b.obj, 0, 0, LV_PART_INDICATOR);
            lv_obj_set_style_line_width(b.obj, 2, LV_PART_ITEMS);
            b.series = lv_chart_add_series(b.obj, lv_color_hex(b.base_color), LV_CHART_AXIS_PRIMARY_Y);
            if (!b.series) {
                lv_obj_delete(b.obj);
                b.obj = nullptr;
                break;
            }
        } else if (strcmp(type_str, "clock") == 0) {
            b.kind = WidgetKind::CLOCK;
            b.obj = lv_label_create(screen_);
            if (!b.obj) break;
            lv_obj_set_pos(b.obj, x, y);
            lv_obj_set_size(b.obj, width, height);
            lv_label_set_text(b.obj, "--:--");
            lv_obj_set_style_text_font(b.obj, resolve_widget_font(w["font_bin"] | "", w["font"] | 36), 0);
            lv_obj_set_style_text_color(b.obj, lv_color_hex(b.base_color), 0);
            lv_obj_set_style_text_align(b.obj, select_align(w["align"] | "right"), 0);
        } else {
            b.kind = WidgetKind::LABEL;
            b.obj = lv_label_create(screen_);
            if (!b.obj) break;
            lv_obj_set_pos(b.obj, x, y);
            lv_obj_set_size(b.obj, width, height);
            lv_label_set_long_mode(b.obj, LV_LABEL_LONG_CLIP);
            lv_label_set_text(b.obj, b.static_text[0] ? b.static_text : "--");
            lv_obj_set_style_text_font(b.obj, resolve_widget_font(w["font_bin"] | "", w["font"] | 14), 0);
            lv_obj_set_style_text_color(b.obj, lv_color_hex(b.base_color), 0);
            lv_obj_set_style_text_align(b.obj, select_align(w["align"] | "left"), 0);
        }

        binding_count_++;
    }

    last_hour_ = 255;
    last_min_ = 255;
    return true;
}

uint32_t Screen1Main::resolve_threshold_color(const WidgetBinding& b, float val) const {
    if (!std::isfinite(val)) return b.base_color;
    uint32_t col = b.base_color;
    float best_gt = -1e9f;
    for (uint8_t i = 0; i < b.thresh_count; ++i) {
        if (val > b.thresholds[i].gt && b.thresholds[i].gt >= best_gt) {
            best_gt = b.thresholds[i].gt;
            col = b.thresholds[i].color;
        }
    }
    return col;
}

void Screen1Main::format_value(const char* fmt, JsonVariantConst val, char* out, size_t out_len) {
    if (val.is<const char*>()) {
        format_str_value(fmt, val.as<const char*>(), out, out_len);
        return;
    }
    format_float_value(fmt, val.as<float>(), out, out_len);
}

void Screen1Main::update_telemetry(JsonObjectConst s1_data) {
    if (!bindings_) return;
    for (uint8_t i = 0; i < binding_count_; ++i) {
        WidgetBinding& b = bindings_[i];
        if (!b.obj || !b.sensor[0]) continue;
        JsonVariantConst val = s1_data[b.sensor];
        if (val.isNull()) continue;

        float fval = val.is<const char*>() ? strtof(val.as<const char*>(), nullptr) : val.as<float>();
        uint32_t col = resolve_threshold_color(b, fval);
        int32_t ival = safe_float_to_i32(fval, true);

        switch (b.kind) {
            case WidgetKind::LABEL: {
                char buf[48];
                format_value(b.fmt, val, buf, sizeof(buf));
                const char* cur = lv_label_get_text(b.obj);
                if (!b.has_val || !cur || strcmp(buf, cur) != 0) {
                    lv_label_set_text(b.obj, buf);
                }
                if (col != b.last_color) {
                    b.last_color = col;
                    lv_obj_set_style_text_color(b.obj, lv_color_hex(col), 0);
                }
                b.has_val = true;
                break;
            }
            case WidgetKind::ARC:
                if (!b.has_val || ival != b.last_ival) {
                    b.last_ival = ival;
                    lv_arc_set_value(b.obj, ival);
                }
                if (col != b.last_color) {
                    b.last_color = col;
                    lv_obj_set_style_arc_color(b.obj, lv_color_hex(col), LV_PART_INDICATOR);
                }
                b.has_val = true;
                break;
            case WidgetKind::BAR:
                if (!b.has_val || ival != b.last_ival) {
                    b.last_ival = ival;
                    lv_bar_set_value(b.obj, ival, LV_ANIM_OFF);
                }
                if (col != b.last_color) {
                    b.last_color = col;
                    lv_obj_set_style_bg_color(b.obj, lv_color_hex(col), LV_PART_INDICATOR);
                }
                b.has_val = true;
                break;
            case WidgetKind::SPARKLINE:
                if (b.series) {
                    lv_chart_set_next_value(b.obj, b.series, ival);
                }
                break;
            default:
                break;
        }
    }
}

void Screen1Main::update_clock(uint8_t hour, uint8_t minute) {
    if (!bindings_) return;
    if (hour == last_hour_ && minute == last_min_) return;
    last_hour_ = hour;
    last_min_ = minute;
    char buf[8];
    snprintf(buf, sizeof(buf), "%02u:%02u", hour, minute);
    for (uint8_t i = 0; i < binding_count_; ++i) {
        if (bindings_[i].kind == WidgetKind::CLOCK && bindings_[i].obj) {
            lv_label_set_text(bindings_[i].obj, buf);
        }
    }
}
