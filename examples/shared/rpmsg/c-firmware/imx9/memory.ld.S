/* Copyright 2026-2027 Ethan Wu
 * SPDX-License-Identifier: Apache-2.0
 */
MEMORY {
#ifdef IMX93
    BOOT (rx) : ORIGIN = 0x0ffe0000, LENGTH = 8K
    CODE (rx) : ORIGIN = 0x0ffe2000, LENGTH = 120K
    RAM (rw)  : ORIGIN = 0x20003000, LENGTH = 48K
    RSC (rw)  : ORIGIN = 0x2001e000, LENGTH = 4K
#else
    CODE (rx) : ORIGIN = 0, LENGTH = 256K
    RAM (rw)  : ORIGIN = 0x20000000, LENGTH = 256K
    RSC (rw)  : ORIGIN = 0x88220000, LENGTH = 4K
#endif
}

SECTIONS {
#ifdef IMX93
    ENTRY(secure_reset)
    .interrupts : {
        KEEP(*(.secure_vectors))
        *secure.o(.text* .rodata*)
    } > BOOT
    .vector_table : { KEEP(*(.vectors)) } > CODE
    .handoff (NOLOAD) : { KEEP(*(.handoff)) } > RAM
#else
    ENTRY(reset)
    .interrupts : { KEEP(*(.vectors)) } > CODE
#endif
    .text ORIGIN(CODE) + 0x1000 : { *(.text*) *(.rodata*) } > CODE
    .ARM.exidx : { *(.ARM.exidx*) } > CODE
    .data : {
        _data = .;
        *(.data*)
        . = ALIGN(4);
        _edata = .;
    } > RAM AT> CODE
    _load_data = LOADADDR(.data);
    .bss (NOLOAD) : {
        _bss = .;
        *(.bss*) *(COMMON)
        . = ALIGN(8);
        _end = .;
    } > RAM
    _stack = ORIGIN(RAM) + LENGTH(RAM);
    _heap_limit = _stack - 8192;
    ASSERT(_end + 4096 <= _heap_limit, "insufficient OpenAMP heap")
    .resource_table : { KEEP(*(.resource_table)) } > RSC
}

ASSERT(SIZEOF(.resource_table) == 88, "expected one RPMsg vdev and two rings")
ASSERT(SIZEOF(.interrupts) >= 64, "missing boot vectors")
