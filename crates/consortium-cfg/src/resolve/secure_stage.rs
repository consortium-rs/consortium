// Copyright 2026-2027 Ethan Wu
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// SPDX-License-Identifier: Apache-2.0

//! i.MX 93 secure-stage TCM reservations and TRDC block validation.

use std::collections::{BTreeMap, BTreeSet};

use consortium_data::chipmap::ChipMap;
use consortium_data::{
    config::{Party, VisibleCore},
    database::{ChipDatabase, DoorbellWindow},
};

use crate::{
    CfgError,
    analysis::{
        memory_alias,
        memory_layout::{
            LinkerRegionAttributes, LinkerSectionBinding, RemoteprocMemoryWindow,
            RemoteprocNamedRegion,
        },
        peripheral_alias,
    },
    ir::{
        Function, Owner, PlatformUser, Resource, ResourceInfo, ResourceKey, SystemIr, WindowSide,
    },
    source::ManifestPath,
};

use super::Report;

const STAGE: Owner = Owner::Platform(PlatformUser::SecureStage);

fn tcm_window(database: &ChipDatabase, name: &str, blocks: u32) -> RemoteprocMemoryWindow {
    let memory = database
        .platform
        .trdc
        .iter()
        .flat_map(|trdc| &trdc.mbcs)
        .flat_map(|mbc| &mbc.memories)
        .find(|memory| memory.name == name)
        .expect("i.MX 93 TRDC geometry includes both TCM windows");
    RemoteprocMemoryWindow {
        origin: u64::from(memory.base),
        length: u64::from(blocks * memory.block_size),
        reserve: false,
    }
}

pub(super) fn code_window(database: &ChipDatabase) -> RemoteprocMemoryWindow {
    tcm_window(database, "code_tcm", 2)
}

/// FRDM P7 (2026-12-21). Grant only the two ranges that survived both the
/// per-block scan and a full Linux stop/start. Block 30 holds Linux's table.
pub(crate) fn system_ram(database: &ChipDatabase) -> [RemoteprocMemoryWindow; 2] {
    let block = tcm_window(database, "system_tcm", 1);
    [3..15, 20..29].map(|range| RemoteprocMemoryWindow {
        origin: block.origin + range.start * block.length,
        length: (range.end - range.start) * block.length,
        reserve: false,
    })
}

pub(super) fn is_stage_region(name: &str) -> bool {
    matches!(name, "S_CODE" | "S_RAM")
}

pub(super) fn regions(database: &ChipDatabase) -> [RemoteprocNamedRegion; 2] {
    let keep = |output: &str, inputs: &[&str], after: &str| LinkerSectionBinding {
        output: output.into(),
        inputs: inputs.iter().map(|input| (*input).into()).collect(),
        keep: true,
        insert_after: after.into(),
    };
    [
        RemoteprocNamedRegion {
            name: "S_CODE".into(),
            attributes: LinkerRegionAttributes::new(true, false, true),
            window: code_window(database),
            sections: vec![
                keep(
                    ".interrupts",
                    &[".s0_vectors", ".s1_text", ".s2_ops"],
                    ".rodata",
                ),
                keep(".nsc", &[".nsc", ".nsc.*"], ".interrupts"),
            ],
        },
        RemoteprocNamedRegion {
            name: "S_RAM".into(),
            attributes: LinkerRegionAttributes::new(true, true, false),
            window: tcm_window(database, "system_tcm", 1),
            // The CMSE services' counts, below the secure stack. Inserted after
            // `.got`, the last output section in cortex-m-rt's `link.x`: after
            // `.data`, `.gnu.sgstubs`, `.bss` or `.uninit`, a `SYMBOL = .;` that
            // follows would take this section's end in `S_RAM`. After `.bss` it made
            // `__ebss` the end of `.s_state`, below `__sbss`, so `Reset`'s zeroing
            // loop ran off the end of RAM (FRDM-IMX93, 2026-12-21).
            sections: vec![keep(".s_state", &[".s3_state"], ".got")],
        },
    ]
}

