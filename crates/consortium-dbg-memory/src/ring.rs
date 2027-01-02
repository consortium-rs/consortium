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

//! The `CDBG` ring as a Consortium transport.
//!
//! A log ring is the simplest memory-backed link there is: one writer (firmware),
//! one reader (the host), no doorbell, and a hand-off that never waits — a frame
//! either fits in the ring or is dropped with [`Flags::Overflow`] latched. That is
//! exactly `consortium-core`'s non-waiting pair, so the ring implements it:
//!
//! - [`RingWriter`] is a [`TrySendTransport`]: [`try_send`](TrySendTransport::try_send)
//!   appends one frame, or reports [`TryError::WouldBlock`] when the reader has not
//!   yet freed enough room. It never waits, so the `defmt` logger and the panic
//!   handler can call it; the runtime logger
//!   writes every frame through it.
//! - [`RingReader`] is a [`TryRecvTransport`]: [`try_recv`](TryRecvTransport::try_recv)
//!   copies the next frame into a caller buffer, allocation-free, so a `no_std`
//!   reader works as well as the host's [`HostRing`](crate::host::HostRing), which
//!   is built on it.
//!
//! With no doorbell there is nothing to park on; a reader that wants to wait polls,
//! or spins with `consortium_core::wait::spin_until`.
//!
//! Both sides keep the ring's descriptor discipline: the writer only writes
//! `write_ptr`, `capacity`, `flags` and packet data; the reader only writes
//! `read_ptr` and each packet's consumed bit.
//!
//! # Coherent regions only
//!
//! That discipline holds only on a coherent mapping. The `CDBG` layout packs
//! writer-owned and reader-owned fields into the same cache lines — `write_ptr`,
//! `read_ptr` and `flags` sit in one 16-byte descriptor, and each packet's consumed
//! bit shares a line with writer-owned payload. Cache maintenance cannot keep them
//! apart: a clean writes back the *whole* line, so each side's flush would overwrite
//! the other's latest update with its own stale copy. Both ends therefore refuse a
//! region that reports [`is_coherent`](Region::is_coherent) `false`
//! ([`RingError::NonCoherentRegion`]), such as a
//! [`CachedRegion`](consortium_core::CachedRegion). Supporting cached peers would
//! need the independently written state on separate cache lines — a `CDBG` format
//! change.

use consortium_core::{
    Region, TransportError, TryError, TryRecvTransport, TrySendTransport,
    descriptor::DescriptorHeaderError,
};

use crate::{
    descriptor::{
        DESCRIPTOR_SIZE, Descriptor, FLAGS_OFFSET, Flags, MAGIC, MAX_FRAME_LEN, ReadOutcome,
        VERSION,
    },
    packet::PACKET_HEADER_SIZE,
    utils::wv_u16,
};

/// Why a ring could not be opened, or a frame could not be moved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RingError {
    /// The writer is clearing the previous run.
    Initializing,
    /// The reader has resynchronized to a new firmware run. Retry to read its first frame.
    Restarted { previous: u16, current: u16 },
    /// The region does not start with the `CDBG` magic.
    MagicMismatch,
    /// The descriptor is a `CDBG` version this crate cannot read.
    VersionMismatch,
    /// The descriptor's `capacity` does not fit the region.
    CapacityMismatch {
        /// Capacity recorded in the descriptor (0 when the region is too small to
        /// hold a descriptor at all).
        descriptor: u16,
        /// The region's length.
        mapped: usize,
    },
    /// A ring cursor lies outside `[DATA_START, capacity)`.
    PointerOutOfBounds {
        /// The offending cursor.
        ptr: u16,
        /// The descriptor's capacity.
        capacity: u16,
    },
    /// A region to initialize is too short for a descriptor and one frame, or
    /// longer than a `u16` capacity can describe.
    RegionLength {
        /// The region's length.
        len: usize,
    },
    /// The frame can never fit: it is longer than one packet carries, or than the
    /// ring's data area. It was dropped and [`Flags::Overflow`] latched.
    FrameTooLarge {
        /// The frame's length.
        len: usize,
        /// The longest frame this ring accepts.
        max: usize,
    },
    /// The next frame is longer than the receive buffer; it was left unread.
    BufferTooSmall {
        /// The buffer's length.
        len: usize,
        /// The frame's length.
        needed: usize,
    },
    /// The writer latched [`Flags::Error`]; the ring accepts no more frames.
    Faulted,
    /// The region is not cache-coherent. The `CDBG` layout shares cache lines
    /// between writer- and reader-owned fields, so it needs a coherent mapping.
    NonCoherentRegion,
}

