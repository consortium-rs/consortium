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

//! Shared-memory regions -> UIO device.
//!
//! Pattern-specific shared-memory regions can share a single UIO device.

use crate::dts::utils::irq_method::IrqMethod;
use consortium_data::{
    config::{MemoryRegion, Party},
    database::HardwareDoorbellPeripheral,
};

use crate::error::CfgError;

/// Conversion from a configuration or database resource into a [`UioDevice`].
pub trait ToUio {
    /// Builds the UIO device that exposes this resource to the Linux side.
    ///
    /// Returns `Ok(None)` when the resource exposes nothing, and an error when
    /// the resource cannot be represented as a UIO device.
    fn to_uio(&self) -> Result<Option<UioDevice>, CfgError>;
}

/// How a [`UioDevice`]'s windows are described in the device tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UioBacking {
    /// MMIO peripheral registers, described inline with `reg` (e.g. a doorbell
    /// register block). These are device registers, not RAM, so they are never
    /// a `reserved-memory` carveout.
    #[default]
    Registers,
    /// A RAM carveout: each window becomes a `reserved-memory` child node marked
    /// `no-map`, and the UIO node lists it in `reg` and references it through
    /// `memory-region`.
    ReservedMemory,
}

/// A device-tree clock reference (`<&provider id>`) attached to a UIO node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UioClock {
    /// Device-tree label of the clock provider (e.g. `scmi_clk`).
    pub provider: String,
    /// Clock cell, emitted verbatim (a binding macro such as `CK_SCMI_IPCC1`).
    pub id: String,
    /// Whether Linux turns the clock off unless a driver enables it.
    pub linux_gated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UioDevice {
    /// address, length
    pub mmap: Vec<(u32, u32)>,
    /// irq spi number, starting from 0, not +32
    pub irq: Option<(u32, IrqMethod)>,
    /// How the windows are described: inline `reg` registers, or a
    /// `reserved-memory`/`memory-region` RAM carveout.
    pub backing: UioBacking,
    /// Whether each `mmap` entry's `reserved-memory` carveout gets
    /// `dma-coherent`. Missing entries are treated as `false`. This stays
    /// per-window because one `ipc-shm` device can aggregate cached and
    /// uncached controller windows. The property does not change the AP's
    /// uncached UIO mapping.
    pub dma_coherent: Vec<bool>,
    /// Device-tree label of the interrupt controller for [`irq`](Self::irq),
    /// emitted as `interrupt-parent = <&…>`. Required whenever the node sits
    /// somewhere the interrupt parent is not inherited (e.g. the STM32MP2 root);
    /// `None` leaves the parent to be inherited from the surrounding tree.
    pub interrupt_parent: Option<String>,
    /// Optional clock of this window's register block, emitted as
    /// `clocks = <&provider id>`. A [`UioClock::linux_gated`] clock goes on a
    /// `simple-pm-bus` parent, which enables it while the device is open.
    pub clock: Option<UioClock>,
}

impl ToUio for HardwareDoorbellPeripheral {
    fn to_uio(&self) -> Result<Option<UioDevice>, CfgError> {
        // The UIO device is driven from Linux, so use that party's GIC SPI.
        // GIC SPI doorbell lines are level-high triggered.
        let linux = self
            .parties
            .iter()
            .find(|party| party.core == Party::AcoreNonSecure);
        let irq = linux.map(|party| (party.irq, IrqMethod::LevelHigh));

        // Carry the doorbell's Linux-side clock (if the chip DB declares one) so
        // the generic-uio node keeps its register block clocked. The
        // `interrupt-parent` label is chip-level, not doorbell-level, so the
        // UIO analysis fills it in from the resolved chip database.
        let clock = self.clock.as_ref().map(|clock| UioClock {
            provider: clock.provider.clone(),
            id: clock.id.clone(),
            linux_gated: clock.linux_gated,
        });

        // A doorbell always exposes its single register window as `map0`, so
        // there is no `mmap` ordering to violate. These are MMIO peripheral
        // registers, not RAM, so they are described inline with `reg`.
        // Map only the window Linux actually drives. An i.MX MU spans both
        // processor views, and mapping the far side into userspace hands the AP
        // registers belonging to the coprocessor; the vendor tree maps one
        // window too. Single-window blocks resolve to the whole thing, and
        // every party shares that base, so without a Linux party any one will do.
        let Some(party) = linux.or_else(|| self.parties.first()) else {
            return Ok(None);
        };
        let window = (party.memory, self.party_window_length());

        Ok(Some(UioDevice {
            mmap: vec![window],
            irq,
            backing: UioBacking::Registers,
            dma_coherent: Vec::new(),
            interrupt_parent: None,
            clock,
        }))
    }
}

const UIO_MAX_MMAPS: usize = 5;

/// UIO devices indexed in the same order in the AP module and Linux DTS.
#[derive(Debug, Clone, Default)]
pub struct UioLayout {
    pub devices: Vec<(String, UioDevice)>,
}

