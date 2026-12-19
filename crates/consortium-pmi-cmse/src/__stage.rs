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

//! Data shared by the macro and the assembly walker.

pub type Op = [u32; 3];

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Clock {
    pub lpcg: u32,
    pub grant: Op,
}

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

/// One LPCG gate the clock services may open: its key and its rows in `__s_rows`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gate {
    pub lpcg: u32,
    pub first: u16,
    pub rows: u16,
}

/// One TRDC word of a gate's grant: its NSE bits and the byte offset of the
/// word's eight block counters in `__s_block_counts`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    pub addr: u32,
    pub bits: u32,
    pub counters: u32,
}

/// Secure-only state the services keep in `.s3_state` (system TCM block 0).
/// The reset routine zeroes it; only the assembly writes it.
#[repr(C)]
pub struct State<const N: usize>(core::cell::UnsafeCell<[u32; N]>);

// SAFETY: Only the secure services touch the state, with PRIMASK_S raised.
unsafe impl<const N: usize> Sync for State<N> {}

impl<const N: usize> State<N> {
    #[allow(clippy::new_without_default)]
    pub const fn new() -> Self {
        Self(core::cell::UnsafeCell::new([0; N]))
    }
}

/// The service ABI version, in the high byte of `__pmi_cmse_version()`.
pub const ABI_VERSION: u32 = 2;

/// Statuses the services return in `r0`.
pub mod status {
    pub const OK: u32 = 0;
    pub const NOT_GRANTED: u32 = 1;
    pub const INVALID: u32 = 2;
    pub const COUNT: u32 = 3;
    pub const UNSUPPORTED: u32 = 4;
}

/// Number of distinct LPCG keys. Rows of one key must be adjacent.
pub const fn gate_count(clocks: &[Clock]) -> usize {
    let mut count = 0;
    let mut index = 0;
    while index < clocks.len() {
        if index == 0 || clocks[index - 1].lpcg != clocks[index].lpcg {
            let mut earlier = 0;
            while earlier < index {
                assert!(
                    clocks[earlier].lpcg != clocks[index].lpcg,
                    "clock rows of one LPCG key must be adjacent"
                );
                earlier += 1;
            }
            count += 1;
        }
        index += 1;
    }
    count
}

/// Number of distinct TRDC words across the clock rows.
pub const fn word_count(clocks: &[Clock]) -> usize {
    let mut count = 0;
    let mut index = 0;
    while index < clocks.len() {
        if first_word(clocks, index) == index {
            count += 1;
        }
        index += 1;
    }
    count
}

const fn first_word(clocks: &[Clock], index: usize) -> usize {
    let mut earlier = 0;
    while earlier < index {
        if clocks[earlier].grant[0] == clocks[index].grant[0] {
            return earlier;
        }
        earlier += 1;
    }
    index
}

const fn word_slot(clocks: &[Clock], index: usize) -> u32 {
    let first = first_word(clocks, index);
    let mut slot = 0;
    let mut earlier = 0;
    while earlier < first {
        if first_word(clocks, earlier) == earlier {
            slot += 1;
        }
        earlier += 1;
    }
    slot
}

pub const fn gates<const N: usize>(clocks: &[Clock]) -> Table<Gate, N> {
    let mut entries = [Gate {
        lpcg: 0,
        first: 0,
        rows: 0,
    }; N];
    let mut gate = 0;
    let mut index = 0;
    while index < clocks.len() {
        if index == 0 || clocks[index - 1].lpcg != clocks[index].lpcg {
            entries[gate] = Gate {
                lpcg: clocks[index].lpcg,
                first: index as u16,
                rows: 0,
            };
            gate += 1;
        }
        entries[gate - 1].rows += 1;
        index += 1;
    }
    assert!(gate == N);
    Table {
        len: N as u32,
        entries,
    }
}

pub const fn rows<const N: usize>(clocks: &[Clock]) -> Table<Row, N> {
    assert!(N == clocks.len());
    let mut entries = [Row {
        addr: 0,
        bits: 0,
        counters: 0,
    }; N];
    let mut index = 0;
    while index < N {
        let [addr, clear, set] = clocks[index].grant;
        // A claim grants and revokes only NSE bits, keeping each block's policy.
        assert!(
            clear == set && set & !0x8888_8888 == 0 && set != 0,
            "clock grants must set NSE bits only"
        );
        entries[index] = Row {
            addr,
            bits: set,
            counters: 8 * word_slot(clocks, index),
        };
        index += 1;
    }
    Table {
        len: N as u32,
        entries,
    }
}

