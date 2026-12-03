@ Copyright 2026 Ethan Wu
@ SPDX-License-Identifier: Apache-2.0
@
@ i.MX 93 CM33 secure stage (roadmap P6.3 prototype).
@
@ Runs once, in secure state, from the CM33's boot address (code TCM 0x0FFE0000,
@ TRDC blocks 0-1, which stay secure). It applies the op table `S_OPS`
@ (src/secure.rs) -- TRDC grants, SAU regions, core settings -- routes every
@ interrupt to non-secure, then branches to user code (the Embassy firmware,
@ linked at NS_VECTORS) in non-secure state. It never runs again unless a
@ SecureFault traps here.
@
@ It uses no stack and no RAM: user code's vector words are read into registers
@ before the op table grants user code's TCM blocks, because a block with NSE
@ set refuses secure accesses.

    .syntax unified
    .thumb

    .equ NS_VECTORS, 0x0FFE2000     @ `[remoteproc.cm33] vector.origin`
    .equ ICTR,       0xE000E004
    .equ NVIC_ITNS0, 0xE000E380
    .equ VTOR_NS,    0xE002ED08
    .equ SFSR,       0xE000EDE4
    .equ SFAR,       0xE000EDE8
    @ Breadcrumbs for bring-up, in the debug ring's header (OCRAM 0x20484000), which
    @ the AP's HIL trace prints as "CDBG magic=<word 0> write=<+6> read=<+8>
    @ flags=<+0xC>" until user code's logger initializes it. Written through the
    @ secure alias 0x30484000, so only while OCRAM is still secure for the CM33:
    @ the OCRAM grant is the stage's last step, and a trap takes it back first.
    @   word 0: 0x5EC000nn progress, 0x5EC000FF trapped
    @   +6/+8: SFAR low/high half, +0xC: SFSR (trap only)
    .equ CRUMB,      0x30484000
    @ TRDC_N MBC3 mem0 word 0 for DID2: OCRAM blocks 0-7, NSE in bit 4n+3. All
    @ eight: with 4 KiB blocks, blocks 0-3 cover only the IPC window
    @ (0x20480000..0x20483FFF), not the debug ring at 0x20484000.
    @ Secure alias (0x5...): once the SAU is on, 0x4xxx is a non-secure region, and
    @ TF-A lets only secure privileged accesses reach TRDC's own registers.
    .equ OCRAM_GRANT, 0x59026440
    @ The same word for mem1 (MBC3 has two OCRAM memories; Linux's non-secure
    @ blocks are opened only in mem0, so the CM33 may come in through mem1).
    .equ OCRAM_GRANT1, 0x59026580
    .equ TRDC_N_HWCFG0, 0x590100F0
    .equ CFSR,       0xE000ED28
    @ Secure flag: system TCM block 0 (secure alias, stays secure), 1 once the
    @ OCRAM grant has landed, so the fault handler knows whether to revoke it.
    .equ GRANTED,    0x30000000

    .section .s0_vectors, "a", %progbits
    .p2align 7
    .global __s_vectors
__s_vectors:
    .word 0x20001000                @ MSP_S: top of system TCM block 0 (unused)
    .word __s_reset                 @ Reset
    .rept 14                        @ NMI .. SysTick, SecureFault (7) among them
    .word __s_fault
    .endr

    .section .s1_text, "ax", %progbits
    .p2align 2

    .global __s_reset
    .type __s_reset, %function
    .thumb_func