/// Validate the resources after legalization has added GPIO ports and the time
/// driver. Each checker port is distinct, even when two ports cover the same
/// physical range (as with the OCRAM read and write ports).
pub(crate) fn check(
    ir: &SystemIr,
    report: &mut Report<'_>,
) -> Result<Vec<(CfgError, ManifestPath)>, CfgError> {
    let Some(core) = ir.functions().iter().find_map(|function| match function {
        Function::SecureStage { core, .. } => Some(*core),
        _ => None,
    }) else {
        return Ok(Vec::new());
    };
    let map = ir
        .target()
        .chipmap(core)?
        .expect("i.MX 93 has a CM33 chip map");
    let database = &ir.target().database;
    let ram = system_ram(database);
    let protected_registers: Vec<_> = database
        .platform
        .trdc
        .iter()
        .map(|trdc| trdc.base)
        .chain(
            ["CCM_CTRL", "AUDIOPLL", "IOMUXC1"]
                .into_iter()
                .filter_map(|name| map.peripheral(name).map(|peripheral| peripheral.base)),
        )
        .collect();
    let mut prior = BTreeMap::<_, Vec<usize>>::new();
    let mut conflicts = BTreeSet::new();
    let mut warnings = Vec::new();

    for (index, resource) in ir.resources().iter().enumerate() {
        let Some(window) = address(database, map, resource) else {
            continue;
        };
        let current = resource.grants.iter().find(|grant| {
            let owner = owner_on_core(grant.owner, core);
            owner == Owner::Core(core) || owner == STAGE
        });
        let banks = database.platform.trdc.iter().flat_map(|trdc| {
            trdc.mbcs.iter().flat_map(move |mbc| {
                mbc.memories
                    .iter()
                    .map(move |memory| (trdc, mbc.index, memory))
            })
        });
        let mut covered = false;
        let mut resume_domains = BTreeSet::new();
        for (trdc, mbc, memory) in banks {
            let Some(blocks) = window.and_then(|(base, length)| memory.blocks_for(base, length))
            else {
                continue;
            };
            // A custom region must not silently reopen a restart-sensitive block.
            if memory.name == "system_tcm"
                && current.is_some_and(|grant| grant.owner == Owner::Core(core))
                && !ram.iter().any(|bank| {
                    window.is_some_and(|(base, len)| bank.contains(base.into(), len.into()))
                })
            {
                continue;
            }
            // TRDC must remain secure, CCM is exposed read-only, and pad
            // access stays behind the IOMUXC service.
            if current.is_some()
                && protected_registers.iter().any(|&base| {
                    memory
                        .blocks_for(base, 1)
                        .is_some_and(|reserved| blocks.contains(reserved.start()))
                })
            {
                continue;
            }
            covered = true;
            if trdc.reinitialized_on_resume {
                resume_domains.insert(trdc.power_domain.as_str());
            }
            for block in blocks {
                let previous = prior
                    .entry((trdc.base, mbc, memory.port, memory.did, block))
                    .or_default();
                for &other_index in previous.iter() {
                    let other = &ir.resources()[other_index];
                    let Some((primary, secondary)) = different_owners(resource, other, core) else {
                        continue;
                    };
                    if conflicts.insert((index, other_index)) {
                        report(
                            CfgError::SecureStageConflict {
                                first: resource.key.to_string(),
                                second: other.key.to_string(),
                                controller: trdc.name.clone(),
                                memory: memory.name.clone(),
                                block,
                            },
                            primary,
                            Some(secondary),
                        )?;
                    }
                }
                previous.push(index);
            }
        }
        if let Some(grant) = current {
            let at = grant.origin.path.clone();
            if !covered {
                report(
                    CfgError::SecureStageUnmapped {
                        resource: resource.key.to_string(),
                    },
                    at,
                    None,
                )?;
            } else {
                for domain in resume_domains {
                    warnings.push((
                        CfgError::SecureStageSuspend {
                            resource: resource.key.to_string(),
                            domain: domain.into(),
                        },
                        at.clone(),
                    ));
                }
            }
        }
    }
    Ok(warnings)
}

fn owner_on_core(owner: Owner, core: VisibleCore) -> Owner {
    match owner {
        Owner::Platform(PlatformUser::TimeDriver) => Owner::Core(core),
        _ => owner,
    }
}

fn different_owners(
    resource: &Resource,
    other: &Resource,
    core: VisibleCore,
) -> Option<(ManifestPath, ManifestPath)> {
    let firmware = |owner| owner == Owner::Core(core) || owner == STAGE;
    let firmware_grant = |resource: &Resource| {
        resource
            .grants
            .iter()
            .find(|grant| firmware(owner_on_core(grant.owner, core)))
            .map(|grant| grant.origin.path.clone())
    };
    let first = firmware_grant(resource);
    let second = firmware_grant(other);
    let has_extra_owner = |resource: &Resource, other: &Resource| {
        resource.grants.iter().any(|grant| {
            let owner = owner_on_core(grant.owner, core);
            !other
                .grants
                .iter()
                .any(|grant| owner_on_core(grant.owner, core) == owner)
        })
    };
    // Equal owner sets may share a block. A shared resource carries both
    // grants, so neither endpoint constitutes a separate conflicting claim.
    if (first.is_none() && second.is_none())
        || (!has_extra_owner(resource, other) && !has_extra_owner(other, resource))
    {
        return None;
    }
    Some(match first {
        Some(first) => (first, other.grants[0].origin.path.clone()),
        None => (
            second.expect("one firmware claim"),
            resource.grants[0].origin.path.clone(),
        ),
    })
}

/// Outer `None` means the resource has no address (for example a pad or line).
/// Inner `None` means an address-bearing resource could not be resolved.
pub(crate) fn address(
    database: &ChipDatabase,
    map: &ChipMap,
    resource: &Resource,
) -> Option<Option<(u32, u32)>> {
    let window = match (&resource.key, &resource.info) {
        (_, ResourceInfo::RemoteprocMemory { origin, length, .. }) => {
            u32::try_from(*origin).ok().zip(u32::try_from(*length).ok())
        }
        (_, ResourceInfo::SharedMemory(memory)) => memory
            .base
            .checked_add(memory_alias(database, memory.base, false))
            .map(|base| (base, memory.length)),
        (ResourceKey::Peripheral(name) | ResourceKey::GpioPort(name), _) => {
            map.peripheral(name).map(|entry| (entry.base, 1))
        }
        (ResourceKey::DmaChannel(name), _) => map
            .edma_channel(name)
            .and_then(|channel| map.peripheral(channel.controller))
            .or_else(|| map.peripheral(name))
            .map(|entry| (entry.base, 1)),
        (ResourceKey::DoorbellWindow { side, .. }, ResourceInfo::Doorbell { database_index }) => {
            let bell = &database.peripheral.doorbells[*database_index];
            bell.parties
                .iter()
                .find(|party| match side {
                    WindowSide::A => party.window == DoorbellWindow::A,
                    WindowSide::B => party.window == DoorbellWindow::B,
                    WindowSide::Shared => !matches!(party.core, Party::Mcore { secure: true, .. }),
                })
                .and_then(|party| party.memory.checked_add(peripheral_alias(database, false)))
                .map(|base| (base, bell.window_length.unwrap_or(bell.length)))
        }
        _ => return None,
    };
    Some(window)
}
