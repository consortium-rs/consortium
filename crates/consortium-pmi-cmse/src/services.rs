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

//! The CMSE services, written by hand because the `cmse-nonsecure-entry` ABI is
//! not stable. `cmse_entry` emits each `SG; B.W` veneer into `.nsc` and the one
//! exit sequence: restore `r4`-`r12`, zero `r1`-`r3`, `r12` and the flags, then
//! `bxns lr`. Secure code never touches the FPU, so there is no FP state to clear.
//!
//! The bodies follow `model` in the tests below, which is the reference for
//! their ordering: a gate opens before its blocks are granted and closes after
//! they are revoked, and a request changes nothing unless all of it succeeds.

#[doc(hidden)]
#[macro_export]
macro_rules! __stage_services {
    () => {
        #[cfg(all(target_arch = "arm", target_os = "none"))]
        ::core::arch::global_asm!(
            r#"
    .syntax unified
    .cpu cortex-m33
    .thumb

    .equ CCM_S,      0x54450000     @ CCM_CTRL through the secure alias
    .equ IOMUXC_S,   0x543C0000     @ IOMUXC through the secure alias

    .section .s1_text, "ax", %progbits
    .p2align 2

    .macro cmse_entry name
    .pushsection .nsc, "ax", %progbits
    .global \name
    .type \name, %function
    .thumb_func
\name:
    sg
    b.w     __acle_se_\name
    .size \name, . - \name
    .popsection

    .global __acle_se_\name
    .type __acle_se_\name, %function
    .thumb_func
__acle_se_\name:
    push    {{r4-r12, lr}}          @ ten words keep the secure stack 8-byte aligned
    mrs     r11, PRIMASK            @ PRIMASK_S
    cpsid   i
    bl      .Lbody_\name
    msr     PRIMASK, r11
    pop     {{r4-r12, lr}}
    movs    r1, #0                  @ r0 carries the status
    mov     r2, r1
    mov     r3, r1
    mov     r12, r1
    msr     APSR_nzcvqg, r1
    bxns    lr
    .size __acle_se_\name, . - __acle_se_\name
    .endm

    cmse_entry __pmi_cmse_version
    cmse_entry __pmi_cmse_clock_enable
    cmse_entry __pmi_cmse_clock_disable
    cmse_entry __pmi_cmse_pad_claim

    .type __s_services, %function
    .thumb_func
__s_services:

.Lbody___pmi_cmse_version:
    ldr     r0, =__s_version
    ldr     r0, [r0]
    bx      lr

    @ r0: LPCG key. Open the gate on its first reference, then grant blocks
    @ whose counts leave zero.
.Lbody___pmi_cmse_clock_enable:
    push    {{lr}}
    bl      .Lfind_gate
    cmp     r4, #0
    beq     .Lnot_granted
    ldr     r5, =__s_gate_state
    ldr     r1, [r5, r6, lsl #2]
    uxtb    r2, r1
    cmp     r2, #255
    beq     .Lcount_error
    push    {{r0, r1, r4, r6}}
    movs    r2, #0                  @ check that no block count saturates
    bl      .Lwalk_rows
    cmp     r0, #0
    bne     .Lpop_fail
    pop     {{r0, r1, r4, r6}}
    uxtb    r2, r1
    cmp     r2, #0
    bne     1f
    bl      .Lgate_open
    lsls    r1, r1, #8              @ saved gate bits above a zero count
1:  adds    r1, r1, #1
    ldr     r5, =__s_gate_state
    str     r1, [r5, r6, lsl #2]
    movs    r2, #1                  @ count up and grant
    bl      .Lwalk_rows
    dsb     sy
    isb     sy
    movs    r0, #0
    pop     {{pc}}

    @ r0: LPCG key. Revoke blocks whose counts reach zero, then restore the
    @ gate on its last reference.
.Lbody___pmi_cmse_clock_disable:
    push    {{lr}}
    bl      .Lfind_gate
    cmp     r4, #0
    beq     .Lnot_granted
    ldr     r5, =__s_gate_state
    ldr     r1, [r5, r6, lsl #2]
    uxtb    r2, r1
    cmp     r2, #0
    beq     .Lcount_error
    push    {{r0, r1, r4, r6}}
    movs    r2, #2                  @ check that no block count underflows
    bl      .Lwalk_rows
    cmp     r0, #0
    bne     .Lpop_fail
    movs    r2, #3                  @ count down and revoke
    bl      .Lwalk_rows
    dsb     sy
    isb     sy
    pop     {{r0, r1, r4, r6}}
    subs    r1, r1, #1
    ldr     r5, =__s_gate_state
    str     r1, [r5, r6, lsl #2]
    uxtb    r2, r1
    cmp     r2, #0
    bne     1f
    ubfx    r1, r1, #8, #8
    bl      .Lgate_restore
1:  movs    r0, #0
    pop     {{pc}}

    @ r0: pad (mux offset), r1: mux word, r2: daisy, r3: CTL mask << 16 | CTL.
    @ Writes only addresses from the matching entry.
.Lbody___pmi_cmse_pad_claim:
    push    {{lr}}
    ldr     r4, =__s_pads
    ldr     r5, [r4], #4
1:  cmp     r5, #0
    beq     .Lnot_granted
    ldm     r4, {{r6, r7, r8, r9, r10, r12}}  @ pad mux daisy ctl ctl_offset ctl_mask
    cmp     r6, r0
    bne     2f
    cmp     r7, r1
    bne     2f
    cmp     r8, r2
    bne     2f
    orr     lr, r9, r12, lsl #16
    cmp     lr, r3
    beq     3f
2:  adds    r4, r4, #48
    subs    r5, r5, #1
    b       1b
3:  ldr     r0, [r4, #24]           @ GPIO pads require a held bank clock
    cbz     r0, 7f
    ldr     r0, [r4, #36]           @ TRDC word and NSE mask
    cmp     r0, #0
    beq     .Lnot_granted
    ldr     r1, [r4, #40]
    ldr     r0, [r0]
    tst     r0, r1
    beq     .Lnot_granted
7:  ldr     r5, =IOMUXC_S
    cmp     r12, #0
    beq     4f
    ldr     lr, [r5, r10]
    bic     lr, lr, r12
    orr     lr, lr, r9
    str     lr, [r5, r10]
4:  cmp     r8, #0
    beq     5f
    lsrs    r10, r8, #16
    uxth    r8, r8
    str     r8, [r5, r10]
5:  str     r7, [r5, r6]
    ldr     r6, [r4, #24]           @ RGPIO PCNS operation, if any
    cmp     r6, #0
    beq     6f
    ldr     r9, [r4, #36]
    ldr     r10, [r4, #40]
    ldr     r12, [r9]
    bic     lr, r12, r10
    str     lr, [r9]                @ NSE blocks secure access to PCNS
    dsb     sy
    ldr     r7, [r4, #28]
    ldr     r8, [r4, #32]
    ldr     lr, [r6]
    bic     lr, lr, r7
    orr     lr, lr, r8
    str     lr, [r6]
    ldr     r7, [r4, #44]           @ ICNS bits (NSE1 for an edge pin), if any
    cbz     r7, 8f
    ldr     lr, [r6, #4]            @ ICNS follows PCNS
    orr     lr, lr, r7
    str     lr, [r6, #4]
8:  dsb     sy
    str     r12, [r9]               @ restore the held bank's non-secure grant
6:  dsb     sy
    movs    r0, #0
    pop     {{pc}}

.Lnot_granted:
    movs    r0, #1
    pop     {{pc}}
.Lcount_error:
    movs    r0, #3
    pop     {{pc}}
.Lpop_fail:
    add     sp, sp, #16
    pop     {{pc}}

    @ In: r0 key. Out: r4 gate entry or 0, r6 its index. Clobbers r5, r7.
.Lfind_gate:
    ldr     r5, =__s_gates
    ldr     r7, [r5], #4
    movs    r6, #0
1:  cmp     r6, r7
    beq     2f
    ldr     r4, [r5, r6, lsl #3]
    cmp     r4, r0
    beq     3f
    adds    r6, r6, #1
    b       1b
2:  movs    r4, #0
    bx      lr
3:  add     r4, r5, r6, lsl #3
    bx      lr

    @ In: r4 gate entry, r2 mode (0 check up, 1 up, 2 check down, 3 down).
    @ Out: r0 status. Preserves r2, r4, r6 and r11.
.Lwalk_rows:
    push    {{lr}}
    ldrh    r7, [r4, #4]
    ldrh    r8, [r4, #6]
    ldr     r9, =__s_rows + 4
    add     r7, r7, r7, lsl #1
    add     r9, r9, r7, lsl #2
    ldr     r10, =__s_block_counts
    movs    r0, #0
1:  cmp     r8, #0
    beq     9f
    ldm     r9!, {{r3, r5, r7}}     @ TRDC word, NSE bits, counter offset
    add     r7, r7, r10
    movs    r12, #3                 @ NSE bit of the word's first block
2:  lsr     lr, r5, r12
    tst     lr, #1
    beq     6f
    add     r1, r7, r12, lsr #2
    ldrb    lr, [r1]
    cmp     r2, #1
    beq     4f
    bhi     3f
    cmp     lr, #255
    beq     8f
    b       6f
3:  cmp     r2, #3
    beq     5f
    cmp     lr, #0
    beq     8f
    b       6f
4:  adds    lr, lr, #1
    strb    lr, [r1]
    cmp     lr, #1
    bne     6f
    ldr     lr, [r3]
    movs    r1, #1
    lsl     r1, r1, r12
    orr     lr, lr, r1
    str     lr, [r3]
    b       6f
5:  subs    lr, lr, #1
    strb    lr, [r1]
    cmp     lr, #0
    bne     6f
    ldr     lr, [r3]
    movs    r1, #1
    lsl     r1, r1, r12
    bic     lr, lr, r1
    str     lr, [r3]
6:  adds    r12, r12, #4
    cmp     r12, #35
    bne     2b
    subs    r8, r8, #1
    b       1b
8:  movs    r0, #3
9:  pop     {{pc}}

    @ In: r0 key, r6 gate index. Out: r1 the gate bits found, bit 7 set for
    @ LPM_CUR. Turns the gate's CCM root on first (Linux clears the same OFF
    @ bit in imx93_clk_composite_gate_endisable and waits for BUSY), then
    @ follows Linux's imx93_clk_gate_do_hardware for the LPCG.
    @ Preserves r0, r4, r6. Clobbers r5, r7, r8.
.Lgate_open:
    push    {{lr}}
    bl      .Lccm_unlock
    ldr     r7, =__s_roots + 4
    ldr     r7, [r7, r6, lsl #2]
    adds    r8, r7, #1              @ NO_ROOT is all ones
    beq     4f
    ldr     r8, =CCM_S
    add     r7, r7, r8              @ CLOCK_ROOTn_CONTROL
    ldr     r8, [r7]
    tst     r8, #0x01000000         @ OFF
    beq     4f
    bic     r8, r8, #0x01000000
    str     r8, [r7]
    movw    r8, #0xffff             @ bounded: Linux gives BUSY 500 us
3:  ldr     r5, [r7, #4]            @ STATUS0
    tst     r5, #0x10000000         @ BUSY
    beq     4f
    subs    r8, r8, #1
    bne     3b
4:  ldr     r3, =CCM_S
    add     r3, r3, r0
    ldr     r2, [r3, #0x30]         @ AUTHEN
    tst     r2, #4                  @ CPULPM_EN
    bne     1f
    ldr     r2, [r3]                @ DIRECT
    and     r1, r2, #1
    orr     r2, r2, #1              @ ON
    str     r2, [r3]
    b       2f
1:  ldr     r2, [r3, #0x1c]         @ LPM_CUR
    and     r1, r2, #7
    bic     r2, r2, #7
    orr     r2, r2, #4              @ on in every CPU mode
    str     r2, [r3, #0x1c]
    orr     r1, r1, #0x80
2:  bl      .Lccm_lock
    pop     {{pc}}

    @ In: r0 key, r1 the bits from .Lgate_open. Preserves r0, r4, r6.
.Lgate_restore:
    push    {{lr}}
    bl      .Lccm_unlock
    ldr     r3, =CCM_S
    add     r3, r3, r0
    tst     r1, #0x80
    bne     1f
    ldr     r2, [r3]
    bic     r2, r2, #1
    and     r5, r1, #1
    orr     r2, r2, r5
    str     r2, [r3]
    b       2f
1:  ldr     r2, [r3, #0x1c]
    bic     r2, r2, #7
    and     r5, r1, #7
    orr     r2, r2, r5
    str     r2, [r3, #0x1c]
2:  bl      .Lccm_lock
    pop     {{pc}}

    @ User code reads CCM through a non-secure, read-only grant, and a block
    @ with NSE set refuses secure accesses. Return CCM's block to its boot
    @ state (secure, GLBAC0) around the LPCG write, as revoke-first does.
    @ Out: r9 the TRDC word, r10 its granted value. Clobbers r12.
.Lccm_unlock:
    ldr     r12, =__s_ccm
    ldr     r9, [r12]
    ldr     r12, [r12, #4]
    ldr     r10, [r9]
    bic     r12, r10, r12
    str     r12, [r9]
    dsb     sy
    isb     sy
    bx      lr
.Lccm_lock:
    dsb     sy
    str     r10, [r9]
    dsb     sy
    isb     sy
    bx      lr
    .size __s_services, . - __s_services

    .ltorg
"#
        );
    };
}

#[cfg(test)]
mod tests {
    //! A model of the service bodies over a fake register file. It walks the
    //! same const-built tables the assembly reads, in the same order.

    extern crate std;

    use std::{collections::BTreeMap, vec::Vec};

    use crate::__stage::{
        Clock, Gate, NO_ROOT, Op, Pad, Row, Table, ccm, gate_count, gates, roots, rows, status,
    };

    const CCM_S: u32 = 0x5445_0000;
    const IOMUXC_S: u32 = 0x543c_0000;
    const DIRECT: u32 = 0x00;
    const LPM_CUR: u32 = 0x1c;
    const AUTHEN: u32 = 0x30;
    const ROOT_OFF: u32 = 1 << 24;

    /// Every register access, in order, so the tests can check sequencing.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Access {
        Write(u32, u32),
    }

    struct Model<'a, const G: usize, const R: usize> {
        regs: BTreeMap<u32, u32>,
        log: Vec<Access>,
        gates: &'a Table<Gate, G>,
        roots: &'a Table<u32, G>,
        rows: &'a Table<Row, R>,
        pads: &'a [Pad],
        ccm: Op,
        gate_state: [u32; G],
        counts: Vec<u8>,
    }

    impl<'a, const G: usize, const R: usize> Model<'a, G, R> {
        fn new(
            gates: &'a Table<Gate, G>,
            roots: &'a Table<u32, G>,
            rows: &'a Table<Row, R>,
            pads: &'a [Pad],
            ccm: Op,
        ) -> Self {
            let words = rows
                .entries
                .iter()
                .map(|row| row.counters / 8 + 1)
                .max()
                .unwrap_or(0);
            Self {
                regs: BTreeMap::new(),
                log: Vec::new(),
                gates,
                roots,
                rows,
                pads,
                ccm,
                gate_state: [0; G],
                counts: std::vec![0; 8 * words as usize],
            }
        }

        fn read(&self, addr: u32) -> u32 {
            self.regs.get(&addr).copied().unwrap_or(0)
        }

        fn write(&mut self, addr: u32, value: u32) {
            self.regs.insert(addr, value);
            self.log.push(Access::Write(addr, value));
        }

        fn find_gate(&self, key: u32) -> Option<usize> {
            self.gates.entries.iter().position(|gate| gate.lpcg == key)
        }

        fn walk_rows(&mut self, gate: usize, mode: u32) -> u32 {
            let Gate { first, rows, .. } = self.gates.entries[gate];
            for row in &self.rows.entries[usize::from(first)..usize::from(first + rows)] {
                for nibble in 0..8 {
                    let bit = 4 * nibble + 3;
                    if row.bits >> bit & 1 == 0 {
                        continue;
                    }
                    let counter = (row.counters + nibble) as usize;
                    let count = self.counts[counter];
                    match mode {
                        0 if count == 255 => return status::COUNT,
                        2 if count == 0 => return status::COUNT,
                        1 => {
                            self.counts[counter] = count + 1;
                            if count == 0 {
                                let word = self.read(row.addr) | 1 << bit;
                                self.write(row.addr, word);
                            }
                        }
                        3 => {
                            self.counts[counter] = count - 1;
                            if count == 1 {
                                let word = self.read(row.addr) & !(1 << bit);
                                self.write(row.addr, word);
                            }
                        }
                        _ => {}
                    }
                }
            }
            status::OK
        }

        fn with_ccm(&mut self, f: impl FnOnce(&mut Self) -> u32) -> u32 {
            let [addr, clear, _] = self.ccm;
            let granted = self.read(addr);
            self.write(addr, granted & !clear);
            let result = f(self);
            self.write(addr, granted);
            result
        }

        fn gate_open(&mut self, key: u32, index: usize) -> u32 {
            let root = self.roots.entries[index];
            self.with_ccm(|model| {
                if root != NO_ROOT {
                    let control = model.read(CCM_S + root);
                    if control & ROOT_OFF != 0 {
                        model.write(CCM_S + root, control & !ROOT_OFF);
                    }
                }
                let gate = CCM_S + key;
                if model.read(gate + AUTHEN) & 4 == 0 {
                    let word = model.read(gate + DIRECT);
                    model.write(gate + DIRECT, word | 1);
                    word & 1
                } else {
                    let word = model.read(gate + LPM_CUR);
                    model.write(gate + LPM_CUR, word & !7 | 4);
                    word & 7 | 0x80
                }
            })
        }

        fn gate_restore(&mut self, key: u32, saved: u32) {
            self.with_ccm(|model| {
                let gate = CCM_S + key;
                let (offset, mask) = if saved & 0x80 == 0 {
                    (DIRECT, 1)
                } else {
                    (LPM_CUR, 7)
                };
                let word = model.read(gate + offset);
                model.write(gate + offset, word & !mask | saved & mask);
                0
            });
        }

        fn clock_enable(&mut self, key: u32) -> u32 {
            let Some(gate) = self.find_gate(key) else {
                return status::NOT_GRANTED;
            };
            let state = self.gate_state[gate];
            if state & 0xff == 255 {
                return status::COUNT;
            }
            let result = self.walk_rows(gate, 0);
            if result != status::OK {
                return result;
            }
            let state = if state & 0xff == 0 {
                self.gate_open(key, gate) << 8
            } else {
                state
            };
            self.gate_state[gate] = state + 1;
            self.walk_rows(gate, 1)
        }

        fn clock_disable(&mut self, key: u32) -> u32 {
            let Some(gate) = self.find_gate(key) else {
                return status::NOT_GRANTED;
            };
            let state = self.gate_state[gate];
            if state & 0xff == 0 {
                return status::COUNT;
            }
            let result = self.walk_rows(gate, 2);
            if result != status::OK {
                return result;
            }
            self.walk_rows(gate, 3);
            let state = state - 1;
            self.gate_state[gate] = state;
            if state & 0xff == 0 {
                self.gate_restore(key, state >> 8 & 0xff);
            }
            status::OK
        }

        fn pad_claim(&mut self, pad: u32, mux: u32, daisy: u32, ctl: u32) -> u32 {
            let Some(entry) = self.pads.iter().copied().find(|entry| {
                entry.pad == pad
                    && entry.mux == mux
                    && entry.daisy == daisy
                    && entry.ctl | entry.ctl_mask << 16 == ctl
            }) else {
                return status::NOT_GRANTED;
            };
            let [trdc, nse] = entry.gpio_trdc;
            if entry.gpio[0] != 0 && (trdc == 0 || self.read(trdc) & nse == 0) {
                return status::NOT_GRANTED;
            }
            if entry.ctl_mask != 0 {
                let word = self.read(IOMUXC_S + entry.ctl_offset);
                self.write(
                    IOMUXC_S + entry.ctl_offset,
                    word & !entry.ctl_mask | entry.ctl,
                );
            }
            if entry.daisy != 0 {
                self.write(IOMUXC_S + (entry.daisy >> 16), entry.daisy & 0xffff);
            }
            self.write(IOMUXC_S + entry.pad, entry.mux);
            let [addr, clear, set] = entry.gpio;
            if addr != 0 {
                let grant = self.read(trdc);
                self.write(trdc, grant & !nse);
                let word = self.read(addr);
                self.write(addr, word & !clear | set);
                if entry.icns != 0 {
                    let word = self.read(addr + 4);
                    self.write(addr + 4, word | entry.icns);
                }
                self.write(trdc, grant);
            }
            status::OK
        }
    }

    // CCM's read-only grant: AIPS1 block 69, GLBAC1, NSE.
    const CCM_GRANT: Op = [0x5428_0460, 0x00f0_0000, 0x0090_0000];
    const MU: u32 = 0x8500;
    const LPIT1: u32 = 0x8a00;
    const LPI2C1: u32 = 0x8f00;
    const LPI2C2: u32 = 0x8f40;
    // MU1 and MU2 share one gate across two TRDC instances. LPI2C1 and LPI2C2
    // are given one shared block here to exercise the block counts.
    // lpi2c2_root, CCM root 34.
    const LPI2C2_ROOT: u32 = 34 * 0x80;
    const CLOCKS: &[Clock] = &[
        Clock {
            lpcg: MU,
            root: NO_ROOT,
            grant: [0x5247_0460, 0x0008_0000, 0x0008_0000],
        },
        Clock {
            lpcg: MU,
            root: NO_ROOT,
            grant: [0x5428_0450, 0x0000_8000, 0x0000_8000],
        },
        Clock {
            lpcg: LPIT1,
            root: NO_ROOT,
            grant: [0x5428_0454, 0x8000_0000, 0x8000_0000],
        },
        Clock {
            lpcg: LPI2C1,
            root: NO_ROOT,
            grant: [0x5428_0458, 0x0008_0000, 0x0008_0000],
        },
        Clock {
            lpcg: LPI2C2,
            root: LPI2C2_ROOT,
            grant: [0x5428_0458, 0x0088_0000, 0x0088_0000],
        },
    ];
    const GATES: Table<Gate, { gate_count(CLOCKS) }> = gates(CLOCKS);
    const ROOTS: Table<u32, { gate_count(CLOCKS) }> = roots(CLOCKS);
    const ROWS: Table<Row, 5> = rows(CLOCKS);
    const PADS: &[Pad] = &[
        Pad {
            pad: 0x98,
            mux: 0x12,
            daisy: 0x03cc_0001,
            ctl: 0x0a1e,
            ctl_offset: 0x248,
            ctl_mask: 0x0e7e,
            gpio: [0; 3],
            gpio_trdc: [0; 2],
            icns: 0,
        },
        Pad {
            pad: 0x10,
            mux: 0x10,
            daisy: 0,
            ctl: 0,
            ctl_offset: 0x1c0,
            ctl_mask: 0,
            gpio: [0x5381_0010, 1, 1],
            gpio_trdc: [0x5247_0580, 8],
            icns: 2,
        },
    ];

    fn model() -> Model<'static, 4, 5> {
        Model::new(&GATES, &ROOTS, &ROWS, PADS, ccm(&[CCM_GRANT], CLOCKS))
    }

    #[test]
    fn tables_group_gates_and_share_counters_per_word() {
        assert_eq!(GATES.len, 4);
        assert_eq!(
            GATES.entries.map(|gate| (gate.lpcg, gate.first, gate.rows)),
            [(MU, 0, 2), (LPIT1, 2, 1), (LPI2C1, 3, 1), (LPI2C2, 4, 1)]
        );
        assert_eq!(ROWS.entries.map(|row| row.counters), [0, 8, 16, 24, 24]);
        assert_eq!(core::mem::size_of::<Gate>(), 8);
        assert_eq!(core::mem::size_of::<Row>(), 12);
        assert_eq!(core::mem::size_of::<Pad>(), 48);
        assert_eq!(core::mem::offset_of!(Pad, icns), 44);
        assert_eq!(core::mem::offset_of!(Pad, gpio), 24);
    }

    #[test]
    fn refuses_keys_and_pads_outside_the_table() {
        let mut model = model();
        assert_eq!(model.clock_enable(0x8f80), status::NOT_GRANTED);
        assert_eq!(model.clock_disable(MU), status::COUNT);
        assert_eq!(
            model.pad_claim(0x98, 0x12, 0x03cc_0001, 0x0a1e),
            status::NOT_GRANTED
        );
        assert_eq!(
            model.pad_claim(0x98, 0x12, 0x03cc_0000, 0x0e7e_0a1e),
            status::NOT_GRANTED
        );
        assert!(model.log.is_empty());
    }

    #[test]
    fn enable_opens_the_gate_before_granting_and_disable_reverses_it() {
        let mut model = model();
        model.regs.insert(CCM_GRANT[0], 0x0090_0000);
        assert_eq!(model.clock_enable(LPIT1), status::OK);
        let gate = CCM_S + LPIT1 + DIRECT;
        assert_eq!(
            model.log,
            [
                Access::Write(CCM_GRANT[0], 0),
                Access::Write(gate, 1),
                Access::Write(CCM_GRANT[0], 0x0090_0000),
                Access::Write(0x5428_0454, 0x8000_0000),
            ]
        );
        model.log.clear();
        assert_eq!(model.clock_disable(LPIT1), status::OK);
        assert_eq!(
            model.log,
            [
                Access::Write(0x5428_0454, 0),
                Access::Write(CCM_GRANT[0], 0),
                Access::Write(gate, 0),
                Access::Write(CCM_GRANT[0], 0x0090_0000),
            ]
        );
    }

    #[test]
    fn a_shared_gate_opens_once_and_restores_its_previous_state() {
        let mut model = model();
        let lpm = CCM_S + MU + LPM_CUR;
        model.regs.insert(CCM_S + MU + AUTHEN, 4);
        model.regs.insert(lpm, 0x100 | 2);
        assert_eq!(model.clock_enable(MU), status::OK);
        assert_eq!(model.read(lpm), 0x104);
        assert_eq!(model.read(0x5247_0460), 0x0008_0000);
        assert_eq!(model.read(0x5428_0450), 0x0000_8000);
        assert_eq!(model.clock_enable(MU), status::OK);
        let writes = model.log.len();
        assert_eq!(model.clock_disable(MU), status::OK);
        assert_eq!(
            model.log.len(),
            writes,
            "a remaining reference changes nothing"
        );
        assert_eq!(model.clock_disable(MU), status::OK);
        assert_eq!(model.read(lpm), 0x102);
        assert_eq!(model.read(0x5247_0460), 0);
        assert_eq!(model.read(0x5428_0450), 0);
        assert_eq!(model.clock_disable(MU), status::COUNT);
    }

    /// Linux's `clk_disable_unused` leaves an unused root `OFF` (FRDM-IMX93,
    /// 2026-12-21). The first claim turns it on before the LPCG opens, and the
    /// last release leaves it on, since Linux may hold the same root by then.
    #[test]
    fn the_first_claim_turns_the_root_on_and_the_last_release_leaves_it() {
        let mut model = model();
        let root = CCM_S + LPI2C2_ROOT;
        model.regs.insert(CCM_GRANT[0], 0x0090_0000);
        model.regs.insert(root, ROOT_OFF | 0x0001);
        assert_eq!(model.clock_enable(LPI2C2), status::OK);
        assert_eq!(
            model.log[..3],
            [
                Access::Write(CCM_GRANT[0], 0),
                Access::Write(root, 0x0001),
                Access::Write(CCM_S + LPI2C2 + DIRECT, 1),
            ]
        );
        assert_eq!(model.clock_enable(LPI2C2), status::OK);
        assert_eq!(model.clock_disable(LPI2C2), status::OK);
        assert_eq!(model.clock_disable(LPI2C2), status::OK);
        assert_eq!(model.read(root), 0x0001);

        // A root already on is not written.
        model.log.clear();
        assert_eq!(model.clock_enable(LPI2C2), status::OK);
        assert!(!model.log.iter().any(|&Access::Write(addr, _)| addr == root));
    }

    #[test]
    fn two_peripherals_sharing_a_block_keep_it_until_both_release() {
        let mut model = model();
        assert_eq!(model.clock_enable(LPI2C1), status::OK);
        assert_eq!(model.clock_enable(LPI2C2), status::OK);
        assert_eq!(model.read(0x5428_0458), 0x0088_0000);
        assert_eq!(model.clock_disable(LPI2C1), status::OK);
        assert_eq!(model.read(0x5428_0458), 0x0088_0000);
        assert_eq!(model.clock_disable(LPI2C2), status::OK);
        assert_eq!(model.read(0x5428_0458), 0);
    }

    #[test]
    fn a_saturated_count_refuses_without_side_effects() {
        let mut model = model();
        model.counts[24 + 4] = 255;
        let before = model.regs.clone();
        assert_eq!(model.clock_enable(LPI2C1), status::COUNT);
        assert_eq!(model.regs, before);
        assert_eq!(model.gate_state[2], 0);
    }

    #[test]
    fn pad_claim_writes_the_entry_in_hal_order() {
        let mut model = model();
        model.regs.insert(IOMUXC_S + 0x248, 0x8000_0600);
        assert_eq!(
            model.pad_claim(0x98, 0x12, 0x03cc_0001, 0x0e7e_0a1e),
            status::OK
        );
        assert_eq!(
            model.log,
            [
                Access::Write(IOMUXC_S + 0x248, 0x8000_0a1e),
                Access::Write(IOMUXC_S + 0x3cc, 1),
                Access::Write(IOMUXC_S + 0x98, 0x12),
            ]
        );
        model.log.clear();
        assert_eq!(model.pad_claim(0x10, 0x10, 0, 0), status::NOT_GRANTED);
        assert!(model.log.is_empty());
        model.regs.insert(0x5247_0580, 0x88);
        assert_eq!(model.pad_claim(0x10, 0x10, 0, 0), status::OK);
        assert_eq!(
            model.log,
            [
                Access::Write(IOMUXC_S + 0x10, 0x10),
                Access::Write(0x5247_0580, 0x80),
                Access::Write(0x5381_0010, 1),
                Access::Write(0x5381_0014, 2),
                Access::Write(0x5247_0580, 0x88),
            ]
        );
    }
}
