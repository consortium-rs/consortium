// Copyright 2026-2027 Ethan Wu
// SPDX-License-Identifier: Apache-2.0

// Measures when the i.MX 93 M33 stops, against when Linux says it has.
// One thread writes "stop" to remoteproc. Another, on the other A55, samples
// the firmware's counter, the M33 slice's reset status and the latched
// "slice reset happened" flag.
// Usage: measure REMOTEPROC_DIR TRIALS [MEMORY_FILE]
#define _GNU_SOURCE
#include <fcntl.h>
#include <pthread.h>
#include <sched.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <time.h>
#include <unistd.h>

#define SHARED 0xa4000000u
#define SRC 0x44460000u
#define SRSR (0x50 / 4)
#define M33P_FUNC_STAT ((0x2800 + 0xb4) / 4)
#define M33P_RST (1u << 24)     // SRSR, write 1 to clear
#define RST_RELEASED (1u << 2)  // FUNC_STAT: 0 = asserted, 1 = released
#define MAGIC 0x57093303u
#define WINDOW_NS 500000000ll
#define EDGES 16

static volatile uint32_t *shared, *src;
static const char *rproc;
static atomic_int sampling;

static struct {
    int64_t begin, end, last_count, flag, longest_gap;
    int64_t edge_time[EDGES];
    uint32_t edge_value[EDGES], edges, samples;
    uint32_t *trace_count;
    int64_t *trace_time;
    uint32_t traced;
} seen;
#define TRACE 4000000u

static int64_t now(void)
{
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC_RAW, &t);
    return t.tv_sec * 1000000000ll + t.tv_nsec;
}

static void pin(int cpu)
{
    cpu_set_t set;
    CPU_ZERO(&set);
    CPU_SET(cpu, &set);
    if (sched_setaffinity(0, sizeof set, &set))
        perror("warning: sched_setaffinity");
}

static void *sampler(void *unused)
{
    (void)unused;
    pin(1);
    struct sched_param priority = { .sched_priority = 50 };
    if (pthread_setschedparam(pthread_self(), SCHED_FIFO, &priority))
        fprintf(stderr, "warning: no real-time priority, gaps may be longer\n");
    uint32_t count = shared[0], status = src[M33P_FUNC_STAT] & RST_RELEASED;
    int64_t before = now();
    seen.begin = before;
    atomic_store(&sampling, 1);
    while (before - seen.begin < WINDOW_NS) {
        uint32_t s = src[M33P_FUNC_STAT] & RST_RELEASED;
        uint32_t c = shared[0];
        uint32_t f = src[SRSR] & M33P_RST;
        int64_t t = now();
        if (t - before > seen.longest_gap)
            seen.longest_gap = t - before;
        before = t;
        seen.samples++;
        if (c != count) {
            count = c;
            seen.last_count = t;
            if (seen.traced < TRACE) {
                seen.trace_time[seen.traced] = t;
                seen.trace_count[seen.traced++] = c;
            }
        }
        if (s != status) {
            status = s;
            if (seen.edges < EDGES) {
                seen.edge_time[seen.edges] = t;
                seen.edge_value[seen.edges] = s;
            }
            seen.edges++;
        }
        if (f && !seen.flag)
            seen.flag = t;
    }
    seen.end = before;
    return NULL;
}

static int put(const char *name, const char *value)
{
    char path[256];
    snprintf(path, sizeof path, "%s/%s", rproc, name);
    int fd = open(path, O_WRONLY | O_TRUNC);
    if (fd < 0) {
        perror(path);
        return -1;
    }
    ssize_t n = write(fd, value, strlen(value));
    if (n < 0)
        perror(path);
    close(fd);
    return n < 0 ? -1 : 0;
}

static int state_is(const char *want)
{
    char path[256], text[32] = "";
    snprintf(path, sizeof path, "%s/state", rproc);
    int fd = open(path, O_RDONLY);
    if (fd < 0)
        return 0;
    ssize_t n = read(fd, text, sizeof text - 1);
    close(fd);
    return n > 0 && !strncmp(text, want, strlen(want));
}

static volatile uint32_t *map(int fd, uint32_t base, size_t size)
{
    void *p = mmap(NULL, size, PROT_READ | PROT_WRITE, MAP_SHARED, fd, base);
    if (p == MAP_FAILED) {
        perror("mmap");
        exit(2);
    }
    return p;
}