impl core::fmt::Display for RingError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Initializing => f.write_str("ring initializing"),
            Self::Restarted { previous, current } => {
                write!(f, "firmware restarted (epoch {previous} → {current})")
            }
            Self::MagicMismatch => f.write_str("CDBG magic mismatch"),
            Self::VersionMismatch => f.write_str("CDBG version mismatch"),
            Self::CapacityMismatch { descriptor, mapped } => write!(
                f,
                "descriptor capacity {descriptor} exceeds mapped length {mapped}"
            ),
            Self::PointerOutOfBounds { ptr, capacity } => write!(
                f,
                "ring pointer {ptr} is out of bounds (capacity {capacity})"
            ),
            Self::RegionLength { len } => write!(f, "a {len}-byte region cannot hold a ring"),
            Self::FrameTooLarge { len, max } => {
                write!(f, "a {len}-byte frame exceeds the ring's {max}-byte limit")
            }
            Self::BufferTooSmall { len, needed } => {
                write!(f, "a {needed}-byte frame does not fit a {len}-byte buffer")
            }
            Self::Faulted => f.write_str("the ring writer latched an error"),
            Self::NonCoherentRegion => f.write_str("a CDBG ring needs a cache-coherent region"),
        }
    }
}

impl core::error::Error for RingError {}

/// Refuse a region whose cache maintenance would let the two sides overwrite each
/// other's fields (see the module docs).
fn require_coherent<R: Region>(region: &R) -> Result<(), RingError> {
    if region.is_coherent() {
        Ok(())
    } else {
        Err(RingError::NonCoherentRegion)
    }
}

/// Read and validate the descriptor at the start of `region`.
///
/// Checks that the region is coherent, the magic, the version, that `capacity`
/// fits the region, and that both cursors lie in the data area — so every later
/// cursor dereference stays inside the region.
pub(crate) fn validate<R: Region>(region: &R) -> Result<Descriptor, RingError> {
    require_coherent(region)?;
    let len = region.len();
    if len < DESCRIPTOR_SIZE {
        return Err(RingError::CapacityMismatch {
            descriptor: 0,
            mapped: len,
        });
    }
    // SAFETY: the region is valid for `len >= DESCRIPTOR_SIZE` bytes.
    let epoch = unsafe { crate::utils::rv_u16(base(region), crate::descriptor::EPOCH_OFFSET) };
    core::sync::atomic::fence(core::sync::atomic::Ordering::Acquire);
    // SAFETY: the size check covers every descriptor field.
    let desc = unsafe { Descriptor::from_raw_ptr(base(region)) };
    desc.header.check(MAGIC, VERSION).map_err(|e| match e {
        DescriptorHeaderError::BadVersion(..) => RingError::VersionMismatch,
        _ => RingError::MagicMismatch,
    })?;
    if epoch == 0 || epoch != desc.epoch {
        return Err(RingError::Initializing);
    }
    if desc.capacity as usize > len {
        return Err(RingError::CapacityMismatch {
            descriptor: desc.capacity,
            mapped: len,
        });
    }
    let data_start = DESCRIPTOR_SIZE as u16;
    for ptr in [desc.read_ptr, desc.write_ptr] {
        if ptr < data_start || ptr >= desc.capacity {
            return Err(RingError::PointerOutOfBounds {
                ptr,
                capacity: desc.capacity,
            });
        }
    }
    Ok(desc)
}

