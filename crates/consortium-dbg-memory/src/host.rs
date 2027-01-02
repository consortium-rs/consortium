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

//! A-core shared-memory reader for the CDBG debug ring.
//!
//! The caller (A-core runtime or board integration) maps the MCU's debug SRAM region
//! and passes the base pointer and length to [`HostRing::from_raw_parts`].  This module
//! does not perform any mapping itself.
//!
//! [`HostRing`] is the allocating convenience over [`RingReader`]: it validates the
//! ring the same way and takes frames through the same
//! [`try_recv`](TryRecvTransport::try_recv), returning each as a `Vec`.
#![cfg(feature = "host")]

use consortium_core::{TryError, TryRecvTransport, UncachedRegion};

use crate::{
    breadcrumb::Breadcrumb,
    descriptor::{Descriptor, MAX_FRAME_LEN},
    ring::{RingError, RingReader},
};

/// Errors produced by the A-core host reader.
#[derive(thiserror::Error, Debug)]
pub enum HostError {
    /// CDBG magic bytes did not match the expected `b"CDBG"` value.
    #[error("CDBG magic mismatch")]
    MagicMismatch,
    /// The i.MX 93 secure stage's progress marker stands where the `CDBG` header
    /// belongs. It is an error only if it stays: the stage writes one on every start.
    #[error("{0}")]
    SecureStage(Breadcrumb),
    /// CDBG version field did not match the expected version.
    #[error("CDBG version mismatch")]
    VersionMismatch,
    /// Descriptor `capacity` field is incompatible with the mapped region length.
    #[error("descriptor capacity {descriptor} exceeds mapped length {mapped}")]
    CapacityMismatch {
        /// Capacity recorded in the descriptor (0 when the region is too small to hold a header).
        descriptor: u16,
        /// Number of bytes that were actually mapped.
        mapped: usize,
    },
    /// A ring pointer lies outside the valid `[DATA_START, capacity)` range.
    #[error("ring pointer {ptr} is out of bounds (capacity {capacity})")]
    PointerOutOfBounds {
        /// The offending pointer value.
        ptr: u16,
        /// The descriptor's stated capacity.
        capacity: u16,
    },
    /// The ring became inconsistent after it was opened (a cursor or capacity the
    /// writer left out of range).
    #[error("{0}")]
    Ring(RingError),
}

impl From<RingError> for HostError {
    fn from(error: RingError) -> Self {
        match error {
            RingError::MagicMismatch => Self::MagicMismatch,
            RingError::VersionMismatch => Self::VersionMismatch,
            RingError::CapacityMismatch { descriptor, mapped } => {
                Self::CapacityMismatch { descriptor, mapped }
            }
            RingError::PointerOutOfBounds { ptr, capacity } => {
                Self::PointerOutOfBounds { ptr, capacity }
            }
            other => Self::Ring(other),
        }
    }
}

/// A-core reader over an already-mapped CDBG debug ring.
///
/// Only the A-core process modifies `read_ptr`; the MCU only writes `write_ptr` and
/// packet data. The mapping is treated as uncached, as UIO maps it.
pub struct HostRing {
    reader: RingReader<UncachedRegion>,
}

impl HostRing {
    /// Wraps an already-mapped CDBG debug region.
    ///
    /// Reads the descriptor at `base` and validates the CDBG magic, version, capacity
    /// against `len`, and both ring pointers before returning.
    ///
    /// # Safety
    /// - `base` must be valid for reads and writes for at least `len` bytes.
    /// - No other code may write to `read_ptr` (descriptor offset `0x08`) for the
    ///   lifetime of the returned `HostRing`.
    pub unsafe fn from_raw_parts(base: *mut u8, len: usize) -> Result<Self, HostError> {
        consortium_core::log::trace!(
            "HostRing::from_raw_parts(base = {:#x}, len = {:#x})",
            base as usize,
            len
        );
        // SAFETY: the caller guarantees `base` is valid for reads and writes for `len`
        // bytes while the ring lives.
        let region = unsafe { UncachedRegion::new(base, len) };
        // SAFETY: the caller guarantees no other code writes `read_ptr`, so this is
        // the ring's only reader.
        let reader = unsafe { RingReader::new(region) }
            // SAFETY: the caller guarantees `base` is valid for reads of `len` bytes.
            .map_err(|error| unsafe { explain(error, base, len) })?;
        let desc = reader.snapshot();
        consortium_core::log::trace!(
            "HostRing::from_raw_parts: descriptor capacity = {:#x}, read_ptr = {:#x}, write_ptr = {:#x}",
            desc.capacity,
            desc.read_ptr,
            desc.write_ptr
        );
        Ok(Self { reader })
    }

    /// Returns the number of bytes in the mapped region supplied at construction time.
    pub fn mapped_len(&self) -> usize {
        use consortium_core::Region;
        self.reader.region().len()
    }

    /// Returns a point-in-time snapshot of the descriptor fields read from shared memory.
    pub fn snapshot(&self) -> Descriptor {
        self.reader.snapshot()
    }

    /// Returns the next available packet payload, or `Ok(None)` when the ring is empty.
    pub fn read_packet(&mut self) -> Result<Option<Vec<u8>>, HostError> {
        let mut buf = [0u8; MAX_FRAME_LEN];
        match self.reader.try_recv(&mut buf) {
            Ok(len) => Ok(Some(buf[..len].to_vec())),
            Err(TryError::WouldBlock) => Ok(None),
            Err(TryError::Fail(error)) => Err(self.explain(error)),
        }
    }

    /// Drains the packets that were in the ring when the call began, returning them
    /// in arrival order.
    ///
    /// Bounded by one snapshot of the writer's cursor ([`RingReader::drain`]):
    /// packets the firmware appends meanwhile are left for the next call, so a
    /// writer that keeps up with the reader cannot hold the caller here.
    pub fn drain_packets(&mut self) -> Result<Vec<Vec<u8>>, HostError> {
        let mut packets = Vec::new();
        self.reader
            .drain(|packet| packets.push(packet.to_vec()))
            .map_err(|error| self.explain(error))?;
        Ok(packets)
    }

    /// A fault in a secure service overwrites the header of a ring already open.
    fn explain(&self, error: RingError) -> HostError {
        use consortium_core::Region;
        let region = self.reader.region();
        // SAFETY: the region is valid for its length while the ring lives.
        unsafe { explain(error, crate::ring::base(region), region.len()) }
    }
}

/// Reports the secure stage's breadcrumb, if one is there, instead of what it did to
/// the ring's header.
///
/// # Safety
/// `base` must be valid for reads of `len` bytes.
unsafe fn explain(error: RingError, base: *const u8, len: usize) -> HostError {
    // SAFETY: forwarded to the caller.
    match unsafe { Breadcrumb::read(base, len) } {
        Some(breadcrumb) => HostError::SecureStage(breadcrumb),
        None => error.into(),
    }
}
