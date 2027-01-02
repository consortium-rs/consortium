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

use core::{future::Future, marker::PhantomData};

use consortium_core::ipc::{
    AckSendTransport, Chan, Connect, Doorbell, MaybeSend, Primary, RecvTransport, Secondary,
    SendTransport, Side, Split, TransportError,
};
use consortium_core::{
    CachedRegion, Region, TryError, TryRecvTransport, TrySendTransport, UncachedRegion,
    wait::{self, Readiness},
};

use crate::{
    descriptor::{
        ACK, CONFIRM, ChannelLayout, DESCRIPTOR_LENGTH, DescriptorLayout, MAGIC_WORD,
        NUM_CHANNELS_OFFSET, PEER_SCHEMA, PRIMARY, RX_UPDATED_ID_OFFSET, SECONDARY,
        accept_descriptor, commit_descriptor, descriptor_published, publish_descriptor,
        read_channel, required_region_len, slot_offset,
    },
    error::Error,
    handshake::{self, Probe, Store},
    slot_internal as slot,
    utils::{rv_u8, rv_u32, wv_u32},
};

pub trait RegionSharedMemoryTransportable: consortium_core::region::Region {}

impl RegionSharedMemoryTransportable for CachedRegion {}
impl RegionSharedMemoryTransportable for UncachedRegion {}

/// What a transport, or either half of one, holds of the shared window: the
/// doorbell, the region, and the region's base pointer.
///
/// Keeping the window mapped is the region's job, not the transport's: a Linux
/// region type such as `consortium_runtime_app::uio::UioRegion` owns the UIO
/// devices it and the doorbell are mapped from, and clones of it keep them alive.
///
/// A `Link` is only ever built by [`SharedMemoryTransport::new`], whose caller
/// vouches that `region` maps this channel's window, valid for reads and writes
/// for its whole length while any `Link` over it lives. Every function below
/// relies on that invariant to dereference `base` through the descriptor and slot
/// accessors.
struct Link<D, R> {
    doorbell: D,
    region: R,
    /// Offset 0x00 of the region (the descriptor header), cached from
    /// [`Region::as_ptr`].
    base: *mut u8,
    sessions: Option<(u32, u32)>,
}

impl<D, R: Region> Link<D, R> {
    fn word(&self, offset: usize) -> u32 {
        // SAFETY: the caller supplies a mapped window and only aligned word offsets are used.
        unsafe { rv_u32(self.base, offset) }
    }
    fn put(&self, offset: usize, value: u32) {
        // SAFETY: the handshake writes aligned header words in the checked window.
        unsafe { wv_u32(self.base, offset, value) }
    }

    #[inline]
    fn store(&self, action: Store) {
        match action {
            Store::Primary(n) => self.put(PRIMARY, n),
            Store::Secondary(n) => self.put(SECONDARY, n),
            Store::Confirm(n) => self.put(CONFIRM, n),
            Store::SchemaLow(n) => self.put(PEER_SCHEMA, n),
            Store::SchemaHigh(n) => self.put(PEER_SCHEMA + 4, n),
            Store::ClearAck => self.put(ACK, 0),
            Store::Ack(n) => {
                core::sync::atomic::fence(core::sync::atomic::Ordering::Release);
                self.put(ACK, n);
            }
        }
    }

    fn nonce(&self, offset: usize) -> u32 {
        self.region.invalidate();
        let previous = self.word(offset);
        #[cfg(feature = "std")]
        {
            use std::hash::{BuildHasher, RandomState};
            let n = RandomState::new().hash_one(previous) as u32;
            if n != previous && n != 0 {
                return n;
            }
        }
        handshake::next_nonce(previous)
    }

    // TLA: Memory.Restart
    fn restarted(&self) -> bool {
        self.sessions.is_some_and(|(p, s)| {
            self.word(0) != MAGIC_WORD || self.word(PRIMARY) != p || self.word(SECONDARY) != s
        })
    }
}

// SAFETY: `base` points into the inter-processor window `region` maps; no
// reference to that memory is ever handed out through the safe API, and the only
// aliasing is the intentional sharing with the peer that the slot protocol and
// doorbell order. Moving a `Link` to another thread is sound when its doorbell and
// region handles may move.
unsafe impl<D: Send, R: Send> Send for Link<D, R> {}

impl<D: Clone, R: Clone> Clone for Link<D, R> {
    fn clone(&self) -> Self {
        Self {
            doorbell: self.doorbell.clone(),
            region: self.region.clone(),
            base: self.base,
            sessions: self.sessions,
        }
    }
}

/// The transmit direction's lines and handshake results.
struct TxState {
    /// Line rung after publishing a message.
    ch: Chan,
    /// Line the peer rings to acknowledge this side's messages, if one is wired.
    ch_ack_rx: Option<Chan>,
    /// Smallest usable TX slot payload; `0` until the handshake records it.
    mtu: u32,
    /// Whether the peer published the acknowledgement capability for this side's TX
    /// channels; recorded by the handshake, `false` until then.
    ack_capable: bool,
}

/// The receive direction's lines and handshake results.
struct RxState {
    /// Line the peer rings after publishing a message.
    ch: Chan,
    /// Line this side rings to acknowledge a message the peer asked to have confirmed.
    ch_ack_tx: Option<Chan>,
    /// Smallest usable RX slot payload; `0` until the handshake records it.
    mtu: u32,
}