pub(crate) fn base<R: Region>(region: &R) -> *mut u8 {
    // SAFETY: `Region::as_ptr` only obliges the caller to stay within `len` bytes;
    // every access below is bounded by a descriptor `capacity` checked against it.
    unsafe { region.as_ptr() }
}

/// The longest frame a ring of `capacity` bytes accepts.
fn max_frame(capacity: u16) -> usize {
    (capacity as usize)
        .saturating_sub(DESCRIPTOR_SIZE + PACKET_HEADER_SIZE)
        .min(MAX_FRAME_LEN)
}

/// The firmware end of a `CDBG` ring: appends frames, never waits.
pub struct RingWriter<R> {
    region: R,
    capacity: u16,
}

impl<R: Region> RingWriter<R> {
    /// Reset `region` to a fresh, empty ring and write into it.
    ///
    /// Debug SRAM often survives a warm reset, so the data area is zeroed before the
    /// cursors are parked: a stale packet header that still parses as valid would
    /// otherwise read as unread data and refuse the first real frames.
    ///
    /// # Safety
    ///
    /// This must be the ring's only writer for as long as it lives: two writers
    /// would race on `write_ptr` and the packet data.
    pub unsafe fn init(region: R) -> Result<Self, RingError> {
        require_coherent(&region)?;
        let len = region.len();
        let Ok(capacity) = u16::try_from(len) else {
            return Err(RingError::RegionLength { len });
        };
        if max_frame(capacity) == 0 {
            return Err(RingError::RegionLength { len });
        }
        let base = base(&region);
        // Publish zero while the old data and both cursors are being reset.
        let mut desc = Descriptor::new(capacity);
        // SAFETY: max_frame checked that the descriptor fits the mapping.
        let previous = unsafe { crate::utils::rv_u16(base, crate::descriptor::EPOCH_OFFSET) };
        desc.epoch = previous.wrapping_add(1).max(1);
        // SAFETY: the sole writer owns this word in the validated header.
        unsafe { crate::utils::wv_u16(base, crate::descriptor::EPOCH_OFFSET, 0) };
        core::sync::atomic::fence(core::sync::atomic::Ordering::Release);
        for offset in DESCRIPTOR_SIZE..len {
            // SAFETY: `offset < len`, inside the region; a byte volatile store has no
            // alignment requirement and is valid for device or normal memory.
            #[allow(clippy::multiple_unsafe_ops_per_block)]
            unsafe {
                base.add(offset).write_volatile(0)
            };
        }
        // SAFETY: a fresh descriptor parks both cursors at the data start and clears
        // every flag; `len >= DESCRIPTOR_SIZE` was checked through `max_frame`.
        unsafe { desc.write_to_raw_ptr(base) };
        Ok(Self { region, capacity })
    }

    /// Continue writing into the ring already in `region`, after validating it.
    ///
    /// # Safety
    ///
    /// As for [`init`](Self::init): this must be the ring's only writer.
    pub unsafe fn attach(region: R) -> Result<Self, RingError> {
        let capacity = validate(&region)?.capacity;
        Ok(Self { region, capacity })
    }

    /// The region back.
    pub fn into_region(self) -> R {
        self.region
    }

    /// A point-in-time copy of the descriptor.
    pub fn snapshot(&self) -> Descriptor {
        // SAFETY: the descriptor was validated or written at construction.
        unsafe { Descriptor::from_raw_ptr(base(&self.region)) }
    }

    /// Indicate that the logger is staging a frame.
    pub fn set_writing(&mut self, writing: bool) {
        let mut desc = self.snapshot();
        desc.flags.set(Flags::Writing, writing);
        // SAFETY: the flags word is writer-owned and inside the descriptor.
        unsafe { wv_u16(base(&self.region), FLAGS_OFFSET, desc.flags.bits()) };
    }

