#ifndef XPT2046_BITBANG_H
#define XPT2046_BITBANG_H

#include "../config.h"
#include <lvgl.h>
#include <stdint.h>

using SwipeCallback = void (*)(int8_t direction); // +1 = next (swipe left), -1 = prev (swipe right)

class Xpt2046Touch {
public:
    void init(const RuntimeConfig& cfg, SwipeCallback on_swipe);
    void update_calibration(const RuntimeConfig& cfg);
    void set_locked_off(bool off) { locked_off_ = off; }

private:
    RuntimeConfig cal_{};
    SwipeCallback on_swipe_ = nullptr;
    bool locked_off_ = false;
    bool pressing_ = false;
    int16_t start_x_ = 0;
    int16_t start_y_ = 0;
    int16_t last_x_ = 0;
    int16_t last_y_ = 0;

    bool read_raw(uint16_t& rx, uint16_t& ry, uint16_t& rz);
    uint16_t spi_transfer16(uint8_t cmd);
    static void indev_read_cb(lv_indev_t* indev, lv_indev_data_t* data);
};

#endif // XPT2046_BITBANG_H
