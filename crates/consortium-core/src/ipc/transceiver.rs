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

//! Typed, multidirectional transceiver built from a [`Sender`] and a [`Receiver`].

use crate::codec::CodecFor;

use crate::ipc::{ChannelError, Protocol, Receiver, Sender};
use crate::{AckSendTransport, Chan, RecvTransport, SendTransport, Split};

/// The [`Sender`] half of a `Transceiver<P, Tr>`.
pub type TxOf<P, Tr> = Sender<<P as Protocol>::Tx, <Tr as Split>::Tx, <P as Protocol>::Codec>;

/// The [`Receiver`] half of a `Transceiver<P, Tr>`.
pub type RxOf<P, Tr> = Receiver<<P as Protocol>::Rx, <Tr as Split>::Rx, <P as Protocol>::Codec>;

/// A typed, multidirectional endpoint pairing a send half and a receive half.
///
/// `P` names the messages and codec ([`Protocol`]); `Tr` is the full-duplex transport
/// ([`Split`]) whose halves carry them: the [`Sender`] runs over `Tr::Tx` and the
/// [`Receiver`] over `Tr::Rx`.
///
/// # Type parameters
///
/// - `P`  - the endpoint's [`Protocol`]: sent and received message types and codec
/// - `Tr` - the unsplit transport; its halves must implement [`SendTransport`] and
///   [`RecvTransport`] for `send` and `recv` to exist
pub struct Transceiver<P: Protocol, Tr: Split> {
    tx: TxOf<P, Tr>,
    rx: RxOf<P, Tr>,
}

impl<P: Protocol, Tr: Split> Transceiver<P, Tr> {
    /// Split `transport` and build both typed halves over it.
    ///
    /// Run [`Connect`](crate::Connect) on `transport` first if it has a rendezvous.
    /// `chan_tx` / `chan_rx` are the halves' channel ids (equal on links with one
    /// logical channel); each buffer is sized for its half's MTU.
    pub fn split_from(
        transport: Tr,
        chan_tx: Chan,
        chan_rx: Chan,
        tx_buf: &'static mut [u8],
        rx_buf: &'static mut [u8],
    ) -> Self {
        let (tx, rx) = transport.split();
        Self::new(
            Sender::new(chan_tx, tx, tx_buf),
            Receiver::new(chan_rx, rx, rx_buf),
        )
    }

    /// Pair an already-built send half and receive half.
    pub fn new(tx: TxOf<P, Tr>, rx: RxOf<P, Tr>) -> Self {
        Self { tx, rx }
    }

    /// Get the send half of the transceiver.
    pub fn tx(&self) -> &TxOf<P, Tr> {
        &self.tx
    }

    /// Get the receive half of the transceiver.
    pub fn rx(&self) -> &RxOf<P, Tr> {
        &self.rx
    }

    /// Split into the sender and the receiver.
    pub fn split(self) -> (TxOf<P, Tr>, RxOf<P, Tr>) {
        (self.tx, self.rx)
    }
}

impl<P: Protocol, Tr: Split> Transceiver<P, Tr>
where
    Tr::Tx: SendTransport,
{
    /// Send `msg`; see [`Sender::send`].
    pub async fn send(
        &mut self,
        msg: &P::Tx,
    ) -> Result<
        (),
        ChannelError<
            <P::Codec as crate::codec::Codec>::Error,
            <Tr::Tx as crate::TransportError>::Error,
        >,
    > {
        self.tx.send(msg).await
    }
}

/// Acknowledged sending, mirroring [`Sender::send_acked`].
impl<P: Protocol, Tr: Split> Transceiver<P, Tr>
where
    Tr::Tx: AckSendTransport,
{
    /// Send `msg`, resolving only once the peer has taken it.
    ///
    /// See [`AckSendTransport`] for the contract, including the deadlock this can produce
    /// when both peers await an acknowledgement with neither draining the other direction.
    pub async fn send_acked(
        &mut self,
        msg: &P::Tx,
    ) -> Result<
        (),
        ChannelError<
            <P::Codec as crate::codec::Codec>::Error,
            <Tr::Tx as crate::TransportError>::Error,
        >,
    > {
        self.tx.send_acked(msg).await
    }
}

impl<P: Protocol, Tr: Split> Transceiver<P, Tr>
where
    Tr::Rx: RecvTransport,
{
    /// Receive the next message; see [`Receiver::recv`].
    #[allow(clippy::type_complexity)]
    pub async fn recv<'a>(
        &'a mut self,
    ) -> Result<
        <P::Codec as CodecFor<P::Rx>>::Decoded<'a>,
        ChannelError<
            <P::Codec as crate::codec::Codec>::Error,
            <Tr::Rx as crate::TransportError>::Error,
        >,
    >
    where
        P::Rx: 'a,
    {
        self.rx.recv().await
    }
}