    /// Latch overflow even if the encoder rejected a frame before submission.
    pub fn mark_overflow(&mut self) {
        let mut desc = self.snapshot();
        desc.flags.insert(Flags::Overflow);
        // SAFETY: the flags word is writer-owned and inside the descriptor.
        unsafe { wv_u16(base(&self.region), FLAGS_OFFSET, desc.flags.bits()) };
    }

    /// Latch [`Flags::Panic`], keeping every other flag, so the reader can tell a
    /// crash from a clean end of stream.
    pub fn mark_panic(&mut self) {
        let mut desc = self.snapshot();
        desc.flags.insert(Flags::Panic);
        // SAFETY: the flags word is writer-owned and inside the descriptor.
        unsafe { wv_u16(base(&self.region), FLAGS_OFFSET, desc.flags.bits()) };
    }
}

impl<R: Region> TransportError for RingWriter<R> {
    type Error = RingError;
}

/// Appends one frame as one packet.
///
/// - `Ok`: the frame is in the ring and [`Flags::Overflow`] is cleared.
/// - [`TryError::WouldBlock`]: the ring is full of unread frames; the frame was
///   dropped and `Overflow` latched. A later attempt succeeds once the reader
///   drains.
/// - [`RingError::FrameTooLarge`]: the frame can never fit; dropped, `Overflow`
///   latched.
/// - [`RingError::Faulted`]: the writer latched [`Flags::Error`]; nothing written.
///
/// Logs nothing: it runs inside the `defmt` logger, which must not re-enter
/// `defmt`.
impl<R: Region> TrySendTransport for RingWriter<R> {
    fn try_send(&mut self, frame: &[u8]) -> Result<(), TryError<RingError>> {
        let base = base(&self.region);
        // SAFETY: the descriptor was validated or written at construction.
        let mut desc = unsafe { Descriptor::from_raw_ptr(base) };
        if desc.flags.contains(Flags::Error) {
            return Err(TryError::Fail(RingError::Faulted));
        }
        // `capacity` is this writer's own field, so a different value means the ring
        // was re-initialized underneath it; never trust it past the region.
        if desc.capacity != self.capacity {
            return Err(TryError::Fail(RingError::CapacityMismatch {
                descriptor: desc.capacity,
                mapped: self.region.len(),
            }));
        }
        // SAFETY: `base` owns this descriptor's ring, `capacity` bytes long and
        // inside the region (checked at construction).
        let wrote = unsafe { desc.write_one_frame(base, frame) };
        if wrote {
            return Ok(());
        }
        let max = self.max_send_size();
        if frame.len() > max {
            Err(TryError::Fail(RingError::FrameTooLarge {
                len: frame.len(),
                max,
            }))
        } else {
            Err(TryError::WouldBlock)
        }
    }

    fn max_send_size(&self) -> usize {
        max_frame(self.capacity)
    }
}

/// The reading end of a `CDBG` ring: takes frames, never waits, never allocates.
pub struct RingReader<R> {
    epoch: u16,
    region: R,
}

impl<R: Region> RingReader<R> {
    /// Read the ring in `region`, after validating its descriptor.
    ///
    /// # Safety
    ///
    /// This must be the ring's only reader for as long as it lives: two readers
    /// would race on `read_ptr`.
    pub unsafe fn new(region: R) -> Result<Self, RingError> {
        let epoch = validate(&region)?.epoch;
        Ok(Self { region, epoch })
    }

    /// The region back.
    pub fn into_region(self) -> R {
        self.region
    }

    /// The region this reader reads.
    pub fn region(&self) -> &R {
        &self.region
    }

    /// A point-in-time copy of the descriptor.
    pub fn snapshot(&self) -> Descriptor {
        // SAFETY: the descriptor was validated at construction.
        unsafe { Descriptor::from_raw_ptr(base(&self.region)) }
    }

