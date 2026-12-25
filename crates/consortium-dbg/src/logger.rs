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

//! Firmware-side `defmt` sink: the `#[global_logger]` that appends encoded frames
//! to the `CDBG` ring.
//!
//! [`ConsortiumLogger`] is what makes a plain `defmt::info!` in firmware land in
//! shared memory. `defmt`'s `Logger` trait hands over raw frame bytes across an
//! `acquire()` … `write()` … `release()` span; this module encodes them, wraps the
//! result in a [`Packet`](crate::packet::Packet), and appends it to the ring.
//!
//! # Why frames are staged rather than streamed
//!
//! Two constraints meet here. `defmt` frames must be rzcobs-encoded before they
//! reach the wire, because that is what the host decoder expects — so the bytes
//! `write()` hands over are not yet the bytes to store. And a packet needs its
//! `len` in a header that precedes the payload, so the length must be known before
//! the first payload byte is written.
//!
//! So one frame is staged in a fixed buffer between `acquire()` and `release()`,
//! and only appended once complete. The buffer is sized to the packet payload limit
//! (`len` is a `u8`, so 255 bytes); a frame that overruns it is **dropped with an
//! overflow flag latched**, never truncated — a partial frame would desynchronize
//! the decoder for everything after it.
//!
//! # Why `static mut` is sound here
//!
//! The staging statics are plain `static mut` rather than atomics or a critical
//! section. That rests on a guarantee `defmt` itself provides: the
//! `acquire`/`write`/`release` span runs in a single, non-reentrant execution
//! context. Preserve that assumption when editing — every `unsafe` block below
//! cites it.
//!
//! # Warm resets
//!
//! Debug SRAM often survives a reset, so firmware that just starts writing would
//! resume into a stale ring with cursors pointing at a previous run's frames.
//! [`ConsortiumLogger::init`] resets the descriptor to an empty ring at startup;
//! generated `init()` calls it automatically when `[dbg.<core>]` declares a logger
//! for the core.

#![cfg(feature = "logger")]
use core::ptr::addr_of_mut;

use consortium_core::{TrySendTransport, UncachedRegion};
use defmt::{Encoder, Logger, global_logger};

use crate::config;
use crate::descriptor::{Descriptor, FLAGS_OFFSET, Flags};
use crate::ring::RingWriter;
use crate::utils::wv_u16;

#[global_logger]
pub struct ConsortiumLogger;

// defmt's `Logger` contract states the bytes passed to `write()` are *unencoded*:
// the logger must run them through an `Encoder` before they reach the wire, and the
// host decoder expects that rzcobs stream. These statics stage one encoded frame
// between `acquire()` and `release()`. defmt guarantees that span runs in a single,
// non-reentrant execution context, so a plain `static mut` is sufficient here.
static mut ENCODER: Encoder = Encoder::new();
/// Staging buffer for one encoded frame. Sized to the packet payload limit (the
/// packet `len` field is a `u8`); a frame whose encoding does not fit is dropped.
static mut FRAME: [u8; FRAME_CAP] = [0; FRAME_CAP];
/// Number of encoded bytes currently staged in [`FRAME`].
static mut FRAME_LEN: usize = 0;
/// Set when the encoded frame exceeded [`FRAME_CAP`] and had to be dropped.
static mut FRAME_OVERFLOW: bool = false;
const FRAME_CAP: usize = u8::MAX as usize;

/// Appends `Encoder` output to the staging buffer, latching overflow past [`FRAME_CAP`].
///
/// Used as the `write` closure for `Encoder::{start_frame, write, end_frame}`.
fn stage(bytes: &[u8]) {
    // SAFETY: only reached from `acquire()`/`write()`/`release()`, which defmt runs
    // in a single, non-reentrant execution context, so there is no aliasing access
    // to the staging statics.
    #[allow(clippy::multiple_unsafe_ops_per_block)]
    unsafe {
        let buf = &mut *addr_of_mut!(FRAME);
        for &byte in bytes {
            if FRAME_LEN < FRAME_CAP {
                buf[FRAME_LEN] = byte;
                FRAME_LEN += 1;
            } else {
                FRAME_OVERFLOW = true;
            }
        }
    }
}

