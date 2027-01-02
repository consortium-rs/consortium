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

#[cfg(unix)]
#[path = "remote/interop.rs"]
mod interop;

use atomic_waker::AtomicWaker;
use consortium_core::{
    RecvTransport, SendTransport, TryError, TryRecvTransport, TrySendTransport, UncachedRegion,
    bell::{BellError, BellHw, TxReady},
};
use consortium_ipc_rpmsg::{
    remote::{Error, Mapping, Memory, RpmsgRemote},
    vring::{Buffer, HostRing, Used},
    wire::{Header, MTU},
};
use std::{
    pin::pin,
    ptr::NonNull,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering::SeqCst},
    },
    task::{Context, Poll, Wake, Waker},
};

#[derive(Default)]
struct Registers {
    busy: AtomicU32,
    incoming: AtomicU32,
    armed: AtomicU32,
    kicks: AtomicU32,
    acks: AtomicU32,
    wakers: [AtomicWaker; 2],
}

#[derive(Clone, Default)]
struct Mailbox(Arc<Registers>);

std::thread_local! {
    /// The registers at `PHYS_BASE`, private to each test's thread.
    static WINDOW: Mailbox = Mailbox::default();
}

impl TxReady for Mailbox {
    fn tx_ready(&self, line: u8) -> bool {
        self.0.busy.load(SeqCst) & (1 << line) == 0
    }
}

// SAFETY: two simulated lines, each bit models the raw state of that line.
unsafe impl BellHw for Mailbox {
    type Line = u8;
    const PHYS_BASE: usize = 0;
    const CHANNELS: u8 = 2;
    const BUSY_IS_PENDING: bool = true;
    unsafe fn at(_: usize) -> Self {
        WINDOW.with(Clone::clone)
    }
    fn line(id: u8) -> u8 {
        id
    }
    fn ring(&self, line: u8) -> Result<(), BellError> {
        if self.0.busy.fetch_or(1 << line, SeqCst) & (1 << line) != 0 {
            return Err(BellError::Busy);
        }
        self.0.kicks.fetch_add(1, SeqCst);
        Ok(())
    }
    fn raw_pending(&self, line: u8) -> bool {
        self.asserted() & (1 << line) != 0
    }
    unsafe fn ack(&self, line: u8) {
        self.0.incoming.fetch_and(!(1 << line), SeqCst);
        self.0.acks.fetch_add(1, SeqCst);
    }
    unsafe fn arm(&self, line: u8) {
        self.0.armed.fetch_or(1 << line, SeqCst);
    }
    unsafe fn disarm(&self, line: u8) {
        self.0.armed.fetch_and(!(1 << line), SeqCst);
    }
    fn asserted(&self) -> u32 {
        self.0.incoming.load(SeqCst)
    }
    unsafe fn disarm_all(&self, lines: u32) {
        self.0.armed.fetch_and(!lines, SeqCst);
    }
    fn waker(&self, id: u8) -> &AtomicWaker {
        &self.0.wakers[id as usize]
    }
}

const BASE: u64 = 0x8000;
const DA: [u32; 2] = [0x1000, 0x2000];
type Device = RpmsgRemote<Mailbox, 2, 2>;

struct Link {
    regs: Arc<Registers>,
    device: Device,
    host: Host,
}

struct Host {
    tx: HostRing<2>,
    rx: HostRing<2>,
    pool: *mut u8,
    _storage: Box<[u128; 144]>,
}

