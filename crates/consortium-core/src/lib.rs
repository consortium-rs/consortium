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

#![cfg_attr(not(feature = "std"), no_std)]

//! Shared memory, signaling and typed IPC for Linux and firmware.
//!
//! Start with [`ipc`] for typed channels. [`Connect`] establishes peer readiness
//! before [`Split`] hands out the send and receive halves. [`codec`] determines
//! whether a decoded message owns its data or borrows the receive buffer.
//!
//! Transport authors use [`Region`] for memory visibility, [`Doorbell`] for
//! notifications and [`wait`] to avoid missing a wakeup between checking and
//! parking. [`TrySendTransport`] and [`TryRecvTransport`] transfer whole frames
//! without waiting.
//!
//! Raw regions must stay mapped and free of conflicting aliases. Match the region
//! type to the mapping and separate independently written cache lines.
//!
//! The default build is `no_std`. Enable codecs individually. `std` requires
//! `Send` futures and enables tracing. See [`log`] for portable formatting.
//!
//! [Consortium guide](https://book.csti.dev/content/reference/communication/index.html)

#[cfg(any(feature = "alloc", feature = "prost"))]
extern crate alloc;

#[cfg(all(test, not(feature = "std")))]
extern crate std;

#[cfg(feature = "bell")]
pub mod bell;
pub mod codec;
pub mod descriptor;
#[cfg(feature = "gpio")]
pub mod gpio;
pub mod ipc;
pub mod log;
pub mod region;
pub mod regions;
pub mod wait;

mod chan;
mod doorbell;
mod future;
mod sealed;
mod side;
#[cfg(any(feature = "bell", feature = "gpio"))]
mod sync;
mod transport;

pub use {
    chan::{Chan, ChanValidate},
    doorbell::Doorbell,
    future::MaybeSend,
    region::Region,
    regions::{CachedRegion, UncachedRegion},
    side::{Primary, Secondary, Side, Tertiary},
    transport::{
        AckSendTransport, Connect, RecvTransport, SendTransport, Split, TransportError, TryError,
        TryRecvTransport, TrySendTransport,
    },
};