impl ConsortiumLogger {
    /// Resets the descriptor at `base` to a fresh, empty ring of `size` bytes,
    /// discarding any retained contents (cursors, flags, and stale frames).
    ///
    /// Firmware calls this once at startup (see [`ConsortiumLogger::init`]) so a
    /// warm reset that retains SRAM does not resume into a stale ring. Unlike
    /// [`acquire_shared_memory`](ConsortiumLogger::acquire_shared_memory), it does
    /// not consult the existing header — it always overwrites.
    ///
    /// # Safety
    /// `base` must point to a writable debug shared-memory region of at least
    /// `size` bytes.
    pub unsafe fn force_init_shared_memory(base: *mut u8, size: u16) {
        // SAFETY: the caller guarantees `base` is writable for `size` bytes.
        let region = unsafe { UncachedRegion::new(base, size as usize) };
        // A region too small to hold one frame is left untouched: there is no ring to
        // log into, and every later log call then finds no valid descriptor.
        // SAFETY: the logger is the ring's only writer.
        let _ = unsafe { RingWriter::init(region) };
    }

    /// Initializes the descriptor at `base` when needed and marks the logger as writing.
    ///
    /// The ring is (re)initialized when the header is invalid (cold or garbage
    /// SRAM) or when a retained descriptor describes a different `capacity` than
    /// this build configured (a ring left by a differently-sized build). Writing a
    /// fresh descriptor also clears any latched `Error`/`Overflow` from a previous
    /// boot. A valid, same-capacity descriptor is left untouched so the steady-state
    /// error latch survives between log calls.
    ///
    /// # Safety
    /// `base` must point to a writable debug shared-memory region of at least `size` bytes.
    pub unsafe fn acquire_shared_memory(base: *mut u8, size: u16) {
        // SAFETY: the caller guarantees `base` is readable for the descriptor.
        let descriptor = unsafe { Descriptor::from_raw_ptr(base) };
        if !descriptor.check() || descriptor.capacity != size {
            // SAFETY: the caller guarantees `base` is writable for `size` bytes.
            unsafe { Self::force_init_shared_memory(base, size) };
        }
        // SAFETY: the descriptor was either already present or initialized above at `base`.
        let descriptor = unsafe { &mut *(base as *mut Descriptor) };
        descriptor.flags.insert(Flags::Writing);
    }

    /// Blocks until the host has consumed pending frames unless the descriptor is in error.
    ///
    /// # Safety
    /// `base` must point to a valid debug shared-memory descriptor region.
    pub unsafe fn flush_shared_memory(base: *mut u8) {
        // SAFETY: the caller guarantees `base` points at a valid descriptor.
        let descriptor = unsafe { &mut *(base as *mut Descriptor) };
        if descriptor.flags.contains(Flags::Error) {
            return;
        }
        // SAFETY: the caller guarantees the descriptor owns a valid shared-memory region.
        unsafe { descriptor.flush(base) };
    }

    /// Clears the writing flag in the descriptor at `base`.
    ///
    /// # Safety
    /// `base` must point to a valid debug shared-memory descriptor region.
    pub unsafe fn release_shared_memory(base: *mut u8) {
        // SAFETY: the caller guarantees `base` points at a valid descriptor.
        let descriptor = unsafe { &mut *(base as *mut Descriptor) };
        descriptor.flags.remove(Flags::Writing);
    }

