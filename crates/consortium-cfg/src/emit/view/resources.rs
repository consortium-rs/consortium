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

use super::{grant_json, issues, owner};
use crate::{
    diag::{Diagnostic, Level},
    emit::resources::{kind, name},
    ir::{Owner, SystemIr},
};
use consortium_data::config::VisibleCore;
use serde_json::{Value, json};
use std::{collections::BTreeMap, path::Path};

pub(super) fn grid(ir: &SystemIr, diagnostics: &[Diagnostic], linux: Option<&Path>) -> Value {
    let t = ir.target();
    let mut cores = vec![VisibleCore::Ap];
    for cp in &t.database.cp {
        if let Ok(c) = cp.name.parse()
            && !cores.contains(&c)
        {
            cores.push(c)
        }
    }
    let mut keys = BTreeMap::new();
    for r in ir.resources() {
        keys.insert((kind(&r.key), name(&r.key)), Some(r));
        for grant in &r.grants {
            if let Owner::Core(c) = grant.owner
                && !cores.contains(&c)
            {
                cores.push(c)
            }
        }
    }
    let mut columns: Vec<_> = cores.iter().map(ToString::to_string).collect();
    columns.extend(["platform".to_owned(), "board".to_owned()]);
    let maps: Vec<_> = cores.iter().map(|c| t.chipmap(*c).ok().flatten()).collect();
    for map in maps.iter().flatten() {
        for p in map.peripheral_entries() {
            let kind = if p.kind() == "dma_channel" {
                "dma"
            } else {
                "peripheral"
            };
            keys.entry((kind, p.name.clone())).or_default();
        }
    }
    let mut rows = Vec::new();
    for ((kind, name), resource) in keys {
        let grants = resource.map_or(&[][..], |r| &r.grants[..]);
        let mut cells = Vec::new();
        let reserved = grants.iter().any(|g| matches!(g.owner, Owner::Platform(_)));
        for (i, column) in columns.iter().enumerate() {
            let mut claims = Vec::new();
            let mut problems = Vec::new();
            for g in grants.iter().filter(|g| owner(g.owner) == *column) {
                claims.push(grant_json(g, linux));
                problems.extend(issues(&g.origin.path, diagnostics));
            }
            problems.sort_unstable();
            problems.dedup();
            let state = if problems
                .iter()
                .any(|&i| diagnostics[i].level == Level::Error)
            {
                "error"
            } else if reserved && (claims.is_empty() || column == "platform") {
                "reserved"
            } else if !claims.is_empty() {
                "owner"
            } else if let Some(Some(map)) = maps.get(i)
                && matches!(kind, "peripheral" | "dma" | "gpio-port")
            {
                if map.contains_peripheral(&name) || map.edma_channel(&name).is_some() {
                    "available"
                } else {
                    "unreachable"
                }
            } else {
                "unknown"
            };
            cells.push(json!({"state":state,"grants":claims,"diagnostics":problems}));
        }
        rows.push(json!({"kind":kind,"name":name,"claimed":!grants.is_empty(),"cells":cells}));
    }
    rows.sort_by_key(|row| row["claimed"] != true);
    json!({"columns":columns,"rows":rows})
}
