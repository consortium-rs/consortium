// Copyright 2026 Ethan Wu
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

//! Remoteproc resource-table layout.
//!
//! The `.resource_table` structures a Linux host parses when booting this
//! coprocessor, declared by hand with the field order and packing of the
//! kernel's remoteproc ABI (`include/linux/remoteproc.h`; the same layout ships
//! as TI/Google's BSD-3-Clause `rsc_table.h`). Sizes are asserted at compile time
//! below, so a layout drift fails the build rather than the boot.
//!
//! The kernel's `resource_table` and `fw_rsc_vdev` end in flexible array members
//! (`offset[]`, `vring[]`), which cannot be statically initialized, so they are
//! declared here without them. To *emit* a table, declare a concrete struct whose
//! header is followed by a fixed `offset[N]` and the entries laid out inline —
//! see [`SharedResourceTable`] below. Each entry is a `fw_rsc_hdr` (a single
//! `type` word) immediately followed by its payload, and `offset[i]` points at
//! that word.

/// `struct resource_table` without its trailing `offset[]`.
#[repr(C, packed)]
#[derive(Debug, Default, Clone, Copy)]
pub struct ResourceTable {
    /// Table format version; the kernel accepts 1.
    pub ver: u32,
    /// Number of entries in `offset[]`.
    pub num: u32,
    /// Must be zero.
    pub reserved: [u32; 2],
}

/// `struct fw_rsc_hdr` without its trailing `data[]`: the entry's type word.
#[repr(C, packed)]
#[derive(Debug, Default, Clone, Copy)]
pub struct FwRscHdr {
    /// One of the `RSC_*` resource types.
    pub r#type: u32,
}

/// `RSC_CARVEOUT`: request a physically contiguous memory region.
pub const RSC_CARVEOUT: u32 = 0;
/// `RSC_DEVMEM`: request an IOMMU mapping of a device memory region.
pub const RSC_DEVMEM: u32 = 1;
/// `RSC_TRACE`: announce a trace buffer the host exposes as `traceN`.
pub const RSC_TRACE: u32 = 2;
/// `RSC_VDEV`: declare a virtio device (rpmsg) and its vrings.
pub const RSC_VDEV: u32 = 3;
/// First vendor-specific resource type.
pub const RSC_VENDOR_START: u32 = 128;
/// One past the last vendor-specific resource type.
pub const RSC_VENDOR_END: u32 = 512;

/// "Any address": asks the host to allocate the region (`FW_RSC_ADDR_ANY`, `-1`).
pub const FW_RSC_ADDR_ANY: u32 = u32::MAX;

/// `struct fw_rsc_carveout`.
#[repr(C, packed)]
#[derive(Debug, Default, Clone, Copy)]
pub struct FwRscCarveout {
    /// Device address, or [`FW_RSC_ADDR_ANY`].
    pub da: u32,
    /// Physical address, filled in by the host.
    pub pa: u32,
    /// Length in bytes.
    pub len: u32,
    /// IOMMU protection flags.
    pub flags: u32,
    /// Must be zero.
    pub reserved: u32,
    /// NUL-padded name.
    pub name: [u8; 32],
}

/// `struct fw_rsc_devmem`.
#[repr(C, packed)]
#[derive(Debug, Default, Clone, Copy)]
pub struct FwRscDevmem {
    /// Device address.
    pub da: u32,
    /// Physical address.
    pub pa: u32,
    /// Length in bytes.
    pub len: u32,
    /// IOMMU protection flags.
    pub flags: u32,
    /// Must be zero.
    pub reserved: u32,
    /// NUL-padded name.
    pub name: [u8; 32],
}

/// `struct fw_rsc_trace`.
#[repr(C, packed)]
#[derive(Debug, Default, Clone, Copy)]
pub struct FwRscTrace {
    /// Device address of the trace buffer.
    pub da: u32,
    /// Length in bytes.
    pub len: u32,
    /// Must be zero.
    pub reserved: u32,
    /// NUL-padded name.
    pub name: [u8; 32],
}

/// `struct fw_rsc_vdev_vring`.
#[repr(C, packed)]
#[derive(Debug, Default, Clone, Copy)]
pub struct FwRscVdevVring {
    /// Device address, or [`FW_RSC_ADDR_ANY`].
    pub da: u32,
    /// Alignment between the consumer and producer parts.
    pub align: u32,
    /// Number of buffers; a power of two.
    pub num: u32,
    /// Notification id, unique per vring.
    pub notifyid: u32,
    /// Physical address, filled in by the host.
    pub pa: u32,
}

/// `struct fw_rsc_vdev` without its trailing `vring[]`.
#[repr(C, packed)]
#[derive(Debug, Default, Clone, Copy)]
pub struct FwRscVdev {
    /// virtio device id (`VIRTIO_ID_RPMSG` is 7).
    pub id: u32,
    /// Notification id for this vdev.
    pub notifyid: u32,
    /// Device features offered.
    pub dfeatures: u32,
    /// Features the host acknowledged.
    pub gfeatures: u32,
    /// Length of the trailing config space.
    pub config_len: u32,
    /// virtio status byte, written by the host.
    pub status: u8,
    /// Number of vrings that follow.
    pub num_of_vrings: u8,
    /// Must be zero.
    pub reserved: [u8; 2],
}

