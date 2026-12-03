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

//! The i.MX 95/952 CM7's IRQSTEER interrupt combiner.
//!
//! The CM7's NVIC has 240 lines. Sources past those — some MU sides, MSGINTR,
//! the second and third eDMA5 controllers, and on i.MX 952 ordinary peripherals
//! such as LPSPI9, GPT2–5, SAI6 and XSPI1 — are IRQSTEER *inputs*. IRQSTEER
//! groups them 64 to an output, and its outputs are NVIC lines 224 and up
//! (`IRQSTEER_0..9` on i.MX 95, `..11` on i.MX 952). A driver's
//! [`Line::Steered`](crate::hal::line::Line::Steered) names all three numbers,
//! computed from the chip dump.
//!
//! # Using a steered source
//!
//! [`enable`] unmasks the input, enables its output, and enables the output's
//! NVIC line. The output's vector then dispatches: [`pending`] yields every
//! input of that output that is asserted and unmasked, and the handler calls
//! each owning peripheral's `on_interrupt`, which clears the source at the
//! peripheral.
//!
//! ```rust,ignore
//! #[interrupt]
//! fn IRQSTEER_1() {
//!     const CH0: Steered = /* EDMA5_3_CH0's `LINES.ch` */;
//!     for input in irqsteer::pending(CH0.output) {
//!         if input == CH0.input {
//!             dma::on_interrupt::<peripherals::EDMA5_3_CH0>();
//!         }
//!     }
//! }
//! ```
//!
//! Generated vectors (P2.8) will emit that dispatch for the outputs a manifest's
//! peripherals use.
//!
//! # Nothing is acknowledged here
//!
//! Sources are level-sensitive and IRQSTEER latches nothing: an input's status
//! bit follows its source. So this module never clears a status bit, and a
//! handler that does not quiet the peripheral re-enters at once.
//!
//! # Register model
//!
//! The block has `WORDS` 32-bit mask words, then as many force (`SET`) and
//! status words, then the output disable register (`MINTDIS`): 20 words (640
//! inputs, 10 outputs) on i.MX 95, 24 (768, 12) on i.MX 952. The words are
//! indexed **from the top**, input *n* in word `WORDS - 1 - n / 32`, as Linux's
//! `irq-imx-irqsteer.c` does for the same IP; output *m* is inputs
//! `64m..64m + 63`, the two words below `WORDS - 2m`.
//!
//! An FRDM-i.MX95 confirmed this model on all 10 outputs by forcing inputs
//! through `SET` (December 3, 2026). Source `n` (240 and up in the chip dump)
//! is input `n - 234`, not `n - 240`: MU7_A (244), MSGINTR1 (246) and MSGINTR2
//! (247) asserted inputs 10, 12 and 13 on that board. The generated
//! [`Steered`] values use that rule; i.MX 952 is assumed to number alike.
//!
//! # Ownership
//!
//! The block is shared like the NVIC: every driver whose line is steered needs
//! it, so these are free functions over the chip's one block, not a driver
//! that consumes the `IRQSTEER` singleton, and each read-modify-write runs in a
//! critical section. The System Manager must grant the M7 the block; the stock
//! FRDM-i.MX95 configuration (`mx95frdm.cfg`) makes the M7's LM its owner
//! (`IRQSTEER_M7 OWNER`).

use crate::hal::line::Steered;
use crate::hal::nvic::{self, Irq};
use crate::pac::peripherals::irqsteer::IRQSTEER;

/// Mask, force and status words, one bit per input.
#[cfg(not(feature = "mimx952"))]
pub const WORDS: usize = 20;
/// Mask, force and status words, one bit per input.
#[cfg(feature = "mimx952")]
pub const WORDS: usize = 24;

/// Inputs the block combines.
pub const INPUTS: usize = WORDS * 32;
/// Inputs per output.
pub const INPUTS_PER_OUTPUT: usize = 64;
/// Outputs, each an NVIC line of the CM7.
pub const OUTPUTS: usize = INPUTS / INPUTS_PER_OUTPUT;

/// Word index and bit mask of `input`.
const fn locate(input: u16) -> (usize, u32) {
    let input = input as usize;
    assert!(input < INPUTS, "IRQSTEER input out of range");
    (WORDS - 1 - input / 32, 1 << (input % 32))
}

