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

use super::VisibleCore;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
pub enum PeripheralClock {
    Hertz(u32),
    Options(ClockOptions),
}

impl PeripheralClock {
    pub fn options(&self) -> ClockOptions {
        match self {
            Self::Hertz(rate) => ClockOptions {
                rate: Some(*rate),
                ..ClockOptions::default()
            },
            Self::Options(options) => options.clone(),
        }
    }

    pub fn requested_rate(&self) -> Option<u32> {
        match self {
            Self::Hertz(rate) => Some(*rate),
            Self::Options(options) => options.rate,
        }
    }
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClockOptions {
    pub rate: Option<u32>,
    pub source: Option<String>,
    pub expect: Option<u32>,
    pub tolerance: Option<u32>,
    pub check: Option<bool>,
}

/// Board clock settings and expectations in the target clock tree.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClockNode {
    pub rate: Option<u32>,
    pub mode: Option<OscillatorMode>,
    pub freqsel: Option<u8>,
    pub expect: Option<u32>,
    pub tolerance: Option<u32>,
    pub check: Option<bool>,
    pub owner: Option<VisibleCore>,
    pub source: Option<String>,
    pub div: Option<u32>,
    pub prediv: Option<u16>,
    pub findiv: Option<u8>,
    pub frefdiv: Option<u8>,
    pub fbdiv: Option<u16>,
    pub frac: Option<u32>,
    pub postdiv1: Option<u8>,
    pub postdiv2: Option<u8>,
    pub mfi: Option<u16>,
    pub mfn: Option<i32>,
    pub mfd: Option<u32>,
    pub rdiv: Option<u8>,
    pub odiv: Option<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OscillatorMode {
    Crystal,
    Bypass,
    DigitalBypass,
}
