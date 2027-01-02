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

//! The chip-wide peripheral list, embedded from `database/soc/<family>.json`.
//!
//! This is the *global* view: every instance on the chip once, with its address and
//! register block. [`chipmap`](crate::chipmap) is the *local* one: what a single
//! real-time core reaches, with that core's interrupts and clock handles. Linux has no
//! local view, so a question about an AP-owned peripheral belongs here, and a chip with
//! no real-time core has only this.
//!
//! `scripts/pac/gen_soc.py` merges the cores' dumps and fails if they disagree.

use std::collections::BTreeMap;

use crate::error::DataError;
use crate::family::{matches, normalize};

struct Embedded {
    /// Lowercase part-number prefix that selects this family.
    family: &'static str,
    json: &'static str,
}

macro_rules! families {
    ($($family:literal),* $(,)?) => {
        &[$(Embedded {
            family: $family,
            json: include_str!(concat!("../database/soc/", $family, ".json")),
        }),*]
    };
}

const FAMILIES: &[Embedded] = families![
    "stm32mp25",
    "stm32mp23",
    "stm32mp21",
    "mimx952",
    "mimx95",
    "mimx937",
    "mimx93",
    "mimx91",
];

#[derive(serde::Deserialize)]
struct Raw {
    peripherals: Vec<RawPeripheral>,
}

#[derive(serde::Deserialize)]
struct RawPeripheral {
    name: String,
    base_address: String,
    block: String,
}

/// One peripheral instance of a chip.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SocPeripheral {
    /// Instance name as the vendor spells it, such as `LPI2C1`.
    pub name: String,
    /// Non-secure base address, which Linux and the real-time cores share.
    pub base: u32,
    /// Register-block reference, such as `lpi2c/LPI2C`.
    pub block: String,
}

impl SocPeripheral {
    /// Register-block kind, such as `lpi2c`.
    pub fn kind(&self) -> &str {
        self.block.split('/').next().unwrap_or(&self.block)
    }
}

/// Every peripheral of one chip.
#[derive(Debug, Clone)]
pub struct SocMap {
    /// Entries keyed by lowercased instance name.
    peripherals: BTreeMap<String, SocPeripheral>,
}

impl SocMap {
    /// Every instance, in name order.
    pub fn peripherals(&self) -> impl Iterator<Item = &SocPeripheral> {
        self.peripherals.values()
    }

    /// Look up an instance by name (case-insensitive).
    pub fn peripheral(&self, name: &str) -> Option<&SocPeripheral> {
        self.peripherals.get(&name.to_ascii_lowercase())
    }
}

/// Load the peripheral list of `chip`, given as a part number or a family name.
pub fn load(chip: &str) -> Result<SocMap, DataError> {
    let name = normalize(chip);
    let entry = FAMILIES
        .iter()
        .find(|entry| matches(&name, entry.family))
        .ok_or_else(|| DataError::UnknownChip(chip.to_owned()))?;
    let error = |detail: String| DataError::DatabaseParse(chip.to_owned(), detail);
    let raw: Raw = serde_json::from_str(entry.json).map_err(|e| error(e.to_string()))?;
    let mut peripherals = BTreeMap::new();
    for p in raw.peripherals {
        let base = u32::from_str_radix(p.base_address.trim_start_matches("0x"), 16)
            .map_err(|e| error(format!("{}: {e}", p.name)))?;
        peripherals.insert(
            p.name.to_ascii_lowercase(),
            SocPeripheral {
                name: p.name,
                base,
                block: p.block,
            },
        );
    }
    Ok(SocMap { peripherals })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{chipmap, database};

    /// Every core's map is a subset of its chip's list, with the same addresses.
    #[test]
    fn local_maps_agree_with_the_global_list() {
        for family in FAMILIES {
            let soc = load(family.family).unwrap();
            assert!(soc.peripherals().count() > 0, "{}", family.family);
            for cp in database::load(family.family).unwrap().cp {
                let Ok(map) = chipmap::load(family.family, &cp.name) else {
                    continue;
                };
                for local in map.peripheral_entries() {
                    let global = soc.peripheral(&local.name).unwrap();
                    assert_eq!((global.base, &global.block), (local.base, &local.block));
                }
            }
        }
    }

    #[test]
    fn imx91_has_a_list_without_any_core_map() {
        let soc = load("mimx9131dvvxj").unwrap();
        let lpi2c1 = soc.peripheral("lpi2c1").unwrap();
        assert_eq!((lpi2c1.base, lpi2c1.kind()), (0x4434_0000, "lpi2c"));
        assert_eq!(soc.peripheral("DMA4").unwrap().base, 0x4200_0000);
        for absent in ["FLEXIO1", "MU1_MUA", "MU1__MUA"] {
            assert!(soc.peripheral(absent).is_none(), "{absent}");
        }
    }
}