    /// A snapshot whose writer-written fields still keep reads inside the region.
    ///
    /// The writer owns `capacity` and the reader owns `read_ptr`, but both live in
    /// memory the other core can write: re-check them on every attempt so a
    /// misbehaving writer cannot steer a read outside the region.
    fn checked_snapshot(&mut self) -> Result<Descriptor, RingError> {
        let desc = validate(&self.region)?;
        if self.epoch != desc.epoch {
            let previous = core::mem::replace(&mut self.epoch, desc.epoch);
            // A read in progress during reset may have committed its old cursor
            // after the writer reset it. This is the only reader of the new run.
            // SAFETY: validate checked the header and this handle owns read_ptr.
            unsafe {
                crate::utils::wv_u16(
                    base(&self.region),
                    crate::descriptor::READ_PTR_OFFSET,
                    DESCRIPTOR_SIZE as u16,
                )
            };
            return Err(RingError::Restarted {
                previous,
                current: desc.epoch,
            });
        }
        Ok(desc)
    }

    /// Take every frame that was in the ring when the call began, handing each to
    /// `on_frame`, and return how many there were.
    ///
    /// The batch is bounded by one snapshot of `write_ptr`: frames the writer
    /// appends while the drain runs wait for the next call. A drain that chased the
    /// live cursor could run for as long as the writer kept up, starving whatever
    /// the caller does between drains (decoding, emitting, checking for shutdown).
    /// Allocation-free; a frame is never longer than
    /// [`MAX_FRAME_LEN`].
    pub fn drain(&mut self, mut on_frame: impl FnMut(&[u8])) -> Result<usize, RingError> {
        let mut desc = self.checked_snapshot()?;
        let mut buf = [0u8; MAX_FRAME_LEN];
        let mut frames = 0;
        loop {
            // SAFETY: as in `try_recv`. `desc` keeps the snapshot's `write_ptr`, so
            // the loop stops at the frames that existed when it began; its
            // `read_ptr` is this reader's own, advanced by each read.
            if unsafe { crate::utils::rv_u16(base(&self.region), crate::descriptor::EPOCH_OFFSET) }
                != desc.epoch
            {
                self.checked_snapshot()?;
                return Ok(frames);
            }
            // SAFETY: the checked snapshot bounds both cursors by the mapping.
            match unsafe { desc.try_read_frame(base(&self.region), &mut buf) } {
                ReadOutcome::Empty => return Ok(frames),
                ReadOutcome::Frame(len) => {
                    frames += 1;
                    on_frame(&buf[..len]);
                }
                // A `MAX_FRAME_LEN` buffer holds every frame a writer can produce.
                ReadOutcome::TooSmall { needed } => {
                    return Err(RingError::BufferTooSmall {
                        len: buf.len(),
                        needed,
                    });
                }
            }
        }
    }
}

impl<R: Region> TransportError for RingReader<R> {
    type Error = RingError;
}

/// Copies the next frame into `buf` and consumes it.
///
/// [`TryError::WouldBlock`] means the ring is empty. A frame longer than `buf` is
/// [`RingError::BufferTooSmall`] and stays unread, so the caller can retry with a
/// buffer of [`max_recv_size`](TryRecvTransport::max_recv_size) bytes, which
/// always fits.
impl<R: Region> TryRecvTransport for RingReader<R> {
    fn try_recv(&mut self, buf: &mut [u8]) -> Result<usize, TryError<RingError>> {
        let mut desc = self.checked_snapshot()?;
        // SAFETY: `checked_snapshot` confirmed `capacity` fits the region and
        // `read_ptr` lies in the data area; `try_read_frame` refuses any packet that
        // would run past `capacity`.
        match unsafe { desc.try_read_frame(base(&self.region), buf) } {
            ReadOutcome::Empty => Err(TryError::WouldBlock),
            ReadOutcome::Frame(len) => Ok(len),
            ReadOutcome::TooSmall { needed } => Err(TryError::Fail(RingError::BufferTooSmall {
                len: buf.len(),
                needed,
            })),
        }
    }

    fn max_recv_size(&self) -> usize {
        MAX_FRAME_LEN
    }
}
