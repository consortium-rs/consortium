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

//! CAN-backed [`SendTransport`]/[`RecvTransport`] implementations.
//!
//! CAN is a *wired* transport with an implicit, transport-coupled (Type-B)
//! doorbell: the arrival of a frame is itself the notification, so unlike the
//! shared-memory transport there is no [`Doorbell`](consortium_core::ipc::Doorbell)
//! type parameter. There is no `Side` parameter either — direction is carried
//! by the identifier each half is bound to.
//!
//! There is only one impl family here, because the [`CanTx`]/[`CanRx`] seam is this crate's own and its futures are declared
//! `MaybeSend` directly. The `std` feature changes what `MaybeSend` requires,
//! not which code is compiled.

use core::future::Future;

use consortium_core::ipc::{
    Chan, Connect, MaybeSend, RecvTransport, SendTransport, Split,
    TransportError as TransportErrorTrait, hello,
};
use consortium_hal::bus::can::Filters;
use embedded_can::Id;

use crate::can::{CanFrame, CanRx, CanTx};
use crate::error::Error;
use crate::frame::{self, ControlReassembler, FD_PAYLOAD, Push, Reassembler, Segmenter};

/// Send half of a CAN transport: segments payloads and transmits them under
/// this endpoint's identifier. Pass it to `Sender<…>`.
pub struct CanTransportTx<T> {
    chan: Chan,
    id: Id,
    io: T,
    mtu: usize,
    /// The last COM-A2 hello's run nonce ([`hello::next_nonce`]).
    nonce: u32,
}

/// Receive half of a CAN transport: filters by identifier and reassembles
/// segmented messages. Pass it to `Receiver<…>`.
pub struct CanTransportRx<R> {
    chan: Chan,
    id: Id,
    io: R,
    /// Reassembly accumulator, sized by [`frame::rx_buf_len`].
    buf: &'static mut [u8],
    mtu: usize,
    reasm: Reassembler,
    /// The COM-A2 hello's own reassembly, apart from data.
    control: ControlReassembler<{ hello::LEN }>,
}

/// Full-duplex CAN transport pairing a send and a receive half.
///
/// The halves carry independent controller types so a split HAL driver's halves
/// fit directly. [`split`](Self::split) yields them for simultaneous
/// `Sender<…>` / `Receiver<…>` endpoints.
pub struct CanTransport<T, R> {
    tx: CanTransportTx<T>,
    rx: CanTransportRx<R>,
}

/// Reject an MTU the protocol cannot describe, shared by every constructor.
fn check_mtu<E>(mtu: usize) -> Result<(), Error<E>> {
    if mtu > frame::MAX_MTU {
        return Err(Error::PayloadTooLarge {
            payload_len: mtu,
            mtu: frame::MAX_MTU,
        });
    }
    Ok(())
}

impl<T: CanTx> CanTransportTx<T> {
    /// Construct a send half transmitting under `id`.
    ///
    /// Every frame this half emits carries `id`; the peer's receive half must be
    /// bound to the same value, and the reverse direction must use a different
    /// one so neither end reassembles its own traffic.
    pub fn new(
        chan: Chan,
        id: Id,
        io: T,
        mtu: usize,
    ) -> Result<Self, Error<core::convert::Infallible>> {
        Self::check_frame_capacity();
        check_mtu(mtu)?;
        Ok(Self {
            chan,
            id,
            io,
            mtu,
            nonce: 0,
        })
    }

    fn check_frame_capacity() {
        assert!(
            (frame::MIN_FRAME_PAYLOAD..=FD_PAYLOAD).contains(&T::MAX_PAYLOAD),
            "CAN frame capacity is outside the transport's supported range",
        );
    }

    /// The [`Chan`] this endpoint is bookkeeping for.
    pub fn chan(&self) -> Chan {
        self.chan
    }

    /// The CAN identifier every outgoing frame carries.
    pub fn id(&self) -> Id {
        self.id
    }

