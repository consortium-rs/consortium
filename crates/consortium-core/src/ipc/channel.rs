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

//! Typed, directed communication endpoints over one transport half.
//!
//! [`Sender`] and [`Receiver`] are the main API for application code. They encode and
//! decode messages via a [`CodecFor`] and hand bytes to the underlying transport half.
use crate::codec::CodecFor;
use core::marker::PhantomData;

use crate::AckSendTransport;
use crate::Chan;
use crate::{RecvTransport, SendTransport};

/// A typed endpoint that sends `T` over a send half.
///
/// # Type parameters
///
/// - `T`  - message type
/// - `Tr` - send half ([`SendTransport`])
/// - `C`  - codec; any [`CodecFor<T>`] family, e.g. `crate::codec::PostcardCodec`
///
/// # Buffer ownership
///
/// `Sender` does not allocate. The caller provides a `&'static mut [u8]`
/// scratch buffer at construction. In `no_std` environments this is
/// typically a `static` array — see `consortium_runtime_mcu::static_buf!` for a
/// helper that takes the raw `static mut` out of application code:
///
/// ```rust,ignore
/// use consortium_core::codec::PostcardCodec;
/// use consortium_core::ipc::Sender;
///
/// static mut BUF: [u8; 256] = [0u8; 256];
///
/// // Taking the one and only reference to BUF.
/// let buf = unsafe { &mut *core::ptr::addr_of_mut!(BUF) };
/// let tx = Sender::<MyMsg, _, PostcardCodec>::new(chan, transport, buf);
/// ```
///
/// The buffer must be at least `transport.max_send_size()` bytes.
pub struct Sender<T, Tr, C> {
    chan: Chan,
    transport: Tr,
    buf: &'static mut [u8],
    // No `T` or `C` is stored: `fn(&T) -> C` keeps `Send`/`Sync` independent of both.
    _marker: PhantomData<fn(&T) -> C>,
}

impl<T, Tr, C> Sender<T, Tr, C> {
    /// Construct a [`Sender`].
    ///
    /// `chan`      - validated channel identifier
    /// `transport` - initialised send half
    /// `buf`       - scratch buffer, sized for the transport MTU
    pub fn new(chan: Chan, transport: Tr, buf: &'static mut [u8]) -> Self {
        Self {
            chan,
            transport,
            buf,
            _marker: PhantomData,
        }
    }

    /// The [`Chan`] this endpoint is bound to.
    pub fn chan(&self) -> Chan {
        self.chan
    }

    /// Recover the transport half and its scratch buffer for reconnection.
    pub fn into_parts(self) -> (Tr, &'static mut [u8]) {
        (self.transport, self.buf)
    }
}

impl<T, Tr, C> Sender<T, Tr, C>
where
    Tr: SendTransport,
    C: CodecFor<T>,
{
    /// Encode `msg` with the codec and hand the bytes to the transport.
    ///
    /// The transport rings the doorbell internally.
    /// Returns when bytes are handed off - not when the remote has
    /// processed them.
    pub async fn send(&mut self, msg: &T) -> Result<(), ChannelError<C::Error, Tr::Error>> {
        let n = C::encode(msg, self.buf).map_err(ChannelError::Codec)?;

        crate::log::info!("Sender::send: encoded {} bytes on {:?}", n, self.chan);

        self.transport
            .send(self.buf[..n].as_ref())
            .await
            .map_err(ChannelError::Transport)
    }
}

/// Acknowledged sending, for the transports that support it.
///
/// A separate `impl` block bounded on [`AckSendTransport`] rather than a method on the
/// block above, so a sender over a transport that cannot acknowledge simply does not have
/// this method — no runtime capability check, no `unimplemented!`.
impl<T, Tr, C> Sender<T, Tr, C>
where
    Tr: AckSendTransport,
    C: CodecFor<T>,
{
    /// Encode and send `msg`, resolving only once the peer has taken it.
    ///
    /// See [`AckSendTransport`] for the contract — in particular that this has no timeout,
    /// that a cancelled send may still be delivered, and that two peers both awaiting an
    /// acknowledgement with nothing draining the other direction will deadlock.
    pub async fn send_acked(&mut self, msg: &T) -> Result<(), ChannelError<C::Error, Tr::Error>> {
        let n = C::encode(msg, self.buf).map_err(ChannelError::Codec)?;
        crate::log::info!("Sender::send_acked: encoded {} bytes on {:?}", n, self.chan);
        self.transport
            .send_acked(self.buf[..n].as_ref())
            .await
            .map_err(ChannelError::Transport)
    }
}

