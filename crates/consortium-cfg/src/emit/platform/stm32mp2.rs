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

//! The STM32MP2 resource isolation (RIF) entries a manifest depends on.
//!
//! OP-TEE programs RIF from its own device tree, where each firewall keeps its
//! whole configuration in one list property. An include cannot add to a list, so
//! [`plan`] maps the controller cores' grants onto RIF units and [`Plan::files`]
//! prints them as entries to merge by hand, with a report saying where.
//!
//! The macros are those of OP-TEE's `dt-bindings/firewall/stm32mp25-rif.h`,
//! `stm32mp25-risab.h` and `stm32mp2{1,5}-rifsc.h`. Attributes follow the entries
//! ST's CubeMX project for the STM32MP257F-DK gives its own Cortex-M33 resources.

use std::{collections::BTreeMap, fmt, fmt::Write as _};

use consortium_data::{
    config::{McoreName, Party, VisibleCore},
    database::{HardwareDoorbellPeripheralType, MemoryRegion, RifMemory, RifMemoryUnit},
    signal::Mux,
};

use crate::{
    CfgError,
    ir::{
        Function, IpcChannel, Owner, PlatformUser, Resource, ResourceId, ResourceInfo, ResourceKey,
        SystemIr,
    },
    resolve::Report,
    source::ManifestPath,
    target::Family,
};

pub(crate) const SNIPPET_NAME: &str = "stm32mp2-rif.dtsi.snippet";
pub(crate) const REPORT_NAME: &str = "README.md";

/// Where OP-TEE's device trees (the RISABs' `st,mem-map`) place canonical SRAM
/// offset 0, on every STM32MP2 die.
const SRAM_BASE: u32 = 0x0a00_0000;
const RISAB_PAGE: u32 = 0x1000;

/// The compartment ID (CID) RIF knows a core by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Cid(u8);

impl Cid {
    fn of(core: VisibleCore) -> Self {
        Self(match core {
            VisibleCore::Ap => 1,
            VisibleCore::Mcore(McoreName::Cm0p) => 3,
            _ => 2,
        })
    }
}

/// One entry of an `st,protreg` list.
#[derive(Debug)]
struct Entry {
    id: String,
    /// `None` leaves the resource unfiltered.
    cid: Option<Cid>,
    secure: bool,
    privileged: bool,
    /// What the entry protects, for the comment beside it.
    resource: String,
    origins: Vec<ManifestPath>,
}

impl fmt::Display for Entry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (cid, filter) = match self.cid {
            Some(Cid(cid)) => (format!("RIF_CID{cid}"), "RIF_CFEN"),
            None => ("RIF_UNUSED".into(), "RIF_CFDIS"),
        };
        write!(
            f,
            "RIFPROT({}, RIF_UNUSED, RIF_UNLOCK, {}, {}, {cid}, RIF_SEM_DIS, {filter}) /* {}: {} */",
            self.id,
            security(self.secure),
            if self.privileged {
                "RIF_PRIV"
            } else {
                "RIF_NPRIV"
            },
            self.resource,
            join(&self.origins),
        )
    }
}

/// Each core allowed into a memory window, and whether it is in the secure world.
type Access = BTreeMap<Cid, bool>;

/// A run of memory with one set of owners.
#[derive(Debug, Clone)]
struct Window {
    start: u32,
    end: u64,
    access: Access,
    origins: Vec<ManifestPath>,
}

impl Window {
    /// The address OP-TEE's trees give an SRAM window.
    fn sram_address(&self) -> u32 {
        SRAM_BASE + self.start
    }

    fn length(&self) -> u64 {
        self.end - u64::from(self.start)
    }

    fn label(&self) -> String {
        format!("consortium_shm_{:x}", self.sram_address())
    }

    /// A page has one security attribute, so one non-secure owner decides it.
    fn secure(&self) -> bool {
        self.access.values().all(|secure| *secure)
    }

    fn mixed_security(&self) -> bool {
        !self.secure() && self.access.values().any(|secure| *secure)
    }

