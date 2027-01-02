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

//! UART-backed [`SendTransport`]/[`RecvTransport`] implementations.
//!
//! UART is a *wired* transport with an implicit, transport-coupled (Type-B)
//! doorbell: the arrival of bytes is itself the notification, so unlike the
//! shared-memory transport there is no [`Doorbell`](consortium_core::ipc::Doorbell)
//! type parameter. There is no `Side` parameter either — direction is
//! physical (the TX and RX wires).
//!
//! The halves are generic over the crate's [`UartRead`]/[`UartWrite`] seam,
//! so there is one impl family; the `std` feature only decides which IO
//! traits (`embedded-io-async` or Tokio) that seam is blanket-implemented for.
//! See [`crate::io`].

use consortium_core::ipc::{
    Chan, Connect, MaybeSend, RecvTransport, SendTransport, Split,
    TransportError as TransportErrorTrait, hello,
};

use crate::error::Error;
use crate::frame::{self, Body, Deframer, Push, RX_CHUNK};
use crate::io::{UartRead, UartWrite};

/// Send half of a UART transport: frames payloads and writes them to the
/// UART TX wire. Pass it to `Sender<…>`.
pub struct UartTransportTx<W> {
    chan: Chan,
    io: W,
    /// Staging space: `[frame body | encoded frame]`, sized by
    /// [`frame::tx_buf_len`].
    buf: &'static mut [u8],
    mtu: usize,
    /// The last COM-A2 hello's run nonce ([`hello::next_nonce`]).
    nonce: u32,
}

/// Receive half of a UART transport: accumulates wire bytes, deframes and
/// validates them. Pass it to `Receiver<…>`.
pub struct UartTransportRx<R> {
    chan: Chan,
    io: R,
    /// `[read chunk | frame accumulator]`, sized by [`frame::rx_buf_len`].
    buf: &'static mut [u8],
    mtu: usize,
    deframer: Deframer,
    /// Unprocessed region of the read chunk: `buf[chunk_pos..chunk_len]`.
    chunk_len: usize,
    chunk_pos: usize,
}

/// Full-duplex UART transport pairing a send and a receive half.
///
/// The halves carry independent IO types so split HAL UART halves (or split
/// Tokio halves) fit directly. [`split`](Self::split) yields the halves for
/// simultaneous `Sender<…>` / `Receiver<…>` endpoints.
pub struct UartTransport<R, W> {
    tx: UartTransportTx<W>,
    rx: UartTransportRx<R>,
}

impl<W> UartTransportTx<W> {
    /// Construct a send half over the UART TX wire `io`.
    ///
    /// `buf` is caller-provided scratch of at least
    /// [`frame::tx_buf_len`]`(mtu)` bytes (use
    /// `consortium-runtime-mcu::static_buf!` in firmware).
    pub fn new(
        chan: Chan,
        io: W,
        buf: &'static mut [u8],
        mtu: usize,
    ) -> Result<Self, Error<core::convert::Infallible>> {
        let needed = frame::tx_buf_len(mtu);
        if buf.len() < needed {
            return Err(Error::BufferTooSmall {
                needed,
                got: buf.len(),
            });
        }
        Ok(Self {
            chan,
            io,
            buf,
            mtu,
            nonce: 0,
        })
    }

    /// The [`Chan`] whose byte is stamped into every frame header.
    pub fn chan(&self) -> Chan {
        self.chan
    }

    /// Frame `payload` into the staging buffer.
    ///
    /// Returns the `(offset, len)` of the encoded frame within `self.buf`.
    fn stage<E>(&mut self, header: u8, payload: &[u8]) -> Result<(usize, usize), Error<E>> {
        if payload.len() > self.mtu {
            return Err(Error::PayloadTooLarge {
                payload_len: payload.len(),
                mtu: self.mtu,
            });
        }
        let inner_cap = frame::inner_len(self.mtu);
        let (inner, out) = self.buf.split_at_mut(inner_cap);
        let encoded = frame::encode_frame(header, payload, inner, out);
        consortium_core::log::trace!(
            "uart send: {} payload bytes framed to {} wire bytes on {:?}",
            payload.len(),
            encoded,
            self.chan
        );
        Ok((inner_cap, encoded))
    }
}

impl<R> UartTransportRx<R> {
    /// Construct a receive half over the UART RX wire `io`.
    ///
    /// `buf` is caller-provided scratch of at least
    /// [`frame::rx_buf_len`]`(mtu)` bytes.
    pub fn new(
        chan: Chan,
        io: R,
        buf: &'static mut [u8],
        mtu: usize,
    ) -> Result<Self, Error<core::convert::Infallible>> {
        let needed = frame::rx_buf_len(mtu);
        if buf.len() < needed {
            return Err(Error::BufferTooSmall {
                needed,
                got: buf.len(),
            });
        }
        Ok(Self {
            chan,
            io,
            buf,
            mtu,
            deframer: Deframer::default(),
            chunk_len: 0,
            chunk_pos: 0,
        })
    }