/// Outcome of one pass looking for a writable TX slot.
enum Acquire {
    /// A free slot was found, already checked against the channel's capacity.
    Ready { slot: *mut u8, channel_id: u8 },
    /// Every TX channel still holds a message the peer has not consumed.
    ///
    /// `all_acked` reports whether *every* occupying message set
    /// [`FLAG_ACK_REQUESTED`](slot::FLAG_ACK_REQUESTED). Only then is a slot guaranteed to
    /// announce itself when it frees, so only then may a caller park rather than fail: an
    /// unacknowledged message frees its slot silently, and waiting for an edge that will
    /// never arrive would hang.
    Full { all_acked: bool },
}

/// One pass over the channel table looking for a TX slot this side may write.
///
/// Always begins with a region invalidate, so the pass observes the peer's consumption
/// rather than a stale cache line.
// TLA: Memory.Send
fn acquire_tx_slot<S: Side, D: Doorbell, R: Region>(
    link: &Link<D, R>,
    data: &[u8],
) -> Result<Acquire, Error<D>> {
    let base = link.base;
    link.region.invalidate();
    if link.restarted() {
        return Err(Error::PeerRestarted);
    }

    // SAFETY: the `Link` invariant covers the descriptor header.
    let num_channels = unsafe { rv_u8(base, NUM_CHANNELS_OFFSET) };

    let mut free = None;
    let mut all_acked = true;
    for chan in 0..num_channels {
        // SAFETY: `chan` is within the channel table the header declares.
        let channel = unsafe { read_channel(base, chan as usize) };
        if !channel.direction.is_tx::<S>() {
            continue;
        }
        // SAFETY: `channel` was read from the descriptor; its slot lies within the region.
        let slot_addr = unsafe { channel.slot_addr(base) };
        // SAFETY: `slot_addr` points to a valid slot in the shared memory region.
        if unsafe { slot::is_consumed(slot_addr) } {
            free = Some((chan, channel, slot_addr));
            break;
        }
        // SAFETY: as above.
        all_acked &= unsafe { slot::ack_requested(slot_addr) };
    }

    let Some((channel_id, channel, slot_addr)) = free else {
        consortium_core::log::trace!(
            "send: no consumed tx channel available among {} channels (all acked: {})",
            num_channels,
            all_acked
        );
        return Ok(Acquire::Full { all_acked });
    };

    let capacity = (channel.size as usize)
        .checked_sub(slot::SLOT_HEADER)
        .ok_or_else(|| {
            consortium_core::log::trace!(
                "send: channel {} slot size {} smaller than slot header",
                channel_id,
                channel.size
            );
            Error::PayloadTooLarge {
                payload_len: data.len(),
                capacity: 0,
            }
        })?;

    if data.len() > capacity {
        consortium_core::log::trace!(
            "send: payload {} exceeds channel {} capacity {}",
            data.len(),
            channel_id,
            capacity
        );
        return Err(Error::PayloadTooLarge {
            payload_len: data.len(),
            capacity,
        });
    }

    Ok(Acquire::Ready {
        slot: slot_addr,
        channel_id,
    })
}

/// One non-waiting send: claim a slot, write it, ring.
///
/// Every TX slot still holding an untaken message is [`TryError::WouldBlock`]: depth
/// is one frame per direction, so the peer is reported rather than queued behind.
// TLA: Memory.Send
fn try_send_bytes<S: Side, D: Doorbell, R: Region>(
    link: &Link<D, R>,
    tx: &TxState,
    data: &[u8],
) -> Result<(), TryError<Error<D>>> {
    let slot_base = match acquire_tx_slot::<S, D, R>(link, data)? {
        Acquire::Ready { slot, channel_id } => {
            consortium_core::log::trace!(
                "send: writing {} bytes to channel {}, slot_base = {:#x}",
                data.len(),
                channel_id,
                slot as usize
            );
            slot
        }
        Acquire::Full { .. } => return Err(TryError::WouldBlock),
    };

    // SAFETY: `slot_base` points to a valid, capacity-checked slot.
    unsafe { slot::write(slot_base, data, false) };

    link.region.flush();
    link.doorbell.notify_peer(tx.ch).map_err(Error::Doorbell)?;
    Ok(())
}

/// Fire-and-forget send: [`try_send_bytes`], with an occupied slot reported as
/// [`Error::NoChannel`] — the `SendTransport` contract has no "would block".
fn send_bytes<S: Side, D: Doorbell, R: Region>(
    link: &Link<D, R>,
    tx: &TxState,
    data: &[u8],
) -> Result<(), Error<D>> {
    try_send_bytes::<S, D, R>(link, tx, data).map_err(|error| match error {
        TryError::WouldBlock => Error::NoChannel,
        TryError::Fail(error) => error,
    })
}

/// One non-waiting receive: a single [`scan_once`] pass.
///
/// A slot caught mid-update ([`Scan::Retry`]) is also [`TryError::WouldBlock`]: the
/// caller is to try again, which is all a retry asks for.
fn try_recv_bytes<S: Side, D: Doorbell, R: Region>(
    link: &Link<D, R>,
    rx: &RxState,
    buf: &mut [u8],
) -> Result<usize, TryError<Error<D>>> {
    match scan_once::<S, D, R>(link, rx, buf) {
        Scan::Delivered(n) => Ok(n),
        Scan::Failed(error) => Err(TryError::Fail(error)),
        Scan::Retry | Scan::Empty => Err(TryError::WouldBlock),
    }
}

