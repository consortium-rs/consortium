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

//! Chip and package data shared by configuration passes.

use std::{collections::HashMap, sync::Arc};

use consortium_data::{
    DataError,
    chipmap::{self, ChipMap},
    database,
    signal::{self, Package, SignalMap},
    soc::{self, SocMap},
};
use consortium_data::{
    config::VisibleCore,
    database::{ChipDatabase, HardwareDoorbellPeripheral},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Family {
    Stm32mp2,
    Imx93,
    Imx95,
}

impl Family {
    pub(crate) fn timer(self) -> &'static str {
        match self {
            Self::Stm32mp2 => "TIM2",
            Self::Imx93 | Self::Imx95 => "LPIT1",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Target {
    pub chip: String,
    pub family: Family,
    pub database: ChipDatabase,
    maps: Arc<Maps>,
    pub base: Option<Arc<crate::emit::linux::BaseTree>>,
}

#[derive(Debug)]
struct Maps {
    cores: HashMap<VisibleCore, Result<Option<ChipMap>, DataError>>,
    signals: Result<Option<SignalMap>, DataError>,
    soc: SocMap,
}

impl Target {
    pub fn load(chip: &str) -> Result<Self, DataError> {
        Self::from_database(chip, database::load(chip)?)
    }

    fn from_database(chip: &str, database: ChipDatabase) -> Result<Self, DataError> {
        let family = match database.name.as_str() {
            "STM32MP21" | "STM32MP23" | "STM32MP25" => Family::Stm32mp2,
            // i.MX 91 shares i.MX 93's pin controller.
            "MIMX91" | "MIMX93" => Family::Imx93,
            "MIMX937" | "MIMX95" | "MIMX952" => Family::Imx95,
            _ => return Err(DataError::UnknownChip(chip.to_owned())),
        };
        let cores = database
            .cp
            .iter()
            .filter_map(|core| core.name.parse::<VisibleCore>().ok())
            .map(|core| {
                let map = match chipmap::load(chip, &core.to_string()) {
                    Ok(map) => Ok(Some(map)),
                    Err(DataError::ChipMapUnavailable { .. }) => Ok(None),
                    Err(error) => Err(error),
                };
                (core, map)
            })
            .collect();
        let signals = match signal::load(chip) {
            Ok(map) => Ok(Some(map)),
            Err(DataError::SignalMapUnavailable(_)) => Ok(None),
            Err(error) => Err(error),
        };
        let soc = soc::load(chip)?;
        Ok(Self {
            chip: chip.to_owned(),
            family,
            database,
            maps: Arc::new(Maps {
                cores,
                signals,
                soc,
            }),
            base: None,
        })
    }

    pub fn chipmap(&self, core: VisibleCore) -> Result<Option<&ChipMap>, DataError> {
        self.maps.cores.get(&core).map_or(Ok(None), |map| {
            map.as_ref().map(Option::as_ref).map_err(Clone::clone)
        })
    }

    /// Every peripheral of the chip, whichever core reaches it.
    pub fn soc(&self) -> &SocMap {
        &self.maps.soc
    }

    pub fn signals(&self) -> Result<Option<&SignalMap>, DataError> {
        self.maps
            .signals
            .as_ref()
            .map(Option::as_ref)
            .map_err(Clone::clone)
    }

    pub fn package(&self) -> Result<Option<&Package>, DataError> {
        Ok(self.signals()?.and_then(|map| map.package_of(&self.chip)))
    }

    pub fn doorbell(&self, name: &str) -> Option<&HardwareDoorbellPeripheral> {
        self.database
            .peripheral
            .doorbells
            .iter()
            .find(|entry| entry.name.eq_ignore_ascii_case(name))
    }

    pub(crate) fn peripheral_kind(&self, name: &str, owner: VisibleCore) -> Option<&str> {
        self.chipmap(owner)
            .ok()
            .flatten()
            .and_then(|map| map.peripheral(name))
            .map(|entry| entry.kind())
            .or_else(|| self.soc().peripheral(name).map(|entry| entry.kind()))
    }

    /// The chip's controller cores in words, for a diagnostic.
    pub(crate) fn controller_cores(&self) -> String {
        describe_cores(self.database.cp.iter().map(|cp| cp.name.as_str()))
    }

    pub(crate) fn has_core(&self, core: VisibleCore) -> bool {
        core == VisibleCore::Ap
            || self
                .database
                .cp
                .iter()
                .any(|cp| cp.name.eq_ignore_ascii_case(&core.to_string()))
    }
}

/// "no controller core", "only one cm33 core", "cm33 and cm0p cores" or
/// "two cm7 cores and one cm33 core".
fn describe_cores<'a>(names: impl Iterator<Item = &'a str>) -> String {
    let mut kinds: Vec<(&str, usize)> = Vec::new();
    for name in names {
        match kinds.iter_mut().find(|(kind, _)| *kind == name) {
            Some((_, count)) => *count += 1,
            None => kinds.push((name, 1)),
        }
    }
    let counted = |&(name, count): &(&str, usize)| match count {
        1 => format!("one {name} core"),
        2 => format!("two {name} cores"),
        3 => format!("three {name} cores"),
        _ => format!("{count} {name} cores"),
    };
    match kinds.as_slice() {
        [] => "no controller core".to_owned(),
        [kind] => format!("only {}", counted(kind)),
        _ if kinds.iter().all(|(_, count)| *count == 1) => {
            let names: Vec<_> = kinds.iter().map(|(name, _)| (*name).to_owned()).collect();
            format!("{} cores", join_and(&names))
        }
        _ => join_and(&kinds.iter().map(counted).collect::<Vec<_>>()),
    }
}

/// "a, b and c".
fn join_and(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [item] => item.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

#[cfg(test)]
mod tests {
    use super::describe_cores;

    #[test]
    fn controller_cores_read_as_words() {
        for (names, expected) in [
            (&[][..], "no controller core"),
            (&["cm33"], "only one cm33 core"),
            (&["cm7"], "only one cm7 core"),
            (&["cm7", "cm7"], "only two cm7 cores"),
            (&["cm33", "cm0p"], "cm33 and cm0p cores"),
            (&["cm33", "cm7", "cm0p"], "cm33, cm7 and cm0p cores"),
            (&["cm7", "cm7", "cm33"], "two cm7 cores and one cm33 core"),
        ] {
            assert_eq!(describe_cores(names.iter().copied()), expected);
        }
    }
}