/// The two die layouts name the same registers differently (`CHn_MASK` on
/// i.MX 95, `CHN_MASK` on i.MX 952); these keep the rest of the module common.
mod regs {
    use super::IRQSTEER;

    #[cfg(not(feature = "mimx952"))]
    pub(super) fn mask(r: IRQSTEER, word: usize) -> *mut u32 {
        r.CHn_MASK(word).as_ptr().cast()
    }
    #[cfg(feature = "mimx952")]
    pub(super) fn mask(r: IRQSTEER, word: usize) -> *mut u32 {
        r.CHN_MASK(word).as_ptr().cast()
    }
    #[cfg(not(feature = "mimx952"))]
    pub(super) fn set(r: IRQSTEER, word: usize) -> *mut u32 {
        r.CHn_SET(word).as_ptr().cast()
    }
    #[cfg(feature = "mimx952")]
    pub(super) fn set(r: IRQSTEER, word: usize) -> *mut u32 {
        r.CHN_SET(word).as_ptr().cast()
    }
    #[cfg(not(feature = "mimx952"))]
    pub(super) fn status(r: IRQSTEER, word: usize) -> *mut u32 {
        r.CHn_STATUS(word).as_ptr().cast()
    }
    #[cfg(feature = "mimx952")]
    pub(super) fn status(r: IRQSTEER, word: usize) -> *mut u32 {
        r.CHN_STATUS(word).as_ptr().cast()
    }
    #[cfg(not(feature = "mimx952"))]
    pub(super) fn mintdis(r: IRQSTEER) -> *mut u32 {
        r.CHn_MINTDIS().as_ptr().cast()
    }
    #[cfg(feature = "mimx952")]
    pub(super) fn mintdis(r: IRQSTEER) -> *mut u32 {
        r.CHN_MINTDIS().as_ptr().cast()
    }
}

/// One IRQSTEER block: the chip's, or a plain array standing in for it in
/// tests.
#[derive(Clone, Copy)]
struct Block(IRQSTEER);

impl Block {
    fn read(reg: *mut u32) -> u32 {
        // SAFETY: `reg` is one of this block's registers, computed by the PAC
        // from a base that is the chip's IRQSTEER window (or a test array of
        // the block's size); a 32-bit volatile read has no side effect here.
        unsafe { reg.read_volatile() }
    }

    fn write(reg: *mut u32, value: u32) {
        // SAFETY: as in `read`; the caller holds a critical section for a
        // read-modify-write of a word other sources share.
        unsafe { reg.write_volatile(value) }
    }

    /// Set or clear `bits` in a shared register, atomically with respect to
    /// every other user of the block on this core.
    fn update(reg: *mut u32, bits: u32, on: bool) {
        critical_section::with(|_| {
            let value = Self::read(reg);
            Self::write(reg, if on { value | bits } else { value & !bits });
        });
    }

    fn set_masked(self, input: u16, masked: bool) {
        let (word, bit) = locate(input);
        // A mask bit of 1 lets the input through.
        Self::update(regs::mask(self.0, word), bit, !masked);
    }

    fn enable_output(self, output: u8) {
        assert!((output as usize) < OUTPUTS, "IRQSTEER output out of range");
        Self::update(regs::mintdis(self.0), 1 << output, false);
    }

    fn set_forced(self, input: u16, forced: bool) {
        let (word, bit) = locate(input);
        Self::update(regs::set(self.0, word), bit, forced);
    }

    fn is_pending(self, input: u16) -> bool {
        let (word, bit) = locate(input);
        Self::read(regs::status(self.0, word)) & Self::read(regs::mask(self.0, word)) & bit != 0
    }

    fn pending(self, output: u8) -> Pending {
        assert!((output as usize) < OUTPUTS, "IRQSTEER output out of range");
        let low = WORDS - 1 - 2 * output as usize;
        let word =
            |w: usize| Self::read(regs::status(self.0, w)) & Self::read(regs::mask(self.0, w));
        Pending {
            first: output as u16 * INPUTS_PER_OUTPUT as u16,
            bits: u64::from(word(low)) | (u64::from(word(low - 1)) << 32),
        }
    }
}

