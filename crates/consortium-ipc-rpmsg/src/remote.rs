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

//! Controller-side RPMsg over two Linux-owned split rings.
//!
//! Install one device per core, then arm it once the IRQ vector can reach
//! [RpmsgRemote::service_interrupt]. Endpoint handles have one waiter per
//! direction. A slow receiver may retain every RX descriptor on the link.

mod channel;
pub use channel::{Channel, ChannelRx, ChannelTx};

use crate::{
    vring::{self, Buffer, Layout, RemoteRing, Used},
    wire::{BUFFER_SIZE, HEADER_SIZE, Header, MTU},
};
use atomic_waker::AtomicWaker;
use consortium_core::{
    RecvTransport, Region, SendTransport, TransportError, TryError, TryRecvTransport,
    TrySendTransport, UncachedRegion,
    bell::TxReady,
    region::{copy_from_shared, copy_to_shared},
    wait::Readiness,
};
use core::{
    cell::RefCell,
    future::poll_fn,
    ptr::NonNull,
    sync::atomic::{Ordering, fence},
    task::Poll,
};
use critical_section::Mutex;

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    PeerRestarted,
    SchemaMismatch { expected: u64, actual: u64 },
    NotConnected,
    NameServiceUnavailable,
    Mapping,
    Mailbox,
    Endpoint,
    FrameTooLarge,
    BufferTooSmall,
    InvalidFrame,
    Ring(vring::Error),
}

impl From<vring::Error> for Error {
    fn from(error: vring::Error) -> Self {
        Self::Ring(error)
    }
}

/// The device address at the start of a non-cacheable local mapping.
pub struct Mapping {
    pub da: u64,
    pub region: UncachedRegion,
}

impl Mapping {
    fn end(&self) -> Result<u64, Error> {
        self.da
            .checked_add(self.region.len() as u64)
            .ok_or(Error::Mapping)
    }

    fn pointer(&self, addr: u64, len: usize) -> Result<NonNull<u8>, Error> {
        let offset = addr
            .checked_sub(self.da)
            .and_then(|v| usize::try_from(v).ok())
            .filter(|&n| {
                n.checked_add(len)
                    .is_some_and(|end| end <= self.region.len())
            })
            .ok_or(Error::Mapping)?;
        // SAFETY: attach requires the mapping to remain valid for the device lifetime.
        let base = unsafe { self.region.as_ptr() };
        NonNull::new(base.wrapping_add(offset)).ok_or(Error::Mapping)
    }
}

/// Board-supplied bounds, independent of Linux's runtime ring addresses.
pub struct Memory {
    pub rings: [Mapping; 2],
    pub buffers: Mapping,
    pub align: usize,
}

#[derive(Clone, Copy)]
struct Pending {
    index: u16,
    addr: u64,
    header: Header,
}

struct State<const N: usize> {
    tx: RemoteRing<N>,
    low_priority_outstanding: Option<u16>,
    rx: RemoteRing<N>,
    pool: Mapping,
    // In arrival order. Only descriptor metadata is copied at dispatch.
    pending: [Option<Pending>; N],
    queued: usize,
    owed: [bool; 2],
}

// SAFETY: attach requires mappings accessible to the whole core. All access
// to either device cursor and the pool is serialized by the device mutex.
unsafe impl<const N: usize> Send for State<N> {}

struct Endpoint {
    addr: u32,
    taken: Mutex<core::cell::Cell<bool>>,
    waiting: Mutex<core::cell::Cell<bool>>,
    send: AtomicWaker,
    recv: AtomicWaker,
}

/// One Linux link with N buffers per ring and E statically allocated endpoints.
pub struct RpmsgRemote<H, const N: usize, const E: usize> {
    hw: H,
    lines: [u8; 2],
    endpoints: [Endpoint; E],
    state: Mutex<RefCell<State<N>>>,
}

