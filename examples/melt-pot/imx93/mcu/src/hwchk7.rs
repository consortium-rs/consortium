// Copyright 2026 Ethan Wu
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

//! HWCHK7: can the secure stage grant a block to user code **read-only**?
//!
//! TF-A configures only policies 0, 6 and 7 of `TRDC_A` MBC0 and locks none, so
//! the secure stage (`secure.rs`) programs policy 1 as non-secure read-only
//! (`NP(R) | NU(R)` = `0x44`) and gives DID 2's IOMUXC block (AIPS1 block 60,
//! `0x443C_0000`) that policy with `NSE` set. IOMUXC stands in for the CCM: both
//! are always clocked and in the same MBC, and the bring-up firmware never
//! touches IOMUXC, whereas its drivers still write CCM gates.
//!
//! Before handing over, the stage copies MBC0's `GLBAC0..=7` and DID 2's block
//! word for blocks 56-63 to OCRAM `0x2049_F000`, behind a `0x5EC0_0007` marker.
//!
//! The probe reads and then writes CAN2's RX input select (`0x443C_0364`),
//! which the FRDM's Linux tree leaves unused. A denied access is a precise
//! BusFault; the handler below records `CFSR`/`BFAR`, steps over the faulting
//! instruction and returns, so the run continues either way. If the write
//! lands, the probe restores the old value at once.

use core::sync::atomic::{AtomicU32, Ordering};

/// Where the stage leaves its copy (OCRAM block 7, granted with the rest).
const COPY: usize = 0x2049_F000;
/// CAN2 `IPP_IND_CANRX` select input in IOMUXC1; unused on the FRDM.
const TARGET: usize = 0x443C_0364;
const SHCSR: usize = 0xE000_ED24;
const BUSFAULTENA: u32 = 1 << 17;

/// `CFSR` at the last BusFault, or 0 if none since it was cleared.
#[unsafe(no_mangle)]
static HWCHK7_CFSR: AtomicU32 = AtomicU32::new(0);
/// `BFAR` at the last BusFault.
#[unsafe(no_mangle)]
static HWCHK7_BFAR: AtomicU32 = AtomicU32::new(0);

// Non-secure BusFault handler (overrides cortex-m-rt's default by symbol name).
// Records CFSR and BFAR, clears the BusFault status, and for a precise fault
// moves the stacked PC past the faulting instruction (2 or 4 bytes, from its
// first halfword). An imprecise fault's stacked PC is already past it.
core::arch::global_asm!(
    "
    .section .text.BusFault, \"ax\", %progbits
    .global BusFault
    .type BusFault, %function
    .thumb_func
BusFault:
    tst     lr, #4
    ite     eq
    mrseq   r0, msp
    mrsne   r0, psp
    ldr     r1, =0xE000ED28
    ldr     r2, [r1]
    ldr     r3, =HWCHK7_CFSR
    str     r2, [r3]
    ldr     r3, =0xE000ED38
    ldr     r3, [r3]
    ldr     r12, =HWCHK7_BFAR
    str     r3, [r12]
    mov     r3, #0xFF00
    str     r3, [r1]
    tst     r2, #0x200
    beq     1f
    ldr     r1, [r0, #24]
    ldrh    r2, [r1]
    lsrs    r2, r2, #11
    cmp     r2, #0x1D
    ite     hs
    addhs   r1, r1, #4
    addlo   r1, r1, #2
    str     r1, [r0, #24]
1:  bx      lr
    .ltorg
    "
);

/// One 32-bit load; `None` if it took a BusFault.
fn probe_read(addr: usize) -> (Option<u32>, u32, u32) {
    HWCHK7_CFSR.store(0, Ordering::SeqCst);
    let value: u32;
    // SAFETY: a single aligned load from a peripheral register whose read has
    // no side effect (an IOMUXC select-input register). If TRDC refuses it, the
    // BusFault handler above steps over this one instruction and `value` is
    // whatever the register held, which the fault check discards.
    unsafe {
        core::arch::asm!(
            "ldr.w {v}, [{a}]",
            "dsb sy",
            a = in(reg) addr,
            v = out(reg) value,
            options(nostack),
        );
    }
    fault_result(value)
}

/// One 32-bit store; `None` if it took a BusFault.
fn probe_write(addr: usize, value: u32) -> (Option<u32>, u32, u32) {
    HWCHK7_CFSR.store(0, Ordering::SeqCst);
    // SAFETY: a single aligned store to CAN2's RX input select, which no driver
    // on either core uses on the FRDM; the caller restores the old value if the
    // store lands. A refused store is stepped over by the BusFault handler.
    unsafe {
        core::arch::asm!(
            "str.w {v}, [{a}]",
            "dsb sy",
            a = in(reg) addr,
            v = in(reg) value,
            options(nostack),
        );
    }
    fault_result(value)
}

fn fault_result(value: u32) -> (Option<u32>, u32, u32) {
    let cfsr = HWCHK7_CFSR.load(Ordering::SeqCst);
    let bfar = HWCHK7_BFAR.load(Ordering::SeqCst);
    ((cfsr == 0).then_some(value), cfsr, bfar)
}

pub fn run() {
    let mut copy = [0u32; 10];
    for (i, word) in copy.iter_mut().enumerate() {
        // SAFETY: aligned reads of OCRAM block 7, which the stage wrote before
        // the OCRAM grant and nothing else uses.
        *word = unsafe { core::ptr::read_volatile((COPY + 4 * i) as *const u32) };
    }
    if copy[0] != 0x5EC0_0007 {
        defmt::warn!(
            "HWCHK7 no stage copy at 0x2049F000 (marker {=u32:#x})",
            copy[0]
        );
    }
    defmt::info!(
        "HWCHK7 TRDC_A MBC0 GLBAC0-7={=[?]:#x} DID2 blk56-63={=u32:#010x}",
        &copy[1..9],
        copy[9]
    );

    // SAFETY: read-modify-write of this core's (non-secure) SHCSR to take
    // BusFaults in the handler above instead of escalating to HardFault.
    unsafe {
        let v = core::ptr::read_volatile(SHCSR as *const u32);
        core::ptr::write_volatile(SHCSR as *mut u32, v | BUSFAULTENA);
    }
    cortex_m::asm::isb();

    let (read, cfsr, bfar) = probe_read(TARGET);
    match read {
        Some(v) => defmt::info!("HWCHK7 read  {=u32:#x} -> {=u32:#x} ok", TARGET as u32, v),
        None => defmt::info!(
            "HWCHK7 read  {=u32:#x} FAULT cfsr={=u32:#x} bfar={=u32:#x}",
            TARGET as u32,
            cfsr,
            bfar
        ),
    }
    let old = read.unwrap_or(0);
    let new = old ^ 1;
    let (wrote, cfsr, bfar) = probe_write(TARGET, new);
    let after = probe_read(TARGET).0;
    match wrote {
        None => defmt::info!(
            "HWCHK7 write {=u32:#x} FAULT cfsr={=u32:#x} bfar={=u32:#x}, now {=?}",
            TARGET as u32,
            cfsr,
            bfar,
            after
        ),
        Some(_) => defmt::info!(
            "HWCHK7 write {=u32:#x} no fault, wrote {=u32:#x}, now {=?}",
            TARGET as u32,
            new,
            after
        ),
    }
    if after == Some(new) {
        probe_write(TARGET, old);
        defmt::warn!("HWCHK7 write landed; restored {=u32:#x}", old);
    }
}
