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

/// An `[executor.<name>]` entry: an Embassy `InterruptExecutor` on a controller
/// core (SUP-D2).
///
/// The executor runs its tasks from the vector of `interrupt`, which it pends in
/// software, so tasks spawned on it preempt the thread-mode executor and any
/// vector of lower priority. Generated code owns the vector and the priority; the
/// firmware starts the executor and spawns onto it:
///
/// ```toml
/// [executor.fast]
/// core = "cm33"
/// interrupt = "SPI8"
/// priority = 0x40
/// ```
///
/// `interrupt` must be a direct NVIC line of `core` that nothing else uses: pick
/// the line of a peripheral no core owns.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Executor {
    /// The controller core that runs the executor (e.g. `cm33`).
    pub core: VisibleCore,
    /// The interrupt the executor runs from, named as the core's chip map and
    /// the PAC's `Interrupt` enum name it (e.g. `SPI8`, `LPUART8`).
    pub interrupt: String,
    /// The line's NVIC priority byte, as `nvic::set_priority` takes it: lower
    /// is more urgent, and only the core's implemented high bits count.
    /// Generated driver, doorbell and time-driver vectors use `0x80`.
    pub priority: u8,
}
