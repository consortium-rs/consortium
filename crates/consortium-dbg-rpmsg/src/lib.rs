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

#![no_std]

use atomic_waker::AtomicWaker;
use consortium_core::{
    Connect, RecvTransport, Split, TransportError, TryError, TrySendTransport, bell::TxReady,
};
use consortium_ipc_rpmsg::{
    Params,
    remote::{Channel, ChannelTx, Error},
};
use core::{cell::RefCell, future::poll_fn, pin::pin, task::Poll};
use critical_section::{Mutex, with};

pub const MAX_FRAME: usize = 255;
pub const HEADER: usize = 10;
pub const VERSION: u8 = 1;
pub const PANIC: u8 = 1;
pub const SLOTS: usize = 8;
/// CDBG, protocol version, header size, negotiated frame limit.
pub const fn fingerprint(mtu: u8) -> u64 {
    u64::from_be_bytes([b'C', b'D', b'B', b'G', VERSION, HEADER as u8, 0, mtu])
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Record<'a> {
    pub frame: &'a [u8],
    pub sequence: u32,
    pub drops: u32,
    pub panic: bool,
}
pub fn parse(bytes: &[u8], mtu: u8) -> Option<Record<'_>> {
    if bytes.len() <= HEADER
        || bytes.len() > HEADER + usize::from(mtu)
        || bytes[0] != VERSION
        || bytes[1] & !PANIC != 0
    {
        return None;
    }
    Some(Record {
        sequence: u32::from_le_bytes(bytes[2..6].try_into().ok()?),
        drops: u32::from_le_bytes(bytes[6..10].try_into().ok()?),
        panic: bytes[1] & PANIC != 0,
        frame: &bytes[HEADER..],
    })
}
/// Reset at each negotiated hello. Differences wrap modulo 2^32.
#[derive(Default)]
pub struct Loss {
    last: Option<(u32, u32)>,
}
impl Loss {
    pub fn observe(&mut self, r: Record<'_>) -> u32 {
        match self.last.replace((r.sequence, r.drops)) {
            None => r.drops,
            Some((seq, drops)) => r
                .sequence
                .wrapping_sub(seq.wrapping_add(1))
                .max(r.drops.wrapping_sub(drops)),
        }
    }
}

#[derive(Clone, Copy)]
struct Slot {
    bytes: [u8; HEADER + MAX_FRAME],
    len: u8,
}
const EMPTY: Slot = Slot {
    bytes: [0; HEADER + MAX_FRAME],
    len: 0,
};

struct State<T> {
    output: Option<T>,
    connected: bool,
    seq: u32,
    refused: u32,
    failed: u32,
    head: usize,
    count: usize,
    slots: [Slot; SLOTS],
}

/// Exactly one drain owns the consumer. Producers never touch virtqueues.
pub struct Queue<T> {
    state: Mutex<RefCell<State<T>>>,
    wake: AtomicWaker,
    mtu: u8,
}
impl<T> Queue<T> {
    pub const fn new(mtu: u8) -> Self {
        assert!(mtu != 0);
        Self {
            mtu,
            wake: AtomicWaker::new(),
            state: Mutex::new(RefCell::new(State {
                output: None,
                connected: false,
                seq: 0,
                refused: 0,
                failed: 0,
                head: 0,
                count: 0,
                slots: [EMPTY; SLOTS],
            })),
        }
    }
    fn connect(&self, tx: T) {
        with(|cs| {
            let mut s = self.state.borrow_ref_mut(cs);
            s.connected = true;
            s.output = Some(tx);
        });
    }
    fn disconnect(&self) -> T {
        with(|cs| {
            let mut s = self.state.borrow_ref_mut(cs);
            s.connected = false;
            s.seq = 0;
            s.failed = 0;
            s.refused = 0;
            s.count = 0;
            s.output.take().expect("drain owns the session")
        })
    }
    pub fn overflow(&self) {
        with(|cs| {
            let mut s = self.state.borrow_ref_mut(cs);
            s.seq = s.seq.wrapping_add(1);
            s.refused = s.refused.wrapping_add(1);
        });
    }
    fn offer(&self, frame: &[u8]) -> bool {
        let accepted = with(|cs| {
            let mut s = self.state.borrow_ref_mut(cs);
            let seq = s.seq;
            s.seq = seq.wrapping_add(1);
            if !s.connected
                || s.count == SLOTS
                || frame.is_empty()
                || frame.len() > usize::from(self.mtu)
            {
                s.refused = s.refused.wrapping_add(1);
                return false;
            }
            let index = (s.head + s.count) % SLOTS;
            let drops = s.refused;
            let slot = &mut s.slots[index];
            slot.bytes[0] = VERSION;
            slot.bytes[1] = 0;
            slot.bytes[2..6].copy_from_slice(&seq.to_le_bytes());
            slot.bytes[6..10].copy_from_slice(&drops.to_le_bytes());
            slot.bytes[HEADER..HEADER + frame.len()].copy_from_slice(frame);
            slot.len = frame.len() as u8;
            s.count += 1;
            true
        });
        if accepted {
            self.wake.wake()
        }
        accepted
    }
}