    /// Latches [`Flags::Panic`] in the descriptor at `base`, preserving any
    /// error/overflow bits the writer already set.
    ///
    /// Called from the panic handler after the panic message has been written so
    /// the host reader can distinguish a clean end-of-stream from a crash. The
    /// flags word is written through the volatile helper so the store is not
    /// elided before the core halts.
    ///
    /// # Safety
    /// `base` must point to a valid debug shared-memory descriptor region.
    pub unsafe fn mark_panic(base: *mut u8) {
        // SAFETY: the caller guarantees `base` points at a valid descriptor.
        let descriptor = unsafe { &mut *(base as *mut Descriptor) };
        descriptor.flags.insert(Flags::Panic);
        // SAFETY: the caller guarantees the descriptor fields are valid and coherent.
        unsafe { wv_u16(base, FLAGS_OFFSET, descriptor.flags.bits()) };
    }

    /// Writes one defmt frame payload into the descriptor-backed ring buffer.
    ///
    /// Goes through [`RingWriter`]'s [`try_send`](TrySendTransport::try_send), after
    /// validating the descriptor. A frame that does not fit is dropped with
    /// [`Flags::Overflow`] latched; a ring with [`Flags::Error`] latched is left alone.
    ///
    /// # Safety
    /// `base` must point to a valid debug shared-memory descriptor region.
    pub unsafe fn write_shared_memory(base: *mut u8, bytes: &[u8]) {
        // SAFETY: the caller guarantees `base` points at a valid descriptor.
        let capacity = unsafe { Descriptor::from_raw_ptr(base) }.capacity;
        // SAFETY: the caller guarantees the descriptor owns `capacity` bytes at `base`.
        let region = unsafe { UncachedRegion::new(base, capacity as usize) };
        // SAFETY: the logger is the ring's only writer.
        if let Ok(mut ring) = unsafe { RingWriter::attach(region) } {
            let _ = ring.try_send(bytes);
        }
    }

    /// Commit one staged frame to the ring `acquire()` just prepared.
    ///
    /// # Safety
    /// `base`/`size` must be the region `init` recorded, and `acquire()` must have
    /// run for this frame (it validates or re-initializes the descriptor to `size`).
    unsafe fn commit(base: *mut u8, size: u16, frame: &[u8]) {
        // SAFETY: `base`/`size` is the region `init` recorded, whose caller vouched
        // for it.
        let region = unsafe { UncachedRegion::new(base, size as usize) };
        // SAFETY: `acquire()` left a valid descriptor of exactly `size` bytes at
        // `base`; the logger is the ring's only writer.
        let mut ring = unsafe { RingWriter::attach_unchecked(region, size) };
        // Dropped frames latch `Overflow` inside `try_send`; the logger has nowhere
        // else to report them, and must not log from here.
        let _ = ring.try_send(frame);
    }

    /// Reset the debug ring at `base` to a fresh, empty state and start logging
    /// into it.
    ///
    /// Generated `init()` calls this once, first thing, with the `[dbg.<core>]`
    /// ring from `Consortium.toml`, so a warm reset that retained SRAM contents
    /// does not resume into a stale ring (stale cursors or latched flags). Until it
    /// runs, the `Logger` methods and the panic handler are no-ops.
    ///
    /// # Safety
    ///
    /// `base` must address a debug shared-memory region of `len` bytes that only
    /// this logger writes (and the host reads, per the descriptor discipline), valid
    /// for the rest of the program. Call it once, before the first `defmt` frame.
    pub unsafe fn init(base: *mut u8, len: u16) {
        // SAFETY: forwarded to the caller.
        unsafe { Self::force_init_shared_memory(base, len) };
        config::set(base, len);
    }

    /// The current firmware run, or zero before initialization.
    pub fn epoch() -> u16 {
        let Some((base, len)) = config::region() else {
            return 0;
        };
        if usize::from(len) < crate::descriptor::DESCRIPTOR_SIZE {
            return 0;
        }
        // SAFETY: init recorded a permanent mapping and the descriptor fits.
        unsafe { crate::utils::rv_u16(base, crate::descriptor::EPOCH_OFFSET) }
    }
}

