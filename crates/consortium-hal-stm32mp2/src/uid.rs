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

//! The device's 96-bit unique ID (SUP-D2).
//!
//! STM32MP2 keeps the ID in OTP words 5 to 7, which the BSEC shadows at boot into its
//! fuse value registers (`BSEC_FVRw`, word *w* at offset `4 * w`). `uid` reads those
//! three registers, after checking each word's valid flag (`BSEC_OTPVLDRx`), with the
//! BSEC clock claimed for the duration. The word numbers are U-Boot's
//! `BSEC_OTP_SERIAL` for STM32MP21/23/25 (`arch/arm/mach-stm32mp/include/mach/stm32.h`),
//! and [`Uid::serial`] prints them as U-Boot's `serial#` does, so firmware and Linux
//! name a board the same way.
//!
//! The registers must be readable from this core's security state. That is the boot
//! firmware's BSEC and RIF configuration, as for any other resource this core did not
//! claim itself. A denied access does not fault this core: RIF raises an illegal
//! access (IAC) instead, and ST's OP-TEE panics on it and resets the SoC. On the
//! STM32MP257F-DK's OpenSTLinux image the M33 is denied BSEC (IAC ID 177,
//! 2026-12-21), so call this only on a board whose boot firmware grants it.

/// First OTP word of the unique ID.
pub const FIRST_WORD: usize = 5;

/// Number of OTP words in the unique ID.
pub const WORDS: usize = 3;

/// Byte offset of `BSEC_FVRw` (the shadowed value of fuse word *w*) for word 0.
#[cfg_attr(not(all(target_arch = "arm", target_os = "none")), allow(dead_code))]
const FVR: usize = 0x000;

/// Byte offset of `BSEC_OTPVLDRx`, one valid flag per shadowed word.
#[cfg_attr(not(all(target_arch = "arm", target_os = "none")), allow(dead_code))]
const OTPVLDR: usize = 0x8c0;

/// The device's unique ID: OTP words 5, 6 and 7, in that order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Uid([u32; WORDS]);

impl Uid {
    /// An ID from its three OTP words, first word first.
    pub const fn from_words(words: [u32; WORDS]) -> Self {
        Self(words)
    }

    /// The three OTP words, first word first.
    pub const fn words(&self) -> [u32; WORDS] {
        self.0
    }

    /// The ID as twelve bytes: each word little-endian, first word first.
    pub fn to_bytes(&self) -> [u8; 4 * WORDS] {
        let mut bytes = [0; 4 * WORDS];
        for (chunk, word) in bytes.chunks_exact_mut(4).zip(self.0) {
            chunk.copy_from_slice(&word.to_le_bytes());
        }
        bytes
    }

    /// The ID as 24 upper-case hex digits, each word most significant digit first:
    /// the `serial#` U-Boot derives from the same words (`%08X%08X%08X`).
    pub fn serial(&self) -> [u8; 8 * WORDS] {
        const HEX: &[u8; 16] = b"0123456789ABCDEF";
        let mut out = [0; 8 * WORDS];
        for (digits, word) in out.chunks_exact_mut(8).zip(self.0) {
            for (index, digit) in digits.iter_mut().enumerate() {
                *digit = HEX[((word >> (28 - 4 * index)) & 0xf) as usize];
            }
        }
        out
    }
}

/// Why `uid` could not read the ID.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Error {
    /// The BSEC clock claim was refused.
    Claim(crate::hal::claim::ClaimError),
    /// The BSEC has no valid shadow of this OTP word (not programmed, or not loaded).
    NotShadowed(usize),
}

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Claim(error) => write!(f, "BSEC clock claim refused: {error:?}"),
            Self::NotShadowed(word) => write!(f, "OTP word {word} has no valid shadow"),
        }
    }
}

impl core::error::Error for Error {}

/// Read the unique ID from the BSEC.
///
/// Claims the BSEC clock for the read and releases it afterwards; the RIF has no
/// entry for the BSEC, so there is no compartment check to make.
#[cfg(all(target_arch = "arm", target_os = "none"))]
pub fn uid() -> Result<Uid, Error> {
    let _claim = crate::claim::enable::<crate::peripherals::BSEC>().map_err(Error::Claim)?;
    // SAFETY: `BSEC_BASE` is this chip's BSEC register block from the generated chip
    // map, and its clock is held by `_claim`; the reads are aligned 32-bit loads of
    // read-only status and shadow registers.
    unsafe { read(crate::chip::BSEC_BASE as *const u32) }
}

/// Read the ID from a BSEC register block at `base`.
///
/// # Safety
///
/// `base` must point to a BSEC register block (or an image of one) that is readable
/// with aligned 32-bit volatile loads up to `OTPVLDRx` for the ID's words.
#[cfg_attr(not(all(target_arch = "arm", target_os = "none")), allow(dead_code))]
unsafe fn read(base: *const u32) -> Result<Uid, Error> {
    let mut words = [0; WORDS];
    for (index, word) in words.iter_mut().enumerate() {
        let otp = FIRST_WORD + index;
        // SAFETY: the caller guarantees the block covers `OTPVLDRx` for `otp`.
        let valid = unsafe {
            base.wrapping_add((OTPVLDR + 4 * (otp / 32)) / 4)
                .read_volatile()
        };
        if valid & (1 << (otp % 32)) == 0 {
            return Err(Error::NotShadowed(otp));
        }
        // SAFETY: the caller guarantees the block covers `BSEC_FVRw` for `otp`.
        *word = unsafe { base.wrapping_add((FVR + 4 * otp) / 4).read_volatile() };
    }
    Ok(Uid(words))
}

#[cfg(test)]
mod tests {
    use super::{Error, FIRST_WORD, Uid, read};

    /// A BSEC register image covering the value and valid registers.
    fn image(valid: u32) -> [u32; 0x900 / 4] {
        let mut image = [0; 0x900 / 4];
        image[FIRST_WORD..FIRST_WORD + 3].copy_from_slice(&[0x0012_3456, 0x89ab_cdef, 0x0000_00a5]);
        image[0x8c0 / 4] = valid;
        image
    }

    #[test]
    fn reads_words_five_to_seven_when_shadowed() {
        let image = image(0b1110_0000);
        // SAFETY: the image covers every register the read touches.
        let uid = unsafe { read(image.as_ptr()) }.unwrap();
        assert_eq!(uid.words(), [0x0012_3456, 0x89ab_cdef, 0x0000_00a5]);
        assert_eq!(&uid.serial(), b"0012345689ABCDEF000000A5");
        assert_eq!(uid.to_bytes()[..5], [0x56, 0x34, 0x12, 0x00, 0xef]);
    }

    #[test]
    fn refuses_a_word_without_a_valid_shadow() {
        let image = image(0b1010_0000);
        // SAFETY: the image covers every register the read touches.
        assert_eq!(unsafe { read(image.as_ptr()) }, Err(Error::NotShadowed(6)));
    }

    #[test]
    fn serial_pads_each_word_to_eight_digits() {
        assert_eq!(
            &Uid::from_words([0, 1, u32::MAX]).serial(),
            b"0000000000000001FFFFFFFF"
        );
    }
}
