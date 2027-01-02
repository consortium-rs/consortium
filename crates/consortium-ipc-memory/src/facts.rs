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

//! The CIPC window geometry: the host-buildable facts the toolchain reads.
//!
//! `consortium-cfg` sizes and validates every `[[ipc.channel]]` window from these
//! constants and `const fn`s, so the manifest's bounds and the transport's own layout
//! cannot drift apart. They are pure arithmetic: no region, no doorbell, no `unsafe`.
//! The architecture's rule R5 lets the toolchain depend on a layer crate for exactly
//! this kind of fact and nothing more; keep this module that way, and keep the
//! toolchain to it (`CLN-F2`).
//!
//! ```text
//! 0x000  descriptor (DESCRIPTOR_LENGTH bytes, header + channel table + sessions)
//! 0x100  slot 0     (SLOT_HEADER + mtu, padded to SLOT_ALIGNMENT)
//!        slot 1     ...
//! ```
//!
//! Everything here is also re-exported at the crate root.

/// Channel-table entries one descriptor can hold.
pub const CHANNEL_NUM_MAX: usize = 16;

/// Bytes of the descriptor, from its header through both schema fingerprints.
///
/// The first slot starts at the next [`SLOT_ALIGNMENT`] boundary, which is this offset.
pub const DESCRIPTOR_LENGTH: usize = 0x100;

/// Cache-line boundary used to isolate slots with different writers.
///
/// This is 64 bytes because it covers both the Cortex-M7's 32-byte data-cache
/// lines and the AArch64 maintenance granule used by `CachedRegion`.
pub const SLOT_ALIGNMENT: usize = 64;

/// Bytes of a slot's header (`len | flags | crc32`) before its payload.
pub const SLOT_HEADER: usize = 12;

const fn align_slot_boundary(value: usize) -> usize {
    let remainder = value % SLOT_ALIGNMENT;
    if remainder == 0 {
        value
    } else {
        value + (SLOT_ALIGNMENT - remainder)
    }
}

/// Number of bytes reserved for one slot, including cache-line padding.
pub const fn slot_stride(mtu: usize) -> usize {
    align_slot_boundary(SLOT_HEADER + mtu)
}

/// Byte offset of slot `index` in the shared-memory window.
///
/// Both the descriptor-to-slot boundary and every inter-slot boundary are
/// cache-line aligned. This prevents cleaning a dirty line for one direction
/// from writing back stale bytes belonging to the peer-owned direction.
pub const fn slot_offset(index: usize, mtu: usize) -> usize {
    assert!(index < CHANNEL_NUM_MAX, "channel index out of range");

    align_slot_boundary(DESCRIPTOR_LENGTH) + slot_stride(mtu) * index
}

/// Minimum shared-window length containing `num_channels` complete slots.
pub const fn required_region_len(num_channels: usize, mtu: usize) -> usize {
    assert!(num_channels > 0, "at least one channel is required");
    assert!(
        num_channels <= CHANNEL_NUM_MAX,
        "channel count out of range"
    );

    slot_offset(num_channels - 1, mtu) + SLOT_HEADER + mtu
}
