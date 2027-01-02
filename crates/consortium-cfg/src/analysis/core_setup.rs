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

//! Per-core channels, peripherals, logger and cache setup.

use std::collections::{BTreeSet, HashMap};

use consortium_data::config::{McoreName, VisibleCore};

use crate::emit::rust::{debug::DebugLogs, ipc::ShmNode, peripheral::Peripherals};

#[derive(Debug)]
pub struct CoreSetup {
    pub ipc: ShmNode,
    pub(crate) wired: Vec<consortium_data::config::ipc::WiredChannel>,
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

/// The M7 MPU needs naturally aligned power-of-two regions. Split the
/// unaligned Linux pool exactly, without changing the cache policy of gaps.
pub(super) fn rpmsg_mpu(
    setup: &mut ControllerSetup,
    core: VisibleCore,
    table: super::memory_layout::RemoteprocMemoryWindow,
    windows: [consortium_data::config::MemoryRegion; 3],
) -> Result<(), crate::CfgError> {
    let [tx, rx, pool] = windows;
    let invalid =
        || crate::CfgError::Manifest(format!("RPMsg windows exceed the {core} MPU layout"));
    let table_base = u32::try_from(table.origin).map_err(|_| invalid())?;
    let table_size = u32::try_from(table.length).map_err(|_| invalid())?;
    if tx.base + tx.length != rx.base {
        return Err(invalid());
    }
    for (mut base, mut size) in [
        (table_base, table_size),
        (tx.base, tx.length + rx.length),
        (pool.base, pool.length),
    ] {
        while size != 0 {
            let length = if core == VisibleCore::Mcore(McoreName::Cm7) {
                1u32 << base.trailing_zeros().min(size.ilog2())
            } else {
                size
            };
            if !length.is_multiple_of(32) || !base.is_multiple_of(32) || setup.uncached.len() >= 8 {
                return Err(invalid());
            }
            setup.uncached.push((base, length));
            size -= length;
            base = base.checked_add(length).ok_or_else(invalid)?;
        }
    }
    Ok(())
}
