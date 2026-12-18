#include "xpt2046_bitbang.h"
#include <Arduino.h>
#include <stdlib.h>

namespace {
Xpt2046Touch* g_touch_instance = nullptr;

inline uint16_t median3(uint16_t a, uint16_t b, uint16_t c) {
    if (a > b) { uint16_t t = a; a = b; b = t; }
    if (b > c) { uint16_t t = b; b = c; c = t; }
    if (a > b) { uint16_t t = a; a = b; b = t; }
    return b;
}

inline int16_t map_clamp(int32_t v, int32_t in_min, int32_t in_max, int32_t out_min, int32_t out_max) {
    if (in_max == in_min) return static_cast<int16_t>(out_min);
    int32_t res = (v - in_min) * (out_max - out_min) / (in_max - in_min) + out_min;
    int32_t lo = out_min < out_max ? out_min : out_max;
    int32_t hi = out_min > out_max ? out_min : out_max;
    if (res < lo) res = lo;
    if (res > hi) res = hi;
    return static_cast<int16_t>(res);
}
} // namespace

void Xpt2046Touch::init(const RuntimeConfig& cfg, SwipeCallback on_swipe) {
    cal_ = cfg;
    on_swipe_ = on_swipe;
    g_touch_instance = this;

    pinMode(TOUCH_CS, OUTPUT);
    digitalWrite(TOUCH_CS, HIGH);
    pinMode(TOUCH_CLK, OUTPUT);
    digitalWrite(TOUCH_CLK, LOW);
    pinMode(TOUCH_MOSI, OUTPUT);
    digitalWrite(TOUCH_MOSI, LOW);
    pinMode(TOUCH_MISO, INPUT);
    pinMode(TOUCH_IRQ, INPUT);

    lv_indev_t* indev = lv_indev_create();
    lv_indev_set_type(indev, LV_INDEV_TYPE_POINTER);
    lv_indev_set_read_cb(indev, indev_read_cb);
}

void Xpt2046Touch::update_calibration(const RuntimeConfig& cfg) {
    cal_ = cfg;
}

uint16_t Xpt2046Touch::spi_transfer16(uint8_t cmd) {
    for (int8_t bit = 7; bit >= 0; --bit) {
        digitalWrite(TOUCH_MOSI, (cmd >> bit) & 0x01);
        digitalWrite(TOUCH_CLK, HIGH);
        delayMicroseconds(1);
        digitalWrite(TOUCH_CLK, LOW);
        delayMicroseconds(1);
    }
    digitalWrite(TOUCH_MOSI, LOW);

    // Clock 1 BUSY/settling cycle (clock 9) before reading D11..D0 (clocks 10..21)
    digitalWrite(TOUCH_CLK, HIGH);
    delayMicroseconds(1);
    digitalWrite(TOUCH_CLK, LOW);
    delayMicroseconds(1);

    uint16_t val = 0;
    for (int8_t bit = 11; bit >= 0; --bit) {
        digitalWrite(TOUCH_CLK, HIGH);
        delayMicroseconds(1);
        if (digitalRead(TOUCH_MISO)) {
            val |= (1U << bit);
        }
        digitalWrite(TOUCH_CLK, LOW);
        delayMicroseconds(1);
    }
    // Clock out trailing 3 dummy bits (clocks 22..24) to complete 24-clock XPT2046 frame
    for (uint8_t i = 0; i < 3; ++i) {
        digitalWrite(TOUCH_CLK, HIGH);
        delayMicroseconds(1);
        digitalWrite(TOUCH_CLK, LOW);
        delayMicroseconds(1);
    }
    return val;
}

bool Xpt2046Touch::read_raw(uint16_t& rx, uint16_t& ry, uint16_t& rz) {
    if (digitalRead(TOUCH_IRQ) == HIGH) {
        return false;
    }

    digitalWrite(TOUCH_CS, LOW);
    uint16_t z1 = spi_transfer16(0xB1); // Z1
    uint16_t z2 = spi_transfer16(0xC1); // Z2
    int32_t z = static_cast<int32_t>(z1) + 4095 - static_cast<int32_t>(z2);
    if (z < TOUCH_Z_THRESHOLD) {
        digitalWrite(TOUCH_CS, HIGH);
        return false;
    }

    uint16_t xs[3], ys[3];
    for (uint8_t i = 0; i < 3; ++i) {
        xs[i] = spi_transfer16(0xD1); // X
        ys[i] = spi_transfer16(0x91); // Y
    }
    spi_transfer16(0xD0); // Power down IRQ enabled
    digitalWrite(TOUCH_CS, HIGH);

    rx = median3(xs[0], xs[1], xs[2]);
    ry = median3(ys[0], ys[1], ys[2]);
    rz = static_cast<uint16_t>(z);
    return true;
}

void Xpt2046Touch::indev_read_cb(lv_indev_t* /*indev*/, lv_indev_data_t* data) {
    if (!g_touch_instance || g_touch_instance->locked_off_) {
        if (g_touch_instance) g_touch_instance->pressing_ = false;
        data->state = LV_INDEV_STATE_RELEASED;
        return;
    }

    uint16_t rx = 0, ry = 0, rz = 0;
    if (g_touch_instance->read_raw(rx, ry, rz)) {
        // On CYD (rotation=3), XPT2046 raw Y (0x91) maps inverted to 320px X and raw X (0xD1) maps to 240px Y
        int16_t px = map_clamp(ry, g_touch_instance->cal_.tx_min, g_touch_instance->cal_.tx_max, SCREEN_W - 1, 0);
        int16_t py = map_clamp(rx, g_touch_instance->cal_.ty_min, g_touch_instance->cal_.ty_max, 0, SCREEN_H - 1);

        if (!g_touch_instance->pressing_) {
            g_touch_instance->pressing_ = true;
            g_touch_instance->start_x_ = px;
            g_touch_instance->start_y_ = py;
        }
        g_touch_instance->last_x_ = px;
        g_touch_instance->last_y_ = py;

        data->state = LV_INDEV_STATE_PRESSED;
        data->point.x = px;
        data->point.y = py;
    } else {
        if (g_touch_instance->pressing_) {
            g_touch_instance->pressing_ = false;
            int16_t dx = g_touch_instance->last_x_ - g_touch_instance->start_x_;
            int16_t dy = g_touch_instance->last_y_ - g_touch_instance->start_y_;
            if (abs(dx) >= SWIPE_MIN_DX && abs(dx) > (abs(dy) * 3) / 2) {
                if (g_touch_instance->on_swipe_) {
                    // Swipe left (dx < 0) -> next screen (+1); swipe right (dx > 0) -> prev screen (-1)
                    g_touch_instance->on_swipe_(dx < 0 ? 1 : -1);
                }
            }
        }
        data->state = LV_INDEV_STATE_RELEASED;
    }
}
