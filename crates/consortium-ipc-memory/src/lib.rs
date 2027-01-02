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

//! Bidirectional IPC over a shared memory window and a doorbell.
//!
//! Generated endpoints use [`Transceiver::connect`] or [`Endpoint`]. For manual
//! setup, size the mapping with [`required_region_len`], create a
//! [`SharedMemoryTransport`] and negotiate a [`DescriptorLayout`] before splitting.
//!
//! The primary publishes the descriptor and the secondary validates it. Each
//! direction owns a separate slot. Use [`SharedMemoryTransport::new_acked`]
//! when both peers have dedicated acknowledgement lines.
//!
//! [Consortium guide](https://book.csti.dev/content/reference/communication/index.html)

#[cfg(feature = "alloc")]
extern crate alloc;

mod descriptor;
mod endpoint;
mod error;
pub mod facts;
mod handshake;
#[path = "slot.rs"]
mod slot_internal;
mod transport;
pub(crate) mod utils;

pub use consortium_core::ipc::{Primary, Protocol, Secondary, Side, fingerprint};
#[doc(hidden)]
pub use consortium_core::{Chan, Connect, Split};
pub use descriptor::{
    CHANNEL_NUM_MAX, ChannelDirection, ChannelLayout, DESCRIPTOR_LENGTH, DescState, Descriptor,
    DescriptorLayout, FLAG_CHAN_ACK_CAPABLE, MAGIC, RX_UPDATED_ID_OFFSET, SLOT_ALIGNMENT, VERSION,
    channel_table_entry_offset, descriptor_complete, get_state, required_region_len, set_state,
    slot_offset, slot_stride,
};

pub use embassy_hal_internal::{Peri, PeripheralType};
pub use endpoint::{
    ConnectError, Connected, Endpoint, EndpointState, Instance, InstanceTransport, MemoryInstance,
    SealedInstance, SingletonGuard, Transceiver, install,
};
pub use error::{DescriptorError, Error};

/// Low-level slot layout operations over the DMA-coherent shared region.
///
/// A slot is one message buffer: a 12-byte header ([`SLOT_HEADER`](slot::SLOT_HEADER)) of
/// `len | flags | crc32`, followed by the payload.
///
/// The ordering rules are the protocol. [`write`](slot::write) lays down the payload, then
/// `len`, then `crc32`, and sets [`FLAG_VALID`](slot::FLAG_VALID) **last**; [`try_read`](slot::try_read) checks
/// `FLAG_VALID` **first** and sets [`FLAG_CONSUMED`](slot::FLAG_CONSUMED) only after it has copied and
/// verified the payload. A peer therefore observes either a complete frame or no
/// frame, never a partially written one. A CRC mismatch sets
/// [`FLAG_INTEGRITY_ERROR`](slot::FLAG_INTEGRITY_ERROR) and reports no message rather than surfacing corrupt
/// bytes.
///
/// [`FLAG_ACK_REQUESTED`](slot::FLAG_ACK_REQUESTED) rides in that same final store. It is the
/// sender's per-message request to be told when the slot drains, and [`try_read`](slot::try_read)
/// hands it back through [`ReadOutcome`](slot::ReadOutcome) — including on the integrity-error
/// path, because a sender parked on an acknowledgement must be woken whether or not its
/// message survived the CRC.
///
/// These functions are `unsafe` and take a raw slot pointer: they perform no bounds
/// checks and assume the caller resolved the slot from a validated channel-table
/// entry. Cache maintenance is *not* their job — the transport calls
/// [`Region::flush`](consortium_core::Region::flush) before ringing and
/// [`invalidate`](consortium_core::Region::invalidate) after waking.
/// Prefer [`SharedMemoryTransport`], which does all of that; this module is exposed
/// for tests and for tooling that inspects a live window.
pub mod slot {
    pub use super::slot_internal::{
        FLAG_ACK_REQUESTED, FLAG_CONSUMED, FLAG_INTEGRITY_ERROR, FLAG_VALID, ReadOutcome,
        SLOT_HEADER, ack_requested, flags, is_consumed, try_read, write,
    };
}

pub use transport::{
    RegionSharedMemoryTransportable, SharedMemoryTransport, SharedMemoryTransportRx,
    SharedMemoryTransportTx,
};
