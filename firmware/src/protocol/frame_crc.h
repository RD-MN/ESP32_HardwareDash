#ifndef FRAME_CRC_H
#define FRAME_CRC_H

#include "crc8.h"
#include <stddef.h>
#include <stdint.h>
#include <string.h>

/**
 * Strictly validates that `,"crc":<0..255>}` is the FINAL field of the JSON
 * object (allowing only optional ASCII spaces/tabs around the digits and
 * trailing whitespace), and checks CRC8-MAXIM over `raw[0..tag_pos] + '}'`.
 * Rejects trailing unauthenticated fields after `"crc"` or garbage after `}`.
 */
inline bool verify_raw_frame_crc(const char* raw, size_t len, uint8_t expected_crc) {
    if (!raw) return false;
    while (len > 0 && (raw[len - 1] == ' ' || raw[len - 1] == '\t' || raw[len - 1] == '\r' || raw[len - 1] == '\n')) {
        --len;
    }
    if (len < 10 || raw[len - 1] != '}') return false;

    size_t pos = len - 1; // points at final '}'
    while (pos > 0 && (raw[pos - 1] == ' ' || raw[pos - 1] == '\t')) {
        --pos;
    }

    size_t digits_end = pos;
    while (pos > 0 && raw[pos - 1] >= '0' && raw[pos - 1] <= '9') {
        --pos;
    }
    size_t digits_start = pos;
    size_t digit_count = digits_end - digits_start;
    if (digit_count == 0 || digit_count > 3) return false;

    uint32_t parsed = 0;
    for (size_t i = digits_start; i < digits_end; ++i) {
        parsed = parsed * 10U + static_cast<uint32_t>(raw[i] - '0');
    }
    if (parsed > 255U || static_cast<uint8_t>(parsed) != expected_crc) return false;

    while (pos > 0 && (raw[pos - 1] == ' ' || raw[pos - 1] == '\t')) {
        --pos;
    }
    const char* needle = ",\"crc\":";
    if (pos < 8) return false; // at least "{" before ,"crc":
    size_t tag_pos = pos - 7;
    if (memcmp(raw + tag_pos, needle, 7) != 0) return false;

    uint8_t crc = crc8_maxim_update(0x00, reinterpret_cast<const uint8_t*>(raw), tag_pos);
    const uint8_t close_brace = '}';
    crc = crc8_maxim_update(crc, &close_brace, 1);
    return crc == expected_crc;
}

#endif // FRAME_CRC_H
