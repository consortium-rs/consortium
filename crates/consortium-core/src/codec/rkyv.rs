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

//! [`RkyvCodec`] — zero-copy access to an archived message.
//!
//! `rkyv` writes a memory layout rather than a byte stream, so decoding is a
//! validation pass and a pointer cast instead of a deserialization pass.
//! `Decoded<'buf> = &'buf T::Archived`, and the returned reference borrows the
//! receive buffer for as long as it is held: `consortium_core::ipc::Receiver::recv`
//! returns it as `Decoded<'_>`, tied to the receiver's `&mut self`. Choose this codec
//! when messages are large enough that copying them out dominates, and accept that
//! the buffer stays pinned while a message is in use.
//!
//! # Two paths, one type
//!
//! [`RkyvCodec`] is generic over a `SCRATCH` byte budget because its two feature
//! paths need different machinery:
//!
//! | Build            | Serializer              | Decode                                   |
//! | ---------------- | ----------------------- | ---------------------------------------- |
//! | `alloc` enabled  | `AlignedVec` arena      | `rkyv::access` (high-level validator)    |
//! | `alloc` disabled | `SubAllocator<SCRATCH>` | `rkyv::api::low::access` (low-level validator) |
//!
//! Both paths validate the archive with `bytecheck` before handing out the
//! reference, so a corrupt or misaligned frame is an error, never undefined
//! behaviour. The low-level validator keeps no shared-pointer map, which is the only
//! part of validation that needs `alloc`; it rejects `Rc`/`Arc`-style shared
//! pointers, which `IpcSafe` message types cannot contain anyway (`COM-A1`).
//!
//! With `alloc` the serializer grows freely, so any `T: Archive + Serialize` works.
//! Without `alloc` there is nowhere to grow: encoding runs in two `SCRATCH`-sized
//! `MaybeUninit` buffers on the stack, so `SCRATCH` must be chosen to fit the
//! largest message *plus* rkyv's scratch overhead, and an under-sized parameter
//! surfaces as an encode error at runtime, not a compile error.
//!
//! # Limitations
//!
//! - `rkyv` archives are not a stable wire format across `rkyv` versions. Both ends
//!   of a link must be built against the same one.
//! - Archived types are alignment-sensitive; the transport must hand over a buffer
//!   whose start is suitably aligned. A misaligned buffer fails validation.

use crate::codec::{Codec, CodecFor};
use core::fmt;

/// Zero-copy codec over [rkyv](https://docs.rs/rkyv).
///
/// `SCRATCH` is the stack byte budget used for serialization on `no_std` builds
/// (`alloc` disabled); it must cover the largest message plus rkyv's own scratch
/// space. With `alloc` enabled the parameter is unused by encoding, which
/// serializes through a growable `AlignedVec`.
pub struct RkyvCodec<const SCRATCH: usize>;

impl<const SCRATCH: usize> Codec for RkyvCodec<SCRATCH> {
    type Error = rkyv::rancor::Error;
}

#[derive(Debug)]
struct BufferTooSmall;

impl fmt::Display for BufferTooSmall {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("destination buffer is too small")
    }
}

impl core::error::Error for BufferTooSmall {}

fn buffer_too_small() -> rkyv::rancor::Error {
    <rkyv::rancor::Error as rkyv::rancor::Source>::new(BufferTooSmall)
}

#[cfg(feature = "alloc")]
use rkyv::{
    Archive, Serialize,
    api::high::{HighSerializer, HighValidator},
    bytecheck::CheckBytes,
    rancor::Error as RkyvError,
    ser::allocator::ArenaHandle,
    util::AlignedVec,
};