/// Outcome of one pass over the channel table.
enum Scan<D: Doorbell> {
    /// A readable slot was drained into the caller's buffer.
    Delivered(usize),
    /// Acknowledging a drained slot failed; the message is already delivered or
    /// discarded, but the sender can no longer be woken, so the error is surfaced.
    Failed(Error<D>),
    /// A slot advertised data but the read did not complete.  The caller must
    /// yield and scan again rather than park, so this path never waits on an
    /// unrelated doorbell edge.
    Retry,
    /// Nothing readable on this side's channels.
    Empty,
}

/// One pass over the channel table, delivering the first readable RX slot.
///
/// Always begins with a region invalidate, so each pass observes what the peer
/// published rather than a stale cache line.
// TLA: Memory.Receive Memory.AckReceiver
fn scan_once<S: Side, D: Doorbell, R: Region>(
    link: &Link<D, R>,
    rx: &RxState,
    buf: &mut [u8],
) -> Scan<D> {
    let region = &link.region;
    let base = link.base;

    region.invalidate();
    if link.restarted() {
        return Scan::Failed(Error::PeerRestarted);
    }

    // Fast path: the channel named by the updated-id field.
    // SAFETY: the `Link` invariant covers the descriptor header.
    let mut channel_id = unsafe { rv_u8(base, RX_UPDATED_ID_OFFSET) };
    // SAFETY: same `base` validity guarantee.
    let channel_num = unsafe { rv_u8(base, NUM_CHANNELS_OFFSET) };

    let readable = |chan: u8| -> Option<ChannelLayout> {
        // SAFETY: callers pass `chan < channel_num`, within the channel table.
        let layout = unsafe { read_channel(base, chan as usize) };
        // SAFETY: slot pointer is within the region.
        let slot_addr = unsafe { layout.slot_addr(base) };
        // SAFETY: `slot_addr` points to a valid slot.
        let consumed = unsafe { slot::is_consumed(slot_addr) };
        (layout.direction.is_rx::<S>() && !consumed).then_some(layout)
    };

    let mut channel = if channel_id < channel_num {
        readable(channel_id)
    } else {
        None
    };

    // Fallback: scan all channels.
    if channel.is_none()
        && let Some((chan, layout)) =
            (0..channel_num).find_map(|chan| readable(chan).map(|layout| (chan, layout)))
    {
        channel_id = chan;
        channel = Some(layout);
    }

    consortium_core::log::trace!(
        "recv: channel_id = {}, channel_num = {}, channel = {:?}",
        channel_id,
        channel_num,
        channel
    );

    let Some(channel) = channel else {
        return Scan::Empty;
    };

    // SAFETY: slot pointer is within the region.
    let slot_base = unsafe { channel.slot_addr(base) };

    consortium_core::log::trace!(
        "recv: delivering channel_id = {}, slot_base = {:#x}",
        channel_id,
        slot_base as usize
    );

    // SAFETY: `slot_base` is a valid slot; `buf` is exclusively owned by the caller.
    let outcome = unsafe { slot::read_channel_slot(slot_base, channel.size as usize, buf, region) };

    // Acknowledge before reporting.  `try_read` has already flushed the consumed (or
    // integrity-error) flag, so the peer can observe the state change the moment the line
    // fires.  The corrupt path rings too: the sender is parked on this edge and a message
    // that failed its CRC still frees the slot, so staying silent would strand it.
    if let slot::ReadOutcome::Delivered {
        ack_requested: true,
        ..
    }
    | slot::ReadOutcome::Corrupt {
        ack_requested: true,
    } = outcome
        && let Some(ch_ack) = rx.ch_ack_tx
    {
        consortium_core::log::trace!(
            "recv: acknowledging channel_id = {} on {:?}",
            channel_id,
            ch_ack
        );
        // The sender can observe CONSUMED before polling its ack line.
        // An older pending IPCC notification still prompts a slot recheck.
        if let Err(error) = link.doorbell.notify_peer(ch_ack) {
            return Scan::Failed(Error::Doorbell(error));
        }
    }

    if let slot::ReadOutcome::Delivered { len, .. } = outcome {
        consortium_core::log::trace!(
            "recv: read {} bytes from channel_id = {}, slot_base = {:#x}",
            len,
            channel_id,
            slot_base as usize
        );
        return Scan::Delivered(len);
    }

    consortium_core::log::trace!(
        "recv: slot_base = {:#x} was readable but read failed; invalidating region and retrying",
        slot_base as usize
    );

    // Flushes for integrity-error flags happen inside `try_read`; invalidate so
    // the retry pass does not re-read the same stale line.
    region.invalidate();
    Scan::Retry
}

/// Wait on `ch` until `check` reports [`Readiness::Ready`].
///
/// The protocol — check, arm, re-check, park — is
/// [`consortium_core::wait::park_until`]'s, shared with every other doorbell-driven
/// transport; this only fixes the context to the [`Link`]. It takes `&mut Link`
/// rather than `&Link` so the returned future is `Send` whenever the link is: a
/// `Link` holds a raw pointer and is not `Sync`. For the same reason `check` is
/// handed the link on each pass instead of closing over its region or base pointer.
async fn park_until<D: Doorbell, R: Region, T>(
    link: &mut Link<D, R>,
    ch: Chan,
    check: impl FnMut(&Link<D, R>) -> Result<Readiness<T>, Error<D>>,
) -> Result<T, Error<D>> {
    wait::park_until(link, |link| &link.doorbell, ch, Error::Doorbell, check).await
}

