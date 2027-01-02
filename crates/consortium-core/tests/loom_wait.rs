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

#![cfg(loom)]

//! COM-C2.4: poll the actual wait futures. A pending first poll must
//! arrange a wake. Joining a producer is never itself evidence of a wake.
use std::{
    convert::Infallible,
    future::poll_fn,
    pin::pin,
    sync::Arc as StdArc,
    task::{Context, Poll, Wake, Waker},
};

use consortium_core::{
    Chan, Doorbell,
    bell::{BellA, BellError, BellHw, LineSet},
    gpio::{GpioDoorbell, GpioSignal},
    wait::{Readiness, park_until},
};
use embedded_hal::digital::{ErrorType, OutputPin};
use loom::{
    future::AtomicWaker,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering::*},
    },
    thread,
};

fn model(f: impl Fn() + Send + Sync + 'static) {
    let mut builder = loom::model::Builder::new();
    builder.preemption_bound = Some(2);
    builder.max_permutations = None;
    builder.max_duration = None;
    builder.check(f);
}

// Wake's receiver must be std::sync::Arc. All shared observations use loom.
#[derive(Default)]
struct Probe {
    woke: AtomicBool,
    check_mask: Option<Arc<AtomicU32>>,
}

impl Wake for Probe {
    fn wake(self: StdArc<Self>) {
        if let Some(enabled) = &self.check_mask {
            assert_eq!(enabled.load(Relaxed), 0, "wake before masking all lines");
        }
        self.woke.store(true, Release);
    }
}

struct Registers {
    status: AtomicU32,
    enabled: Arc<AtomicU32>,
    wakers: [AtomicWaker; 2],
}

#[derive(Clone)]
struct FakeBell(Arc<Registers>);

// SAFETY: the fake owns the register window. Clones share raw status and
// one waker per line. Only the selected bits are ever set or cleared.
unsafe impl BellHw for FakeBell {
    type Line = u8;
    const PHYS_BASE: usize = 0;
    const CHANNELS: u8 = 2;

    unsafe fn at(_: usize) -> Self {
        Self(Arc::new(Registers {
            status: AtomicU32::new(0),
            enabled: Arc::new(AtomicU32::new(0)),
            wakers: std::array::from_fn(|_| AtomicWaker::new()),
        }))
    }

    fn line(id: u8) -> u8 {
        id
    }

    fn ring(&self, line: u8) -> Result<(), BellError> {
        self.0.status.fetch_or(1 << line, Relaxed);
        Ok(())
    }

    fn raw_pending(&self, line: u8) -> bool {
        self.asserted() & (1 << line) != 0
    }

    unsafe fn ack(&self, line: u8) {
        self.0.status.fetch_and(!(1 << line), Relaxed);
    }

    unsafe fn arm(&self, line: u8) {
        // Split RMW, so a missing serialization boundary is observable.
        let old = self.0.enabled.load(Relaxed);
        self.0.enabled.store(old | (1 << line), Relaxed);
    }

    unsafe fn disarm(&self, line: u8) {
        self.mask(1 << line);
    }

    fn asserted(&self) -> LineSet {
        // A device register read sees the current value in modification order.
        self.0.status.fetch_or(0, Relaxed)
    }

    unsafe fn disarm_all(&self, lines: LineSet) {
        self.mask(lines);
    }

    fn waker(&self, id: u8) -> &AtomicWaker {
        &self.0.wakers[id as usize]
    }
}

impl FakeBell {
    fn mask(&self, lines: LineSet) {
        let old = self.0.enabled.load(Relaxed);
        self.0.enabled.store(old & !lines, Relaxed);
    }
}

type Bell = BellA<FakeBell>;

fn bell() -> Bell {
    // SAFETY: FakeBell::at creates a fresh owned window for this execution.
    unsafe { Bell::new_mapped(0) }
}

fn ch(id: u8) -> Chan {
    Chan::new::<Bell>(id).unwrap()
}

#[test]
fn ring_during_registration() {
    model(|| {
        let db = bell();
        let peer = db.clone();
        let producer = thread::spawn(move || {
            peer.ring(ch(0)).unwrap();
            peer.service_interrupt();
        });
        let probe = StdArc::new(Probe::default());
        let waker = Waker::from(probe.clone());
        let mut cx = Context::from_waker(&waker);
        let mut wait = pin!(db.wait(ch(0)));
        let first = wait.as_mut().poll(&mut cx);
        producer.join().unwrap();
        if first.is_pending() {
            assert!(probe.woke.load(Acquire), "missed registered waiter");
            assert_eq!(wait.as_mut().poll(&mut cx), Poll::Ready(Ok(ch(0))));
        } else {
            assert_eq!(first, Poll::Ready(Ok(ch(0))));
        }
        assert_eq!(db.hw().asserted(), 0);
        assert_eq!(db.hw().0.enabled.load(Relaxed), 0);
    });
}

#[test]
fn pending_before_arm() {
    model(|| {
        let db = bell();
        db.ring(ch(0)).unwrap();
        let mut cx = Context::from_waker(Waker::noop());
        assert_eq!(
            pin!(db.wait(ch(0))).poll(&mut cx),
            Poll::Ready(Ok(ch(0))),
            "arm consumed the pending signal"
        );
    });
}

