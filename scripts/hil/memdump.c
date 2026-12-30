// SPDX-License-Identifier: Apache-2.0
// Copy physical memory to stdout, one 32-bit read at a time (read-only mapping).
// Usage: memdump ADDRESS LENGTH [FILE], FILE defaults to /dev/mem.
#include <fcntl.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/mman.h>
int main(int argc, char **argv) {
    if (argc < 3) return 2;
    off_t base = strtoull(argv[1], 0, 0);
    size_t len = strtoull(argv[2], 0, 0);
    if ((base & 4095) || !len || (len & 3)) return 2;
    int fd = open(argc > 3 ? argv[3] : "/dev/mem", O_RDONLY | O_SYNC);
    if (fd < 0) { perror("open"); return 1; }
    volatile uint32_t *p = mmap(0, len, PROT_READ, MAP_SHARED, fd, base);
    if (p == MAP_FAILED) { perror("mmap"); return 1; }
    for (size_t i = 0; i < len / 4; i++) {
        uint32_t w = p[i];
        if (fwrite(&w, 4, 1, stdout) != 1) return 1;
    }
    return fflush(stdout) ? 1 : 0;
}