impl Link {
    fn attach(lines: [u8; 2], da: [u32; 2]) -> Result<Self, Error> {
        let mut storage = Box::new([0u128; 144]);
        let base = storage.as_mut_ptr().cast::<u8>();
        let pool = base.wrapping_add(256);
        let mapping = |ptr, da, len| Mapping {
            da,
            // SAFETY: the Link owns both 128-byte rings and four 512-byte buffers.
            region: unsafe { UncachedRegion::new(ptr, len) },
        };
        let host = |ptr| {
            // SAFETY: aligned, disjoint regions in storage, initialized before attachment.
            unsafe { HostRing::new(NonNull::new(ptr).unwrap(), 128, 16, BASE..BASE + 2048) }
                .unwrap()
        };
        let tx = host(base);
        let rx = host(base.wrapping_add(128));
        let memory = Memory {
            rings: [
                mapping(base, 0x1000, 128),
                mapping(base.wrapping_add(128), 0x2000, 128),
            ],
            buffers: mapping(pool, BASE, 2048),
            align: 16,
        };
        let hw = Mailbox::default();
        let regs = hw.0.clone();
        // SAFETY: both queues have just been initialized. The host and remote
        // access the retained allocation sequentially using virtio ownership.
        let device = unsafe { Device::attach(hw, lines, [100, 101], memory, da) }?;
        device.arm();
        Ok(Self {
            regs,
            device,
            host: Host {
                tx,
                rx,
                pool,
                _storage: storage,
            },
        })
    }

    fn new() -> Self {
        Self::attach([0, 1], DA).unwrap()
    }
}
impl Host {
    fn empty(&mut self, index: u16) {
        self.tx
            .offer(Buffer {
                index,
                addr: BASE + u64::from(index) * 512,
                len: 512,
                writable: true,
            })
            .unwrap();
    }

    fn incoming(&mut self, index: u16, dst: u32, payload: &[u8]) {
        let offset = 1024 + usize::from(index) * 512;
        assert!(index < 2);
        // SAFETY: Linux owns this 512-byte slot until offer.
        let buf = unsafe { std::slice::from_raw_parts_mut(self.pool.wrapping_add(offset), 512) };
        Header {
            src: 1024,
            dst,
            len: payload.len() as u16,
            flags: 0,
        }
        .encode(buf)
        .unwrap();
        buf[16..16 + payload.len()].copy_from_slice(payload);
        self.rx
            .offer(Buffer {
                index,
                addr: BASE + offset as u64,
                len: 16 + payload.len() as u32,
                writable: false,
            })
            .unwrap();
    }
}

#[test]
fn checks_driver_addresses_and_mailbox_before_arming() {
    for da in [
        [0, 0x2000],
        [0x1010, 0x2040],
        [0x1000, 0x2001],
        [0x1000, u32::MAX],
    ] {
        assert!(matches!(Link::attach([0, 1], da), Err(Error::Mapping)));
    }
    assert!(matches!(Link::attach([0, 2], DA), Err(Error::Mailbox)));
    let link = Link::new();
    assert!(link.device.endpoint(99, 0).is_err());
    let _pair = link.device.endpoint(100, 0).unwrap();
    assert!(link.device.endpoint(100, 0).is_err());
}

#[test]
fn ipcc_scan_before_free_never_publishes_into_the_gap() {
    let mut link = Link::new();
    link.host.empty(0);
    link.host.empty(1);
    let (mut tx, _) = link.device.endpoint(100, 1024).unwrap();
    tx.try_send(b"one").unwrap();
    // Linux has scanned the queue but has not released the mailbox yet.
    assert_eq!(link.host.tx.collect(), Ok(Some(Used { index: 0, len: 19 })));
    assert_eq!(tx.try_send(b"two"), Err(TryError::WouldBlock));
    assert_eq!(
        tx.try_send(&[0; MTU + 1]),
        Err(TryError::Fail(Error::FrameTooLarge))
    );
    assert_eq!(link.host.tx.collect(), Ok(None));
    link.regs.busy.store(0, SeqCst);
    tx.set_destination(1025);
    tx.try_send(b"two").unwrap();
    assert_eq!(link.host.tx.collect(), Ok(Some(Used { index: 1, len: 19 })));
    // SAFETY: the driver reclaimed slot one above.
    let bytes = unsafe { std::slice::from_raw_parts(link.host.pool.wrapping_add(512), 19) };
    let (header, data) = Header::decode(bytes).unwrap();
    assert_eq!((header.src, header.dst, data), (100, 1025, &b"two"[..]));
    assert_eq!(link.regs.kicks.load(SeqCst), 2);
}