__s_reset:
    ldr     r9, =CRUMB
    ldr     r10, =GRANTED
    movs    r1, #0
    str     r1, [r10]
    ldr     r1, =0x5EC00001             @ 1: secure stage entered
    str     r1, [r9]

    @ 0. User code's initial stack and reset handler, while still readable.
    ldr     r6, =NS_VECTORS
    ldr     r7, [r6]
    ldr     r8, [r6, #4]

    @ 1. Op table: { address, clear_mask, set_bits } until address == 0.
    @    *address = (*address & ~clear_mask) | set_bits
    ldr     r0, =S_OPS
1:  ldmia   r0!, {r2, r3, r4}
    cbz     r2, 2f
    ldr     r5, [r2]
    bic     r5, r5, r3
    orr     r5, r5, r4
    str     r5, [r2]
    b       1b
2:  dsb     sy
    isb     sy
    ldr     r1, =0x5EC00002             @ 2: op table applied
    str     r1, [r9]

    @ 2. Every interrupt to non-secure: NVIC_ITNS[0 ..= ICTR.INTLINESNUM] = ~0.
    ldr     r0, =ICTR
    ldr     r1, [r0]
    and     r1, r1, #0xF
    adds    r1, r1, #1
    ldr     r0, =NVIC_ITNS0
    mvn     r2, #0
3:  str     r2, [r0], #4
    subs    r1, r1, #1
    bne     3b

    @ 3. Hand over: OCRAM to user code, VTOR_NS, MSP_NS, then BXNS.
    @    Probe TRDC_N step by step; each marker names the access about to run.
    ldr     r1, =0x5EC00030             @ 30: reading TRDC_N HWCFG0
    str     r1, [r9]
    dsb     sy
    ldr     r1, =TRDC_N_HWCFG0
    ldr     r2, [r1]
    strh    r2, [r9, #6]                @ write = HWCFG0 low half
    lsrs    r2, r2, #16
    strh    r2, [r9, #8]                @ read  = HWCFG0 high half
    ldr     r1, =0x5EC00031             @ 31: reading DID2's OCRAM word
    str     r1, [r9]
    dsb     sy
    ldr     r1, =OCRAM_GRANT
    ldr     r2, [r1]
    strh    r2, [r9, #12]               @ flags = the word's low half
    @    SAU and attribution check (OCRAM is still secure, so crumbs land):
    @    write/read = TT(user .text 0x0FFE3000), cap = SAU_TYPE,
    @    flags = TT(user stack 0x2001D000) high half (bit 6 = S).
    ldr     r1, =0x0FFE3000
    .inst.w 0xE841F200                  @ TT r2, r1
    strh    r2, [r9, #6]
    lsrs    r2, r2, #16
    strh    r2, [r9, #8]
    ldr     r1, =0xE000EDD4             @ SAU_TYPE
    ldr     r2, [r1]
    strh    r2, [r9, #10]
    ldr     r1, =0x2001D000
    .inst.w 0xE841F200                  @ TT r2, r1
    lsrs    r2, r2, #16
    strh    r2, [r9, #12]
    @    Non-secure access probes. The SAU marks these addresses non-secure, so
    @    secure loads from them go out as non-secure transactions, as user code's
    @    would. write/read/cap = each value's low half.
    ldr     r1, =0x5EC00040             @ 40: NS read of user code TCM
    str     r1, [r9]
    dsb     sy
    ldr     r1, =0x0FFE3000
    ldr     r2, [r1]
    strh    r2, [r9, #6]
    ldr     r1, =0x5EC00041             @ 41: NS read of user stack TCM
    str     r1, [r9]
    dsb     sy
    ldr     r1, =0x2001D000
    ldr     r2, [r1]
    strh    r2, [r9, #8]
    @    (No peripheral probe: MU1 side B's clock gate is closed until user code's
    @    doorbell opens it, and a gated peripheral stalls the bus.)
    @    Non-secure instruction fetch: call user code's one-instruction function.
    @    BLXNS stacks the return on MSP_S and the callee's `bx lr` returns here.
    ldr     r1, =0x5EC00043             @ 43: BLXNS into user code
    str     r1, [r9]
    dsb     sy
    .inst.w 0xF3878888                  @ MSR MSP_NS, r7 (the callee pushes)
    ldr     r0, =__ns_probe
    bic     r0, r0, #1
    .inst.n 0x4784                      @ BLXNS r0
    ldr     r1, =0x5EC00044             @ 44: back from user code
    str     r1, [r9]
    dsb     sy

    @    OCRAM block geometry for the generator: write/read = MBC3 mem0
    @    GLBCFG (NBLKS 9:0, log2 block size 20:16), cap = mem1 GLBCFG low half.
    ldr     r1, =0x59026000
    ldr     r2, [r1]
    strh    r2, [r9, #6]
    lsrs    r2, r2, #16
    strh    r2, [r9, #8]
    ldr     r2, [r1, #4]
    strh    r2, [r9, #10]

    @    HWCHK7: copy TRDC_A MBC0 GLBAC0-7 and DID2's block word for AIPS1
    @    blocks 56-63 to OCRAM 0x2049F000 (block 7, secure alias), behind the
    @    marker 0x5EC00007, for user code to log once OCRAM is granted.
    ldr     r1, =0x54280020
    ldr     r2, =0x3049F000
    ldr     r3, =0x5EC00007
    str     r3, [r2], #4
    movs    r4, #8
4:  ldr     r3, [r1], #4
    str     r3, [r2], #4
    subs    r4, r4, #1
    bne     4b
    ldr     r1, =0x5428045C
    ldr     r3, [r1]
    str     r3, [r2]

    ldr     r1, =0x5EC00003             @ 3: granting OCRAM, then handing over
    str     r1, [r9]
    dsb     sy
    ldr     r1, =OCRAM_GRANT            @ last: secure OCRAM accesses stop here
    ldr     r2, [r1]
    ldr     r3, =0x88888888
    orr     r2, r2, r3
    str     r2, [r1]
    ldr     r1, =OCRAM_GRANT1
    ldr     r2, [r1]
    orr     r2, r2, r3
    str     r2, [r1]
    dsb     sy
    movs    r1, #1
    str     r1, [r10]                   @ GRANTED = 1
    dsb     sy
    @    Probe the grant: the same crumb through OCRAM's non-secure address, which
    @    the SAU makes a non-secure write, as user code's would be.
    ldr     r1, =0x20484000
    ldr     r2, =0x5EC00045             @ 45: NS OCRAM write landed
    str     r2, [r1]
    dsb     sy
    ldr     r1, =VTOR_NS
    str     r6, [r1]
    ldr     r1, =0xE000ED0C             @ AIRCR: BFHFNMINS, with VECTKEY
    ldr     r2, [r1]
    ldr     r3, =0xFFFF2000
    bic     r2, r2, r3
    ldr     r3, =0x05FA2000
    orr     r2, r2, r3
    str     r2, [r1]
    .inst.w 0xF3878888              @ MSR MSP_NS, r7
    bic     r0, r8, #1              @ BXNS takes bit 0 = 0 for a non-secure target
    dsb     sy
    isb     sy
    .inst.n 0x4704                  @ BXNS r0

    .global __s_fault
    .type __s_fault, %function
    .thumb_func
__s_fault:
    @ Marks the crumb 0x5EC0F0nn (nn = the last marker), cap = CFSR low half.
    @ If OCRAM was already granted, revoke it first so the crumb can land, and
    @ add SFAR (write/read) and SFSR (flags).
    ldr     r4, =GRANTED
    ldr     r4, [r4]
    cbz     r4, 1f
    ldr     r1, =OCRAM_GRANT
    ldr     r2, [r1]
    ldr     r3, =0x88888888
    bic     r2, r2, r3
    str     r2, [r1]
    ldr     r1, =OCRAM_GRANT1
    ldr     r2, [r1]
    bic     r2, r2, r3
    str     r2, [r1]
    dsb     sy
1:  ldr     r0, =CRUMB
    ldr     r1, =CFSR
    ldr     r2, [r1]
    strh    r2, [r0, #10]
    cbz     r4, 2f
    ldr     r1, =SFAR
    ldr     r2, [r1]
    strh    r2, [r0, #6]
    lsrs    r2, r2, #16
    strh    r2, [r0, #8]
    ldr     r1, =SFSR
    ldr     r2, [r1]
    strh    r2, [r0, #12]
2:  ldr     r2, [r0]
    orr     r2, r2, #0xF000
    str     r2, [r0]
    dsb     sy
3:  b       3b

    .ltorg
