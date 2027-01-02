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

//! Oscillator inputs and their electrical frequency ranges.

use crate::config::OscillatorMode;

use std::ops::RangeInclusive;

pub struct Oscillator {
    pub name: &'static str,
    pub kind: Kind,
}

pub enum Kind {
    External {
        min_hz: u32,
        max_hz: u32,
        default_hz: Option<u32>,
        modes: &'static [OscillatorMode],
    },
    Internal {
        rates: &'static [InternalRate],
        selectable: bool,
    },
    BoardTrimmed {
        min_hz: u32,
        max_hz: u32,
        accuracy: TrimAccuracy,
    },
}

pub struct InternalRate {
    pub freqsel: Option<u8>,
    pub nominal_hz: u32,
    pub min_hz: u32,
    pub max_hz: u32,
}

pub struct TrimAccuracy {
    pub at_hz: u32,
    pub typical_ppm: u32,
    pub max_ppm: u32,
    pub core_voltage_above_mv: u16,
}

impl TrimAccuracy {
    pub fn range(&self, hz: u32) -> Option<RangeInclusive<u32>> {
        if self.at_hz != hz {
            return None;
        }
        let tolerance =
            u32::try_from((u64::from(hz) * u64::from(self.max_ppm)).div_ceil(1_000_000)).ok()?;
        Some(hz.checked_sub(tolerance)?..=hz.checked_add(tolerance)?)
    }
}

const STM_MODES: &[OscillatorMode] = &[
    OscillatorMode::Crystal,
    OscillatorMode::Bypass,
    OscillatorMode::DigitalBypass,
];

const HSE: Oscillator = Oscillator {
    name: "hse",
    kind: Kind::External {
        min_hz: 16_000_000,
        max_hz: 48_000_000,
        default_hz: None,
        modes: STM_MODES,
    },
};
const LSE: Oscillator = Oscillator {
    name: "lse",
    kind: Kind::External {
        min_hz: 32_768,
        max_hz: 32_768,
        default_hz: None,
        modes: STM_MODES,
    },
};

// DS14284 Rev 5 pp. 142–143, DS14634 Rev 3 pp. 118–119, DS14556
// Rev 1 pp. 112–113. The LSI range is over the full temperature interval.
const HSI: Oscillator = Oscillator {
    name: "hsi",
    kind: Kind::Internal {
        rates: &[InternalRate {
            freqsel: None,
            nominal_hz: 64_000_000,
            min_hz: 63_680_000,
            max_hz: 64_320_000,
        }],
        selectable: false,
    },
};
const LSI: Oscillator = Oscillator {
    name: "lsi",
    kind: Kind::Internal {
        rates: &[InternalRate {
            freqsel: None,
            nominal_hz: 32_000,
            min_hz: 28_800,
            max_hz: 33_600,
        }],
        selectable: false,
    },
};
const MSI_4: InternalRate = InternalRate {
    freqsel: Some(0),
    nominal_hz: 4_000_000,
    min_hz: 3_956_000,
    max_hz: 4_044_000,
};
const MSI_16: InternalRate = InternalRate {
    freqsel: Some(1),
    nominal_hz: 16_000_000,
    min_hz: 15_824_000,
    max_hz: 16_176_000,
};

const STM32MP21: &[Oscillator] = &[
    HSE,
    LSE,
    HSI,
    LSI,
    Oscillator {
        name: "msi",
        kind: Kind::Internal {
            rates: &[InternalRate {
                freqsel: None,
                ..MSI_16
            }],
            selectable: false,
        },
    },
];

const STM32MP23_MP25: &[Oscillator] = &[
    HSE,
    LSE,
    HSI,
    LSI,
    Oscillator {
        name: "msi",
        kind: Kind::Internal {
            rates: &[MSI_4, MSI_16],
            selectable: true,
        },
    },
];

const OSC24M: Oscillator = Oscillator {
    name: "osc_24m",
    kind: Kind::External {
        min_hz: 24_000_000,
        max_hz: 24_000_000,
        default_hz: Some(24_000_000),
        modes: &[],
    },
};
const OSC32K: Oscillator = Oscillator {
    name: "osc_32k",
    kind: Kind::External {
        min_hz: 32_768,
        max_hz: 32_768,
        default_hz: None,
        modes: &[],
    },
};

const fn fro(at_hz: u32, max_ppm: u32) -> Oscillator {
    Oscillator {
        name: "fro",
        kind: Kind::BoardTrimmed {
            min_hz: 200_000_000,
            max_hz: 400_000_000,
            accuracy: TrimAccuracy {
                at_hz,
                typical_ppm: 20_000,
                max_ppm,
                core_voltage_above_mv: 700,
            },
        },
    }
}

// IMX93IEC Rev. 7 p. 20, IMX95IEC Rev. 8 pp. 28, 30, IMX952IEC
// Rev. 4 pp. 23–24, IMX91CEC Rev. 5 §4.1.6.1. FRO accuracy is conditional on the
// listed trim point. i.MX 937 has no public data sheet: its two crystals come from
// NXP's clock driver, and its FRO is left out because no accuracy is stated.
const IMX91: &[Oscillator] = &[OSC24M, OSC32K];
const IMX93: &[Oscillator] = &[OSC24M, OSC32K];
const IMX937: &[Oscillator] = &[OSC24M, OSC32K];
const IMX95: &[Oscillator] = &[OSC24M, OSC32K, fro(400_000_000, 40_000)];
const IMX952: &[Oscillator] = &[OSC24M, OSC32K, fro(256_000_000, 60_000)];

pub fn for_die(die: &str) -> &'static [Oscillator] {
    match die {
        "STM32MP21" => STM32MP21,
        "STM32MP23" | "STM32MP25" => STM32MP23_MP25,
        "MIMX91" => IMX91,
        "MIMX93" => IMX93,
        "MIMX937" => IMX937,
        "MIMX95" => IMX95,
        "MIMX952" => IMX952,
        _ => &[],
    }
}
