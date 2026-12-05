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

//! Chip and package data shared by configuration passes.

use std::{collections::HashMap, sync::Arc};

use consortium_cfg_common::{
    config::VisibleCore,
    database::{ChipDatabase, HardwareDoorbellPeripheral},
};
use consortium_data::{
    DataError,
    chipmap::{self, ChipMap},
    database,
    signal::{self, Package, SignalMap},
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
}

#[derive(Debug)]
struct Maps {
    cores: HashMap<VisibleCore, Result<Option<ChipMap>, DataError>>,
    signals: Result<Option<SignalMap>, DataError>,
}

impl Target {
    pub fn load(chip: &str) -> Result<Self, DataError> {
        Self::from_database(chip, database::load(chip)?)
    }

    fn from_database(chip: &str, database: ChipDatabase) -> Result<Self, DataError> {
        let family = match database.name.as_str() {
            "STM32MP21" | "STM32MP23" | "STM32MP25" => Family::Stm32mp2,
            "MIMX93" => Family::Imx93,
            "MIMX95" | "MIMX952" => Family::Imx95,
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
        Ok(Self {
            chip: chip.to_owned(),
            family,
            database,
            maps: Arc::new(Maps { cores, signals }),
        })
    }

    /// Uses the public inputs of a legacy session, which callers may edit.
    pub(crate) fn for_session(
        &self,
        chip: &str,
        database: &ChipDatabase,
    ) -> Result<Self, DataError> {
        if chip != self.chip
            || !database
                .cp
                .iter()
                .filter_map(|core| core.name.parse().ok())
                .all(|core: VisibleCore| self.maps.cores.contains_key(&core))
        {
            return Self::from_database(chip, database.clone());
        }
        Ok(Self {
            database: database.clone(),
            ..self.clone()
        })
    }

    pub fn chipmap(&self, core: VisibleCore) -> Result<Option<&ChipMap>, DataError> {
        self.maps.cores.get(&core).map_or(Ok(None), |map| {
            map.as_ref().map(Option::as_ref).map_err(Clone::clone)
        })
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

    pub(crate) fn has_core(&self, core: VisibleCore) -> bool {
        core == VisibleCore::Ap
            || self
                .database
                .cp
                .iter()
                .any(|cp| cp.name.eq_ignore_ascii_case(&core.to_string()))
    }
}
