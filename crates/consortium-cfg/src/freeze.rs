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

//! Checks resource claims and assigns stable IDs to the frozen graph.

use std::collections::HashSet;

use consortium_data::config::VisibleCore;

use crate::{
    CfgError,
    diag::{Code, DiagCtxt, Diagnostic, Level},
    ir::{
        DeviceKind, Function, Grant, IrBuilder, Owner, PlatformUser, Reason, Resource, ResourceId,
        ResourceInfo, ResourceKey, Select, SystemIr, WindowSide,
    },
    resolve::{Report, path},
};

pub(crate) fn freeze(builder: IrBuilder, report: &mut Report<'_>) -> Result<SystemIr, CfgError> {
    let mut ir = builder.0;
    let mut has_conflicts = false;
    check_scmi(&ir, &mut |error, primary, secondary| {
        has_conflicts = true;
        report(error, primary, secondary)
    })?;
    ir.resources.sort_by(|a, b| a.key.cmp(&b.key));
    let mut remap = vec![ResourceId(0); ir.resources.len()];
    for (index, resource) in ir.resources.iter().enumerate() {
        let previous = ir
            .index
            .insert(resource.key.clone(), ResourceId(index))
            .expect("each resource was interned");
        remap[previous.0] = ResourceId(index);
        let exclusive = matches!(
            resource.key,
            ResourceKey::Peripheral(_)
                | ResourceKey::DmaChannel(_)
                | ResourceKey::Pad(_)
                | ResourceKey::ExtiLine { .. }
                | ResourceKey::DoorbellChannel { .. }
                | ResourceKey::DoorbellWindow {
                    side: WindowSide::A | WindowSide::B,
                    ..
                }
        ) || matches!(resource.key, ResourceKey::GpioPort(_))
            && ir.target.family != crate::target::Family::Stm32mp2;
        if exclusive && !matches!(resource.info, ResourceInfo::Unknown | ResourceInfo::Error) {
            let mut grants = resource
                .grants
                .iter()
                .filter(|grant| grant.owner != SCMI_OWNER);
            let Some(first) = grants.next() else { continue };
            for other in grants {
                // Multiple links may use the same processor's register window.
                if first.owner == other.owner
                    && (matches!(
                        resource.key,
                        ResourceKey::DoorbellWindow { .. } | ResourceKey::GpioPort(_)
                    ) || first.owner == Owner::Bsp)
                {
                    continue;
                }
                has_conflicts = true;
                let (primary, secondary) = if other.owner == Owner::Bsp {
                    (first, other)
                } else {
                    (other, first)
                };
                report(
                    conflict(&ir.target, resource, secondary, primary),
                    primary.origin.path.clone(),
                    (secondary.owner != Owner::Bsp).then(|| secondary.origin.path.clone()),
                )?;
            }
        }
    }
    for resource in &mut ir.resources {
        match &mut resource.info {
            ResourceInfo::GpioPin { pad, .. } => *pad = remap[pad.0],
            ResourceInfo::Clock(clock) => {
                clock.parent = clock.parent.map(|parent| remap[parent.0]);
                for request in &mut clock.requests {
                    request.source = request.source.map(|source| remap[source.0]);
                }
            }
            _ => {}
        }
    }
    for function in &mut ir.functions {
        function.map_resources(|old| remap[old.0]);
    }
    ir.functions.sort_by_cached_key(Function::sort_key);
    check_memory(&ir, &mut |error, primary, secondary| {
        has_conflicts = true;
        report(error, primary, secondary)
    })?;
    debug_assert!(has_conflicts || ir.verify());
    Ok(ir)
}

const SCMI_OWNER: Owner = Owner::Platform(PlatformUser::ScmiAgent);

