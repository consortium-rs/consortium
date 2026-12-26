// Copyright 2026 Ethan Wu
// SPDX-License-Identifier: Apache-2.0

#include "platform.h"
#include <openamp/remoteproc_virtio.h>
#include "../counter_service.h"

extern uint32_t _stack, _load_data, _data, _edata, _bss, _end, _heap_limit;

static void halt(void)
{
    for (;;)
        __WFI();
}

// libmetal allocates its virtqueues during startup. Keep the stack separate.
void *_sbrk(int increment)
{
    static uintptr_t next = (uintptr_t)&_end;
    uintptr_t old = next;
    if (increment < 0 || (uintptr_t)increment > (uintptr_t)&_heap_limit - old)
        return (void *)-1;
    next += increment;
    return (void *)old;
}

#define NAME_SERVICE (1u << VIRTIO_RPMSG_F_NS)
#define RING(id) { .da = FW_RSC_U32_ADDR_ANY, .align = 16, .num = 16, .notifyid = (id) }
#define TABLE_INIT { .version = 1, .count = 1, .offset = offsetof(struct table, vdev), \
    .vdev = { .type = RSC_VDEV, .id = VIRTIO_ID_RPMSG, .dfeatures = NAME_SERVICE, \
              .num_of_vrings = 2 }, .rings = { RING(0), RING(1) } }

__attribute__((section(".resource_table"), used))
struct table resources = TABLE_INIT;

#ifdef IMX93
__attribute__((section(".handoff"))) volatile struct driver handoff;
// OpenAMP needs a local view. The live Linux table stays in secure TCM.
static struct table local = TABLE_INIT;
#endif

static struct table *attach(void)
{
#ifdef IMX93
    uint8_t status = handoff.status;
    local.vdev.status = status;
    local.vdev.gfeatures = handoff.features;
    for (unsigned i = 0; i < 2; ++i)
        local.rings[i].da = handoff.ring[i];
    struct table *t = &local;
#else
    uint8_t status = wait_for_driver();
    struct table *t = &resources;
#endif
    if ((status & (VIRTIO_CONFIG_STATUS_NEEDS_RESET | VIRTIO_CONFIG_STATUS_FAILED)) ||
        !(t->vdev.gfeatures & NAME_SERVICE) || t->rings[0].da != VRING_BASE ||
        t->rings[1].da != VRING_BASE + RING_SIZE)
        halt();
    return t;
}

static int notify(void *context, uint32_t id)
{
    (void)context;
    __DMB();
    while (!(MAILBOX->TSR & MU_TSR_TE1_MASK))
        __NOP();
    MAILBOX->TR[1] = id << 16;
    return 0;
}

static void serve(void)
{
    static struct rpmsg_virtio_device rpmsg;
    static struct rpmsg_endpoint endpoint;
    struct table *t = attach();
    struct metal_init_params params = METAL_INIT_DEFAULTS;
    if (metal_init(&params))
        halt();

    // Identity-mapped regions stay live for the whole polling loop.
    struct metal_io_region table_io, ring_io, pool_io;
    metal_phys_addr_t table = (uintptr_t)t, rings = VRING_BASE, pool = POOL_BASE;
    metal_io_init(&table_io, t, &table, sizeof *t, -1U, 0, NULL);
    metal_io_init(&ring_io, (void *)rings, &rings, 2 * RING_SIZE, -1U, 0, NULL);
    metal_io_init(&pool_io, (void *)pool, &pool, POOL_SIZE, -1U, 0, NULL);
    struct virtio_device *vdev = rproc_virtio_create_vdev(
        RPMSG_REMOTE, 0, &t->vdev, &table_io, NULL, notify, NULL);
    if (!vdev)
        halt();
    for (unsigned i = 0; i < 2; ++i) {
        struct fw_rsc_vdev_vring *r = &t->rings[i];
        if (rproc_virtio_init_vring(vdev, i, r->notifyid, (void *)r->da,
                                    &ring_io, r->num, r->align))
            halt();
    }
    if (rpmsg_init_vdev(&rpmsg, vdev, NULL, &pool_io, NULL) ||
        rpmsg_create_ept(&endpoint, &rpmsg.rdev, "rpmsg-raw", COUNTER_ADDRESS,
                         RPMSG_ADDR_ANY, receive, NULL))
        halt();

    // Both queues share RR1. Drain the doorbell before checking both rings,
    // including any message published while name service was starting.
    for (;;) {
        if (MAILBOX->RSR & MU_RSR_RF1_MASK)
            (void)MAILBOX->RR[1];
        __DMB();
        rproc_virtio_notified(vdev, RSC_NOTIFY_ID_ANY);
    }
}

// No data cache is enabled by this firmware. Explicitly mark only the
// shared windows as normal, shareable, non-cacheable memory (and XN).
static void shared_memory(void)
{
    ARM_MPU_Disable();
#ifdef IMX93
    ARM_MPU_SetMemAttr(0, ARM_MPU_ATTR(ARM_MPU_ATTR_NON_CACHEABLE,
                                       ARM_MPU_ATTR_NON_CACHEABLE));
    ARM_MPU_SetRegion(0, ARM_MPU_RBAR(VRING_BASE, ARM_MPU_SH_OUTER, 0, 0, 1),
                      ARM_MPU_RLAR(VRING_BASE + 2 * RING_SIZE - 1, 0));
    ARM_MPU_SetRegion(1, ARM_MPU_RBAR(POOL_BASE, ARM_MPU_SH_OUTER, 0, 0, 1),
                      ARM_MPU_RLAR(POOL_BASE + POOL_SIZE - 1, 0));
#else
    // M7 MPU regions require naturally aligned powers of two. Split the
    // 1 MiB pool beginning at 0x88020000 into four aligned regions.
    static const uint32_t bases[] = {
        TABLE_ADDRESS, VRING_BASE, POOL_BASE, 0x88040000, 0x88080000, 0x88100000
    };
    static const uint8_t sizes[] = {
        ARM_MPU_REGION_SIZE_4KB, ARM_MPU_REGION_SIZE_64KB, ARM_MPU_REGION_SIZE_128KB,
        ARM_MPU_REGION_SIZE_256KB, ARM_MPU_REGION_SIZE_512KB, ARM_MPU_REGION_SIZE_128KB
    };
    for (unsigned i = 0; i < sizeof sizes; ++i)
        ARM_MPU_SetRegion(ARM_MPU_RBAR(i, bases[i]),
                          ARM_MPU_RASR(1, ARM_MPU_AP_FULL, 1, 1, 0, 0, 0, sizes[i]));
#endif
    ARM_MPU_Enable(MPU_CTRL_PRIVDEFENA_Msk);
}

void reset(void)
{
    extern const uintptr_t vectors[];
    SCB->VTOR = (uintptr_t)vectors;
    __DSB();
    __ISB();
    uint32_t *src = &_load_data;
    for (uint32_t *dst = &_data; dst < &_edata;)
        *dst++ = *src++;
    for (uint32_t *dst = &_bss; dst < &_end;)
        *dst++ = 0;
    shared_memory();
    serve();
    halt();
}

__attribute__((section(".vectors"), used))
const uintptr_t vectors[16] = {
    (uintptr_t)&_stack, (uintptr_t)reset, [2 ... 15] = (uintptr_t)halt,
};
