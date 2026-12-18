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

//! Typed inter-processor communication: channels, transceivers and `IpcSafe`.
//!
//! This module is the abstraction layer that every Consortium link is built from.
//! It defines the typed endpoints application and firmware code call and the
//! marker types that keep a message meaningful on both sides of a core boundary,
//! and re-exports the transport and doorbell traits beneath them. It performs no
//! hardware access, no allocation, and hosts no executor; concrete links live in
//! `consortium-ipc-transport-*`, serialization in [`crate::codec`], and the
//! transport and doorbell traits themselves at the crate root, where SCMI and the
//! debug ring share them.
//!
//! # Architecture
//!
//! Five traits (the first three defined at the crate root and re-exported here)
//! compose into two user-facing types:
//!
//! ```text
//!   Doorbell                       wake the remote processor (no data)
//!   SendTransport / RecvTransport  byte halves; ring or await the doorbell
//!   Connect                        one-shot readiness rendezvous with the peer
//!   CodecFor<T>                    serialization family for a message type
//!   Sender<T, Tr, C>               typed endpoint over one send half
//!   Receiver<T, Tr, C>             typed endpoint over one receive half
//!   Transceiver<..>                typed endpoint pairing a Sender and a Receiver
//! ```
//!
//! - [`Doorbell`] is pure signaling. Its ordering contract — writes before `ring`
//!   happen-before the peer's `wait` — is what makes shared-memory
//!   payloads safe to read on the far side.
//! - [`SendTransport`] and [`RecvTransport`] move bytes and report their MTU. Both
//!   return `impl Future<..> + MaybeSend`, so implementations may be plain
//!   `async fn`s awaiting unnameable futures.
//! - [`Sender`] and [`Receiver`] add a message type and a
//!   [`crate::codec::CodecFor`] to one transport half.
//!   It never allocates: the caller supplies a `&'static mut [u8]` scratch buffer
//!   sized for the transport MTU.
//! - [`Transceiver`] pairs a [`Sender`] and a [`Receiver`], each over its own
//!   transport half, into one bidirectional endpoint.
//!
//! Supporting types: [`Chan`] (validated channel id, with per-platform
//! [`ChanValidate`]), [`Side`] ([`Primary`] / [`Secondary`] / [`Tertiary`], the
//! register view of a multi-ported peripheral), [`IpcSafe`] (ABI-portable message
//! types), and [`MaybeSend`] (`Send` under `std`, vacuous under `no_std`).
//!
//! # Example
//!
//! ```rust,ignore
//! use consortium_core::codec::PostcardCodec;
//! use consortium_core::ipc::{Chan, Connect, Receiver, Sender, Transceiver};
//!
//! // Rendezvous once, before any traffic and before splitting.
//! transport.connect(params).await?;
//!
//! let (tx_half, rx_half) = transport.split();
//! let tx = Sender::<Command, _, PostcardCodec>::new(chan, tx_half, tx_buf);
//! let rx = Receiver::<Telemetry, _, PostcardCodec>::new(chan, rx_half, rx_buf);
//!
//! let mut link = Transceiver::new(tx, rx);
//! link.send(&Command::Start).await?;
//! let reply = link.recv().await?;
//! ```
//!
//! [`recv`](Receiver::recv) returns the codec's `Decoded<'_>` directly: an owned `T`
//! for `PostcardCodec` and `ProstCodec`, a `&T::Archived` for `RkyvCodec`. A zero-copy
//! value borrows the receiver's scratch buffer through the `&mut self` of `recv`, so
//! the next `recv` cannot overwrite it while it is held.
//!
//! # Implementing a transport
//!
//! Implement [`TransportError`] to name the error type, then [`SendTransport`]
//! and/or [`RecvTransport`]. A transport that hands a frame over in one
//! non-waiting step (a shared-memory slot) should also implement
//! [`TrySendTransport`] / [`TryRecvTransport`], and can then build its async
//! halves on [`crate::wait::park_until`].
//! Implement [`Connect`] when a peer must agree before traffic flows, using
//! `Params = ()` if nothing is negotiated. Report honest `max_send_size` /
//! `max_recv_size`: callers size their scratch buffers from them. If the link owns
//! a channel-id namespace, implement [`ChanValidate`] for a platform marker so
//! `Chan::new::<P>(id)` rejects out-of-range ids.
//!
//! # Features
//!
//! The module is always compiled. `consortium-core`'s `std` makes [`MaybeSend`]
//! require `Send` (which Tokio's multi-threaded executor needs; leave it off for
//! Embassy), and its `log-defmt` / `log-tracing` select where the channel's
//! internal logging goes.

pub(crate) mod channel;
pub(crate) mod transceiver;
pub(crate) mod wire;

// The signaling and transport vocabulary lives at the crate root, below every
// subsystem that talks to another core (IPC, SCMI, the debug ring); IPC re-exports it
// so its trait stack reads as one API.
pub use crate::{
    AckSendTransport, Chan, ChanValidate, Connect, Doorbell, MaybeSend, Primary, RecvTransport,
    Secondary, SendTransport, Side, Tertiary, TransportError, TryError, TryRecvTransport,
    TrySendTransport,
};

pub use {
    channel::{ChannelError, Receiver, Sender},
    transceiver::Transceiver,
    wire::IpcSafe,
};

pub use consortium_macros::IpcSafe;