#[test]
fn stalled_endpoint_retains_buffers_and_short_read_retries() {
    let mut link = Link::new();
    link.host.incoming(0, 100, b"slow");
    link.host.incoming(1, 101, b"fast");
    let (_, mut slow) = link.device.endpoint(100, 0).unwrap();
    let (_, mut fast) = link.device.endpoint(101, 0).unwrap();
    let mut out = [0; 4];
    assert_eq!(
        fast.try_recv(&mut out[..2]),
        Err(TryError::Fail(Error::BufferTooSmall))
    );
    assert_eq!(link.host.rx.collect(), Ok(None));
    assert_eq!(fast.try_recv(&mut out), Ok(4));
    assert_eq!(&out, b"fast");
    assert_eq!(fast.source(), Some(1024));
    assert_eq!(link.host.rx.collect(), Ok(Some(Used { index: 1, len: 0 })));
    assert_eq!(fast.try_recv(&mut out), Err(TryError::WouldBlock));
    assert_eq!(slow.try_recv(&mut out), Err(TryError::WouldBlock));
    assert_eq!(&out, b"fast");
    assert_eq!(link.host.rx.collect(), Ok(None));
    link.regs.busy.store(0, SeqCst);
    assert_eq!(slow.try_recv(&mut out), Ok(4));
    assert_eq!(&out, b"slow");
    assert_eq!(link.host.rx.collect(), Ok(Some(Used { index: 0, len: 0 })));
    assert_eq!(link.regs.kicks.load(SeqCst), 2);
    link.regs.busy.store(0, SeqCst);
    link.regs.incoming.store(3, SeqCst);
    link.device.service_interrupt();
    assert_eq!(link.regs.kicks.load(SeqCst), 2);
    assert_eq!(link.regs.acks.load(SeqCst), 2);
    assert_eq!(link.regs.armed.load(SeqCst), 3);
}

struct Counter(AtomicU32, Arc<Registers>);
impl Wake for Counter {
    fn wake(self: Arc<Self>) {
        assert_eq!(self.1.incoming.load(SeqCst), 0, "ack before wake");
        self.0.fetch_add(1, SeqCst);
    }
}

#[test]
fn shared_line_wakes_both_directions_and_yields_until_free() {
    let mut link = Link::attach([1, 1], DA).unwrap();
    let w = Arc::new(Counter(AtomicU32::new(0), link.regs.clone()));
    let waker = Waker::from(w.clone());
    let mut cx = Context::from_waker(&waker);
    let (mut tx, mut rx) = link.device.endpoint(100, 0).unwrap();
    let (_, mut other) = link.device.endpoint(101, 0).unwrap();
    let mut buf = [0; 8];
    let mut buf2 = [0; 8];
    let mut send = pin!(tx.send(b"data"));
    let mut recv = pin!(rx.recv(&mut buf));
    let mut second = pin!(other.recv(&mut buf2));
    assert!(send.as_mut().poll(&mut cx).is_pending());
    assert!(recv.as_mut().poll(&mut cx).is_pending());
    assert!(second.as_mut().poll(&mut cx).is_pending());
    assert_eq!(w.0.load(SeqCst), 0);
    link.regs.incoming.store(2, SeqCst);
    link.device.service_interrupt();
    assert_eq!(w.0.load(SeqCst), 3);
    assert_eq!(link.regs.acks.load(SeqCst), 1);
    assert_eq!(link.regs.armed.load(SeqCst), 2);
    link.regs.busy.store(2, SeqCst);
    assert!(send.as_mut().poll(&mut cx).is_pending());
    assert_eq!(w.0.load(SeqCst), 4);
    link.regs.busy.store(0, SeqCst);
    link.host
        .tx
        .offer(Buffer {
            index: 0,
            addr: BASE,
            len: 512,
            writable: true,
        })
        .unwrap();
    assert_eq!(send.as_mut().poll(&mut cx), Poll::Ready(Ok(())));
}

