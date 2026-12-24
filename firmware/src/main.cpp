#include "config.h"
#include "display/backlight_fsm.h"
#include "display/display_driver.h"
#include "protocol/serial_protocol.h"
#include "storage/sd_logger.h"
#include "storage/storage_manager.h"
#include "touch/xpt2046_bitbang.h"
#include "ui/ui_manager.h"
#include <Arduino.h>
#include <ArduinoJson.h>

namespace {
RuntimeConfig g_cfg;
BacklightFsm g_bl_fsm;
DisplayDriver g_display;
Xpt2046Touch g_touch;
StorageManager g_storage;
SdRingLogger g_sd;
UiManager g_ui;
SerialProtocol g_proto;

uint32_t g_last_clock_ms = 0;

void on_touch_swipe(int8_t dir) {
    g_ui.step_screen(dir);
}

void on_ui_screen_changed(uint8_t scr_id) {
    g_proto.send_screen_changed(scr_id);
}
} // namespace

void setup() {
    g_storage.init();
    g_storage.load_config(g_cfg);
    if (!is_valid_serial_baud(g_cfg.baud)) g_cfg.baud = SERIAL_BAUD;

    Serial.setRxBufferSize(SERIAL_RX_HW_BUF);
    Serial.begin(g_cfg.baud);

    g_bl_fsm.configure(g_cfg.dim_sec, g_cfg.off_sec, g_cfg.bri, g_cfg.dim_bri);
    g_bl_fsm.reset_boot(millis());

    g_display.init();
    g_display.set_backlight_pct(g_cfg.bri);

    g_sd.init();
    g_sd.log_event("INFO", "boot");

    JsonDocument layout_doc;
    g_storage.load_layout(layout_doc);
    g_ui.init(layout_doc, on_ui_screen_changed, &g_sd, &g_storage);

    g_touch.init(g_cfg, on_touch_swipe);
    g_proto.init(&g_cfg, &g_bl_fsm, &g_storage, &g_sd, &g_ui);
}

void loop() {
    uint32_t now = millis();

    g_proto.poll(now);

    uint8_t target_pct = g_bl_fsm.tick(now);
    bool is_off = g_bl_fsm.is_off();
    bool was_sleeping = g_display.is_sleeping();

    g_display.set_sleep(is_off);
    g_touch.set_locked_off(is_off);

    if (!is_off) {
        if (was_sleeping || (now - g_last_clock_ms >= 1000UL)) {
            g_last_clock_ms = now;
            if (g_proto.has_time_sync()) {
                uint8_t hh = 0, mm = 0;
                g_proto.local_hm(now, hh, mm);
                g_ui.update_clock(hh, mm);
            }
        }
        if (was_sleeping) {
            lv_timer_handler();
        }
        g_display.set_backlight_pct(target_pct);
    }

    g_sd.tick_flush(now);

    if (!is_off && !was_sleeping) {
        lv_timer_handler();
    }
    if (Serial.available() == 0) {
        delay(5);
    }
}
