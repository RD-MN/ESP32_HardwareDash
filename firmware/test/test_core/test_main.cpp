#include "config.h"
#include "display/backlight_fsm.h"
#include "protocol/crc8.h"
#include "protocol/frame_crc.h"
#include "storage/sd_filename.h"
#include "ui/screen1_format.h"
#include <cmath>
#include <limits>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <unity.h>

static void build_framed(const char* body_without_close, char* out, size_t out_len) {
    char plain[256];
    snprintf(plain, sizeof(plain), "%s}", body_without_close);
    uint8_t crc = crc8_maxim(reinterpret_cast<const uint8_t*>(plain), strlen(plain));
    snprintf(out, out_len, "%s,\"crc\":%u}", body_without_close, static_cast<unsigned>(crc));
}

void test_crc8_maxim_vectors(void) {
    TEST_ASSERT_EQUAL_UINT8(0x00, crc8_maxim(reinterpret_cast<const uint8_t*>(""), 0));
    TEST_ASSERT_EQUAL_UINT8(0xA1, crc8_maxim(reinterpret_cast<const uint8_t*>("123456789"), 9));
}

void test_verify_raw_frame_crc_strict(void) {
    char frame[256];
    build_framed("{\"t\":\"cfg_set\",\"seq\":7,\"bri\":80", frame, sizeof(frame));
    const char* tag = strstr(frame, ",\"crc\":");
    TEST_ASSERT_NOT_NULL(tag);
    uint8_t expected = static_cast<uint8_t>(strtoul(tag + 7, nullptr, 10));

    TEST_ASSERT_TRUE(verify_raw_frame_crc(frame, strlen(frame), expected));
    TEST_ASSERT_FALSE(verify_raw_frame_crc(frame, strlen(frame), static_cast<uint8_t>(expected ^ 0xFF)));

    // Trailing whitespace is tolerated
    char ws[270];
    snprintf(ws, sizeof(ws), "%s   \r\n", frame);
    TEST_ASSERT_TRUE(verify_raw_frame_crc(ws, strlen(ws), expected));

    // Trailing unauthenticated field after "crc" MUST be rejected
    char attack[300];
    snprintf(attack, sizeof(attack), "{\"t\":\"cfg_set\",\"seq\":7,\"bri\":80,\"crc\":%u,\"bri\":0}",
             static_cast<unsigned>(expected));
    TEST_ASSERT_FALSE(verify_raw_frame_crc(attack, strlen(attack), expected));

    // Trailing garbage after '}' MUST be rejected
    char garbage[300];
    snprintf(garbage, sizeof(garbage), "%s junk", frame);
    TEST_ASSERT_FALSE(verify_raw_frame_crc(garbage, strlen(garbage), expected));

    // Nested "crc" inside a string literal without trailing real crc MUST be rejected
    const char* nested = "{\"t\":\"layout_set\",\"note\":\",\\\"crc\\\":0\"}";
    TEST_ASSERT_FALSE(verify_raw_frame_crc(nested, strlen(nested), 0));
}

void test_backlight_fsm_rollover_latch(void) {
    BacklightFsm fsm;
    fsm.configure(30, 60, 100, 15);
    fsm.reset_boot(1000);
    fsm.on_serial_rx(1000);
    TEST_ASSERT_EQUAL_UINT8(100, fsm.tick(10000));
    TEST_ASSERT_EQUAL_UINT8(15, fsm.tick(31000));
    TEST_ASSERT_EQUAL_UINT8(0, fsm.tick(61000));
    TEST_ASSERT_TRUE(fsm.is_off());

    // Simulate 49.7-day uint32_t rollover while OFF: must stay latched OFF
    uint32_t rolled = 1500;
    TEST_ASSERT_EQUAL_UINT8(0, fsm.tick(rolled));
    TEST_ASSERT_TRUE(fsm.is_off());

    // Only valid serial RX wakes it
    fsm.on_serial_rx(rolled);
    TEST_ASSERT_FALSE(fsm.is_off());
    TEST_ASSERT_EQUAL_UINT8(100, fsm.tick(rolled));
}