    /// The [`Chan`] accepted from incoming frame headers.
    pub fn chan(&self) -> Chan {
        self.chan
    }

    /// End of the frame accumulator region within `self.buf`.
    fn acc_end(&self) -> usize {
        RX_CHUNK + frame::max_frame_len(self.mtu) - 1
    }

    /// Feed buffered wire bytes through the deframer.
    ///
    /// Returns the payload length once a valid frame has been copied into
    /// `out`; `None` means the chunk was exhausted first. Invalid frames are
    /// logged and skipped so a corrupt peer cannot wedge the receiver.
    fn drain(&mut self, out: &mut [u8], control: bool) -> Option<usize> {
        let acc_end = self.acc_end();
        while self.chunk_pos < self.chunk_len {
            let byte = self.buf[self.chunk_pos];
            self.chunk_pos += 1;
            let acc = &mut self.buf[RX_CHUNK..acc_end];
            match self.deframer.push(acc, byte) {
                Push::Consumed => {}
                Push::Skipped => {
                    consortium_core::log::warn!("uart recv: dropped oversized or empty frame");
                }
                Push::Frame { len } => {
                    match frame::decode_frame(&mut acc[..len], self.chan.into()) {
                        Ok(Body::Data(_)) if control => {
                            consortium_core::log::debug!(
                                "uart recv: dropped data frame awaiting hello"
                            );
                        }
                        Ok(Body::Control(_)) if !control => {
                            // An acknowledgement can still be in flight after both
                            // ends finished the hello; it is not data.
                            consortium_core::log::debug!("uart recv: dropped control frame");
                        }
                        Ok(Body::Data(n) | Body::Control(n)) if n <= out.len() => {
                            out[..n].copy_from_slice(&acc[1..1 + n]);
                            consortium_core::log::trace!(
                                "uart recv: {} payload bytes on {:?}",
                                n,
                                self.chan
                            );
                            return Some(n);
                        }
                        Ok(Body::Data(n) | Body::Control(n)) => {
                            consortium_core::log::warn!(
                                "uart recv: dropped {}-byte payload exceeding receive buffer",
                                n
                            );
                        }
                        Err(err) => {
                            consortium_core::log::warn!(
                                "uart recv: dropped invalid frame: {:?}",
                                err
                            );
                        }
                    }
                }
            }
        }
        None
    }
}

impl<R, W> UartTransport<R, W> {
    /// Construct a full-duplex transport from independent RX/TX wire halves.
    ///
    /// `rx_buf` and `tx_buf` are caller-provided scratch sized by
    /// [`frame::rx_buf_len`] and [`frame::tx_buf_len`].
    pub fn new(
        chan: Chan,
        rx_io: R,
        tx_io: W,
        rx_buf: &'static mut [u8],
        tx_buf: &'static mut [u8],
        mtu: usize,
    ) -> Result<Self, Error<core::convert::Infallible>> {
        Ok(Self {
            tx: UartTransportTx::new(chan, tx_io, tx_buf, mtu)?,
            rx: UartTransportRx::new(chan, rx_io, rx_buf, mtu)?,
        })
    }

    /// Restore the halves of a split endpoint, retaining its hello nonce and receive state.
    pub fn reunite(tx: UartTransportTx<W>, rx: UartTransportRx<R>) -> Self {
        assert_eq!(tx.chan, rx.chan);
        assert_eq!(tx.mtu, rx.mtu);
        Self { tx, rx }
    }

    /// The [`Chan`] both halves are bound to.
    pub fn chan(&self) -> Chan {
        self.tx.chan
    }
}

/// Separates the halves for a simultaneous `Sender<…>` and `Receiver<…>`.
impl<R, W> Split for UartTransport<R, W> {
    type Tx = UartTransportTx<W>;
    type Rx = UartTransportRx<R>;

    fn split(self) -> (Self::Tx, Self::Rx) {
        (self.tx, self.rx)
    }
}

impl<W: UartWrite> TransportErrorTrait for UartTransportTx<W> {
    type Error = Error<W::Error>;
}

impl<W: UartWrite> SendTransport for UartTransportTx<W> {
    async fn send(&mut self, data: &[u8]) -> Result<(), Self::Error> {
        self.write_frame(self.chan.into(), data).await
    }

    fn max_send_size(&self) -> usize {
        self.mtu
    }
}