impl<T> TransportError for &Queue<T> {
    type Error = core::convert::Infallible;
}
impl<T> TrySendTransport for &Queue<T> {
    fn try_send(&mut self, frame: &[u8]) -> Result<(), TryError<Self::Error>> {
        self.offer(frame).then_some(()).ok_or(TryError::WouldBlock)
    }
    fn max_send_size(&self) -> usize {
        self.mtu.into()
    }
}

pub trait Output {
    fn attempt(&mut self, bytes: &[u8]) -> bool;
}
impl<H: TxReady, const N: usize, const E: usize> Output for ChannelTx<'_, H, N, E> {
    fn attempt(&mut self, bytes: &[u8]) -> bool {
        self.try_send_low_priority(bytes).is_ok()
    }
}
impl<T: Output> Queue<T> {
    /// At most one immediate attempt. A panic while draining cannot alias TX.
    pub fn panic(&self) {
        self.drain_one(true);
    }
    fn drain_one(&self, panic: bool) -> bool {
        let Some((mut tx, mut slot, failed)) = with(|cs| {
            let mut s = self.state.borrow_ref_mut(cs);
            if s.count == 0 {
                return None;
            }
            let tx = s.output.take()?;
            let index = if panic {
                (s.head + s.count - 1) % SLOTS
            } else {
                s.head
            };
            let slot = s.slots[index];
            s.head = (index + 1) % SLOTS;
            s.count = if panic { 0 } else { s.count - 1 };
            Some((tx, slot, s.failed))
        }) else {
            return false;
        };
        // A private copy survives even if the ISR fills the vacated slot.
        let drops = u32::from_le_bytes(slot.bytes[6..10].try_into().unwrap()).wrapping_add(failed);
        slot.bytes[6..10].copy_from_slice(&drops.to_le_bytes());
        if panic {
            slot.bytes[1] = PANIC;
        }
        let ok = tx.attempt(&slot.bytes[..HEADER + usize::from(slot.len)]);
        with(|cs| {
            let mut s = self.state.borrow_ref_mut(cs);
            if !ok {
                s.failed = s.failed.wrapping_add(1);
            }
            s.output = Some(tx);
        });
        true
    }
}

