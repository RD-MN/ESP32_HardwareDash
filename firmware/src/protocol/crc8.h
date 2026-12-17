#ifndef CRC8_H
#define CRC8_H

#include <stddef.h>
#include <stdint.h>

/**
 * CRC8-MAXIM (poly 0x31, reflected 0x8C, init 0x00, xorout 0x00).
 * Test vector: "123456789" -> 0xA1.
 */
inline uint8_t crc8_maxim(const uint8_t* data, size_t len) {
    uint8_t crc = 0x00;
    for (size_t i = 0; i < len; ++i) {
        crc ^= data[i];
        for (uint8_t b = 0; b < 8; ++b) {
            if (crc & 0x01) {
                crc = (crc >> 1) ^ 0x8C;
            } else {
                crc >>= 1;
            }
        }
    }
    return crc;
}

#endif // CRC8_H