#[test]
fn unknown_destination_returns_credit_and_waiting_receiver_retries_notification() {
    let mut link = Link::new();
    link.host.incoming(0, 999, b"unknown");
    link.regs.busy.store(2, SeqCst);
    let (_, mut rx) = link.device.endpoint(100, 0).unwrap();
    let w = Arc::new(Counter(AtomicU32::new(0), link.regs.clone()));
    let waker = Waker::from(w.clone());
    let mut cx = Context::from_waker(&waker);
    let mut buf = [0; 8];
    let mut recv = pin!(rx.recv(&mut buf));
    assert!(recv.as_mut().poll(&mut cx).is_pending());
    assert_eq!(w.0.load(SeqCst), 1);
    assert_eq!(link.host.rx.collect(), Ok(Some(Used { index: 0, len: 0 })));
    link.regs.busy.store(0, SeqCst);
    assert!(recv.as_mut().poll(&mut cx).is_pending());
    assert_eq!(link.regs.kicks.load(SeqCst), 1);
    assert_eq!(w.0.load(SeqCst), 1);
}

#[test]
fn malformed_rx_is_returned_and_invalid_tx_is_never_published() {
    let mut link = Link::new();
    link.host.incoming(0, 100, b"bad");
    // SAFETY: simulate a corrupt host length before any device access.
    unsafe { link.host.pool.wrapping_add(1024 + 12).write_volatile(4) };
    link.host.incoming(1, 100, b"ok");
    link.host
        .tx
        .offer(Buffer {
            index: 0,
            addr: BASE,
            len: 512,
            writable: false,
        })
        .unwrap();
    let (mut tx, mut rx) = link.device.endpoint(100, 0).unwrap();
    let mut out = [0; 8];
    assert_eq!(
        rx.try_recv(&mut out),
        Err(TryError::Fail(Error::InvalidFrame))
    );
    assert_eq!(link.host.rx.collect(), Ok(Some(Used { index: 0, len: 0 })));
    link.regs.busy.store(0, SeqCst);
    assert_eq!(rx.try_recv(&mut out), Ok(2));
    assert_eq!(&out[..2], b"ok");
    assert!(matches!(
        tx.try_send(b"bad"),
        Err(TryError::Fail(Error::Ring(_)))
    ));
    assert_eq!(link.host.tx.collect(), Ok(None));
}

#[test]
fn ipcc_receive_retries_without_other_waiters_or_interrupts() {
    let mut link = Link::new();
    let (_, mut rx) = link.device.endpoint(100, 0).unwrap();
    link.host.incoming(0, 100, b"first");
    link.host.incoming(1, 100, b"next");
    let mut buf = [0; 8];
    assert_eq!(rx.try_recv(&mut buf), Ok(5));
    // Linux has scanned the first credit but has not freed the IPCC line.
    assert_eq!(link.host.rx.collect(), Ok(Some(Used { index: 0, len: 0 })));
    let w = Arc::new(Counter(AtomicU32::new(0), link.regs.clone()));
    let waker = Waker::from(w.clone());
    let mut cx = Context::from_waker(&waker);
    {
        let mut recv = pin!(rx.recv(&mut buf));
        assert!(recv.as_mut().poll(&mut cx).is_pending());
        assert_eq!(w.0.load(SeqCst), 1);
        assert_eq!(link.host.rx.collect(), Ok(None));
        link.regs.busy.store(0, SeqCst);
        assert_eq!(recv.as_mut().poll(&mut cx), Poll::Ready(Ok(4)));
    }
    assert_eq!(&buf[..4], b"next");
    assert_eq!(link.regs.kicks.load(SeqCst), 2);
    assert_eq!(link.host.rx.collect(), Ok(Some(Used { index: 1, len: 0 })));
}

