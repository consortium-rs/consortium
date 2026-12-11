/* The secure-stage layout `consortium-cfg` generates for the i.MX 93 CM33,
   reduced to what the stage and one non-secure caller need. */
MEMORY
{
  S_CODE (rx) : ORIGIN = 0x0ffe0000, LENGTH = 0x2000
  FLASH (rx)  : ORIGIN = 0x0ffe2000, LENGTH = 0x1e000
  S_RAM (rw)  : ORIGIN = 0x20000000, LENGTH = 0x1000
  RAM (rwx)   : ORIGIN = 0x20003000, LENGTH = 0x1b000
}

ENTRY(__s_reset)
EXTERN(ns_main)

__s_stack_top = ORIGIN(S_RAM) + LENGTH(S_RAM);

SECTIONS
{
  .interrupts ORIGIN(S_CODE) :
  {
    KEEP(*(.s0_vectors))
    KEEP(*(.s1_text))
    KEEP(*(.s2_ops))
  } > S_CODE

  .nsc ORIGIN(S_CODE) + LENGTH(S_CODE) - 0x20 : ALIGN(32)
  {
    FILL(0x00000000)
    __nsc_start = .;
    KEEP(*(.nsc))
    KEEP(*(.nsc.*))
    . = __nsc_start + 0x20;
  } > S_CODE

  .vector_table ORIGIN(FLASH) :
  {
    __vector_table = .;
    LONG(ORIGIN(RAM) + LENGTH(RAM));
    LONG(ns_main);
  } > FLASH

  .text : { *(.text .text.*) } > FLASH
  .rodata : { *(.rodata .rodata.*) } > FLASH
  .data : { *(.data .data.*) } > RAM AT > FLASH
  .bss (NOLOAD) : { *(.bss .bss.*) } > RAM

  .s_state (NOLOAD) : ALIGN(8)
  {
    __s_state_start = .;
    KEEP(*(.s3_state))
    . = ALIGN(8);
    __s_state_end = .;
  } > S_RAM

  /DISCARD/ : { *(.ARM.exidx .ARM.exidx.*) }
}

__s_stack_base = __s_state_end;
ASSERT(ADDR(.interrupts) + SIZEOF(.interrupts) <= ADDR(.nsc), "secure stage overlaps NSC veneers");
