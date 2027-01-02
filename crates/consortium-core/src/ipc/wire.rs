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

//! Wire-safety marker for cross-core message types.
//!
//! A message crosses an address-space boundary as raw bytes, so any field whose
//! value only means something in the sender's address space — a pointer, a
//! reference, a function pointer — arrives as garbage. Width-varying integers
//! (`usize`, `isize`) are the same hazard in slower motion: a 64-bit A-core and a
//! 32-bit M-core disagree on the size, so the layouts do not match.
//!
//! [`IpcSafe`] is the marker that rules those out. Blanket impls cover the
//! fixed-width primitives, arrays, and small tuples; user types should use
//! `#[derive(IpcSafe)]` from `consortium-macros`, which walks the entire field
//! type tree and so also rejects them when hidden inside a generic. A hand-written
//! `impl` is `unsafe`, making the ABI contract an explicit choice.

/// Marker trait for types that are safe to transmit as cross-core IPC messages.
///
/// Implementors guarantee all field values are:
/// - Sized and ABI-stable
/// - Free of raw pointers, references, and function pointers (which embed address-space
///   assumptions that are meaningless across separate processor cores)
/// - Free of platform-dependent integer widths (`usize`, `isize`)
///
/// Use `#[derive(IpcSafe)]` from `consortium-macros` to automatically enforce
/// these constraints at compile time. The derive rejects forbidden types anywhere in the
/// field's type tree — including inside generics like `Vec<usize>` or `Option<*const u8>`.
///
/// Manual `impl IpcSafe` is `unsafe` so that out-of-derive impls require the author to
/// acknowledge the ABI contract explicitly.
///
/// # Safety
///
/// Implementors must guarantee the type has a fixed, platform-independent layout with no
/// address-space-local constructs (raw pointers, references, function pointers, or
/// `usize`/`isize`), so the bytes are meaningful when shared verbatim across cores.
///
/// # Example
///
/// ```rust,ignore
/// use consortium_core::ipc::IpcSafe;
///
/// #[derive(IpcSafe)]
/// struct MotorCommand {
///     motor_id: u8,
///     target_rpm: i32,
///     torque_limit: f32,
/// }
/// ```
// SAFETY: implementors must ensure the type has a fixed, platform-independent layout
// with no address-space-local constructs.
pub unsafe trait IpcSafe: Schema {}

/// A message type's structural wire identity, checked at `Connect` (COM-A2).
///
/// `#[derive(IpcSafe)]` implements it too. Types that cannot be `IpcSafe`, such as
/// `prost` messages holding a `String` or a `Vec`, take `#[derive(Schema)]` alone,
/// or implement it by hand. A manual `SCHEMA` must fold in every field's schema,
/// in order, through [`schema`], so that a change in a nested type changes it.
pub trait Schema {
    /// Hash of the type's field names, field types, order and enum variants.
    const SCHEMA: u64;
}

/// FNV-1a over a domain label and ordered little-endian child identities.
/// This detects accidental drift and provides no authentication.
pub const fn schema(label: &str, children: &[u64]) -> u64 {
    let bytes = label.as_bytes();
    let mut hash = 0xcbf29ce484222325u64;
    let mut i = 0;
    while i < bytes.len() + 1 + children.len() * 8 {
        let byte = if i < bytes.len() {
            bytes[i]
        } else if i == bytes.len() {
            0
        } else {
            let j = i - bytes.len() - 1;
            children[j / 8].to_le_bytes()[j % 8]
        };
        hash = (hash ^ byte as u64).wrapping_mul(0x100000001b3);
        i += 1;
    }
    hash
}

/// A codec's on-wire representation, independent of scratch space and allocation.
pub trait WireFormat {
    const FORMAT: u64;
}

#[cfg(feature = "postcard")]
impl WireFormat for crate::codec::PostcardCodec {
    const FORMAT: u64 = schema("postcard", &[]);
}
#[cfg(feature = "prost")]
impl WireFormat for crate::codec::ProstCodec {
    const FORMAT: u64 = schema("prost", &[]);
}
#[cfg(feature = "rkyv")]
impl<const N: usize> WireFormat for crate::codec::RkyvCodec<N> {
    const FORMAT: u64 = {
        use rkyv::primitive::{ArchivedU32, ArchivedUsize};
        // SAFETY: the archived integer is exactly four initialized bytes.
        let bytes =
            unsafe { core::mem::transmute::<ArchivedU32, [u8; 4]>(ArchivedU32::from_native(1)) };
        schema(
            "rkyv-0.8",
            &[
                bytes[0] as u64,
                size_of::<ArchivedUsize>() as u64,
                align_of::<ArchivedU32>() as u64,
            ],
        )
    };
}