#[test]
fn cancellation_drops_registration_and_preserves_frame_on_busy_line() {
    let mut link = Link::new();
    let (_, mut rx) = link.device.endpoint(100, 0).unwrap();
    link.host.incoming(0, 100, b"x");
    link.regs.busy.store(2, SeqCst);
    let w = Arc::new(Counter(AtomicU32::new(0), link.regs.clone()));
    let waker = Waker::from(w.clone());
    let mut buf = [0; 8];
    {
        let mut cancelled = pin!(rx.recv(&mut buf));
        assert!(
            cancelled
                .as_mut()
                .poll(&mut Context::from_waker(&waker))
                .is_pending()
        );
    }
    assert_eq!(w.0.load(SeqCst), 1);
    assert_eq!(rx.source(), None);
    link.regs.busy.store(0, SeqCst);
    link.regs.incoming.store(1, SeqCst);
    link.device.service_interrupt();
    assert_eq!(w.0.load(SeqCst), 1);
    assert_eq!(rx.try_recv(&mut buf), Ok(1));
    assert_eq!(buf[0], b'x');
    assert_eq!(link.regs.kicks.load(SeqCst), 1);
}

#[test]
fn cancellation_drops_registration_and_next_waiter_retries_deferred_kick() {
    let mut link = Link::new();
    let (_, mut first) = link.device.endpoint(100, 0).unwrap();
    let (_, mut second) = link.device.endpoint(101, 0).unwrap();
    let w = Arc::new(Counter(AtomicU32::new(0), link.regs.clone()));
    let waker = Waker::from(w.clone());
    let mut cx = Context::from_waker(&waker);
    let mut buf = [0; 8];
    {
        let mut cancelled = pin!(first.recv(&mut buf));
        assert!(cancelled.as_mut().poll(&mut cx).is_pending());
    }
    link.regs.incoming.store(1, SeqCst);
    link.device.service_interrupt();
    assert_eq!(w.0.load(SeqCst), 0);
    let mut waiting = pin!(first.recv(&mut buf));
    assert!(waiting.as_mut().poll(&mut cx).is_pending());
    link.regs.busy.store(2, SeqCst);
    // Drain an unknown destination while a different endpoint is parked.
    link.host.incoming(0, 999, b"x");
    assert_eq!(second.try_recv(&mut [0; 8]), Err(TryError::WouldBlock));
    assert_eq!(w.0.load(SeqCst), 1);
    assert!(waiting.as_mut().poll(&mut cx).is_pending());
    assert_eq!(w.0.load(SeqCst), 2);
    link.regs.busy.store(0, SeqCst);
    assert!(waiting.as_mut().poll(&mut cx).is_pending());
    assert_eq!(link.regs.kicks.load(SeqCst), 1);
}

#[test]
fn suppression_and_fifo_hold_with_shared_mailbox() {
    let mut link = Link::attach([1, 1], DA).unwrap();
    link.host.tx.set_interrupts(false);
    link.host.rx.set_interrupts(false);
    link.host.empty(0);
    link.host.incoming(1, 100, b"one");
    link.host.incoming(0, 100, b"two");
    let (mut tx, mut rx) = link.device.endpoint(100, 1024).unwrap();
    tx.try_send(&[7; MTU]).unwrap();
    assert_eq!(
        link.host.tx.collect(),
        Ok(Some(Used { index: 0, len: 512 }))
    );
    let mut buf = [0; 3];
    for (index, expected) in [(1, b"one"), (0, b"two")] {
        {
            let mut recv = pin!(rx.recv(&mut buf));
            assert_eq!(
                recv.as_mut().poll(&mut Context::from_waker(Waker::noop())),
                Poll::Ready(Ok(3))
            );
        }
        assert_eq!(link.host.rx.collect(), Ok(Some(Used { index, len: 0 })));
        assert_eq!(&buf, expected);
    }
    assert_eq!(link.regs.kicks.load(SeqCst), 0);
}