impl<'a, H: TxReady, const N: usize, const E: usize> Queue<ChannelTx<'a, H, N, E>> {
    /// Drive control traffic even with an empty queue. A pending restart
    /// hello survives cancellation of the receive and reunification.
    pub async fn run(&self, mut channel: Channel<'a, H, N, E>) -> Result<(), Error> {
        let params = Params::Consortium(fingerprint(self.mtu));
        loop {
            match channel.connect(params).await {
                Ok(()) => {}
                Err(Error::SchemaMismatch { .. } | Error::InvalidFrame | Error::PeerRestarted) => {
                    embassy_futures::yield_now().await;
                    continue;
                }
                Err(e) => return Err(e),
            }
            let (tx, mut rx) = channel.split();
            self.connect(tx);
            let mut scratch = [0; 495];
            let failure = loop {
                let result = {
                    let mut recv = pin!(rx.recv(&mut scratch));
                    poll_fn(|cx| {
                        self.wake.register(cx.waker());
                        if let Poll::Ready(result) = recv.as_mut().poll(cx) {
                            return Poll::Ready(result);
                        }
                        if self.drain_one(false) {
                            cx.waker().wake_by_ref();
                        }
                        Poll::Pending
                    })
                    .await
                };
                match result {
                    Err(Error::PeerRestarted | Error::SchemaMismatch { .. }) => break None,
                    Err(Error::InvalidFrame) | Ok(_) => embassy_futures::yield_now().await,
                    Err(e) => break Some(e),
                }
            };
            let tx = self.disconnect();
            if let Some(e) = failure {
                return Err(e);
            }
            channel = Channel::reunite(tx, rx)?;
        }
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::vec::Vec;

    #[derive(Default)]
    struct Fake {
        busy: bool,
        sent: Vec<Vec<u8>>,
    }
    impl Output for Fake {
        fn attempt(&mut self, b: &[u8]) -> bool {
            if core::mem::take(&mut self.busy) {
                return false;
            }
            self.sent.push(b.to_vec());
            true
        }
    }

    #[test]
    fn saturation_is_bounded_and_reports_each_loss_once() {
        let q = Queue::new(255);
        for _ in 0..1000 {
            assert!(!q.offer(&[1]))
        }
        q.connect(Fake {
            busy: true,
            ..Fake::default()
        });
        let mut frame = [42; 255];
        for _ in 0..SLOTS {
            (&q).try_send(&frame).unwrap()
        }
        frame.fill(0);
        assert!(!q.offer(&frame));
        assert!(!q.offer(&[0; 256]));
        q.overflow();
        while q.drain_one(false) {}
        assert!(q.offer(&frame));
        q.drain_one(false);
        let tx = q.disconnect();
        assert_eq!(tx.sent.len(), SLOTS);
        let mut loss = Loss::default();
        let mut total = 0;
        for (i, b) in tx.sent.iter().enumerate() {
            let record = parse(b, 255).unwrap();
            assert_eq!(
                record.frame,
                if i == SLOTS - 1 { &frame } else { &[42; 255] }
            );
            total += loss.observe(record);
        }
        assert_eq!(total, 1004);
    }
    #[test]
    fn restart_discards_stale_records_and_panic_is_one_shot() {
        let q = Queue::new(3);
        q.panic();
        q.connect(Fake::default());
        assert!(q.offer(b"old"));
        assert!(q.disconnect().sent.is_empty());
        q.connect(Fake::default());
        assert!(!q.drain_one(false));
        assert!(q.offer(b"new"));
        q.panic();
        q.panic();
        let tx = q.disconnect();
        assert_eq!(tx.sent.len(), 1);
        assert_eq!(
            parse(&tx.sent[0], 3),
            Some(Record {
                frame: b"new",
                sequence: 0,
                drops: 0,
                panic: true
            })
        );
    }
    #[test]
    fn malformed_and_wrap() {
        let mut b = [0; HEADER + 2];
        assert!(parse(&b, 2).is_none());
        b[0] = VERSION;
        assert!(parse(&b, 1).is_none());
        assert!(parse(&b[..HEADER], 2).is_none());
        b[1] = 2;
        assert!(parse(&b, 2).is_none());
        let mut loss = Loss {
            last: Some((u32::MAX - 1, u32::MAX)),
        };
        let mut r = Record {
            frame: b"x",
            sequence: 0,
            drops: 0,
            panic: false,
        };
        assert_eq!(loss.observe(r), 1);
        r.sequence = 3;
        assert_eq!(loss.observe(r), 2);
        assert_ne!(fingerprint(1), fingerprint(2));
    }
}
