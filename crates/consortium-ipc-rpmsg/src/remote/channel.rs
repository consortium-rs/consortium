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

//! Discovery and restart handling for a single controller endpoint.
use super::{Error, Receiver, RpmsgRemote, Sender};
use crate::{
    Params,
    session::{Packet, control},
    wire::{MTU, NS_ADDR, NS_SIZE, NameService},
};
use consortium_core::{
    Connect, RecvTransport, SendTransport, Split, TransportError, bell::TxReady, ipc::hello,
};

/// Connect before splitting. Keep both halves to reconnect after a restart.
pub struct Channel<'a, H, const N: usize, const E: usize> {
    tx: ChannelTx<'a, H, N, E>,
    rx: ChannelRx<'a, H, N, E>,
}

pub struct ChannelTx<'a, H, const N: usize, const E: usize> {
    raw: Sender<'a, H, N, E>,
    announcement: Option<[u8; NS_SIZE]>,
    params: Option<Params>,
}

pub struct ChannelRx<'a, H, const N: usize, const E: usize> {
    raw: Receiver<'a, H, N, E>,
    params: Option<Params>,
    peer: u32,
    nonce: u32,
    // Holds the first foreign message, a restart hello or a short-buffer retry.
    bytes: [u8; MTU],
    pending: Option<usize>,
}

impl<H: TxReady, const N: usize, const E: usize> RpmsgRemote<H, N, E> {
    /// Bind an endpoint for a Linux driver with name service negotiated.
    /// Use [crate::RAW_SERVICE] for the standard character driver.
    pub fn channel(&self, addr: u32, service: &str) -> Result<Channel<'_, H, N, E>, Error> {
        if addr == NS_ADDR || addr == u32::MAX {
            return Err(Error::Endpoint);
        }
        let announcement = NameService {
            name: service.as_bytes(),
            addr,
            destroy: false,
        }
        .encode()
        .map_err(|_| Error::Endpoint)?;
        let (tx, rx) = self.endpoint(addr, NS_ADDR)?;
        Ok(Channel {
            tx: ChannelTx {
                raw: tx,
                announcement: Some(announcement),
                params: None,
            },
            rx: ChannelRx {
                raw: rx,
                params: None,
                peer: 0,
                nonce: 0,
                bytes: [0; MTU],
                pending: None,
            },
        })
    }
}

impl<'a, H, const N: usize, const E: usize> Channel<'a, H, N, E> {
    /// Reuse the existing Linux device. A restart hello stays in the receiver.
    pub fn reunite(
        mut tx: ChannelTx<'a, H, N, E>,
        mut rx: ChannelRx<'a, H, N, E>,
    ) -> Result<Self, Error> {
        if !core::ptr::eq(tx.raw.ep, rx.raw.ep) {
            return Err(Error::Endpoint);
        }
        tx.params = None;
        rx.params = None;
        Ok(Self { tx, rx })
    }
}

impl<H: TxReady, const N: usize, const E: usize> ChannelRx<'_, H, N, E> {
    async fn fill(&mut self) -> Result<(usize, u32), Error> {
        if self.pending.is_none() {
            self.pending = Some(self.raw.recv(&mut self.bytes).await?);
        }
        Ok((self.pending.unwrap(), self.raw.source().unwrap()))
    }
}

impl<H, const N: usize, const E: usize> TransportError for Channel<'_, H, N, E> {
    type Error = Error;
}
impl<H, const N: usize, const E: usize> TransportError for ChannelTx<'_, H, N, E> {
    type Error = Error;
}
impl<H, const N: usize, const E: usize> TransportError for ChannelRx<'_, H, N, E> {
    type Error = Error;
}

