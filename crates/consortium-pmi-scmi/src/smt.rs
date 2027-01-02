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

//! The SCMI Shared Memory Transport (SMT) channel.
//!
//! One channel is one window, laid out as the spec (and Linux's `shmem.c`)
//! define it. Every field is a little-endian `u32`:
//!
//! | Offset | Field            | Notes                                         |
//! | ------ | ---------------- | --------------------------------------------- |
//! | 0x00   | reserved         |                                               |
//! | 0x04   | `channel_status` | bit 0 free, bit 1 error                        |
//! | 0x08   | `impStatus`      | NXP check kind when enabled                   |
//! | 0x0c   | `impCrc`         | NXP check over the header and payload         |
//! | 0x10   | `flags`          | bit 0: platform raises a completion interrupt |
//! | 0x14   | `length`         | header + payload bytes                        |
//! | 0x18   | `msg_header`     | [`MessageHeader`](crate::MessageHeader)       |
//! | 0x1c   | `msg_payload`    | request parameters / status + return values   |
//!
//! Ownership passes by the free bit. The agent writes a request only into a free
//! channel, clears the bit to hand it over, and rings; the platform answers in
//! place and sets the bit again. A response's payload opens with the status
//! word, so its return values start at `0x20`.
//!
//! Every access is an aligned 32-bit volatile operation, including payloads in
//! ECC-protected SRAM. The final word of an unaligned payload is zero-padded
//! locally, and only the actual message bytes count toward length and CRC.
//! The region's [`flush`](Region::flush) and
//! [`invalidate`](Region::invalidate) bracket each hand-over, so the channel
//! works in cached and uncached windows alike.

use consortium_core::Region;

/// Offset of `channel_status`.
pub const CHANNEL_STATUS: usize = 0x04;
/// Offset of the NXP implementation-defined check kind.
pub const IMP_STATUS: usize = 0x08;
/// Offset of the NXP implementation-defined checksum.
pub const IMP_CRC: usize = 0x0c;
/// Offset of `flags`.
pub const FLAGS: usize = 0x10;
/// Offset of `length`.
pub const LENGTH: usize = 0x14;
/// Offset of `msg_header`.
pub const MSG_HEADER: usize = 0x18;
/// Offset of `msg_payload`.
pub const MSG_PAYLOAD: usize = 0x1c;

/// `channel_status`: the agent may write the channel.
pub const STATUS_FREE: u32 = 1 << 0;
/// `channel_status`: the platform reported a channel error.
pub const STATUS_ERROR: u32 = 1 << 1;
/// `flags`: ask the platform to signal completion with an interrupt.
pub const FLAG_COMPLETION_IRQ: u32 = 1 << 0;

/// Smallest window that holds the layout plus a response's status word.
pub const MIN_LEN: usize = MSG_PAYLOAD + 4;

/// NXP System Manager's `SM_SMT_CRC_CRC32` identifier.
const CRC32_KIND: u32 = 3;

/// The System Manager's `CRC_Crc32` (`components/crc/sm_crc.c` in imx-sm).
///
/// That is the IEEE CRC32 (reflected polynomial `0xedb88320`, initial value
/// and final XOR `0xffffffff`), computed a nibble at a time from a 16-entry
/// table as the System Manager does. Messages are at most 104 bytes, so the
/// 64-byte table beats a byte- or slice-wise table that would cost 1–16 KiB of
/// controller-core memory.
#[derive(Clone, Copy)]
struct Crc32(u32);

impl Crc32 {
    const TABLE: [u32; 16] = {
        let mut table = [0; 16];
        let mut i = 0;
        while i < 16 {
            let mut crc = i as u32;
            let mut bit = 0;
            while bit < 4 {
                crc = if crc & 1 == 0 {
                    crc >> 1
                } else {
                    (crc >> 1) ^ 0xedb8_8320
                };
                bit += 1;
            }
            table[i] = crc;
            i += 1;
        }
        table
    };

    const fn new() -> Self {
        Self(u32::MAX)
    }

    fn update(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            let mut crc = self.0 ^ u32::from(byte);
            crc = (crc >> 4) ^ Self::TABLE[(crc & 0xf) as usize];
            crc = (crc >> 4) ^ Self::TABLE[(crc & 0xf) as usize];
            self.0 = crc;
        }
    }

    const fn finalize(self) -> u32 {
        !self.0
    }
}

/// The integrity check configured on both ends of the SMT channel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum SmtCheck {
    /// Standard SMT. Leave the implementation-defined fields untouched.
    #[default]
    None,
    /// NXP System Manager's IEEE CRC32 over the header and payload
    /// (polynomial `0x04c11db7`, reflected, initial value and final XOR `0xffffffff`).
    Crc32,
}

/// A region that cannot back an SMT channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum SmtError {
    /// The window is shorter than [`MIN_LEN`].
    TooSmall {
        /// The window's length.
        len: usize,
    },
    /// The window's base is not 4-byte aligned.
    Misaligned,
}

/// A response read back from the channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Response {
    /// The header the platform wrote.
    pub header: u32,
    /// The raw status word.
    pub status: i32,
    /// Bytes of return values the platform wrote (after the status word).
    pub len: usize,
}