/// A typed endpoint that receives `T` over a receive half.
///
/// # Type parameters
///
/// - `T`  - message type
/// - `Tr` - receive half ([`RecvTransport`])
/// - `C`  - codec; any [`CodecFor<T>`] family
///
/// Like [`Sender`], it does not allocate: the caller supplies a `&'static mut [u8]`
/// scratch buffer of at least `transport.max_recv_size()` bytes.
pub struct Receiver<T, Tr, C> {
    chan: Chan,
    transport: Tr,
    buf: &'static mut [u8],
    // No `T` or `C` is stored: `fn(&T) -> C` keeps `Send`/`Sync` independent of both.
    _marker: PhantomData<fn(&T) -> C>,
}

impl<T, Tr, C> Receiver<T, Tr, C> {
    /// Construct a [`Receiver`].
    ///
    /// `chan`      - validated channel identifier
    /// `transport` - initialised receive half
    /// `buf`       - scratch buffer, sized for the transport MTU
    pub fn new(chan: Chan, transport: Tr, buf: &'static mut [u8]) -> Self {
        Self {
            chan,
            transport,
            buf,
            _marker: PhantomData,
        }
    }

    /// The [`Chan`] this endpoint is bound to.
    pub fn chan(&self) -> Chan {
        self.chan
    }

    /// Recover the transport half and its scratch buffer for reconnection.
    pub fn into_parts(self) -> (Tr, &'static mut [u8]) {
        (self.transport, self.buf)
    }
}

impl<T, Tr, C> Receiver<T, Tr, C>
where
    Tr: RecvTransport,
    C: CodecFor<T>,
{
    /// Await the next message from the transport and decode it.
    ///
    /// Blocks until the transport's doorbell fires and bytes arrive, then returns the
    /// codec's [`CodecFor::Decoded`]: an owned `T` for `PostcardCodec` and `ProstCodec`,
    /// a `&T::Archived` borrowing the scratch buffer for `RkyvCodec`. The `&mut self`
    /// borrow is what keeps a zero-copy value valid: the next `recv` cannot overwrite
    /// the buffer while it is held.
    pub async fn recv<'a>(&'a mut self) -> Result<C::Decoded<'a>, ChannelError<C::Error, Tr::Error>>
    where
        T: 'a,
    {
        let n = self
            .transport
            .recv(self.buf)
            .await
            .map_err(ChannelError::Transport)?;

        crate::log::info!("Receiver::recv: received {} bytes on {:?}", n, self.chan);

        C::decode(&self.buf[..n]).map_err(ChannelError::Codec)
    }
}

/// Unified error for [`Sender`] and [`Receiver`] operations.
///
/// Separates codec failures (`CE`, the codec's `Error`) from transport failures (`TE`,
/// the transport half's `Error`) so callers can handle them independently.
pub enum ChannelError<CE, TE> {
    /// The codec failed to encode or decode the message.
    Codec(CE),
    /// The transport failed to move the bytes.
    Transport(TE),
}

impl<CE: core::fmt::Debug, TE: core::fmt::Debug> core::fmt::Debug for ChannelError<CE, TE> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Codec(err) => f.debug_tuple("Codec").field(err).finish(),
            Self::Transport(err) => f.debug_tuple("Transport").field(err).finish(),
        }
    }
}

impl<CE: core::fmt::Display, TE: core::fmt::Display> core::fmt::Display for ChannelError<CE, TE> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Codec(e) => write!(f, "codec error: {e}"),
            Self::Transport(e) => write!(f, "transport error: {e}"),
        }
    }
}

impl<CE: core::error::Error + 'static, TE: core::error::Error + 'static> core::error::Error
    for ChannelError<CE, TE>
{
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Codec(e) => Some(e),
            Self::Transport(e) => Some(e),
        }
    }
}

#[cfg(test)]
mod tests {
    extern crate std;

    use super::*;
    use crate::codec::Codec;
    use core::fmt;
    use futures::executor::block_on;
    use std::boxed::Box;
    use std::vec::Vec;

    #[derive(Debug, PartialEq)]
    struct Message {
        sequence: u8,
    }

    #[derive(Debug, PartialEq)]
    enum CodecError {
        Encode,
        Decode,
    }