/// One channel window and its controller-side cache policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SharedWindow {
    /// Physical base and length from `config.memory`.
    pub memory: MemoryRegion,
    /// Whether the controller maps the window cacheably.
    pub cache: bool,
}

impl ToUio for [SharedWindow] {
    fn to_uio(&self) -> Result<Option<UioDevice>, CfgError> {
        // Nothing to expose if neither region is configured.
        if self.is_empty() {
            return Ok(None);
        }

        if self.len() > UIO_MAX_MMAPS {
            return Err(CfgError::UioMmapLimit {
                device: "shared-memory".to_string(),
                found: self.len(),
                max: UIO_MAX_MMAPS,
            });
        }

        let mmap = self
            .iter()
            .map(|window| (window.memory.base, window.memory.length))
            .collect();

        // Shared memory carries no interrupt of its own; doorbells signal it.
        // It is a RAM carveout, so it is exposed through `reserved-memory`.
        Ok(Some(UioDevice {
            mmap,
            irq: None,
            backing: UioBacking::ReservedMemory,
            dma_coherent: self.iter().map(|window| window.cache).collect(),
            interrupt_parent: None,
            clock: None,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn region(base: u32, length: u32) -> SharedWindow {
        SharedWindow {
            memory: MemoryRegion { base, length },
            cache: false,
        }
    }

    #[test]
    fn maps_regions_in_slice_order() {
        let memory = [region(0x0040_0000, 0x8000), region(0x0040_8000, 0x2000)];

        let uio = memory.as_slice().to_uio().unwrap().unwrap();
        assert_eq!(uio.mmap, vec![(0x0040_0000, 0x8000), (0x0040_8000, 0x2000)]);
        assert!(uio.irq.is_none());
    }

    #[test]
    fn maps_single_region() {
        let memory = [region(0x0040_0000, 0x8000)];

        let uio = memory.as_slice().to_uio().unwrap().unwrap();
        assert_eq!(uio.mmap, vec![(0x0040_0000, 0x8000)]);
    }

    #[test]
    fn none_when_no_regions() {
        let memory: [SharedWindow; 0] = [];
        assert!(memory.as_slice().to_uio().unwrap().is_none());
    }

    #[test]
    fn errors_when_more_than_five_regions() {
        let memory = [
            region(0x0040_0000, 0x1000),
            region(0x0040_1000, 0x1000),
            region(0x0040_2000, 0x1000),
            region(0x0040_3000, 0x1000),
            region(0x0040_4000, 0x1000),
            region(0x0040_5000, 0x1000),
        ];

        assert_eq!(
            memory.as_slice().to_uio().err(),
            Some(CfgError::UioMmapLimit {
                device: "shared-memory".to_string(),
                found: 6,
                max: 5,
            })
        );
    }

    #[test]
    fn dma_coherent_follows_each_window_cache_policy() {
        let mut memory = [region(0x0040_0000, 0x8000), region(0x0040_8000, 0x2000)];
        assert_eq!(
            memory.as_slice().to_uio().unwrap().unwrap().dma_coherent,
            vec![false, false]
        );

        memory[1].cache = true;
        assert_eq!(
            memory.as_slice().to_uio().unwrap().unwrap().dma_coherent,
            vec![false, true]
        );
    }
}

#[cfg(test)]
mod doorbell_tests {
    use super::*;
    use consortium_data::database::{
        DoorbellWindow, HardwareDoorbellParty, HardwareDoorbellPeripheralType,
    };

    fn party(core: &str, irq: u32) -> HardwareDoorbellParty {
        HardwareDoorbellParty {
            core: core.parse().unwrap(),
            irq,
            window: DoorbellWindow::A,
            memory: 0x0049_0000,
            page_memory: Some(0),
            page_irq: Some(0),
        }
    }

    fn database_doorbell(parties: Vec<HardwareDoorbellParty>) -> HardwareDoorbellPeripheral {
        HardwareDoorbellPeripheral {
            name: "IPCC1".to_string(),
            page: Some(1305),
            r#type: HardwareDoorbellPeripheralType::Ipcc,
            length: 0x400,
            parties,
            party_page: Some(1305),
            channels: 32,
            channel_page: Some(1305),
            clock: None,
            window_length: None,
        }
    }

    #[test]
    fn doorbell_uio_uses_linux_party_interrupt() {
        let uio = database_doorbell(vec![
            party("optee", 200),
            party("linux", 199),
            party("cm33", 199),
        ])
        .to_uio()
        .unwrap()
        .unwrap();

        assert_eq!(uio.mmap, vec![(0x0049_0000, 0x400)]);
        assert_eq!(uio.irq, Some((199, IrqMethod::LevelHigh)));
    }

    #[test]
    fn doorbell_uio_is_memory_only_without_linux_party() {
        let uio = database_doorbell(vec![party("cm33", 199), party("cm0p", 21)])
            .to_uio()
            .unwrap()
            .unwrap();

        assert_eq!(uio.mmap, vec![(0x0049_0000, 0x400)]);
        assert!(uio.irq.is_none());
    }
}
