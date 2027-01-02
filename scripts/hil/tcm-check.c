// Copyright 2026-2027 Ethan Wu
// SPDX-License-Identifier: Apache-2.0

// Checks that Linux can read and write the i.MX 95 M7's data TCM while the M7
// runs, and times 496-byte copies. It uses 4 KiB in the middle of the TCM,
// which our images leave free, and puts the old contents back.
// Usage: tcm-check REMOTEPROC_DIR [MEMORY_FILE]
#include <fcntl.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <sys/mman.h>
#include <time.h>
#include <unistd.h>

#define TCM 0x20420000u // 0x20020000 on the M7
#define DDR 0x88300000u // the memory transport's window on the bench tree
#define SIZE 4096u
#define FRAME 496u
#define ROUNDS 2000

static double seconds(void)
{
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC_RAW, &t);
    return t.tv_sec + t.tv_nsec / 1e9;
}

static void barrier(void)
{
#ifdef __aarch64__
    __asm volatile("dsb sy" : : : "memory");
#endif
}

static int running(const char *dir)
{
    char path[256], state[16] = "";
    snprintf(path, sizeof path, "%s/state", dir);
    int fd = open(path, O_RDONLY);
    if (fd < 0)
        return 0;
    ssize_t n = read(fd, state, sizeof state - 1);
    close(fd);
    return n > 0 && !strncmp(state, "running", 7);
}

static void time_copies(const char *name, volatile uint64_t *memory)
{
    uint64_t frame[FRAME / 8];
    double start = seconds();
    for (int r = 0; r < ROUNDS; r++)
        for (unsigned i = 0; i < FRAME / 8; i++)
            frame[i] = memory[i];
    double read = seconds() - start;
    start = seconds();
    for (int r = 0; r < ROUNDS; r++) {
        for (unsigned i = 0; i < FRAME / 8; i++)
            memory[i] = frame[i];
        barrier();
    }
    double write = seconds() - start;
    printf("%s: read %.2f us, write %.2f us for %u bytes\n", name, read * 1e6 / ROUNDS,
           write * 1e6 / ROUNDS, FRAME);
}

static void *map(int fd, uint32_t base)
{
    void *p = mmap(NULL, SIZE, PROT_READ | PROT_WRITE, MAP_SHARED, fd, base);
    if (p == MAP_FAILED)
        perror("mmap");
    return p == MAP_FAILED ? NULL : p;
}

int main(int argc, char **argv)
{
    if (argc < 2)
        return 2;
    // The TCM may be without power while the M7 is off, and an access could hang.
    if (!running(argv[1])) {
        puts("The M7 is not running, not touching its TCM.");
        return 2;
    }
    int fd = open(argc > 2 ? argv[2] : "/dev/mem", O_RDWR | O_SYNC);
    if (fd < 0) {
        perror("open memory");
        return 2;
    }
    void *tcm = map(fd, TCM);
    if (!tcm)
        return 2;
    volatile uint32_t *words = tcm;
    volatile uint64_t *doubles = tcm;
    volatile uint8_t *bytes = tcm;
    static uint32_t saved[SIZE / 4];
    for (unsigned i = 0; i < SIZE / 4; i++)
        saved[i] = words[i];
    puts("read: ok");

    unsigned bad32 = 0, bad64 = 0, bad8 = 0;
    for (unsigned i = 0; i < SIZE / 4; i++)
        words[i] = 0xa5000000u ^ (i * 0x01010101u);
    barrier();
    for (unsigned i = 0; i < SIZE / 4; i++)
        bad32 += words[i] != (0xa5000000u ^ (i * 0x01010101u));
    for (unsigned i = 0; i < SIZE / 8; i++)
        doubles[i] = 0x123456789abcdef0ull ^ i;
    barrier();
    for (unsigned i = 0; i < SIZE / 8; i++)
        bad64 += doubles[i] != (0x123456789abcdef0ull ^ i);
    for (unsigned i = 0; i < 64; i++)
        bytes[i] = (uint8_t)(i * 7 + 1);
    barrier();
    for (unsigned i = 0; i < 64; i++)
        bad8 += bytes[i] != (uint8_t)(i * 7 + 1);
    printf("write and read back: %u wrong 32-bit, %u wrong 64-bit, %u wrong 8-bit\n", bad32, bad64, bad8);

    time_copies("TCM", tcm);
    for (unsigned i = 0; i < SIZE / 4; i++)
        words[i] = saved[i];
    barrier();
    if (argc > 2 || !access("/proc/device-tree/reserved-memory/ipc-shm@88300000", F_OK)) {
        // Writes back what it read, so the contents do not change.
        void *ddr = map(fd, DDR);
        if (ddr)
            time_copies("DDR", ddr);
    }
    int ok = !(bad32 || bad64 || bad8);
    puts(ok ? "RESULT: PASS" : "RESULT: FAIL");
    return !ok;
}
