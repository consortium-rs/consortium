#![cfg_attr(not(feature = "std"), no_std)]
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

//! Segment typed messages across classic CAN or CAN FD frames.
//!
//! [`FdcanTransport::new`] takes [`CanTx`] and [`CanRx`] halves, distinct
//! transmit and receive IDs and a buffer sized by [`rx_buf_len`].
//! [`FdcanTransport::new_filtered`] supplies an exact RX filter to the controller factory.
//!
//! Use [`frames_for`] to estimate bus traffic. Connect both peers before splitting
//! the transport. Disable the default `std` feature for firmware.
//!
//! ```
//! use consortium_ipc_transport_fdcan::{CLASSIC_PAYLOAD, FD_PAYLOAD, frames_for};
//! assert!(frames_for(32, CLASSIC_PAYLOAD) > 1);
//! assert_eq!(frames_for(32, FD_PAYLOAD), 1);
//! ```
//!
//! [Consortium guide](https://book.csti.dev/content/introduction/ipc.html)

pub(crate) mod can;
pub(crate) mod error;
pub(crate) mod frame;
pub(crate) mod transport;

/// Re-exported so callers can name [`Id`](embedded_can::Id) — which every
/// constructor here takes — without adding their own dependency and risking a
/// version mismatch on the trait this crate's blanket [`CanFrame`] impl keys on.
pub use embedded_can;

pub use {
    can::{CanErrorType, CanFrame, CanRx, CanTx},
    error::Error,
    frame::{
        CLASSIC_PAYLOAD, FD_PAYLOAD, FIRST_EXTRA, HEADER_LEN, MAX_MTU, MIN_FRAME_PAYLOAD,
        continue_max, first_max, frames_for, padded_len, rx_buf_len, single_max,
    },
    transport::{FdcanTransport, FdcanTransportRx, FdcanTransportTx},
};