impl<H: TxReady, const N: usize, const E: usize> RpmsgRemote<H, N, E> {
    /// Attach after the resource table reports DRIVER_OK. Pass the two device
    /// addresses in table order, and the corresponding mailbox channel IDs.
    /// A shared mailbox uses the same ID twice.
    ///
    /// # Safety
    /// The caller owns both mailbox directions and the device side of both
    /// freshly initialized rings. The mappings must be disjoint, accessible
    /// from task and interrupt context, and valid until all users stop. Linux
    /// must respect virtio ownership and must not reset the link during use.
    pub unsafe fn attach(
        hw: H,
        lines: [u8; 2],
        addresses: [u32; E],
        memory: Memory,
        da: [u32; 2],
    ) -> Result<Self, Error> {
        if lines.iter().any(|&line| line >= H::CHANNELS) {
            return Err(Error::Mailbox);
        }
        for (i, addr) in addresses.iter().enumerate() {
            if addresses[..i].contains(addr) {
                return Err(Error::Endpoint);
            }
        }
        let size = Layout::new(N, memory.align)?.size;
        let window = memory.buffers.da..memory.buffers.end()?;
        if memory.buffers.region.len() < BUFFER_SIZE {
            return Err(Error::Mapping);
        }
        let ring = |i: usize| -> Result<RemoteRing<N>, Error> {
            let addr = u64::from(da[i]);
            if !addr.is_multiple_of(memory.align.max(16) as u64) {
                return Err(Error::Mapping);
            }
            let ptr = memory.rings[i].pointer(addr, size)?;
            // SAFETY: the address is inside the corresponding trusted mapping.
            // The caller guarantees driver readiness and exclusive device access.
            Ok(unsafe { RemoteRing::new(ptr, size, memory.align, window.clone()) }?)
        };
        let state = State {
            tx: ring(0)?,
            low_priority_outstanding: None,
            rx: ring(1)?,
            pool: memory.buffers,
            pending: [None; N],
            queued: 0,
            owed: [false; 2],
        };
        Ok(Self {
            hw,
            lines,
            endpoints: addresses.map(|addr| Endpoint {
                addr,
                taken: Mutex::new(core::cell::Cell::new(false)),
                waiting: Mutex::new(core::cell::Cell::new(false)),
                send: AtomicWaker::new(),
                recv: AtomicWaker::new(),
            }),
            state: Mutex::new(RefCell::new(state)),
        })
    }

    /// Bind each local address once. The destination can be changed after
    /// discovery with [Sender::set_destination].
    pub fn endpoint(
        &self,
        addr: u32,
        destination: u32,
    ) -> Result<(Sender<'_, H, N, E>, Receiver<'_, H, N, E>), Error> {
        let ep = self
            .endpoints
            .iter()
            .find(|ep| ep.addr == addr)
            .ok_or(Error::Endpoint)?;
        if critical_section::with(|cs| ep.taken.borrow(cs).replace(true)) {
            return Err(Error::Endpoint);
        }
        Ok((
            Sender {
                device: self,
                ep,
                destination,
            },
            Receiver {
                device: self,
                ep,
                source: None,
            },
        ))
    }

    fn each_line(&self, mut visit: impl FnMut(H::Line)) {
        visit(H::line(self.lines[0]));
        if self.lines[1] != self.lines[0] {
            visit(H::line(self.lines[1]));
        }
    }

    /// Enable notifications after installing the interrupt handler.
    pub fn arm(&self) {
        critical_section::with(|_| {
            self.each_line(|line| {
                // SAFETY: checked channel ID, exclusive owner, serialized with the ISR.
                unsafe { self.hw.arm(line) };
            })
        });
    }

    /// Acknowledge before waking, without masking or consuming a second MU word.
    pub fn service_interrupt(&self) {
        critical_section::with(|cs| {
            self.each_line(|line| {
                if self.hw.raw_pending(line) {
                    // SAFETY: the incoming line is asserted and has one consumer.
                    unsafe { self.hw.ack(line) };
                }
            });
            fence(Ordering::SeqCst);
            self.retry(&mut self.state.borrow_ref_mut(cs));
        });
        for ep in &self.endpoints {
            ep.send.wake();
            ep.recv.wake();
        }
    }

    fn retry(&self, state: &mut State<N>) {
        for (i, owed) in state.owed.iter_mut().enumerate() {
            if !*owed {
                continue;
            }
            let line = H::line(self.lines[i]);
            if self.hw.tx_ready(line) {
                fence(Ordering::SeqCst);
                if self.hw.ring(line).is_ok() {
                    *owed = false;
                }
            }
        }
    }

