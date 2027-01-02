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

//! The i.MX 937/95/952 System Manager's resource names, embedded from
//! `database/platform/<family>-sm.json`.
//!
//! A System Manager configuration (`imx-sm` `configs/*.cfg`) grants each logical
//! machine its resources by name. Most names are a CM7 chip-dump singleton's,
//! but not all: `CAN1` is `CAN_FD1`, `TPM1` is `LPTPM1`, `MU7_MUB` is `MU7_B`,
//! and the eDMA channels of `EDMA5_2` are granted in pairs as `EDMA2_CH2_3`.
//! `scripts/pac/parse_sm_nxp.py` joins the two by address (each resource's memory
//! block checker slot) and writes the result here; `just pac-test` checks it.
//!
//! The data derives from NXP's `imx-sm` (BSD-3-Clause); see this crate's `NOTICE`.

use std::collections::{HashMap, HashSet};

use crate::error::DataError;
use crate::family::{matches, normalize};

struct Embedded {
    family: &'static str,
    json: &'static str,
}

// `mimx952` before `mimx95`, as in the other resolvers.
const FAMILIES: &[Embedded] = &[
    Embedded {
        family: "mimx952",
        json: include_str!("../database/platform/mimx952-sm.json"),
    },
    Embedded {
        family: "mimx937",
        json: include_str!("../database/platform/mimx937-sm.json"),
    },
    Embedded {
        family: "mimx95",
        json: include_str!("../database/platform/mimx95-sm.json"),
    },
];

#[derive(serde::Deserialize)]
struct Raw {
    source: String,
    resources: Vec<String>,
    peripherals: HashMap<String, String>,
    dma: HashMap<String, RawDma>,
    pins: Vec<String>,
    memory: Vec<Memory>,
}

#[derive(serde::Deserialize)]
struct RawDma {
    mp: Option<String>,
    channels: Vec<Option<String>>,
}

/// A memory the System Manager grants by address range under one name.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
pub struct Memory {
    /// Resource name, such as `DDR` or `M7MIX`.
    pub name: String,
    /// First byte of the range the shipped configurations use.
    pub begin: u64,
    /// One past the last byte.
    pub end: u64,
}

/// One family's System Manager resource names.
#[derive(Debug, Clone)]
pub struct SmNames {
    source: String,
    resources: HashSet<String>,
    peripherals: HashMap<String, String>,
    dma: HashMap<String, (Option<String>, Vec<Option<String>>)>,
    pins: HashSet<String>,
    memory: Vec<Memory>,
}

impl SmNames {
    /// Where the names come from (`nxp-imx/imx-sm <tag>, devices/<SoC>`).
    pub fn source(&self) -> &str {
        &self.source
    }

    /// Whether the System Manager defines a resource of this name.
    pub fn is_resource(&self, name: &str) -> bool {
        self.resources.contains(name) || self.pins.contains(name)
    }

    /// The resource a chip-dump peripheral is granted as.
    pub fn peripheral(&self, singleton: &str) -> Option<&str> {
        self.peripherals.get(singleton).map(String::as_str)
    }

    /// An eDMA channel's resource and its controller's management page
    /// (`EDMA2_CH2_3` and `EDMA2_MP` for `EDMA5_2` channel 2).
    pub fn dma_channel(&self, controller: &str, channel: usize) -> Option<(&str, &str)> {
        let (mp, channels) = self.dma.get(controller)?;
        Some((channels.get(channel)?.as_deref()?, mp.as_deref()?))
    }

    /// Every channel of `controller` the System Manager grants under the same
    /// resource as `channel`, `channel` included. eDMA4/5 channels come in
    /// pairs (`EDMA2_CH2_3`), so owning one moves its partner too. A channel
    /// with no resource is alone.
    pub fn dma_channels_with(&self, controller: &str, channel: usize) -> Vec<usize> {
        let resource = self
            .dma
            .get(controller)
            .and_then(|(_, channels)| channels.get(channel)?.as_deref());
        match (resource, self.dma.get(controller)) {
            (Some(resource), Some((_, channels))) => channels
                .iter()
                .enumerate()
                .filter(|(_, name)| name.as_deref() == Some(resource))
                .map(|(index, _)| index)
                .collect(),
            _ => vec![channel],
        }
    }

