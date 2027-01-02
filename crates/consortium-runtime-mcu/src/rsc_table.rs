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

use core::{
    cell::UnsafeCell,
    mem::offset_of,
    ptr::addr_of,
    sync::atomic::{Ordering, fence},
};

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

/// A firmware image without RPMsg keeps the original trace record only.
#[repr(C, align(4))]
pub struct TraceTable {
    header: ResourceTable,
    offset: u32,
    trace_type: u32,
    trace: FwRscTrace,
}

impl TraceTable {
    pub const fn new(trace_da: u32, trace_len: u32) -> Self {
        Self {
            header: ResourceTable {
                ver: 1,
                num: 1,
                reserved: [0; 2],
            },
            offset: offset_of!(Self, trace_type) as u32,
            trace_type: RSC_TRACE,
            trace: SharedResourceTable::new(trace_da, trace_len).trace,
        }
    }
}

/// A Linux-writable resource table. Map this section non-cacheable on firmware.
/// Never borrow the packed fields, even after the host sets DRIVER_OK.
#[repr(C, align(4))]
pub struct RpmsgTable(UnsafeCell<SharedResourceTable>);

// SAFETY: firmware only reads host-owned fields through aligned volatile loads.
// The cell has no public mutation API. Linux writes the layout before DRIVER_OK.
unsafe impl Sync for RpmsgTable {}

/// A snapshot taken after Linux has finished setting up both queues.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Driver {
    pub features: u32,
    /// Device addresses in firmware TX, firmware RX order.
    pub rings: [u32; 2],
}

impl RpmsgTable {
    pub const fn new(trace_da: u32, trace_len: u32) -> Self {
        Self(UnsafeCell::new(SharedResourceTable::new(
            trace_da, trace_len,
        )))
    }

    pub fn status(&self) -> u8 {
        // SAFETY: the cell lives for this borrow and status is byte-aligned.
        let status = unsafe { addr_of!((*self.0.get()).vdev.status) };
        // SAFETY: status is a host-written byte in this table.
        unsafe { status.read_volatile() }
    }

    /// Do not touch a ring until DRIVER_OK. A failed or resetting driver is
    /// not ready. The caller must still validate the addresses against its map.
    pub fn driver(&self) -> Option<Driver> {
        Driver::read(self.status(), || {
            let table = self.0.get();
            // SAFETY: all three words are in the aligned cell at the ABI offsets
            // asserted below. No references into the packed layout are formed.
            let features = unsafe { addr_of!((*table).vdev.gfeatures) };
            // SAFETY: the first descriptor address is word-aligned at offset 52.
            let tx = unsafe { addr_of!((*table).vring0.da) };
            // SAFETY: the second descriptor address is word-aligned at offset 72.
            let rx = unsafe { addr_of!((*table).vring1.da) };
            let word = |ptr: *const u32| {
                // SAFETY: only the three aligned host-owned words above are passed here.
                u32::from_le(unsafe { ptr.read_volatile() })
            };
            (word(features), [word(tx), word(rx)])
        })
    }
}

impl Driver {
    #[doc(hidden)]
    pub fn read(status: u8, snapshot: impl FnOnce() -> (u32, [u32; 2])) -> Option<Self> {
        const DRIVER_OK: u8 = 4;
        const NEEDS_RESET: u8 = 64;
        const FAILED: u8 = 128;
        if status & (DRIVER_OK | NEEDS_RESET | FAILED) != DRIVER_OK {
            return None;
        }
        fence(Ordering::Acquire);
        let (features, rings) = snapshot();
        if rings.contains(&FW_RSC_ADDR_ANY) || rings[0] == rings[1] {
            return None;
        }
        Some(Self { features, rings })
    }
}

