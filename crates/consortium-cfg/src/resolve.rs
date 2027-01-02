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

//! Manifest resolvers and validation for the current schema.

use std::{
    collections::{BTreeSet, HashMap, hash_map::Entry},
    num::NonZeroU32,
};

use consortium_data::{
    config::{Config, IpcPattern, MemoryRegion, Party, VisibleCore, pin::Drive},
    database::{DoorbellWindow, HardwareDoorbellPeripheral},
    signal::Mux,
};

use crate::{
    analysis::memory_layout::{
        LinkerRegionAttributes, LinkerSectionBinding, RemoteprocMemoryLayout,
        RemoteprocMemoryWindow, RemoteprocNamedRegion,
    },
    emit::rust::ipc::DoorbellMeta,
    error::CfgError,
    ir::{
        Access, Driver, Function, Grant, IpcChannel, IpcEndpoint, IrBuilder, Origin, Owner,
        PlatformUser, Reason, ResourceInfo, ResourceKey, WindowSide,
    },
    source::ManifestPath,
    target::Target,
};

pub(crate) mod bsp;
pub(crate) mod clocks;
mod devices;
pub(crate) mod executor;
mod pins;
mod rpmsg;
pub(crate) mod secure_stage;
mod wired;

pub(crate) type Report<'a> =
    dyn FnMut(CfgError, ManifestPath, Option<ManifestPath>) -> Result<(), CfgError> + 'a;

struct SharedWindow {
    path: ManifestPath,
    memory: MemoryRegion,
    cache: bool,
    cores: Vec<VisibleCore>,
}

pub(crate) fn path(key: &str) -> ManifestPath {
    ManifestPath::default().key(key)
}

#[derive(Clone, Copy)]
pub(crate) enum Validation {
    SourceOrder,
    Resolve,
}

pub(crate) struct Resolver<'a> {
    pub(crate) config: &'a Config,
    pub(crate) target: &'a Target,
}