/// The CCM grant the clock services lift while they write an LPCG: the first
/// reset grant, or zeroes when the table has no clock rows.
pub const fn ccm(grants: &[Op], clocks: &[Clock]) -> Op {
    if clocks.is_empty() {
        return [0; 3];
    }
    assert!(!grants.is_empty(), "clock rows need the CCM grant first");
    grants[0]
}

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
/// macro order: breadcrumbs, policy, grants, sau, core, ocram, each clock's
/// key and grant, then each pad's words.
#[allow(clippy::too_many_arguments)]
pub const fn version(
    breadcrumbs: u32,
    policy: &[Op],
    grants: &[Op],
    sau: &[Op],
    core: &[Op],
    ocram: &[Op],
    clocks: &[Clock],
    pads: &[Pad],
) -> u32 {
    let mut hash = fnv(0x811c_9dc5, &[breadcrumbs]);
    hash = fnv_ops(hash, policy);
    hash = fnv_ops(hash, grants);
    hash = fnv_ops(hash, sau);
    hash = fnv_ops(hash, core);
    hash = fnv_ops(hash, ocram);
    let mut index = 0;
    while index < clocks.len() {
        hash = fnv(hash, &[clocks[index].lpcg]);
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

/// Record count followed by fixed-width records (three words per `Op`).
#[repr(C)]
pub struct Table<T, const N: usize> {
    pub(crate) len: u32,
    pub(crate) entries: [T; N],
}

impl<T: Copy, const N: usize> Table<T, N> {
    pub const fn from_slice(entries: &[T]) -> Self {
        let Some((entries, rest)) = entries.split_first_chunk::<N>() else {
            panic!("table length does not match its entries");
        };
        assert!(rest.is_empty());
        Self {
            len: N as u32,
            entries: *entries,
        }
    }
}

pub const fn revoke_ops<const N: usize>(
    grants: &[Op],
    clocks: &[Clock],
    ocram: &[Op],
) -> Table<Op, N> {
    assert!(N == grants.len() + clocks.len() + ocram.len());
    let mut entries = [[0; 3]; N];
    let mut index = 0;
    while index < N {
        let [addr, clear, _] = if index < grants.len() {
            grants[index]
        } else if index < grants.len() + clocks.len() {
            clocks[index - grants.len()].grant
        } else {
            ocram[index - grants.len() - clocks.len()]
        };
        entries[index] = [addr, clear, 0];
        index += 1;
    }
    Table {
        len: N as u32,
        entries,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GRANTS: &[Op] = &[[0, 0xf0, 0x90], [4, 0x08, 0x08]];
    const CLOCKS: &[Clock] = &[
        Clock {
            lpcg: 0x100,
            grant: [8, 0x08, 0x08],
        },
        Clock {
            lpcg: 0x140,
            grant: [8, 0x80, 0x80],
        },
    ];
    const OCRAM: &[Op] = &[[12, 0x88, 0x88]];
    const REVOKE: Table<Op, 5> = revoke_ops(GRANTS, CLOCKS, OCRAM);

    // Model the assembly walk over address, clear, set records in a fake
    // register file. The final register is outside the stage's grants.
    fn walk(registers: &mut [u32; 5], operations: &[Op]) {
        for &[addr, clear, set] in operations {
            let word = &mut registers[(addr / 4) as usize];
            *word = (*word & !clear) | set;
        }
    }

    #[test]
    fn cold_revoke_preserves_registers() {
        let initial = [0x08, 0x80, 0x100, 0x800, 0xdead_beef];
        let mut registers = initial;
        assert_eq!(REVOKE.len, 5);
        walk(&mut registers, &REVOKE.entries);
        assert_eq!(registers, initial);
    }

    #[test]
    fn warm_revoke_clears_reset_and_claim_grants() {
        let initial = [0x08, 0x80, 0x100, 0x800, 0xdead_beef];
        let mut registers = initial;
        walk(&mut registers, GRANTS);
        walk(&mut registers, OCRAM);
        for clock in CLOCKS {
            walk(&mut registers, &[clock.grant]);
        }
        assert_eq!(registers, [0x98, 0x88, 0x188, 0x888, 0xdead_beef]);

        walk(&mut registers, &REVOKE.entries);
        assert_eq!(registers, initial);
        walk(&mut registers, &REVOKE.entries);
        assert_eq!(registers, initial);
    }

    #[test]
    fn operation_records_immediately_follow_the_count() {
        assert_eq!(core::mem::offset_of!(Table<Op, 1>, entries), 4);
        assert_eq!(core::mem::size_of::<Table<Op, 1>>(), 16);
        assert_eq!(core::mem::size_of::<Table<Op, 0>>(), 4);
        assert_eq!(Table::<Op, 0>::from_slice(&[]).len, 0);
    }
}
