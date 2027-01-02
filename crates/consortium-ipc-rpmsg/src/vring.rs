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

//! Legacy virtio split queues with one direct descriptor per RPMsg buffer.
//! No indirect descriptors, chains or EVENT_IDX. Buffer addresses stay in the
//! peer's address space. The caller translates them only after validation.

use crate::wire::BUFFER_SIZE;
use core::{
    ops::Range,
    ptr::NonNull,
    sync::atomic::{Ordering, fence},
};

const WRITE: u16 = 2;
const SUPPRESS: u16 = 1; // AVAIL_F_NO_INTERRUPT and USED_F_NO_NOTIFY

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Layout,
    BadIndex,
    BadLength,
    OutsideWindow,
    UnsupportedFlags,
    AlreadyInFlight,
    NotInFlight,
    Overrun,
}

/// Byte offsets relative to a base aligned to both 16 and the requested alignment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Layout {
    pub avail: usize,
    pub used: usize,
    pub size: usize,
}

impl Layout {
    /// Linux vring_init / vring_size reserve both event words even without EVENT_IDX.
    pub fn new(count: usize, align: usize) -> Result<Self, Error> {
        if !count.is_power_of_two() || count > 32768 || !align.is_power_of_two() || align < 4 {
            return Err(Error::Layout);
        }
        let avail = 16 * count;
        let used = (avail + 6 + 2 * count + (align - 1)) & !(align - 1);
        let size = used + 6 + 8 * count;
        Ok(Self { avail, used, size })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Buffer {
    pub index: u16,
    pub addr: u64,
    pub len: u32,
    /// True for empty buffers the device may fill.
    pub writable: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Used {
    pub index: u16,
    pub len: u32,
}

struct Ring<const N: usize> {
    base: NonNull<u8>,
    layout: Layout,
    window: Range<u64>,
    // Only local cursors select slots. Never use a shared cursor as an offset.
    read: u16,
    written: u16,
    // Zero means free. Keep the offered capacity private across ownership changes.
    capacity: [u16; N],
}

impl<const N: usize> Ring<N> {
    fn new(
        base: NonNull<u8>,
        bytes: usize,
        align: usize,
        window: Range<u64>,
    ) -> Result<Self, Error> {
        let layout = Layout::new(N, align)?;
        if !base.as_ptr().addr().is_multiple_of(align.max(16))
            || bytes < layout.size
            || window.is_empty()
        {
            return Err(Error::Layout);
        }
        Ok(Self {
            base,
            layout,
            window,
            read: 0,
            written: 0,
            capacity: [0; N],
        })
    }

    fn load16(&self, offset: usize) -> u16 {
        // SAFETY: all fields are aligned and bounded by the checked mapping.
        u16::from_le(unsafe {
            self.base
                .as_ptr()
                .wrapping_add(offset)
                .cast::<u16>()
                .read_volatile()
        })
    }

    fn load32(&self, offset: usize) -> u32 {
        // SAFETY: descriptor and used words are four-byte aligned within the mapping.
        u32::from_le(unsafe {
            self.base
                .as_ptr()
                .wrapping_add(offset)
                .cast::<u32>()
                .read_volatile()
        })
    }

    fn store16(&self, offset: usize, value: u16) {
        // SAFETY: the caller owns this aligned field within the checked mapping.
        unsafe {
            self.base
                .as_ptr()
                .wrapping_add(offset)
                .cast::<u16>()
                .write_volatile(value.to_le())
        }
    }

    fn store32(&self, offset: usize, value: u32) {
        // SAFETY: the caller owns this aligned descriptor or used word.
        unsafe {
            self.base
                .as_ptr()
                .wrapping_add(offset)
                .cast::<u32>()
                .write_volatile(value.to_le())
        }
    }

    fn start(&mut self, b: Buffer) -> Result<(), Error> {
        let slot = self
            .capacity
            .get_mut(usize::from(b.index))
            .ok_or(Error::BadIndex)?;
        if *slot != 0 {
            return Err(Error::AlreadyInFlight);
        }
        if b.len == 0 || b.len > BUFFER_SIZE as u32 {
            return Err(Error::BadLength);
        }
        if b.addr < self.window.start
            || b.addr
                .checked_add(u64::from(b.len))
                .is_none_or(|end| end > self.window.end)
        {
            return Err(Error::OutsideWindow);
        }
        *slot = b.len as u16;
        Ok(())
    }

    fn finish(&mut self, used: Used) -> Result<(), Error> {
        let slot = self
            .capacity
            .get_mut(usize::from(used.index))
            .ok_or(Error::BadIndex)?;
        if *slot == 0 {
            return Err(Error::NotInFlight);
        }
        if used.len > u32::from(*slot) {
            return Err(Error::BadLength);
        }
        *slot = 0;
        Ok(())
    }

    fn pending(&self, queue: usize) -> Result<bool, Error> {
        let count = self.load16(queue + 2).wrapping_sub(self.read);
        if usize::from(count) > N {
            return Err(Error::Overrun);
        }
        // Observe the peer's index before reading the slot, descriptor and data.
        fence(Ordering::Acquire);
        Ok(count != 0)
    }

    fn publish(&mut self, queue: usize, peer: usize) -> bool {
        self.written = self.written.wrapping_add(1);
        fence(Ordering::Release);
        self.store16(queue + 2, self.written);
        // Store -> load ordering pairs with the peer enabling notifications
        // then checking the index. Release alone can lose the only wakeup.
        fence(Ordering::SeqCst);
        self.load16(peer) & SUPPRESS == 0
    }

    fn notifications(&self, queue: usize, enabled: bool) {
        self.store16(queue, if enabled { 0 } else { SUPPRESS });
        fence(Ordering::SeqCst);
    }
}

fn slot<const N: usize>(cursor: u16) -> usize {
    usize::from(cursor) & (N - 1)
}

/// Driver side. A full queue has no free descriptor index.
pub struct HostRing<const N: usize>(Ring<N>);

impl<const N: usize> HostRing<N> {
    /// Clear the ring before starting the device. The window contains buffers only.
    ///
    /// # Safety
    /// Keep the mapping valid and writable for this handle's lifetime. It must
    /// be non-cacheable on both cores and exclusive during initialization.
    /// Afterwards only one driver and one external device may access it,
    /// following virtio field ownership with indivisible 16-bit index/flag accesses.
    pub unsafe fn new(
        base: NonNull<u8>,
        bytes: usize,
        align: usize,
        window: Range<u64>,
    ) -> Result<Self, Error> {
        let ring = Ring::new(base, bytes, align, window)?;
        for offset in (0..ring.layout.size).step_by(2) {
            ring.store16(offset, 0);
        }
        Ok(Self(ring))
    }

    /// Publish a buffer. True means the device requests a kick.
    pub fn offer(&mut self, b: Buffer) -> Result<bool, Error> {
        let q = &mut self.0;
        q.start(b)?;
        let d = usize::from(b.index) * 16;
        q.store32(d, b.addr as u32);
        q.store32(d + 4, (b.addr >> 32) as u32);
        q.store32(d + 8, b.len);
        q.store16(d + 12, if b.writable { WRITE } else { 0 });
        q.store16(d + 14, 0);
        q.store16(q.layout.avail + 4 + 2 * slot::<N>(q.written), b.index);
        Ok(q.publish(q.layout.avail, q.layout.used))
    }

    /// Reclaim the original descriptor by ID, independently of offer order.
    pub fn collect(&mut self) -> Result<Option<Used>, Error> {
        let q = &mut self.0;
        if !q.pending(q.layout.used)? {
            return Ok(None);
        }
        let offset = q.layout.used + 4 + 8 * slot::<N>(q.read);
        let index = u16::try_from(q.load32(offset)).map_err(|_| Error::BadIndex)?;
        let used = Used {
            index,
            len: q.load32(offset + 4),
        };
        q.finish(used)?;
        q.read = q.read.wrapping_add(1);
        Ok(Some(used))
    }

    /// After enabling interrupts, call collect again before sleeping.
    pub fn set_interrupts(&mut self, enabled: bool) {
        self.0.notifications(self.0.layout.avail, enabled);
    }
}

/// Device side. Attach once to a freshly initialized ring.
pub struct RemoteRing<const N: usize>(Ring<N>);

impl<const N: usize> RemoteRing<N> {
    /// # Safety
    /// As for [HostRing::new], with the driver as peer. The driver must
    /// have initialized the ring before attachment.
    pub unsafe fn new(
        base: NonNull<u8>,
        bytes: usize,
        align: usize,
        window: Range<u64>,
    ) -> Result<Self, Error> {
        Ring::new(base, bytes, align, window).map(Self)
    }

    /// Only re-offering the same descriptor returns a low-priority credit.
    /// Inspect an acquired snapshot without consuming or reordering any slots.
    pub(crate) fn low_priority_credit(&self, outstanding: &mut Option<u16>) -> Result<bool, Error> {
        let q = &self.0;
        let count = usize::from(q.load16(q.layout.avail + 2).wrapping_sub(q.read));
        if count > N {
            return Err(Error::Overrun);
        }
        fence(Ordering::Acquire);
        if let Some(index) = *outstanding {
            if !(0..count).any(|n| {
                q.load16(q.layout.avail + 4 + 2 * slot::<N>(q.read.wrapping_add(n as u16))) == index
            }) {
                return Ok(false);
            }
            *outstanding = None;
        }
        Ok(count > 1)
    }

    /// Take one validated descriptor. Check its direction before accessing data.
    pub fn take(&mut self) -> Result<Option<Buffer>, Error> {
        self.take_checked(|_| Ok(()))
    }

    /// Validate direction and capacity before consuming an available slot.
    pub(crate) fn take_checked(
        &mut self,
        check: impl FnOnce(Buffer) -> Result<(), Error>,
    ) -> Result<Option<Buffer>, Error> {
        let q = &mut self.0;
        if !q.pending(q.layout.avail)? {
            return Ok(None);
        }
        let index = q.load16(q.layout.avail + 4 + 2 * slot::<N>(q.read));
        if usize::from(index) >= N {
            return Err(Error::BadIndex);
        }
        let d = usize::from(index) * 16;
        let flags = q.load16(d + 12);
        if flags & !WRITE != 0 {
            return Err(Error::UnsupportedFlags);
        }
        let b = Buffer {
            index,
            addr: u64::from(q.load32(d)) | (u64::from(q.load32(d + 4)) << 32),
            len: q.load32(d + 8),
            writable: flags == WRITE,
        };
        check(b)?;
        q.start(b)?;
        q.read = q.read.wrapping_add(1);
        Ok(Some(b))
    }

    /// Return any outstanding descriptor. True means the driver requests an interrupt.
    pub fn complete(&mut self, used: Used) -> Result<bool, Error> {
        let q = &mut self.0;
        q.finish(used)?;
        let offset = q.layout.used + 4 + 8 * slot::<N>(q.written);
        q.store32(offset, u32::from(used.index));
        q.store32(offset + 4, used.len);
        Ok(q.publish(q.layout.used, q.layout.avail))
    }

    /// After enabling kicks, call take again before sleeping.
    pub fn set_kicks(&mut self, enabled: bool) {
        self.0.notifications(self.0.layout.used, enabled);
    }
}
