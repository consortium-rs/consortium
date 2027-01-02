#!/usr/bin/env python3
# Copyright 2026-2027 Ethan Wu
# SPDX-License-Identifier: Apache-2.0

"""Move the i.MX 95 `hil/ipc-rpmsg` rings and buffers from DDR to the M7's data TCM.

The toolchain cannot describe a window with different M7 and Linux addresses
yet. For measurements only. The device tree must hold the same three areas.

Usage:
  tcm_rpmsg.py source CONSORTIUM_GEN_RS   edit the generated M7 module in place
  tcm_rpmsg.py elf INPUT.elf OUTPUT.elf   make Linux clear the area on each load
"""

import pathlib
import re
import struct
import sys

LINUX_TO_M7 = 0x40_0000
TCM = 0x2042_0000  # as Linux sees it; 0x20020000 for the M7
SIZE = 0xC000
# DDR base and length, then TCM base and length: two rings and the buffers.
WINDOWS = [
    ((0x8800_0000, 0x8000), (TCM, 0x2000)),
    ((0x8800_8000, 0x8000), (TCM + 0x2000, 0x2000)),
    ((0x8802_0000, 0x10_0000), (TCM + 0x4000, 0x8000)),
]
PT_LOAD = 1
PT_GNU_STACK = 0x6474E551


def source(text: str) -> str:
    for (old, old_len), (new, new_len) in WINDOWS:
        pattern = (
            rf"da:\s*{old}usize as u64,(\s*region:\s*::consortium_core::UncachedRegion::new\(\s*)"
            rf"{old}usize as \*mut u8,(\s*){old_len}usize"
        )
        local = new - LINUX_TO_M7
        text, count = re.subn(
            pattern,
            rf"da: {new}usize as u64,\g<1>{local}usize as *mut u8,\g<2>{new_len}usize",
            text,
        )
        if count != 1:
            sys.exit(f"expected one window at {old:#x}, found {count}")
    return text


def elf(image: bytes) -> bytes:
    data = bytearray(image)
    (table,) = struct.unpack_from("<I", data, 28)
    (count,) = struct.unpack_from("<H", data, 44)
    headers = [struct.unpack_from("<8I", data, table + 32 * i) for i in range(count)]
    base = TCM - LINUX_TO_M7
    if any(
        h[0] == PT_LOAD and h[2] < base + SIZE and base < h[2] + h[5] for h in headers
    ):
        sys.exit("the firmware already uses this part of the TCM")
    spare = [i for i, h in enumerate(headers) if h[0] == PT_GNU_STACK]
    if not spare:
        sys.exit("no spare program header")
    struct.pack_into(
        "<8I", data, table + 32 * spare[0], PT_LOAD, 0, base, base, 0, SIZE, 6, 8
    )
    return bytes(data)


match sys.argv[1:]:
    case ["source", path]:
        file = pathlib.Path(path)
        file.write_text(source(file.read_text()))
    case ["elf", old, new]:
        pathlib.Path(new).write_bytes(elf(pathlib.Path(old).read_bytes()))
    case _:
        sys.exit(__doc__)