    impl fmt::Display for CodecError {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(f, "{self:?}")
        }
    }

    struct MockCodec;

    impl Codec for MockCodec {
        type Error = CodecError;
    }

    impl CodecFor<Message> for MockCodec {
        type Decoded<'buf>
            = Message
        where
            Message: 'buf;

        fn encode(msg: &Message, buf: &mut [u8]) -> Result<usize, Self::Error> {
            if msg.sequence == 0xFF || buf.is_empty() {
                return Err(CodecError::Encode);
            }
            buf[0] = msg.sequence;
            Ok(1)
        }

        fn decode<'buf>(buf: &'buf [u8]) -> Result<Self::Decoded<'buf>, Self::Error>
        where
            Message: 'buf,
        {
            match buf {
                [0xEE, ..] | [] => Err(CodecError::Decode),
                [sequence, ..] => Ok(Message {
                    sequence: *sequence,
                }),
            }
        }
    }

    #[derive(Debug, PartialEq)]
    enum TransportError {
        Send,
        Recv,
        BufferTooSmall,
    }

    impl fmt::Display for TransportError {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(f, "{self:?}")
        }
    }

    #[derive(Default)]
    struct MockTransport {
        sent: Vec<u8>,
        recv_payload: Vec<u8>,
        fail_send: bool,
        fail_recv: bool,
    }

    impl crate::TransportError for MockTransport {
        type Error = TransportError;
    }

    impl crate::SendTransport for MockTransport {
        async fn send(&mut self, data: &[u8]) -> Result<(), Self::Error> {
            if self.fail_send {
                return Err(TransportError::Send);
            }
            self.sent.clear();
            self.sent.extend_from_slice(data);
            Ok(())
        }

        fn max_send_size(&self) -> usize {
            64
        }
    }

    impl crate::RecvTransport for MockTransport {
        async fn recv(&mut self, buf: &mut [u8]) -> Result<usize, Self::Error> {
            if self.fail_recv {
                return Err(TransportError::Recv);
            }
            if self.recv_payload.len() > buf.len() {
                return Err(TransportError::BufferTooSmall);
            }
            let n = self.recv_payload.len();
            buf[..n].copy_from_slice(&self.recv_payload);
            Ok(n)
        }

        fn max_recv_size(&self) -> usize {
            64
        }
    }

    fn scratch<const N: usize>() -> &'static mut [u8] {
        Box::leak(Box::new([0; N])).as_mut_slice()
    }

    #[test]
    fn sender_encodes_message_and_sends_bytes() {
        // SAFETY: `MockTransport` drives no doorbell line, so any id is valid for it.
        let ch = unsafe { Chan::new_unchecked(3) };
        let transport = MockTransport::default();
        let mut channel = Sender::<Message, _, MockCodec>::new(ch, transport, scratch::<8>());

        block_on(channel.send(&Message { sequence: 42 })).expect("send succeeds");

        assert_eq!(channel.chan(), ch);
        assert_eq!(channel.transport.sent, [42]);
    }

    #[test]
    fn sender_reports_codec_error_before_transport_send() {
        // SAFETY: `MockTransport` drives no doorbell line, so any id is valid for it.
        let ch = unsafe { Chan::new_unchecked(0) };
        let transport = MockTransport::default();
        let mut channel = Sender::<Message, _, MockCodec>::new(ch, transport, scratch::<8>());

        let err = block_on(channel.send(&Message { sequence: 0xFF }))
            .expect_err("codec encode should fail");

        assert!(matches!(err, ChannelError::Codec(CodecError::Encode)));
        assert!(channel.transport.sent.is_empty());
    }

    #[test]
    fn sender_reports_transport_send_error() {
        // SAFETY: `MockTransport` drives no doorbell line, so any id is valid for it.
        let ch = unsafe { Chan::new_unchecked(0) };
        let transport = MockTransport {
            fail_send: true,
            ..MockTransport::default()
        };
        let mut channel = Sender::<Message, _, MockCodec>::new(ch, transport, scratch::<8>());

        let err = block_on(channel.send(&Message { sequence: 7 }))
            .expect_err("transport send should fail");

        assert!(matches!(err, ChannelError::Transport(TransportError::Send)));
    }

    #[test]
    fn receiver_receives_bytes_and_decodes_message() {
        // SAFETY: `MockTransport` drives no doorbell line, so any id is valid for it.
        let ch = unsafe { Chan::new_unchecked(1) };
        let transport = MockTransport {
            recv_payload: std::vec![9],
            ..MockTransport::default()
        };
        let mut channel = Receiver::<Message, _, MockCodec>::new(ch, transport, scratch::<8>());

        let decoded = block_on(channel.recv()).expect("recv succeeds");

        assert_eq!(decoded, Message { sequence: 9 });
    }

    #[test]
    fn receiver_reports_transport_recv_error() {
        // SAFETY: `MockTransport` drives no doorbell line, so any id is valid for it.
        let ch = unsafe { Chan::new_unchecked(1) };
        let transport = MockTransport {
            fail_recv: true,
            ..MockTransport::default()
        };
        let mut channel = Receiver::<Message, _, MockCodec>::new(ch, transport, scratch::<8>());

        let err = block_on(channel.recv()).expect_err("transport recv should fail");

        assert!(matches!(err, ChannelError::Transport(TransportError::Recv)));
    }

    #[test]
    fn receiver_reports_codec_decode_error() {
        // SAFETY: `MockTransport` drives no doorbell line, so any id is valid for it.
        let ch = unsafe { Chan::new_unchecked(1) };
        let transport = MockTransport {
            recv_payload: std::vec![0xEE],
            ..MockTransport::default()
        };
        let mut channel = Receiver::<Message, _, MockCodec>::new(ch, transport, scratch::<8>());

        let err = block_on(channel.recv()).expect_err("codec decode should fail");

        assert!(matches!(err, ChannelError::Codec(CodecError::Decode)));
    }
}
