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

//! Manifest pin and GPIO settings.

use super::VisibleCore;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
pub enum Pin {
    Pad(String),
    Config(PinAssignment),
}

impl Pin {
    pub fn pad(&self) -> &str {
        match self {
            Self::Pad(pad) => pad,
            Self::Config(config) => &config.pad,
        }
    }

    pub fn config(&self) -> PadConfig {
        match self {
            Self::Pad(_) => PadConfig::default(),
            Self::Config(pin) => pin.electrical,
        }
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PinAssignment {
    pub pad: String,
    #[serde(flatten)]
    pub electrical: PadConfig,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PadConfig {
    pub bias: Option<Bias>,
    pub drive: Option<Drive>,
    pub speed: Option<Speed>,
    pub schmitt: Option<bool>,
    #[serde(default)]
    pub vendor: VendorPadConfig,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VendorPadConfig {
    pub dse: Option<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Bias {
    PullUp,
    PullDown,
    Disable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Drive {
    PushPull,
    OpenDrain,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Speed {
    Low,
    Medium,
    High,
    VeryHigh,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Gpio {
    pub owner: VisibleCore,
    pub name: Option<String>,
    pub mode: Option<GpioMode>,
    #[serde(default)]
    pub active: Polarity,
    pub initial: Option<Initial>,
    pub interrupt: Option<Edge>,
    #[serde(rename = "use")]
    pub use_: Option<GpioUse>,
    #[serde(flatten)]
    pub electrical: PadConfig,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Polarity {
    #[default]
    High,
    Low,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum GpioMode {
    Input,
    Output,
    Flex,
    Analog,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Initial {
    Active,
    Inactive,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Edge {
    Rising,
    Falling,
    Both,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum GpioUse {
    Key(KeyUse),
    Led(LedUse),
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KeyUse {
    pub code: String,
    pub debounce: Option<u32>,
}

/// A GPIO LED uses the pin name, polarity, and initial level.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LedUse {}