/// Receive one message, parking on the doorbell until a slot is readable.
async fn recv_bytes<S: Side, D: Doorbell, R: Region>(
    link: &mut Link<D, R>,
    rx: &RxState,
    buf: &mut [u8],
) -> Result<usize, Error<D>> {
    consortium_core::log::trace!("recv: waiting for doorbell on channel {:?}", rx.ch);
    park_until(link, rx.ch, |link| {
        Ok(match scan_once::<S, D, R>(link, rx, &mut *buf) {
            Scan::Delivered(n) => Readiness::Ready(n),
            Scan::Failed(error) => return Err(error),
            Scan::Retry => Readiness::Yield,
            Scan::Empty => Readiness::Park,
        })
    })
    .await
}

/// Resolve a TX channel index to its slot pointer.
///
/// # Safety
/// `channel_id` must index the channel table of the descriptor at `base`.
unsafe fn slot_of(base: *mut u8, channel_id: u8) -> *mut u8 {
    // SAFETY: forwarded to the caller's channel-table guarantee.
    let channel = unsafe { read_channel(base, channel_id as usize) };
    // SAFETY: `channel` was read from that table, so its slot lies within the region.
    unsafe { channel.slot_addr(base) }
}

/// Send `data` and resolve only once the peer has drained it.
///
/// Only the channel *index* survives between phases and the slot pointer is
/// re-derived from it, for the `Send` reason [`park_until`] gives.
// TLA: Memory.AckSender
async fn send_acked_bytes<S: Side, D: Doorbell, R: Region>(
    link: &mut Link<D, R>,
    tx: &TxState,
    data: &[u8],
) -> Result<(), Error<D>> {
    // Fail fast rather than park on a line nobody rings.  Both halves of the check matter:
    // this side may have no ack lines wired at all, and the handshake may have agreed that
    // the peer does not acknowledge on these channels.
    let (Some(ch_ack_rx), true) = (tx.ch_ack_rx, tx.ack_capable) else {
        consortium_core::log::trace!("send_acked: acknowledgement not wired for this channel");
        return Err(Error::AckNotEnabled);
    };

    // Claim a slot.  Parking here is only sound while every message occupying this side's
    // TX channels asked to be acknowledged; an ordinary `send` frees its slot silently, so
    // with one of those in flight there is no edge to wait for and this reports
    // `NoChannel` just as `send` would, leaving the retry to the caller.
    let channel_id = park_until(link, ch_ack_rx, |link| {
        match acquire_tx_slot::<S, D, R>(link, data)? {
            Acquire::Ready { channel_id, .. } => Ok(Readiness::Ready(channel_id)),
            Acquire::Full { all_acked: true } => Ok(Readiness::Park),
            Acquire::Full { all_acked: false } => Err(Error::NoChannel),
        }
    })
    .await?;

    // SAFETY: `channel_id` came from `acquire_tx_slot`, which read it from this same
    // descriptor's channel table.
    let slot_base = unsafe { slot_of(link.base, channel_id) };
    // SAFETY: `acquire_tx_slot` capacity-checked that slot against `data`.
    unsafe { slot::write(slot_base, data, true) };
    link.region.flush();
    link.doorbell.notify_peer(tx.ch).map_err(Error::Doorbell)?;

    consortium_core::log::trace!(
        "send_acked: published {} bytes on channel {}, awaiting acknowledgement on {:?}",
        data.len(),
        channel_id,
        ch_ack_rx
    );

    // Wait for that slot to change state.  `is_consumed` would also accept an integrity
    // error, so the two are distinguished here: a corrupt delivery frees the slot but is
    // not a successful send.
    park_until(link, ch_ack_rx, |link| {
        link.region.invalidate();
        if link.restarted() {
            return Err(Error::PeerRestarted);
        }
        // SAFETY: same descriptor and channel index as the write above.
        let slot_base = unsafe { slot_of(link.base, channel_id) };
        // SAFETY: `slot_base` addresses a valid slot in this region.
        let flags = unsafe { slot::flags(slot_base) };
        if flags & slot::FLAG_INTEGRITY_ERROR != 0 {
            return Err(Error::PeerIntegrityError);
        }
        Ok(if flags & slot::FLAG_CONSUMED != 0 {
            Readiness::Ready(())
        } else {
            Readiness::Park
        })
    })
    .await
}

/// A full-duplex shared-memory transport: both directions over one window.
///
/// It holds exactly what its two [`split`](Self::split) halves hold — the
/// doorbell, region and base pointer, plus each direction's state — so sending
/// and receiving run the same code whether or not the transport has been split.
pub struct SharedMemoryTransport<S: Side, D: Doorbell, R: RegionSharedMemoryTransportable> {
    link: Link<D, R>,
    tx: TxState,
    rx: RxState,
    /// Which core's perspective resolves the absolute channel directions.
    _side: PhantomData<S>,
}