    fn cid_list(&self) -> String {
        self.access
            .keys()
            .map(|Cid(cid)| format!("RIF_CID{cid}_BF"))
            .collect::<Vec<_>>()
            .join("|")
    }
}

/// The RIF units the manifest's controller cores need.
#[derive(Debug, Default)]
pub(crate) struct Plan {
    /// `st,protreg` entries by device-tree label, then by position in the list.
    lists: BTreeMap<String, BTreeMap<u32, Entry>>,
    /// Page runs by `RISAB` instance.
    risab: BTreeMap<u8, Vec<Window>>,
    /// Whole LPSRAMs by `RISAL` region.
    risal: BTreeMap<u8, (String, Window)>,
    /// DDR the firmware is loaded into. Its `RISAF` regions are the board's.
    firmware: Vec<Window>,
    /// Entries that must not be given to a controller core.
    application: Vec<(String, String, ManifestPath)>,
}

/// Map every controller-core grant to the RIF unit that enforces it.
pub(crate) fn plan(ir: &SystemIr, report: &mut Report<'_>) -> Result<Option<Plan>, CfgError> {
    if ir.target().family != Family::Stm32mp2 {
        return Ok(None);
    }
    let mut plan = Plan::default();
    plan.peripherals(ir, report)?;
    for function in ir.functions() {
        if let Function::IpcChannel(channel) = function {
            plan.doorbell(ir, channel);
        }
    }
    plan.shared_memory(ir, report)?;
    plan.firmware(ir);
    let empty = plan.lists.is_empty() && plan.risab.is_empty() && plan.risal.is_empty();
    Ok((!empty).then_some(plan))
}

impl Plan {
    fn entry(&mut self, node: &str, index: u32, entry: Entry) {
        self.lists
            .entry(node.into())
            .or_default()
            .entry(index)
            .and_modify(|existing| {
                for origin in &entry.origins {
                    if !existing.origins.contains(origin) {
                        existing.origins.push(origin.clone());
                    }
                }
            })
            .or_insert(entry);
    }

