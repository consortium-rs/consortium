// Copyright 2026 Ethan Wu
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

//! i.MX9 FlexCAN glue.
//!
//! The whole HAL `can` module is re-exported, so `Can`, `Config`, `Frame`,
//! `Error` and `InterruptHandler` are reachable from here without a second
//! dependency. [`split`] is the entry point: it takes a configured async [`Can`] and
//! returns halves the transport accepts.
//!
//! # Receive depth
//!
//! The FlexCAN driver receives into a single mailbox, so a frame arriving while
//! the previous one is unread is reported as `Error::Overrun` and lost. A
//! segmented message is a back-to-back burst, so keep a task parked in `recv`
//! rather than polling it between other work. The STM32MP2 driver's eight-element
//! FIFO is more forgiving; matching it here needs FlexCAN's RX FIFO, which the
//! driver does not use yet.

use consortium_hal_imx9::can;
use consortium_hal_imx9::mode::Async;
use consortium_ipc_transport_fdcan as fdcan;

pub use consortium_hal_imx9::can::*;

/// Transmit half of a FlexCAN instance, adapted to [`fdcan::CanTx`].
///
/// A newtype rather than an impl on the HAL type directly: both the trait and
/// the HAL half are foreign to this crate, so the orphan rule requires a local
/// type to hang the impl on.
pub struct CanBusTx<'d>(can::CanTx<'d, Async>);

/// Receive half of a FlexCAN instance, adapted to [`fdcan::CanRx`].
pub struct CanBusRx<'d>(can::CanRx<'d, Async>);

/// Split a configured controller into halves the FDCAN transport accepts.
///
/// ```ignore
/// bind_interrupts!(struct Irqs { CAN1 => InterruptHandler<peripherals::CAN1>; });
///
/// let hw = HwConfig { clock_hz: 80_000_000 };
/// // SAFETY: The platform grants this instance and configures its pins and clock.
/// let can = unsafe { Can::new_raw(p.CAN1, Irqs, hw, Config::default()) }?;
/// let (tx, rx) = consortium_ipc_transport_fdcan_embedded::imx9::split(can);
/// ```
pub fn split(can: can::Can<'_, Async>) -> (CanBusTx<'_>, CanBusRx<'_>) {
    let (tx, rx) = can.split();
    (CanBusTx(tx), CanBusRx(rx))
}

impl<'d> CanBusTx<'d> {
    /// Wrap an already-split transmit half.
    pub fn new(inner: can::CanTx<'d, Async>) -> Self {
        Self(inner)
    }
}

impl<'d> CanBusRx<'d> {
    /// Wrap an already-split receive half.
    pub fn new(inner: can::CanRx<'d, Async>) -> Self {
        Self(inner)
    }
}

impl fdcan::CanErrorType for CanBusTx<'_> {
    type Error = can::Error;
}

impl fdcan::CanTx for CanBusTx<'_> {
    type Frame = can::Frame;

    async fn transmit(&mut self, frame: &Self::Frame) -> Result<(), Self::Error> {
        self.0.transmit(frame).await
    }
}

impl fdcan::CanErrorType for CanBusRx<'_> {
    type Error = can::Error;
}

impl fdcan::CanRx for CanBusRx<'_> {
    type Frame = can::Frame;

    async fn receive(&mut self) -> Result<Self::Frame, Self::Error> {
        self.0.receive().await
    }
}