/// Check an agent's window, lines and SMT buffers together so one IPC channel
/// gets one diagnostic even when it claims several of those resources.
pub(crate) fn check_scmi(ir: &SystemIr, report: &mut Report<'_>) -> Result<(), CfgError> {
    for function in &ir.functions {
        let Function::ScmiAgent {
            record,
            window,
            channels,
            ..
        } = function
        else {
            continue;
        };
        let agent = &ir.target.database.platform.scmi[*record];
        let mut reported = HashSet::new();
        let mut conflict = |reserved: &str, claimant: &Grant| -> Result<(), CfgError> {
            if claimant.owner == SCMI_OWNER {
                return Ok(());
            }
            let origin = &claimant.origin.path;
            let at = origin.ipc_channel_index().map_or_else(
                || origin.clone(),
                |index| path("ipc").key("channel").index(index).key("doorbell"),
            );
            if reported.insert(at.clone()) {
                report(
                    CfgError::ScmiConflict {
                        resource: reserved.into(),
                        agent: agent.agent.clone(),
                        source_configs: agent.source.clone(),
                    },
                    at,
                    None,
                )?;
            }
            Ok(())
        };
        for id in std::iter::once(window).chain(channels.iter().map(|(line, _)| line)) {
            let resource = &ir[*id];
            let reserved = resource.key.to_string();
            for grant in &resource.grants {
                conflict(&reserved, grant)?;
            }
        }
        // The record's `shmem` is a canonical peripheral offset, like every
        // other window in the memory database, and so are `SharedMemory`
        // resources. Remoteproc origins are addresses as the remote core issues
        // them, so the buffer is compared there through each peripheral alias
        // (on i.MX 95 non-secure `0x4000_0000` and secure `0x5000_0000` reach
        // the same MU SRAM); a chip with no alias addresses it canonically.
        let database = &ir.target.database;
        let mut aliases: Vec<u64> = database
            .peripheral
            .aliases
            .iter()
            .map(|alias| u64::from(alias.address))
            .collect();
        if aliases.is_empty() {
            aliases.push(0);
        }
        for &(_, buffer) in channels {
            let smt = ir.memory(buffer);
            let canonical = u64::from(smt.base);
            let length = u64::from(smt.length);
            for resource in &ir.resources {
                let (start, size, offsets) = match resource.info {
                    ResourceInfo::SharedMemory(memory) => {
                        (u64::from(memory.base), u64::from(memory.length), &[0][..])
                    }
                    ResourceInfo::RemoteprocMemory {
                        origin,
                        length,
                        reserved: true,
                    } => (origin, length, &aliases[..]),
                    _ => continue,
                };
                if size == 0 {
                    continue;
                }
                let end_of_claim = start.saturating_add(size);
                let Some(base) = offsets
                    .iter()
                    .map(|offset| canonical + offset)
                    .find(|&base| start < base + length && base < end_of_claim)
                else {
                    continue;
                };
                let end = base + length;
                let reserved = if base == canonical {
                    format!("SMT buffer at {base:#010x}..{end:#010x}")
                } else {
                    format!("SMT buffer at {base:#010x}..{end:#010x} (canonical {canonical:#010x})")
                };
                for grant in &resource.grants {
                    conflict(&reserved, grant)?;
                }
            }
        }
    }
    Ok(())
}

fn conflict(
    target: &crate::target::Target,
    resource: &Resource,
    first: &Grant,
    second: &Grant,
) -> CfgError {
    let first_path = &first.origin.path;
    let second_path = &second.origin.path;
    match (&resource.key, &resource.info) {
        (ResourceKey::DoorbellChannel { chan, .. }, ResourceInfo::Doorbell { database_index }) => {
            if let (Some(first_party), Some(second_party)) =
                (first_path.key_at(4), second_path.key_at(4))
            {
                return CfgError::DoorbellChannelDuplicate {
                    doorbell: target.database.peripheral.doorbells[*database_index]
                        .name
                        .clone(),
                    channel: *chan,
                    first_party: first_party.into(),
                    second_party: second_party.into(),
                };
            }
        }
        (ResourceKey::Pad(pad), _) => {
            if let Reason::Imported { file, line, node } = &first.origin.reason {
                return CfgError::BspPad {
                    pad: pad.clone(),
                    node: node.clone(),
                    file: file.clone(),
                    line: *line,
                };
            }
            let pin = |path: &crate::source::ManifestPath| {
                Some(format!("{}.{}", path.key_at(1)?, path.key_at(3)?))
            };
            if let (Some(first), Some(second)) = (pin(first_path), pin(second_path)) {
                return CfgError::PinConflict {
                    pad: pad.clone(),
                    first,
                    second,
                };
            }
        }
        _ => {}
    }
    CfgError::ResourceConflict {
        resource: resource.key.to_string(),
    }
}

