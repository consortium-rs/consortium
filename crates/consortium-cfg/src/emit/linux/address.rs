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

//! Translate between Linux physical windows and the address space of a bus.
use crate::dts::{Cell, Node, PropValue, Reference, resolve::ResolvedTree};

pub(super) fn numeric_cells(node: &Node, name: &str) -> Vec<u64> {
    fn append(value: &PropValue, numbers: &mut Vec<u64>) -> Option<()> {
        match value {
            PropValue::Cells(cells) => {
                for cell in cells {
                    numbers.push(match cell {
                        Cell::Number(value) => *value,
                        Cell::Raw(value) => {
                            u64::from_str_radix(value.strip_prefix("0x")?, 16).ok()?
                        }
                        _ => return None,
                    });
                }
            }
            PropValue::Compound(values) => {
                for value in values {
                    append(value, numbers)?;
                }
            }
            _ => return None,
        }
        Some(())
    }
    let mut numbers = Vec::new();
    if let Some(value) = node.get_property(name).and_then(|prop| prop.value.as_ref())
        && append(value, &mut numbers).is_none()
    {
        numbers.clear();
    }
    numbers
}

pub(super) fn widths(bus: &Node) -> (usize, usize) {
    let width =
        |name, default| numeric_cells(bus, name).first().copied().unwrap_or(default) as usize;
    (width("#address-cells", 2), width("#size-cells", 1))
}

pub(super) fn cell_value(cells: &[u64]) -> Option<u64> {
    match cells {
        [] => Some(0),
        [low] => Some(*low),
        [high, low] => Some(high << 32 | low),
        _ => None,
    }
}

pub(super) fn register_addresses(tree: &ResolvedTree, path: &str, node: &Node) -> Vec<u64> {
    fn parent(path: &str) -> Option<&str> {
        let (parent, _) = path.rsplit_once('/')?;
        (path != "/").then_some(if parent.is_empty() { "/" } else { parent })
    }

    let regs = numeric_cells(node, "reg");
    let Some(mut bus_path) = parent(path).filter(|_| !regs.is_empty()) else {
        return Vec::new();
    };
    let mut bus = tree.node(&Reference::path(bus_path)).expect("parent bus");
    let (address, size) = widths(bus);
    if address == 0 || address > 2 || size == 0 || size > 2 {
        return Vec::new();
    }
    let mut addresses: Vec<_> = regs
        .chunks_exact(address + size)
        .filter_map(|reg| cell_value(&reg[..address]))
        .collect();
    while let Some(parent_path) = parent(bus_path) {
        let outer = tree
            .node(&Reference::path(parent_path))
            .expect("parent bus");
        let (address, size) = widths(bus);
        let (outer_address, _) = widths(outer);
        let ranges = numeric_cells(bus, "ranges");
        if bus
            .get_property("ranges")
            .is_none_or(|p| p.value.is_some() && ranges.is_empty())
            || ![address, outer_address, size]
                .iter()
                .all(|width| (1..=2).contains(width))
        {
            return Vec::new();
        }
        if !ranges.is_empty() {
            addresses.retain_mut(|value| {
                let translated = ranges
                    .chunks_exact(address + outer_address + size)
                    .find_map(|range| {
                        let start = cell_value(&range[..address])?;
                        let dest = cell_value(&range[address..address + outer_address])?;
                        let length = cell_value(&range[address + outer_address..])?;
                        let offset = value.checked_sub(start)?;
                        (offset < length)
                            .then(|| dest.checked_add(offset))
                            .flatten()
                    });
                if let Some(translated) = translated {
                    *value = translated;
                }
                translated.is_some()
            });
        }
        bus_path = parent_path;
        bus = outer;
    }
    addresses
}
