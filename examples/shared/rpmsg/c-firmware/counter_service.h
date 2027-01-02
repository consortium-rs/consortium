// Copyright 2026-2027 Ethan Wu
// SPDX-License-Identifier: Apache-2.0

#pragma once

#include <openamp/rpmsg.h>
#include "counter.h"

static int receive(struct rpmsg_endpoint *ep, void *data, size_t len,
                   uint32_t source, void *context)
{
    (void)context;
#ifdef RPMSG_ECHO
    // R5 returns every payload unchanged, up to the 496-byte RPMsg limit.
    return rpmsg_sendto(ep, data, len, source) < 0 ? RPMSG_ERR_NO_BUFF : RPMSG_SUCCESS;
#else
    uint8_t reply[COUNTER_BYTES];
    if (counter_reply(data, len, reply)) {
        // Use the actual source even after the Linux process reopens the port.
        if (rpmsg_sendto(ep, reply, sizeof reply, source) < 0)
            return RPMSG_ERR_NO_BUFF;
    }
    return RPMSG_SUCCESS;
#endif
}