/// The legacy remoteproc layout checker handles overlap within each firmware
/// layout. Here only shared windows and reserved firmware windows compete.
fn check_memory(ir: &SystemIr, report: &mut Report<'_>) -> Result<(), CfgError> {
    let shared: Vec<_> = ir
        .resources
        .iter()
        .filter_map(|resource| {
            let ResourceInfo::SharedMemory(memory) = resource.info else {
                return None;
            };
            let grant = resource.grants.first()?;
            (grant.owner != SCMI_OWNER).then_some((&grant.origin.path, memory))
        })
        .collect();
    for (index, (a_path, a)) in shared.iter().enumerate() {
        let a_end = a.base + a.length;
        for (b_path, b) in &shared[index + 1..] {
            let b_end = b.base + b.length;
            if a.base < b_end && b.base < a_end {
                report(
                    CfgError::RegionOverlap {
                        a: a_path.to_string(),
                        a_base: a.base,
                        a_end,
                        b: b_path.to_string(),
                        b_base: b.base,
                        b_end,
                    },
                    (*b_path).clone(),
                    Some((*a_path).clone()),
                )?;
            }
        }
    }
    for resource in &ir.resources {
        let ResourceInfo::RemoteprocMemory {
            origin,
            length,
            reserved: true,
        } = resource.info
        else {
            continue;
        };
        let window = &resource.grants[0].origin.path;
        for (shared, memory) in &shared {
            let start = u64::from(memory.base);
            let end = start + u64::from(memory.length);
            if origin < end && start < origin + length {
                report(
                    CfgError::RemoteprocOverlap {
                        window: window.to_string(),
                        shared: shared.to_string(),
                    },
                    window.clone(),
                    Some((*shared).clone()),
                )?;
            }
        }
    }
    Ok(())
}

pub(crate) fn report_unknowns(ir: &SystemIr, dcx: &mut DiagCtxt) {
    let mut missing_pad_map = false;
    let mut missing_core_map = false;
    for resource in &ir.resources {
        if !matches!(resource.info, ResourceInfo::Unknown) {
            continue;
        }
        missing_pad_map |= matches!(resource.key, ResourceKey::Pad(_));
        missing_core_map |= resource.grants.iter().any(|grant| {
            matches!(
                grant.owner,
                Owner::Core(VisibleCore::Mcore(_)) | Owner::Platform(PlatformUser::TimeDriver)
            )
        });
    }
    for (missing, message) in [
        (
            missing_pad_map,
            "some pad routes could not be checked because the chip has no bundled signal map",
        ),
        (
            missing_core_map,
            "some peripherals could not be checked because a controller core has no bundled chip map",
        ),
    ] {
        if missing {
            let mut diagnostic = Diagnostic::error(Code::UNKNOWN_RESOURCE, message);
            diagnostic.level = Level::Note;
            dcx.emit(diagnostic);
        }
    }
}

impl SystemIr {
    /// Verifies the frozen index and the ownership of every function's resources.
    pub fn verify(&self) -> bool {
        if self.index.len() != self.resources.len()
            || !self
                .resources
                .windows(2)
                .all(|pair| pair[0].key < pair[1].key)
            || !self
                .functions
                .windows(2)
                .all(|pair| pair[0].sort_key() <= pair[1].sort_key())
        {
            return false;
        }
        self.resources.iter().enumerate().all(|(index, resource)| {
            (!resource.grants.is_empty() || matches!(resource.info, ResourceInfo::Clock(_)))
                && !matches!(resource.info, ResourceInfo::Error)
                && match &resource.info {
                    ResourceInfo::GpioPin { pad, .. } => self.resource(*pad).is_some_and(|pad| {
                        matches!(pad.key, ResourceKey::Pad(_))
                            && resource.grants.iter().all(|grant| {
                                pad.grants.iter().any(|other| other.owner == grant.owner)
                            })
                    }),
                    ResourceInfo::Clock(clock) => {
                        clock
                            .parent
                            .is_none_or(|parent| self.clock(parent).is_some())
                            && clock.requests.iter().all(|req| {
                                req.source.is_none_or(|source| self.clock(source).is_some())
                            })
                    }
                    _ => true,
                }
                && self.resource_id(&resource.key) == Some(ResourceId(index))
        }) && self
            .functions
            .iter()
            .all(|function| self.verify_function(function))
            && check_memory(self, &mut |error, _, _| Err(error)).is_ok()
    }

