#include "display_driver.h"
#include "../config.h"
#include <Arduino.h>
#include <TFT_eSPI.h>

namespace {
TFT_eSPI g_tft = TFT_eSPI(240, 320);
uint16_t g_draw_buf[SCREEN_W * DRAW_BUF_LINES];
} // namespace

uint32_t DisplayDriver::tick_cb() {
    return millis();
}

void DisplayDriver::flush_cb(lv_display_t* disp, const lv_area_t* area, uint8_t* px_map) {
    uint32_t w = static_cast<uint32_t>(area->x2 - area->x1 + 1);
    uint32_t h = static_cast<uint32_t>(area->y2 - area->y1 + 1);

    g_tft.startWrite();
    g_tft.setAddrWindow(area->x1, area->y1, w, h);
    g_tft.pushColors(reinterpret_cast<uint16_t*>(px_map), w * h, true);
    g_tft.endWrite();

    lv_display_flush_ready(disp);
}

bool DisplayDriver::init() {
    g_tft.begin();
    g_tft.setRotation(TFT_ROTATION);
    g_tft.fillScreen(TFT_BLACK);

#if ESP_ARDUINO_VERSION_MAJOR >= 3
    ledcAttach(BL_PIN, BL_PWM_FREQ, BL_PWM_RES);
#else
    ledcSetup(BL_PWM_CH, BL_PWM_FREQ, BL_PWM_RES);
    ledcAttachPin(BL_PIN, BL_PWM_CH);
#endif
    current_pct_ = 255;
    sleeping_ = false;
    set_backlight_pct(DEFAULT_BRI_PCT);

    lv_init();
    lv_tick_set_cb(tick_cb);

    lv_display_t* disp = lv_display_create(SCREEN_W, SCREEN_H);
    if (!disp) {
        return false;
    }
    lv_display_set_flush_cb(disp, flush_cb);
    lv_display_set_buffers(disp, g_draw_buf, nullptr, sizeof(g_draw_buf), LV_DISPLAY_RENDER_MODE_PARTIAL);
    return true;
}

void DisplayDriver::set_backlight_pct(uint8_t pct) {
    if (pct > 100) pct = 100;
    if (sleeping_ && pct > 0) return;
    if (pct == current_pct_) return;
    current_pct_ = pct;
    uint32_t duty = (static_cast<uint32_t>(pct) * 255UL) / 100UL;
#if ESP_ARDUINO_VERSION_MAJOR >= 3
    ledcWrite(BL_PIN, duty);
#else
    ledcWrite(BL_PWM_CH, duty);
#endif
}

void DisplayDriver::set_sleep(bool sleep) {
    if (sleep == sleeping_) return;
    if (sleep) {
        set_backlight_pct(0);
        g_tft.startWrite();
        g_tft.writecommand(0x28); // DISPOFF
        g_tft.writecommand(0x10); // SLPIN
        g_tft.endWrite();
        sleeping_ = true;
    } else {
        g_tft.startWrite();
        g_tft.writecommand(0x11); // SLPOUT
        g_tft.endWrite();
        delay(120);
        g_tft.startWrite();
        g_tft.writecommand(0x29); // DISPON
        g_tft.endWrite();
        sleeping_ = false;
    }
}
