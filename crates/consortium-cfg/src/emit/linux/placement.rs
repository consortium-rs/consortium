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

//! Place generated Linux devices using the original BSP bus hierarchy.
use super::{
    address::{cell_value, numeric_cells, widths},
    uio,
};
use crate::{
    CfgError,
    analysis::LinuxLayout,
    dts::{Cell, File, Node, NodeOverlay, PropValue, Property, Reference, TopLevelItem},
};

type Window = (u64, u64);
type Widths = (usize, usize);

fn fits((address, size): Widths, (start, len): Window) -> bool {
    (1..=2).contains(&address)
        && (1..=2).contains(&size)
        && len > 0
        && (size == 2 || u32::try_from(len).is_ok())
        && start
            .checked_add(len - 1)
            .is_some_and(|end| address == 2 || u32::try_from(end).is_ok())
}

fn translate(bus: &Node, parent: Widths, windows: &[Window]) -> Option<(Vec<Window>, u64)> {
    let ranges = bus.get_property("ranges")?;
    let (a, s) = widths(bus);
    let (pa, ps) = parent;
    if ![a, s, pa, ps].iter().all(|w| (1..=2).contains(w)) {
        return None;
    }
    let identity = ranges.value.is_none();
    // Empty ranges preserve addresses. A bus with a declared aperture (e.g.
    // an i.MX AIPS bridge) can only host windows inside its own reg.
    let cells = numeric_cells(bus, if identity { "reg" } else { "ranges" });
    if identity && bus.get_property("reg").is_none() {
        return windows
            .iter()
            .all(|&w| fits((a, s), w))
            .then(|| (windows.to_vec(), u64::MAX));
    }
    let stride = if identity { pa + ps } else { a + pa + s };
    if !cells.len().is_multiple_of(stride) {
        return None;
    }
    let mut span = 0;
    let local = windows
        .iter()
        .map(|&(start, len)| {
            cells.chunks_exact(stride).find_map(|row| {
                let (child, outer, size) = if identity {
                    let addr = cell_value(&row[..pa])?;
                    (addr, addr, cell_value(&row[pa..])?)
                } else {
                    (
                        cell_value(&row[..a])?,
                        cell_value(&row[a..a + pa])?,
                        cell_value(&row[a + pa..])?,
                    )
                };
                let offset = start.checked_sub(outer)?;
                if offset.checked_add(len)? > size {
                    return None;
                }
                let local = (child.checked_add(offset)?, len);
                if !fits((a, s), local) {
                    return None;
                }
                span = span.max(size);
                Some(local)
            })
        })
        .collect::<Option<Vec<_>>>()?;
    Some((local, span))
}

struct Placement {
    path: String,
    depth: usize,
    widths: Widths,
    windows: Vec<Window>,
}

fn deepest(bus: &Node, here: Placement) -> Placement {
    let mut best = None;
    let mut rank = (here.depth, std::cmp::Reverse(u64::MAX));
    for child in &bus.children {
        // Metadata nodes and DMA-only wrappers may advertise identity
        // ranges without describing an address window for new devices.
        if matches!(
            child.name.as_str(),
            "reserved-memory" | "memory" | "chosen" | "firmware" | "cpus"
        ) || child.has_property("interrupt-controller")
            || (child.has_property("dma-ranges")
                && !child.has_property("reg")
                && child
                    .get_property("ranges")
                    .is_some_and(|p| p.value.is_none()))
            || child.compatible_contains("mmio-sram")
            || matches!(child.get_property("status").and_then(|p|p.value.as_ref()),Some(PropValue::Strings(v)) if !matches!(v.first().map(String::as_str), Some("okay"|"ok")))
        {
            continue;
        }
        let Some((windows, span)) = translate(child, here.widths, &here.windows) else {
            continue;
        };
        let mut path = format!("{}/{}", here.path, child.name);
        if let Some(unit) = &child.unit_address {
            path.push('@');
            path.push_str(unit);
        }
        let candidate = deepest(
            child,
            Placement {
                path,
                depth: here.depth + 1,
                widths: widths(child),
                windows,
            },
        );
        // Prefer the tightest aperture among equally deep branches.
        // STM32MP2 also exposes broad, overlapping remote-core AHB maps.
        let score = (candidate.depth, std::cmp::Reverse(span));
        if score > rank
            || (score == rank
                && best
                    .as_ref()
                    .is_some_and(|other: &Placement| candidate.path < other.path))
        {
            rank = score;
            best = Some(candidate);
        }
    }
    best.unwrap_or(here)
}

