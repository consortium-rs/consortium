// Copyright 2026-2027 Ethan Wu
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.
//
// SPDX-License-Identifier: Apache-2.0

// Minimal libmetal environment for OpenAMP on a coherent, single-threaded host.
// The descriptor addresses are opaque cookies, never dereferenced.
#include <assert.h>
#include <errno.h>
#include <stdint.h>
#include <stdlib.h>
#include <stdatomic.h>
#define METAL_PACKED_BEGIN
#define METAL_PACKED_END __attribute__((packed))
#define metal_log(...) ((void)0)
#define metal_assert assert
#define metal_allocate_memory malloc
#define metal_free_memory free
typedef uintptr_t metal_phys_addr_t;
#define metal_io_phys_to_virt(io, addr) ((void *)(uintptr_t)(addr))
#define metal_io_virt_to_phys(io, ptr) ((uintptr_t)(ptr))

#include "virtqueue.c"

// The driver makes two calls, with Rust consuming the buffer between them.
int exchange(void *ring, int driver, int reclaim) {
    static struct virtio_device dev;
    static struct virtqueue *vq;
    struct vring_alloc_info info = { .vaddr = ring, .align = 16, .num_descs = 16 };
    struct virtqueue_buf buf = { .buf = (void *)0x4000, .len = 512 };
    uint16_t index;
    uint32_t len;
    if (reclaim) {
        void *cookie = virtqueue_get_buffer(vq, &len, NULL);
        virtqueue_free(vq);
        return cookie == buf.buf && len == 42;
    }
    dev.role = driver ? VIRTIO_DEV_DRIVER : VIRTIO_DEV_DEVICE;
    vq = virtqueue_allocate(16);
    if (!vq || virtqueue_create(&dev, 0, "test", &info, NULL, NULL, vq))
        return 0;
    if (driver)
        return !virtqueue_add_buffer(vq, &buf, 0, 1, buf.buf);
    void *addr = virtqueue_get_first_avail_buffer(vq, &index, &len);
    int ok = addr == buf.buf && index == 7 && len == 512 &&
             !virtqueue_add_consumed_buffer(vq, index, 42);
    virtqueue_free(vq);
    return ok;
}