    /// Segment `payload` and transmit each frame in order.
    ///
    /// The controller preserves submission order, including when its TX FIFO
    /// accepts several segments before they reach the bus.
    async fn send_segmented(&mut self, payload: &[u8]) -> Result<(), Error<T::Error>> {
        if payload.len() > self.mtu {
            return Err(Error::PayloadTooLarge {
                payload_len: payload.len(),
                mtu: self.mtu,
            });
        }
        let cap = T::MAX_PAYLOAD;
        let mut scratch = [0u8; FD_PAYLOAD];
        let mut seg = Segmenter::new(payload, cap);
        let mut frames = 0usize;
        while let Some(len) = seg.next(&mut scratch[..cap]) {
            // Pad up to a length the medium can describe. On classic CAN every
            // length is representable and this is a no-op; on FD the DLC is
            // quantized above 8 bytes, so a 10-byte segment has to go out as
            // 12. The receiver ignores the difference — a `Single` carries its
            // own length and a `Continue` is bounded by the declared total.
            let padded = frame::padded_len(len).min(cap);
            scratch[len..padded].fill(0);
            let f = T::Frame::build(self.id, &scratch[..padded])
                .ok_or(Error::FrameRejected { len: padded })?;
            self.io.transmit(&f).await.map_err(Error::Can)?;
            frames += 1;
        }
        consortium_core::log::trace!(
            "can send: {} payload bytes in {} frames on {:?}",
            payload.len(),
            frames,
            self.chan
        );
        Ok(())
    }

    /// Transmit a COM-A2 control message as reserved-kind segments
    /// ([`frame::control_header`]), which the data path never reassembles.
    async fn send_control(&mut self, message: &[u8]) -> Result<(), Error<T::Error>> {
        let cap = T::MAX_PAYLOAD;
        let body = cap - frame::HEADER_LEN;
        let count = message.len().div_ceil(body);
        let mut scratch = [0u8; FD_PAYLOAD];
        for (index, chunk) in message.chunks(body).enumerate() {
            scratch[0] = frame::control_header(index as u8, index + 1 == count);
            let len = frame::HEADER_LEN + chunk.len();
            scratch[frame::HEADER_LEN..len].copy_from_slice(chunk);
            let padded = frame::padded_len(len).min(cap);
            scratch[len..padded].fill(0);
            let f = T::Frame::build(self.id, &scratch[..padded])
                .ok_or(Error::FrameRejected { len: padded })?;
            self.io.transmit(&f).await.map_err(Error::Can)?;
        }
        Ok(())
    }
}

impl<R: CanRx> CanTransportRx<R> {
    /// Construct a receive half listening on `id`.
    ///
    /// `buf` is caller-provided scratch of at least
    /// [`frame::rx_buf_len`]`(mtu)` bytes (use
    /// `consortium-runtime-mcu::static_buf!` in firmware).
    pub fn new(
        chan: Chan,
        id: Id,
        io: R,
        buf: &'static mut [u8],
        mtu: usize,
    ) -> Result<Self, Error<core::convert::Infallible>> {
        Self::check_buffer(mtu, buf.len())?;
        Ok(Self::from_validated(chan, id, io, buf, mtu))
    }

    fn check_buffer<E>(mtu: usize, got: usize) -> Result<(), Error<E>> {
        assert!(
            R::Frame::MAX_PAYLOAD >= frame::MIN_FRAME_PAYLOAD,
            "frame payload too small to carry a segmented message",
        );
        check_mtu(mtu)?;
        let needed = frame::rx_buf_len(mtu);
        if got < needed {
            return Err(Error::BufferTooSmall { needed, got });
        }
        Ok(())
    }

    fn from_validated(chan: Chan, id: Id, io: R, buf: &'static mut [u8], mtu: usize) -> Self {
        Self {
            chan,
            id,
            io,
            buf,
            mtu,
            reasm: Reassembler::default(),
            control: ControlReassembler::default(),
        }
    }

    /// The [`Chan`] this endpoint is bookkeeping for.
    pub fn chan(&self) -> Chan {
        self.chan
    }

