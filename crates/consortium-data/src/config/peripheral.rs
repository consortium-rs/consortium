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

use std::collections::{BTreeMap, HashMap};

use super::{BusDevice, PeripheralClock, Pin, VisibleCore};

/// A `[peripheral.<name>]` entry: the ownership and pinout of one peripheral.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Peripheral {
    /// Core that owns this peripheral (e.g. `ap`, `cm33`).
    pub owner: VisibleCore,
    /// Whether the peripheral lives in the secure domain.
    #[serde(default)]
    pub secure: bool,
    /// Bus frequency in Hz, for peripherals that need one (e.g. an I2C bus
    /// clock). Ignored by peripherals without a configurable rate, such as GPIO.
    #[serde(default)]
    pub frequency: Option<u32>,
    /// Input/functional clock in Hz feeding the peripheral, used to derive
    /// dividers (e.g. an I2C instance's kernel clock). Required for generated
    /// I2C bring-up; ignored by GPIO.
    #[serde(default)]
    pub clock: Option<PeripheralClock>,
    /// Legacy I2C bus rate on an I3C controller.
    pub i2c_frequency: Option<u32>,
    pub scl_rising_time_ns: Option<u32>,
    pub scl_falling_time_ns: Option<u32>,
    pub swap_rx_tx: Option<bool>,
    /// RS-485 assertion and deassertion delays in milliseconds.
    pub rs485_rts_delay: Option<[u32; 2]>,
    /// Watchdog boot timeout in seconds.
    pub timeout: Option<u32>,
    pub function: Option<TimerFunction>,
    /// Named ADC or DAC channel indices.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub channel: BTreeMap<String, u8>,
    #[serde(default)]
    pub pin: HashMap<String, Pin>,
    #[serde(default)]
    pub device: HashMap<String, BusDevice>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TimerFunction {
    Pwm,
    Capture,
    Encoder,
    OnePulse,
}
