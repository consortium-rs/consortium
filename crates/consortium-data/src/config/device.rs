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

//! Devices attached to an SPI, I2C, I3C or UART controller.

use super::Polarity;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BusDevice {
    pub compatible: Option<String>,
    pub cs: Option<ChipSelect>,
    pub mode: Option<u8>,
    pub bit_order: Option<BitOrder>,
    pub frequency: Option<u32>,
    pub cs_active: Option<Polarity>,
    pub address: Option<u16>,
    pub static_address: Option<u8>,
    pub pid: Option<u64>,
    pub assigned_address: Option<u8>,
    pub baud: Option<u32>,
    pub max_baud: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
pub enum ChipSelect {
    Gpio(GpioSelect),
    Hardware(HardwareSelect),
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GpioSelect {
    pub pin: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HardwareSelect {
    pub hw: u8,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BitOrder {
    #[default]
    Msb,
    Lsb,
}