    fn send(
        &self,
        src: u32,
        dst: u32,
        data: &[u8],
        low_priority: bool,
    ) -> Result<Readiness<()>, Error> {
        if data.len() > MTU {
            return Err(Error::FrameTooLarge);
        }
        let mut header = [0; HEADER_SIZE];
        Header {
            src,
            dst,
            len: data.len() as u16,
            flags: 0,
        }
        .encode(&mut header)
        .map_err(|_| Error::FrameTooLarge)?;
        critical_section::with(|cs| {
            let mut s = self.state.borrow_ref_mut(cs);
            self.retry(&mut s);
            // Linux may already have scanned the ring while IPCC is still
            // busy. Never consume a TX descriptor in this interval.
            if !self.hw.tx_ready(H::line(self.lines[0])) {
                return Ok(Readiness::Yield);
            }
            fence(Ordering::SeqCst);
            let s = &mut *s;
            if low_priority
                && (self.endpoints.iter().any(|ep| ep.waiting.borrow(cs).get())
                    || !s.tx.low_priority_credit(&mut s.low_priority_outstanding)?)
            {
                return Ok(Readiness::Park);
            }
            let len = HEADER_SIZE + data.len();
            let Some(b) = s.tx.take_checked(|b| {
                if !b.writable {
                    return Err(vring::Error::UnsupportedFlags);
                }
                if (b.len as usize) < len {
                    return Err(vring::Error::BadLength);
                }
                Ok(())
            })?
            else {
                return Ok(s.idle());
            };
            // An application can consume the returned low-priority slot first.
            if low_priority {
                s.low_priority_outstanding = Some(b.index)
            } else if s.low_priority_outstanding == Some(b.index) {
                s.low_priority_outstanding = None
            }
            let ptr = s.pool.pointer(b.addr, len)?.as_ptr();
            // SAFETY: the device owns this writable descriptor, checked for len bytes.
            unsafe { copy_to_shared(ptr, &header) };
            // SAFETY: as above. The payload follows the header within len.
            unsafe { copy_to_shared(ptr.wrapping_add(HEADER_SIZE), data) };
            s.owed[0] |= s.tx.complete(Used {
                index: b.index,
                len: len as u32,
            })?;
            // Publication commits the frame. Never return WouldBlock after it.
            self.retry(s);
            Ok(Readiness::Ready(()))
        })
    }

    fn drain(&self, s: &mut State<N>) -> Result<(), Error> {
        // Bound one pass even if Linux immediately recycles unknown frames.
        for _ in s.queued..N {
            let Some(b) = s.rx.take()? else {
                break;
            };
            let header = s.header(b);
            if let Some(h) = header
                .as_ref()
                .ok()
                .filter(|h| self.endpoints.iter().any(|e| e.addr == h.dst))
            {
                s.pending[s.queued] = Some(Pending {
                    index: b.index,
                    addr: b.addr,
                    header: *h,
                });
                s.queued += 1;
                continue;
            }
            s.release(b.index)?;
            self.retry(s);
            let _h = header?;
            consortium_core::log::warn!("RPMsg unknown destination {}", _h.dst);
        }
        Ok(())
    }

    fn recv(&self, addr: u32, out: &mut [u8]) -> Result<Readiness<(usize, u32)>, Error> {
        let (result, wake) = critical_section::with(|cs| {
            let mut s = self.state.borrow_ref_mut(cs);
            self.retry(&mut s);
            let owed = s.owed[1];
            let result = self.receive(&mut s, addr, out);
            (result, !owed && s.owed[1])
        });
        // A different receiver may already be asleep when this one returns a
        // credit on a busy line. Give it a chance to retry without another IRQ.
        if wake {
            for ep in &self.endpoints {
                if ep.addr != addr {
                    ep.recv.wake();
                }
            }
        }
        result
    }

    fn receive(
        &self,
        s: &mut State<N>,
        addr: u32,
        out: &mut [u8],
    ) -> Result<Readiness<(usize, u32)>, Error> {
        // Deliver already queued messages even if a later descriptor is corrupt.
        if !s.pending[..s.queued]
            .iter()
            .flatten()
            .any(|p| p.header.dst == addr)
        {
            self.drain(s)?;
        }
        let Some((pos, p)) = s
            .pending
            .iter()
            .enumerate()
            .find_map(|(i, entry)| entry.filter(|p| p.header.dst == addr).map(|p| (i, p)))
        else {
            return Ok(s.idle());
        };
        let len = usize::from(p.header.len);
        if len > out.len() {
            return Err(Error::BufferTooSmall);
        }
        // Linux may have scanned the used ring without freeing the previous
        // IPCC kick yet. Keep the frame queued until we can return its credit
        // and signal in this critical section. A successful receive may be
        // the last operation on the bus, with no waiter left to retry.
        if !self.hw.tx_ready(H::line(self.lines[1])) {
            return Ok(Readiness::Yield);
        }
        fence(Ordering::SeqCst);
        let ptr = s.pool.pointer(p.addr, HEADER_SIZE + len)?.as_ptr();
        // SAFETY: header validation bounded the payload by the retained descriptor.
        unsafe { copy_from_shared(ptr.wrapping_add(HEADER_SIZE), &mut out[..len]) };
        let queued = s.queued;
        s.pending.copy_within(pos + 1..queued, pos);
        s.pending[queued - 1] = None;
        s.queued -= 1;
        s.release(p.index)?;
        self.retry(s);
        Ok(Readiness::Ready((len, p.header.src)))
    }
}