    /// The CAN identifier this half accepts frames from.
    pub fn id(&self) -> Id {
        self.id
    }

    /// Await frames until one completes a message, copying it into `out`.
    ///
    /// Frames that are not ours, or that break the segmentation protocol, are
    /// logged and dropped: a shared bus is expected to carry other traffic, and
    /// a lost frame should cost one message rather than the endpoint.
    async fn recv_message(
        &mut self,
        out: &mut [u8],
        control: bool,
    ) -> Result<usize, Error<R::Error>> {
        loop {
            let f = self.io.receive().await.map_err(Error::Can)?;

            if f.id() == self.id
                && !f.is_remote()
                && f.data().first().is_some_and(|&b| frame::is_control(b))
            {
                if !control {
                    // An acknowledgement can still be in flight after both ends
                    // finished the hello; it is not data.
                    consortium_core::log::debug!(
                        "can recv: dropped control frame on {:?}",
                        self.chan
                    );
                } else if let Some(message) = self.control.push(f.data()) {
                    let len = message.len().min(out.len());
                    out[..len].copy_from_slice(&message[..len]);
                    return Ok(len);
                }
                continue;
            }
            if control {
                consortium_core::log::debug!(
                    "can recv: dropped frame awaiting hello on {:?}",
                    self.chan
                );
                continue;
            }

            let outcome = if f.id() != self.id {
                Err(frame::FrameError::ForeignId)
            } else if f.is_remote() {
                Err(frame::FrameError::Remote)
            } else {
                self.reasm.push(self.buf, self.mtu, f.data())
            };

            match outcome {
                Ok(Push::Consumed) => {}
                Ok(Push::Message { len }) => {
                    consortium_core::log::trace!(
                        "can recv: {} byte message on {:?}",
                        len,
                        self.chan
                    );
                    out[..len].copy_from_slice(&self.buf[..len]);
                    return Ok(len);
                }
                Err(e) => {
                    consortium_core::log::warn!(
                        "can recv: dropped frame on {:?}: {:?}",
                        self.chan,
                        e
                    );
                }
            }
        }
    }
}

impl<T: CanTx, R: CanRx> CanTransport<T, R> {
    /// Construct a full-duplex transport.
    ///
    /// `tx_id` and `rx_id` must differ, and equality is rejected with
    /// [`Error::SameIdentifier`]: both halves sit on the same bus, so a shared
    /// identifier would make this endpoint reassemble its own frames. That is
    /// not hypothetical — a controller configured for loopback or
    /// self-reception, as bring-up self-tests use, echoes every frame back.
    ///
    /// Two halves on genuinely separate buses may share an identifier; build
    /// them with [`CanTransportTx::new`] and [`CanTransportRx::new`]
    /// directly, which do not pair the two directions.
    pub fn new(
        chan: Chan,
        tx_id: Id,
        rx_id: Id,
        tx_io: T,
        rx_io: R,
        rx_buf: &'static mut [u8],
        mtu: usize,
    ) -> Result<Self, Error<core::convert::Infallible>> {
        Self::new_filtered(chan, tx_id, rx_id, rx_buf, mtu, |_| Ok((tx_io, rx_io)))
    }

    /// Construct a transport and its controller with an exact hardware RX filter.
    ///
    /// The controller factory receives the filter to program during driver
    /// construction and returns its split halves. The transport also checks
    /// the frame identifier in software.
    pub fn new_filtered<E>(
        chan: Chan,
        tx_id: Id,
        rx_id: Id,
        rx_buf: &'static mut [u8],
        mtu: usize,
        controller: impl FnOnce(Filters) -> Result<(T, R), E>,
    ) -> Result<Self, Error<E>> {
        if tx_id == rx_id {
            return Err(Error::SameIdentifier);
        }
        CanTransportTx::<T>::check_frame_capacity();
        CanTransportRx::<R>::check_buffer(mtu, rx_buf.len())?;
        let (tx_io, rx_io) = controller(Filters::exact(rx_id)).map_err(Error::Can)?;
        Ok(Self {
            tx: CanTransportTx {
                chan,
                id: tx_id,
                io: tx_io,
                mtu,
                nonce: 0,
            },
            rx: CanTransportRx::from_validated(chan, rx_id, rx_io, rx_buf, mtu),
        })
    }

