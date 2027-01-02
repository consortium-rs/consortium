# Copyright 2026-2027 Ethan Wu
# SPDX-License-Identifier: Apache-2.0
# /// script
# requires-python = ">=3.11,<3.14"
# dependencies = ["unicorn==2.1.4", "pyelftools==0.32"]
# ///

"""Run the linked FRDM firmware against Linux-style split rings without a board."""

import struct
import sys

from elftools.elf.elffile import ELFFile
from unicorn import (
    UC_ARCH_ARM,
    UC_HOOK_MEM_READ,
    UC_HOOK_MEM_WRITE,
    UC_MODE_MCLASS,
    UC_MODE_THUMB,
    Uc,
)
from unicorn.arm_const import (
    UC_ARM_REG_PC,
    UC_ARM_REG_SP,
    UC_CPU_ARM_CORTEX_M7,
    UC_CPU_ARM_CORTEX_M33,
)


def smoke(board, path):
    assert board in ("imx93", "imx95")
    m33 = board == "imx93"
    if m33:
        boot, code, stack = 0x0FFE0000, 0x0FFE2000, 0x2000F000
        table, rings, mu = 0x2001E000, 0xA4000000, 0x44220000
    else:
        boot, code, stack = 0, 0, 0x20040000
        table, rings, mu = 0x88220000, 0x88000000, 0x42440000
    pool = rings + 0x20000
    cpu = Uc(UC_ARCH_ARM, UC_MODE_THUMB | UC_MODE_MCLASS)
    cpu.ctl_set_cpu_model(UC_CPU_ARM_CORTEX_M33 if m33 else UC_CPU_ARM_CORTEX_M7)
    cpu.mem_map(boot, 0x20000 if m33 else 0x40000)
    cpu.mem_map(0x20000000, 0x20000 if m33 else 0x40000)
    cpu.mem_map(mu, 0x10000)
    cpu.mem_map(0xE000E000, 0x1000)
    if m33:
        cpu.mem_map(0xE002E000, 0x1000)
        cpu.mem_map(0x54280000, 0x4000)
        cpu.mem_map(0x54458000, 0x1000)
        cpu.mem_map(0x59028000, 0x1000)
    else:
        cpu.mem_map(table, 0x1000)

    def put(address, fmt, *fields):
        cpu.mem_write(address, struct.pack("<" + fmt, *fields))

    def get(address, fmt):
        return struct.unpack(
            "<" + fmt, cpu.mem_read(address, struct.calcsize("<" + fmt))
        )

    with open(path, "rb") as stream:
        elf = ELFFile(stream)
        assert elf.get_section_by_name(".interrupts")["sh_addr"] == boot
        assert elf.get_section_by_name(".resource_table")["sh_addr"] == table
        assert elf.get_section_by_name(".text")["sh_addr"] == code + 0x1000
        for segment in elf.iter_segments(type="PT_LOAD"):
            if segment["p_filesz"]:
                cpu.mem_write(segment["p_paddr"], segment.data())
        assert get(boot + 4, "I")[0] == elf.header["e_entry"]

    def check_table():
        assert get(table, "11I2B") == (1, 1, 0, 0, 20, 3, 7, 0, 1, 0, 0, 0, 2)
        for i in range(2):
            assert get(table + 48 + 20 * i, "5I") == (0xFFFFFFFF, 16, 16, i, 0)

    check_table()
    if m33:
        # The boot ROM runs after Linux loads the image and fills its reserved TCM.
        cpu.mem_write(0x2000F000, struct.pack("<I", 0xC0FFEE00) * 0x4400)
    assert get(code, "I")[0] == stack
    put(mu + 0x124, "I", 2)  # TR1 available
    kicks = []
    if m33:
        assert get(boot, "I")[0] == 0x20001000
        put(0xE000EDD4, "I", 8)  # SAU_TYPE
        # The CCM grant can survive a prior Rust firmware run.
        put(0x54280460, "I", 0x00900000)
        # The boot firmware opens everything to Linux and the other bus masters.
        linux = {0x54280780: 0x00080000, 0x54282780: 8, 0x54283580: 8}
        for register in linux:
            put(register, "I", 0xFFFFFFFF)

    def on_receive(uc, access, addr, size, value, data):
        # Reading RR1 acknowledges the host's message.
        put(mu + 0x12C, "I", 0)

    cpu.hook_add(UC_HOOK_MEM_READ, on_receive, begin=mu + 0x284, end=mu + 0x287)

    def on_write(uc, access, addr, size, value, data):
        if addr == mu + 0x204:
            kicks.append(value)
        elif addr == 0xE002ED08:
            # Unicorn does not model the secure-to-nonsecure transition.
            assert value == code
            uc.emu_stop()

    cpu.hook_add(UC_HOOK_MEM_WRITE, on_write)

    def start(vectors):
        sp, pc = get(vectors, "II")
        cpu.reg_write(UC_ARM_REG_SP, sp)
        cpu.emu_start(pc, 0xFFFFFFFF, count=100000)

    def resume():
        cpu.emu_start(cpu.reg_read(UC_ARM_REG_PC) | 1, 0xFFFFFFFF, count=100000)

    if m33:
        # A bad vector table ends in the fault handler, whose record is outside
        # the secure stack that Linux can no longer read.
        put(code, "I", 0)
        start(boot)
        assert get(0x20001000, "I")[0] == 0x5EC0FA17
        put(code, "I", stack)
    start(boot)
    assert not kicks
    if m33:
        assert get(0x20001000, "I")[0] == 0
        for register, bit in linux.items():
            assert get(register, "I")[0] == 0xFFFFFFFF & ~bit, hex(register)
    check_table()
    # Leave shared memory unmapped until the firmware has waited for DRIVER_OK.
    cpu.mem_map(rings, 0x10000)
    cpu.mem_map(pool, 0x100000)
    # Publish Linux's empty receive buffers, then negotiate name service.
    for i in range(16):
        put(rings + 16 * i, "QIHH", pool + 512 * i, 512, 2, 0)
        put(rings + 260 + 2 * i, "H", i)
    put(rings + 258, "H", 16)
    put(table + 36, "I", 1)
    put(table + 48, "I", rings)
    put(table + 68, "I", rings + 0x8000)
    put(table + 44, "B", 7)
    resume()
    if m33:
        # Faults must not reach the boot ROM's vectors, which reset the SoC.
        assert get(0xE000ED08, "I")[0] == boot
        assert get(0xE000ED0C, "I")[0] == 0x05FA2000
        assert get(0x20003000, "3IB") == (1, rings, rings + 0x8000, 7)
        assert get(0x54280460, "I")[0] & 0x00F00000 == 0
        assert get(0x544584C0, "I")[0] & 1
        assert get(0xE000EDD0, "I")[0] & 1
        assert get(0x54280450, "I")[0] & 0x0800
        assert get(0x59028240, "4I") == (0xA4000000, 0xA400C011, 0xA4020000, 0xA411C011)
        assert get(0x5428258C, "I")[0] & 0x08000000 == 0
        # The live table must never be read by non-secure OpenAMP.
        cpu.mem_unmap(table, 0x1000)
        start(code)

    def reply(index):
        # 16 descriptors and the available ring occupy 294 bytes before alignment.
        assert get(rings + 306, "H")[0] == index + 1
        desc, length = get(rings + 308 + index * 8, "II")
        address = pool + desc * 512
        src, dst, _, size, _ = get(address, "IIIHH")
        assert src == 256 and size + 16 <= length <= 512, (src, dst, length, size)
        return dst, bytes(cpu.mem_read(address + 16, size))

    assert reply(0) == (53, struct.pack("<32sII", b"rpmsg-raw", 256, 0))
    assert 0 in kicks
    tx = rings + 0x8000
    # A bad version must be consumed without sending a reply.
    for i, (version, seq, value) in enumerate(
        [(2, 0, 0), (1, 0, 0), (1, 0x1234, 0x1234FFFF), (1, 65535, 0xFFFFFFFF)]
    ):
        request = pool + 0x2000 + i * 512
        put(request, "IIIHHBBHI", 1024, 256, 0, 8, 0, version, 1, seq, value)
        put(tx + 16 * i, "QIHH", request, 24, 0, 0)
        put(tx + 260 + 2 * i, "H", i)
        put(tx + 258, "H", i + 1)
        put(mu + 0x284, "I", 1 << 16)
        put(mu + 0x12C, "I", 2)
        kicks.clear()
        resume()
        assert get(mu + 0x12C, "I")[0] == 0
        assert get(tx + 306, "H")[0] == i + 1
        if version != 1:
            assert get(rings + 306, "H")[0] == 1
            continue
        assert reply(i) == (
            1024,
            struct.pack("<BBHI", 1, 0x81, seq, (value + 1) & 0xFFFFFFFF),
        )
        assert 0 in kicks
    print(board, "PASS boot, name service and three counter exchanges")


if __name__ == "__main__":
    smoke(*sys.argv[1:])