/// An SMT channel over a shared-memory window.
pub struct Smt<R> {
    region: R,
    check: SmtCheck,
}

impl<R: Region> Smt<R> {
    /// Use `region` as a standard SMT channel without a check.
    pub fn new(region: R) -> Result<Self, SmtError> {
        Self::with_check(region, SmtCheck::None)
    }

    /// Use `region` as an SMT channel with the platform's configured check.
    pub fn with_check(region: R, check: SmtCheck) -> Result<Self, SmtError> {
        if region.len() < MIN_LEN {
            return Err(SmtError::TooSmall { len: region.len() });
        }
        if !(base(&region) as usize).is_multiple_of(4) {
            return Err(SmtError::Misaligned);
        }
        Ok(Self { region, check })
    }

    /// The window backing this channel.
    pub fn region(&self) -> &R {
        &self.region
    }

    /// Give the window back.
    pub fn into_region(self) -> R {
        self.region
    }

    /// Bytes of request payload the channel holds. Any trailing bytes without
    /// room for a whole word are unusable.
    pub fn payload_capacity(&self) -> usize {
        let complete_words = self.region.len() & !3;
        (complete_words - MSG_PAYLOAD).min(u32::MAX as usize - 4)
    }

    /// The current `channel_status`, after invalidating the window.
    pub fn status(&self) -> u32 {
        self.region.invalidate();
        self.read_u32(CHANNEL_STATUS)
    }

    /// Write a request and hand the channel to the platform.
    ///
    /// The caller has checked the channel is free. `completion_irq` sets the
    /// flag asking the platform to ring back on completion. The window is
    /// flushed before returning, so the caller can ring at once.
    pub fn write_request(
        &mut self,
        header: u32,
        payload: &[u8],
        completion_irq: bool,
    ) -> Result<(), crate::ProtocolError> {
        let capacity = self.payload_capacity();
        if payload.len() > capacity {
            return Err(crate::ProtocolError::RequestTooLarge {
                len: payload.len(),
                capacity,
            });
        }
        // Same order as Linux: take the channel, then fill it.
        self.write_u32(CHANNEL_STATUS, 0);
        self.write_u32(
            FLAGS,
            if completion_irq {
                FLAG_COMPLETION_IRQ
            } else {
                0
            },
        );
        self.write_u32(LENGTH, 4 + payload.len() as u32);
        self.write_u32(MSG_HEADER, header);
        for (i, bytes) in payload.chunks(4).enumerate() {
            let mut word = [0; 4];
            word[..bytes.len()].copy_from_slice(bytes);
            self.write_u32(MSG_PAYLOAD + i * 4, u32::from_le_bytes(word));
        }
        if self.check == SmtCheck::Crc32 {
            let mut crc = Crc32::new();
            crc.update(&header.to_le_bytes());
            crc.update(payload);
            self.write_u32(IMP_STATUS, CRC32_KIND);
            self.write_u32(IMP_CRC, crc.finalize());
        }
        self.region.flush();
        Ok(())
    }

    /// Read the completed response, copying up to `out.len()` return-value bytes
    /// into `out` after any integrity check succeeds. The caller has observed
    /// that the platform freed the channel and ordered reads after that event.
    pub fn read_response(&self, out: &mut [u8]) -> Result<Response, crate::ProtocolError> {
        self.region.invalidate();
        let length = self.read_u32(LENGTH) as usize;
        // header (4) + status (4)
        if length < 8 {
            return Err(crate::ProtocolError::ShortResponse { len: 0 });
        }
        if length - 4 > self.payload_capacity() {
            return Err(crate::ProtocolError::OversizedResponse { len: length });
        }
        let len = length - 8;
        let header = self.read_u32(MSG_HEADER);
        let status = self.read_u32(MSG_PAYLOAD);
        if self.check == SmtCheck::Crc32 {
            self.check_response_crc(header, status, len)?;
        }
        let copy_len = len.min(out.len());
        for (i, chunk) in out[..copy_len].chunks_mut(4).enumerate() {
            let word = self.read_u32(MSG_PAYLOAD + 4 + i * 4).to_le_bytes();
            chunk.copy_from_slice(&word[..chunk.len()]);
        }
        Ok(Response {
            header,
            status: status as i32,
            len,
        })
    }

    fn check_response_crc(
        &self,
        header: u32,
        status: u32,
        len: usize,
    ) -> Result<(), crate::ProtocolError> {
        use crate::ProtocolError;

        let kind = self.read_u32(IMP_STATUS);
        if kind != CRC32_KIND {
            return Err(ProtocolError::SmtCheckMismatch { received: kind });
        }
        let mut crc = Crc32::new();
        crc.update(&header.to_le_bytes());
        crc.update(&status.to_le_bytes());
        for offset in (0..len).step_by(4) {
            let word = self.read_u32(MSG_PAYLOAD + 4 + offset).to_le_bytes();
            crc.update(&word[..(len - offset).min(4)]);
        }
        let calculated = crc.finalize();
        let received = self.read_u32(IMP_CRC);
        if calculated != received {
            return Err(ProtocolError::SmtCrcMismatch {
                received,
                calculated,
            });
        }
        Ok(())
    }