impl<S: Side, D: Doorbell, R: RegionSharedMemoryTransportable> SharedMemoryTransport<S, D, R> {
    /// Reunite halves from the same mapped window and connection.
    pub fn unsplit(
        tx: SharedMemoryTransportTx<S, D, R>,
        rx: SharedMemoryTransportRx<S, D, R>,
    ) -> Result<Self, Error<D>> {
        if tx.link.base != rx.link.base || tx.link.sessions != rx.link.sessions {
            return Err(Error::MismatchedHalves);
        }
        Ok(Self {
            link: tx.link,
            tx: tx.tx,
            rx: rx.rx,
            _side: PhantomData,
        })
    }

    /// Construct a `SharedMemoryTransport` for an explicit [`Side`] `S`.
    ///
    /// Channel directions in the descriptor are absolute
    /// (`PrimaryToSecondary` / `SecondaryToPrimary`); the side `S` selects which
    /// core's view interprets them as TX vs RX.
    ///
    /// The descriptor lives at offset 0 of `region`, so the region's own pointer is
    /// the transport's base: there is no second address to keep in step with it.
    ///
    /// # Safety
    ///
    /// `region` must describe this channel's shared window: valid for reads and
    /// writes for its whole length for as long as the transport (or either half)
    /// lives, and touched by nothing but this transport and its peer through the
    /// descriptor/slot protocol.
    pub unsafe fn new(ch_tx: Chan, ch_rx: Chan, doorbell: D, region: R) -> Self {
        // SAFETY: the caller vouches for the region; the pointer is only used through
        // the descriptor/slot accessors, within its length.
        let base = unsafe { region.as_ptr() };
        Self {
            link: Link {
                doorbell,
                region,
                base,
                sessions: None,
            },
            tx: TxState {
                ch: ch_tx,
                ch_ack_rx: None,
                mtu: 0,
                ack_capable: false,
            },
            rx: RxState {
                ch: ch_rx,
                ch_ack_tx: None,
                mtu: 0,
            },
            _side: PhantomData,
        }
    }

    /// Construct a transport with acknowledgement doorbell lines wired.
    ///
    /// `ch_ack_tx` is rung by this side after it drains a message that asked to be
    /// confirmed; `ch_ack_rx` is what [`send_acked`] parks on. They must be distinct from
    /// each other and from `ch_tx`/`ch_rx`, because each line carries exactly one waiter —
    /// this is the whole reason acknowledgement gets its own pair rather than reusing the
    /// data lines.
    ///
    /// Both ends must be built this way. The capability is published in the descriptor and
    /// [`Connect::connect`] rejects a disagreement, so a half-configured pair fails during
    /// bring-up rather than hanging on the first acknowledged send.
    ///
    /// # Safety
    ///
    /// Same invariants as [`new`](SharedMemoryTransport::new).
    ///
    /// [`send_acked`]: consortium_core::ipc::AckSendTransport::send_acked
    pub unsafe fn new_acked(
        ch_tx: Chan,
        ch_rx: Chan,
        ch_ack_tx: Chan,
        ch_ack_rx: Chan,
        doorbell: D,
        region: R,
    ) -> Self {
        // SAFETY: forwarded to the caller.
        let mut this = unsafe { Self::new(ch_tx, ch_rx, doorbell, region) };
        this.tx.ch_ack_rx = Some(ch_ack_rx);
        this.rx.ch_ack_tx = Some(ch_ack_tx);
        this
    }

    /// Descriptor base pointer (offset 0x00 of the shared region).
    pub fn base(&self) -> *mut u8 {
        self.link.base
    }

    /// The doorbell this transport rings and waits on.
    pub fn doorbell(&self) -> &D {
        &self.link.doorbell
    }

    /// This side's transmit and receive channel ids, in `(tx, rx)` order.
    pub fn channels(&self) -> (Chan, Chan) {
        (self.tx.ch, self.rx.ch)
    }

    /// Record this side's per-direction slot capacities as the transport MTU.
    ///
    /// Called at the end of the [`Connect`] handshake, which is the first moment
    /// the channel table is known to be published and validated; before that
    /// [`max_send_size`](SendTransport::max_send_size) reports `0`.
    ///
    /// The reported size is the smallest usable payload across this side's
    /// channels in that direction (`size - SLOT_HEADER`) — exactly the bound
    /// `send` enforces, so a caller that respects `max_send_size` cannot be
    /// rejected for length. Note this is deliberately *not* the descriptor's
    /// negotiated transfer-size field: the secondary may raise that field above
    /// what the published slots can actually hold.
    fn record_slot_capacities(&mut self) {
        // The peer wrote to the descriptor before signalling; drop stale lines
        // first (a no-op on coherent regions).
        self.link.region.invalidate();
        let base = self.link.base;

        // SAFETY: the `Link` invariant covers the descriptor header, and the
        // handshake has completed, so the channel table is published.
        let num_channels = unsafe { rv_u8(base, NUM_CHANNELS_OFFSET) };

        let (mut tx, mut rx): (Option<u32>, Option<u32>) = (None, None);
        // A channel this side cannot acknowledge on disables the capability for the whole
        // direction: `send_acked` picks whichever TX slot is free, so it must be able to
        // count on an acknowledgement from any of them.
        let mut tx_ack = None;
        for chan in 0..num_channels {
            // SAFETY: `chan` is within the published channel table range.
            let channel = unsafe { read_channel(base, chan as usize) };
            let capacity = channel.size.saturating_sub(slot::SLOT_HEADER as u32);
            if channel.direction.is_tx::<S>() {
                tx = Some(tx.map_or(capacity, |c: u32| c.min(capacity)));
                tx_ack = Some(tx_ack.unwrap_or(true) && channel.ack_capable());
            } else if channel.direction.is_rx::<S>() {
                rx = Some(rx.map_or(capacity, |c: u32| c.min(capacity)));
            }
        }

        self.tx.mtu = tx.unwrap_or(0);
        self.rx.mtu = rx.unwrap_or(0);
        self.tx.ack_capable = tx_ack.unwrap_or(false) && self.tx.ch_ack_rx.is_some();
        consortium_core::log::trace!(
            "connect: slot capacities tx {} rx {}, tx ack {}",
            self.tx.mtu,
            self.rx.mtu,
            self.tx.ack_capable
        );
    }
}

