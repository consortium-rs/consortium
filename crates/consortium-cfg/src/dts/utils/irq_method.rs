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

/// Represents the interrupt trigger method (trigger type and level/edge specifiers).
///
/// The values assigned to each variant match the standard Linux kernel device tree
/// bindings (`dt-bindings/interrupt-controller/irq.h`) for seamless DTS generation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, Default)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum IrqMethod {
    /// Unspecified or default interrupt trigger configuration.
    #[default]
    None = 0,

    /// Edge-triggered interrupt, active on the rising edge.
    ///
    /// - Linux/GIC: `IRQ_TYPE_EDGE_RISING`
    /// - MCU/NVIC: Rising edge trigger
    EdgeRising = 1,

    /// Edge-triggered interrupt, active on the falling edge.
    ///
    /// - Linux/GIC: `IRQ_TYPE_EDGE_FALLING`
    /// - MCU/NVIC: Falling edge trigger
    EdgeFalling = 2,

    /// Edge-triggered interrupt, active on both rising and falling edges.
    ///
    /// - Linux/GIC: `IRQ_TYPE_EDGE_BOTH`
    /// - MCU/NVIC: Both edges trigger
    EdgeBoth = 3,

    /// Level-sensitive interrupt, active when the signal is high.
    ///
    /// - Linux/GIC: `IRQ_TYPE_LEVEL_HIGH` (Common for GIC SPIs)
    /// - MCU/NVIC: High level detection
    LevelHigh = 4,

    /// Level-sensitive interrupt, active when the signal is low.
    ///
    /// - Linux/GIC: `IRQ_TYPE_LEVEL_LOW`
    /// - MCU/NVIC: Low level detection
    LevelLow = 8,
}