#[test]
fn shared_line_serializes_rx_credit_and_tx_publication() {
    let mut link = Link::attach([1, 1], DA).unwrap();
    link.host.incoming(0, 100, b"cmd");
    link.host.empty(0);
    let (mut tx, mut rx) = link.device.endpoint(100, 1024).unwrap();
    link.regs.busy.store(2, SeqCst);
    assert_eq!(rx.try_recv(&mut [0; 3]), Err(TryError::WouldBlock));
    link.regs.busy.store(0, SeqCst);
    assert_eq!(rx.try_recv(&mut [0; 3]), Ok(3));
    assert_eq!(tx.try_send(b"result"), Err(TryError::WouldBlock));
    assert_eq!(link.regs.kicks.load(SeqCst), 1);
    assert_eq!(link.host.rx.collect(), Ok(Some(Used { index: 0, len: 0 })));
    assert_eq!(link.host.tx.collect(), Ok(None));
    link.regs.busy.store(0, SeqCst);
    tx.try_send(b"result").unwrap();
    assert_eq!(link.regs.kicks.load(SeqCst), 2);
}

use consortium_core::{Connect, Split, ipc::hello};
use consortium_ipc_rpmsg::{
    Params, RAW_SERVICE,
    remote::Channel,
    wire::{NS_ADDR, NameService},
};

fn hello_packet(fingerprint: u64, nonce: u32) -> Vec<u8> {
    let frame = hello::Frame {
        kind: hello::Kind::Hello,
        fingerprint,
        nonce,
    };
    let mut bytes = vec![0];
    bytes.extend(hello::encode(frame));
    bytes
}

impl Host {
    fn sent(&mut self) -> (Header, Vec<u8>) {
        let used = self.tx.collect().unwrap().unwrap();
        // SAFETY: collect gave the driver ownership of this completed descriptor.
        let bytes = unsafe {
            std::slice::from_raw_parts(
                self.pool.wrapping_add(512 * usize::from(used.index)),
                used.len as usize,
            )
        };
        let (h, data) = Header::decode(bytes).unwrap();
        (h, data.to_vec())
    }
}

/// The copies move whole words, so check each length around a word boundary and the MTU.
#[test]
fn every_payload_length_survives_both_directions() {
    let data: [u8; MTU] = core::array::from_fn(|i| (i % 251) as u8 + 1);
    for len in 0..=MTU {
        let mut link = Link::new();
        let (mut tx, mut rx) = link.device.endpoint(100, 1024).unwrap();
        link.host.incoming(0, 100, &data[..len]);
        let mut out = [0; MTU + 1];
        assert_eq!(rx.try_recv(&mut out[..len]), Ok(len));
        assert_eq!(out[..len], data[..len]);
        assert!(out[len..].iter().all(|&b| b == 0));
        link.regs.busy.store(0, SeqCst);
        link.host.empty(0);
        tx.try_send(&data[..len]).unwrap();
        let (header, sent) = link.host.sent();
        assert_eq!((header.src, header.dst), (100, 1024));
        assert_eq!(sent, data[..len]);
        // SAFETY: slot zero has 512 bytes, and the device has returned it.
        let slot = unsafe { std::slice::from_raw_parts(link.host.pool, 512) };
        assert!(slot[16 + len..].iter().all(|&b| b == 0));
    }
}