/// Bind the chip's block. Invoked only by the generated `peripherals` module,
/// which gives the M7's IRQSTEER its database-resolved base.
macro_rules! impl_irqsteer {
    ($instance:ident, $base:expr, {}) => {
        impl crate::irqsteer::SealedInstance for crate::peripherals::$instance {
            #[inline]
            fn regs() -> crate::pac::peripherals::irqsteer::IRQSTEER {
                // SAFETY: `$base` is the M7's IRQSTEER base as extracted from
                // the chip database; every access through it goes through this
                // module, which serializes its read-modify-writes.
                unsafe { crate::pac::peripherals::irqsteer::IRQSTEER::from_ptr($base as *mut ()) }
            }
        }
    };
}
pub(crate) use impl_irqsteer;

/// Implemented by the generated IRQSTEER singleton only.
pub(crate) trait SealedInstance {
    fn regs() -> IRQSTEER;
}

fn chip() -> Block {
    Block(<crate::peripherals::IRQSTEER as SealedInstance>::regs())
}

/// Route a steered source to the core: unmask its input, enable its output,
/// and enable the output's NVIC line.
///
/// # Safety
///
/// As for [`nvic::enable`]: enabling the output's line may break mask-based
/// critical sections, and its vector must be installed and dispatch this input
/// (see [`pending`]).
pub unsafe fn enable(line: Steered) {
    let block = chip();
    block.set_masked(line.input, false);
    block.enable_output(line.output);
    // SAFETY: forwarded to the caller, who installed the output's vector.
    unsafe { nvic::enable(Irq(line.line)) };
}

/// Mask a steered source's input. Its output and NVIC line stay enabled, since
/// other inputs share them.
pub fn disable(line: Steered) {
    chip().set_masked(line.input, true);
}

/// Whether a steered source is asserted and unmasked.
pub fn is_pending(line: Steered) -> bool {
    chip().is_pending(line.input)
}

/// The inputs of `output` that are asserted and unmasked, in ascending order,
/// read once when called. An output vector's handler services each.
///
/// # Panics
///
/// Panics if `output` is not below [`OUTPUTS`].
pub fn pending(output: u8) -> Pending {
    chip().pending(output)
}

/// Assert (or release) an input in software through its `SET` word, whatever
/// its source is doing. For checking routing: a forced input stays asserted,
/// and re-enters its output's vector, until released.
pub fn set_forced(input: u16, forced: bool) {
    chip().set_forced(input, forced);
}

/// The asserted, unmasked inputs of one output, from one status read.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Pending {
    first: u16,
    bits: u64,
}

impl Iterator for Pending {
    type Item = u16;

    fn next(&mut self) -> Option<u16> {
        if self.bits == 0 {
            return None;
        }
        let bit = self.bits.trailing_zeros();
        self.bits &= self.bits - 1;
        Some(self.first + bit as u16)
    }
}

#[cfg(test)]
mod tests {
    use super::{Block, INPUTS, INPUTS_PER_OUTPUT, OUTPUTS, WORDS, locate, regs};
    use crate::pac::peripherals::irqsteer::IRQSTEER;
    use std::vec;
    use std::vec::Vec;

    /// Mask, set and status words, then `MINTDIS` and `MSTRSTAT`.
    const BLOCK_WORDS: usize = 1 + 3 * WORDS + 2;

    struct Fake {
        mem: Vec<u32>,
    }

    impl Fake {
        fn new() -> Self {
            Self {
                mem: vec![0; BLOCK_WORDS],
            }
        }

        fn block(&mut self) -> Block {
            // SAFETY: the vector spans the whole register block and outlives
            // every use of the returned handle within a test.
            Block(unsafe { IRQSTEER::from_ptr(self.mem.as_mut_ptr().cast()) })
        }

        fn mask(&self, word: usize) -> u32 {
            self.mem[1 + word]
        }
        fn set(&self, word: usize) -> u32 {
            self.mem[1 + WORDS + word]
        }
        fn set_status(&mut self, word: usize, value: u32) {
            self.mem[1 + 2 * WORDS + word] = value;
        }
        fn mintdis(&self) -> u32 {
            self.mem[1 + 3 * WORDS]
        }
        fn set_mintdis(&mut self, value: u32) {
            self.mem[1 + 3 * WORDS] = value;
        }
    }