// The kernel's sizes for the same structs (flexible arrays contribute nothing).
const _: () = {
    assert!(size_of::<ResourceTable>() == 16);
    assert!(size_of::<FwRscHdr>() == 4);
    assert!(size_of::<FwRscCarveout>() == 52);
    assert!(size_of::<FwRscDevmem>() == 52);
    assert!(size_of::<FwRscTrace>() == 44);
    assert!(size_of::<FwRscVdevVring>() == 20);
    assert!(size_of::<FwRscVdev>() == 24);
};

use core::mem::offset_of;

/// Number of resource entries described by [`SharedResourceTable`].
const NUM_RESOURCE_ENTRIES: usize = 2;

/// virtio device id for rpmsg (`VIRTIO_ID_RPMSG`, see `virtio_ids.h`).
const VIRTIO_ID_RPMSG: u32 = 7;
/// rpmsg feature bitmap advertised to the host (`VIRTIO_RPMSG_F_NS`).
const RPMSG_FEATURES: u32 = 1;
/// Number of vrings in the vdev entry (one TX, one RX).
const VRING_COUNT: u8 = 2;
/// Buffers per vring; must be a power of two.
const VRING_NUM_BUFFS: u32 = 16;
/// Vring alignment negotiated with the host.
const VRING_ALIGN: u32 = 16;

/// A concrete resource table: an rpmsg vdev with two vrings plus a trace
/// buffer. This mirrors the STM32Cube `struct shared_resource_table`; adjust the
/// entry set and addresses for your platform.
///
/// `#[repr(C, packed)]` matches the on-wire, byte-packed ELF-section layout the
/// host parses. Do not take references to individual fields (they are
/// unaligned); read/write whole values instead.
#[repr(C, packed)]
pub struct SharedResourceTable {
    // --- struct resource_table header ---
    ver: u32,
    num: u32,
    reserved: [u32; 2],
    offset: [u32; NUM_RESOURCE_ENTRIES],

    // --- entry 0: rpmsg vdev (fw_rsc_hdr.type + fw_rsc_vdev payload) ---
    vdev_type: u32,
    vdev: FwRscVdev,
    // The two vrings belong to `vdev` (its flexible `vring[]`); laying them out
    // as adjacent fields reproduces that trailing array in memory.
    vring0: FwRscVdevVring,
    vring1: FwRscVdevVring,

    // --- entry 1: trace buffer (fw_rsc_hdr.type + fw_rsc_trace payload) ---
    trace_type: u32,
    trace: FwRscTrace,
}

/// Builds a fixed-size `name[32]` field from a byte string, zero-padded/truncated.
const fn rsc_name(s: &[u8]) -> [u8; 32] {
    let mut name = [0u8; 32];
    let mut i = 0;
    while i < s.len() && i < 31 {
        name[i] = s[i];
        i += 1;
    }
    name
}

impl SharedResourceTable {
    /// Constructs the table.
    ///
    /// * `trace_da` / `trace_len` — device address and size of the trace ring the
    ///   coprocessor writes logs into (exposed by the host as `trace0`).
    ///
    /// The vring device addresses are left as [`FW_RSC_ADDR_ANY`], asking the
    /// host to allocate them; set concrete `da`/`pa` values if your carveout is
    /// fixed.
    pub const fn new(trace_da: u32, trace_len: u32) -> Self {
        Self {
            ver: 1,
            num: NUM_RESOURCE_ENTRIES as u32,
            reserved: [0, 0],
            offset: [
                offset_of!(SharedResourceTable, vdev_type) as u32,
                offset_of!(SharedResourceTable, trace_type) as u32,
            ],

            vdev_type: RSC_VDEV,
            vdev: FwRscVdev {
                id: VIRTIO_ID_RPMSG,
                notifyid: 0,
                dfeatures: RPMSG_FEATURES,
                gfeatures: 0,
                config_len: 0,
                status: 0,
                num_of_vrings: VRING_COUNT,
                reserved: [0, 0],
            },
            vring0: FwRscVdevVring {
                da: FW_RSC_ADDR_ANY,
                align: VRING_ALIGN,
                num: VRING_NUM_BUFFS,
                notifyid: 0,
                pa: 0,
            },
            vring1: FwRscVdevVring {
                da: FW_RSC_ADDR_ANY,
                align: VRING_ALIGN,
                num: VRING_NUM_BUFFS,
                notifyid: 1,
                pa: 0,
            },

            trace_type: RSC_TRACE,
            trace: FwRscTrace {
                da: trace_da,
                len: trace_len,
                reserved: 0,
                name: rsc_name(b"cm_log"),
            },
        }
    }
}

// SAFETY: the resource table is a plain POD layout read cross-core by the host;
// it holds no `Sync`-unsafe interior state. `#[repr(C, packed)]` fixes the ABI.
unsafe impl Sync for SharedResourceTable {}

/// The resource table linked into the `.resource_table` ELF section the host
/// reads when booting this firmware. Replace the trace address/size with the
/// buffer your firmware actually logs into.
///
/// The section is applied only on bare-metal targets (`target_os = "none"`),
/// which are the ELF firmware targets that remoteproc actually reads it from.
/// Host builds exist solely for `cargo clippy`/`cargo test`, and a bare
/// `.resource_table` is not a legal Mach-O section specifier (those need a
/// `__SEGMENT,__section` pair), so applying it unconditionally fails the macOS
/// host lint.
#[cfg_attr(target_os = "none", unsafe(link_section = ".resource_table"))]
#[used]
pub static RSC_TABLE: SharedResourceTable = SharedResourceTable::new(0x0000_0000, 0);