/// Hash in primary-to-secondary order on both ends of a link.
pub const fn fingerprint<P: super::Protocol, S: super::Side>(mtu: usize) -> u64
where
    P::Tx: Schema,
    P::Rx: Schema,
    P::Codec: WireFormat,
{
    let (tx, rx) = if S::INDEX == 0 {
        (P::Tx::SCHEMA, P::Rx::SCHEMA)
    } else {
        (P::Rx::SCHEMA, P::Tx::SCHEMA)
    };
    schema("CIPC", &[tx, rx, P::Codec::FORMAT, mtu as u64])
}

/// Impls for primitive fixed-width, ABI-stable types.
macro_rules! impl_ipc_safe_primitive {
    ($($ty:ty),* $(,)?) => {$(
        // SAFETY: a fixed-width primitive has the same size and layout on every
        // core, and holds no pointer, reference, or platform-width integer.
        unsafe impl IpcSafe for $ty {}
        impl Schema for $ty {
            const SCHEMA: u64 = schema(stringify!($ty), &[]);
        }
    )*};
}

impl_ipc_safe_primitive!(
    u8,
    u16,
    u32,
    u64,
    u128,
    i8,
    i16,
    i32,
    i64,
    i128,
    f32,
    f64,
    bool,
    ()
);

// SAFETY: a fixed-size array of an IpcSafe element is itself fixed-size and
// portable; `N` is a compile-time length, not a stored `usize`.
unsafe impl<T: IpcSafe, const N: usize> IpcSafe for [T; N] {}
impl<T: Schema, const N: usize> Schema for [T; N] {
    const SCHEMA: u64 = schema("array", &[T::SCHEMA, N as u64]);
}

// SAFETY: every element is IpcSafe, so the tuple has a fixed layout with no
// address-space-local construct.
unsafe impl<T0: IpcSafe> IpcSafe for (T0,) {}
impl<T0: Schema> Schema for (T0,) {
    const SCHEMA: u64 = schema("tuple", &[T0::SCHEMA]);
}
// SAFETY: every element is IpcSafe, so the tuple has a fixed layout with no
// address-space-local construct.
unsafe impl<T0: IpcSafe, T1: IpcSafe> IpcSafe for (T0, T1) {}
impl<T0: Schema, T1: Schema> Schema for (T0, T1) {
    const SCHEMA: u64 = schema("tuple", &[T0::SCHEMA, T1::SCHEMA]);
}
// SAFETY: every element is IpcSafe, so the tuple has a fixed layout with no
// address-space-local construct.
unsafe impl<T0: IpcSafe, T1: IpcSafe, T2: IpcSafe> IpcSafe for (T0, T1, T2) {}
impl<T0: Schema, T1: Schema, T2: Schema> Schema for (T0, T1, T2) {
    const SCHEMA: u64 = schema("tuple", &[T0::SCHEMA, T1::SCHEMA, T2::SCHEMA]);
}
// SAFETY: every element is IpcSafe, so the tuple has a fixed layout with no
// address-space-local construct.
unsafe impl<T0: IpcSafe, T1: IpcSafe, T2: IpcSafe, T3: IpcSafe> IpcSafe for (T0, T1, T2, T3) {}
impl<T0: Schema, T1: Schema, T2: Schema, T3: Schema> Schema for (T0, T1, T2, T3) {
    const SCHEMA: u64 = schema("tuple", &[T0::SCHEMA, T1::SCHEMA, T2::SCHEMA, T3::SCHEMA]);
}

impl<T: Schema> Schema for Option<T> {
    const SCHEMA: u64 = schema("option", &[T::SCHEMA]);
}

#[cfg(any(feature = "alloc", feature = "prost"))]
impl Schema for alloc::string::String {
    const SCHEMA: u64 = schema("string", &[]);
}

#[cfg(any(feature = "alloc", feature = "prost"))]
impl<T: Schema> Schema for alloc::vec::Vec<T> {
    const SCHEMA: u64 = schema("vec", &[T::SCHEMA]);
}

/// The link-level hello of framed transports (UART, FDCAN, RPMsg), which have no
/// descriptor to publish a fingerprint in (COM-A2).
///
/// A hello frame is 16 bytes: `CIH`, a kind byte (`H` hello, `A` acknowledgement)
/// and the sender's fingerprint and nonce, little-endian. The transport carries it as
/// a *control* frame that its data path can tell apart and drops, because the
/// exchange below can leave one acknowledgement in flight after both sides finish.
pub mod hello {
    use core::{
        future::{Future, poll_fn},
        pin::pin,
        task::Poll,
    };

    use crate::MaybeSend;

    /// Length of a hello or acknowledgement frame.
    pub const LEN: usize = 16;

