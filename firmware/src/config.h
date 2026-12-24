#ifndef CONFIG_H
#define CONFIG_H

#include <stdint.h>
#include <stddef.h>

// Firmware identity
constexpr const char* FW_VERSION = "2.0.7";
constexpr uint8_t PROTO_VERSION = 2;
constexpr const char* BOARD_NAME = "ESP32-2432S028R";

// Serial transport
constexpr uint32_t SERIAL_BAUD = 460800;
inline bool is_valid_serial_baud(uint32_t b) { return b == 115200UL || b == 460800UL; }
constexpr size_t SERIAL_RX_HW_BUF = 8192;
constexpr size_t SERIAL_LINE_MAX = 8192;

// Display geometry (landscape rotation=3)
constexpr uint16_t SCREEN_W = 320;
constexpr uint16_t SCREEN_H = 240;
constexpr uint8_t TFT_ROTATION = 3;
constexpr uint16_t PAGE_DOTS_H = 14;
constexpr uint16_t DRAW_BUF_LINES = 24;

// Backlight LEDC PWM (GPIO 21)
constexpr uint8_t BL_PIN = 21;
constexpr uint32_t BL_PWM_FREQ = 5000;
constexpr uint8_t BL_PWM_RES = 8;
constexpr uint8_t BL_PWM_CH = 0;

// Default firmware settings
constexpr uint16_t DEFAULT_DIM_SEC = 30;
constexpr uint16_t DEFAULT_OFF_SEC = 60;
constexpr uint8_t DEFAULT_BRI_PCT = 100;
constexpr uint8_t DEFAULT_DIM_BRI_PCT = 15;
constexpr uint16_t DEFAULT_SD_SEC = 5;

// XPT2046 resistive touch (bit-bang SPI, separate from HSPI/VSPI)
constexpr uint8_t TOUCH_CLK = 25;
constexpr uint8_t TOUCH_CS = 33;
constexpr uint8_t TOUCH_MOSI = 32;
constexpr uint8_t TOUCH_MISO = 39;
constexpr uint8_t TOUCH_IRQ = 36;
constexpr uint16_t TOUCH_Z_THRESHOLD = 400;
constexpr int16_t TOUCH_RAW_X_MIN = 200;
constexpr int16_t TOUCH_RAW_X_MAX = 3850;
constexpr int16_t TOUCH_RAW_Y_MIN = 250;
constexpr int16_t TOUCH_RAW_Y_MAX = 3800;
constexpr int16_t SWIPE_MIN_DX = 45;

// MicroSD (VSPI)
constexpr uint8_t SD_SCK = 18;
constexpr uint8_t SD_MISO = 19;
constexpr uint8_t SD_MOSI = 23;
constexpr uint8_t SD_CS = 5;
constexpr uint32_t SD_SPI_FREQ = 20000000;

// SD circular ring logger limits
constexpr uint32_t SD_CHUNK_MAX_BYTES = 4UL * 1024 * 1024;       // 4 MB per CSV chunk
constexpr uint64_t SD_QUOTA_BYTES = 1800ULL * 1024 * 1024;       // 1800 MB cap (~450 files on 2GB card)
constexpr size_t SD_FLUSH_BYTES = 3584;                          // Flush threshold inside 4 KB buffer
constexpr uint32_t SD_FLUSH_MS = 10000;                          // Max age before flush
constexpr uint32_t SD_EVENTS_MAX_BYTES = 1024UL * 1024;          // 1 MB events.log rotation

// UI limits
constexpr uint8_t SCREEN_COUNT = 3;
constexpr uint8_t MAX_S1_WIDGETS = 24;
constexpr uint8_t MAX_S2_ROWS = 24;
constexpr uint8_t NET_HISTORY_POINTS = 60;

struct RuntimeConfig {
    uint32_t baud = SERIAL_BAUD;
    uint16_t dim_sec = DEFAULT_DIM_SEC;
    uint16_t off_sec = DEFAULT_OFF_SEC;
    uint8_t bri = DEFAULT_BRI_PCT;
    uint8_t dim_bri = DEFAULT_DIM_BRI_PCT;
    uint16_t sd_sec = DEFAULT_SD_SEC;
    // Touch calibration (landscape 320x240)
    int16_t tx_min = TOUCH_RAW_X_MIN;
    int16_t tx_max = TOUCH_RAW_X_MAX;
    int16_t ty_min = TOUCH_RAW_Y_MIN;
    int16_t ty_max = TOUCH_RAW_Y_MAX;
};

#endif // CONFIG_H
