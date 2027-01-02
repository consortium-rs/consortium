#![cfg_attr(not(feature = "std"), no_std)]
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

//! Framed, full-duplex Consortium IPC over an asynchronous serial link.
//!
//! [`UartTransport::new`] accepts one channel, separate read and write halves,
//! two static buffers and a payload MTU. Use [`rx_buf_len`] and [`tx_buf_len`]
//! for the encoded buffers. Call `Connect::connect` before splitting the link.
//!
//! The default `std` feature uses Tokio. Disable defaults for `embedded-io-async`.
//! Enable `unix` for serial devices and pseudo-terminals. See [`io`] for adapter bounds.
//!
//! ```
//! use consortium_ipc_uart::{rx_buf_len, tx_buf_len};
//! const MTU: usize = 256;
//! assert!(rx_buf_len(MTU) >= MTU);
//! assert!(tx_buf_len(MTU) >= MTU);
//! ```
//!
//! [Consortium guide](https://book.csti.dev/content/reference/communication/index.html)

#[cfg(feature = "alloc")]
extern crate alloc;

pub(crate) mod error;
pub(crate) mod frame;
pub mod io;
pub(crate) mod transport;

#[cfg(feature = "unix")]
pub mod unix;

pub use {
    embedded_io_async,
    error::Error,
    frame::{FRAME_OVERHEAD, max_frame_len, rx_buf_len, tx_buf_len},
    io::{UartRead, UartWrite},
    transport::{UartTransport, UartTransportRx, UartTransportTx},
};
