// Copyright 2026-2027 Ethan Wu
// SPDX-License-Identifier: Apache-2.0

#ifndef CONSORTIUM_COUNTER_H
#define CONSORTIUM_COUNTER_H

#include <stdint.h>
#include <stddef.h>
#include <stdbool.h>

enum { COUNTER_BYTES = 8, COUNTER_ADDRESS = 256 };

static inline void counter_packet(uint8_t *p, uint8_t op, uint16_t seq, uint32_t value)
{
    p[0] = 1;
    p[1] = op;
    p[2] = (uint8_t)seq;
    p[3] = (uint8_t)(seq >> 8);
    for (unsigned i = 0; i < 4; ++i)
        p[4 + i] = (uint8_t)(value >> (8 * i));
}

// Decode bytes directly. RPMsg payloads need no C alignment or struct padding.
static inline bool counter_reply(const uint8_t *p, size_t len, uint8_t *out)
{
    if (len != COUNTER_BYTES || p[0] != 1 || p[1] != 1)
        return false;
    uint16_t seq = (uint16_t)p[2] | ((uint16_t)p[3] << 8);
    uint32_t value = 0;
    for (unsigned i = 0; i < 4; ++i)
        value |= (uint32_t)p[4 + i] << (8 * i);
    counter_packet(out, 0x81, seq, value + 1u);
    return true;
}

#endif