#[cfg(feature = "alloc")]
impl<T, const SCRATCH: usize> CodecFor<T> for RkyvCodec<SCRATCH>
where
    T: Archive + for<'a> Serialize<HighSerializer<AlignedVec, ArenaHandle<'a>, RkyvError>>,
    T::Archived: for<'buf> CheckBytes<HighValidator<'buf, RkyvError>>,
{
    type Decoded<'buf>
        = &'buf T::Archived
    where
        T: 'buf;

    fn encode(msg: &T, buf: &mut [u8]) -> Result<usize, Self::Error> {
        let bytes = rkyv::to_bytes::<RkyvError>(msg)?;
        let len = bytes.len();
        if len > buf.len() {
            crate::log::trace!(
                "rkyv encode needs {} bytes but buffer is {}",
                len,
                buf.len()
            );
            return Err(buffer_too_small());
        }
        buf[..len].copy_from_slice(&bytes);
        Ok(len)
    }

    fn decode<'buf>(buf: &'buf [u8]) -> Result<Self::Decoded<'buf>, Self::Error>
    where
        T: 'buf,
    {
        rkyv::access::<T::Archived, RkyvError>(buf).inspect_err(|_| {
            crate::log::trace!("rkyv access/validation failed on {} bytes", buf.len());
        })
    }
}

#[cfg(not(feature = "alloc"))]
use rkyv::{
    Archive, Serialize,
    api::low::{LowSerializer, LowValidator, to_bytes_in_with_alloc},
    bytecheck::CheckBytes,
    rancor,
    ser::{allocator::SubAllocator, writer::Buffer},
    util::Align,
};

#[cfg(not(feature = "alloc"))]
impl<T, const SCRATCH: usize> CodecFor<T> for RkyvCodec<SCRATCH>
where
    T: Archive + for<'a> Serialize<LowSerializer<Buffer<'a>, SubAllocator<'a>, rancor::Error>>,
    T::Archived: for<'buf> CheckBytes<LowValidator<'buf, rancor::Error>>,
{
    type Decoded<'buf>
        = &'buf T::Archived
    where
        T: 'buf;

    fn encode(msg: &T, buf: &mut [u8]) -> Result<usize, Self::Error> {
        use core::mem::MaybeUninit;
        let mut output = Align([MaybeUninit::<u8>::uninit(); SCRATCH]);
        let mut alloc = [MaybeUninit::<u8>::uninit(); SCRATCH];
        let bytes = to_bytes_in_with_alloc::<_, _, rancor::Error>(
            msg,
            Buffer::from(&mut *output),
            SubAllocator::new(&mut alloc),
        )?;
        let len = bytes.len();
        if len > buf.len() {
            crate::log::trace!(
                "rkyv encode needs {} bytes but buffer is {}",
                len,
                buf.len()
            );
            return Err(buffer_too_small());
        }
        buf[..len].copy_from_slice(&bytes);
        Ok(len)
    }

    fn decode<'buf>(buf: &'buf [u8]) -> Result<Self::Decoded<'buf>, Self::Error>
    where
        T: 'buf,
    {
        rkyv::api::low::access::<T::Archived, rancor::Error>(buf).inspect_err(|_| {
            crate::log::trace!("rkyv access/validation failed on {} bytes", buf.len());
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_archived_value() {
        let msg = 0x1234_5678u32;
        let mut buf = [0u8; 16];

        let len = RkyvCodec::<64>::encode(&msg, &mut buf).expect("encode should fit");
        let decoded =
            <RkyvCodec<64> as CodecFor<u32>>::decode(&buf[..len]).expect("decode should succeed");

        assert_eq!(*decoded, msg);
    }

    #[test]
    fn rejects_buffer_that_is_too_small() {
        let msg = 0x1234_5678u32;
        let mut buf = [0u8; 1];

        assert!(RkyvCodec::<64>::encode(&msg, &mut buf).is_err());
    }

    #[test]
    fn rejects_invalid_archived_bytes() {
        let buf = [0u8; 1];

        assert!(<RkyvCodec<64> as CodecFor<u32>>::decode(&buf).is_err());
    }

    #[test]
    fn rejects_an_invalid_bool() {
        let mut buf = [0u8; 16];
        let len = RkyvCodec::<64>::encode(&true, &mut buf).expect("encode should fit");
        assert_eq!(len, 1);
        // A `bool` archive is valid only as 0 or 1; anything else must fail validation
        // on both feature paths rather than produce an invalid `&bool`.
        buf[0] = 2;

        assert!(<RkyvCodec<64> as CodecFor<bool>>::decode(&buf[..len]).is_err());
    }
}
