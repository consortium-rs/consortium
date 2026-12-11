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
#[derive(Clone, Copy)]
pub struct Clock {
    pub lpcg: u32,
    pub grant: Op,
}

#[repr(C)]
#[derive(Clone, Copy)]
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
}

/// Record count followed by fixed-width records (three words per `Op`).
#[repr(C)]
pub struct Table<T, const N: usize> {
    len: u32,
    entries: [T; N],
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