    /// What a control frame says.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Kind {
        /// "I am starting this run; tell me you are there."
        Hello,
        /// "I saw your hello of this run."
        Ack,
    }

    /// A decoded control frame.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Frame {
        /// Hello or acknowledgement.
        pub kind: Kind,
        /// The sender's channel fingerprint.
        pub fingerprint: u64,
        /// A hello's run nonce, which an acknowledgement echoes.
        pub nonce: u32,
    }

    /// Encode a control frame: `CIH`, the kind (`H`/`A`), the fingerprint and
    /// the nonce, both little-endian.
    pub const fn encode(frame: Frame) -> [u8; LEN] {
        let f = frame.fingerprint.to_le_bytes();
        let n = frame.nonce.to_le_bytes();
        let k = match frame.kind {
            Kind::Hello => b'H',
            Kind::Ack => b'A',
        };
        [
            b'C', b'I', b'H', k, f[0], f[1], f[2], f[3], f[4], f[5], f[6], f[7], n[0], n[1], n[2],
            n[3],
        ]
    }

    /// Decode a control frame; `None` for anything that is not one.
    pub fn decode(bytes: &[u8]) -> Option<Frame> {
        let bytes: &[u8; LEN] = bytes.try_into().ok()?;
        if bytes[..3] != *b"CIH" {
            return None;
        }
        let kind = match bytes[3] {
            b'H' => Kind::Hello,
            b'A' => Kind::Ack,
            _ => return None,
        };
        let mut f = [0; 8];
        f.copy_from_slice(&bytes[4..12]);
        let mut n = [0; 4];
        n.copy_from_slice(&bytes[12..]);
        Some(Frame {
            kind,
            fingerprint: u64::from_le_bytes(f),
            nonce: u32::from_le_bytes(n),
        })
    }

    /// The nonce for a transport's next run: random under `std` (the standard
    /// library seeds it from the OS), otherwise `previous + 1`. Never 0.
    pub fn next_nonce(previous: u32) -> u32 {
        #[cfg(feature = "std")]
        {
            use std::hash::{BuildHasher, RandomState};
            let n = RandomState::new().hash_one(previous) as u32;
            if n != previous && n != 0 {
                return n;
            }
        }
        previous.wrapping_add(1).max(1)
    }

    /// A transport's transmit side, writing one control frame.
    pub trait ControlTx {
        /// The transport's error.
        type Error;
        /// Write `frame` as a control frame.
        fn send_control(
            &mut self,
            frame: &[u8; LEN],
        ) -> impl Future<Output = Result<(), Self::Error>> + MaybeSend;
    }

    /// A transport's receive side, reading control frames and dropping data.
    pub trait ControlRx {
        /// The transport's error.
        type Error;
        /// Copy the next control frame into `buf` and return its length.
        fn recv_control(
            &mut self,
            buf: &mut [u8; LEN],
        ) -> impl Future<Output = Result<usize, Self::Error>> + MaybeSend;
    }

    /// Respond to an initiating peer after the transport learns its address.
    /// Send this even on mismatch so both peers can compare fingerprints.
    /// An acknowledgement never elicits another acknowledgement.
    pub fn respond(peer: Frame, fingerprint: u64) -> Option<[u8; LEN]> {
        (peer.kind == Kind::Hello).then(|| {
            encode(Frame {
                kind: Kind::Ack,
                fingerprint,
                nonce: peer.nonce,
            })
        })
    }

    /// Run the exchange and return the peer's fingerprint; the caller compares it.
    ///
    /// Each side sends a hello carrying `nonce`, then waits for the first control
    /// frame that answers this run: a hello, which it acknowledges (so a peer
    /// whose own hello was lost, because this side was not yet listening, still
    /// finishes), or an acknowledgement echoing `nonce`. An acknowledgement of an
    /// earlier run's hello is ignored. A side that starts first therefore waits
    /// for the other's hello rather than needing its own to arrive, and a
    /// mismatched peer is answered too, so both ends fail rather than one hanging.
    ///
    /// The first hello is sent while the receive side already listens, so two
    /// peers starting at once cannot block each other on a full transmit FIFO.
    pub async fn exchange<T: ControlTx, R: ControlRx<Error = T::Error>>(
        tx: &mut T,
        rx: &mut R,
        fingerprint: u64,
        nonce: u32,
    ) -> Result<u64, T::Error> {
        let hello = encode(Frame {
            kind: Kind::Hello,
            fingerprint,
            nonce,
        });
        let peer = {
            let mut sending = pin!(tx.send_control(&hello));
            let mut sent = false;
            let peer = loop {
                let mut buf = [0; LEN];
                let n = {
                    let mut receiving = pin!(rx.recv_control(&mut buf));
                    poll_fn(|cx| {
                        if !sent {
                            if let Poll::Ready(result) = sending.as_mut().poll(cx) {
                                result?;
                                sent = true;
                            }
                        }
                        receiving.as_mut().poll(cx)
                    })
                    .await?
                };
                match decode(&buf[..n.min(LEN)]) {
                    Some(f) if f.kind == Kind::Hello || f.nonce == nonce => break f,
                    _ => {}
                }
            };
            if !sent {
                sending.await?;
            }
            peer
        };
        if let Some(ack) = respond(peer, fingerprint) {
            tx.send_control(&ack).await?;
        }
        Ok(peer.fingerprint)
    }
}
