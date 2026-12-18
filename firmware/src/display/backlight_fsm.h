#ifndef BACKLIGHT_FSM_H
#define BACKLIGHT_FSM_H

#include <stdint.h>

enum class BacklightState : uint8_t {
    ACTIVE = 0,
    DIM = 1,
    OFF = 2,
};

/**
 * Strictly serial-driven backlight state machine.
 * Intentionally exposes NO on_touch() method: a dimmed/off screen acts as
 * the visual warning indicator that USB telemetry is disconnected.
 */
class BacklightFsm {
public:
    void configure(uint16_t dim_sec, uint16_t off_sec, uint8_t active_pct, uint8_t dim_pct) {
        dim_ms_ = static_cast<uint32_t>(dim_sec) * 1000UL;
        off_ms_ = static_cast<uint32_t>(off_sec) * 1000UL;
        active_pct_ = active_pct > 100 ? 100 : active_pct;
        dim_pct_ = dim_pct > 100 ? 100 : dim_pct;
    }

    void on_serial_rx(uint32_t now_ms) {
        last_rx_ms_ = now_ms;
        has_rx_ = true;
        state_ = BacklightState::ACTIVE;
    }

    uint8_t tick(uint32_t now_ms) {
        // Latch OFF across the 49.7-day millis() rollover; only on_serial_rx() or reset_boot() wakes
        if (state_ == BacklightState::OFF) {
            return 0;
        }
        if (!has_rx_) {
            // At boot before first host packet, check boot elapsed against off_ms_
            uint32_t elapsed = now_ms - boot_ms_;
            if (off_ms_ > 0 && elapsed >= off_ms_) {
                state_ = BacklightState::OFF;
                return 0;
            }
            if (dim_ms_ > 0 && elapsed >= dim_ms_) {
                state_ = BacklightState::DIM;
                return dim_pct_;
            }
            state_ = BacklightState::ACTIVE;
            return active_pct_;
        }

        uint32_t elapsed = now_ms - last_rx_ms_;
        if (off_ms_ > 0 && elapsed >= off_ms_) {
            state_ = BacklightState::OFF;
            return 0;
        }
        if (dim_ms_ > 0 && elapsed >= dim_ms_) {
            state_ = BacklightState::DIM;
            return dim_pct_;
        }
        state_ = BacklightState::ACTIVE;
        return active_pct_;
    }

    void reset_boot(uint32_t now_ms) {
        boot_ms_ = now_ms;
        last_rx_ms_ = now_ms;
        has_rx_ = false;
        state_ = BacklightState::ACTIVE;
    }

    BacklightState state() const { return state_; }
    bool is_off() const { return state_ == BacklightState::OFF; }

private:
    uint32_t dim_ms_ = 30000UL;
    uint32_t off_ms_ = 60000UL;
    uint8_t active_pct_ = 100;
    uint8_t dim_pct_ = 15;
    uint32_t boot_ms_ = 0;
    uint32_t last_rx_ms_ = 0;
    bool has_rx_ = false;
    BacklightState state_ = BacklightState::ACTIVE;
};

#endif // BACKLIGHT_FSM_H
