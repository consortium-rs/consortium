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

//! Connect the resolved board edits to the same grants used by validation.
use std::collections::{BTreeMap, BTreeSet};

use super::{BaseTree, address, existing_reserved_ranges, physical_reg};
use crate::{
    Frozen,
    analysis::LinuxLayout,
    config::board::BootDefaults,
    dts::{File, PropValue, utils::edit},
    ir::{Owner, Reason, ResourceInfo, ResourceKey},
};
use serde_json::json;

// A remoteproc grant has a logical manifest path even when all or some
// fields came from the chip database. Record the actual overrides separately.
fn memory_input(frozen: &Frozen, path: &crate::source::ManifestPath) -> serde_json::Value {
    let core = path.key_at(1).unwrap_or_default();
    let part = path.key_at(2).unwrap_or_default();
    if part == "regions" {
        return json!("declared");
    }
    let window = frozen
        .manifest()
        .remoteproc
        .get(core)
        .and_then(|overrides| match part {
            "vector" => Some(&overrides.vector),
            "flash" => Some(&overrides.flash),
            "ram" => Some(&overrides.ram),
            "shmem" => Some(&overrides.shmem),
            _ => None,
        });
    json!({
        "chip_defaults":frozen.target().database.name,
        "overrides":window,
    })
}

pub(super) fn report(
    base: &BaseTree,
    board: &File,
    edits: &File,
    layout: &LinuxLayout,
    frozen: Option<&Frozen>,
) -> String {
    let resources = frozen.map_or(&[][..], |f| f.ir().resources());
    let mut grants = BTreeMap::new();
    let mut memory = Vec::new();
    for resource in resources {
        let key = resource.key.to_string();
        let window = match &resource.info {
            ResourceInfo::SharedMemory(region) => frozen.map(|f| {
                let alias = crate::analysis::memory_alias(&f.target().database, region.base, false);
                (
                    u64::from(region.base) + u64::from(alias),
                    u64::from(region.length),
                )
            }),
            ResourceInfo::RemoteprocMemory {
                origin,
                length,
                reserved: true,
            } => Some((*origin, *length)),
            _ => None,
        };
        if let Some((start, len)) = window {
            memory.push((start, start.saturating_add(len), key.clone()));
        }
        let mut entries = Vec::new();
        for grant in &resource.grants {
            let reason = match &grant.origin.reason {
                Reason::Declared
                    if matches!(resource.info, ResourceInfo::RemoteprocMemory { .. }) =>
                {
                    memory_input(
                        frozen.expect("grants come from the frozen IR"),
                        &grant.origin.path,
                    )
                }
                Reason::Declared => json!("declared"),
                Reason::Generated { by } => json!({"generated_by":format!("{by:?}")}),
                Reason::Implied { by } => json!({"implied_by":by.to_string()}),
                Reason::Imported { file, line, node } => {
                    json!({"file":file.strip_prefix(&base.linux).unwrap_or(file),"line":line,"node":node})
                }
            };
            let owner = match grant.owner {
                Owner::Core(core) => core.to_string(),
                Owner::Bsp => "BSP".into(),
                Owner::Platform(by) => format!("{by:?}"),
            };
            entries.push(json!({
                "owner":owner,
                "access":format!("{:?}",grant.access),
                "path":grant.origin.path.to_string(),
                "reason":reason,
            }));
        }
        if !entries.is_empty() {
            grants.insert(key, entries);
        }
    }
    let intersect = |start: u64, len: u64| {
        memory
            .iter()
            .filter(move |(a, b, _)| *a < start.saturating_add(len) && start < *b)
            .map(|(_, _, key)| key.clone())
            .collect::<BTreeSet<_>>()
    };
    let mut disabled = BTreeMap::new();
    for change in edit::overlays(edits) {
        if !matches!(change.get_property("status").and_then(|p|p.value.as_ref()),Some(PropValue::Strings(s)) if s==&["disabled"])
        {
            continue;
        }
        let Some(path) = base.resolved.path(&change.target) else {
            continue;
        };
        let Some(node) = base.resolved.node(&change.target) else {
            continue;
        };
        let mut causes = BTreeSet::new();
        for addr in address::register_addresses(&base.resolved, &path, node) {
            if let Some(keys) = layout.ownership.disabled.get(&addr) {
                causes.extend(keys.iter().map(ToString::to_string));
            }
        }
        if let Some((addr, len)) = physical_reg(Some(&base.resolved), &path, node) {
            if node.compatible_contains("mmio-sram") {
                causes.extend(intersect(addr, len));
            }
            for (name, device) in &layout.uio.devices {
                if device
                    .mmap
                    .iter()
                    .any(|&(start, _)| u64::from(start) == addr)
                {
                    for r in resources {
                        if let ResourceKey::DoorbellWindow { block, .. } = &r.key
                            && block.eq_ignore_ascii_case(name)
                        {
                            causes.insert(r.key.to_string());
                        }
                    }
                }
            }
        }
        disabled.insert(path, causes);
    }
    let mut reservations = BTreeMap::new();
    for r in existing_reserved_ranges(std::slice::from_ref(board)) {
        let inputs = intersect(r.base, r.length);
        let existing = base.resolved.node(&r.reference).is_some();
        reservations.insert(
            r.path,
            json!({
                "base":format!("{:#x}",r.base),
                "length":format!("{:#x}",r.length),
                "from_board":existing,
                "resources":inputs
            }),
        );
    }
    let boot = base.preset.map(|p| match p.boot {
        BootDefaults::OpTee(stem) => json!({"op_tee":stem}),
        BootDefaults::SystemManager(path) => json!({"system_manager":path}),
        BootDefaults::SecureStage => json!({"secure_stage":true}),
        BootDefaults::LinuxOnly => json!({"linux_only":true}),
    });
    let mut cores = BTreeMap::new();
    for remote in layout.memory.remoteproc.values() {
        let compatible = &remote.compatible;
        let target =
            super::find_compatible_target(std::slice::from_ref(board), compatible, base.preset)
                .and_then(|target| base.resolved.path(&target));
        cores.insert(
            remote.core.to_string(),
            json!({
                "target":target,"secure_stage":remote.secure_stage,
            }),
        );
    }
    let report = json!({
        "board":base.board.entry,
        "source":base.source.strip_prefix(&base.linux).unwrap_or(&base.source),
        "boot_defaults":boot,
        "remoteproc":cores,
        "grants":grants,
        "disabled":disabled,
        "reservations":reservations,
        "memreserve":base.mem_reserves.iter().map(|r|json!({"address":r.address,"size":r.size})).collect::<Vec<_>>()
    });
    format!("{report:#}\n")
}