/// Splitting into a `(send, recv)` half-pair.
///
/// A single `SharedMemoryTransport` cannot be held by a [`Sender`] and a [`Receiver`] at once
/// because both would need `&mut` access.  `split` solves this by producing two
/// independent owned halves:
///
/// - [`SharedMemoryTransportTx`] implements [`SendTransport`] — pass it to
///   [`Sender`].
/// - [`SharedMemoryTransportRx`] implements [`RecvTransport`] — pass it to
///   [`Receiver`].
///
/// Both halves alias the same shared memory region; the same aliasing invariants
/// as [`SharedMemoryTransport::new`] apply.  The doorbell and region are cloned for the Rx
/// half; the originals move into the Tx half.
///
/// [`Sender`]: consortium_core::ipc::Sender
/// [`Receiver`]: consortium_core::ipc::Receiver
/// [`SendTransport`]: consortium_core::ipc::SendTransport
/// [`RecvTransport`]: consortium_core::ipc::RecvTransport
impl<S: Side, D: Doorbell + Clone, R: RegionSharedMemoryTransportable + Clone> Split
    for SharedMemoryTransport<S, D, R>
{
    type Tx = SharedMemoryTransportTx<S, D, R>;
    type Rx = SharedMemoryTransportRx<S, D, R>;

    fn split(self) -> (Self::Tx, Self::Rx) {
        let rx_link = self.link.clone();
        (
            SharedMemoryTransportTx {
                link: self.link,
                tx: self.tx,
                _side: PhantomData,
            },
            SharedMemoryTransportRx {
                link: rx_link,
                rx: self.rx,
                _side: PhantomData,
            },
        )
    }
}

/// Send-only half produced by [`SharedMemoryTransport::split`].
pub struct SharedMemoryTransportTx<S: Side, D: Doorbell, R: RegionSharedMemoryTransportable> {
    link: Link<D, R>,
    tx: TxState,
    _side: PhantomData<S>,
}

/// Receive-only half produced by [`SharedMemoryTransport::split`].
pub struct SharedMemoryTransportRx<S: Side, D: Doorbell, R: RegionSharedMemoryTransportable> {
    link: Link<D, R>,
    rx: RxState,
    _side: PhantomData<S>,
}

impl<S: Side, D: Doorbell, R: RegionSharedMemoryTransportable> TransportError
    for SharedMemoryTransport<S, D, R>
{
    type Error = Error<D>;
}

impl<S: Side, D: Doorbell, R: RegionSharedMemoryTransportable> TransportError
    for SharedMemoryTransportTx<S, D, R>
{
    type Error = Error<D>;
}

impl<S: Side, D: Doorbell, R: RegionSharedMemoryTransportable> TransportError
    for SharedMemoryTransportRx<S, D, R>
{
    type Error = Error<D>;
}

// The send completes eagerly inside `send()`, so the returned future is simply
// `Ready` with the result; it still captures the `&mut self` borrow.
impl<S: Side, D: Doorbell + Send, R: RegionSharedMemoryTransportable + Send> SendTransport
    for SharedMemoryTransport<S, D, R>
{
    fn send(&mut self, data: &[u8]) -> impl Future<Output = Result<(), Self::Error>> + MaybeSend {
        core::future::ready(send_bytes::<S, D, R>(&self.link, &self.tx, data))
    }

    fn max_send_size(&self) -> usize {
        self.tx.mtu as usize
    }
}

impl<S: Side, D: Doorbell + Send, R: RegionSharedMemoryTransportable + Send> SendTransport
    for SharedMemoryTransportTx<S, D, R>
{
    fn send(&mut self, data: &[u8]) -> impl Future<Output = Result<(), Self::Error>> + MaybeSend {
        core::future::ready(send_bytes::<S, D, R>(&self.link, &self.tx, data))
    }

    fn max_send_size(&self) -> usize {
        self.tx.mtu as usize
    }
}

impl<S: Side, D: Doorbell + Send, R: RegionSharedMemoryTransportable + Send> RecvTransport
    for SharedMemoryTransport<S, D, R>
{
    fn recv(
        &mut self,
        buf: &mut [u8],
    ) -> impl Future<Output = Result<usize, Self::Error>> + MaybeSend {
        recv_bytes::<S, D, R>(&mut self.link, &self.rx, buf)
    }

    fn max_recv_size(&self) -> usize {
        self.rx.mtu as usize
    }
}

