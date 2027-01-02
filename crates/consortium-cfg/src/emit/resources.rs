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

//! A text view of who owns what after `freeze`: every granted resource grouped
//! by owner, the resources more than one owner holds, and the memory map.
//!
//! It is the ownership counterpart of [`super::clocks`]: `csti check --emit
//! resources` prints it, and the melt-pot `Consortium.rich.toml` manifests are
//! snapshotted through it.

use std::{collections::BTreeMap, fmt::Write as _};

use consortium_data::{config::VisibleCore, signal::Mux};

use crate::ir::{
    Access, Function, Owner, PlatformUser, Reason, Resource, ResourceId, ResourceInfo, ResourceKey,
    SystemIr, WindowSide,
};

/// Renders the ownership view of a frozen manifest.
pub fn render(ir: &SystemIr) -> String {
    let details = Details::collect(ir);
    let mut text = String::new();

    // One line per resource and owner; a resource claimed several times by one
    // owner (a GPIO port behind three pads) shows its first origin and a count.
    let mut owners: BTreeMap<OwnerOrder, BTreeMap<usize, Vec<usize>>> = BTreeMap::new();
    for (index, resource) in ir.resources().iter().enumerate() {
        for (grant, g) in resource.grants.iter().enumerate() {
            owners
                .entry(OwnerOrder::of(g.owner))
                .or_default()
                .entry(index)
                .or_default()
                .push(grant);
        }
    }

    writeln!(text, "# Owners").unwrap();
    for (owner, held) in owners {
        let mut held: Vec<(ResourceId, Vec<usize>)> = held
            .into_iter()
            .map(|(index, grants)| (ResourceId(index), grants))
            .collect();
        held.sort_by(|(a, _), (b, _)| sort_key(&ir[*a]).cmp(&sort_key(&ir[*b])));
        let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
        for (id, _) in &held {
            *counts.entry(kind(&ir[*id].key)).or_default() += 1;
        }
        let summary: Vec<String> = counts.iter().map(|(k, n)| format!("{n} {k}")).collect();
        writeln!(text, "\n## {}  ({})", owner.label(), summary.join(", ")).unwrap();
        for (id, grants) in held {
            let resource = &ir[id];
            let grant = &resource.grants[grants[0]];
            write!(
                text,
                "  {:<10} {:<28}",
                kind(&resource.key),
                name(&resource.key)
            )
            .unwrap();
            if grants
                .iter()
                .all(|g| resource.grants[*g].access == Access::Ro)
            {
                write!(text, " ro").unwrap();
            }
            if let Some(detail) = details.of(ir, id) {
                write!(text, "  {detail}").unwrap();
            }
            write!(
                text,
                "  <- {}",
                origin(&grant.origin.reason, &grant.origin.path)
            )
            .unwrap();
            if grants.len() > 1 {
                write!(text, " (+{} more)", grants.len() - 1).unwrap();
            }
            writeln!(text).unwrap();
        }
    }

    writeln!(text, "\n# Shared").unwrap();
    let mut shared = 0;
    for resource in ir.resources() {
        let mut holders: Vec<OwnerOrder> = resource
            .grants
            .iter()
            .map(|g| OwnerOrder::of(g.owner))
            .collect();
        holders.sort();
        holders.dedup();
        if holders.len() < 2 {
            continue;
        }
        shared += 1;
        let labels: Vec<String> = holders.iter().map(OwnerOrder::label).collect();
        writeln!(
            text,
            "  {:<10} {:<28}  {}",
            kind(&resource.key),
            name(&resource.key),
            labels.join(", ")
        )
        .unwrap();
    }
    if shared == 0 {
        writeln!(text, "  (none)").unwrap();
    }

    writeln!(text, "\n# Memory map").unwrap();
    let mut windows: Vec<(u64, u64, &Resource)> = ir
        .resources()
        .iter()
        .filter_map(|resource| match resource.info {
            ResourceInfo::SharedMemory(region) => {
                Some((u64::from(region.base), u64::from(region.length), resource))
            }
            ResourceInfo::RemoteprocMemory { origin, length, .. } => {
                Some((origin, length, resource))
            }
            _ => None,
        })
        .collect();
    windows.sort_by_key(|(base, length, resource)| (*base, *length, name(&resource.key)));
    for (base, length, resource) in windows {
        let id = ResourceId(
            ir.resources()
                .iter()
                .position(|r| std::ptr::eq(r, resource))
                .unwrap(),
        );
        let region = ir
            .target()
            .database
            .memory
            .regions
            .iter()
            .find(|r| {
                let start = u64::from(r.base);
                start <= base && base + length <= start + u64::from(r.length)
            })
            .map(|r| r.name.as_str());
        let mut holders: Vec<OwnerOrder> = resource
            .grants
            .iter()
            .map(|g| OwnerOrder::of(g.owner))
            .collect();
        holders.sort();
        holders.dedup();
        let labels: Vec<String> = holders.iter().map(OwnerOrder::label).collect();
        let reserved = match resource.info {
            ResourceInfo::RemoteprocMemory { reserved: true, .. } => "  reserved",
            _ => "",
        };
        let purpose = details
            .notes
            .get(&id.0)
            .map(|notes| notes.join("; "))
            .unwrap_or_default();
        writeln!(
            text,
            "  {base:#010x}..{:#010x}  {:>8}  {:<8}  {:<26}  {}{reserved}",
            base + length,
            size(length),
            region.unwrap_or("-"),
            purpose,
            labels.join(", ")
        )
        .unwrap();
    }

    let mut unowned: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for resource in ir.resources() {
        if resource.grants.is_empty() && !matches!(resource.key, ResourceKey::Clock(_)) {
            unowned
                .entry(kind(&resource.key))
                .or_default()
                .push(name(&resource.key));
        }
    }
    if !unowned.is_empty() {
        writeln!(text, "\n# Unowned").unwrap();
        for (kind, mut names) in unowned {
            names.sort();
            writeln!(text, "  {kind:<10} {}", names.join(" ")).unwrap();
        }
    }
    text
}

