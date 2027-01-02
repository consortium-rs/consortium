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

//! The i.MX 95/952 System Manager configuration lines a manifest depends on.
//!
//! The System Manager grants each logical machine (LM) its peripherals, pads and
//! memory from a configuration compiled into its image (`imx-sm`
//! `configs/*.cfg`, through `configtool.pl`). Consortium does not build that
//! image, so [`plan`] maps the grants of the M7 and of Linux onto System Manager
//! resource names and [`Plan::files`] prints them as lines to merge by hand,
//! with a report saying where (SUP-C3.5).
//!
//! Owning a device resource carries the rest of what using it needs: `LPUART3`
//! expands to its power domain, `CLK_LPUART3`, its MBC slot, its daisy inputs
//! and `PERLPI_LPUART3` (`devices/MIMX95/configtool/wakeupmix.cfg`), at the
//! `api=` level of the machine's `OWNER:` default. So no `CLK_*` line is printed
//! for a peripheral's clock; `HIL S2` measured the same on the FRDM (all rights
//! on LPUART3's clock, none on LPI2C1's, with no `CLK_*` line under `LM1`).

use std::{collections::BTreeMap, fmt::Write as _};

use consortium_data::sm::SmNames;
use consortium_data::{
    config::{McoreName, VisibleCore},
    database::{MemoryRegionType, ScmiChannelKind, SmtCheck},
    signal::Mux,
};

use crate::{
    CfgError,
    ir::{
        Function, Owner, PlatformUser, ResourceId, ResourceInfo, ResourceKey, SystemIr, WindowSide,
    },
    resolve::Report,
    source::ManifestPath,
    target::Family,
};

pub(crate) const REPORT_NAME: &str = "README.md";

/// The M7's tightly coupled memories, from its own address map to the system
/// bus the System Manager guards (Linux `imx_rproc_att_imx95_m7`; i.MX 952 is
/// assumed to match until a board shows otherwise).
const M7_TCM: [(u64, u64, u64); 2] = [
    (0x0000_0000, 0x203c_0000, 0x4_0000),
    (0x2000_0000, 0x2040_0000, 0x4_0000),
];

/// A logical machine, by the `name=` NXP's configurations give it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Machine {
    M7,
    Ap,
}

impl Machine {
    fn of(core: VisibleCore) -> Option<Self> {
        match core {
            VisibleCore::Ap => Some(Self::Ap),
            VisibleCore::Mcore(McoreName::Cm7) => Some(Self::M7),
            _ => None,
        }
    }

    const fn name(self) -> &'static str {
        match self {
            Self::M7 => "M7",
            Self::Ap => "AP",
        }
    }

    const fn description(self) -> &'static str {
        match self {
            Self::M7 => "the Cortex-M7 (`LM1` in NXP's rpmsg configurations)",
            Self::Ap => {
                "Linux on the Cortex-A55 (`LM2`, whose non-secure agent `AP-NS` runs Linux)"
            }
        }
    }
}

/// How a line grants its resource, by the macro names every NXP configuration
/// defines per machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Grant {
    /// `OWNER`: the machine owns the resource.
    Owner,
    /// `ACCESS`: the machine uses a resource another one may also use (an
    /// eDMA controller's management page).
    Access,
    /// `DATA`: read-write memory.
    Data,
    /// `EXEC`: memory the machine also executes from.
    Exec,
}