void test_sd_filename_and_chunk_index(void) {
    TEST_ASSERT_TRUE(is_safe_sd_filename("log_000001.csv"));
    TEST_ASSERT_TRUE(is_safe_sd_filename("events.log"));
    TEST_ASSERT_FALSE(is_safe_sd_filename("."));
    TEST_ASSERT_FALSE(is_safe_sd_filename(".."));
    TEST_ASSERT_FALSE(is_safe_sd_filename(".hidden"));
    TEST_ASSERT_FALSE(is_safe_sd_filename("a/b.csv"));
    TEST_ASSERT_FALSE(is_safe_sd_filename("a\\b.csv"));
    TEST_ASSERT_FALSE(is_safe_sd_filename(""));
    TEST_ASSERT_FALSE(is_safe_sd_filename("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")); // 41 chars

    uint32_t idx = 0;
    TEST_ASSERT_TRUE(parse_sd_chunk_index("log_000001.csv", idx));
    TEST_ASSERT_EQUAL_UINT32(1, idx);
    TEST_ASSERT_TRUE(parse_sd_chunk_index("/logs/telemetry/log_000042.csv", idx));
    TEST_ASSERT_EQUAL_UINT32(42, idx);
    TEST_ASSERT_FALSE(parse_sd_chunk_index("log_1.csv.bak", idx));
    TEST_ASSERT_FALSE(parse_sd_chunk_index("log_.csv", idx));
    TEST_ASSERT_FALSE(parse_sd_chunk_index("events.log", idx));
}

void test_screen1_format_safety(void) {
    TEST_ASSERT_EQUAL_HEX32(0x38BDF8, parse_hex_color_strict("#38BDF8", 0xFFFFFF));
    TEST_ASSERT_EQUAL_HEX32(0xFFFFFF, parse_hex_color_strict("#38BDG8", 0xFFFFFF));
    TEST_ASSERT_EQUAL_HEX32(0xFFFFFF, parse_hex_color_strict("#12345", 0xFFFFFF));
    TEST_ASSERT_EQUAL_HEX32(0xFFFFFF, parse_hex_color_strict("#1234567", 0xFFFFFF));

    TEST_ASSERT_EQUAL_INT32(0, safe_float_to_i32(NAN, true));
    TEST_ASSERT_EQUAL_INT32(0, safe_float_to_i32(INFINITY, false));
    TEST_ASSERT_EQUAL_INT32(0, safe_float_to_i32(-INFINITY, false));
    TEST_ASSERT_EQUAL_INT32(76, safe_float_to_i32(75.6f, true));
    TEST_ASSERT_EQUAL_INT32(-76, safe_float_to_i32(-75.6f, true));

    char out[48];
    format_float_value("{:.1}°C", NAN, out, sizeof(out));
    TEST_ASSERT_EQUAL_STRING("--°C", out);
    format_float_value("{} W", 87.6f, out, sizeof(out));
    TEST_ASSERT_EQUAL_STRING("88 W", out);
    format_str_value("Temp: {:.1}", "ok", out, sizeof(out));
    TEST_ASSERT_EQUAL_STRING("Temp: ok", out);
}

void test_valid_serial_baud(void) {
    TEST_ASSERT_TRUE(is_valid_serial_baud(460800UL));
    TEST_ASSERT_TRUE(is_valid_serial_baud(115200UL));
    TEST_ASSERT_FALSE(is_valid_serial_baud(9600UL));
    TEST_ASSERT_FALSE(is_valid_serial_baud(0UL));
}

int main(int argc, char** argv) {
    (void)argc;
    (void)argv;
    UNITY_BEGIN();
    RUN_TEST(test_crc8_maxim_vectors);
    RUN_TEST(test_verify_raw_frame_crc_strict);
    RUN_TEST(test_backlight_fsm_rollover_latch);
    RUN_TEST(test_sd_filename_and_chunk_index);
    RUN_TEST(test_screen1_format_safety);
    RUN_TEST(test_valid_serial_baud);
    return UNITY_END();
}