impl<W: UartWrite> UartTransportTx<W> {
    /// Frame `data` under `header` (our channel, or its control complement) and write it.
    async fn write_frame(&mut self, header: u8, data: &[u8]) -> Result<(), Error<W::Error>> {
        let (start, len) = self.stage(header, data)?;
        self.io
            .write_all(&self.buf[start..start + len])
            .await
            .map_err(Error::Io)?;
        self.io.flush().await.map_err(Error::Io)
    }
}

impl<R: UartRead> TransportErrorTrait for UartTransportRx<R> {
    type Error = Error<R::Error>;
}

impl<R: UartRead> UartTransportRx<R> {
    /// Read until a frame of the wanted kind arrives (data, or the COM-A2 hello's
    /// control frames), dropping the other kind.
    async fn recv_message(
        &mut self,
        buf: &mut [u8],
        control: bool,
    ) -> Result<usize, Error<R::Error>> {
        loop {
            if let Some(n) = self.drain(buf, control) {
                return Ok(n);
            }
            let chunk = &mut self.buf[..RX_CHUNK];
            let n = self.io.read(chunk).await.map_err(Error::Io)?;
            if n == 0 {
                return Err(Error::Eof);
            }
            self.chunk_pos = 0;
            self.chunk_len = n;
        }
    }
}

impl<R: UartRead> RecvTransport for UartTransportRx<R> {
    async fn recv(&mut self, buf: &mut [u8]) -> Result<usize, Self::Error> {
        if buf.len() < self.mtu {
            return Err(Error::BufferTooSmall {
                needed: self.mtu,
                got: buf.len(),
            });
        }
        self.recv_message(buf, false).await
    }

    fn max_recv_size(&self) -> usize {
        self.mtu
    }
}

impl<R: UartRead, W: UartWrite<Error = R::Error>> TransportErrorTrait for UartTransport<R, W> {
    type Error = Error<R::Error>;
}

impl<R: UartRead, W: UartWrite<Error = R::Error>> SendTransport for UartTransport<R, W> {
    fn send(&mut self, data: &[u8]) -> impl Future<Output = Result<(), Self::Error>> + MaybeSend {
        self.tx.send(data)
    }

    fn max_send_size(&self) -> usize {
        self.tx.max_send_size()
    }
}

impl<R: UartRead, W: UartWrite<Error = R::Error>> RecvTransport for UartTransport<R, W> {
    fn recv(
        &mut self,
        buf: &mut [u8],
    ) -> impl Future<Output = Result<usize, Self::Error>> + MaybeSend {
        self.rx.recv(buf)
    }

    fn max_recv_size(&self) -> usize {
        self.rx.max_recv_size()
    }
}

impl<R: UartRead, W: UartWrite<Error = R::Error>> Connect for UartTransport<R, W> {
    /// Canonical channel fingerprint from `consortium_core::ipc::fingerprint`.
    type Params = u64;

    /// Exchange the COM-A2 hello ([`hello::exchange`]) as control frames.
    /// Requires an MTU of at least [`hello::LEN`] in both directions.
    async fn connect(&mut self, fingerprint: u64) -> Result<(), Self::Error> {
        self.tx.nonce = hello::next_nonce(self.tx.nonce);
        let nonce = self.tx.nonce;
        let control = frame::control_chan(self.tx.chan.into());
        let actual = hello::exchange(
            &mut ControlHalf(&mut self.tx, control),
            &mut ControlHalf(&mut self.rx, ()),
            fingerprint,
            nonce,
        )
        .await?;
        if actual != fingerprint {
            return Err(Error::SchemaMismatch {
                expected: fingerprint,
                actual,
            });
        }
        Ok(())
    }
}

/// The halves as the COM-A2 hello sees them: control frames only. The second
/// field is the transmit side's control header byte.
struct ControlHalf<'a, H, C>(&'a mut H, C);

impl<W: UartWrite> hello::ControlTx for ControlHalf<'_, UartTransportTx<W>, u8> {
    type Error = Error<W::Error>;

    fn send_control(
        &mut self,
        frame: &[u8; hello::LEN],
    ) -> impl Future<Output = Result<(), Self::Error>> + MaybeSend {
        self.0.write_frame(self.1, frame)
    }
}

impl<R: UartRead> hello::ControlRx for ControlHalf<'_, UartTransportRx<R>, ()> {
    type Error = Error<R::Error>;

    fn recv_control(
        &mut self,
        buf: &mut [u8; hello::LEN],
    ) -> impl Future<Output = Result<usize, Self::Error>> + MaybeSend {
        self.0.recv_message(buf, true)
    }
}