// SAFETY: the implementation only accesses the debug shared-memory region `init` recorded (whose
// caller vouched for it) and delegates all descriptor mutation to the shared-memory helpers above.
// Before `init` every method is a no-op, so nothing touches address `0`.
unsafe impl Logger for ConsortiumLogger {
    fn acquire() {
        let Some((base, size)) = config::region() else {
            return;
        };
        // SAFETY: `base`/`size` describe the debug shared-memory region `init`
        // recorded. The staging statics are only touched between `acquire()` and
        // `release()`, a single execution context per the `Logger` contract.
        #[allow(clippy::multiple_unsafe_ops_per_block)]
        unsafe {
            Self::acquire_shared_memory(base, size);
            FRAME_LEN = 0;
            FRAME_OVERFLOW = false;
            // Begin the rzcobs frame; encoded bytes accumulate in `FRAME` via `stage`.
            (*addr_of_mut!(ENCODER)).start_frame(stage);
        }
    }

    unsafe fn flush() {
        let Some((base, _)) = config::region() else {
            return;
        };
        // SAFETY: `base` is the debug shared-memory region `init` recorded.
        unsafe {
            Self::flush_shared_memory(base);
        }
    }

    unsafe fn release() {
        let Some((base, size)) = config::region() else {
            return;
        };
        // SAFETY: `base` is the debug shared-memory region `init` recorded; the
        // staging statics are exclusively owned by the current execution context
        // between `acquire()` and `release()`.
        #[allow(clippy::multiple_unsafe_ops_per_block)]
        unsafe {
            // Finish the rzcobs frame, then commit the fully-encoded frame to the ring
            // as one packet so the host decoder receives a valid rzcobs stream.
            (*addr_of_mut!(ENCODER)).end_frame(stage);
            if FRAME_OVERFLOW {
                // The encoded frame exceeded the packet payload limit. Drop it and
                // latch `Overflow` rather than emit a truncated, undecodable frame.
                let descriptor = &mut *(base as *mut Descriptor);
                descriptor.flags.insert(Flags::Overflow);
                wv_u16(base, FLAGS_OFFSET, descriptor.flags.bits());
            } else {
                let frame =
                    core::slice::from_raw_parts(addr_of_mut!(FRAME) as *const u8, FRAME_LEN);
                Self::commit(base, size, frame);
            }
            Self::release_shared_memory(base);
        }
    }