    /// The register addresses the shim takes from the PAC follow the layout
    /// the module's documentation and the fake assume.
    #[test]
    fn pac_layout_matches_the_model() {
        // SAFETY: only addresses are computed; nothing is dereferenced.
        let r = unsafe { IRQSTEER::from_ptr(core::ptr::null_mut()) };
        let at = |p: *mut u32| p as usize;
        assert_eq!(at(regs::mask(r, 0)), 0x04);
        assert_eq!(at(regs::set(r, 0)), 0x04 + 4 * WORDS);
        assert_eq!(at(regs::status(r, 0)), 0x04 + 8 * WORDS);
        assert_eq!(at(regs::status(r, WORDS - 1)), 0x04 + 12 * WORDS - 4);
        assert_eq!(at(regs::mintdis(r)), 0x04 + 12 * WORDS);
    }

    #[test]
    fn sizes_follow_the_die() {
        assert_eq!(OUTPUTS * INPUTS_PER_OUTPUT, INPUTS);
        #[cfg(not(feature = "mimx952"))]
        assert_eq!((INPUTS, OUTPUTS), (640, 10));
        #[cfg(feature = "mimx952")]
        assert_eq!((INPUTS, OUTPUTS), (768, 12));
    }

    /// Words are indexed from the top: input 0 is the last word's bit 0.
    #[test]
    fn inputs_are_located_from_the_top_word() {
        assert_eq!(locate(0), (WORDS - 1, 1));
        assert_eq!(locate(31), (WORDS - 1, 1 << 31));
        assert_eq!(locate(32), (WORDS - 2, 1));
        // i.MX 95 MSGINTR1, source 246.
        assert_eq!(locate(6), (WORDS - 1, 1 << 6));
        assert_eq!(locate(INPUTS as u16 - 1), (0, 1 << 31));
    }

    #[test]
    #[should_panic(expected = "out of range")]
    fn an_input_past_the_block_is_refused() {
        let _ = locate(INPUTS as u16);
    }

    #[test]
    fn unmasking_touches_only_its_bit() {
        let mut fake = Fake::new();
        let block = fake.block();
        block.set_masked(6, false);
        block.set_masked(40, false);
        assert_eq!(fake.mask(WORDS - 1), 1 << 6);
        assert_eq!(fake.mask(WORDS - 2), 1 << 8);
        block.set_masked(6, true);
        assert_eq!(fake.mask(WORDS - 1), 0);
        assert_eq!(fake.mask(WORDS - 2), 1 << 8);
    }

    #[test]
    fn enabling_an_output_clears_only_its_disable_bit() {
        let mut fake = Fake::new();
        fake.set_mintdis(0x3ff);
        fake.block().enable_output(1);
        assert_eq!(fake.mintdis(), 0x3fd);
    }

    #[test]
    fn forcing_writes_the_set_word() {
        let mut fake = Fake::new();
        let block = fake.block();
        block.set_forced(70, true);
        assert_eq!(fake.set(WORDS - 3), 1 << 6);
        block.set_forced(70, false);
        assert_eq!(fake.set(WORDS - 3), 0);
    }

    /// An output yields its own asserted, unmasked inputs, in order, and none
    /// of another output's.
    #[test]
    fn pending_dispatches_one_output() {
        let mut fake = Fake::new();
        let block = fake.block();
        for input in [6, 70, 127, 128] {
            block.set_masked(input, false);
        }
        // Inputs 6 and 9 asserted (9 is masked), 70 and 127 on output 1,
        // 128 on output 2.
        fake.set_status(WORDS - 1, 1 << 6 | 1 << 9);
        fake.set_status(WORDS - 3, 1 << 6);
        fake.set_status(WORDS - 4, 1 << 31);
        fake.set_status(WORDS - 5, 1);

        let block = fake.block();
        assert_eq!(block.pending(0).collect::<Vec<_>>(), [6]);
        assert_eq!(block.pending(1).collect::<Vec<_>>(), [70, 127]);
        assert_eq!(block.pending(2).collect::<Vec<_>>(), [128]);
        assert!(block.is_pending(6));
        assert!(!block.is_pending(9));
    }

    #[test]
    fn the_last_output_reads_the_first_words() {
        let mut fake = Fake::new();
        let last = OUTPUTS as u8 - 1;
        let input = INPUTS as u16 - 1;
        fake.block().set_masked(input, false);
        fake.set_status(0, 1 << 31);
        assert_eq!(fake.block().pending(last).collect::<Vec<_>>(), [input]);
    }
}