impl Grant {
    const fn keyword(self) -> &'static str {
        match self {
            Self::Owner => "OWNER",
            Self::Access => "ACCESS",
            Self::Data => "DATA",
            Self::Exec => "EXEC",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Section {
    Resources,
    Pins,
    Memory,
}

/// A machine's lines by section, then by resource name and start (memory
/// lines share a name).
type Lines = BTreeMap<Section, BTreeMap<(String, u64), Line>>;

#[derive(Debug)]
struct Line {
    grant: Grant,
    /// Inclusive memory range, for `DATA`/`EXEC`.
    range: Option<(u64, u64)>,
    /// What the line is for, beside its manifest keys.
    what: String,
    origins: Vec<ManifestPath>,
}

/// The System Manager lines each machine needs.
#[derive(Debug)]
pub(crate) struct Plan {
    chip: &'static str,
    file: &'static str,
    /// Which shipped configuration a board boots, for the report.
    board: &'static str,
    source: String,
    /// Lines by machine, then section, then resource name (memory lines by
    /// name and start).
    machines: BTreeMap<Machine, Lines>,
    /// The record's SCMI channels, for the report.
    agent: Option<(String, String, Vec<String>)>,
}

/// Map every M7 and Linux grant to the System Manager resource that carries it.
pub(crate) fn plan(ir: &SystemIr, report: &mut Report<'_>) -> Result<Option<Plan>, CfgError> {
    let target = ir.target();
    if target.family != Family::Imx95 {
        return Ok(None);
    }
    let Some(names) = consortium_data::sm::load(&target.chip)? else {
        return Ok(None);
    };
    // `legalize` gives every core the manifest uses a time driver, and the
    // firmware a remoteproc layout; the SCMI record alone does not count.
    let has_m7 = ir.functions().iter().any(|function| match function {
        Function::Remoteproc { core, .. } | Function::TimeDriver { core, .. } => {
            Machine::of(*core) == Some(Machine::M7)
        }
        _ => false,
    });
    if !has_m7 {
        return Ok(None);
    }
    let (chip, file, board) = match target.database.name.as_str() {
        "MIMX952" => (
            "i.MX 952",
            "imx952-sm.cfg.snippet",
            "NXP's i.MX 952 boards boot `configs/other/mx952frdmrpmsg.cfg` or \
             `configs/other/mx952evkrpmsg.cfg`",
        ),
        "MIMX937" => (
            "i.MX 937",
            "imx937-sm.cfg.snippet",
            "imx-sm's only i.MX 937 configuration with an M7 agent for Linux messaging is \
             `configs/other/mx937frdmrpmsg.cfg`",
        ),
        _ => (
            "i.MX 95",
            "imx95-sm.cfg.snippet",
            "the FRDM-IMX95 boots `configs/other/mx95frdmrpmsg.cfg`",
        ),
    };
    let mut plan = Plan {
        chip,
        file,
        board,
        source: names.source().to_owned(),
        machines: BTreeMap::new(),
        agent: None,
    };
    plan.resources(ir, &names, report)?;
    plan.functions(ir, &names, report)?;
    plan.conflicts(report)?;
    Ok(Some(plan))
}

fn unmapped(resource: impl ToString, machine: Machine, detail: impl Into<String>) -> CfgError {
    CfgError::SmUnmapped {
        resource: resource.to_string(),
        machine: machine.name().into(),
        detail: detail.into(),
    }
}

impl Plan {
    fn add(&mut self, machine: Machine, section: Section, name: String, line: Line) {
        let start = line.range.map_or(0, |(start, _)| start);
        self.machines
            .entry(machine)
            .or_default()
            .entry(section)
            .or_default()
            .entry((name, start))
            .and_modify(|existing| {
                if let (Some((_, end)), Some((_, other))) = (&mut existing.range, line.range) {
                    *end = (*end).max(other);
                }
                // A shared page needs the stronger grant (`OWNER` over `ACCESS`,
                // `EXEC` over `DATA`): the enum orders them weakest last.
                existing.grant = existing.grant.min(line.grant);
                for origin in &line.origins {
                    if !existing.origins.contains(origin) {
                        existing.origins.push(origin.clone());
                    }
                }
            })
            .or_insert(line);
    }

    /// Several manifest keys can name one System Manager resource (`FLEXSPI`
    /// and `OTFAD` are both `FLEXSPI1`), and a resource takes one owner. Give
    /// it to two machines and neither configuration can be right.
    fn conflicts(&self, report: &mut Report<'_>) -> Result<(), CfgError> {
        let mut owners: BTreeMap<&str, (Machine, &Line)> = BTreeMap::new();
        for (machine, lines) in &self.machines {
            for section in [Section::Resources, Section::Pins] {
                for ((name, _), line) in lines.get(&section).into_iter().flatten() {
                    if line.grant != Grant::Owner {
                        continue;
                    }
                    match owners.get(name.as_str()) {
                        Some((other, first)) if other != machine => report(
                            CfgError::RifConflict {
                                first: first.what.clone(),
                                second: line.what.clone(),
                                unit: format!("the System Manager resource {name}"),
                            },
                            line.origins[0].clone(),
                            first.origins.first().cloned(),
                        )?,
                        Some(_) => {}
                        None => {
                            owners.insert(name, (*machine, line));
                        }
                    }
                }
            }
        }
        Ok(())
    }

    fn resources(
        &mut self,
        ir: &SystemIr,
        names: &SmNames,
        report: &mut Report<'_>,
    ) -> Result<(), CfgError> {
        let m7 = ir.target().chipmap(VisibleCore::Mcore(McoreName::Cm7))?;
        for (index, resource) in ir.resources().iter().enumerate() {
            let Some((machine, origin)) = owner(ir, ResourceId(index)) else {
                continue;
            };
            let line = |grant, what: String| Line {
                grant,
                range: None,
                what,
                origins: vec![origin.clone()],
            };
            match &resource.key {
                ResourceKey::Peripheral(name) | ResourceKey::GpioPort(name) => {
                    let singleton = singleton(resource, name);
                    let Some(sm) = names.peripheral(&singleton) else {
                        report(
                            unmapped(
                                &resource.key,
                                machine,
                                "the System Manager names no resource at its address",
                            ),
                            origin,
                            None,
                        )?;
                        continue;
                    };
                    // Steered sources need access to the M7 steering block as well
                    // as the device. add() combines all requesting manifest paths.
                    if machine == Machine::M7
                        && let Some(map) = m7
                        && let Some(device) = map.peripheral(&singleton)
                        && device
                            .irqs
                            .iter()
                            .any(|line| map.steering(&line.irq).is_some())
                    {
                        let Some(steer) = names.peripheral("IRQSTEER") else {
                            report(
                                unmapped(&resource.key, machine, "no M7 IRQSTEER resource"),
                                origin,
                                None,
                            )?;
                            continue;
                        };
                        self.add(
                            machine,
                            Section::Resources,
                            steer.into(),
                            line(Grant::Owner, "IRQSTEER".into()),
                        );
                    }
                    self.add(
                        machine,
                        Section::Resources,
                        sm.into(),
                        line(Grant::Owner, singleton),
                    );
                }
                ResourceKey::DoorbellWindow { block, side } => {
                    let side = match side {
                        WindowSide::A => "A",
                        WindowSide::B => "B",
                        WindowSide::Shared => continue,
                    };
                    let block = block.to_ascii_uppercase();
                    let singleton = format!("{block}_MU{side}");
                    // The CM7's dump lists only the windows it can reach; the
                    // System Manager names every window `MU<n>_<side>`.
                    let fallback = format!("{block}_{side}");
                    let sm = names
                        .peripheral(&singleton)
                        .or_else(|| names.is_resource(&fallback).then_some(fallback.as_str()));
                    let Some(sm) = sm else {
                        report(
                            unmapped(&resource.key, machine, "no MU window of that name"),
                            origin,
                            None,
                        )?;
                        continue;
                    };
                    self.add(
                        machine,
                        Section::Resources,
                        sm.into(),
                        line(Grant::Owner, format!("{singleton} window")),
                    );
                }
                ResourceKey::DmaChannel(name) => {
                    let upper = name.to_ascii_uppercase();
                    let channel = upper
                        .rsplit_once("_CH")
                        .and_then(|(controller, index)| Some((controller, index.parse().ok()?)));
                    let Some((channel, mp)) = channel
                        .and_then(|(controller, index)| names.dma_channel(controller, index))
                    else {
                        report(
                            unmapped(
                                &resource.key,
                                machine,
                                "the System Manager grants no channel resource for it",
                            ),
                            origin,
                            None,
                        )?;
                        continue;
                    };
                    self.add(
                        machine,
                        Section::Resources,
                        mp.into(),
                        line(Grant::Access, format!("{upper}'s controller")),
                    );
                    self.add(
                        machine,
                        Section::Resources,
                        channel.into(),
                        line(Grant::Owner, upper),
                    );
                }
                // A GPIO pin's pad is granted as a resource of its own.
                ResourceKey::Pad(pad)
                    if !matches!(
                        resource.info,
                        ResourceInfo::Pad {
                            mux: Mux::Dedicated,
                            ..
                        }
                    ) =>
                {
                    let Some(sm) = names.pin(pad) else {
                        report(
                            unmapped(&resource.key, machine, "no System Manager pin of that name"),
                            origin,
                            None,
                        )?;
                        continue;
                    };
                    self.add(machine, Section::Pins, sm, line(Grant::Owner, pad.clone()));
                }
                // Doorbell lines come with their MU window, clocks with their
                // device, and memory is planned per function below.
                _ => {}
            }
        }
        Ok(())
    }

    fn functions(
        &mut self,
        ir: &SystemIr,
        names: &SmNames,
        report: &mut Report<'_>,
    ) -> Result<(), CfgError> {
        let database = &ir.target().database;
        let alias = database
            .memory
            .aliases
            .iter()
            .find(|alias| !alias.secure)
            .map_or(0, |alias| u64::from(alias.offset));
        // A shared window's system address: SRAM is reached through the
        // non-secure alias, DRAM as written.
        let system = |base: u32, length: u32| {
            let sram = database.memory.regions.iter().any(|region| {
                region.r#type == MemoryRegionType::Sram && region.contains(base, length)
            });
            let base = u64::from(base) + if sram { alias } else { 0 };
            (base, base + u64::from(length))
        };

        for function in ir.functions() {
            match function {
                Function::IpcChannel(channel) => {
                    let (begin, end) = {
                        let memory = ir.memory(channel.memory);
                        system(memory.base, memory.length)
                    };
                    for endpoint in &channel.endpoints {
                        let Some(machine) = Machine::of(endpoint.party.core()) else {
                            continue;
                        };
                        self.memory(
                            names,
                            report,
                            machine,
                            Grant::Data,
                            (begin, end),
                            format!("IPC channel `{}`", channel.name),
                            ir[channel.memory].grants[0].origin.path.clone(),
                        )?;
                    }
                }
                Function::Wired {
                    core,
                    dma: Some((_, memory)),
                    link,
                    ..
                } => {
                    if let Some(machine) = Machine::of(*core) {
                        let region = ir.memory(*memory);
                        self.memory(
                            names,
                            report,
                            machine,
                            Grant::Data,
                            system(region.base, region.length),
                            format!("UART DMA for {}", link.name),
                            ir[*memory].grants[0].origin.path.clone(),
                        )?;
                    }
                }
                Function::DebugRing { core, memory, .. } => {
                    let range = {
                        let region = ir.memory(*memory);
                        system(region.base, region.length)
                    };
                    for machine in [Machine::of(*core), Some(Machine::Ap)]
                        .into_iter()
                        .flatten()
                    {
                        self.memory(
                            names,
                            report,
                            machine,
                            Grant::Data,
                            range,
                            format!("{core} debug ring"),
                            ir[*memory].grants[0].origin.path.clone(),
                        )?;
                    }
                }
                Function::Remoteproc { core, regions } => {
                    let Some(machine) = Machine::of(*core) else {
                        continue;
                    };
                    for &region in regions {
                        let resource = &ir[region];
                        let ResourceInfo::RemoteprocMemory { origin, length, .. } = resource.info
                        else {
                            continue;
                        };
                        let path = resource.grants[0].origin.path.clone();
                        // The M7 runs from TCM through its own port; the System
                        // Manager only guards the system-bus view, which the
                        // loader on Linux writes through.
                        let (range, grant) = match M7_TCM.iter().find(|(local, _, size)| {
                            *local <= origin && origin + length <= local + size
                        }) {
                            Some((local, system, _)) => {
                                let begin = origin - local + system;
                                ((begin, begin + length), Grant::Data)
                            }
                            None => ((origin, origin + length), Grant::Exec),
                        };
                        let what = format!("{core} firmware at {origin:#x}");
                        self.memory(
                            names,
                            report,
                            machine,
                            grant,
                            range,
                            what.clone(),
                            path.clone(),
                        )?;
                        self.memory(names, report, Machine::Ap, Grant::Data, range, what, path)?;
                    }
                }
                Function::ScmiAgent { record, .. } => {
                    let scmi = &database.platform.scmi[*record];
                    self.agent = Some((
                        scmi.agent.clone(),
                        scmi.doorbell.clone(),
                        scmi.channels
                            .iter()
                            .map(|channel| {
                                let check = match channel.check {
                                    SmtCheck::None => "",
                                    SmtCheck::Crc32 => ", check=crc32",
                                };
                                let kind = match channel.kind {
                                    ScmiChannelKind::A2p => "a2p",
                                    ScmiChannelKind::P2aNotify => "p2a_notify",
                                    ScmiChannelKind::P2aPriority => "p2a_priority",
                                };
                                format!(
                                    "db={}, xport=smt{check}, rpc=scmi, type={kind}",
                                    channel.db
                                )
                            })
                            .collect(),
                    ));
                }
                _ => {}
            }
        }
        Ok(())
    }

    #[expect(clippy::too_many_arguments, reason = "one call per memory function")]
    fn memory(
        &mut self,
        names: &SmNames,
        report: &mut Report<'_>,
        machine: Machine,
        grant: Grant,
        (begin, end): (u64, u64),
        what: String,
        origin: ManifestPath,
    ) -> Result<(), CfgError> {
        let Some(memory) = names.memory(begin, end) else {
            report(
                unmapped(
                    format!("memory {begin:#x}..{end:#x}"),
                    machine,
                    "no System Manager memory covers it",
                ),
                origin,
                None,
            )?;
            return Ok(());
        };
        let name = memory.name.clone();
        self.add(
            machine,
            Section::Memory,
            name,
            Line {
                grant,
                range: Some((begin, end - 1)),
                what,
                origins: vec![origin],
            },
        );
        Ok(())
    }

    pub(crate) fn files(&self) -> Vec<(String, String)> {
        vec![
            (self.file.into(), self.snippet()),
            (REPORT_NAME.into(), self.report()),
        ]
    }

    fn snippet(&self) -> String {
        let mut out = format!(
            "# Generated by Consortium: the System Manager configuration lines this\n\
             # manifest needs on the {}, by logical machine. This is not a whole\n\
             # configuration: merge the lines as README.md beside this file says.\n\
             # Names are those of {}.\n",
            self.chip, self.source
        );
        for (machine, sections) in &self.machines {
            write!(
                out,
                "\n#==========================================================================#\n\
                 # LM name=\"{}\"\n\
                 #==========================================================================#\n",
                machine.name()
            )
            .unwrap();
            for (section, lines) in sections {
                let title = match section {
                    Section::Resources => "Resources",
                    Section::Pins => "Pins",
                    Section::Memory => "Memory",
                };
                write!(out, "\n# {title}\n\n").unwrap();
                for ((name, _), line) in lines {
                    let mut text = format!("{name:<20}{}", line.grant.keyword());
                    if let Some((begin, end)) = line.range {
                        write!(text, ", begin={begin:#011X}, end={end:#011X}").unwrap();
                        // `configtool.pl` reads lowercase `0x`.
                        text = text.replace("0X", "0x");
                    }
                    // At least two spaces before the comment, as NXP's files have.
                    let width = text.len().max(56) + 2;
                    writeln!(
                        out,
                        "{text:<width$}# {}: {}",
                        line.what,
                        join(&line.origins)
                    )
                    .unwrap();
                }
            }
        }
        out
    }

    fn report(&self) -> String {
        let mut out = format!(
            "# {chip} System Manager configuration\n\n\
             On the {chip} the System Manager decides which core may use each peripheral, pad \
             and memory range, from a configuration compiled into its image. `{file}` lists \
             the lines that configuration must contain for this manifest, under each logical \
             machine (LM). Consortium does not build the System Manager: merge the lines, \
             then rebuild it and `imx-boot`. The `imx-boot` variant (`IMXBOOT_VARIANT`) and \
             the build stay with the BSP.\n\n\
             Names are those of {source}.\n\n\
             ## Lines to merge\n\n\
             | LM | Line | For |\n| --- | --- | --- |\n",
            chip = self.chip,
            file = self.file,
            source = self.source,
        );
        for (machine, sections) in &self.machines {
            for lines in sections.values() {
                for ((name, _), line) in lines {
                    let range = line.range.map_or_else(String::new, |(begin, end)| {
                        format!(" `{begin:#x}..={end:#x}`")
                    });
                    writeln!(
                        out,
                        "| `{}` | `{name} {}`{range} | {} |",
                        machine.name(),
                        line.grant.keyword(),
                        code(&line.origins)
                    )
                    .unwrap();
                }
            }
        }
        out.push_str("\n## Where they go\n\n");
        for machine in self.machines.keys() {
            writeln!(
                out,
                "- Lines under `LM name=\"{}\"` belong to {}.",
                machine.name(),
                machine.description()
            )
            .unwrap();
        }
        out.push_str(
            "- Put each line in the section of that LM with the same title (`# Resources`, \
             `# Pins`, `# Memory`), after the LM's `OWNER:`/`ACCESS:`/`DATA:`/`EXEC:` defaults, \
             which give each keyword its permissions.\n\
             - Every resource has exactly one `OWNER`. A line moves a resource: delete it from \
             the LM that has it now (on NXP's boards, usually `LM2`), or the System Manager \
             build rejects the configuration. `ACCESS` may appear under several LMs.\n\
             - A memory line is satisfied by an existing line of the same name whose range \
             contains it (`EXEC` also satisfies `DATA`). Widen or add a range rather than \
             duplicating one.\n\
             - No `CLK_*`, `PD_*` or `PERLPI_*` line is needed: owning a device carries its \
             clock, power domain, daisy inputs and low-power interface, at the level of the \
             LM's `OWNER:` default (`api=all` on NXP's M7 LMs, which lets firmware call \
             `ClockProvider::set_rate`).\n",
        );
        if let Some((agent, doorbell, channels)) = &self.agent {
            write!(
                out,
                "\n## The SCMI channel\n\n\
                 Generated `init()` talks to the System Manager as agent `{agent}` on `{doorbell}`'s \
                 A window. Its LM must keep an `SCMI_AGENT<n> name=\"{agent}\"` with a `MAILBOX` \
                 on that MU and these channels, in this order:\n\n"
            )
            .unwrap();
            for channel in channels {
                writeln!(out, "- `CHANNEL {channel}`").unwrap();
            }
        }
        out.push_str(
            "\n## Building it\n\n\
             1. Copy the board's configuration to `configs/<name>.cfg` and merge the lines. A \
             copy from `configs/other/` needs `../devices` instead of `../../devices` in its \
             `include` line.\n\
             2. `make config=<name> cfg`, then `make config=<name> all`; `make config=<name> \
             info` shows what each LM got.\n\
             3. Put `build/<name>/m33_image.bin` into `imx-boot` (in Yocto, an \
             `imx-system-manager` bbappend), rebuild and flash it.\n\
             4. Disable in Linux's device tree every node whose device moved to the M7: \
             `consortium.dtsi` does this for the devices this manifest gives it.\n\n\
             [Granting resources on the board](https://book.csti.dev/content/reference/support/grants.html#imx-95-and-952) walks through these steps.\n",
        );
        writeln!(out, "\nOf the shipped configurations, {}.", self.board).unwrap();
        out
    }
}

/// The machine a resource is granted to, with the manifest key that asked for it.
fn owner(ir: &SystemIr, id: ResourceId) -> Option<(Machine, ManifestPath)> {
    ir[id].grants.iter().find_map(|grant| {
        let core = match grant.owner {
            Owner::Core(core) => core,
            Owner::Platform(PlatformUser::TimeDriver) => {
                ir.functions().iter().find_map(|function| match function {
                    Function::TimeDriver { core, timer, .. } if *timer == Some(id) => Some(*core),
                    _ => None,
                })?
            }
            Owner::Platform(PlatformUser::ScmiAgent) => {
                ir.functions().iter().find_map(|function| match function {
                    Function::ScmiAgent { core, window, .. } if *window == id => Some(*core),
                    _ => None,
                })?
            }
            _ => return None,
        };
        Some((Machine::of(core)?, grant.origin.path.clone()))
    })
}

/// The chip-dump singleton a peripheral resource names.
fn singleton(resource: &crate::ir::Resource, name: &str) -> String {
    match &resource.info {
        ResourceInfo::Peripheral { singleton } => singleton.clone(),
        _ => name.to_ascii_uppercase(),
    }
}

fn join(origins: &[ManifestPath]) -> String {
    let origins: Vec<_> = origins.iter().map(ToString::to_string).collect();
    origins.join(", ")
}

fn code(origins: &[ManifestPath]) -> String {
    let origins: Vec<_> = origins.iter().map(|origin| format!("`{origin}`")).collect();
    origins.join(", ")
}