    fn peripherals(&mut self, ir: &SystemIr, report: &mut Report<'_>) -> Result<(), CfgError> {
        // The Cortex-M33 map names every instance, including the A-core's.
        let m33 = ir
            .target()
            .chipmap(VisibleCore::Mcore(McoreName::Cm33))?
            .expect("every STM32MP2 has a Cortex-M33 chip map");
        // Instances can share one RIFSC entry (FDCAN1-3, ADC1 and ADC2).
        let mut rifsc = BTreeMap::<u8, (Cid, &Resource)>::new();

        for (index, resource) in ir.resources().iter().enumerate() {
            let Some((core, origin)) = owner(ir, ResourceId(index)) else {
                continue;
            };
            let cid = Cid::of(core);
            let application = core == VisibleCore::Ap;
            let entry = |id: String, privileged: bool, resource: String| Entry {
                id,
                cid: Some(cid),
                // `[peripheral.*] secure = true` is rejected, as are secure pins.
                secure: false,
                privileged,
                resource,
                origins: vec![origin.clone()],
            };
            let unmapped = |detail: &str| CfgError::RifUnmapped {
                resource: resource.key.to_string(),
                core: core.to_string(),
                detail: detail.into(),
            };

            match &resource.key {
                ResourceKey::Peripheral(name) => {
                    let Some(unit) = m33.peripheral(name).and_then(|entry| entry.rifsc.as_ref())
                    else {
                        if !application {
                            report(
                                unmapped(
                                    "RIFSC does not cover it. Blocks with their own filters (RTC, \
                                     HPDMA, GPIO banks, ...) are granted by channel, pin or \
                                     resource, and system blocks are not granted at all",
                                ),
                                origin,
                                None,
                            )?;
                        }
                        continue;
                    };
                    if let Some((other_cid, other)) = rifsc.get(&unit.index)
                        && *other_cid != cid
                    {
                        let other_origin = other.grants[0].origin.path.clone();
                        report(
                            CfgError::RifConflict {
                                first: other.key.to_string(),
                                second: resource.key.to_string(),
                                unit: format!("the RIFSC entry {}", unit.id),
                            },
                            origin,
                            Some(other_origin),
                        )?;
                        continue;
                    }
                    rifsc.insert(unit.index, (cid, resource));
                    if application {
                        self.application
                            .push(("&rifsc".into(), unit.id.clone(), origin));
                    } else {
                        let entry = entry(unit.id.clone(), false, name.clone());
                        self.entry("rifsc", unit.index.into(), entry);
                    }
                }
                ResourceKey::DmaChannel(name) if !application => {
                    let lower = name.to_ascii_lowercase();
                    let channel = lower
                        .split_once("_channel")
                        .filter(|(controller, _)| {
                            matches!(*controller, "hpdma1" | "hpdma2" | "hpdma3" | "lpdma")
                        })
                        .and_then(|(controller, channel)| {
                            Some((controller, channel.parse::<u32>().ok()?))
                        });
                    let Some((controller, channel)) = channel else {
                        report(
                            unmapped("no OP-TEE DMA controller binding covers this channel"),
                            origin,
                            None,
                        )?;
                        continue;
                    };
                    let entry = entry(format!("RIF_HPDMA_CHANNEL({channel})"), true, name.clone());
                    self.entry(controller, channel, entry);
                    if controller == "lpdma" && core == VisibleCore::Mcore(McoreName::Cm33) {
                        // RM0457 RCC RIF resource 86 controls LPDMACFGR.
                        self.entry(
                            "rcc",
                            86,
                            Entry {
                                id: "RIF_RCC_RESOURCE(86)".into(),
                                cid: Some(cid),
                                secure: false,
                                privileged: false,
                                resource: "LPDMACFGR".into(),
                                origins: vec![origin.clone()],
                            },
                        );
                    }
                }
                // Dedicated pads have no GPIO RIF entry.
                ResourceKey::Pad(_)
                    if matches!(
                        resource.info,
                        ResourceInfo::Pad {
                            mux: Mux::Dedicated,
                            ..
                        }
                    ) => {}
                // A muxed signal and a GPIO pin are the same RIF resource.
                ResourceKey::Pad(pad) | ResourceKey::GpioPin(pad) => {
                    let Some((bank, pin)) = bank_and_pin(pad) else {
                        if !application {
                            report(unmapped("the pad is not a GPIO bank's pin"), origin, None)?;
                        }
                        continue;
                    };
                    let id = format!("RIF_IOPORT_PIN({pin})");
                    if application {
                        let item = (format!("&{bank}"), id, origin);
                        if !self.application.contains(&item) {
                            self.application.push(item);
                        }
                    } else {
                        let entry = entry(id, false, pad.clone());
                        self.entry(&bank, pin, entry);
                    }
                }
                ResourceKey::ExtiLine { controller, line } if !application => {
                    let entry = entry(
                        format!("RIF_EXTI{controller}_RESOURCE({line})"),
                        false,
                        format!("EXTI{controller} line {line}"),
                    );
                    self.entry(&format!("exti{controller}"), u32::from(*line), entry);
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// Both processors touch their own half of every line a channel uses,
    /// whichever way it signals, so each line needs an entry per processor.
    fn doorbell(&mut self, ir: &SystemIr, channel: &IpcChannel) {
        let lines = channel
            .endpoints
            .iter()
            .flat_map(|endpoint| [Some(endpoint.data), endpoint.ack])
            .flatten();
        for id in lines {
            let ResourceKey::DoorbellChannel { block, chan } = &ir[id].key else {
                unreachable!("verified doorbell line")
            };
            let origins = vec![ir[id].grants[0].origin.path.clone()];
            let node = block.to_ascii_lowercase();
            match ir.doorbell(id).r#type {
                HardwareDoorbellPeripheralType::Ipcc => {
                    // The transport's primary drives processor 1.
                    for (bank, endpoint) in channel.endpoints.iter().enumerate() {
                        let cpu = bank + 1;
                        self.entry(
                            &node,
                            2 * chan + bank as u32,
                            Entry {
                                id: format!("RIF_IPCC_CPU{cpu}_CHANNEL({})", chan + 1),
                                cid: Some(Cid::of(endpoint.party.core())),
                                secure: is_secure(endpoint.party),
                                privileged: false,
                                resource: format!("{} as {block} CPU{cpu}", endpoint.party),
                                origins: origins.clone(),
                            },
                        );
                    }
                }
                // Both cores take the same semaphore, so it stays unfiltered.
                HardwareDoorbellPeripheralType::Hsem => self.entry(
                    &node,
                    *chan,
                    Entry {
                        id: format!("RIF_HSEM_RESOURCE({chan})"),
                        cid: None,
                        secure: false,
                        privileged: false,
                        resource: format!("semaphore {chan}"),
                        origins,
                    },
                ),
                _ => {}
            }
        }
    }

    fn shared_memory(&mut self, ir: &SystemIr, report: &mut Report<'_>) -> Result<(), CfgError> {
        let mut windows = Vec::new();
        for function in ir.functions() {
            let (id, access) = match function {
                Function::IpcChannel(channel) => (
                    channel.memory,
                    channel
                        .endpoints
                        .iter()
                        .map(|end| (Cid::of(end.party.core()), is_secure(end.party)))
                        .collect::<Access>(),
                ),
                Function::Wired {
                    core,
                    dma: Some((_, memory)),
                    ..
                } => (*memory, [(Cid::of(*core), false)].into()),
                Function::DebugRing { core, memory, .. } => (
                    *memory,
                    [VisibleCore::Ap, *core]
                        .map(|core| (Cid::of(core), false))
                        .into(),
                ),
                _ => continue,
            };
            windows.push((id, access));
        }
        windows.sort_by_key(|(id, _)| ir.memory(*id).base);

        let mut previous: Option<ResourceId> = None;
        for (id, access) in windows {
            let memory = ir.memory(id);
            let resource = &ir[id];
            let origin = resource.grants[0].origin.path.clone();
            let region = ir
                .target()
                .database
                .memory
                .regions
                .iter()
                .find(|region| region.contains(memory.base, memory.length));
            let Some((region, rif)) = region.and_then(|region| region.rif.map(|rif| (region, rif)))
            else {
                let core = ir.functions().iter().find_map(|function| match function {
                    Function::DebugRing { core, memory, .. } if *memory == id => Some(*core),
                    _ => None,
                });
                report(
                    CfgError::RifUnmapped {
                        resource: resource.key.to_string(),
                        core: core.map_or_else(|| "its parties".into(), |core| core.to_string()),
                        detail: "no RISAB or RISAL covers it".into(),
                    },
                    origin,
                    None,
                )?;
                continue;
            };
            let window = rif_window(rif, region, memory.base, memory.length, access, &origin);
            let (current, unit) = match rif.unit {
                RifMemoryUnit::Risab => {
                    let runs = self.risab.entry(rif.index).or_default();
                    (
                        runs.last_mut(),
                        format!("a 4 KiB page of RISAB{}", rif.index),
                    )
                }
                RifMemoryUnit::Risal => (
                    self.risal.get_mut(&rif.index).map(|(_, window)| window),
                    format!("{}, which RISAL grants as a whole", region.name),
                ),
            };
            match current {
                Some(last)
                    if u64::from(window.start) <= last.end && last.access == window.access =>
                {
                    last.end = last.end.max(window.end);
                    last.origins.extend(window.origins);
                }
                Some(last) if u64::from(window.start) < last.end => {
                    let other = &ir[previous.expect("an earlier window in the same unit")];
                    report(
                        CfgError::RifConflict {
                            first: other.key.to_string(),
                            second: resource.key.to_string(),
                            unit,
                        },
                        origin,
                        Some(other.grants[0].origin.path.clone()),
                    )?;
                }
                _ => match rif.unit {
                    RifMemoryUnit::Risab => {
                        self.risab.entry(rif.index).or_default().push(window);
                    }
                    RifMemoryUnit::Risal => {
                        self.risal.insert(rif.index, (region.name.clone(), window));
                    }
                },
            }
            previous = Some(id);
        }
        Ok(())
    }

    fn firmware(&mut self, ir: &SystemIr) {
        let mut windows: Vec<Window> = Vec::new();
        for function in ir.functions() {
            let Function::Remoteproc { core, regions } = function else {
                continue;
            };
            let layout = ir.remoteproc.get(core);
            for &region in regions {
                let resource = &ir[region];
                let ResourceInfo::RemoteprocMemory { origin, length, .. } = resource.info else {
                    continue;
                };
                let Ok(start) = u32::try_from(origin) else {
                    continue;
                };
                let mut access = Access::from([(Cid::of(*core), false)]);
                // Linux also uses the resource table's window at run time.
                if layout.is_some_and(|layout| layout.shmem.window.origin == origin) {
                    access.insert(Cid::of(VisibleCore::Ap), false);
                }
                windows.push(Window {
                    start,
                    end: origin + length,
                    access,
                    origins: vec![resource.grants[0].origin.path.clone()],
                });
            }
        }
        windows.sort_by_key(|window| window.start);
        for window in windows {
            match self.firmware.last_mut() {
                Some(last)
                    if last.end == u64::from(window.start) && last.access == window.access =>
                {
                    last.end = window.end;
                    last.origins.extend(window.origins);
                }
                _ => self.firmware.push(window),
            }
        }
    }

    pub(crate) fn files(&self) -> Vec<(String, String)> {
        vec![
            (SNIPPET_NAME.into(), self.snippet()),
            (REPORT_NAME.into(), self.report()),
        ]
    }

    fn risab_windows(&self) -> impl Iterator<Item = (u8, &Window)> {
        self.risab
            .iter()
            .flat_map(|(index, windows)| windows.iter().map(move |window| (*index, window)))
    }

    fn snippet(&self) -> String {
        let mut out = String::from(
            "/*\n * Generated by Consortium. Do not include this file: each list below is one\n \
             * property of the board's OP-TEE device tree, and an include would replace the\n \
             * whole list. Merge the entries as README.md beside this file describes.\n */\n",
        );
        if self.lists.contains_key("lpdma") {
            out.push_str(
                "\n/* Add this node to the OP-TEE SoC tree if it does not already declare LPDMA. */\n\
                 &{/soc@0} {\n\
                 \tlpdma: dma-controller@46210000 {\n\
                 \t\tcompatible = \"st,stm32-dma3\";\n\
                 \t\treg = <0x46210000 0x1000>;\n\
                 \t\tclocks = <&rcc CK_BUS_LPDMA>;\n\
                 \t\tresets = <&rcc LPDMA_R>;\n\
                 \t\t#dma-cells = <4>;\n\
                 \t};\n\
                 };\n",
            );
        }
        for (node, entries) in &self.lists {
            write!(out, "\n&{node} {{\n\tst,protreg = <\n").unwrap();
            for entry in entries.values() {
                writeln!(out, "\t\t{entry}").unwrap();
            }
            out.push_str("\t>;\n};\n");
        }
        if !self.risal.is_empty() {
            out.push_str("\n&rifsc {\n\tst,risal = <\n");
            for (index, (name, window)) in &self.risal {
                for ((Cid(cid), secure), block) in window.access.iter().zip(["A", "B"]) {
                    writeln!(
                        out,
                        "\t\tRISALPROT(RISAL_ID({index}), RIFSC_RISAL_BLOCK_{block}, RIF_CID{cid}, RIF_UNLOCK, {}, RIF_NPRIV, RIFSC_RISAL_SREN) /* {name}: {} */",
                        security(*secure),
                        join(&window.origins),
                    )
                    .unwrap();
                }
            }
            out.push_str("\t>;\n};\n");
        }
        if !self.risab.is_empty() {
            out.push_str("\n/ {\n\treserved-memory {\n");
            for (position, (_, window)) in self.risab_windows().enumerate() {
                if position != 0 {
                    out.push('\n');
                }
                let address = window.sram_address();
                writeln!(
                    out,
                    "\t\t/* {} */\n\t\t{}: consortium-shm@{address:x} {{\n\t\t\treg = <0x0 {address:#x} 0x0 {:#x}>;\n\t\t\tno-map;\n\t\t}};",
                    join(&window.origins),
                    window.label(),
                    window.length(),
                )
                .unwrap();
            }
            out.push_str("\t};\n};\n");
            for (index, windows) in &self.risab {
                let phandles: Vec<_> = windows
                    .iter()
                    .map(|window| format!("<&{}>", window.label()))
                    .collect();
                write!(
                    out,
                    "\n&risab{index} {{\n\tmemory-region = {};\n}};\n",
                    phandles.join(", ")
                )
                .unwrap();
            }
            for (_, window) in self.risab_windows() {
                let cids = window.cid_list();
                write!(
                    out,
                    "\n&{} {{\n\tst,protreg = <RISABPROT(RIF_DDCID_DIS, RIF_UNUSED, {}, RIF_NPRIV, RIF_CFEN, {cids}, {cids}, RIF_UNUSED)>;\n}};\n",
                    window.label(),
                    security(window.secure()),
                )
                .unwrap();
            }
        }
        out
    }

    fn report(&self) -> String {
        let mut out = format!(
            "# STM32MP2 resource isolation\n\n\
             OP-TEE decides which core may use each resource, from the board's own device tree. \
             `{SNIPPET_NAME}` lists the entries that tree must contain for this manifest. \
             Consortium does not install them: merge them, then rebuild OP-TEE and the FIP. See [Granting resources on the board](https://book.csti.dev/content/reference/support/grants.html#stm32mp2).\n\n\
             The cores are CID1 (A-core), CID2 (Cortex-M33) and CID3 (Cortex-M0+).\n\n\
             ## Entries to merge\n\n\
             | Property | Board file | Entry | For |\n| --- | --- | --- | --- |\n"
        );
        for (node, entries) in &self.lists {
            for entry in entries.values() {
                writeln!(
                    out,
                    "| `st,protreg` of `&{node}` | `-rif.dtsi` | `{}` | {} |",
                    entry.id,
                    code(&entry.origins)
                )
                .unwrap();
            }
        }
        for (index, (name, window)) in &self.risal {
            writeln!(
                out,
                "| `st,risal` of `&rifsc` | `-rif.dtsi` | `RISAL_ID({index})` ({name}) | {} |",
                code(&window.origins)
            )
            .unwrap();
        }
        for (index, window) in self.risab_windows() {
            let label = window.label();
            let origins = code(&window.origins);
            writeln!(
                out,
                "| `/reserved-memory` | `-resmem.dtsi` | `{label}` | {origins} |\n\
                 | `memory-region` of `&risab{index}` | `-rif.dtsi` | `<&{label}>` | {origins} |\n\
                 | `st,protreg` of `&{label}` | `-rif.dtsi` | `RISABPROT(...)` | {origins} |"
            )
            .unwrap();
        }

        out.push_str("\n## What the board file must not also say\n\n");
        if !self.lists.is_empty() {
            out.push_str(
                "- Each ID above appears once in its list. Replace the entry the board has for it, \
                 whatever core or semaphore that entry names. Do not append a second one.\n\
                 - Remove the same ID from any `access-controllers-conf-*` property on another \
                 node, which would change the entry back at run time.\n",
            );
        }
        if !self.risab.is_empty() {
            out.push_str(
                "- Add the `<&consortium_shm_...>` phandles to the RISAB's existing \
                 `memory-region` list.\n",
            );
        }
        for (index, window) in self.risab_windows() {
            let start = window.sram_address();
            writeln!(
                out,
                "- No other region in `&risab{index}`'s list may cover `{start:#x}..{:#x}`. Shrink or \
                 split one that does, such as ST's `cm33_sram1` and `cm33_sram2`.",
                u64::from(SRAM_BASE) + window.end
            )
            .unwrap();
            if window.mixed_security() {
                writeln!(
                    out,
                    "- `{}` has a secure and a non-secure owner, so `&risab{index}` needs `st,srwiad`.",
                    window.label()
                )
                .unwrap();
            }
        }
        for (index, (name, _)) in &self.risal {
            writeln!(
                out,
                "- `RISAL_ID({index})` grants all of {name}. Replace both its block A and block B \
                 entries, and drop the one this snippet does not list."
            )
            .unwrap();
        }
        if !self.application.is_empty() {
            out.push_str(
                "\nThe manifest keeps these with the A-core, so no entry may give them to CID2 or \
                 CID3:\n\n| List | Entry | For |\n| --- | --- | --- |\n",
            );
            for (node, id, origin) in &self.application {
                writeln!(out, "| `{node}` | `{id}` | `{origin}` |").unwrap();
            }
        }

        if !self.firmware.is_empty() {
            out.push_str(
                "\n## Firmware memory\n\n\
                 The board's RISAF regions must already cover the memory the firmware is loaded \
                 into. Consortium prints no entry, because region numbers and the \
                 `access-controllers-conf-load` setting that lets the A-core load the image are \
                 the board's.\n\n\
                 | Range | Run-time access | For |\n| --- | --- | --- |\n",
            );
            for window in &self.firmware {
                let cids: Vec<_> = window
                    .access
                    .keys()
                    .map(|Cid(cid)| format!("CID{cid}"))
                    .collect();
                writeln!(
                    out,
                    "| `{:#x}..{:#x}` | {} | {} |",
                    window.start,
                    window.end,
                    cids.join(", "),
                    code(&window.origins)
                )
                .unwrap();
            }
        }

        out.push_str(
            "\n## Clocks\n\n\
             No `&rcc` entry is needed. A peripheral's clock gate follows its own entry above, \
             and controller firmware never changes a kernel clock's rate.\n",
        );
        if self.lists.contains_key("hsem") {
            out.push_str(
                "\n## Semaphores\n\n\
                 `&hsem` must also map each processor to its core in `st,proccid`, for example \
                 `<1 RIF_CID1>, <2 RIF_CID2>`.\n",
            );
        }
        out
    }
}

/// The core a resource is granted to, with the manifest key that asked for it.
fn owner(ir: &SystemIr, id: ResourceId) -> Option<(VisibleCore, ManifestPath)> {
    ir[id].grants.iter().find_map(|grant| {
        let core = match grant.owner {
            Owner::Core(core) => core,
            Owner::Platform(PlatformUser::TimeDriver) => {
                ir.functions().iter().find_map(|function| match function {
                    Function::TimeDriver { core, timer, .. } if *timer == Some(id) => Some(*core),
                    _ => None,
                })?
            }
            _ => return None,
        };
        Some((core, grant.origin.path.clone()))
    })
}

fn rif_window(
    rif: RifMemory,
    region: &MemoryRegion,
    base: u32,
    length: u32,
    access: Access,
    origin: &ManifestPath,
) -> Window {
    let (start, end) = match rif.unit {
        RifMemoryUnit::Risab => (
            base & !(RISAB_PAGE - 1),
            (u64::from(base) + u64::from(length)).next_multiple_of(u64::from(RISAB_PAGE)),
        ),
        RifMemoryUnit::Risal => (region.base, region.end()),
    };
    Window {
        start,
        end,
        access,
        origins: vec![origin.clone()],
    }
}

/// `PG9` is pin 9 of `gpiog`.
fn bank_and_pin(pad: &str) -> Option<(String, u32)> {
    let rest = pad.strip_prefix('P')?;
    let bank = rest.chars().next().filter(char::is_ascii_uppercase)?;
    let pin = rest[1..].parse().ok()?;
    Some((format!("gpio{}", bank.to_ascii_lowercase()), pin))
}

const fn is_secure(party: Party) -> bool {
    matches!(
        party,
        Party::AcoreSecure | Party::Mcore { secure: true, .. }
    )
}

const fn security(secure: bool) -> &'static str {
    if secure { "RIF_SEC" } else { "RIF_NSEC" }
}

fn join(origins: &[ManifestPath]) -> String {
    let origins: Vec<_> = origins.iter().map(ToString::to_string).collect();
    origins.join(", ")
}

fn code(origins: &[ManifestPath]) -> String {
    let origins: Vec<_> = origins.iter().map(|origin| format!("`{origin}`")).collect();
    origins.join(", ")
}
