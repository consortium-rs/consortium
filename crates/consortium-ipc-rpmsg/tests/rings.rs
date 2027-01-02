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

use consortium_ipc_rpmsg::vring::*;
use std::ptr::NonNull;

const START: u64 = 0x1_0000_1000;
const WINDOW: std::ops::Range<u64> = START..START + 1024;
const FIRST: Buffer = Buffer {
    index: 0,
    addr: START,
    len: 512,
    writable: true,
};
const SECOND: Buffer = Buffer {
    index: 1,
    addr: START + 512,
    len: 48,
    writable: false,
};
const DONE: Used = Used { index: 0, len: 512 };
const ACK: Used = Used { index: 1, len: 0 };

struct Pair {
    host: HostRing<2>,
    remote: RemoteRing<2>,
    base: NonNull<u8>,
    _storage: Box<[u128; 6]>,
}

impl Pair {
    fn new() -> Self {
        let mut storage = Box::new([u128::MAX; 6]);
        let base = NonNull::from(storage.as_mut()).cast();
        // SAFETY: the pair keeps this aligned heap allocation for both peers,
        // which access it sequentially. Only the host initializes it.
        let host = unsafe { HostRing::new(base, 96, 16, WINDOW) }.unwrap();
        // SAFETY: same allocation after host initialization.
        let remote = unsafe { RemoteRing::new(base, 96, 16, WINDOW) }.unwrap();
        Self {
            host,
            remote,
            base,
            _storage: storage,
        }
    }

    fn corrupt(&mut self, offset: usize, bytes: &[u8]) {
        assert!(offset + bytes.len() <= 96);
        for (i, &byte) in bytes.iter().enumerate() {
            // SAFETY: bounded single-threaded fault injection into ring storage.
            unsafe {
                self.base
                    .as_ptr()
                    .wrapping_add(offset + i)
                    .write_volatile(byte)
            };
        }
    }
}

#[test]
fn linux_layout() {
    // include/uapi/linux/virtio_ring.h, vring_init and vring_size.
    for (n, a, avail, used, size) in [
        (2, 16, 32, 48, 70),
        (16, 16, 256, 304, 438),
        (256, 4096, 4096, 8192, 10246),
    ] {
        assert_eq!(Layout::new(n, a), Ok(Layout { avail, used, size }));
    }
    for (n, a) in [(0, 16), (3, 16), (65536, 16), (16, 0), (16, 2), (16, 12)] {
        assert_eq!(Layout::new(n, a), Err(Error::Layout));
    }
    let mut mem = [0u128; 6];
    let base = NonNull::from(&mut mem).cast::<u8>();
    // SAFETY: actual aligned allocation exceeds the supplied length.
    let short = unsafe { HostRing::<2>::new(base, 69, 16, WINDOW) };
    assert!(matches!(short, Err(Error::Layout)));
    let shifted = NonNull::new(base.as_ptr().wrapping_add(1)).unwrap();
    // SAFETY: the shifted range remains in bounds and is rejected before access.
    let unaligned = unsafe { RemoteRing::<2>::new(shifted, 80, 16, WINDOW) };
    assert!(matches!(unaligned, Err(Error::Layout)));
}

#[test]
fn full_empty_wrap_and_reverse_completion() {
    let mut p = Pair::new();
    for _ in 0..=32768 {
        assert_eq!(p.remote.take(), Ok(None));
        assert_eq!(p.host.collect(), Ok(None));
        assert_eq!(p.host.offer(FIRST), Ok(true));
        assert_eq!(p.host.offer(SECOND), Ok(true));
        assert_eq!(p.host.offer(FIRST), Err(Error::AlreadyInFlight));
        assert_eq!(p.remote.take(), Ok(Some(FIRST)));
        assert_eq!(p.remote.take(), Ok(Some(SECOND)));
        assert_eq!(p.remote.take(), Ok(None));
        assert_eq!(p.remote.complete(ACK), Ok(true));
        assert_eq!(p.remote.complete(ACK), Err(Error::NotInFlight));
        assert_eq!(p.remote.complete(DONE), Ok(true));
        assert_eq!(p.host.collect(), Ok(Some(ACK)));
        assert_eq!(p.host.collect(), Ok(Some(DONE)));
    }
}