impl Resolver<'_> {
    pub(crate) fn resolve(
        &self,
        remoteproc: HashMap<VisibleCore, RemoteprocMemoryLayout>,
        report: &mut Report<'_>,
    ) -> Result<IrBuilder, CfgError> {
        let mut ir = IrBuilder::new(self.target.clone());
        self.resolve_scmi(&mut ir);
        self.resolve_ipc(&mut ir, report)?;
        self.resolve_rpmsg(&mut ir);
        self.resolve_debug(&mut ir);
        self.resolve_drivers(&mut ir, report)?;
        self.resolve_wired(&mut ir);
        self.resolve_gpio(&mut ir, report)?;
        self.resolve_remoteproc(&mut ir, &remoteproc);
        ir.0.remoteproc = remoteproc;
        ir.0.debug_mode = self.config.dbg.mode;
        Ok(ir)
    }

    fn resolve_scmi(&self, ir: &mut IrBuilder) {
        let database = &self.target.database;
        for (record, agent) in database.platform.scmi.iter().enumerate() {
            let (database_index, doorbell) = database
                .peripheral
                .doorbells
                .iter()
                .enumerate()
                .find(|(_, doorbell)| doorbell.name.eq_ignore_ascii_case(&agent.doorbell))
                .expect("bundled SCMI records refer to a known doorbell");
            let block = doorbell.name.to_ascii_uppercase();
            let side = match agent.window {
                DoorbellWindow::A => WindowSide::A,
                DoorbellWindow::B => WindowSide::B,
            };
            let at = path("platform").key("scmi").index(record);
            let grant = |path| Grant {
                owner: Owner::Platform(PlatformUser::ScmiAgent),
                access: Access::Rw,
                origin: Origin {
                    path,
                    reason: Reason::Generated {
                        by: PlatformUser::ScmiAgent,
                    },
                },
            };
            let info = ResourceInfo::Doorbell { database_index };
            let window = ir.claim(
                ResourceKey::DoorbellWindow {
                    block: block.clone(),
                    side,
                },
                info.clone(),
                grant(at.clone().key("window")),
            );
            let channels = agent
                .channels
                .iter()
                .enumerate()
                .map(|(index, channel)| {
                    let channel_path = at.clone().key("channels").index(index);
                    let line = ir.claim(
                        ResourceKey::DoorbellChannel {
                            block: block.clone(),
                            chan: u32::from(channel.db),
                        },
                        info.clone(),
                        grant(channel_path.clone().key("db")),
                    );
                    let shmem_path = channel_path.key("shmem");
                    let shmem = ir.claim(
                        ResourceKey::Memory(shmem_path.to_string()),
                        ResourceInfo::SharedMemory(channel.shmem),
                        grant(shmem_path),
                    );
                    (line, shmem)
                })
                .collect();
            ir.0.functions.push(Function::ScmiAgent {
                core: agent.core,
                record,
                window,
                channels,
            });
        }
    }

    fn resolve_ipc(&self, ir: &mut IrBuilder, report: &mut Report<'_>) -> Result<(), CfgError> {
        for (declaration, channel) in self.config.ipc.channels.iter().enumerate() {
            let at = path("ipc").key("channel").index(declaration);
            // RPMsg uses the kernel's vrings. Never lower it to a CIPC window or UIO.
            if channel.pattern == IpcPattern::Rpmsg {
                continue;
            }
            let block = channel.doorbell.to_ascii_uppercase();
            let Some(database_index) = self
                .target
                .database
                .peripheral
                .doorbells
                .iter()
                .position(|entry| entry.name.eq_ignore_ascii_case(&block))
            else {
                // The reference check has already reported this doorbell.
                continue;
            };
            let doorbell = &self.target.database.peripheral.doorbells[database_index];
            let meta = match channel.doorbell.parse::<DoorbellMeta>() {
                Ok(meta) => meta,
                Err(error) => {
                    report(
                        CfgError::Manifest(error.to_string()),
                        at.clone().key("doorbell"),
                        None,
                    )?;
                    continue;
                }
            };
            let mut endpoints = HashMap::new();
            let mut parties: Vec<_> = channel.endpoints.iter().collect();
            parties.sort_by_key(|(party, _)| party.to_string());
            for (party, endpoint) in parties {
                let party = *party;
                let party_at = at.clone().key("party").key(party.to_string());
                let Some(entry) = doorbell.parties.iter().find(|entry| entry.core == party) else {
                    continue;
                };
                let owner = Owner::Core(party.core());
                let side = match (doorbell.window_length, entry.window) {
                    (None, _) => WindowSide::Shared,
                    (Some(_), DoorbellWindow::A) => WindowSide::A,
                    (Some(_), DoorbellWindow::B) => WindowSide::B,
                };
                let info = ResourceInfo::Doorbell { database_index };
                let window = ir.claim(
                    ResourceKey::DoorbellWindow {
                        block: block.clone(),
                        side,
                    },
                    info.clone(),
                    declared(owner, party_at.clone()),
                );
                let mut line = |chan, field| {
                    ir.claim(
                        ResourceKey::DoorbellChannel {
                            block: block.clone(),
                            chan,
                        },
                        info.clone(),
                        declared(owner, party_at.clone().key(field)),
                    )
                };
                let Some(chan) = endpoint.chan else { continue };
                let data = line(chan, "chan");
                let ack = endpoint.ack_chan.map(|chan| line(chan, "ack_chan"));
                endpoints.insert(
                    party,
                    IpcEndpoint {
                        party,
                        window,
                        data,
                        ack,
                        message: endpoint.r#type.clone(),
                    },
                );
            }

            let mut active = Vec::with_capacity(2);
            for (role, party) in [
                ("primary", channel.primary),
                ("secondary", channel.secondary),
            ] {
                if let Some(endpoint) = endpoints.get(&party) {
                    if let Some(entry) = doorbell.parties.iter().find(|entry| entry.core == party)
                        && let Some(map) = self.target.chipmap(party.core()).ok().flatten()
                        && let Some(irq) = u16::try_from(entry.irq)
                            .ok()
                            .and_then(|irq| map.irq_by_number(irq))
                        && let Err(error) = refuse_steered_doorbell(
                            map,
                            irq,
                            &format!("doorbell '{}'", channel.doorbell),
                            &party.core(),
                        )
                    {
                        report(error, at.clone().key("doorbell"), None)?;
                    }
                    active.push(endpoint.clone());
                } else {
                    report(
                        CfgError::Manifest(format!(
                            "ipc channel '{}' names {role} party '{party}' but has no matching [party.{party}]",
                            channel.name
                        )),
                        at.clone().key(role),
                        None,
                    )?;
                }
            }
            let Some(memory) = channel.memory() else {
                report(
                    CfgError::Manifest(format!(
                        "ipc channel '{}' uses the memory pattern but sets no config.memory",
                        channel.name
                    )),
                    at.clone().key("config"),
                    None,
                )?;
                continue;
            };
            let memory_at = at.key("config").key("memory");
            let memory_key = ResourceKey::Memory(memory_at.to_string());
            let mut claim_memory = |party: Party| {
                ir.claim(
                    memory_key.clone(),
                    ResourceInfo::SharedMemory(memory),
                    declared(Owner::Core(party.core()), memory_at.clone()),
                )
            };
            claim_memory(channel.primary);
            let memory = claim_memory(channel.secondary);
            let Ok(endpoints) = active.try_into() else {
                continue;
            };
            ir.0.functions.push(Function::IpcChannel(IpcChannel {
                name: channel.name.clone(),
                declaration,
                memory,
                endpoints,
                instance: meta.id,
                mtu: channel.mtu,
                codec: channel.codec,
                cached: channel.cache(),
            }));
        }
        Ok(())
    }

    fn resolve_debug(&self, ir: &mut IrBuilder) {
        let mut cores: Vec<_> = self.config.dbg.cores.iter().collect();
        cores.sort_by_key(|(core, _)| core.to_string());
        for (core, ring) in cores {
            let Some(window) = ring.memory else { continue };
            let at = path("dbg").key(core.to_string()).key("memory");
            let key = ResourceKey::Memory(at.to_string());
            ir.claim(
                key.clone(),
                ResourceInfo::SharedMemory(window),
                declared(Owner::Core(VisibleCore::Ap), at.clone()),
            );
            let memory = ir.claim(
                key,
                ResourceInfo::SharedMemory(window),
                declared(Owner::Core(*core), at),
            );
            ir.0.functions.push(Function::DebugRing {
                core: *core,
                memory,
                mtu: ring.mtu,
            });
        }
    }

    fn resolve_drivers(&self, ir: &mut IrBuilder, report: &mut Report<'_>) -> Result<(), CfgError> {
        let mut peripherals: Vec<_> = self.config.peripheral.iter().collect();
        peripherals.sort_unstable_by_key(|(name, _)| *name);
        let mut names = BTreeSet::new();
        for (name, peripheral) in peripherals {
            let at = path("peripheral").key(name);
            if !pins::identifier(name) || !names.insert(name.to_ascii_uppercase()) {
                report(
                    CfgError::InvalidName(format!("invalid or duplicate peripheral name '{name}'")),
                    at,
                    None,
                )?;
                continue;
            }
            let owner = Owner::Core(peripheral.owner);
            let map = match self.target.chipmap(peripheral.owner) {
                Ok(map) => map,
                Err(error) => {
                    report(error.into(), at.clone().key("owner"), None)?;
                    continue;
                }
            };
            if peripheral.secure {
                report(
                    CfgError::Manifest(format!(
                        "peripheral '{name}' sets `secure = true`, but generated bring-up takes the \
                         chip HAL's peripheral singleton, which names only the non-secure alias; \
                         drive secure peripherals from firmware instead"
                    )),
                    at.clone().key("secure"),
                    None,
                )?;
                continue;
            }
            let kind = self.target.peripheral_kind(name, peripheral.owner);
            if matches!(kind, Some("gpio" | "rgpio")) {
                report(
                    CfgError::GpioRule(format!(
                        "GPIO port '{name}' must be declared by pad under [gpio]"
                    )),
                    at,
                    None,
                )?;
                continue;
            }
            let hw = devices::hardware_config(kind, peripheral, &at, self.target.family, report)?;
            if let Some(map) = map
                && matches!(peripheral.owner, VisibleCore::Mcore(_))
                && let Some(entry) = map.peripheral(name)
                && matches!(entry.kind(), "i2c" | "lpi2c")
                && !entry.irqs.iter().any(|line| line.signal.is_none())
            {
                report(
                    CfgError::Manifest(format!(
                        "i2c peripheral '{name}' has no interrupt entry in the chip map for '{}'",
                        peripheral.owner
                    )),
                    at.clone(),
                    None,
                )?;
            }
            let (key, info) = if let Some(channel) = map.and_then(|map| map.edma_channel(name)) {
                (
                    ResourceKey::DmaChannel(channel.name.clone()),
                    ResourceInfo::Peripheral {
                        singleton: channel.name,
                    },
                )
            } else {
                let entry = map.and_then(|map| map.peripheral(name));
                let singleton =
                    entry.map_or_else(|| name.to_ascii_uppercase(), |entry| entry.name.clone());
                let key = if entry.is_some_and(|entry| entry.kind() == "dma_channel") {
                    ResourceKey::DmaChannel(singleton.clone())
                } else {
                    ResourceKey::Peripheral(singleton.clone())
                };
                let info = match entry {
                    Some(_) => ResourceInfo::Peripheral { singleton },
                    None => ResourceInfo::Unknown,
                };
                (key, info)
            };
            let instance = ir.claim(key, info, declared(owner, at.clone().key("owner")));

            let mut manifest_pins: Vec<_> = peripheral.pin.iter().collect();
            manifest_pins.sort_unstable_by_key(|(signal, _)| *signal);
            let signals = self.target.signals().ok().flatten();
            let pins = manifest_pins
                .into_iter()
                .map(|(signal, pin)| {
                    let pad = pin.pad();
                    let route = signals.and_then(|map| map.signal_route(name, signal, pad));
                    let unknown = if signals.is_some() {
                        ResourceInfo::Error
                    } else {
                        ResourceInfo::Unknown
                    };
                    let mut electrical = pin.config();
                    if matches!(kind, Some("i2c" | "lpi2c"))
                        && (signal.eq_ignore_ascii_case("scl")
                            || signal.eq_ignore_ascii_case("sda"))
                    {
                        electrical.drive.get_or_insert(Drive::OpenDrain);
                    }
                    let info = route.map_or(unknown, |route| ResourceInfo::Pad {
                        mux: route.mux,
                        electrical,
                    });
                    let id = ir.claim(
                        ResourceKey::Pad(pad.to_ascii_uppercase()),
                        info,
                        declared(owner, at.clone().key("pin").key(signal)),
                    );
                    (signal.clone(), id)
                })
                .collect();

            let devices = self.resolve_devices(ir, name, kind, peripheral, &at, report)?;
            let gpio_cs_pcs = devices::gpio_chip_select(
                self.target.family,
                name,
                peripheral,
                &devices,
                &at,
                report,
            )?;
            ir.0.functions.push(Function::Driver(Driver {
                name: name.clone(),
                instance,
                pins,
                hw,
                devices,
                gpio_cs_pcs,
                clock: None,
            }));
        }
        Ok(())
    }

    fn resolve_remoteproc(
        &self,
        ir: &mut IrBuilder,
        layouts: &HashMap<VisibleCore, RemoteprocMemoryLayout>,
    ) {
        let mut layouts: Vec<_> = layouts.values().collect();
        layouts.sort_by_key(|layout| layout.core.to_string());
        for layout in layouts {
            let at = path("remoteproc").key(layout.core.to_string());
            let mut add = |at: ManifestPath, window: RemoteprocMemoryWindow, grant: Grant| {
                ir.claim(
                    ResourceKey::Memory(at.to_string()),
                    ResourceInfo::RemoteprocMemory {
                        origin: window.origin,
                        length: window.length,
                        reserved: window.reserve,
                    },
                    grant,
                )
            };
            let mut regions = Vec::new();
            let mut secure_regions = Vec::new();
            for (part, window) in [
                ("vector", layout.vector.window),
                ("flash", layout.flash),
                ("shmem", layout.shmem.window),
                ("ram", layout.ram),
            ] {
                let region = at.clone().key(part);
                // Linux loads the resource table. The i.MX 93 secure stage
                // must leave its system TCM block out of the CM33 grants.
                if layout.secure_stage && part == "shmem" {
                    add(region.clone(), window, declared(Owner::Bsp, region));
                } else {
                    regions.push(add(
                        region.clone(),
                        window,
                        declared(Owner::Core(layout.core), region),
                    ));
                }
            }
            for region in &layout.regions {
                let region_path = at.clone().key("regions").key(&region.name);
                if layout.secure_stage && secure_stage::is_stage_region(&region.name) {
                    let by = PlatformUser::SecureStage;
                    secure_regions.push(add(
                        region_path,
                        region.window,
                        Grant {
                            owner: Owner::Platform(by),
                            access: Access::Rw,
                            origin: Origin {
                                path: at.clone().key("secure_stage"),
                                reason: Reason::Generated { by },
                            },
                        },
                    ));
                } else {
                    regions.push(add(
                        region_path.clone(),
                        region.window,
                        declared(Owner::Core(layout.core), region_path),
                    ));
                }
            }
            if let Ok(regions) = secure_regions.try_into() {
                ir.0.functions.push(Function::SecureStage {
                    core: layout.core,
                    regions,
                });
            }
            ir.0.functions.push(Function::Remoteproc {
                core: layout.core,
                regions,
            });
        }
    }

    pub(crate) fn validate_with(
        &self,
        validation: Validation,
        report: &mut Report<'_>,
    ) -> Result<HashMap<VisibleCore, RemoteprocMemoryLayout>, CfgError> {
        let chip = &self.config.profile.chip;
        consortium_core::log::trace!("validating manifest against chip '{}'", chip);

        let mut endpoints: Vec<_> = self.config.endpoints.keys().collect();
        endpoints.sort_by_key(|party| party.to_string());
        for party in endpoints {
            if !self.target.has_core(party.core()) {
                report(
                    CfgError::EndpointNotVisible {
                        core: party.core().to_string(),
                        chip: chip.clone(),
                        available: self.target.controller_cores(),
                    },
                    path("endpoints").key(party.to_string()),
                    None,
                )?;
            }
        }

        let windows = self.shared_windows();
        let windows = self.validate_memory(&windows, validation, report)?;
        self.validate_ipc(validation, report)?;
        self.validate_wired(report)?;
        self.validate_dbg(report)?;
        // After IPC and dbg, so an unknown core or a doorbell party the chip
        // lacks reports as that rather than as a window the core cannot reach.
        self.validate_memory_access(&windows, report)?;
        let remoteproc = self.remoteproc_layouts(report)?;
        self.validate_rpmsg(&remoteproc, &windows, report)?;
        if matches!(validation, Validation::SourceOrder) {
            self.validate_remoteproc_overlap(&windows, &remoteproc, report)?;
        }

        let mut peripherals: Vec<_> = self.config.peripheral.iter().collect();
        peripherals.sort_unstable_by_key(|(name, _)| *name);
        for (name, peripheral) in peripherals {
            let owner_path = path("peripheral").key(name).key("owner");
            consortium_core::log::trace!(
                "validating peripheral '{}' owned by '{}'",
                name,
                peripheral.owner
            );
            if !self.target.has_core(peripheral.owner) {
                consortium_core::log::trace!("peripheral '{}' owner not visible on chip", name);
                report(
                    CfgError::OwnerNotVisible(
                        name.clone(),
                        peripheral.owner.to_string(),
                        chip.clone(),
                    ),
                    owner_path,
                    None,
                )?;
                continue;
            }

            // A coprocessor may only own a peripheral its core can actually
            // reach. The owning core's chip dump lists exactly those peripherals,
            // so presence in that map is the accessibility filter. AP-owned
            // peripherals are surfaced to Linux via the DTS transpilers instead,
            // so they are not checked here. When no dump is bundled for the
            // owning core, the filter cannot be applied and the peripheral is
            // left unvalidated (it also gets no generated bring-up).
            if let VisibleCore::Mcore(_) = peripheral.owner {
                let core = peripheral.owner.to_string();
                match self.target.chipmap(peripheral.owner) {
                    Ok(Some(map)) => {
                        if !map.contains_peripheral(name) && map.edma_channel(name).is_none() {
                            consortium_core::log::trace!(
                                "peripheral '{}' absent from chip map for core '{}'",
                                name,
                                core
                            );
                            report(
                                CfgError::PeripheralNotOnCore {
                                    name: name.clone(),
                                    core,
                                    chip: chip.clone(),
                                },
                                owner_path,
                                None,
                            )?;
                        }
                    }
                    Ok(None) => {
                        consortium_core::log::trace!(
                            "no chip map bundled for core '{}'; skipping peripheral accessibility check",
                            core
                        );
                    }
                    Err(err) => {
                        consortium_core::log::trace!(
                            "chip map load failed for core '{}': {}",
                            core,
                            err
                        );
                        report(err.into(), owner_path, None)?;
                    }
                }
            }
        }

        self.validate_pins(validation, report)?;
        Ok(remoteproc)
    }

    /// Checks every `[peripheral.<name>] pin.<signal> = "<pad>"` against the
    /// chip's signal map: the pad must be able to carry `<NAME>_<SIGNAL>`, must
    /// be bonded out in the chip's package when `[profile] chip` names one, and
    /// may be assigned only once across the manifest.
    ///
    /// A chip with no bundled signal map is left unchecked.
    fn validate_pins(
        &self,
        validation: Validation,
        report: &mut Report<'_>,
    ) -> Result<(), CfgError> {
        let chip = &self.config.profile.chip;
        if self.config.peripheral.values().all(|p| p.pin.is_empty()) {
            return Ok(());
        }
        let map = match self.target.signals() {
            Ok(Some(map)) => map,
            Ok(None) => {
                consortium_core::log::trace!(
                    "no signal map bundled for '{}'; pins unchecked",
                    chip
                );
                return Ok(());
            }
            Err(err) => return report(err.into(), path("profile").key("chip"), None),
        };
        let package = self.target.package()?;

        let mut names: Vec<&String> = self.config.peripheral.keys().collect();
        names.sort();
        let mut taken = HashMap::new();
        for name in names {
            let mut pins: Vec<_> = self.config.peripheral[name].pin.iter().collect();
            pins.sort_by_key(|(signal, _)| *signal);
            for (signal, assignment) in pins {
                let pad = assignment.pad();
                let pin = path("peripheral").key(name).key("pin").key(signal);
                pins::check_pad_config(self.target.family, assignment.config(), &pin, report)?;
                let function = format!("{name}_{signal}").to_ascii_uppercase();
                let routes = map.signal_routes(name, signal);
                if routes.is_empty() {
                    report(
                        CfgError::PinSignalUnknown {
                            peripheral: name.clone(),
                            signal: signal.clone(),
                            function,
                            chip: chip.clone(),
                        },
                        pin,
                        None,
                    )?;
                    continue;
                }
                let Some(route) = routes.iter().find(|r| r.pad.eq_ignore_ascii_case(pad)) else {
                    let mut allowed: Vec<&str> = routes.iter().map(|r| r.pad.as_str()).collect();
                    allowed.sort_unstable();
                    allowed.dedup();
                    report(
                        CfgError::PinCannotCarry {
                            peripheral: name.clone(),
                            signal: signal.clone(),
                            pad: pad.into(),
                            function,
                            allowed: allowed.join(", "),
                        },
                        pin,
                        None,
                    )?;
                    continue;
                };
                if route.mux == Mux::Dedicated && assignment.config() != Default::default() {
                    report(
                        CfgError::PadConfig(format!(
                            "dedicated pad '{pad}' has no configurable pin-controller settings"
                        )),
                        pin.clone(),
                        None,
                    )?;
                }
                if let Some(package) = package {
                    let bonded = map
                        .pad(pad)
                        .and_then(|p| p.packages.as_ref())
                        .is_none_or(|packages| packages.contains(&package.name));
                    if !bonded {
                        report(
                            CfgError::PinNotInPackage {
                                peripheral: name.clone(),
                                signal: signal.clone(),
                                pad: pad.into(),
                                package: package.name.clone(),
                                chip: chip.clone(),
                            },
                            pin,
                            None,
                        )?;
                        continue;
                    }
                }
                if matches!(validation, Validation::Resolve) {
                    continue;
                }
                let owner = format!("{name}.{signal}");
                match taken.entry(pad.to_ascii_uppercase()) {
                    Entry::Vacant(slot) => {
                        slot.insert((owner, pin));
                    }
                    Entry::Occupied(slot) => {
                        let (first, first_pin) = slot.get();
                        report(
                            CfgError::PinConflict {
                                pad: pad.into(),
                                first: first.clone(),
                                second: owner,
                            },
                            pin,
                            Some(first_pin.clone()),
                        )?;
                    }
                }
            }
        }
        Ok(())
    }

    fn validate_remoteproc_overlap(
        &self,
        shared: &[&SharedWindow],
        layouts: &HashMap<VisibleCore, RemoteprocMemoryLayout>,
        report: &mut Report<'_>,
    ) -> Result<(), CfgError> {
        let mut layouts: Vec<_> = layouts.values().collect();
        layouts.sort_by_key(|layout| layout.core.to_string());
        for layout in layouts {
            let core_path = path("remoteproc").key(layout.core.to_string());
            let windows = [
                (core_path.clone().key("vector"), layout.vector.window),
                (core_path.clone().key("flash"), layout.flash),
                (core_path.clone().key("shmem"), layout.shmem.window),
                (core_path.clone().key("ram"), layout.ram),
            ]
            .into_iter()
            .chain(layout.regions.iter().map(|region| {
                (
                    core_path.clone().key("regions").key(&region.name),
                    region.window,
                )
            }));
            for (window_name, window) in windows {
                if !window.reserve {
                    continue;
                }
                let window_end = window.end().expect("layout is validated");
                for region in shared {
                    let start = u64::from(region.memory.base);
                    let end = start + u64::from(region.memory.length);
                    if window.origin < end && start < window_end {
                        report(
                            CfgError::RemoteprocOverlap {
                                window: window_name.to_string(),
                                shared: region.path.to_string(),
                            },
                            window_name.clone(),
                            Some(region.path.clone()),
                        )?;
                    }
                }
            }
        }
        Ok(())
    }

    /// Validates IPC doorbell references, party support, and channel allocation.
    fn validate_ipc(
        &self,
        validation: Validation,
        report: &mut Report<'_>,
    ) -> Result<(), CfgError> {
        let chip = &self.config.profile.chip;
        let mut used_channels = HashMap::new();

        for (index, channel) in self.config.ipc.channels.iter().enumerate() {
            let channel_path = path("ipc").key("channel").index(index);
            consortium_core::log::trace!(
                "validating ipc channel '{}' on doorbell '{}'",
                channel.name,
                channel.doorbell
            );

            if channel.pattern == IpcPattern::Rpmsg {
                continue;
            }
            if channel.config.service.is_some()
                || channel.config.address.is_some()
                || channel.endpoints.values().any(|p| p.foreign)
            {
                report(
                    CfgError::Manifest(
                        "service, address and foreign require pattern = rpmsg".into(),
                    ),
                    channel_path.clone(),
                    None,
                )?;
            }
            for (party, endpoint) in &channel.endpoints {
                if endpoint.chan.is_none() {
                    report(
                        CfgError::Manifest("memory channels require a chan for each party".into()),
                        channel_path.clone().key("party").key(party.to_string()),
                        None,
                    )?;
                }
            }
            if let Some(memory) = channel.memory() {
                let required =
                    consortium_ipc_memory::facts::required_region_len(2, channel.mtu as usize);
                if (memory.length as usize) < required {
                    consortium_core::log::trace!(
                        "ipc channel '{}' region length {:#x} is smaller than aligned layout {:#x}",
                        channel.name,
                        memory.length,
                        required
                    );
                    report(
                        CfgError::IpcRegionTooSmall {
                            channel: channel.name.clone(),
                            length: memory.length,
                            mtu: channel.mtu,
                            required,
                        },
                        channel_path
                            .clone()
                            .key("config")
                            .key("memory")
                            .key("length"),
                        Some(channel_path.clone().key("mtu")),
                    )?;
                }
            }

            if channel.cache() {
                let controller = [channel.secondary, channel.primary]
                    .into_iter()
                    .map(Party::core)
                    .find(|core| *core != VisibleCore::Ap);
                if controller != Some(VisibleCore::Mcore(consortium_data::config::McoreName::Cm7)) {
                    let core = controller
                        .map_or_else(|| VisibleCore::Ap.to_string(), |core| core.to_string());
                    consortium_core::log::trace!(
                        "ipc channel '{}' enables caching on unsupported core '{}'",
                        channel.name,
                        core
                    );
                    report(
                        CfgError::IpcCacheUnsupported {
                            channel: channel.name.clone(),
                            core,
                        },
                        channel_path.clone().key("config").key("cache"),
                        None,
                    )?;
                }
            }
            let Some(doorbell) = self.target.doorbell(&channel.doorbell) else {
                report(
                    self.unknown_doorbell(&channel.doorbell),
                    channel_path.key("doorbell"),
                    None,
                )?;
                continue;
            };

            let mut endpoints: Vec<_> = channel.endpoints.iter().collect();
            endpoints.sort_by_key(|(party, _)| party.to_string());
            for (party, endpoint) in endpoints {
                let party_path = channel_path.clone().key("party").key(party.to_string());
                if !self.target.has_core(party.core()) {
                    consortium_core::log::trace!(
                        "ipc endpoint party '{}' not visible on chip",
                        party
                    );
                    report(
                        CfgError::IpcEndpointNotVisible(
                            channel.name.clone(),
                            party.to_string(),
                            chip.clone(),
                        ),
                        party_path,
                        None,
                    )?;
                    continue;
                }

                if !doorbell.parties.iter().any(|entry| entry.core == *party) {
                    consortium_core::log::trace!(
                        "doorbell '{}' has no party '{}'",
                        doorbell.name,
                        party
                    );
                    report(
                        self.doorbell_party_unavailable(doorbell, *party),
                        party_path,
                        Some(channel_path.clone().key("doorbell")),
                    )?;
                    continue;
                }

                // An acknowledgement line is a doorbell channel like any other, so it goes
                // through the same bounds and collision checks — that is what stops one
                // from silently aliasing a data line or another endpoint's.
                match (channel.ack(), endpoint.ack_chan) {
                    (true, None) => {
                        consortium_core::log::trace!(
                            "ipc channel '{}' party '{}' sets config.ack without an ack_chan",
                            channel.name,
                            party
                        );
                        report(
                            CfgError::IpcAckChannelMissing {
                                channel: channel.name.clone(),
                                party: party.to_string(),
                            },
                            party_path.clone(),
                            Some(channel_path.clone().key("config").key("ack")),
                        )?;
                    }
                    (false, Some(_)) => {
                        consortium_core::log::trace!(
                            "ipc channel '{}' party '{}' declares ack_chan without config.ack",
                            channel.name,
                            party
                        );
                        report(
                            CfgError::IpcAckChannelUnexpected {
                                channel: channel.name.clone(),
                                party: party.to_string(),
                            },
                            party_path.clone().key("ack_chan"),
                            None,
                        )?;
                    }
                    _ => {}
                }

                let ack = endpoint.ack_chan.filter(|_| channel.ack());
                for (key, chan) in [("chan", endpoint.chan), ("ack_chan", ack)] {
                    let Some(chan) = chan else { continue };
                    let chan_path = party_path.clone().key(key);
                    if chan >= doorbell.channels {
                        consortium_core::log::trace!(
                            "doorbell '{}' channel {} out of bounds ({} channels)",
                            doorbell.name,
                            chan,
                            doorbell.channels
                        );
                        report(
                            CfgError::DoorbellChannelUnavailable {
                                doorbell: doorbell.name.clone(),
                                channel: chan,
                                channels: doorbell.channels,
                                chip: chip.clone(),
                                trm: self.target.database.trm.clone(),
                                page: doorbell.channel_page.and_then(NonZeroU32::new),
                            },
                            chan_path,
                            None,
                        )?;
                        continue;
                    }

                    if matches!(validation, Validation::Resolve) {
                        continue;
                    }
                    let key = (doorbell.name.to_ascii_lowercase(), chan);
                    match used_channels.entry(key) {
                        Entry::Vacant(slot) => {
                            slot.insert((*party, chan_path));
                        }
                        Entry::Occupied(slot) => {
                            let (first_party, first_path) = slot.get();
                            report(
                                CfgError::DoorbellChannelDuplicate {
                                    doorbell: doorbell.name.clone(),
                                    channel: chan,
                                    first_party: first_party.to_string(),
                                    second_party: party.to_string(),
                                },
                                chan_path,
                                Some(first_path.clone()),
                            )?;
                        }
                    }
                }
            }
        }

        Ok(())
    }

    /// Validates `[dbg.<core>]` entries: each must name a coprocessor visible
    /// on the chip. The application processor is always the host that decodes
    /// the logs, so it can never be a logger and `[dbg.ap]` is rejected.
    fn validate_dbg(&self, report: &mut Report<'_>) -> Result<(), CfgError> {
        let chip = &self.config.profile.chip;

        let mut cores: Vec<_> = self.config.dbg.cores.keys().collect();
        cores.sort_by_key(|core| core.to_string());
        for core in cores {
            let core_path = path("dbg").key(core.to_string());
            let dbg = &self.config.dbg.cores[core];
            use consortium_data::config::DbgBackend;
            let issue =
                match dbg.backend {
                    DbgBackend::Memory
                        if dbg.memory.is_none() || dbg.link.is_some() || dbg.address.is_some() =>
                    {
                        Some("memory logging requires memory and forbids link and address")
                    }
                    DbgBackend::Memory => None,
                    DbgBackend::Rpmsg if dbg.memory.is_some() => {
                        Some("RPMsg logging cannot specify memory")
                    }
                    DbgBackend::Rpmsg if !(1..=255).contains(&dbg.mtu) => {
                        Some("RPMsg debug mtu must be in 1..=255")
                    }
                    DbgBackend::Rpmsg
                        if dbg.address.is_some_and(|a| {
                            a == 53
                                || a >= 1024
                                || self.config.ipc.channels.iter().any(|c| {
                                    c.secondary.core() == *core && c.config.address == Some(a)
                                })
                        }) =>
                    {
                        Some("RPMsg debug address must be unique, below 1024 and different from 53")
                    }
                    DbgBackend::Rpmsg
                        if !self.config.ipc.channels.iter().any(|c| {
                            Some(&c.name) == dbg.link.as_ref()
                                && c.pattern == IpcPattern::Rpmsg
                                && c.secondary.core() == *core
                                && !c.endpoints.values().any(|p| p.foreign)
                        }) =>
                    {
                        Some("RPMsg logging requires a local Consortium RPMsg link on this core")
                    }
                    _ => None,
                };
            if let Some(reason) = issue {
                report(CfgError::Manifest(reason.into()), core_path.clone(), None)?;
            }
            consortium_core::log::trace!("validating dbg logger on core '{}'", core);
            if *core == VisibleCore::Ap {
                consortium_core::log::trace!("dbg core is the AP host, which cannot be a logger");
                report(CfgError::DbgHostNotLoggable, core_path.clone(), None)?;
            }

            if !self.target.has_core(*core) {
                consortium_core::log::trace!("dbg core '{}' not visible on chip", core);
                report(
                    CfgError::DbgCoreNotVisible {
                        core: core.to_string(),
                        chip: chip.clone(),
                    },
                    core_path,
                    None,
                )?;
            }
        }

        Ok(())
    }

    /// Every shared-memory window in the manifest, with its cache policy and the
    /// cores that access it.
    fn shared_windows(&self) -> Vec<SharedWindow> {
        let mut cores: Vec<_> = self.config.dbg.cores.iter().collect();
        cores.sort_by_key(|(core, _)| core.to_string());
        let mut windows: Vec<_> = cores
            .into_iter()
            .filter_map(|(core, entry)| {
                Some(SharedWindow {
                    path: path("dbg").key(core.to_string()).key("memory"),
                    memory: entry.memory?,
                    cache: false,
                    cores: vec![*core, VisibleCore::Ap],
                })
            })
            .collect();

        for (index, channel) in self.config.ipc.channels.iter().enumerate() {
            if let Some(memory) = channel.memory() {
                windows.push(SharedWindow {
                    path: path("ipc")
                        .key("channel")
                        .index(index)
                        .key("config")
                        .key("memory"),
                    memory,
                    cache: channel.cache(),
                    cores: vec![channel.primary.core(), channel.secondary.core()],
                });
            }
        }
        for (index, link) in self.config.ipc.wired.iter().enumerate() {
            if let consortium_data::config::ipc::WiredConfig::Uart { dma: Some(dma), .. } =
                &link.config
                && let Some(port) = self.config.peripheral.get(&link.peripheral)
            {
                windows.push(SharedWindow {
                    path: path("ipc")
                        .key("wired")
                        .index(index)
                        .key("config")
                        .key("dma")
                        .key("memory"),
                    memory: dma.memory,
                    cache: false,
                    cores: vec![port.owner],
                });
            }
        }
        windows
    }

    /// Checks placement first, then compares only valid windows for overlap.
    fn validate_memory<'a>(
        &self,
        windows: &'a [SharedWindow],
        validation: Validation,
        report: &mut Report<'_>,
    ) -> Result<Vec<&'a SharedWindow>, CfgError> {
        let mut valid = Vec::new();
        for window in windows {
            let name = window.path.to_string();
            match self.validate_memory_region(&name, window.memory, window.cache) {
                Ok(()) => valid.push(window),
                Err(error) => {
                    let label = match &error {
                        CfgError::RegionEmpty { .. } => window.path.clone().key("length"),
                        CfgError::RegionNotCacheAligned { requirement, .. }
                        | CfgError::RegionNotMpuAligned { requirement, .. } => {
                            window.path.clone().key(if requirement.starts_with("base") {
                                "base"
                            } else {
                                "length"
                            })
                        }
                        _ => window.path.clone(),
                    };
                    report(error, label, None)?;
                }
            }
        }

        if matches!(validation, Validation::Resolve) {
            return Ok(valid);
        }
        for (index, left) in valid.iter().enumerate() {
            let a = left.memory;
            let a_end = a.base + a.length;
            for right in valid.iter().skip(index + 1) {
                let b = right.memory;
                let b_end = b.base + b.length;
                if a.base < b_end && b.base < a_end {
                    report(
                        CfgError::RegionOverlap {
                            a: left.path.to_string(),
                            a_base: a.base,
                            a_end,
                            b: right.path.to_string(),
                            b_base: b.base,
                            b_end,
                        },
                        right.path.clone(),
                        Some(left.path.clone()),
                    )?;
                }
            }
        }

        Ok(valid)
    }

    fn validate_memory_region(
        &self,
        name: &str,
        region: MemoryRegion,
        cache: bool,
    ) -> Result<(), CfgError> {
        consortium_core::log::trace!(
            "validating region '{}' base {:#x} length {:#x}",
            name,
            region.base,
            region.length
        );
        // Exclusive end address; a region that wraps past u32::MAX cannot
        // fit in any SRAM window, so treat the overflow as out-of-bounds.
        let Some(end) = region.base.checked_add(region.length) else {
            consortium_core::log::trace!("region '{}' end address overflows", name);
            return Err(self.region_out_of_bounds(name, region.base, region.base));
        };

        if region.length == 0 {
            consortium_core::log::trace!("region '{}' has zero length", name);
            return Err(CfgError::RegionEmpty {
                region: name.to_string(),
            });
        }

        if cache {
            // Cache maintenance is destructive at cache-line granularity. Keep
            // both boundaries on 64-byte lines: this covers AArch64's fixed
            // sweep size and Cortex-M7's 32-byte SCB helper requirement.
            let requirement = if !region.base.is_multiple_of(64) {
                Some("base must be aligned to 64 bytes")
            } else if !region.length.is_multiple_of(64) {
                Some("size must be a multiple of 64 bytes")
            } else {
                None
            };
            if let Some(requirement) = requirement {
                consortium_core::log::trace!(
                    "region '{}' not cache-line aligned: {}",
                    name,
                    requirement
                );
                return Err(CfgError::RegionNotCacheAligned {
                    region: name.to_string(),
                    base: region.base,
                    length: region.length,
                    requirement,
                });
            }
        } else {
            // MPU constraints (ARMv7-M / ARMv8-M): a region's size must be a
            // power of two of at least 32 bytes, and its base must be aligned
            // to that size. Uncached controller mappings need an MPU entry.
            let mpu_requirement = if !region.length.is_power_of_two() {
                Some("size must be a power of two")
            } else if region.length < 32 {
                Some("size must be at least 32 bytes")
            } else if !region.base.is_multiple_of(region.length) {
                Some("base must be aligned to the region size")
            } else {
                None
            };
            if let Some(requirement) = mpu_requirement {
                consortium_core::log::trace!("region '{}' not MPU-aligned: {}", name, requirement);
                return Err(CfgError::RegionNotMpuAligned {
                    region: name.to_string(),
                    base: region.base,
                    length: region.length,
                    requirement,
                });
            }
        }

        let contained = self
            .target
            .database
            .memory
            .regions
            .iter()
            .any(|window| window.contains(region.base, region.length));
        if !contained {
            consortium_core::log::trace!(
                "region '{}' ({:#x}..{:#x}) not contained in any memory window",
                name,
                region.base,
                end
            );
            return Err(self.region_out_of_bounds(name, region.base, end));
        }

        Ok(())
    }

    /// Validates that every core using a shared-memory window may access the
    /// chip memory region holding it (`visible` in the chip database). On a
    /// System-Manager-partitioned chip a window outside that grant bus-faults
    /// on first touch.
    fn validate_memory_access(
        &self,
        windows: &[&SharedWindow],
        report: &mut Report<'_>,
    ) -> Result<(), CfgError> {
        for shared in windows {
            let region = shared.memory;
            let Some(window) = self
                .target
                .database
                .memory
                .regions
                .iter()
                .find(|window| window.contains(region.base, region.length))
            else {
                continue;
            };
            if let Err(error) =
                self.validate_window_access(&shared.path.to_string(), window, &shared.cores)
            {
                report(error, shared.path.clone(), None)?;
            }
        }
        Ok(())
    }

    fn validate_window_access(
        &self,
        name: &str,
        window: &consortium_data::database::MemoryRegion,
        cores: &[VisibleCore],
    ) -> Result<(), CfgError> {
        if let Some(core) = cores.iter().find(|core| !window.visible.contains(core)) {
            consortium_core::log::trace!(
                "region '{}' lies in '{}', which core '{}' cannot access",
                name,
                window.name,
                core
            );
            return Err(CfgError::RegionNotVisible {
                region: name.to_string(),
                window: window.name.clone(),
                core: core.to_string(),
                visible: window
                    .visible
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join(", "),
                chip: self.config.profile.chip.clone(),
            });
        }

        Ok(())
    }

    /// Builds a [`CfgError::RegionOutOfBounds`] annotated with the chip's TRM
    /// URL and the memory-map page(s), so the user knows where to look.
    fn region_out_of_bounds(&self, region: &str, base: u32, end: u32) -> CfgError {
        CfgError::RegionOutOfBounds {
            region: region.to_string(),
            base,
            end,
            chip: self.config.profile.chip.clone(),
            trm: self.target.database.trm.clone(),
            pages: self.target.database.memory.trm_page.clone(),
        }
    }

    /// Builds a [`CfgError::UnknownDoorbell`] listing the doorbells the chip
    /// actually exposes, each with its TRM page.
    fn unknown_doorbell(&self, name: &str) -> CfgError {
        let available = self
            .target
            .database
            .peripheral
            .doorbells
            .iter()
            .map(|entry| match entry.page {
                Some(page) => format!("{} (TRM p. {page})", entry.name),
                None => entry.name.clone(),
            })
            .collect::<Vec<_>>()
            .join(", ");

        CfgError::UnknownDoorbell {
            name: name.to_string(),
            chip: self.config.profile.chip.clone(),
            trm: self.target.database.trm.clone(),
            available,
        }
    }

    /// Builds a [`CfgError::DoorbellPartyUnavailable`] with the configured
    /// parties and the TRM page documenting party support.
    fn doorbell_party_unavailable(
        &self,
        doorbell: &HardwareDoorbellPeripheral,
        party: Party,
    ) -> CfgError {
        let available = doorbell
            .parties
            .iter()
            .map(|entry| match (entry.page_memory, entry.page_irq) {
                (Some(memory), Some(irq)) => {
                    format!("{} (TRM memory p. {memory}, IRQ p. {irq})", entry.core)
                }
                _ => entry.core.to_string(),
            })
            .collect::<Vec<_>>()
            .join(", ");

        CfgError::DoorbellPartyUnavailable {
            doorbell: doorbell.name.clone(),
            party: party.to_string(),
            chip: self.config.profile.chip.clone(),
            available,
            trm: self.target.database.trm.clone(),
            page: doorbell.party_page.and_then(NonZeroU32::new),
        }
    }

    fn remoteproc_layouts(
        &self,
        report: &mut Report<'_>,
    ) -> Result<HashMap<VisibleCore, RemoteprocMemoryLayout>, CfgError> {
        let remoteproc = ManifestPath::default().key("remoteproc");
        let mut overrides: Vec<_> = self.config.remoteproc.keys().collect();
        overrides.sort_unstable();
        for core in overrides {
            let core_path = remoteproc.clone().key(core);
            if !self.target.database.remoteproc.contains_key(core) {
                report(
                    CfgError::RemoteprocNoContract {
                        core: core.clone(),
                        chip: self.config.profile.chip.clone(),
                    },
                    core_path,
                    None,
                )?;
                continue;
            }
            let Ok(visible) = core.parse::<VisibleCore>() else {
                // The database loop reports the invalid core name.
                continue;
            };
            if !self
                .config
                .endpoints
                .keys()
                .any(|party| party.core() == visible)
                && !self
                    .config
                    .ipc
                    .channels
                    .iter()
                    .any(|c| c.pattern == IpcPattern::Rpmsg && c.secondary.core() == visible)
            {
                report(
                    CfgError::RemoteprocNoEndpoint { core: core.clone() },
                    core_path,
                    None,
                )?;
            }
        }

        let mut defaults: Vec<_> = self.target.database.remoteproc.iter().collect();
        defaults.sort_unstable_by_key(|(name, _)| *name);
        let mut layouts = HashMap::new();
        for (name, default) in defaults {
            let Ok(core) = name.parse::<VisibleCore>() else {
                report(
                    CfgError::RemoteprocInvalidCore { core: name.clone() },
                    remoteproc.clone().key(name),
                    None,
                )?;
                continue;
            };
            if !self
                .config
                .endpoints
                .keys()
                .any(|party| party.core() == core)
            {
                continue;
            }
            let overrides = self.config.remoteproc.get(name);
            let stage_supported =
                self.target.family == crate::target::Family::Imx93 && name == "cm33";
            let stage_override = overrides.and_then(|value| value.secure_stage);
            if !stage_supported && stage_override.is_some() {
                report(
                    CfgError::RemoteprocInvalidLayout {
                        core: name.clone(),
                        detail: "secure_stage is only available for the i.MX 93 CM33".into(),
                    },
                    remoteproc.clone().key(name).key("secure_stage"),
                    None,
                )?;
            }
            let secure_stage = stage_supported
                && stage_override.unwrap_or_else(|| {
                    self.config
                        .board
                        .as_ref()
                        .and_then(|board| board.preset())
                        .is_none_or(|preset| {
                            preset.boot == consortium_data::config::board::BootDefaults::SecureStage
                        })
                });
            if secure_stage {
                for party in self.config.endpoints.keys().filter(|party| {
                    party.core() == core && matches!(party, Party::Mcore { secure: true, .. })
                }) {
                    report(
                        CfgError::RemoteprocInvalidLayout {
                            core: name.clone(),
                            detail: "the secure stage hands over to a non-secure CM33 endpoint"
                                .into(),
                        },
                        path("endpoints").key(party.to_string()),
                        None,
                    )?;
                }
            }
            let mut vector_default = default.vector.window;
            let mut flash_default = default.flash;
            if secure_stage {
                let size = secure_stage::code_window(&self.target.database).length;
                vector_default.origin += size;
                flash_default.origin += size;
                flash_default.length -= size;
            }
            let window = |default: consortium_data::database::RemoteprocWindow,
                          override_window: Option<
                &consortium_data::config::RemoteprocWindowOverride,
            >| {
                RemoteprocMemoryWindow {
                    origin: override_window
                        .and_then(|value| value.origin)
                        .unwrap_or(default.origin),
                    length: override_window
                        .and_then(|value| value.length)
                        .unwrap_or(default.length),
                    reserve: override_window
                        .and_then(|value| value.reserve)
                        .unwrap_or(default.reserve),
                }
            };
            let mut regions: Vec<_> = overrides
                .into_iter()
                .flat_map(|value| &value.regions)
                .map(|(region_name, region)| RemoteprocNamedRegion {
                    name: region_name.clone(),
                    attributes: LinkerRegionAttributes::new(
                        region.read,
                        region.write,
                        region.execute,
                    ),
                    window: RemoteprocMemoryWindow {
                        origin: region.origin,
                        length: region.length,
                        reserve: region.reserve,
                    },
                    sections: region
                        .sections
                        .iter()
                        .map(|section| LinkerSectionBinding {
                            output: section.output.clone(),
                            inputs: section.inputs.clone(),
                            keep: section.keep,
                            insert_after: section.insert_after.clone(),
                        })
                        .collect(),
                })
                .collect();
            let mut ram_default = default.ram;
            if secure_stage {
                let [lower, upper] = secure_stage::system_ram(&self.target.database);
                ram_default.origin = lower.origin;
                ram_default.length = lower.length;
                regions.extend(secure_stage::regions(&self.target.database));
                // Keep the stack in contiguous lower RAM. Allow a manifest
                // to partition the upper bank into its own linker regions.
                if !regions.iter().any(|r| upper.contains(r.window.origin, 1)) {
                    regions.push(RemoteprocNamedRegion {
                        name: "RAM2".into(),
                        attributes: LinkerRegionAttributes::new(true, true, false),
                        window: upper,
                        sections: Vec::new(),
                    });
                }
            }
            let layout = RemoteprocMemoryLayout {
                rpmsg: self
                    .config
                    .ipc
                    .channels
                    .iter()
                    .any(|ch| ch.pattern == IpcPattern::Rpmsg && ch.secondary.core() == core),
                secure_stage,
                core,
                compatible: default.compatible.clone(),
                vector_section: default.vector_section.clone(),
                vector_placement: default.vector_placement,
                vector: RemoteprocNamedRegion {
                    name: default.vector.name.clone(),
                    attributes: LinkerRegionAttributes::new(
                        default.vector.read,
                        default.vector.write,
                        default.vector.execute,
                    ),
                    window: window(vector_default, overrides.map(|value| &value.vector)),
                    sections: Vec::new(),
                },
                flash: window(flash_default, overrides.map(|value| &value.flash)),
                shmem: RemoteprocNamedRegion {
                    name: default.shmem.name.clone(),
                    attributes: LinkerRegionAttributes::new(
                        default.shmem.read,
                        default.shmem.write,
                        default.shmem.execute,
                    ),
                    window: window(default.shmem.window, overrides.map(|value| &value.shmem)),
                    sections: Vec::new(),
                },
                ram: window(ram_default, overrides.map(|value| &value.ram)),
                regions,
            };
            if let Err(error) = layout.linker_memory() {
                let label = if overrides.is_some() {
                    remoteproc.clone().key(name)
                } else {
                    ManifestPath::default().key("profile").key("chip")
                };
                report(
                    CfgError::RemoteprocInvalidLayout {
                        core: name.clone(),
                        detail: error.to_string(),
                    },
                    label,
                    None,
                )?;
                continue;
            }
            layouts.insert(core, layout);
        }
        Ok(layouts)
    }
}