    /// Restore the halves of a split endpoint, retaining its hello nonce and receive state.
    pub fn reunite(tx: CanTransportTx<T>, rx: CanTransportRx<R>) -> Self {
        assert_eq!(tx.chan, rx.chan);
        assert_eq!(tx.mtu, rx.mtu);
        assert_ne!(tx.id, rx.id);
        Self { tx, rx }
    }

    /// The [`Chan`] both halves are bookkeeping for.
    pub fn chan(&self) -> Chan {
        self.tx.chan
    }
}

/// Separates the halves for a simultaneous `Sender<…>` and `Receiver<…>`.
impl<T, R> Split for CanTransport<T, R> {
    type Tx = CanTransportTx<T>;
    type Rx = CanTransportRx<R>;

    fn split(self) -> (Self::Tx, Self::Rx) {
        (self.tx, self.rx)
    }
}

impl<T: CanTx> TransportErrorTrait for CanTransportTx<T> {
    type Error = Error<T::Error>;
}

impl<T: CanTx> SendTransport for CanTransportTx<T> {
    async fn send(&mut self, data: &[u8]) -> Result<(), Self::Error> {
        self.send_segmented(data).await
    }

    fn max_send_size(&self) -> usize {
        self.mtu
    }
}

impl<R: CanRx> TransportErrorTrait for CanTransportRx<R> {
    type Error = Error<R::Error>;
}

impl<R: CanRx> RecvTransport for CanTransportRx<R> {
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

// The full-duplex impls require both halves to agree on the controller's error
// type, so the transport as a whole has one.
impl<T: CanTx, R: CanRx<Error = T::Error>> TransportErrorTrait for CanTransport<T, R> {
    type Error = Error<T::Error>;
}

impl<T: CanTx, R: CanRx<Error = T::Error>> SendTransport for CanTransport<T, R> {
    // Spelled as an explicit RPITIT rather than an `async fn` so delegation is a
    // plain forward instead of another future layer.
    fn send(&mut self, data: &[u8]) -> impl Future<Output = Result<(), Self::Error>> + MaybeSend {
        self.tx.send(data)
    }

    fn max_send_size(&self) -> usize {
        self.tx.max_send_size()
    }
}

impl<T: CanTx, R: CanRx<Error = T::Error>> RecvTransport for CanTransport<T, R> {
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

impl<T: CanTx, R: CanRx<Error = T::Error>> Connect for CanTransport<T, R> {
    /// Canonical channel fingerprint from `consortium_core::ipc::fingerprint`.
    type Params = u64;

    /// Exchange the COM-A2 hello ([`hello::exchange`]) as control frames.
    async fn connect(&mut self, fingerprint: u64) -> Result<(), Self::Error> {
        self.tx.nonce = hello::next_nonce(self.tx.nonce);
        let nonce = self.tx.nonce;
        let actual = hello::exchange(
            &mut ControlHalf(&mut self.tx),
            &mut ControlHalf(&mut self.rx),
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

/// The halves as the COM-A2 hello sees them: control frames only.
struct ControlHalf<'a, H>(&'a mut H);

impl<T: CanTx> hello::ControlTx for ControlHalf<'_, CanTransportTx<T>> {
    type Error = Error<T::Error>;

    fn send_control(
        &mut self,
        frame: &[u8; hello::LEN],
    ) -> impl Future<Output = Result<(), Self::Error>> + MaybeSend {
        self.0.send_control(frame)
    }
}

impl<R: CanRx> hello::ControlRx for ControlHalf<'_, CanTransportRx<R>> {
    type Error = Error<R::Error>;

    fn recv_control(
        &mut self,
        buf: &mut [u8; hello::LEN],
    ) -> impl Future<Output = Result<usize, Self::Error>> + MaybeSend {
        self.0.recv_message(buf, true)
    }
}
