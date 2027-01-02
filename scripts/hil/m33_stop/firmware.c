// Copyright 2026-2027 Ethan Wu
// SPDX-License-Identifier: Apache-2.0

// i.MX 93 M33 image for measure.c. It counts in DRAM for as long as it runs,
// so Linux can see when the core really stops. It stays in secure state and
// needs no resource table, interrupts or stack.
#include <stdint.h>

#define SHARED ((volatile uint32_t *)0xa4000000u) // vdev0vring0, reserved by Linux
#define VTOR (*(volatile uint32_t *)0xe000ed08u)
#define MAGIC 0x57093303u

extern const uintptr_t vectors[16];

__attribute__((noreturn)) static void fault(void)
{
    SHARED[2] = 0xdead0000u;
    for (;;)
        __asm volatile("wfi");
}

__attribute__((noreturn)) void reset(void)
{
    // The boot ROM's own fault handler resets the whole SoC.
    VTOR = (uint32_t)vectors;
    __asm volatile("dsb\n isb");
    SHARED[2] = 0;
    SHARED[0] = 0;
    SHARED[1] = MAGIC;
    for (uint32_t n = 1;; ++n) {
        SHARED[0] = n;
        __asm volatile("dsb");
    }
}

__attribute__((section(".vectors"), used)) const uintptr_t vectors[16] = {
    0x20001000, (uintptr_t)reset, [2 ... 15] = (uintptr_t)fault,
};