    /// The resource of an IOMUXC pad (`PIN_GPIO_IO14`).
    pub fn pin(&self, pad: &str) -> Option<String> {
        let name = format!("PIN_{pad}");
        self.pins.contains(&name).then_some(name)
    }

    /// The memory resource whose narrowest range holds `begin..end`.
    pub fn memory(&self, begin: u64, end: u64) -> Option<&Memory> {
        self.memory
            .iter()
            .filter(|memory| memory.begin <= begin && end <= memory.end)
            .min_by_key(|memory| memory.end - memory.begin)
    }
}

/// The System Manager names for a chip part number, or `None` for a family
/// without a System Manager.
///
/// # Errors
///
/// Returns [`DataError::DatabaseParse`] when the bundled JSON does not parse.
pub fn load(chip: &str) -> Result<Option<SmNames>, DataError> {
    let needle = normalize(chip);
    let Some(entry) = FAMILIES.iter().find(|entry| matches(&needle, entry.family)) else {
        return Ok(None);
    };
    let raw: Raw = serde_json::from_str(entry.json)
        .map_err(|error| DataError::DatabaseParse(chip.to_owned(), error.to_string()))?;
    Ok(Some(SmNames {
        source: raw.source,
        resources: raw.resources.into_iter().collect(),
        peripherals: raw.peripherals,
        dma: raw
            .dma
            .into_iter()
            .map(|(name, dma)| (name, (dma.mp, dma.channels)))
            .collect(),
        pins: raw.pins.into_iter().collect(),
        memory: raw.memory,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_the_frdm_rpmsg_grants() {
        let names = load("mimx9596xvt").unwrap().unwrap();
        assert_eq!(names.peripheral("LPUART3"), Some("LPUART3"));
        assert_eq!(names.peripheral("CAN1"), Some("CAN_FD1"));
        assert_eq!(names.peripheral("TPM1"), Some("LPTPM1"));
        assert_eq!(names.peripheral("MU5_MUA"), Some("MU5_A"));
        assert_eq!(names.peripheral("MU7_MUB"), Some("MU7_B"));
        assert_eq!(names.peripheral("IRQSTEER"), Some("IRQSTEER_M7"));
        assert_eq!(
            names.dma_channel("DMA3", 6),
            Some(("EDMA1_CH6", "EDMA1_MP"))
        );
        assert_eq!(
            names.dma_channel("EDMA5_2", 3),
            Some(("EDMA2_CH2_3", "EDMA2_MP"))
        );
        assert_eq!(names.pin("GPIO_IO14").as_deref(), Some("PIN_GPIO_IO14"));
        assert_eq!(names.pin("PA2"), None);
        let ddr = names.memory(0x8830_0000, 0x8830_4000).unwrap();
        assert_eq!(ddr.name, "DDR");
        assert_eq!(
            names.memory(0x203c_0000, 0x2040_0000).unwrap().name,
            "M7MIX"
        );
    }

    #[test]
    fn i_mx_952_has_its_own_addresses() {
        let names = load("mimx9524").unwrap().unwrap();
        assert_eq!(names.peripheral("MU7_MUB"), Some("MU7_B"));
        assert_eq!(
            names.dma_channel("EDMA5_2", 2),
            Some(("EDMA2_CH2_3", "EDMA2_MP"))
        );
        assert!(load("mimx9352").unwrap().is_none());
        assert!(load("stm32mp257fak3").unwrap().is_none());
    }

    #[test]
    fn pairs_edma_channels_under_one_resource() {
        let names = load("mimx9596xvt").unwrap().unwrap();
        assert_eq!(names.dma_channels_with("EDMA5_2", 2), [2, 3]);
        assert_eq!(names.dma_channels_with("EDMA5_2", 3), [2, 3]);
        assert_eq!(names.dma_channels_with("DMA3", 6), [6]);
        assert_eq!(names.dma_channels_with("NOT_A_CONTROLLER", 4), [4]);
    }
}
