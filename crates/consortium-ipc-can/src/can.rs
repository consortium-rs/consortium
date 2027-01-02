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

//! The controller seam this transport takes a CAN driver through.
//!
//! It is the kernel's [`consortium_hal::bus::can`], re-exported: the traits live
//! below both this crate and the chip HALs, so each chip HAL implements them on
//! its own `can::CanTx<'_, Async>`/`can::CanRx<'_, Async>` halves and a driver
//! reaches [`CanTransport`](crate::CanTransport) with no adapter. Any other
//! driver, such as the loopback test's fake bus, implements them the same way.

pub use consortium_hal::bus::can::{CanErrorType, CanFrame, CanRx, CanTx};
