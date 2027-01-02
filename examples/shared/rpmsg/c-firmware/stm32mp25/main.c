// Copyright 2026-2027 Ethan Wu
// SPDX-License-Identifier: Apache-2.0

// STM32MP257F-DK, non-secure M33 booted by Linux remoteproc.
#include "main.h"
#include "copro_sync.h"
#include "../counter_service.h"

IPCC_HandleTypeDef hipcc1;
static struct rpmsg_endpoint counter;

void Error_Handler(void)
{
    __disable_irq();
    for (;;)
        __WFI();
}

void CoproSync_ShutdownCb(IPCC_HandleTypeDef *ipcc, uint32_t line,
                          IPCC_CHANNELDirTypeDef direction)
{
    (void)direction;
    OPENAMP_destroy_ept(&counter);
    OPENAMP_DeInit(ipcc);
    HAL_IPCC_NotifyCPU(ipcc, line, IPCC_CHANNEL_DIR_RX);
}

int main(void)
{
    if (HAL_Init() != HAL_OK)
        Error_Handler();
    hipcc1.Instance = IPCC1;
    if (HAL_IPCC_Init(&hipcc1) != HAL_OK)
        Error_Handler();
    HAL_NVIC_SetPriority(IPCC1_RX_IRQn, DEFAULT_IRQ_PRIO, 0);
    HAL_NVIC_EnableIRQ(IPCC1_RX_IRQn);
    if (CoproSync_Init() != COPROSYNC_OK)
        Error_Handler();
    SystemCoreClockUpdate();
    if (MX_OPENAMP_Init(RPMSG_REMOTE, &hipcc1) ||
        MX_OPENAMP_RPMsg_Init(RPMSG_REMOTE, NULL, &hipcc1))
        Error_Handler();
    OPENAMP_init_ept(&counter);
    if (OPENAMP_create_fixed_endpoint(&counter, "rpmsg-raw", COUNTER_ADDRESS,
                                      RPMSG_ADDR_ANY, receive, NULL))
        Error_Handler();
    for (;;)
        OPENAMP_check_for_message();
}

void assert_failed(uint8_t *file, uint32_t line)
{
    (void)file;
    (void)line;
    Error_Handler();
}