fn declared(owner: Owner, path: ManifestPath) -> Grant {
    Grant {
        owner,
        access: Access::Rw,
        origin: Origin {
            path,
            reason: Reason::Declared,
        },
    }
}

/// Refuse a doorbell interrupt that reaches the core through IRQSTEER.
///
/// Generated bring-up enables each line at the NVIC and installs its
/// `#[interrupt]` vector. A steered source is neither: its number is not an NVIC
/// line, and the generated Type-A doorbell path has no IRQSTEER forwarder.
pub(crate) fn refuse_steered_doorbell(
    map: &crate::chipmap::ChipMap,
    irq: &crate::chipmap::IrqEntry,
    what: &str,
    core: &VisibleCore,
) -> Result<(), CfgError> {
    let Some(steering) = map.steering(irq) else {
        return Ok(());
    };
    consortium_core::log::trace!(
        "{} raises steered source '{}' on core '{}'",
        what,
        irq.name,
        core
    );
    Err(CfgError::Manifest(format!(
        "{what} raises '{}', which reaches core '{core}' through IRQSTEER (input {}, output {}, \
         NVIC line {}); generated bring-up cannot route a steered interrupt yet",
        irq.name, steering.input, steering.output, steering.line
    )))
}

#[cfg(test)]
mod tests;
