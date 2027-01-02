// Copyright 2026-2027 Ethan Wu
// SPDX-License-Identifier: Apache-2.0

#define _POSIX_C_SOURCE 200809L

#include <fcntl.h>
#include <inttypes.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>
#include "counter.h"

static int exchange(int fd, uint16_t seq, uint32_t value)
{
    uint8_t request[COUNTER_BYTES], expected[COUNTER_BYTES], reply[496];
    counter_packet(request, 1, seq, value);
    counter_reply(request, sizeof request, expected);

    // Each system call transfers one datagram. Never retry a short suffix.
    ssize_t n = write(fd, request, sizeof request);
    if (n < 0) {
        perror("write");
        return 1;
    }
    if (n != sizeof request) {
        fprintf(stderr, "short write\n");
        return 1;
    }
    n = read(fd, reply, sizeof reply);
    if (n < 0) {
        perror("read");
        return 1;
    }
    if (n != sizeof expected || memcmp(reply, expected, sizeof expected)) {
        fprintf(stderr, "invalid reply for sequence %u\n", (unsigned)seq);
        return 1;
    }
    printf("sequence=%u value=%" PRIu32 " result=%" PRIu32 "\n",
           (unsigned)seq, value, value + 1u);
    return 0;
}

int main(int argc, char **argv)
{
    if (argc != 2) {
        fprintf(stderr, "usage: %s /dev/rpmsgN\n", argv[0]);
        return 2;
    }
    alarm(15);
    // '-' accepts a connected datagram socket for the host interoperability test.
    int fd = !strcmp(argv[1], "-") ? STDIN_FILENO : open(argv[1], O_RDWR | O_CLOEXEC);
    if (fd < 0) {
        perror(argv[1]);
        return 1;
    }
    int failed = exchange(fd, 0, 0) || exchange(fd, 0x1234, 0x1234ffff) ||
                 exchange(fd, UINT16_MAX, UINT32_MAX);
    close(fd);
    return failed;
}
