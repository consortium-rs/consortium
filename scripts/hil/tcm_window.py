#!/usr/bin/env python3
# Copyright 2026-2027 Ethan Wu
# SPDX-License-Identifier: Apache-2.0

"""Move the i.MX 95 `hil/ipc-memory` window from DDR to the M7's data TCM.

The toolchain cannot describe a window with different M7 and Linux addresses
yet, so this edits the built ELF. It changes the two instructions that load the
DDR address, and adds a segment so that Linux clears the window when it loads
the image. For measurements only.

Usage: tcm_window.py INPUT.elf OUTPUT.elf
"""

import struct
import sys

TCM = 0x2002_0000  # 0x20420000 from Linux
SIZE = 0x4000
PT_LOAD = 1
PT_GNU_STACK = 0x6474E551
# `movt rN, #0x8830` and `movt rN, #0x2002`, with N in bits 8 to 11 of the second half.
DDR_MOVT = (0xF6C8, 0x0030)
TCM_MOVT = (0xF2C2, 0x0002)


def move(image: bytes) -> bytes:
    data = bytearray(image)
    (table,) = struct.unpack_from("<I", data, 28)
    (count,) = struct.unpack_from("<H", data, 44)
    headers = [struct.unpack_from("<8I", data, table + 32 * i) for i in range(count)]
    (code,) = [h for h in headers if h[0] == PT_LOAD and h[6] & 1]
    found = 0
    for at in range(code[1], code[1] + code[4], 2):
        first, second = struct.unpack_from("<HH", data, at)
        if first == DDR_MOVT[0] and second & 0xF0FF == DDR_MOVT[1]:
            struct.pack_into(
                "<HH", data, at, TCM_MOVT[0], TCM_MOVT[1] | second & 0x0F00
            )
            found += 1
    if found != 2:
        sys.exit(f"expected 2 uses of the DDR window, found {found}")
    spare = next(i for i, h in enumerate(headers) if h[0] == PT_GNU_STACK)
    struct.pack_into(
        "<8I", data, table + 32 * spare, PT_LOAD, 0, TCM, TCM, 0, SIZE, 6, 8
    )
    return bytes(data)


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    with open(sys.argv[1], "rb") as source:
        moved = move(source.read())
    with open(sys.argv[2], "wb") as target:
        target.write(moved)