    fn read_u32(&self, offset: usize) -> u32 {
        assert!(offset + 4 <= self.region.len() && offset.is_multiple_of(4));
        let ptr = base(&self.region).wrapping_add(offset).cast::<u32>();
        // SAFETY: the assertion keeps the whole word inside the window, and the
        // constructor checked that the base is 4-aligned, so `ptr` is aligned
        // and inside memory `Region` guarantees valid for reads.
        u32::from_le(unsafe { ptr.read_volatile() })
    }

    fn write_u32(&mut self, offset: usize, value: u32) {
        assert!(offset + 4 <= self.region.len() && offset.is_multiple_of(4));
        let ptr = base(&self.region).wrapping_add(offset).cast::<u32>();
        // SAFETY: as in `read_u32`; `Region` guarantees the window is valid for
        // writes, and `&mut self` makes this the only agent-side writer.
        unsafe { ptr.write_volatile(value.to_le()) }
    }
}

fn base<R: Region>(region: &R) -> *mut u8 {
    // SAFETY: `Region::as_ptr` only obliges the caller to stay within `len`
    // bytes, which every accessor above checks before dereferencing.
    unsafe { region.as_ptr() }
}

#[cfg(test)]
mod tests {
    use core::cell::{Cell, UnsafeCell};

    use super::*;

    struct TrackingRegion {
        words: UnsafeCell<[u32; 11]>,
        accesses: Cell<usize>,
    }

    impl Region for TrackingRegion {
        unsafe fn as_ptr(&self) -> *mut u8 {
            self.accesses.set(self.accesses.get() + 1);
            self.words.get().cast()
        }

        fn len(&self) -> usize {
            43
        }

        fn flush(&self) {}

        fn invalidate(&self) {}

        fn is_coherent(&self) -> bool {
            true
        }
    }

    fn crc32(bytes: &[u8]) -> u32 {
        let mut crc = Crc32::new();
        crc.update(bytes);
        crc.finalize()
    }

    #[test]
    fn crc32_matches_the_system_manager() {
        // Computed by the pinned imx-sm `CRC_Crc32` in components/crc/sm_crc.c.
        // The last two are a BASE request with a five-byte payload and its reply.
        assert_eq!(crc32(b""), 0);
        assert_eq!(crc32(b"a"), 0xe8b7_be43);
        assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
        assert_eq!(
            crc32(&[0x00, 0x40, 0, 0, 0x11, 0x22, 0x33, 0x44, 0x55]),
            0x3116_7b77
        );
        assert_eq!(
            crc32(&[0x00, 0x40, 0, 0, 0, 0, 0, 0, 0x11, 0x22, 0x33, 0x44, 0x55]),
            0xc195_5c46
        );
        // Split updates fold the same way as one.
        let mut split = Crc32::new();
        split.update(b"1234");
        split.update(b"56789");
        assert_eq!(split.finalize(), 0xcbf4_3926);
    }

    #[test]
    fn smt_accesses_one_word_at_a_time_and_preserves_unchecked_fields() {
        let mut smt = Smt::new(TrackingRegion {
            words: UnsafeCell::new([u32::MAX; 11]),
            accesses: Cell::new(0),
        })
        .unwrap();
        assert_eq!(smt.payload_capacity(), 12);
        smt.region.accesses.set(0);
        smt.write_request(9, &[1, 2, 3, 4, 5], false).unwrap();
        // The region sees one pointer lookup per volatile operation. Four
        // field stores and two payload stores cover this odd-length request.
        assert_eq!(smt.region.accesses.get(), 6);
        let words = smt.region.words.get_mut();
        assert_eq!(words[IMP_STATUS / 4], u32::MAX);
        assert_eq!(words[IMP_CRC / 4], u32::MAX);
        assert_eq!(words[MSG_PAYLOAD / 4].to_ne_bytes(), [1, 2, 3, 4]);
        assert_eq!(words[MSG_PAYLOAD / 4 + 1].to_ne_bytes(), [5, 0, 0, 0]);
        assert_eq!(words[MSG_PAYLOAD / 4 + 2], u32::MAX);

        words[LENGTH / 4] = 13u32.to_le();
        words[CHANNEL_STATUS / 4] = STATUS_FREE.to_le();
        words[MSG_PAYLOAD / 4] = 0;
        words[MSG_PAYLOAD / 4 + 1] = u32::from_ne_bytes([1, 2, 3, 4]);
        words[MSG_PAYLOAD / 4 + 2] = u32::from_ne_bytes([5, 0xff, 0xff, 0xff]);
        smt.region.accesses.set(0);
        let mut out = [0xa5; 8];
        assert_eq!(
            smt.read_response(&mut out),
            Ok(Response {
                header: 9,
                status: 0,
                len: 5
            })
        );
        // Length, header, status, and two complete payload loads.
        assert_eq!(smt.region.accesses.get(), 5);
        assert_eq!(out, [1, 2, 3, 4, 5, 0xa5, 0xa5, 0xa5]);
    }
}