impl<S: Side, D: Doorbell + Send, R: RegionSharedMemoryTransportable + Send> RecvTransport
    for SharedMemoryTransportRx<S, D, R>
{
    fn recv(
        &mut self,
        buf: &mut [u8],
    ) -> impl Future<Output = Result<usize, Self::Error>> + MaybeSend {
        recv_bytes::<S, D, R>(&mut self.link, &self.rx, buf)
    }

    fn max_recv_size(&self) -> usize {
        self.rx.mtu as usize
    }
}

impl<S: Side, D: Doorbell + Send, R: RegionSharedMemoryTransportable + Send> AckSendTransport
    for SharedMemoryTransport<S, D, R>
{
    fn send_acked(
        &mut self,
        data: &[u8],
    ) -> impl Future<Output = Result<(), Self::Error>> + MaybeSend {
        send_acked_bytes::<S, D, R>(&mut self.link, &self.tx, data)
    }
}

impl<S: Side, D: Doorbell + Send, R: RegionSharedMemoryTransportable + Send> AckSendTransport
    for SharedMemoryTransportTx<S, D, R>
{
    fn send_acked(
        &mut self,
        data: &[u8],
    ) -> impl Future<Output = Result<(), Self::Error>> + MaybeSend {
        send_acked_bytes::<S, D, R>(&mut self.link, &self.tx, data)
    }
}

// The non-waiting pair. No `Send` bounds: nothing here is held across an `await`.

impl<S: Side, D: Doorbell, R: RegionSharedMemoryTransportable> TrySendTransport
    for SharedMemoryTransport<S, D, R>
{
    fn try_send(&mut self, frame: &[u8]) -> Result<(), TryError<Self::Error>> {
        try_send_bytes::<S, D, R>(&self.link, &self.tx, frame)
    }

    fn max_send_size(&self) -> usize {
        self.tx.mtu as usize
    }
}

impl<S: Side, D: Doorbell, R: RegionSharedMemoryTransportable> TrySendTransport
    for SharedMemoryTransportTx<S, D, R>
{
    fn try_send(&mut self, frame: &[u8]) -> Result<(), TryError<Self::Error>> {
        try_send_bytes::<S, D, R>(&self.link, &self.tx, frame)
    }

    fn max_send_size(&self) -> usize {
        self.tx.mtu as usize
    }
}

impl<S: Side, D: Doorbell, R: RegionSharedMemoryTransportable> TryRecvTransport
    for SharedMemoryTransport<S, D, R>
{
    fn try_recv(&mut self, buf: &mut [u8]) -> Result<usize, TryError<Self::Error>> {
        try_recv_bytes::<S, D, R>(&self.link, &self.rx, buf)
    }

    fn max_recv_size(&self) -> usize {
        self.rx.mtu as usize
    }
}

impl<S: Side, D: Doorbell, R: RegionSharedMemoryTransportable> TryRecvTransport
    for SharedMemoryTransportRx<S, D, R>
{
    fn try_recv(&mut self, buf: &mut [u8]) -> Result<usize, TryError<Self::Error>> {
        try_recv_bytes::<S, D, R>(&self.link, &self.rx, buf)
    }

    fn max_recv_size(&self) -> usize {
        self.rx.mtu as usize
    }
}

/// A handshake word can be ready before `park_until` polls its wait. Give a
/// latched notification one chance to clear before handing the line to the
/// next phase. Never wait for an edge: it may already have been consumed or
/// coalesced. A concurrent first message remains visible in its slot and
/// receive always scans before parking.
async fn consume_pending<D: Doorbell>(doorbell: &mut D, ch: Chan) -> Result<(), Error<D>> {
    use core::task::Poll;

    let mut wait = core::pin::pin!(doorbell.wait(ch));
    core::future::poll_fn(|cx| {
        Poll::Ready(match wait.as_mut().poll(cx) {
            Poll::Ready(Err(error)) => Err(Error::Doorbell(error)),
            Poll::Ready(Ok(_)) | Poll::Pending => Ok(()),
        })
    })
    .await
}

/// The primary end of the descriptor handshake: publish the layout, ring, and
/// wait for the secondary's ack.
///
/// The transport owns the region, so it performs the cache maintenance the
/// handshake needs on a non-coherent [`CachedRegion`] and records the negotiated
/// MTU afterwards.
impl<D: Doorbell + Send, R: RegionSharedMemoryTransportable + Send> Connect
    for SharedMemoryTransport<Primary, D, R>
{
    type Params = DescriptorLayout;

    // TLA: Memory.PrimaryStep
    async fn connect(&mut self, params: DescriptorLayout) -> Result<(), Self::Error> {
        let link = &mut self.link;
        assert!(link.region.len() >= required_region_len(params.num_channels as usize, params.mtu));
        let p = link.nonce(PRIMARY);
        link.put(0, 0);
        link.region.flush();
        core::sync::atomic::fence(core::sync::atomic::Ordering::Release);
        let [primary, confirm, ack] = handshake::publication(p);
        link.store(primary);
        link.store(confirm);
        link.store(ack);
        for i in 0..params.num_channels as usize {
            let slot = slot_offset(i, params.mtu);
            for offset in (0..slot::SLOT_HEADER).step_by(4) {
                link.put(slot + offset, 0);
            }
        }
        // SAFETY: the size check covers the descriptor and every slot.
        unsafe { publish_descriptor(link.base, params) };
        link.region.flush();
        link.doorbell
            .notify_peer(self.tx.ch)
            .map_err(Error::Doorbell)?;
        let s = park_until(link, self.rx.ch, |link| {
            link.region.invalidate();
            let step = Probe::Ack.advance(link.word(ACK), p, 0);
            if step == Probe::Park {
                return Ok(Readiness::Park);
            }
            core::sync::atomic::fence(core::sync::atomic::Ordering::Acquire);
            let actual =
                u64::from(link.word(PEER_SCHEMA)) | (u64::from(link.word(PEER_SCHEMA + 4)) << 32);
            if actual != params.fingerprint {
                return Err(crate::DescriptorError::SchemaMismatch {
                    expected: params.fingerprint,
                    actual,
                }
                .into());
            }
            let s = link.word(SECONDARY);
            Ok(if step.advance(s, p, 0) == Probe::Ready {
                Readiness::Ready(s)
            } else {
                Readiness::Park
            })
        })
        .await?;
        consume_pending(&mut link.doorbell, self.rx.ch).await?;
        link.store(Store::Confirm(s));
        link.region.flush();
        link.doorbell
            .notify_peer(self.tx.ch)
            .map_err(Error::Doorbell)?;
        link.sessions = Some((p, s));
        self.record_slot_capacities();
        consortium_core::log::trace!("connect(primary): handshake complete");
        Ok(())
    }
}

