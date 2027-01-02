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

//! [`Split`] — a full-duplex transport that separates into owned halves.

/// A full-duplex transport that can be separated into a send half and a receive half.
///
/// A typed endpoint pair holds each half by value (a [`Sender`](crate::ipc::Sender) over
/// [`Tx`](Split::Tx), a [`Receiver`](crate::ipc::Receiver) over [`Rx`](Split::Rx)), so
/// one unsplit transport cannot serve both without two `&mut` borrows. `split` hands out
/// the halves instead. Every IPC transport implements it: shared memory clones its
/// doorbell and region handles into the receive half, UART and FDCAN separate their IO.
///
/// The associated halves carry no bound here. A half usually implements
/// [`SendTransport`](crate::SendTransport) or [`RecvTransport`](crate::RecvTransport)
/// only under conditions of its own (a `Send` doorbell, matching IO error types), and
/// code that uses a half states the bound it needs. Run
/// [`Connect`](crate::Connect) before splitting: the rendezvous needs the whole link.
pub trait Split {
    /// The send half.
    type Tx;
    /// The receive half.
    type Rx;

    /// Consume the transport and return its `(send, receive)` halves.
    fn split(self) -> (Self::Tx, Self::Rx);
}
