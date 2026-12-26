// Copyright 2026 Ethan Wu
// SPDX-License-Identifier: Apache-2.0

// FRDM-i.MX93 boots the M33 in secure state. This file runs entirely in
// the first 8 KiB of code TCM and uses only the secure 4 KiB stack.
#include "platform.h"
#include "PERI_CCM.h"

#define TRDC_A 0x54280000u
#define MU_GATE 20 // LPCG at CCM + 0x8500
#define NS_VECTOR 0x0ffe2000u

static void fault(void)
{
    for (;;)
        __WFI();
}

static void update(unsigned offset, uint32_t mask, uint32_t value)
{
    volatile uint32_t *reg = (volatile uint32_t *)(TRDC_A + offset);
    *reg = (*reg & ~mask) | value;
}

// MBC1 has one NSE bit per 4 KiB TCM block, eight blocks per word.
// Code blocks 0..1 stay secure. Data blocks 0..2 and 15..31 stay secure,
// including block 30, which holds Linux's live resource table.
static void tcm_access(int grant)
{
    static const uint32_t masks[] = {
        0x88888800, 0x88888888, 0x88888888, 0x88888888,
        0x88888000, 0x08888888,
    };
    for (unsigned i = 0; i < 6; ++i) {
        unsigned offset = i < 4 ? 0x2440 + 4 * i : 0x2580 + 4 * (i - 4);
        update(offset, masks[i], grant ? masks[i] : 0);
    }
    __DSB();
    __ISB();
}

static void allow(unsigned slot, uint32_t base, uint32_t size)
{
    SAU->RNR = slot;
    SAU->RBAR = base;
    SAU->RLAR = ((base + size - 1) & SAU_RLAR_LADDR_Msk) | SAU_RLAR_ENABLE_Msk;
}

void secure_reset(void)
{
    // TRDC grants survive a remoteproc restart. Reclaim the non-secure
    // image and CCM before reading vectors or touching the clock gate.
    tcm_access(0);
    update(0x0460, 0x00f00000, 0);
    __DSB();
    uint32_t sp = *(volatile uint32_t *)NS_VECTOR;
    uint32_t pc = *(volatile uint32_t *)(NS_VECTOR + 4);
    if (sp != 0x2000f000 || !(pc & 1) || pc < 0x0ffe3000 || pc >= 0x10000000)
        fault();

    if (CCM_CTRL->LPCG[MU_GATE].AUTHEN & CCM_LPCG_AUTHEN_CPULPM_MODE_MASK)
        CCM_CTRL->LPCG[MU_GATE].LPM_CUR = (CCM_CTRL->LPCG[MU_GATE].LPM_CUR & ~7u) | 4;
    else
        CCM_CTRL->LPCG[MU_GATE].DIRECT |= 1;
    __DSB();

    // The host updates the table after starting the M33. Snapshot the
    // negotiated fields once, before releasing the handoff page to OpenAMP.
    const volatile struct table *live = &resources;
    handoff.status = wait_for_driver();
    handoff.features = live->vdev.gfeatures;
    handoff.ring[0] = live->rings[0].da;
    handoff.ring[1] = live->rings[1].da;
    __DSB();

    update(0x0450, 0x8000, 0x8000); // MBC0 AIPS1 block 35, MU1_B
    tcm_access(1);
    SAU->CTRL = 0;
    for (unsigned i = 0; i < (SAU->TYPE & SAU_TYPE_SREGION_Msk); ++i) {
        SAU->RNR = i;
        SAU->RLAR = 0;
    }
    allow(0, NS_VECTOR, 0x1e000);
    allow(1, 0x20003000, 0xc000);
    allow(2, VRING_BASE, 2 * RING_SIZE);
    allow(3, POOL_BASE, POOL_SIZE);
    allow(4, (uintptr_t)MAILBOX, 0x10000);
    SAU->CTRL = SAU_CTRL_ENABLE_Msk;
    __DSB();
    __ISB();
    SCB_NS->VTOR = NS_VECTOR;
    __TZ_set_MSP_NS(sp);
    // No secure services or return path. Clear the secure register state
    // and branch to the validated non-secure Thumb entry with bit 0 clear.
    __asm volatile(
        "bic lr, %0, #1\n"
        "movs r0, #0\n mov r1, r0\n mov r2, r0\n mov r3, r0\n"
        "mov r4, r0\n mov r5, r0\n mov r6, r0\n mov r7, r0\n"
        "mov r8, r0\n mov r9, r0\n mov r10, r0\n mov r11, r0\n mov r12, r0\n"
        "msr APSR_nzcvqg, r0\n dsb sy\n isb sy\n bxns lr" : : "r"(pc) : "memory");
    __builtin_unreachable();
}

__attribute__((section(".secure_vectors"), used))
const uintptr_t secure_vectors[16] = {
    0x20001000, (uintptr_t)secure_reset, [2 ... 15] = (uintptr_t)fault,
};