/// The secondary end of the descriptor handshake: wait for the descriptor to be
/// published, validate it, and ack.
///
/// The counterpart to the [`Primary`] impl above — same trait, same call site,
/// opposite protocol role, selected by the transport's [`Side`] rather than by a
/// runtime branch in the caller.
impl<D: Doorbell + Send, R: RegionSharedMemoryTransportable + Send> Connect
    for SharedMemoryTransport<Secondary, D, R>
{
    type Params = DescriptorLayout;

    // TLA: Memory.SecondaryStep
    async fn connect(&mut self, params: DescriptorLayout) -> Result<(), Self::Error> {
        let link = &mut self.link;
        assert!(link.region.len() >= DESCRIPTOR_LENGTH);
        let s = link.nonce(SECONDARY);
        loop {
            let (p, result) = park_until(link, self.rx.ch, |link| {
                link.region.invalidate();
                let step = Probe::Magic.advance(u32::from(link.word(0) == MAGIC_WORD), 0, s);
                if step == Probe::Park {
                    return Ok(Readiness::Park);
                }
                core::sync::atomic::fence(core::sync::atomic::Ordering::Acquire);
                let p = link.word(PRIMARY);
                let step = step.advance(p, p, s);
                // SAFETY: the mapping covers the full descriptor. A concurrent
                // publication invalidates both success and validation errors.
                let result = unsafe { accept_descriptor(link.base, params) };
                core::sync::atomic::fence(core::sync::atomic::Ordering::Acquire);
                link.region.invalidate();
                let step = step.advance(u32::from(link.word(0) == MAGIC_WORD), p, s);
                if step == Probe::Retry || step.advance(link.word(PRIMARY), p, s) == Probe::Retry {
                    return Ok(Readiness::Yield);
                }
                match result {
                    Err(error)
                        if !matches!(error, crate::DescriptorError::SchemaMismatch { .. }) =>
                    {
                        Err(error.into())
                    }
                    Ok(_) if p == 0 => Ok(Readiness::Park),
                    result => Ok(Readiness::Ready((p, result))),
                }
            })
            .await?;
            consume_pending(&mut link.doorbell, self.rx.ch).await?;
            // Echo our identity even on a schema disagreement. This wakes a
            // waiting primary and lets a live primary notice a firmware reload.
            if let Ok(desc) = &result {
                // SAFETY: the descriptor was validated against this publication.
                unsafe { commit_descriptor(link.base, desc) };
            }
            let [secondary, low, high, ack] = handshake::echo(p, s, params.fingerprint);
            link.store(secondary);
            link.store(low);
            link.store(high);
            link.store(ack);
            link.region.flush();
            link.doorbell
                .notify_peer(self.tx.ch)
                .map_err(Error::Doorbell)?;
            result?;
            let confirmed = park_until(link, self.rx.ch, |link| {
                link.region.invalidate();
                let step = Probe::CheckPrimary.advance(link.word(PRIMARY), p, s);
                if step == Probe::Retry {
                    return Ok(Readiness::Ready(false));
                }
                // SAFETY: the header is within the mapping checked above.
                let published = unsafe { descriptor_published(link.base) };
                let step = step.advance(published.into(), p, s);
                if step == Probe::Retry {
                    return Ok(Readiness::Ready(false));
                }
                let step = step.advance(link.word(SECONDARY), p, s);
                if step == Probe::Retry {
                    return Ok(Readiness::Ready(false));
                }
                let step = step.advance(link.word(ACK), p, s);
                if step == Probe::Retry {
                    return Ok(Readiness::Ready(false));
                }
                Ok(if step.advance(link.word(CONFIRM), p, s) == Probe::Ready {
                    Readiness::Ready(true)
                } else {
                    Readiness::Park
                })
            })
            .await?;
            if confirmed {
                consume_pending(&mut link.doorbell, self.rx.ch).await?;
                link.sessions = Some((p, s));
                break;
            }
        }
        self.record_slot_capacities();
        Ok(())
    }
}