    unsafe fn write(bytes: &[u8]) {
        if config::region().is_none() {
            return;
        }
        // SAFETY: the staging statics are exclusively owned by the current execution
        // context between `acquire()` and `release()`; `write` runs within that span.
        #[allow(clippy::multiple_unsafe_ops_per_block)]
        unsafe {
            (*addr_of_mut!(ENCODER)).write(bytes, stage);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::descriptor::{DESCRIPTOR_SIZE, Descriptor};

    const SIZE: u16 = 0x200;

    /// A zeroed region big enough for the descriptor plus some ring data.
    fn region() -> Vec<u8> {
        vec![0u8; SIZE as usize]
    }

    #[test]
    fn force_init_writes_fresh_descriptor() {
        let mut buf = region();
        // SAFETY: `buf` covers DESCRIPTOR_SIZE bytes.
        unsafe { ConsortiumLogger::force_init_shared_memory(buf.as_mut_ptr(), SIZE) };

        // SAFETY: just written above.
        let desc = unsafe { Descriptor::from_raw_ptr(buf.as_ptr()) };
        assert!(desc.check());
        assert_eq!(desc.capacity, SIZE);
        assert!(desc.flags.is_empty());
        assert_eq!(desc.read_ptr, desc.write_ptr);
    }

    #[test]
    fn acquire_initializes_garbage_region() {
        let mut buf = vec![0xABu8; SIZE as usize];
        // SAFETY: `buf` covers the descriptor.
        unsafe { ConsortiumLogger::acquire_shared_memory(buf.as_mut_ptr(), SIZE) };

        // SAFETY: written above.
        let desc = unsafe { Descriptor::from_raw_ptr(buf.as_ptr()) };
        assert!(desc.check());
        assert_eq!(desc.capacity, SIZE);
        assert!(desc.flags.contains(Flags::Writing));
        // A fresh ring parks both cursors at the data start, not the 0xABAB
        // garbage they held before.
        assert_eq!(desc.read_ptr, desc.write_ptr);
    }

    #[test]
    fn acquire_reinits_on_capacity_mismatch() {
        let mut buf = region();
        // A valid descriptor from a differently-sized build, with a stale cursor.
        let mut stale = Descriptor::new(SIZE / 2);
        stale.write_ptr = DESCRIPTOR_SIZE as u16 + 8;
        // SAFETY: `buf` covers the descriptor.
        unsafe { stale.write_to_raw_ptr(buf.as_mut_ptr()) };

        // SAFETY: `buf` covers the descriptor.
        unsafe { ConsortiumLogger::acquire_shared_memory(buf.as_mut_ptr(), SIZE) };

        // SAFETY: written above.
        let desc = unsafe { Descriptor::from_raw_ptr(buf.as_ptr()) };
        // Capacity now matches this build and the stale cursor was reset.
        assert_eq!(desc.capacity, SIZE);
        assert_eq!(desc.read_ptr, desc.write_ptr);
    }

    #[test]
    fn force_init_clears_stale_ring_slots() {
        // Simulate a warm reset: the region is full of stale, valid-looking
        // packet headers left by a previous boot.
        let mut buf = vec![0xCDu8; SIZE as usize];
        // SAFETY: `buf` covers the whole region.
        unsafe { ConsortiumLogger::force_init_shared_memory(buf.as_mut_ptr(), SIZE) };

        // The data area must be zeroed so no stale header parses as a valid packet.
        assert!(buf[DESCRIPTOR_SIZE..].iter().all(|&byte| byte == 0));

        // A fresh write must therefore succeed and must not latch Overflow.
        // SAFETY: written above; `buf` covers the descriptor and ring.
        let mut desc = unsafe { Descriptor::from_raw_ptr(buf.as_ptr()) };
        // SAFETY: `buf` owns the ring for `SIZE` bytes.
        let wrote = unsafe { desc.write_one_frame(buf.as_mut_ptr(), &[0xAA, 0xBB]) };
        assert!(wrote);
        assert!(!desc.flags.contains(Flags::Overflow));
    }

    #[test]
    fn mark_panic_latches_flag_and_preserves_others() {
        let mut buf = region();
        // A live ring that has already latched Overflow before the panic.
        let mut desc = Descriptor::new(SIZE);
        desc.flags.insert(Flags::Overflow);
        // SAFETY: `buf` covers the descriptor.
        unsafe { desc.write_to_raw_ptr(buf.as_mut_ptr()) };

        // SAFETY: `buf` covers the descriptor.
        unsafe { ConsortiumLogger::mark_panic(buf.as_mut_ptr()) };

        // SAFETY: written above.
        let desc = unsafe { Descriptor::from_raw_ptr(buf.as_ptr()) };
        assert!(desc.flags.contains(Flags::Panic));
        // The pre-panic Overflow bit is not clobbered.
        assert!(desc.flags.contains(Flags::Overflow));
    }

    #[test]
    fn acquire_preserves_valid_same_capacity_ring() {
        let mut buf = region();
        // A valid, same-capacity descriptor mid-stream (write ahead of read).
        let mut live = Descriptor::new(SIZE);
        live.write_ptr = DESCRIPTOR_SIZE as u16 + 16;
        // SAFETY: `buf` covers the descriptor.
        unsafe { live.write_to_raw_ptr(buf.as_mut_ptr()) };

        // SAFETY: `buf` covers the descriptor.
        unsafe { ConsortiumLogger::acquire_shared_memory(buf.as_mut_ptr(), SIZE) };

        // SAFETY: written above.
        let desc = unsafe { Descriptor::from_raw_ptr(buf.as_ptr()) };
        // The unread data (write_ptr) survived; only the Writing flag was added.
        assert_eq!(desc.write_ptr, DESCRIPTOR_SIZE as u16 + 16);
        assert!(desc.flags.contains(Flags::Writing));
    }
}
