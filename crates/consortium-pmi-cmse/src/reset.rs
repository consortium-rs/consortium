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

// The assembly template lives in the exported macro so it expands without
// looking up a source file in the firmware crate that invokes stage!.
#[doc(hidden)]
#[macro_export]
macro_rules! __stage_reset {
    ($breadcrumbs:expr) => {
        #[cfg(all(target_arch = "arm", target_os = "none"))]
        ::core::arch::global_asm!(
            r#"
@ i.MX 93 CM33 secure reset stage, based on the melt-pot SUP-C2 prototype.
@ Reset and the fault handler use registers only. In particular, the reset
@ handler saves the non-secure vectors before granting their TCM blocks.
@ consortium-dbg-memory's `breadcrumb` module decodes the markers: keep the two in step.

    .syntax unified
    .cpu cortex-m33                  @ i.MX 93 has DSP, including APSR.GE
    .thumb

    .equ AIRCR,      0xE000ED0C
    .equ VTOR_NS,    0xE002ED08
    .equ VTOR_S,     0xE000ED08
    .equ CFSR,       0xE000ED28
    .equ SFSR,       0xE000EDE4
    .equ SFAR,       0xE000EDE8
    .equ CRUMB_NS,   {breadcrumbs}
    .equ CRUMB_S,    CRUMB_NS | 0x10000000
    @ Magic, CFSR, HFSR, SFSR, SFAR, BFAR, MSP_NS and EXC_RETURN of the last secure
    @ fault. Linux reads it there, so it stays out of the stage's closed RAM.
    .equ FAULT_RECORD, {fault_record}

    .section .s0_vectors, "a", %progbits
    .p2align 7
    .global __s_vectors
__s_vectors:
    .word __s_stack_top
    .word __s_reset
    .rept 14                        @ NMI .. SysTick, including SecureFault
    .word __s_fault
    .endr

    .section .s1_text, "ax", %progbits
    .p2align 2

    .macro progress step
    .if CRUMB_NS
    ldr     r1, =(0x5EC00000 | \step)
    str     r1, [r9]
    dsb     sy
    .endif
    .endm

    .global __s_reset
    .type __s_reset, %function
    .thumb_func
__s_reset:
    @ The boot ROM leaves its own vectors in place, and its fault handler resets the
    @ whole SoC. Faults that target the secure state must reach __s_fault instead.
    ldr     r0, =__s_vectors
    ldr     r1, =VTOR_S
    str     r0, [r1]
    dsb     sy
    @ TRDC survives stop/start. As in __s_fault, reclaim both OCRAM ports
    @ before writing through the secure alias. The full revoke below is
    @ idempotent and must precede any read of the non-secure TCM vectors.
    .if CRUMB_NS
    ldr     r9, =CRUMB_S
    ldr     r0, =__s_ocram
    bl      .Lclear_ops
    dsb     sy
    progress 0                      @ entered, starting full revoke
    .endif
    ldr     r0, =__s_revoke
    bl      .Lapply_ops
    dsb     sy
    isb     sy
    @ Linux and the bus masters it programs lose the secure RAM and the ELE mailbox
    @ before the stage handles any data. TRDC keeps this until the SoC resets, so
    @ Linux must never load anything into that RAM: csti checks the image.
    ldr     r0, =__s_close
    bl      .Lapply_ops
    dsb     sy
    isb     sy
    ldr     r0, =FAULT_RECORD       @ a record from an earlier start is stale
    movs    r1, #0
    str     r1, [r0]
    @ The services' counts start from zero on every start, as the grants do.
    ldr     r0, =__s_state_start
    ldr     r1, =__s_state_end
    movs    r2, #0
4:  cmp     r0, r1
    bhs     5f
    str     r2, [r0], #4
    b       4b
5:
    @ The boot ROM runs before every start and overwrites its part of system TCM.
    @ Firmware that keeps a live resource table there links this hook to put it back.
    .weak __s_restore_table
    ldr     r0, =__s_restore_table
    cbz     r0, 6f
    blx     r0                      @ clobbers r0-r3 only
6:
    progress 1                      @ secure stage entered, grants revoked

    ldr     r6, =__vector_table
    ldr     r7, [r6]
    ldr     r8, [r6, #4]

    ldr     r0, =__s_policy          @ CCM's GLBAC (NS read-only) before its grant
    bl      .Lapply_ops
    ldr     r0, =__s_grants          @ CCM, then TCM
    bl      .Lapply_ops
    ldr     r0, =__s_sau             @ regions (including NSC), then SAU_CTRL
    bl      .Lapply_ops
    dsb     sy
    isb     sy

    ldr     r0, =__s_stack_base
    msr     MSPLIM, r0
    ldr     r0, =__s_core            @ NSACR, SHCSR and NVIC ITNS
    bl      .Lapply_ops
    progress 2                      @ reset configuration applied

    progress 3                      @ granting OCRAM, then handing over
    ldr     r0, =__s_ocram
    bl      .Lapply_ops
    dsb     sy

    ldr     r1, =VTOR_NS
    str     r6, [r1]
    ldr     r1, =AIRCR              @ BFHFNMINS, with VECTKEY
    ldr     r2, [r1]
    ldr     r3, =0xFFFF2000
    bic     r2, r2, r3
    ldr     r3, =0x05FA2000
    orr     r2, r2, r3
    str     r2, [r1]
    msr     MSP_NS, r7
    bic     lr, r8, #1              @ BXNS needs bit 0 clear for a non-secure target
    movs    r0, #0
    mov     r1, r0
    mov     r2, r0
    mov     r3, r0
    mov     r4, r0
    mov     r5, r0
    mov     r6, r0
    mov     r7, r0
    mov     r8, r0
    mov     r9, r0
    mov     r10, r0
    mov     r11, r0
    mov     r12, r0
    msr     APSR_nzcvqg, r0
    dsb     sy
    isb     sy
    bxns    lr
    .size __s_reset, . - __s_reset

    @ r0 points to an operation count followed by {{addr, clear, set}} records.
    @ Stackless walker, clobbers r0-r5 and r12 only.
.Lclear_ops:
    mov.w   r12, #0
    b       .Lwalk_ops
.Lapply_ops:
    mvn     r12, #0
.Lwalk_ops:
    ldr     r1, [r0], #4
    cbz     r1, 2f
1:  ldmia   r0!, {{r2, r3, r4}}
    ldr     r5, [r2]
    bic     r5, r5, r3
    and     r4, r4, r12
    orr     r5, r5, r4
    str     r5, [r2]
    subs    r1, r1, #1
    bne     1b
2:  bx      lr

    .global __s_fault
    .type __s_fault, %function
    .thumb_func
__s_fault:
    @ Keep EXC_RETURN: the call below overwrites lr. .Lclear_ops leaves r8 alone.
    mov     r8, lr
    .if CRUMB_NS
    @ Take OCRAM back even when reset faulted partway through granting it.
    @ Only the OCRAM records belong on this path: other grants may be live.
    ldr     r0, =__s_ocram
    bl      .Lclear_ops
    dsb     sy
    ldr     r0, =CRUMB_S
    ldr     r1, =CFSR
    ldr     r2, [r1]
    strh    r2, [r0, #10]
    ldr     r1, =SFAR
    ldr     r2, [r1]
    strh    r2, [r0, #6]
    lsrs    r2, r2, #16
    strh    r2, [r0, #8]
    ldr     r1, =SFSR
    ldr     r2, [r1]
    strh    r2, [r0, #12]
    ldr     r2, [r0]
    uxtb    r2, r2
    ldr     r1, =0x5EC0F000
    orr     r2, r2, r1
    str     r2, [r0]
    dsb     sy
    .endif
    ldr     r0, =FAULT_RECORD
    ldr     r1, =CFSR
    ldr     r2, [r1]                @ CFSR
    ldr     r3, [r1, #4]            @ HFSR
    ldr     r4, [r1, #(SFSR - CFSR)]
    ldr     r5, [r1, #(SFAR - CFSR)]
    ldr     r6, [r1, #0x10]         @ BFAR
    mrs     r7, MSP_NS
    ldr     r1, =0x5EC0FA17
    stmia   r0, {{r1, r2, r3, r4, r5, r6, r7, r8}}
    dsb     sy
3:  b       3b
    .size __s_fault, . - __s_fault

    .ltorg
"#,
            breadcrumbs = const {
                let addr: u32 = $breadcrumbs;
                addr
            },
            fault_record = const $crate::facts::FAULT_RECORD,
        );
    };
}