// 1: the M33 outlived the stop, 0: it did not, -1: no valid measurement.
static int trial(int number)
{
    shared[1] = 0;
    if (put("state", "start"))
        return -1;
    for (int i = 0; i < 200 && !(shared[1] == MAGIC && shared[0] > 1000); i++)
        usleep(10000);
    uint32_t first = shared[0];
    usleep(10000);
    if (!state_is("running") || shared[1] != MAGIC || shared[0] == first || shared[2]) {
        printf("trial %d: INVALID firmware is not counting (magic=%08x fault=%08x)\n",
               number, shared[1], shared[2]);
        return -1;
    }
    src[SRSR] = M33P_RST;
    for (int i = 0; i < 100 && (src[SRSR] & M33P_RST); i++)
        usleep(1000);
    int cleared = !(src[SRSR] & M33P_RST);

    uint32_t *counts = seen.trace_count;
    int64_t *times = seen.trace_time;
    memset(&seen, 0, sizeof seen);
    seen.trace_count = counts;
    seen.trace_time = times;
    atomic_store(&sampling, 0);
    pthread_t thread;
    if (pthread_create(&thread, NULL, sampler, NULL)) {
        printf("trial %d: INVALID cannot start the sampler\n", number);
        return -1;
    }
    while (!atomic_load(&sampling))
        sched_yield();
    usleep(20000);
    int64_t asked = now();
    int failed = put("state", "stop");
    int offline = state_is("offline");
    for (int i = 0; !failed && !offline && i < 100000; i++)
        offline = state_is("offline");
    int64_t returned = now();
    pthread_join(thread, NULL);
    if (failed || !offline) {
        printf("trial %d: INVALID Linux did not stop the M33\n", number);
        return -1;
    }
    if (seen.last_count < asked || seen.end - seen.last_count < 100000000) {
        printf("trial %d: INVALID the M33 was still counting at the end, or stopped early\n", number);
        return -1;
    }

    uint32_t at_return = 0;
    for (uint32_t i = 0; i < seen.traced && seen.trace_time[i] <= returned; i++)
        at_return = seen.trace_count[i];
    int64_t late = seen.last_count - returned;
    printf("trial %d: offline after %.3f ms; the M33 last counted %+.3f ms from then (%u more counts)\n",
           number, (returned - asked) / 1e6, late / 1e6,
           late > 0 && at_return ? shared[0] - at_return : 0);
    printf("  sampling: %u samples, longest gap %.1f us\n", seen.samples, seen.longest_gap / 1e3);
    if (!seen.edges)
        printf("  RST_STAT: never read as asserted\n");
    for (uint32_t i = 0; i < seen.edges && i < EDGES; i++)
        printf("  RST_STAT: %s at %+.3f ms\n", seen.edge_value[i] ? "released" : "asserted",
               (seen.edge_time[i] - returned) / 1e6);
    if (!cleared)
        printf("  SRSR M33PMIX_RST: could not be cleared, ignore it\n");
    else if (seen.flag)
        printf("  SRSR M33PMIX_RST: set at %+.3f ms\n", (seen.flag - returned) / 1e6);
    else
        printf("  SRSR M33PMIX_RST: never set\n");
    fflush(stdout);
    return late > 0;
}

int main(int argc, char **argv)
{
    if (argc < 3)
        return 2;
    rproc = argv[1];
    int trials = atoi(argv[2]), late = 0, valid = 0;
    int fd = open(argc > 3 ? argv[3] : "/dev/mem", O_RDWR | O_SYNC);
    if (fd < 0) {
        perror("open memory");
        return 2;
    }
    shared = map(fd, SHARED, 4096);
    src = map(fd, SRC, 0x3000);
    seen.trace_count = malloc(TRACE * sizeof *seen.trace_count);
    seen.trace_time = malloc(TRACE * sizeof *seen.trace_time);
    if (!seen.trace_count || !seen.trace_time)
        return 2;
    // Touch the buffers now, so the sampler takes no page faults.
    memset(seen.trace_count, 1, TRACE * sizeof *seen.trace_count);
    memset(seen.trace_time, 1, TRACE * sizeof *seen.trace_time);
    if (mlockall(MCL_CURRENT))
        perror("warning: mlockall");
    pin(0);
    for (int i = 1; i <= trials; i++) {
        int result = trial(i);
        if (result < 0)
            break;
        valid++;
        late += result;
    }
    if (valid != trials || !trials)
        puts("RESULT: INCOMPLETE");
    else if (late)
        printf("RESULT: EARLY RETURN, the M33 kept running in %d of %d trials\n", late, valid);
    else
        printf("RESULT: STOPPED IN TIME in all %d trials\n", valid);
    return valid == trials && trials ? 0 : 1;
}