/// Owners in display order: the application core, controller cores, the
/// platform users, then the board.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum OwnerOrder {
    Ap,
    Core(u8, CoreName),
    Platform(u8),
    Bsp,
}

/// A controller core's name, kept as text so the order is stable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct CoreName([u8; 8]);

impl OwnerOrder {
    fn of(owner: Owner) -> Self {
        match owner {
            Owner::Core(VisibleCore::Ap) => Self::Ap,
            Owner::Core(core) => {
                let mut name = [0; 8];
                for (slot, byte) in name.iter_mut().zip(core.to_string().bytes()) {
                    *slot = byte;
                }
                Self::Core(0, CoreName(name))
            }
            Owner::Platform(user) => Self::Platform(match user {
                PlatformUser::TimeDriver => 0,
                PlatformUser::ScmiAgent => 1,
                PlatformUser::SecureStage => 2,
                PlatformUser::ClockTree => 3,
            }),
            Owner::Bsp => Self::Bsp,
        }
    }

    fn label(&self) -> String {
        match self {
            Self::Ap => "ap (linux)".into(),
            Self::Core(_, CoreName(name)) => String::from_utf8_lossy(name)
                .trim_end_matches('\0')
                .to_owned(),
            Self::Platform(0) => "platform: time driver".into(),
            Self::Platform(1) => "platform: SCMI agent".into(),
            Self::Platform(2) => "platform: secure stage".into(),
            Self::Platform(_) => "platform: clock tree".into(),
            Self::Bsp => "board (BSP)".into(),
        }
    }
}

pub(super) fn kind(key: &ResourceKey) -> &'static str {
    match key {
        ResourceKey::Peripheral(_) => "peripheral",
        ResourceKey::DmaChannel(_) => "dma",
        ResourceKey::Pad(_) => "pad",
        ResourceKey::DoorbellChannel { .. } => "doorbell",
        ResourceKey::DoorbellWindow { .. } => "window",
        ResourceKey::Memory(_) => "memory",
        ResourceKey::GpioPin(_) => "gpio",
        ResourceKey::GpioPort(_) => "gpio-port",
        ResourceKey::ExtiLine { .. } => "exti",
        ResourceKey::Clock(_) => "clock",
    }
}