#[test]
fn suppression_and_rearming() {
    let mut p = Pair::new();
    for enabled in [false, true] {
        p.remote.set_kicks(enabled);
        p.host.set_interrupts(enabled);
        assert_eq!(p.host.offer(FIRST), Ok(enabled));
        p.remote.take().unwrap().unwrap();
        assert_eq!(p.remote.complete(DONE), Ok(enabled));
        assert_eq!(p.host.collect(), Ok(Some(DONE)));
    }
}

#[test]
fn invalid_offers_and_returns_do_not_publish() {
    let mut p = Pair::new();
    for (invalid, err) in [
        (Buffer { index: 2, ..FIRST }, Error::BadIndex),
        (Buffer { len: 513, ..FIRST }, Error::BadLength),
        (Buffer { len: 0, ..FIRST }, Error::BadLength),
        (
            Buffer {
                addr: START - 1,
                ..FIRST
            },
            Error::OutsideWindow,
        ),
        (
            Buffer {
                addr: START + 513,
                ..FIRST
            },
            Error::OutsideWindow,
        ),
        (
            Buffer {
                addr: u64::MAX,
                ..FIRST
            },
            Error::OutsideWindow,
        ),
    ] {
        assert_eq!(p.host.offer(invalid), Err(err));
    }
    assert_eq!(p.remote.take(), Ok(None));
    p.host.offer(SECOND).unwrap();
    assert_eq!(p.remote.take(), Ok(Some(SECOND)));
    assert_eq!(
        p.remote.complete(Used { index: 2, len: 0 }),
        Err(Error::BadIndex)
    );
    assert_eq!(
        p.remote.complete(Used { index: 1, len: 49 }),
        Err(Error::BadLength)
    );
    assert_eq!(p.host.collect(), Ok(None));
    p.remote.complete(ACK).unwrap();
    assert_eq!(p.host.collect(), Ok(Some(ACK)));
}

#[test]
fn corrupt_available_entry() {
    for (offset, value, err) in [
        (34, 3u16, Error::Overrun),
        (36, 2, Error::BadIndex),
        (12, 1, Error::UnsupportedFlags),
        (12, 4, Error::UnsupportedFlags),
        (12, 0x8000, Error::UnsupportedFlags),
        (8, 513, Error::BadLength),
        (8, 0, Error::BadLength),
        (10, 1, Error::BadLength),
        (4, 0, Error::OutsideWindow),
        (0, 0x1201, Error::OutsideWindow),
    ] {
        let mut p = Pair::new();
        p.host.offer(FIRST).unwrap();
        p.corrupt(offset, &value.to_le_bytes());
        assert_eq!(p.remote.take(), Err(err));
    }
    let mut p = Pair::new();
    p.host.offer(FIRST).unwrap();
    p.corrupt(0, &u64::MAX.to_le_bytes());
    assert_eq!(p.remote.take(), Err(Error::OutsideWindow));
    p.corrupt(0, &START.to_le_bytes());
    p.corrupt(34, &2u16.to_le_bytes());
    assert_eq!(p.remote.take(), Ok(Some(FIRST)));
    assert_eq!(p.remote.take(), Err(Error::AlreadyInFlight));
}

#[test]
fn corrupt_used_entry() {
    let mut p = Pair::new();
    p.host.offer(SECOND).unwrap();
    p.remote.take().unwrap().unwrap();
    p.remote.complete(ACK).unwrap();
    p.corrupt(50, &3u16.to_le_bytes());
    assert_eq!(p.host.collect(), Err(Error::Overrun));
    p.corrupt(50, &1u16.to_le_bytes());
    for (id, err) in [
        (2u32, Error::BadIndex),
        (65537, Error::BadIndex),
        (0, Error::NotInFlight),
    ] {
        p.corrupt(52, &id.to_le_bytes());
        assert_eq!(p.host.collect(), Err(err));
    }
    p.corrupt(52, &1u32.to_le_bytes());
    for len in [49u32, 513, u32::MAX] {
        p.corrupt(56, &len.to_le_bytes());
        assert_eq!(p.host.collect(), Err(Error::BadLength));
    }
    p.corrupt(56, &0u32.to_le_bytes());
    assert_eq!(p.host.collect(), Ok(Some(ACK)));
}
