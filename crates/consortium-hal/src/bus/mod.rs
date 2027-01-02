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

//! Building blocks for device handles over an exclusively owned bus, and the
//! frame-link seam (`can`, feature `can`) that wired transports take a controller
//! through. `i2c` and `spi` implement `embedded-hal`'s bus traits and need the
//! `embedded-hal` feature; `i3c` and `uart` are always present.

#[cfg(feature = "can")]
pub mod can;
#[cfg(feature = "embedded-hal")]
pub mod i2c;
pub mod i3c;
#[cfg(feature = "embedded-hal")]
pub mod spi;
pub mod uart;

/// A bus shared by device handles. Async operations wait for the bus.
/// Blocking operations report contention so they can also be used from an ISR.
pub type SharedBus<B> =
    embassy_sync::mutex::Mutex<embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex, B>;

/// A failure to execute a device operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceError<E> {
    /// Another device is using the bus.
    Busy,
    /// The I3C target has no bound dynamic address.
    UnassignedAddress,
    /// The device or its bus reported a transfer failure.
    Bus(E),
}