#[tokio::test]
async fn remote_first_reconnects_without_reannouncing_or_losing_hello() {
    let mut link = Link::new();
    link.host.empty(0);
    link.host.empty(1);
    link.host.tx.set_interrupts(false);
    let params = Params::Consortium(13);
    let mut channel = link.device.channel(100, RAW_SERVICE).unwrap();
    {
        let mut connect = pin!(channel.connect(params));
        assert!(
            connect
                .as_mut()
                .poll(&mut Context::from_waker(Waker::noop()))
                .is_pending()
        );
    }
    let (h, bytes) = link.host.sent();
    assert_eq!((h.src, h.dst), (100, NS_ADDR));
    let ns = NameService::decode(&bytes).unwrap();
    assert_eq!(
        (ns.name, ns.addr, ns.destroy),
        (RAW_SERVICE.as_bytes(), 100, false)
    );
    link.host.incoming(0, 100, &hello_packet(13, 1));
    channel.connect(params).await.unwrap();
    let (h, bytes) = link.host.sent();
    assert_eq!((h.src, h.dst), (100, 1024));
    assert_eq!(hello::decode(&bytes[1..]).unwrap().nonce, 1);
    let (tx, mut rx) = channel.split();
    assert_eq!(tx.max_send_size(), 495);
    let mut out = [0; MTU];
    link.regs.busy.store(0, SeqCst);
    link.host.incoming(1, 100, &hello_packet(13, 2));
    assert_eq!(rx.recv(&mut out).await, Err(Error::PeerRestarted));
    let mut channel = Channel::reunite(tx, rx).unwrap();
    link.host.empty(0);
    channel.connect(params).await.unwrap();
    let (h, bytes) = link.host.sent();
    assert_eq!(h.dst, 1024);
    let ack = hello::decode(&bytes[1..]).unwrap();
    assert_eq!((ack.kind, ack.nonce), (hello::Kind::Ack, 2));
    let (mut tx, mut rx) = channel.split();
    link.host.rx.collect().unwrap().unwrap();
    link.host.empty(1);
    let data = hello_packet(13, 3);
    tx.send(&data).await.unwrap();
    let (_, frame) = link.host.sent();
    link.regs.busy.store(0, SeqCst);
    link.host.incoming(0, 100, &frame);
    assert_eq!(rx.recv(&mut [0; 2]).await, Err(Error::BufferTooSmall));
    let n = rx.recv(&mut out).await.unwrap();
    assert_eq!(&out[..n], data);
}

#[tokio::test]
async fn linux_first_mismatch_still_receives_ack() {
    let mut link = Link::new();
    link.host.tx.set_interrupts(false);
    link.host.empty(0);
    link.host.empty(1);
    link.host.incoming(0, 100, &hello_packet(42, 7));
    let mut channel = link.device.channel(100, RAW_SERVICE).unwrap();
    assert_eq!(
        channel.connect(Params::Consortium(99)).await,
        Err(Error::SchemaMismatch {
            expected: 99,
            actual: 42
        })
    );
    link.host.sent();
    let (_, bytes) = link.host.sent();
    assert_eq!(
        hello::decode(&bytes[1..]),
        Some(hello::Frame {
            kind: hello::Kind::Ack,
            fingerprint: 99,
            nonce: 7
        })
    );
}

#[tokio::test]
async fn foreign_linux_first_frame_is_kept_and_unmodified() {
    let mut link = Link::new();
    link.host.tx.set_interrupts(false);
    link.host.empty(0);
    link.host.empty(1);
    link.host.incoming(0, 100, &[0; MTU]);
    let mut channel = link.device.channel(100, "vendor").unwrap();
    channel.connect(Params::Foreign).await.unwrap();
    let (mut tx, mut rx) = channel.split();
    let mut out = [1; MTU];
    assert_eq!(rx.recv(&mut out).await, Ok(MTU));
    assert_eq!(out, [0; MTU]);
    tx.send(&out).await.unwrap();
    assert_eq!(
        NameService::decode(&link.host.sent().1).unwrap().name,
        b"vendor"
    );
    let (header, payload) = link.host.sent();
    assert_eq!(header.dst, 1024);
    assert_eq!(payload, out);
}

/// A core restart does not reset the mailbox, so lines armed by the previous firmware
/// can fire before this one is ready. The vector must mask them or it never returns to
/// the task that attaches the bus.
#[test]
fn bus_masks_lines_left_armed_by_a_previous_run() {
    use consortium_ipc_rpmsg::remote::Bus;
    let hw = WINDOW.with(Clone::clone);
    let bus = Bus::<_, 1>::new();
    for installed in [false, true] {
        if installed {
            bus.install(hw.clone());
        }
        hw.0.armed.store(0b11, SeqCst);
        hw.0.incoming.store(0b01, SeqCst);
        bus.service_interrupt();
        assert_eq!(hw.0.armed.load(SeqCst), 0b10, "installed={installed}");
        // Arming after attachment must still deliver this notification.
        assert_eq!(hw.0.incoming.load(SeqCst), 0b01);
    }
}

