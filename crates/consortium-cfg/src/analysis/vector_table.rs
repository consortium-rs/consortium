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

//! Interrupt routes resolved for the generated controller vectors.

use std::collections::HashMap;

use consortium_cfg_common::{config::VisibleCore, database::HardwareDoorbellPeripheralType};

use crate::emit::rust::{address::Address, interrupt::InterruptLine, ipc::DoorbellRingerSide};

#[derive(Debug)]
pub struct VectorTable {
    pub doorbells: BellA,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HardwareDoorbell {
    /// Peripheral name.
    pub name: String,
    /// Addressing/location information for the doorbell.
    pub address: Address,
    /// Type of the doorbell peripheral.
    pub r#type: HardwareDoorbellPeripheralType,
    /// 1-based instance number (`mu7` is 7, `ipcc1` is 1). `None` for a block
    /// with a single instance, such as HSEM.
    pub id: Option<u8>,
    /// Doorbell channels used by this configuration.
    pub channels: Vec<u8>,
    /// Interrupt lines keyed by visible core.
    pub irq: HashMap<VisibleCore, InterruptLine>,
    /// Which IPC side each visible core drives this doorbell from. Decides the
    /// side marker the generated vector forwards with.
    pub side: HashMap<VisibleCore, DoorbellRingerSide>,
}

/// Type-A doorbells indexed by core and interrupt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BellA {
    pub bells: Vec<HardwareDoorbell>,
}

impl BellA {
    /// Fills in each controller-core line's PAC `Interrupt` variant, so
    /// [`nvic_enable`](Self::nvic_enable) can name it rather than pass a bare
    /// number.
    ///
    /// `resolve` is the per-core lookup — in practice the bundled chip map — and
    /// returns `None` where no variant applies: a core with no bundled dump, or
    /// one the PAC's shipped interrupt table does not describe.
    pub fn resolve_variants(
        &mut self,
        mut resolve: impl FnMut(VisibleCore, u16) -> Option<String>,
    ) {
        for bell in &mut self.bells {
            for (core, irq) in &mut bell.irq {
                if !matches!(core, VisibleCore::Mcore(_)) {
                    continue;
                }
                irq.variant = u16::try_from(irq.number)
                    .ok()
                    .and_then(|number| resolve(*core, number));
            }
        }
    }
}