    fn verify_function(&self, function: &Function) -> bool {
        let has = |id, owner, kind: fn(&ResourceKey) -> bool| {
            self.resource(id).is_some_and(|resource| {
                kind(&resource.key) && resource.grants.iter().any(|grant| grant.owner == owner)
            })
        };
        let memory = |key: &ResourceKey| matches!(key, ResourceKey::Memory(_));
        let peripheral = |key: &ResourceKey| {
            matches!(key, ResourceKey::Peripheral(_) | ResourceKey::DmaChannel(_))
        };
        let line = |key: &ResourceKey| matches!(key, ResourceKey::DoorbellChannel { .. });
        let window = |key: &ResourceKey| matches!(key, ResourceKey::DoorbellWindow { .. });
        let gpio_pin = |key: &ResourceKey| matches!(key, ResourceKey::GpioPin(_));
        match function {
            Function::Driver(driver) => {
                let Some(owner) = self
                    .resource(driver.instance)
                    .and_then(|resource| resource.grants.first())
                    .map(|grant| grant.owner)
                else {
                    return false;
                };
                matches!(owner, Owner::Core(_))
                    && has(driver.instance, owner, peripheral)
                    && driver
                        .clock
                        .is_none_or(|id| has(id, owner, |key| matches!(key, ResourceKey::Clock(_))))
                    && driver
                        .pins
                        .iter()
                        .all(|(_, pad)| has(*pad, owner, |key| matches!(key, ResourceKey::Pad(_))))
                    && driver.devices.iter().all(|device| match &device.kind {
                        DeviceKind::Spi {
                            cs: Select::Gpio(pin),
                            ..
                        } => has(*pin, owner, gpio_pin),
                        _ => true,
                    })
            }
            Function::Gpio(gpio) => self.resource(gpio.pin).is_some_and(|resource| {
                gpio_pin(&resource.key)
                    && resource.grants.iter().any(|grant| {
                        matches!(grant.owner, Owner::Core(_))
                            && gpio.exti.is_none_or(|exti| {
                                has(exti, grant.owner, |key| {
                                    matches!(key, ResourceKey::ExtiLine { .. })
                                })
                            })
                    })
            }),
            Function::IpcChannel(channel) => channel.endpoints.iter().all(|endpoint| {
                let owner = Owner::Core(endpoint.party.core());
                has(channel.memory, owner, memory)
                    && has(endpoint.window, owner, window)
                    && has(endpoint.data, owner, line)
                    && endpoint.ack.is_none_or(|ack| has(ack, owner, line))
            }),
            Function::Wired {
                core, port, dma, ..
            } => {
                let owner = Owner::Core(*core);
                has(*port, owner, peripheral)
                    && dma.is_none_or(|(channel, region)| {
                        has(channel, owner, peripheral) && has(region, owner, memory)
                    })
            }
            Function::DebugRing {
                core,
                memory: region,
                ..
            } => {
                has(*region, Owner::Core(*core), memory)
                    && has(*region, Owner::Core(VisibleCore::Ap), memory)
            }
            Function::SecureStage { core, regions } => {
                self.remoteproc
                    .get(core)
                    .is_some_and(|layout| layout.secure_stage)
                    && regions
                        .iter()
                        .all(|id| has(*id, Owner::Platform(PlatformUser::SecureStage), memory))
            }
            Function::Remoteproc { core, regions } => regions
                .iter()
                .all(|region| has(*region, Owner::Core(*core), memory)),
            Function::TimeDriver { timer, clock, .. } => {
                let owner = Owner::Platform(PlatformUser::TimeDriver);
                timer.is_none_or(|timer| has(timer, owner, peripheral))
                    && clock
                        .is_none_or(|id| has(id, owner, |key| matches!(key, ResourceKey::Clock(_))))
            }
            Function::ScmiAgent {
                window: registers,
                channels,
                ..
            } => {
                has(*registers, SCMI_OWNER, window)
                    && channels.iter().all(|(doorbell, buffer)| {
                        has(*doorbell, SCMI_OWNER, line) && has(*buffer, SCMI_OWNER, memory)
                    })
            }
        }
    }
}