fn encode(node: &mut Node, layout: Widths, windows: &[Window]) -> Result<(), CfgError> {
    let mut cells = Vec::new();
    for &(start, len) in windows {
        if !fits(layout, (start, len)) {
            return Err(CfgError::Manifest(format!(
                "{} window {start:#x}+{len:#x} does not fit Linux bus cells {layout:?}",
                node.name
            )));
        }
        for (value, width) in [(start, layout.0), (len, layout.1)] {
            if width == 2 {
                cells.push(Cell::raw(format!("0x{:x}", value >> 32)));
            }
            cells.push(Cell::raw(format!("0x{:x}", value as u32)));
        }
    }
    node.unit_address = Some(format!("{:x}", windows[0].0));
    let reg = node
        .properties
        .iter_mut()
        .find(|p| p.name == "reg")
        .expect("generated register window");
    *reg = Property::cells("reg", cells);
    Ok(())
}

fn set_widths(node: &mut Node, (a, s): Widths) {
    for p in &mut node.properties {
        let width = match p.name.as_str() {
            "#address-cells" => a,
            "#size-cells" => s,
            _ => continue,
        };
        *p = Property::cells(p.name.clone(), [Cell::number(width as u64)]);
    }
}

pub(super) fn place(edits: &mut File, root: &Node, ir: &LinuxLayout) -> Result<(), CfgError> {
    let mut overlays = Vec::new();
    for item in &mut edits.items {
        let TopLevelItem::Root(patch) = item else {
            continue;
        };
        for mut node in std::mem::take(&mut patch.children) {
            if node.name == "reserved-memory" {
                let layout = root
                    .children
                    .iter()
                    .find(|n| n.name == "reserved-memory")
                    .map_or_else(|| widths(root), widths);
                set_widths(&mut node, layout);
                for reservation in &mut node.children {
                    // Both carveout producers initially emit two wide fields.
                    let reg = numeric_cells(reservation, "reg");
                    let [hi, lo, shi, slo] = reg.as_slice() else {
                        return Err(CfgError::Manifest("invalid generated reservation".into()));
                    };
                    encode(reservation, layout, &[(hi << 32 | lo, shi << 32 | slo)])?;
                }
                patch.children.push(node);
                continue;
            }
            let wrapped = node.compatible().contains(&uio::SIMPLE_PM_BUS_COMPATIBLE);
            let name = if wrapped {
                &node.children[0].name
            } else {
                &node.name
            };
            let Some((_, device)) = ir
                .uio
                .devices
                .iter()
                .find(|(id, d)| id == name && !d.mmap.is_empty())
            else {
                patch.children.push(node);
                continue;
            };
            let windows = device
                .mmap
                .iter()
                .map(|&(address, len)| (u64::from(address), u64::from(len)))
                .collect();
            let dest = deepest(
                root,
                Placement {
                    path: String::new(),
                    depth: 0,
                    widths: widths(root),
                    windows,
                },
            );
            if wrapped {
                set_widths(&mut node, dest.widths);
                encode(&mut node.children[0], dest.widths, &dest.windows)?;
            } else {
                encode(&mut node, dest.widths, &dest.windows)?;
            }
            if dest.path.is_empty() {
                patch.children.push(node);
            } else {
                overlays.push(
                    NodeOverlay::new(Reference::path(dest.path))
                        .child(node)
                        .into(),
                );
            }
        }
    }
    edits.items.retain(|item|!matches!(item,TopLevelItem::Root(n) if n.children.is_empty() && n.properties.is_empty()));
    edits.items.extend(overlays);
    Ok(())
}