pub(super) fn name(key: &ResourceKey) -> String {
    match key {
        ResourceKey::Peripheral(name)
        | ResourceKey::DmaChannel(name)
        | ResourceKey::Pad(name)
        | ResourceKey::Memory(name)
        | ResourceKey::GpioPin(name)
        | ResourceKey::GpioPort(name)
        | ResourceKey::Clock(name) => name.clone(),
        ResourceKey::DoorbellChannel { block, chan } => format!("{block}:{chan}"),
        ResourceKey::DoorbellWindow { block, side } => format!(
            "{block}:{}",
            match side {
                WindowSide::Shared => "shared",
                WindowSide::A => "A",
                WindowSide::B => "B",
            }
        ),
        ResourceKey::ExtiLine { controller, line } => format!("EXTI{controller}:{line}"),
    }
}

/// Peripherals first, then DMA, pads, GPIO, doorbells, memory and clocks.
fn sort_key(resource: &Resource) -> (u8, String) {
    let rank = match resource.key {
        ResourceKey::Peripheral(_) => 0,
        ResourceKey::DmaChannel(_) => 1,
        ResourceKey::Pad(_) => 2,
        ResourceKey::GpioPort(_) => 3,
        ResourceKey::GpioPin(_) => 4,
        ResourceKey::ExtiLine { .. } => 5,
        ResourceKey::DoorbellWindow { .. } => 6,
        ResourceKey::DoorbellChannel { .. } => 7,
        ResourceKey::Memory(_) => 8,
        ResourceKey::Clock(_) => 9,
    };
    // Zero-pad numbers so `UART10` sorts after `UART9` and `mu1:10` after `mu1:9`.
    let mut padded = String::new();
    let mut digits = String::new();
    for ch in name(&resource.key).chars().chain(std::iter::once('\0')) {
        if ch.is_ascii_digit() {
            digits.push(ch);
            continue;
        }
        if !digits.is_empty() {
            write!(padded, "{digits:0>6}").unwrap();
            digits.clear();
        }
        if ch != '\0' {
            padded.push(ch);
        }
    }
    (rank, padded)
}

fn origin(reason: &Reason, path: &crate::source::ManifestPath) -> String {
    let path = path.to_string();
    let at = if path.is_empty() {
        String::new()
    } else {
        format!(" {path}")
    };
    match reason {
        Reason::Declared => format!("declared{at}"),
        Reason::Generated { by } => format!(
            "generated by {}{at}",
            OwnerOrder::of(Owner::Platform(*by))
                .label()
                .trim_start_matches("platform: ")
        ),
        Reason::Implied { by } => format!("implied by {} {}{at}", kind(by), name(by)),
        Reason::Imported { file, line, node } => {
            let file = file.file_name().map_or_else(
                || file.display().to_string(),
                |f| f.to_string_lossy().into_owned(),
            );
            format!("imported {file}:{line} {node}")
        }
    }
}

fn size(length: u64) -> String {
    if length >= 1 << 20 && length.is_multiple_of(1 << 20) {
        format!("{} MiB", length >> 20)
    } else if length >= 1 << 10 && length.is_multiple_of(1 << 10) {
        format!("{} KiB", length >> 10)
    } else {
        format!("{length} B")
    }
}

fn hertz(hz: u32) -> String {
    if hz >= 1_000_000 && hz.is_multiple_of(1_000) {
        format!("{} MHz", f64::from(hz) / 1e6)
    } else if hz >= 1_000 && hz.is_multiple_of(1_000) {
        format!("{} kHz", hz / 1_000)
    } else {
        format!("{hz} Hz")
    }
}

/// What the functions say about each resource: a driver's clock and pins, the
/// function a memory window or doorbell line serves.
#[derive(Default)]
struct Details {
    notes: BTreeMap<usize, Vec<String>>,
}