impl<const N: usize> State<N> {
    fn idle<T>(&self) -> Readiness<T> {
        if self.owed.contains(&true) {
            Readiness::Yield
        } else {
            Readiness::Park
        }
    }

    fn header(&self, b: Buffer) -> Result<Header, Error> {
        if b.writable || b.len < HEADER_SIZE as u32 {
            return Err(Error::InvalidFrame);
        }
        let ptr = self.pool.pointer(b.addr, HEADER_SIZE)?.as_ptr();
        let mut bytes = [0; HEADER_SIZE];
        // SAFETY: the readable descriptor covers the entire header.
        unsafe { copy_from_shared(ptr, &mut bytes) };
        let h = Header::from_bytes(&bytes).map_err(|_| Error::InvalidFrame)?;
        if HEADER_SIZE + usize::from(h.len) > b.len as usize {
            return Err(Error::InvalidFrame);
        }
        Ok(h)
    }

    fn release(&mut self, index: u16) -> Result<(), Error> {
        // Linux supplied a read-only buffer. The device wrote zero bytes.
        self.owed[1] |= self.rx.complete(Used { index, len: 0 })?;
        Ok(())
    }
}

/// A single producer for one local RPMsg address.
pub struct Sender<'a, H, const N: usize, const E: usize> {
    device: &'a RpmsgRemote<H, N, E>,
    ep: &'a Endpoint,
    destination: u32,
}

/// A single consumer for one local RPMsg address.
pub struct Receiver<'a, H, const N: usize, const E: usize> {
    device: &'a RpmsgRemote<H, N, E>,
    ep: &'a Endpoint,
    source: Option<u32>,
}

impl<H, const N: usize, const E: usize> Sender<'_, H, N, E> {
    /// Set the Linux destination learned from an incoming message.
    pub fn set_destination(&mut self, addr: u32) {
        self.destination = addr;
    }
}

impl<H, const N: usize, const E: usize> Receiver<'_, H, N, E> {
    /// Linux source address of the last successfully received frame.
    pub fn source(&self) -> Option<u32> {
        self.source
    }
}

fn immediate<T>(result: Result<Readiness<T>, Error>) -> Result<T, TryError<Error>> {
    match result? {
        Readiness::Ready(value) => Ok(value),
        Readiness::Park | Readiness::Yield => Err(TryError::WouldBlock),
    }
}

async fn wait<T>(
    slot: &AtomicWaker,
    mut check: impl FnMut() -> Result<Readiness<T>, Error>,
) -> Result<T, Error> {
    // A cancelled future must not retain the executor's task or wake it
    // on an unrelated interrupt. Each half has a single exclusive waiter.
    struct Registration<'a>(&'a AtomicWaker);
    impl Drop for Registration<'_> {
        fn drop(&mut self) {
            self.0.take();
        }
    }
    let _registration = Registration(slot);
    poll_fn(|cx| {
        // Always register before checking the ring, including after a spurious
        // interrupt. Publication before registration is visible in this check.
        slot.register(cx.waker());
        match check()? {
            Readiness::Ready(value) => Poll::Ready(Ok(value)),
            Readiness::Park => Poll::Pending,
            Readiness::Yield => {
                cx.waker().wake_by_ref();
                Poll::Pending
            }
        }
    })
    .await
}

impl<H, const N: usize, const E: usize> TransportError for Sender<'_, H, N, E> {
    type Error = Error;
}
impl<H, const N: usize, const E: usize> TransportError for Receiver<'_, H, N, E> {
    type Error = Error;
}

impl<H: TxReady, const N: usize, const E: usize> TrySendTransport for Sender<'_, H, N, E> {
    fn try_send(&mut self, data: &[u8]) -> Result<(), TryError<Error>> {
        immediate(
            self.device
                .send(self.ep.addr, self.destination, data, false),
        )
    }
    fn max_send_size(&self) -> usize {
        MTU
    }
}

impl<H: TxReady, const N: usize, const E: usize> TryRecvTransport for Receiver<'_, H, N, E> {
    fn try_recv(&mut self, out: &mut [u8]) -> Result<usize, TryError<Error>> {
        let (len, src) = immediate(self.device.recv(self.ep.addr, out))?;
        self.source = Some(src);
        Ok(len)
    }
    fn max_recv_size(&self) -> usize {
        MTU
    }
}

