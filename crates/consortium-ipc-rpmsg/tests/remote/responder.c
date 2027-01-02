// Copyright 2026-2027 Ethan Wu
// SPDX-License-Identifier: Apache-2.0

#include <unistd.h>
#include "counter.h"

// Test the controller's byte handler without a board or an OpenAMP port.
int main(void)
{
    uint8_t request[496], reply[COUNTER_BYTES];
    for (;;) {
        ssize_t n = read(STDIN_FILENO, request, sizeof request);
        if (n < 0)
            return 1;
        if (n == 0)
            return 0;
        if (counter_reply(request, (size_t)n, reply) &&
            write(STDIN_FILENO, reply, sizeof reply) != sizeof reply)
            return 1;
    }
}
