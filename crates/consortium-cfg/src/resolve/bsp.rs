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

//! Imports pads referenced by enabled BSP pinctrl consumers.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

use crate::dts::{Cell, Node, PropValue, resolve::ResolvedTree};
use consortium_data::signal::Mux;

use crate::{
    CfgError,
    ir::{Access, Grant, IrBuilder, Origin, Owner, Reason, ResourceInfo, ResourceKey},
    target::Family,
};

use super::path;

pub(crate) fn import(ir: &mut IrBuilder) -> Result<(), CfgError> {
    let Some(base) = ir.0.target.base.as_ref().map(Arc::clone) else {
        return Ok(());
    };
    let mut mux_pads = BTreeMap::new();
    for route in
        ir.0.target
            .signals()?
            .into_iter()
            .flat_map(|map| map.signals())
    {
        if let Mux::Iomuxc {
            mux_register,
            config_register,
            ..
        } = route.mux
        {
            // fsl,pins supplies offsets within the IOMUXC register block.
            mux_pads.insert(
                (mux_register & 0xfff, config_register & 0xfff),
                route.pad.as_str(),
            );
        }
    }
    let tree = base.resolved();
    let phandles = phandles(tree);
    let ownership = crate::emit::linux::ownership::Ownership::from_ir(&ir.0)?;
    let mut claims = BTreeMap::new();
    walk_enabled(tree.root(), "/", &mut |consumer, consumer_path| {
        for property in &consumer.properties {
            if !property
                .name
                .strip_prefix("pinctrl-")
                .is_some_and(|index| index.parse::<u32>().is_ok())
            {
                continue;
            }
            let Some(value) = &property.value else {
                continue;
            };
            // Skip this consumer only. Another enabled device can still
            // reference the same group and must retain its claim.
            if ownership.releases_pins(tree, consumer_path, consumer) {
                return;
            }
            for group in groups(value, tree, &phandles) {
                let label = group.labels.first().map(String::as_str);
                let mut pads = BTreeSet::new();
                walk(group, "/", &mut |node, _| {
                    for property in &node.properties {
                        match (
                            ir.0.target.family,
                            property.name.as_str(),
                            property.value.as_ref(),
                        ) {
                            (Family::Stm32mp2, "pinmux", Some(value)) => {
                                for cell in cells(value) {
                                    if let Some(pad) = st_pad(cell) {
                                        pads.insert(pad);
                                    }
                                }
                            }
                            (Family::Imx93 | Family::Imx95, "fsl,pins", Some(value)) => {
                                // Each row has five mux cells and one pad-control cell.
                                for row in cells(value).chunks_exact(6) {
                                    if let (Cell::Number(mux), Cell::Number(config)) =
                                        (row[0], row[1])
                                        && let (Ok(mux), Ok(config)) =
                                            (u32::try_from(*mux), u32::try_from(*config))
                                        && let Some(pad) = mux_pads.get(&(mux, config))
                                    {
                                        pads.insert((*pad).to_owned());
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                });
                for pad in pads {
                    claims.entry(pad).or_insert_with(|| {
                        let (file, line) = base.definition_location(label);
                        (file, line, consumer_path.to_owned())
                    });
                }
            }
        }
    });
    for (pad, (file, line, node)) in claims {
        ir.claim(
            ResourceKey::Pad(pad),
            ResourceInfo::Intrinsic,
            Grant {
                owner: Owner::Bsp,
                access: Access::Rw,
                origin: Origin {
                    path: path("dts").key("base"),
                    reason: Reason::Imported { file, line, node },
                },
            },
        );
    }
    Ok(())
}

pub(crate) fn phandles(tree: &ResolvedTree) -> BTreeMap<u64, &Node> {
    let mut phandles = BTreeMap::new();
    walk(tree.root(), "/", &mut |node, _| {
        for name in ["phandle", "linux,phandle"] {
            if let Some(PropValue::Cells(cells)) = node
                .get_property(name)
                .and_then(|property| property.value.as_ref())
                && let [Cell::Number(id)] = cells.as_slice()
            {
                phandles.insert(*id, node);
            }
        }
    });
    phandles
}

pub(crate) fn cells(value: &PropValue) -> Vec<&Cell> {
    match value {
        PropValue::Cells(cells) => cells.iter().collect(),
        PropValue::Compound(values) => values.iter().flat_map(cells).collect(),
        _ => Vec::new(),
    }
}

/// The pin groups a `pinctrl-<n>` property refers to.
pub(crate) fn groups<'a>(
    value: &PropValue,
    tree: &'a ResolvedTree,
    phandles: &BTreeMap<u64, &'a Node>,
) -> Vec<&'a Node> {
    if let PropValue::Reference(reference) = value {
        return tree.node(reference).into_iter().collect();
    }
    cells(value)
        .into_iter()
        .filter_map(|cell| match cell {
            Cell::Reference(reference) => tree.node(reference),
            Cell::Number(id) => phandles.get(id).copied(),
            _ => None,
        })
        .collect()
}

pub(crate) fn st_pad(cell: &Cell) -> Option<String> {
    match cell {
        Cell::Number(value) => {
            let pin = u16::try_from(*value).ok()? >> 8;
            let port = b'A'.checked_add(u8::try_from(pin / 16).ok()?)?;
            port.is_ascii_uppercase()
                .then(|| format!("P{}{line}", char::from(port), line = pin % 16))
        }
        // Kernel STM32_PINMUX expands to (((port - 'A') * 0x10 + line) << 8) | mode.
        Cell::Raw(expression) => {
            let (prefix, suffix) = expression.split_once("<<")?;
            if !suffix.trim_start().starts_with('8') {
                return None;
            }
            let (_, chars) = prefix.split_once('\'')?;
            let (port, _) = chars.split_once('\'')?;
            let port = port
                .as_bytes()
                .first()
                .copied()
                .filter(u8::is_ascii_uppercase)?;
            let (_, line) = prefix.rsplit_once('+')?;
            let line =
                line.trim_matches(|ch: char| ch.is_ascii_whitespace() || ch == '(' || ch == ')');
            let line = if let Some(hex) = line.strip_prefix("0x") {
                u8::from_str_radix(hex, 16).ok()?
            } else {
                line.parse().ok()?
            };
            (line < 16).then(|| format!("P{}{line}", char::from(port)))
        }
        Cell::MacroCall { name, args } if name == "STM32_PINMUX" => {
            let [port, line, _] = args.as_slice() else {
                return None;
            };
            let port = port.trim_matches('\'');
            let line = line.parse::<u8>().ok()?;
            (port.len() == 1 && line < 16).then(|| format!("P{port}{line}"))
        }
        _ => None,
    }
}

pub(crate) fn walk<'a>(node: &'a Node, path: &str, visit: &mut impl FnMut(&'a Node, &str)) {
    visit(node, path);
    for child in &node.children {
        walk(child, &child_path(path, child), visit);
    }
}

fn walk_enabled<'a>(node: &'a Node, path: &str, visit: &mut impl FnMut(&'a Node, &str)) {
    if let Some(status) = node.get_property("status")
        && !matches!(&status.value, Some(PropValue::Strings(values)) if matches!(values.as_slice(), [value] if value == "okay" || value == "ok"))
    {
        return;
    }
    visit(node, path);
    for child in &node.children {
        walk_enabled(child, &child_path(path, child), visit);
    }
}

fn child_path(path: &str, child: &Node) -> String {
    let path = path.trim_end_matches('/');
    let name = &child.name;
    child.unit_address.as_ref().map_or_else(
        || format!("{path}/{name}"),
        |address| format!("{path}/{name}@{address}"),
    )
}