impl<H: TxReady, const N: usize, const E: usize> SendTransport for Sender<'_, H, N, E> {
    async fn send(&mut self, data: &[u8]) -> Result<(), Error> {
        struct Waiting<'a>(&'a Endpoint);
        impl Drop for Waiting<'_> {
            fn drop(&mut self) {
                critical_section::with(|cs| self.0.waiting.borrow(cs).set(false));
            }
        }
        critical_section::with(|cs| self.ep.waiting.borrow(cs).set(true));
        let _waiting = Waiting(self.ep);
        wait(&self.ep.send, || {
            self.device
                .send(self.ep.addr, self.destination, data, false)
        })
        .await
    }
    fn max_send_size(&self) -> usize {
        MTU
    }
}

impl<H: TxReady, const N: usize, const E: usize> RecvTransport for Receiver<'_, H, N, E> {
    async fn recv(&mut self, out: &mut [u8]) -> Result<usize, Error> {
        let (len, src) = wait(&self.ep.recv, || self.device.recv(self.ep.addr, out)).await?;
        self.source = Some(src);
        Ok(len)
    }
    fn max_recv_size(&self) -> usize {
        MTU
    }
}

/// The shared bus installed by generated firmware. No task waits for Linux
/// during synchronous init. The first connecting endpoint attaches both rings.
pub struct Bus<H, const E: usize> {
    hw: once_cell::sync::OnceCell<H>,
    device: once_cell::sync::OnceCell<RpmsgRemote<H, 16, E>>,
}

impl<H: TxReady, const E: usize> Default for Bus<H, E> {
    fn default() -> Self {
        Self::new()
    }
}

impl<H: TxReady, const E: usize> Bus<H, E> {
    pub const fn new() -> Self {
        Self {
            hw: once_cell::sync::OnceCell::new(),
            device: once_cell::sync::OnceCell::new(),
        }
    }

    /// Install the register model after claiming the HAL singleton.
    pub fn install(&self, hw: H) {
        assert!(self.hw.set(hw).is_ok(), "RPMsg bus already installed");
    }

    /// The vector may run before Linux has configured the device.
    ///
    /// Restarting this core does not reset the mailbox, so a line the previous firmware
    /// armed can fire as early as the NVIC enable. Mask it until attachment arms it
    /// again. Leave the signal pending, so that arming delivers it.
    pub fn service_interrupt(&self) {
        if let Some(device) = self.device.get() {
            return device.service_interrupt();
        }
        let mask = |hw: &H| {
            // SAFETY: the set came from `asserted` in the same critical section.
            critical_section::with(|_| unsafe { hw.disarm_all(hw.asserted()) });
        };
        match self.hw.get() {
            Some(hw) => mask(hw),
            // SAFETY: only the vector for this bus's mailbox calls this before `install`,
            // and `PHYS_BASE` is that instance's window.
            None => mask(&unsafe { H::at(H::PHYS_BASE) }),
        }
    }

    /// Wait for a negotiated name-service device, then share one attachment.
    ///
    /// # Safety
    /// The generated mappings, mailbox ownership and driver snapshot must meet
    /// the requirements of [RpmsgRemote::attach] for the lifetime of the bus.
    pub async unsafe fn ready(
        &self,
        lines: [u8; 2],
        addresses: [u32; E],
        mut driver: impl FnMut() -> Option<(u32, [u32; 2])>,
        memory: impl FnOnce() -> Memory,
    ) -> Result<&RpmsgRemote<H, 16, E>, Error> {
        if let Some(device) = self.device.get() {
            return Ok(device);
        }
        let hw = self.hw.get().ok_or(Error::NotConnected)?;
        let (features, rings) = poll_fn(|cx| match driver() {
            Some(driver) => Poll::Ready(driver),
            None => {
                cx.waker().wake_by_ref();
                Poll::Pending
            }
        })
        .await;
        if features & 1 == 0 {
            return Err(Error::NameServiceUnavailable);
        }
        let mut first = false;
        let device = self.device.get_or_try_init(|| {
            first = true;
            // SAFETY: the caller guarantees the mapped windows and mailbox.
            // Only the winning initializer acquires the device cursors.
            unsafe { RpmsgRemote::attach(hw.clone(), lines, addresses, memory(), rings) }
        })?;
        // Publish the device to the vector before unmasking the hardware.
        if first {
            device.arm();
        }
        Ok(device)
    }
}
