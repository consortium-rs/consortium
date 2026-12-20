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

//! Per-core channels, peripherals, logger and cache setup.

use std::collections::{BTreeSet, HashMap};

use consortium_data::config::{McoreName, VisibleCore};

use crate::emit::rust::{debug::DebugLogs, ipc::ShmNode, peripheral::Peripherals};

#[derive(Debug)]
pub struct CoreSetup {
    pub ipc: ShmNode,
    pub debug: DebugLogs,
    pub peripherals: Peripherals,
    pub(crate) core_peripherals: HashMap<VisibleCore, Vec<String>>,
    pub(crate) controllers: HashMap<VisibleCore, ControllerSetup>,
    pub(crate) time_drivers: HashMap<VisibleCore, crate::emit::rust::time::TimeBase>,
    /// Each controller core's `[executor.*]` entries, in name order (SUP-D2).
    pub(crate) executors: HashMap<VisibleCore, Vec<crate::emit::rust::executor::Executor>>,
}

#[derive(Debug, Default)]
pub(crate) struct ControllerSetup {
    pub(crate) uncached: Vec<(u32, u32)>,
    pub(crate) enable_dcache: bool,
}

pub(crate) fn controllers(ipc: &ShmNode) -> HashMap<VisibleCore, ControllerSetup> {
    let mut by_core = HashMap::<VisibleCore, ControllerSetup>::new();
    let mut seen = HashMap::<VisibleCore, BTreeSet<u32>>::new();
    for channel in ipc.transceivers() {
        for core in [channel.channel_primary.0, channel.channel_secondary.0] {
            let VisibleCore::Mcore(name) = core else {
                continue;
            };
            let setup = by_core.entry(core).or_default();
            if channel.region.cache {
                setup.enable_dcache |= name == McoreName::Cm7;
            } else if name != McoreName::Cm0p
                && let Some(&base) = channel.region.address.cp.get(&core)
                && seen.entry(core).or_default().insert(base)
            {
                setup.uncached.push((base, channel.region.length));
            }
        }
    }
    by_core
}
