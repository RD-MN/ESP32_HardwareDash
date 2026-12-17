#ifndef DISPLAY_DRIVER_H
#define DISPLAY_DRIVER_H

#include <lvgl.h>
#include <stdint.h>

class DisplayDriver {
public:
    bool init();
    void set_backlight_pct(uint8_t pct);
    uint8_t current_pct() const { return current_pct_; }

private:
    uint8_t current_pct_ = 100;
    static void flush_cb(lv_display_t* disp, const lv_area_t* area, uint8_t* px_map);
    static uint32_t tick_cb();
};

#endif // DISPLAY_DRIVER_H