impl Details {
    fn collect(ir: &SystemIr) -> Self {
        let mut details = Self::default();
        let mut note =
            |id: ResourceId, text: String| details.notes.entry(id.0).or_default().push(text);
        for function in ir.functions() {
            match function {
                Function::Driver(driver) => {
                    if let Some(clock) = driver.clock {
                        let info = ir.clock(clock);
                        let rate = match (
                            info.and_then(|c| c.rate.hertz()),
                            info.and_then(|c| c.expectations.first()),
                        ) {
                            (Some(hz), _) => hertz(hz),
                            (None, Some(expect)) => format!("expect {}", hertz(expect.rate)),
                            (None, None) => "rate unknown".to_owned(),
                        };
                        note(
                            driver.instance,
                            format!("clock {} ({rate})", name(&ir[clock].key)),
                        );
                    }
                    if let Some(hz) = driver.hw.frequency.or(driver.hw.i2c_frequency) {
                        note(driver.instance, format!("bus {}", hertz(hz)));
                    }
                    if !driver.pins.is_empty() {
                        let pins: Vec<String> = driver
                            .pins
                            .iter()
                            .map(|(signal, pad)| format!("{signal}={}", name(&ir[*pad].key)))
                            .collect();
                        note(driver.instance, format!("pins {}", pins.join(" ")));
                    }
                    for (signal, pad) in &driver.pins {
                        note(
                            *pad,
                            format!("{} {signal}", driver.name.to_ascii_uppercase()),
                        );
                    }
                }
                Function::Gpio(gpio) => note(gpio.pin, format!("\"{}\"", gpio.name)),
                Function::IpcChannel(channel) => {
                    note(
                        channel.memory,
                        format!(
                            "ipc \"{}\"{}",
                            channel.name,
                            if channel.cached { " cached" } else { "" }
                        ),
                    );
                }
                Function::Wired {
                    link, port, dma, ..
                } => {
                    note(*port, format!("wired IPC {:?}", link.name));
                    if let Some((channel, memory)) = dma {
                        for id in [channel, memory] {
                            note(*id, format!("UART RX DMA {:?}", link.name));
                        }
                    }
                }
                Function::DebugRing { core, memory, .. } => {
                    note(*memory, format!("defmt ring of {core}"))
                }
                Function::Remoteproc { core, regions } => {
                    for region in regions {
                        let part = name(&ir[*region].key);
                        let part = part.rsplit('.').next().unwrap_or_default().to_owned();
                        note(*region, format!("remoteproc {core} {part}"));
                    }
                }
                Function::SecureStage {
                    core,
                    regions: [code, ram],
                } => {
                    note(*code, format!("secure stage of {core}, code"));
                    note(*ram, format!("secure stage of {core}, data"));
                }
                Function::ScmiAgent { core, channels, .. } => {
                    for (n, (line, shmem)) in channels.iter().enumerate() {
                        note(*line, format!("SCMI channel {n} of {core}"));
                        note(*shmem, format!("SCMI channel {n} of {core}"));
                    }
                }
                Function::TimeDriver { core, timer, .. } => {
                    if let Some(timer) = timer {
                        note(*timer, format!("time driver of {core}"));
                    }
                }
            }
        }
        details
    }

    fn of(&self, ir: &SystemIr, id: ResourceId) -> Option<String> {
        let mut parts = self.notes.get(&id.0).cloned().unwrap_or_default();
        match &ir[id].info {
            ResourceInfo::Pad { mux, .. } => parts.insert(
                0,
                match mux {
                    Mux::Af(n) => format!("AF{n}"),
                    Mux::Additional => "additional".into(),
                    Mux::Analog => "analog".into(),
                    Mux::Dedicated => "dedicated".into(),
                    Mux::Iomuxc { mux_mode, .. } => format!("ALT{mux_mode}"),
                },
            ),
            ResourceInfo::SharedMemory(region) => parts.insert(
                0,
                format!(
                    "{:#010x}..{:#010x} {}",
                    region.base,
                    u64::from(region.base) + u64::from(region.length),
                    size(region.length.into())
                ),
            ),
            ResourceInfo::RemoteprocMemory { origin, length, .. } => parts.insert(
                0,
                format!(
                    "{origin:#010x}..{:#010x} {}",
                    origin + length,
                    size(*length)
                ),
            ),
            ResourceInfo::Clock(clock) => {
                if let Some(hz) = clock.rate.hertz() {
                    parts.insert(0, hertz(hz));
                }
            }
            _ => {}
        }
        parts.dedup();
        (!parts.is_empty()).then(|| parts.join("; "))
    }
}
