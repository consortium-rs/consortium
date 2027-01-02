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

//! The secure stage's table format: the host-buildable facts the toolchain reads.
//!
//! `consortium-cfg` lays out the grant table that `stage!` receives and emits the
//! [`version`] the non-secure `Cmse` expects `__pmi_cmse_version()` to answer, so it
//! needs the table's record types and the hash in the exact form the stage computes
//! them. These are plain data and a `const fn`: no assembly, no register access. The
//! architecture's rule R5 lets the toolchain depend on a layer crate for exactly this
//! kind of fact and nothing more; keep this module that way, and keep the toolchain to
//! it (`CLN-F2`).

/// One register operation of the table: `[address, clear mask, set bits]`.
pub type Op = [u32; 3];

/// [`Clock::root`] for a gate whose CCM root the services leave alone.
pub const NO_ROOT: u32 = u32::MAX;

/// One LPCG gate the clock services may open, and the TRDC grant that goes with it.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Clock {
    pub lpcg: u32,
    /// The CCM-relative offset of the functional root feeding the gate
    /// (`CLOCK_ROOTn_CONTROL`, `n * 0x80`), or [`NO_ROOT`]. The first claim of
    /// the gate clears the root's `OFF` bit: Linux's `clk_disable_unused` sets it
    /// on every root no Linux driver holds, which includes every root a CM33
    /// peripheral uses. Every row of one LPCG key names the same root.
    pub root: u32,
    pub grant: Op,
}

/// One pad the pad service may route, with everything it writes.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Pad {
    /// IOMUXC mux-register byte offset, also the stable pad key.
    pub pad: u32,
    pub mux: u32,
    /// Input-select byte offset in the high half and the selector in the low half.
    /// Zero indicates that the route has no input-select register.
    pub daisy: u32,
    pub ctl: u32,
    pub ctl_offset: u32,
    pub ctl_mask: u32,
    /// Secure RGPIO PCNS operation, or zeroes for a non-GPIO route.
    pub gpio: Op,
    /// TRDC word and NSE mask of the bank, for temporary secure PCNS access.
    pub gpio_trdc: [u32; 2],
    /// RGPIO `ICNS` bits to set with the PCNS operation: `NSE1` (bit 1) for a
    /// pin that interrupts the non-secure core on interrupt 1 (SUP-D1), else 0.
    pub icns: u32,
}

/// Where the stage records a secure fault: block 1 of system TCM, which is secure but
/// stays open to Linux (at `0x2020_1000`). No firmware grant covers the block.
pub const FAULT_RECORD: u32 = 0x2000_1000;

/// The service ABI version, in the high byte of `__pmi_cmse_version()`.
pub const ABI_VERSION: u32 = 2;

const fn fnv(mut hash: u32, words: &[u32]) -> u32 {
    let mut index = 0;
    while index < words.len() {
        let bytes = words[index].to_le_bytes();
        let mut byte = 0;
        while byte < 4 {
            hash ^= bytes[byte] as u32;
            hash = hash.wrapping_mul(0x0100_0193);
            byte += 1;
        }
        index += 1;
    }
    hash
}

const fn fnv_ops(mut hash: u32, ops: &[Op]) -> u32 {
    let mut index = 0;
    while index < ops.len() {
        hash = fnv(hash, &ops[index]);
        index += 1;
    }
    hash
}

/// `__pmi_cmse_version()`'s answer: [`ABI_VERSION`] in bits 31:24 and the low
/// 24 bits of a 32-bit FNV-1a hash over the table's little-endian words, in
/// macro order: breadcrumbs, policy, close, grants, sau, core, ocram, each clock's
/// key, root and grant, then each pad's words.
#[allow(clippy::too_many_arguments)]
pub const fn version(
    breadcrumbs: u32,
    policy: &[Op],
    close: &[Op],
    grants: &[Op],
    sau: &[Op],
    core: &[Op],
    ocram: &[Op],
    clocks: &[Clock],
    pads: &[Pad],
) -> u32 {
    let mut hash = fnv(0x811c_9dc5, &[breadcrumbs]);
    hash = fnv_ops(hash, policy);
    hash = fnv_ops(hash, close);
    hash = fnv_ops(hash, grants);
    hash = fnv_ops(hash, sau);
    hash = fnv_ops(hash, core);
    hash = fnv_ops(hash, ocram);
    let mut index = 0;
    while index < clocks.len() {
        hash = fnv(hash, &[clocks[index].lpcg, clocks[index].root]);
        hash = fnv(hash, &clocks[index].grant);
        index += 1;
    }
    index = 0;
    while index < pads.len() {
        let pad = pads[index];
        hash = fnv(
            hash,
            &[
                pad.pad,
                pad.mux,
                pad.daisy,
                pad.ctl,
                pad.ctl_offset,
                pad.ctl_mask,
                pad.gpio[0],
                pad.gpio[1],
                pad.gpio[2],
                pad.gpio_trdc[0],
                pad.gpio_trdc[1],
                pad.icns,
            ],
        );
        index += 1;
    }
    (ABI_VERSION << 24) | (hash & 0x00ff_ffff)
}
