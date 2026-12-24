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

//! The frame-link seam: what a CAN transport needs from a controller.
//!
//! A UART transport rides on `embedded-io-async`, the ecosystem's async byte
//! stream. CAN has no equivalent: `embedded-can` 0.4 offers only blocking and
//! `nb` traits, and a bus carries discrete frames rather than bytes. So the
//! kernel declares this three-trait seam, and each chip HAL implements it on
//! its own CAN halves (`can::CanTx<'_, Async>`, `can::CanRx<'_, Async>`), so a
//! transport such as `consortium-ipc-transport-fdcan` takes them with no
//! adapter. It lives here rather than in the transport because whichever crate
//! declares the traits must be one the chip HAL can implement them for: the
//! kernel sits below both, and the orphan rule then needs no local newtypes.
//!
//! The futures are declared `impl Future<..> + MaybeSend`, the same RPITIT
//! shape as [`SendTransport`](consortium_core::SendTransport), so one set of
//! transport impls satisfies both firmware and `std`.
//!
//! [`CanFrame`] is blanket-implemented for every [`embedded_can::Frame`], so
//! both chip HAL frame types work with no adapter. An FD driver sets its
//! transmit half's payload limit to 64 bytes.

use core::future::Future;

use consortium_core::MaybeSend;
pub use embedded_can::{ExtendedId, Id, StandardId};

/// A CAN data frame a transport can carry a payload in.
///
/// [`MAX_PAYLOAD`](CanFrame::MAX_PAYLOAD) supplies the default segmentation
/// capacity. A CAN FD controller using the `embedded_can::Frame` blanket
/// implementation supplies its capacity through [`CanTx::MAX_PAYLOAD`].
pub trait CanFrame: Sized {
    /// Default transmit payload capacity for this frame type.
    const MAX_PAYLOAD: usize;

    /// Build a data frame, or return `None` if its payload length cannot be
    /// represented on the medium.
    fn build(id: Id, data: &[u8]) -> Option<Self>;

    /// This frame's identifier.
    fn id(&self) -> Id;

    /// This frame's data bytes.
    fn data(&self) -> &[u8];

    /// Whether this is a remote-transmission-request frame, which carries no
    /// data and is dropped by the receiver.
    fn is_remote(&self) -> bool;
}

impl<F: embedded_can::Frame> CanFrame for F {
    // The foreign trait has no capacity constant. Its blanket impl defaults
    // to classic CAN. An FD controller overrides the limit on its half.
    const MAX_PAYLOAD: usize = 8;

    fn build(id: Id, data: &[u8]) -> Option<Self> {
        embedded_can::Frame::new(id, data)
    }

    fn id(&self) -> Id {
        embedded_can::Frame::id(self)
    }

    fn data(&self) -> &[u8] {
        embedded_can::Frame::data(self)
    }

    fn is_remote(&self) -> bool {
        embedded_can::Frame::is_remote_frame(self)
    }
}

/// The error a CAN half reports. Split out so [`CanTx`] and [`CanRx`] can be
/// implemented separately for the two halves of a split driver while agreeing
/// on one error type.
pub trait CanErrorType {
    /// Driver-reported bus or transfer error.
    type Error;
}

/// Transmit half of a CAN controller.
///
/// The `MaybeSend` bounds are what let a transport satisfy
/// [`SendTransport`](consortium_core::SendTransport)'s `MaybeSend` future: under
/// `std` they require `Send`, and under `no_std` they are vacuous. Carrying them
/// here keeps every impl site in a transport free of repetition.
pub trait CanTx: CanErrorType + MaybeSend {
    /// Frame type this controller transmits.
    type Frame: CanFrame + MaybeSend;

    /// Largest payload this half accepts. FD drivers using the blanket
    /// `embedded_can::Frame` implementation override the classic default.
    const MAX_PAYLOAD: usize = Self::Frame::MAX_PAYLOAD;

    /// Transmit `frame`. A controller with a FIFO may return as soon as it
    /// queues the frame. Frames accepted by this half must reach the bus in
    /// submission order, with back-pressure when all slots are occupied.
    fn transmit(
        &mut self,
        frame: &Self::Frame,
    ) -> impl Future<Output = Result<(), Self::Error>> + MaybeSend;
}

/// Receive half of a CAN controller.
///
/// See [`CanTx`] for why the `MaybeSend` bounds are here.
pub trait CanRx: CanErrorType + MaybeSend {
    /// Frame type this controller receives.
    type Frame: CanFrame + MaybeSend;

    /// Await the next frame from the bus.
    ///
    /// Implementors deliver every frame the hardware accepts; identifier
    /// filtering is the transport's job unless the controller was programmed
    /// with hardware acceptance filters.
    fn receive(&mut self) -> impl Future<Output = Result<Self::Frame, Self::Error>> + MaybeSend;
}

mod classic_and_fd;
pub use classic_and_fd::{FdConfig, FdFrame, Filters, Frame, dlc_to_len};