#[test]
fn cancel_during_ring() {
    model(|| {
        let db = bell();
        let mut cx = Context::from_waker(Waker::noop());
        let mut wait = Box::pin(db.wait(ch(0)));
        assert!(wait.as_mut().poll(&mut cx).is_pending());
        let peer = db.clone();
        let producer = thread::spawn(move || {
            peer.ring(ch(0)).unwrap();
            peer.service_interrupt();
        });
        drop(wait);
        producer.join().unwrap();
        assert_eq!(db.hw().0.enabled.load(Relaxed), 0);
        assert!(db.hw().raw_pending(0), "cancel consumed the signal");
        assert_eq!(pin!(db.wait(ch(0))).poll(&mut cx), Poll::Ready(Ok(ch(0))));
    });
}

#[test]
fn both_lines_masked_before_wake() {
    model(|| {
        let db = bell();
        let probes = [0, 1].map(|_| {
            StdArc::new(Probe {
                check_mask: Some(db.hw().0.enabled.clone()),
                ..Probe::default()
            })
        });
        let wakers = probes.each_ref().map(|p| Waker::from(p.clone()));
        let mut a = pin!(db.wait(ch(0)));
        let mut b = pin!(db.wait(ch(1)));
        let mut cx_a = Context::from_waker(&wakers[0]);
        let mut cx_b = Context::from_waker(&wakers[1]);
        assert!(a.as_mut().poll(&mut cx_a).is_pending());
        assert!(b.as_mut().poll(&mut cx_b).is_pending());
        let peer = db.clone();
        let producer = thread::spawn(move || peer.ring(ch(0)).unwrap());
        db.ring(ch(1)).unwrap();
        producer.join().unwrap();
        db.service_interrupt();
        assert!(probes.iter().all(|p| p.woke.load(Acquire)));
        assert_eq!(a.as_mut().poll(&mut cx_a), Poll::Ready(Ok(ch(0))));
        assert_eq!(db.hw().asserted(), 2);
        assert_eq!(b.as_mut().poll(&mut cx_b), Poll::Ready(Ok(ch(1))));
    });
}

#[test]
fn service_cannot_mask_a_new_wait() {
    model(|| {
        let db = bell();
        let mut cx = Context::from_waker(Waker::noop());
        let mut old = pin!(db.wait(ch(0)));
        assert!(old.as_mut().poll(&mut cx).is_pending());
        db.ring(ch(0)).unwrap();
        let worker = db.clone();
        let irq = thread::spawn(move || worker.service_interrupt());
        assert_eq!(old.poll(&mut cx), Poll::Ready(Ok(ch(0))));
        let mut new = pin!(db.wait(ch(0)));
        assert!(new.as_mut().poll(&mut cx).is_pending());
        irq.join().unwrap();
        assert_eq!(
            db.hw().0.enabled.load(Relaxed),
            1,
            "stale service masked new wait"
        );
    });
}

// A fan-out with no stored permits. A ring takes only an existing
// subscription. The peer deliberately publishes outside this lock.
#[derive(Default)]
struct Edge {
    subscriber: Mutex<Option<Waker>>,
    ready: AtomicBool,
}

impl Doorbell for Edge {
    type Error = Infallible;

    fn ring(&self, _: Chan) -> Result<(), Infallible> {
        let waiter = self.subscriber.lock().unwrap().take();
        if let Some(w) = waiter {
            w.wake();
        }
        Ok(())
    }

    async fn wait(&self, ch: Chan) -> Result<Chan, Infallible> {
        let mut registered = false;
        poll_fn(|cx| {
            let mut slot = self.subscriber.lock().unwrap();
            if registered && slot.is_none() {
                return Poll::Ready(Ok(ch));
            }
            *slot = Some(cx.waker().clone());
            registered = true;
            Poll::Pending
        })
        .await
    }
}

#[test]
fn publish_during_subscribe() {
    model(|| {
        let mut edge = Arc::new(Edge::default());
        let peer = edge.clone();
        let producer = thread::spawn(move || {
            peer.ready.store(true, Release);
            peer.ring(ch(0)).unwrap();
        });
        let probe = StdArc::new(Probe::default());
        let waker = Waker::from(probe.clone());
        let mut cx = Context::from_waker(&waker);
        let mut wait = pin!(park_until(
            &mut edge,
            |e| &**e,
            ch(0),
            |e| e,
            |e| {
                Ok(if e.ready.load(Acquire) {
                    Readiness::Ready(())
                } else {
                    Readiness::Park
                })
            }
        ));
        let first = wait.as_mut().poll(&mut cx);
        producer.join().unwrap();
        if first.is_pending() {
            assert!(probe.woke.load(Acquire), "parked after lost edge");
            assert_eq!(wait.as_mut().poll(&mut cx), Poll::Ready(Ok(())));
        }
    });
}

struct Pin;
impl ErrorType for Pin {
    type Error = Infallible;
}
impl OutputPin for Pin {
    fn set_low(&mut self) -> Result<(), Infallible> {
        Ok(())
    }
    fn set_high(&mut self) -> Result<(), Infallible> {
        Ok(())
    }
}

loom::lazy_static! {
    static ref SIGNAL: GpioSignal = GpioSignal::new();
}

#[test]
fn gpio_wake_during_registration() {
    model(|| {
        let db = GpioDoorbell::new(Pin, &SIGNAL);
        let producer = thread::spawn(|| SIGNAL.wake());
        let probe = StdArc::new(Probe::default());
        let waker = Waker::from(probe.clone());
        let mut cx = Context::from_waker(&waker);
        let mut wait = pin!(db.wait(ch(0)));
        let first = wait.as_mut().poll(&mut cx);
        producer.join().unwrap();
        if first.is_pending() {
            assert!(probe.woke.load(Acquire), "GPIO lost wake");
            assert_eq!(wait.as_mut().poll(&mut cx), Poll::Ready(Ok(ch(0))));
        }
        assert!(pin!(db.wait(ch(0))).poll(&mut cx).is_pending());
    });
}
