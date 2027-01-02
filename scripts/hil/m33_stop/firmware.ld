/* Copyright 2026-2027 Ethan Wu
 * SPDX-License-Identifier: Apache-2.0
 */
MEMORY { CODE (rx) : ORIGIN = 0x0ffe0000, LENGTH = 8K }
ENTRY(reset)
SECTIONS {
    .text : { KEEP(*(.vectors)) *(.text* .rodata*) } > CODE
    /DISCARD/ : { *(.ARM.exidx* .comment) }
}