#[test]
fn generated_bus_waits_for_linux_and_arms_once() {
    use consortium_ipc_rpmsg::remote::Bus;
    let mut storage = Box::new([0u128; 192]);
    let base = storage.as_mut_ptr().cast::<u8>();
    let memory = || {
        let mapping = |offset, da| Mapping {
            da,
            // SAFETY: three disjoint aligned KiB windows in storage, kept
            // alive until after both the attached bus and the futures drop.
            region: unsafe { UncachedRegion::new(base.wrapping_add(offset), 1024) },
        };
        Memory {
            rings: [mapping(0, 0x1000), mapping(1024, 0x2000)],
            buffers: mapping(2048, BASE),
            align: 16,
        }
    };
    let bus = Bus::new();
    let hw = Mailbox::default();
    bus.install(hw.clone());
    bus.service_interrupt();
    let mut cx = Context::from_waker(Waker::noop());
    let mut driver = None;
    // SAFETY: the simulated driver starts with zeroed rings, uses no
    // descriptors and never resets them while the bus is attached.
    let future = unsafe { bus.ready([0, 1], [100], || driver.replace((1, DA)), memory) };
    let mut ready = pin!(future);
    assert!(ready.as_mut().poll(&mut cx).is_pending());
    assert_eq!(hw.0.armed.load(SeqCst), 0);
    let Poll::Ready(Ok(first)) = ready.as_mut().poll(&mut cx) else {
        panic!("driver ready")
    };
    assert_eq!(hw.0.armed.load(SeqCst), 3);
    // SAFETY: the same bus and mappings are still live. Neither callback
    // should run once the shared device is published.
    let future = unsafe { bus.ready([0, 1], [100], || unreachable!(), || unreachable!()) };
    let mut again = pin!(future);
    let Poll::Ready(Ok(second)) = again.as_mut().poll(&mut cx) else {
        panic!("already attached")
    };
    assert!(std::ptr::eq(first, second));
}

#[tokio::test]
async fn debug_leaves_application_credit_and_yields_to_waiting_sends() {
    let mut link = Link::new();
    link.host.tx.set_interrupts(false);
    link.host.empty(0);
    link.host.empty(1);
    link.host.incoming(0, 100, &hello_packet(13, 1));
    let mut debug = link.device.channel(100, RAW_SERVICE).unwrap();
    debug.connect(Params::Consortium(13)).await.unwrap();
    link.host.sent();
    link.host.sent();
    let (mut tx, _) = debug.split();
    let (mut app, _) = link.device.endpoint(101, 1024).unwrap();
    link.host.empty(0);
    assert_eq!(tx.try_send_low_priority(b"last"), Err(TryError::WouldBlock));
    link.host.empty(1);
    tx.try_send_low_priority(b"one").unwrap();
    assert_eq!(
        tx.try_send_low_priority(b"second"),
        Err(TryError::WouldBlock)
    );
    // Collect the log without re-offering its buffer. Only application
    // descriptor 1 circulates while the console is stalled.
    link.host.sent();
    for seq in 0..1024u32 {
        assert_eq!(tx.try_send_low_priority(b"busy"), Err(TryError::WouldBlock));
        app.try_send(&seq.to_le_bytes()).unwrap();
        assert_eq!(link.host.sent().1, seq.to_le_bytes());
        link.host.empty(1);
    }
    app.try_send(b"application").unwrap();
    let mut waiting = Box::pin(app.send(b"priority"));
    assert!(
        waiting
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop()))
            .is_pending()
    );
    link.host.sent();
    link.host.empty(1);
    link.host.empty(0);
    assert_eq!(
        tx.try_send_low_priority(b"blocked"),
        Err(TryError::WouldBlock)
    );
    drop(waiting);
    tx.try_send_low_priority(b"returned").unwrap();
}