/// The i.MX 93 secure stage leaves system TCM block 30 secure across
/// remoteproc restarts. Expose only the four negotiated fields, never an
/// address or offset supplied by the caller. The ABI offsets are checked below.
#[doc(hidden)]
#[cfg(rpmsg)]
#[macro_export]
macro_rules! rpmsg_table_veneers {
    () => {
        ::core::arch::global_asm!(r#"
    .syntax unified
    .cpu cortex-m33
    .thumb
    .macro rpmsg_field name, load, offset
    .pushsection .nsc, "ax", %progbits
    .global \name
    .type \name, %function
    .thumb_func
\name:
    sg
    b.w .Lread_\name
    .size \name, . - \name
    .popsection
    .pushsection .s1_text, "ax", %progbits
    .thumb_func
.Lread_\name:
    ldr r0, ={table}
    \load r0, [r0, #\offset]
    bxns lr
    .popsection
    .endm
    rpmsg_field __pmi_cmse_status, ldrb, 48
    rpmsg_field __pmi_cmse_features, ldr, 40
    rpmsg_field __pmi_cmse_tx, ldr, 52
    rpmsg_field __pmi_cmse_rx, ldr, 72
    .pushsection .s1_text, "ax", %progbits
    @ The secure reset handler calls this before Linux reads the table.
    .global __s_restore_table
    .type __s_restore_table, %function
    .thumb_func
__s_restore_table:
    ldr r0, ={table}
    ldr r1, ={image}
    movs r2, #{words}
1:  ldr r3, [r1], #4
    str r3, [r0], #4
    subs r2, r2, #1
    bne 1b
    dsb sy
    bx lr
    .size __s_restore_table, . - __s_restore_table
    .ltorg
    .popsection
"#, table=sym $crate::rsc_table::RSC_TABLE,
    image=sym $crate::rsc_table::RSC_TABLE_IMAGE,
    words=const $crate::rsc_table::TABLE_WORDS);
        fn __rpmsg_secure_driver()->Option<$crate::rsc_table::Driver>{
            unsafe extern "C"{
                fn __pmi_cmse_status()->u32;
                fn __pmi_cmse_features()->u32;
                fn __pmi_cmse_tx()->u32;
                fn __pmi_cmse_rx()->u32;
            }
            // SAFETY: the four leaf veneers above accept no inputs, use only
            // the return register and read fixed fields in the linked table.
            unsafe {
                $crate::rsc_table::Driver::read(__pmi_cmse_status() as u8,||{
                    (__pmi_cmse_features(),[__pmi_cmse_tx(),__pmi_cmse_rx()])
                })
            }
        }
    }
}

const _: () = {
    assert!(size_of::<TraceTable>() == 68);
    assert!(size_of::<RpmsgTable>() == 140);
    assert!(offset_of!(SharedResourceTable, vdev.gfeatures) == 40);
    assert!(offset_of!(SharedResourceTable, vdev.status) == 48);
    assert!(offset_of!(SharedResourceTable, vring0.da) == 52);
    assert!(offset_of!(SharedResourceTable, vring1.da) == 72);
};

/// The builder selects exactly one table for each remoteproc firmware ELF.
#[cfg(rpmsg)]
#[cfg_attr(target_os = "none", unsafe(link_section = ".resource_table"))]
#[used]
pub static RSC_TABLE: RpmsgTable = RpmsgTable::new(0, 0);

/// The table as linked, kept with the code.
///
/// Linux loads [`RSC_TABLE`] and then starts the i.MX 93 CM33 in its boot ROM. That ROM
/// reserves system TCM from `0x2000_F000` up (IMX93RM 9.7.1.1) and overwrites the table
/// there, so the secure stage copies this image back. Linux must read the table after
/// that, which `fsl,startup-delay-ms` in the device tree arranges.
#[cfg(rpmsg)]
#[doc(hidden)]
pub static RSC_TABLE_IMAGE: TableImage = TableImage(SharedResourceTable::new(0, 0));

/// Read-only and word-aligned, so it links into `.rodata` and copies as whole words.
#[cfg(rpmsg)]
#[doc(hidden)]
#[repr(C, align(4))]
pub struct TableImage(SharedResourceTable);

#[cfg(rpmsg)]
#[doc(hidden)]
pub const TABLE_WORDS: usize = size_of::<RpmsgTable>() / size_of::<u32>();

#[cfg(rpmsg)]
const _: () = assert!(size_of::<TableImage>() == size_of::<RpmsgTable>());

/// Trace-only table for all other builds.
#[cfg(not(rpmsg))]
#[cfg_attr(target_os = "none", unsafe(link_section = ".resource_table"))]
#[used]
pub static RSC_TABLE: TraceTable = TraceTable::new(0, 0);

/// Return the linked table if this firmware advertises RPMsg.
pub fn rpmsg() -> Option<&'static RpmsgTable> {
    #[cfg(rpmsg)]
    {
        Some(&RSC_TABLE)
    }
    #[cfg(not(rpmsg))]
    {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selected_table() {
        assert_eq!(rpmsg().is_some(), cfg!(rpmsg));
        let trace = TraceTable::new(0, 0);
        let count = trace.header.num;
        assert_eq!((count, trace.offset, trace.trace_type), (1, 20, RSC_TRACE));
    }

    #[test]
    fn linux_updates_are_observed_after_driver_ok() {
        let table = RpmsgTable::new(0, 0);
        let base = table.0.get().cast::<u8>();
        let write = |offset, value: u32| {
            // SAFETY: simulate a Linux write to an aligned word in this local table.
            unsafe {
                base.wrapping_add(offset)
                    .cast::<u32>()
                    .write_volatile(value.to_le())
            }
        };
        let status = |value| {
            // SAFETY: byte 48 is the status field in this local table.
            unsafe { base.wrapping_add(48).write_volatile(value) }
        };
        status(7);
        assert_eq!(table.driver(), None);
        status(3);
        write(40, 1);
        write(52, 0x1000);
        write(72, 0x2000);
        assert_eq!(table.driver(), None);
        status(7);
        assert_eq!(
            table.driver(),
            Some(Driver {
                features: 1,
                rings: [0x1000, 0x2000]
            })
        );
        status(0x87);
        assert_eq!(table.driver(), None);
        status(0x47);
        assert_eq!(table.driver(), None);
        status(0);
        assert_eq!(table.driver(), None);
    }
}
