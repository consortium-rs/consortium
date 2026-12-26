// Copyright 2026 Ethan Wu
// SPDX-License-Identifier: Apache-2.0

#pragma once

#include <stdint.h>
#include "PERI_MU.h"
#include <metal/sys.h>
#include <openamp/open_amp.h>

#ifdef IMX93
// MCUXpresso exposes MU1_A but omits the Cortex-M33's MU1_B alias.
#define MAILBOX ((MU_Type *)0x44230000u)
#define VRING_BASE 0xa4000000u
#else
#define MAILBOX MU7_MUB
#define VRING_BASE 0x88000000u
#define TABLE_ADDRESS 0x88220000u
#endif
#define RING_SIZE 0x8000u
#define POOL_BASE (VRING_BASE + 0x20000u)
#define POOL_SIZE 0x100000u

struct table {
    uint32_t version, count, reserved[2], offset;
    struct fw_rsc_vdev vdev;
    struct fw_rsc_vdev_vring rings[2];
};

extern struct table resources;

static inline uint8_t wait_for_driver(void)
{
    const volatile struct table *live = &resources;
    uint8_t status;
    do {
        status = live->vdev.status;
    } while (!(status & VIRTIO_CONFIG_STATUS_DRIVER_OK));
    __DMB();
    return status;
}

#ifdef IMX93
// Only these Linux-owned fields cross the i.MX 93 secure boundary.
struct driver {
    uint32_t features;
    uint32_t ring[2];
    uint8_t status;
};
extern volatile struct driver handoff;
#endif
