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

//! Instrument the wait path without changing firmware synchronization.
//! Compiler fences remain compiler fences under loom.
#[cfg(not(loom))]
pub(crate) use atomic_waker::AtomicWaker;
#[cfg(all(not(loom), feature = "gpio"))]
pub(crate) use core::sync::atomic::AtomicBool;
#[cfg(not(loom))]
pub(crate) use core::sync::atomic::{Ordering, fence};
#[cfg(all(not(loom), feature = "std"))]
pub(crate) use std::sync::Mutex;

#[cfg(all(loom, feature = "std"))]
pub(crate) use loom::sync::Mutex;
#[cfg(all(loom, feature = "gpio"))]
pub(crate) use loom::sync::atomic::AtomicBool;
#[cfg(loom)]
pub(crate) use loom::{
    future::AtomicWaker,
    sync::atomic::{Ordering, fence},
};

#[inline]
pub(crate) fn register(slot: &AtomicWaker, waker: &core::task::Waker) {
    #[cfg(loom)]
    slot.register_by_ref(waker);
    #[cfg(not(loom))]
    slot.register(waker);
}

#[cfg(all(feature = "bell", not(feature = "std")))]
#[inline]
pub(crate) fn serialized<R>(f: impl FnOnce() -> R) -> R {
    critical_section::with(|_| f())
}

// On `std` the "ISR" is the UIO IRQ task, which Tokio may run on another worker
// thread than the waiter, so masking nothing would let the two read-modify-writes
// interleave and lose one (a line left masked parks its receiver forever). One
// process-wide lock covers every instance: a register window can be mapped more
// than once (one `BellA` per channel on a shared block), so a per-instance lock
// would not serialize them, and the critical sections are a handful of MMIO
// accesses.
#[cfg(all(feature = "bell", feature = "std"))]
#[inline]
pub(crate) fn serialized<R>(f: impl FnOnce() -> R) -> R {
    #[cfg(not(loom))]
    static RMW: Mutex<()> = Mutex::new(());
    #[cfg(loom)]
    loom::lazy_static! {
        static ref RMW: Mutex<()> = Mutex::new(());
    }
    // A panic inside `f` leaves no invariant behind the lock to poison.
    let _guard = RMW
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    f()
}