impl<H: TxReady, const N: usize, const E: usize> Connect for Channel<'_, H, N, E> {
    type Params = Params;

    async fn connect(&mut self, params: Params) -> Result<(), Error> {
        if let Some(ns) = &self.tx.announcement {
            self.tx.raw.send(ns).await?;
            self.tx.announcement = None;
        }
        loop {
            let (len, src) = self.rx.fill().await?;
            self.tx.raw.set_destination(src);
            if let Params::Consortium(expected) = params {
                let Some(Packet::Control(peer)) = params.decode(&self.rx.bytes[..len]) else {
                    self.rx.pending = None;
                    continue;
                };
                let Some(ack) = hello::respond(peer, expected) else {
                    self.rx.pending = None;
                    continue;
                };
                // Keep the request across cancellation while the mailbox is busy.
                self.tx.raw.send(&control(ack)).await?;
                self.rx.pending = None;
                if peer.fingerprint != expected {
                    return Err(Error::SchemaMismatch {
                        expected,
                        actual: peer.fingerprint,
                    });
                }
                self.rx.nonce = peer.nonce;
            }
            self.rx.peer = src;
            self.rx.params = Some(params);
            self.tx.params = Some(params);
            return Ok(());
        }
    }
}

impl<'a, H, const N: usize, const E: usize> Split for Channel<'a, H, N, E> {
    type Tx = ChannelTx<'a, H, N, E>;
    type Rx = ChannelRx<'a, H, N, E>;
    fn split(self) -> (Self::Tx, Self::Rx) {
        (self.tx, self.rx)
    }
}

impl<H: TxReady, const N: usize, const E: usize> SendTransport for ChannelTx<'_, H, N, E> {
    async fn send(&mut self, data: &[u8]) -> Result<(), Error> {
        let mut buf = [0; MTU];
        let frame = self
            .params
            .ok_or(Error::NotConnected)?
            .data(data, &mut buf)
            .ok_or(Error::FrameTooLarge)?;
        self.raw.send(frame).await
    }
    fn max_send_size(&self) -> usize {
        self.params.map_or(0, Params::mtu)
    }
}

impl<H: TxReady, const N: usize, const E: usize> RecvTransport for ChannelRx<'_, H, N, E> {
    async fn recv(&mut self, out: &mut [u8]) -> Result<usize, Error> {
        let params = self.params.ok_or(Error::NotConnected)?;
        loop {
            let (len, src) = self.fill().await?;
            self.pending = None;
            match params
                .decode(&self.bytes[..len])
                .ok_or(Error::InvalidFrame)?
            {
                Packet::Control(frame) => {
                    if frame.kind == hello::Kind::Hello
                        && (src != self.peer || frame.nonce != self.nonce)
                    {
                        self.pending = Some(len);
                        return Err(Error::PeerRestarted);
                    }
                }
                Packet::Data(data) => {
                    if src != self.peer {
                        // A foreign peer starts its new session with data.
                        if params == Params::Foreign {
                            self.pending = Some(len);
                        }
                        return Err(Error::PeerRestarted);
                    }
                    if data.len() > out.len() {
                        self.pending = Some(len);
                        return Err(Error::BufferTooSmall);
                    }
                    out[..data.len()].copy_from_slice(data);
                    return Ok(data.len());
                }
            }
        }
    }
    fn max_recv_size(&self) -> usize {
        self.params.map_or(0, Params::mtu)
    }
}

impl<H: TxReady, const N: usize, const E: usize> ChannelTx<'_, H, N, E> {
    /// Try one best-effort data send on a negotiated Consortium channel.
    /// All low-priority senders on the ring share one outstanding descriptor.
    /// Return `WouldBlock` if a regular sender is waiting, Linux still owns
    /// that descriptor, or sending would consume the last available buffer.
    pub fn try_send_low_priority(
        &mut self,
        data: &[u8],
    ) -> Result<(), consortium_core::TryError<Error>> {
        let mut buf = [0; MTU];
        let Some(params @ Params::Consortium(_)) = self.params else {
            return Err(Error::NotConnected.into());
        };
        let frame = params.data(data, &mut buf).ok_or(Error::FrameTooLarge)?;
        super::immediate(
            self.raw
                .device
                .send(self.raw.ep.addr, self.raw.destination, frame, true),
        )
    }
}
