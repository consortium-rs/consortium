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

//! Loads a `Consortium.toml` manifest and binds it to its chip-family database.

use std::{
    collections::{HashMap, hash_map::Entry},
    path::Path,
};

use consortium_cfg_common::config::{Config, MemoryRegion, Party, VisibleCore};
use consortium_cfg_common::database::{ChipDatabase, HardwareDoorbellPeripheral};

use consortium_data::DataError;

use crate::{
    database,
    diag::{Code, DiagCtxt, Diagnostic, ErrorGuaranteed, Label, RenderedDiagnostics},
    error::CfgError,
    source::{ManifestPath, Origin, SourceMap},
};

pub(crate) type Report<'a> =
    dyn FnMut(CfgError, ManifestPath, Option<ManifestPath>) -> Result<(), CfgError> + 'a;

struct SharedWindow {
    path: ManifestPath,
    memory: MemoryRegion,
    cache: bool,
    cores: Vec<VisibleCore>,
}

fn path(key: &str) -> ManifestPath {
    ManifestPath::default().key(key)
}

/// A parsed manifest resolved against the database for its target chip.
#[derive(Debug, Clone)]
pub struct Session {
    /// The parsed `Consortium.toml`.
    pub config: Config,
    /// The chip-family database selected by `[profile] chip`.
    pub database: ChipDatabase,
}

impl Session {
    /// Parses a `Consortium.toml` string, resolves its chip database, and
    /// validates that the manifest only references resources the chip provides.
    ///
    /// # Errors
    ///
    /// - [`CfgError::Manifest`] if the TOML is malformed.
    /// - [`DataError::UnknownChip`] / [`DataError::DatabaseParse`] if the chip
    ///   cannot be resolved to a bundled database.
    /// - [`CfgError::UnknownDoorbell`] / [`CfgError::OwnerNotVisible`] from
    ///   [`Self::validate`].
    pub fn from_toml(content: &str) -> Result<Self, CfgError> {
        consortium_log::trace!("parsing Consortium.toml ({} bytes)", content.len());
        let config: Config = toml::from_str(content).map_err(|err| {
            consortium_log::trace!("manifest TOML parse failed: {}", err);
            CfgError::Manifest(err.to_string())
        })?;
        consortium_log::trace!("resolving chip database for '{}'", config.profile.chip);
        let database = database::load(&config.profile.chip)?;

        let session = Self { config, database };
        session.validate()?;
        Ok(session)
    }

    /// Loads a manifest and renders all validation diagnostics with their source labels.
    pub fn from_toml_with_diagnostics(
        content: &str,
        file: &Path,
    ) -> Result<Self, RenderedDiagnostics> {
        let mut dcx = DiagCtxt::default();
        Self::parse_with_diagnostics(content, &mut dcx)
            .map_err(|_| dcx.render(file, content, &SourceMap::new(content)))
    }

    /// Loads a manifest, reporting parse and validation errors through the context.
    pub fn parse_with_diagnostics(
        content: &str,
        dcx: &mut DiagCtxt,
    ) -> Result<Self, ErrorGuaranteed> {
        let config: Config = toml::from_str(content).map_err(|error| {
            let mut diagnostic = Diagnostic::error(Code::MANIFEST, error.message());
            if let Some(span) = error.span() {
                diagnostic.labels.push(Label {
                    origin: Origin::Parse(span),
                    message: String::new(),
                    primary: true,
                });
            }
            dcx.emit_error(diagnostic)
        })?;
        let database = database::load(&config.profile.chip).map_err(|error| {
            dcx.emit_error(
                Diagnostic::from_cfg_error(&error.into()).at(path("profile").key("chip")),
            )
        })?;
        let session = Self { config, database };
        session.validate_with_diagnostics(dcx)?;
        Ok(session)
    }

    /// Runs all independent checks and collects their source labels.
    pub fn validate_with_diagnostics(&self, dcx: &mut DiagCtxt) -> Result<(), ErrorGuaranteed> {
        let errors = dcx.error_count();
        self.validate_with(&mut |error, primary, secondary| {
            let mut diagnostic = Diagnostic::from_cfg_error(&error).at(primary);
            if let Some(path) = secondary {
                diagnostic.labels.push(Label {
                    origin: Origin::Manifest(path),
                    message: "also declared here".into(),
                    primary: false,
                });
            }
            dcx.emit(diagnostic);
            Ok(())
        })
        .expect("the diagnostic reporter continues after errors");
        dcx.result_since(errors)
    }

    /// Checks that every doorbell and peripheral owner named in the manifest
    /// exists on the target chip, and that the shared-memory regions fit within
    /// the chip's SRAM without overlapping.
    pub fn validate(&self) -> Result<(), CfgError> {
        self.validate_with(&mut |error, _, _| Err(error))
    }

    fn validate_with(&self, report: &mut Report<'_>) -> Result<(), CfgError> {
        let chip = &self.config.profile.chip;
        consortium_log::trace!("validating manifest against chip '{}'", chip);

        let windows = self.shared_windows();
        let windows = self.validate_memory(&windows, report)?;
        self.validate_ipc(report)?;
        self.validate_dbg(report)?;
        // After IPC and dbg, so an unknown core or a doorbell party the chip
        // lacks reports as that rather than as a window the core cannot reach.
        self.validate_memory_access(&windows, report)?;
        self.validate_remoteproc(&windows, report)?;

        let mut peripherals: Vec<_> = self.config.peripheral.iter().collect();
        peripherals.sort_unstable_by_key(|(name, _)| *name);
        for (name, peripheral) in peripherals {
            let owner_path = path("peripheral").key(name).key("owner");
            consortium_log::trace!(
                "validating peripheral '{}' owned by '{}'",
                name,
                peripheral.owner
            );
            if !self.is_core(peripheral.owner) {
                consortium_log::trace!("peripheral '{}' owner not visible on chip", name);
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
                match crate::chipmap::load(chip, &core) {
                    Ok(map) => {
                        if !map.contains_peripheral(name) && map.edma_channel(name).is_none() {
                            consortium_log::trace!(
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
                    Err(DataError::ChipMapUnavailable { .. }) => {
                        consortium_log::trace!(
                            "no chip map bundled for core '{}'; skipping peripheral accessibility check",
                            core
                        );
                    }
                    Err(err) => {
                        consortium_log::trace!("chip map load failed for core '{}': {}", core, err);
                        report(err.into(), owner_path, None)?;
                    }
                }
            }
        }

        self.validate_pins(report)
    }

    /// Checks every `[peripheral.<name>] pin.<signal> = "<pad>"` against the
    /// chip's signal map: the pad must be able to carry `<NAME>_<SIGNAL>`, must
    /// be bonded out in the chip's package when `[profile] chip` names one, and
    /// may be assigned only once across the manifest.
    ///
    /// A chip with no bundled signal map is left unchecked.
    fn validate_pins(&self, report: &mut Report<'_>) -> Result<(), CfgError> {
        let chip = &self.config.profile.chip;
        if self.config.peripheral.values().all(|p| p.pin.is_empty()) {
            return Ok(());
        }
        let map = match crate::signal::load(chip) {
            Ok(map) => map,
            Err(DataError::SignalMapUnavailable(_)) => {
                consortium_log::trace!("no signal map bundled for '{}'; pins unchecked", chip);
                return Ok(());
            }
            Err(err) => return report(err.into(), path("profile").key("chip"), None),
        };
        let package = map.package_of(chip);

        let mut names: Vec<&String> = self.config.peripheral.keys().collect();
        names.sort();
        let mut taken = HashMap::new();
        for name in names {
            let mut pins: Vec<(&String, &String)> =
                self.config.peripheral[name].pin.iter().collect();
            pins.sort();
            for (signal, pad) in pins {
                let pin = path("peripheral").key(name).key("pin").key(signal);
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
                if !routes.iter().any(|r| r.pad.eq_ignore_ascii_case(pad)) {
                    let mut allowed: Vec<&str> = routes.iter().map(|r| r.pad.as_str()).collect();
                    allowed.sort_unstable();
                    allowed.dedup();
                    report(
                        CfgError::PinCannotCarry {
                            peripheral: name.clone(),
                            signal: signal.clone(),
                            pad: pad.clone(),
                            function,
                            allowed: allowed.join(", "),
                        },
                        pin,
                        None,
                    )?;
                    continue;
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
                                pad: pad.clone(),
                                package: package.name.clone(),
                                chip: chip.clone(),
                            },
                            pin,
                            None,
                        )?;
                        continue;
                    }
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
                                pad: pad.clone(),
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

    fn validate_remoteproc(
        &self,
        shared: &[&SharedWindow],
        report: &mut Report<'_>,
    ) -> Result<(), CfgError> {
        let layouts = self.lower_remoteproc_with(report)?;
        if !layouts.is_empty() && self.config.dts.mode.is_overlay() {
            report(CfgError::RemoteprocDtsMode, path("dts").key("mode"), None)?;
        }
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
    fn validate_ipc(&self, report: &mut Report<'_>) -> Result<(), CfgError> {
        let chip = &self.config.profile.chip;
        let mut used_channels = HashMap::new();

        for (index, channel) in self.config.ipc.channels.iter().enumerate() {
            let channel_path = path("ipc").key("channel").index(index);
            consortium_log::trace!(
                "validating ipc channel '{}' on doorbell '{}'",
                channel.name,
                channel.doorbell
            );

            if let Some(memory) = channel.memory() {
                let required =
                    consortium_ipc_transport_memory::required_region_len(2, channel.mtu as usize);
                if (memory.length as usize) < required {
                    consortium_log::trace!(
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
                if controller
                    != Some(VisibleCore::Mcore(
                        consortium_cfg_common::config::McoreName::Cm7,
                    ))
                {
                    let core = controller
                        .map_or_else(|| VisibleCore::Ap.to_string(), |core| core.to_string());
                    consortium_log::trace!(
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
            let Some(doorbell) = self.doorbell(&channel.doorbell) else {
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
                if !self.is_party(*party) {
                    consortium_log::trace!("ipc endpoint party '{}' not visible on chip", party);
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
                    consortium_log::trace!("doorbell '{}' has no party '{}'", doorbell.name, party);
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
                        consortium_log::trace!(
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
                        consortium_log::trace!(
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
                for (key, chan) in [("chan", Some(endpoint.chan)), ("ack_chan", ack)] {
                    let Some(chan) = chan else { continue };
                    let chan_path = party_path.clone().key(key);
                    if chan >= doorbell.channels {
                        consortium_log::trace!(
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
                                trm: self.database.trm.clone(),
                                page: doorbell.channel_page,
                            },
                            chan_path,
                            None,
                        )?;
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
            consortium_log::trace!("validating dbg logger on core '{}'", core);
            if *core == VisibleCore::Ap {
                consortium_log::trace!("dbg core is the AP host, which cannot be a logger");
                report(CfgError::DbgHostNotLoggable, core_path.clone(), None)?;
            }

            if !self.is_core(*core) {
                consortium_log::trace!("dbg core '{}' not visible on chip", core);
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
            .map(|(core, entry)| SharedWindow {
                path: path("dbg").key(core.to_string()).key("memory"),
                memory: entry.memory,
                cache: false,
                cores: vec![*core, VisibleCore::Ap],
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
        windows
    }

    /// Checks placement first, then compares only valid windows for overlap.
    fn validate_memory<'a>(
        &self,
        windows: &'a [SharedWindow],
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
        consortium_log::trace!(
            "validating region '{}' base {:#x} length {:#x}",
            name,
            region.base,
            region.length
        );
        // Exclusive end address; a region that wraps past u32::MAX cannot
        // fit in any SRAM window, so treat the overflow as out-of-bounds.
        let Some(end) = region.base.checked_add(region.length) else {
            consortium_log::trace!("region '{}' end address overflows", name);
            return Err(self.region_out_of_bounds(name, region.base, region.base));
        };

        if region.length == 0 {
            consortium_log::trace!("region '{}' has zero length", name);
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
                consortium_log::trace!("region '{}' not cache-line aligned: {}", name, requirement);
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
                consortium_log::trace!("region '{}' not MPU-aligned: {}", name, requirement);
                return Err(CfgError::RegionNotMpuAligned {
                    region: name.to_string(),
                    base: region.base,
                    length: region.length,
                    requirement,
                });
            }
        }

        let contained = self
            .database
            .memory
            .regions
            .iter()
            .any(|window| window.contains(region.base, region.length));
        if !contained {
            consortium_log::trace!(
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
        window: &consortium_cfg_common::database::MemoryRegion,
        cores: &[VisibleCore],
    ) -> Result<(), CfgError> {
        if let Some(core) = cores.iter().find(|core| !window.visible.contains(core)) {
            consortium_log::trace!(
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
        let pages = self
            .database
            .memory
            .trm_page
            .iter()
            .map(u32::to_string)
            .collect::<Vec<_>>()
            .join(", ");

        CfgError::RegionOutOfBounds {
            region: region.to_string(),
            base,
            end,
            chip: self.config.profile.chip.clone(),
            trm: self.database.trm.clone(),
            pages,
        }
    }

    /// Builds a [`CfgError::UnknownDoorbell`] listing the doorbells the chip
    /// actually exposes, each with its TRM page.
    fn unknown_doorbell(&self, name: &str) -> CfgError {
        let available = self
            .database
            .peripheral
            .doorbells
            .iter()
            .map(|entry| format!("{} (TRM p. {})", entry.name, entry.page))
            .collect::<Vec<_>>()
            .join(", ");

        CfgError::UnknownDoorbell {
            name: name.to_string(),
            chip: self.config.profile.chip.clone(),
            trm: self.database.trm.clone(),
            available,
        }
    }

    /// Finds a database doorbell by manifest name, ignoring ASCII case.
    pub(crate) fn doorbell(&self, name: &str) -> Option<&HardwareDoorbellPeripheral> {
        self.database
            .peripheral
            .doorbells
            .iter()
            .find(|entry| entry.name.eq_ignore_ascii_case(name))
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
            .map(|entry| {
                format!(
                    "{} (TRM memory p. {}, IRQ p. {})",
                    entry.core, entry.page_memory, entry.page_irq
                )
            })
            .collect::<Vec<_>>()
            .join(", ");

        CfgError::DoorbellPartyUnavailable {
            doorbell: doorbell.name.clone(),
            party: party.to_string(),
            chip: self.config.profile.chip.clone(),
            available,
            trm: self.database.trm.clone(),
            page: doorbell.party_page,
        }
    }

    /// Whether `core` is the application processor or one of the chip's
    /// declared coprocessors.
    fn is_core(&self, core: VisibleCore) -> bool {
        match core {
            VisibleCore::Ap => true,
            VisibleCore::Mcore(name) => self
                .database
                .cp
                .iter()
                .any(|cp| cp.name.eq_ignore_ascii_case(name.as_str())),
            VisibleCore::Rcore(name) => self
                .database
                .cp
                .iter()
                .any(|cp| cp.name.eq_ignore_ascii_case(name.as_str())),
            VisibleCore::Rvcore(name) => self
                .database
                .cp
                .iter()
                .any(|cp| cp.name.eq_ignore_ascii_case(&name.to_string())),
        }
    }

    /// Whether `party` names one of the chip's visible runtime endpoints.
    fn is_party(&self, party: Party) -> bool {
        self.is_core(party.core())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MANIFEST: &str = include_str!("../Consortium.example.stm32mp257.toml");

    fn cached_manifest(
        chip: &str,
        secondary: &str,
        doorbell: &str,
        base: u32,
        length: u32,
    ) -> String {
        format!(
            r#"
                [profile]
                chip = "{chip}"
                shared = "./shared"
                deploy_root = "/opt/consortium"

                [[ipc.channel]]
                name = "probe"
                doorbell = "{doorbell}"
                pattern = "memory"
                primary = "linux"
                secondary = "{secondary}"
                party.linux = {{ chan = 0, type = "Ping" }}
                party.{secondary} = {{ chan = 1, type = "Pong" }}
                config.memory = {{ base = {base}, length = {length} }}
                config.cache = true
                mtu = 128
            "#
        )
    }

    #[test]
    fn loads_example_manifest() {
        let session = Session::from_toml(MANIFEST).expect("example manifest should load");

        assert_eq!(session.config.profile.chip, "stm32mp257fak3");
        assert_eq!(session.database.name, "STM32MP25");
        assert_eq!(session.config.ipc.channels.len(), 2);
        assert_eq!(session.config.ipc.channels[0].doorbell, "ipcc1");
        assert_eq!(
            session.config.ipc.channels[0].endpoints[&Party::AcoreNonSecure].chan,
            0
        );
        assert_eq!(
            session.config.ipc.channels[0].endpoints[&"cm33".parse::<Party>().unwrap()].r#type,
            "MotionControl"
        );
        assert_eq!(
            session.config.ipc.channels[0].primary,
            Party::AcoreNonSecure
        );
        assert_eq!(
            session.config.ipc.channels[0].secondary,
            "cm33".parse::<Party>().unwrap()
        );
        assert_eq!(session.config.endpoints[&Party::AcoreNonSecure], "./app");
        assert_eq!(
            session
                .config
                .tee
                .as_ref()
                .unwrap()
                .uuid
                .to_string()
                .to_uppercase(),
            "48551DD5-74B2-4D24-BF9D-A09F02F5C56F"
        );

        // `[dbg] mode` flattens alongside the `[dbg.<core>]` tables.
        assert_eq!(
            session.config.dbg.mode,
            consortium_cfg_common::config::DbgMode::Auto
        );
        let cm33_dbg = session.config.dbg.cores[&"cm33".parse::<VisibleCore>().unwrap()];
        assert_eq!(cm33_dbg.mtu, 64);
        assert_eq!(cm33_dbg.memory.length, 0x2000);

        let i2c1 = &session.config.peripheral["i2c1"];
        assert_eq!(i2c1.owner, VisibleCore::Ap);
        assert_eq!(i2c1.pin["sda"], "PA2");

        let spi1 = &session.config.peripheral["spi1"];
        assert_eq!(spi1.owner, "cm33".parse().unwrap());
    }

    #[test]
    fn rejects_unknown_doorbell() {
        let manifest = r#"
            [profile]
            chip = "stm32mp257fak3"
            shared = "./shared"
            deploy_root = "/opt/consortium"

            [[ipc.channel]]
            name = "probe"
            doorbell = "nope"
            pattern = "memory"
            primary = "linux"
            secondary = "cm33"
            party.linux = { chan = 0, type = "Ping" }
            party.cm33 = { chan = 1, type = "Pong" }
            config.memory = { base = 0x00040000, length = 0x00008000 }
            mtu = 128
        "#;

        let err = Session::from_toml(manifest).unwrap_err();
        assert!(matches!(err, CfgError::UnknownDoorbell { .. }));
        // The hint lists real doorbells with their TRM pages.
        assert!(err.to_string().contains("HSEM (TRM p. 1306)"));
    }

    #[test]
    fn rejects_doorbell_party_unavailable() {
        let manifest = r#"
            [profile]
            chip = "stm32mp257fak3"
            shared = "./shared"
            deploy_root = "/opt/consortium"

            [[ipc.channel]]
            name = "probe"
            doorbell = "ipcc1"
            pattern = "memory"
            primary = "linux"
            secondary = "cm0p"
            party.cm0p = { chan = 0, type = "PowerMode" }
            config.memory = { base = 0x00040000, length = 0x00008000 }
            mtu = 128
        "#;

        let err = Session::from_toml(manifest).unwrap_err();
        assert!(matches!(err, CfgError::DoorbellPartyUnavailable { .. }));
        assert!(err.to_string().contains("Configured parties: linux"));
        assert!(err.to_string().contains("TRM"));
    }

    #[test]
    fn rejects_unavailable_doorbell_channel() {
        let manifest = r#"
            [profile]
            chip = "stm32mp257fak3"
            shared = "./shared"
            deploy_root = "/opt/consortium"

            [[ipc.channel]]
            name = "probe"
            doorbell = "ipcc1"
            pattern = "memory"
            primary = "linux"
            secondary = "cm33"
            party.linux = { chan = 32, type = "Ping" }
            config.memory = { base = 0x00040000, length = 0x00008000 }
            mtu = 128
        "#;

        // IPCC1 has 32 channels, so `chan = 32` is one past the last.
        assert!(matches!(
            Session::from_toml(manifest),
            Err(CfgError::DoorbellChannelUnavailable { .. })
        ));
    }

    #[test]
    fn rejects_duplicate_doorbell_channel() {
        let manifest = r#"
            [profile]
            chip = "stm32mp257fak3"
            shared = "./shared"
            deploy_root = "/opt/consortium"

            [[ipc.channel]]
            name = "probe"
            doorbell = "ipcc1"
            pattern = "memory"
            primary = "linux"
            secondary = "cm33"
            party.linux = { chan = 0, type = "Ping" }
            party.cm33 = { chan = 0, type = "Pong" }
            config.memory = { base = 0x00040000, length = 0x00008000 }
            mtu = 128
        "#;

        assert!(matches!(
            Session::from_toml(manifest),
            Err(CfgError::DoorbellChannelDuplicate { .. })
        ));
    }

    /// IPC region `0x40_0000..0x48_0000` sits outside every SRAM window on
    /// STM32MP25 (SRAM1 starts at `0x04_0000`, and the SRAM windows end at
    /// `0x08_0000`), so it must be rejected.
    #[test]
    fn rejects_region_outside_sram() {
        let manifest = r#"
            [profile]
            chip = "stm32mp257fak3"
            shared = "./shared"
            deploy_root = "/opt/consortium"

            [[ipc.channel]]
            name = "probe"
            doorbell = "ipcc1"
            pattern = "memory"
            primary = "linux"
            secondary = "cm33"
            party.linux = { chan = 0, type = "Ping" }
            config.memory = { base = 0x00400000, length = 0x00080000 }
            mtu = 128
        "#;

        assert!(matches!(
            Session::from_toml(manifest),
            Err(CfgError::RegionOutOfBounds { .. })
        ));
    }

    /// A non-power-of-two region length is not MPU-expressible.
    #[test]
    fn rejects_non_power_of_two_region() {
        let manifest = r#"
            [profile]
            chip = "stm32mp257fak3"
            shared = "./shared"
            deploy_root = "/opt/consortium"

            [[ipc.channel]]
            name = "probe"
            doorbell = "ipcc1"
            pattern = "memory"
            primary = "linux"
            secondary = "cm33"
            party.linux = { chan = 0, type = "Ping" }
            config.memory = { base = 0x00400000, length = 0x00006000 }
            mtu = 128
        "#;

        assert!(matches!(
            Session::from_toml(manifest),
            Err(CfgError::RegionNotMpuAligned { .. })
        ));
    }

    /// Manifest with one acknowledgement-capable MU channel, parameterised so each test
    /// can break exactly one thing about it.
    fn imx95_ack_manifest(linux_ack: &str, cm7_ack: &str, ack: bool) -> String {
        format!(
            r#"
            [profile]
            chip = "mimx9596xvt"
            shared = "./shared"
            deploy_root = "/opt/consortium"

            [[ipc.channel]]
            name = "sensor"
            doorbell = "mu7"
            pattern = "memory"
            primary = "linux"
            secondary = "cm7"
            party.linux = {{ chan = 6, {linux_ack} type = "SensorData" }}
            party.cm7 = {{ chan = 7, {cm7_ack} type = "MotionControl" }}
            config.memory = {{ base = 0x88300000, length = 0x4000 }}
            config.ack = {ack}
            mtu = 128
        "#
        )
    }

    #[test]
    fn accepts_ack_channels_alongside_the_data_lines() {
        let manifest = imx95_ack_manifest("ack_chan = 0,", "ack_chan = 1,", true);
        Session::from_toml(&manifest).expect("distinct ack lines should be valid");
    }

    /// Acknowledgement needs a line of its own, so opting in without naming one is a
    /// configuration error rather than a silent fallback.
    #[test]
    fn rejects_ack_without_an_ack_channel() {
        let manifest = imx95_ack_manifest("", "ack_chan = 1,", true);
        let err = Session::from_toml(&manifest).unwrap_err();
        assert!(matches!(err, CfgError::IpcAckChannelMissing { .. }));
        assert!(err.to_string().contains("ack_chan"));
    }

    /// The mirror image: a line declared for a capability the channel never enables would
    /// silently reserve a doorbell channel that nothing rings.
    #[test]
    fn rejects_an_ack_channel_without_the_capability() {
        let manifest = imx95_ack_manifest("ack_chan = 0,", "ack_chan = 1,", false);
        assert!(matches!(
            Session::from_toml(&manifest),
            Err(CfgError::IpcAckChannelUnexpected { .. })
        ));
    }

    /// An acknowledgement line is a doorbell channel like any other, so it goes through the
    /// same collision check — here it aliases the peer's data line, which would make the
    /// peer's receive half and this side's acknowledgement wait share one line.
    #[test]
    fn rejects_an_ack_channel_that_aliases_a_data_line() {
        let manifest = imx95_ack_manifest("ack_chan = 7,", "ack_chan = 1,", true);
        assert!(matches!(
            Session::from_toml(&manifest),
            Err(CfgError::DoorbellChannelDuplicate { channel: 7, .. })
        ));
    }

    /// ...and through the same bounds check: MU exposes eight channels.
    #[test]
    fn rejects_an_out_of_range_ack_channel() {
        let manifest = imx95_ack_manifest("ack_chan = 0,", "ack_chan = 64,", true);
        assert!(matches!(
            Session::from_toml(&manifest),
            Err(CfgError::DoorbellChannelUnavailable { channel: 64, .. })
        ));
    }

    #[test]
    fn accepts_cached_non_power_of_two_region() {
        let manifest = cached_manifest("mimx9596xvt", "cm7", "mu7", 0x8830_0000, 0x6000);
        Session::from_toml(&manifest).expect("cache-line-aligned cached region should be valid");
    }

    #[test]
    fn rejects_region_too_small_for_aligned_slot_pair() {
        let manifest = cached_manifest("mimx9596xvt", "cm7", "mu7", 0x8830_0000, 0x200);
        let err = Session::from_toml(&manifest).unwrap_err();
        assert!(matches!(
            err,
            CfgError::IpcRegionTooSmall {
                length: 0x200,
                mtu: 128,
                required: 0x24c,
                ..
            }
        ));
        assert!(err.to_string().contains("bidirectional slot pair"));
    }

    #[test]
    fn accepts_smallest_cache_aligned_region_for_slot_pair() {
        let manifest = cached_manifest("mimx9596xvt", "cm7", "mu7", 0x8830_0000, 0x280);
        Session::from_toml(&manifest)
            .expect("0x280 bytes contains both aligned 128-byte-MTU slots");
    }

    #[test]
    fn rejects_cached_region_with_partial_cache_line() {
        for (base, length) in [(0x8830_0000, 0x4020), (0x8830_0020, 0x4000)] {
            let manifest = cached_manifest("mimx9596xvt", "cm7", "mu7", base, length);
            assert!(matches!(
                Session::from_toml(&manifest),
                Err(CfgError::RegionNotCacheAligned { .. })
            ));
        }
    }

    #[test]
    fn rejects_cached_region_on_cacheless_controller() {
        let manifest = cached_manifest("mimx9352", "cm33", "mu1", 0x0048_8000, 0x4000);
        let err = Session::from_toml(&manifest).unwrap_err();
        assert!(matches!(err, CfgError::IpcCacheUnsupported { .. }));
        assert!(err.to_string().contains("cm33"));
    }

    /// The i.MX 95 System Manager grants the M7 no OCRAM, so a channel placed there
    /// is rejected before it reaches the board, where it would bus-fault.
    #[test]
    fn rejects_a_region_the_controller_cannot_access() {
        let manifest = r#"
            [profile]
            chip = "mimx9596xvt"
            shared = "./shared"
            deploy_root = "/opt/consortium"

            [[ipc.channel]]
            name = "probe"
            doorbell = "mu7"
            pattern = "memory"
            primary = "linux"
            secondary = "cm7"
            party.linux = { chan = 0, type = "Ping" }
            party.cm7 = { chan = 1, type = "Pong" }
            config.memory = { base = 0x004C0000, length = 0x4000 }
            mtu = 128
        "#;
        let err = Session::from_toml(manifest).unwrap_err();
        assert!(
            matches!(&err, CfgError::RegionNotVisible { window, core, .. }
                if window == "OCRAM" && core == "cm7"),
            "{err}"
        );
    }

    /// A debug ring is drained by the AP, so it needs the AP's access as well as
    /// its own core's.
    #[test]
    fn rejects_a_dbg_ring_the_ap_cannot_drain() {
        let manifest = r#"
            [profile]
            chip = "mimx9596xvt"
            shared = "./shared"
            deploy_root = "/opt/consortium"

            [dbg.cm7]
            memory = { base = 0x004C0000, length = 0x2000 }
            mtu = 64
        "#;
        assert!(matches!(
            Session::from_toml(manifest),
            Err(CfgError::RegionNotVisible { .. })
        ));
    }

    /// A region whose base is not aligned to its (power-of-two) size is not
    /// MPU-expressible.
    #[test]
    fn rejects_misaligned_region() {
        // length 0x4000 (16 KiB) but base 0x402000 is only 8 KiB-aligned.
        let manifest = r#"
            [profile]
            chip = "stm32mp257fak3"
            shared = "./shared"
            deploy_root = "/opt/consortium"

            [[ipc.channel]]
            name = "probe"
            doorbell = "ipcc1"
            pattern = "memory"
            primary = "linux"
            secondary = "cm33"
            party.linux = { chan = 0, type = "Ping" }
            config.memory = { base = 0x00402000, length = 0x00004000 }
            mtu = 128
        "#;

        let err = Session::from_toml(manifest).unwrap_err();
        assert!(matches!(err, CfgError::RegionNotMpuAligned { .. }));
        assert!(err.to_string().contains("aligned"));
    }

    /// A region smaller than the ARMv7-M minimum (32 bytes) is rejected.
    #[test]
    fn rejects_subminimal_region() {
        let manifest = r#"
            [profile]
            chip = "stm32mp257fak3"
            shared = "./shared"
            deploy_root = "/opt/consortium"

            [[ipc.channel]]
            name = "probe"
            doorbell = "ipcc1"
            pattern = "memory"
            primary = "linux"
            secondary = "cm33"
            party.linux = { chan = 0, type = "Ping" }
            config.memory = { base = 0x00400000, length = 0x10 }
            mtu = 128
        "#;

        assert!(matches!(
            Session::from_toml(manifest),
            Err(CfgError::RegionNotMpuAligned { .. })
        ));
    }

    /// `[dbg.ap]` is rejected: the AP is always the host, never a logger.
    #[test]
    fn rejects_dbg_on_application_processor() {
        let manifest = r#"
            [profile]
            chip = "stm32mp257fak3"
            shared = "./shared"
            deploy_root = "/opt/consortium"

            [dbg.ap]
            memory = { base = 0x00044000, length = 0x00002000 }
            mtu = 64
        "#;

        assert!(matches!(
            Session::from_toml(manifest),
            Err(CfgError::DbgHostNotLoggable)
        ));
    }

    /// A `[dbg.<core>]` table naming a core the chip does not expose is rejected.
    #[test]
    fn rejects_dbg_on_unknown_core() {
        let manifest = r#"
            [profile]
            chip = "stm32mp257fak3"
            shared = "./shared"
            deploy_root = "/opt/consortium"

            [dbg.cm7]
            memory = { base = 0x00044000, length = 0x00002000 }
            mtu = 64
        "#;

        assert!(matches!(
            Session::from_toml(manifest),
            Err(CfgError::DbgCoreNotVisible { .. })
        ));
    }

    #[test]
    fn rejects_overlapping_regions() {
        let manifest = r#"
            [profile]
            chip = "stm32mp257fak3"
            shared = "./shared"
            deploy_root = "/opt/consortium"

            [dbg.cm33]
            memory = { base = 0x00044000, length = 0x00002000 }
            mtu = 64

            [[ipc.channel]]
            name = "probe"
            doorbell = "ipcc1"
            pattern = "memory"
            primary = "linux"
            secondary = "cm33"
            party.linux = { chan = 0, type = "Ping" }
            config.memory = { base = 0x00040000, length = 0x00008000 }
            mtu = 128
        "#;

        assert!(matches!(
            Session::from_toml(manifest),
            Err(CfgError::RegionOverlap { .. })
        ));
    }

    /// A coprocessor-owned peripheral present in that core's chip map validates.
    #[test]
    fn accepts_peripheral_present_on_core() {
        let manifest = r#"
            [profile]
            chip = "stm32mp257fak3"
            shared = "./shared"
            deploy_root = "/opt/consortium"

            [[ipc.channel]]
            name = "probe"
            doorbell = "ipcc1"
            pattern = "memory"
            primary = "linux"
            secondary = "cm33"
            party.linux = { chan = 0, type = "Ping" }
            config.memory = { base = 0x00040000, length = 0x00002000 }
            mtu = 128

            [peripheral.i2c1]
            owner = "cm33"
            clock = 64000000
            frequency = 100000
        "#;

        assert!(Session::from_toml(manifest).is_ok());
    }

    /// A coprocessor-owned peripheral absent from that core's chip map is
    /// rejected: the map is the accessibility filter.
    #[test]
    fn rejects_peripheral_absent_on_core() {
        let manifest = r#"
            [profile]
            chip = "stm32mp257fak3"
            shared = "./shared"
            deploy_root = "/opt/consortium"

            [[ipc.channel]]
            name = "probe"
            doorbell = "ipcc1"
            pattern = "memory"
            primary = "linux"
            secondary = "cm33"
            party.linux = { chan = 0, type = "Ping" }
            config.memory = { base = 0x00040000, length = 0x00002000 }
            mtu = 128

            [peripheral.nonexistent99]
            owner = "cm33"
        "#;

        assert!(matches!(
            Session::from_toml(manifest),
            Err(CfgError::PeripheralNotOnCore { .. })
        ));
    }

    const IMX952_MANIFEST: &str = include_str!("../Consortium.example.mimx952.toml");

    /// The i.MX 952 example loads against its own database, not i.MX 95's: its
    /// pins validate against the i.MX 952 signal map, and its MU7/MU8 channels
    /// resolve to the WAKEUP-domain windows that moved on this die.
    #[test]
    fn loads_imx952_example_manifest() {
        let session = Session::from_toml(IMX952_MANIFEST).expect("i.MX 952 example should load");
        assert_eq!(session.database.name, "MIMX952");
        assert_eq!(session.config.ipc.channels.len(), 2);
        let mu7 = session
            .database
            .peripheral
            .doorbells
            .iter()
            .find(|bell| bell.name == "MU7")
            .expect("i.MX 952 declares MU7");
        let cm7 = mu7
            .parties
            .iter()
            .find(|party| party.core.to_string() == "cm7")
            .expect("the CM7 drives MU7");
        assert_eq!(cm7.memory, 0x0206_0000);
    }

    /// As on i.MX 95, the System Manager grants the M7 no OCRAM (imx-sm
    /// `mx952evk.cfg`), so a CM7 debug ring there is refused; the shared DDR
    /// window is the place for it.
    #[test]
    fn imx952_cm7_ring_needs_the_shared_ddr_window() {
        let manifest = |base: u32| {
            format!(
                r#"
                    [profile]
                    chip = "mimx9529avzxn"
                    shared = "./shared"
                    deploy_root = "/opt/consortium"

                    [endpoints]
                    linux = "./app"
                    cm7 = "./firmware"

                    [dbg.cm7]
                    memory = {{ base = {base:#x}, length = 0x2000 }}
                    mtu = 64
                "#
            )
        };
        assert!(matches!(
            Session::from_toml(&manifest(0x004C_0000)),
            Err(CfgError::RegionNotVisible { .. })
        ));
        Session::from_toml(&manifest(0x8830_0000)).expect("a CM7 ring in shared DDR is valid");
    }

    const MP235_MANIFEST: &str = include_str!("../Consortium.example.stm32mp235.toml");

    /// An STM32MP23 manifest with one CM33 channel and `extra` appended.
    fn mp235_manifest(doorbell: &str, secondary: &str, base: u32, extra: &str) -> String {
        format!(
            r#"
                [profile]
                chip = "stm32mp235fak3"
                shared = "./shared"
                deploy_root = "/opt/consortium"

                [[ipc.channel]]
                name = "probe"
                doorbell = "{doorbell}"
                pattern = "memory"
                primary = "linux"
                secondary = "{secondary}"
                party.linux = {{ chan = 0, type = "Ping" }}
                party.{secondary} = {{ chan = 1, type = "Pong" }}
                config.memory = {{ base = {base}, length = 0x4000 }}
                mtu = 128

                {extra}
            "#
        )
    }

    #[test]
    fn loads_mp235_example_manifest() {
        let session = Session::from_toml(MP235_MANIFEST).expect("MP235 example should load");
        assert_eq!(session.database.name, "STM32MP23");
        assert_eq!(session.config.ipc.channels.len(), 1);
    }

    /// IPCC2 is the MP25 CM0+'s mailbox; MP23 has no CM0+ and no IPCC2.
    #[test]
    fn mp235_rejects_ipcc2() {
        let manifest = mp235_manifest("ipcc2", "cm33", 0x0006_4000, "");
        assert!(matches!(
            Session::from_toml(&manifest),
            Err(CfgError::UnknownDoorbell { .. })
        ));
    }

    #[test]
    fn mp235_rejects_a_cm0p_endpoint() {
        let manifest = mp235_manifest("ipcc1", "cm0p", 0x0006_4000, "");
        assert!(Session::from_toml(&manifest).is_err());
    }

    /// I2C3 exists on MP25 but not MP23 (DS14634: 4x I2C, i.e. I2C1/2/7/8).
    #[test]
    fn mp235_rejects_an_mp25_only_peripheral() {
        let i2c = |name: &str| format!("[peripheral.{name}]\nowner = \"cm33\"");
        let absent = mp235_manifest("ipcc1", "cm33", 0x0006_4000, &i2c("i2c3"));
        assert!(matches!(
            Session::from_toml(&absent),
            Err(CfgError::PeripheralNotOnCore { .. })
        ));
        let present = mp235_manifest("ipcc1", "cm33", 0x0006_4000, &i2c("i2c8"));
        assert!(Session::from_toml(&present).is_ok());
    }

    /// The 32 KB MP23 lacks against MP25 is LPSRAM1-3 (776 KB vs 808 KB).
    #[test]
    fn mp235_rejects_an_lpsram_window() {
        let manifest = mp235_manifest("ipcc1", "cm33", 0x000C_4000, "");
        assert!(Session::from_toml(&manifest).is_err());
    }

    /// A manifest with only `[profile]` and the given peripheral tables.
    fn pins_manifest(chip: &str, peripherals: &str) -> String {
        format!(
            r#"
            [profile]
            chip = "{chip}"
            shared = "./shared"
            deploy_root = "/opt/consortium"

            {peripherals}
            "#
        )
    }

    /// STM32MP257FAK is the VFBGA424 part (the DK board's). I2C1_SDA reaches
    /// PA2 (AF10), PI1, and PJ10 (AF9), and PJ10 is bonded out only on TFBGA436.
    #[test]
    fn accepts_pins_the_pad_can_carry() {
        let manifest = pins_manifest(
            "stm32mp257fak3",
            "[peripheral.i2c1]\nowner = \"ap\"\npin.sda = \"PA2\"\npin.scl = \"pa3\"",
        );
        assert!(Session::from_toml(&manifest).is_ok());
    }

    #[test]
    fn rejects_a_pad_that_cannot_carry_the_signal() {
        let manifest = pins_manifest(
            "stm32mp257fak3",
            "[peripheral.i2c1]\nowner = \"ap\"\npin.sda = \"PB0\"",
        );
        match Session::from_toml(&manifest) {
            Err(CfgError::PinCannotCarry { pad, allowed, .. }) => {
                assert_eq!(pad, "PB0");
                assert_eq!(allowed, "PA2, PI1, PJ10");
            }
            other => panic!("expected PinCannotCarry, got {other:?}"),
        }
    }

    /// Pin keys are the vendor's signal names: NXP LPSPI has `sin`/`sout`,
    /// not `miso`/`mosi`.
    #[test]
    fn rejects_a_signal_the_peripheral_does_not_have() {
        let manifest = pins_manifest(
            "mimx9596xvt",
            "[peripheral.lpspi2]\nowner = \"ap\"\npin.miso = \"UART1_RXD\"",
        );
        assert!(matches!(
            Session::from_toml(&manifest),
            Err(CfgError::PinSignalUnknown { function, .. }) if function == "LPSPI2_MISO"
        ));
        let manifest = pins_manifest(
            "mimx9596xvt",
            "[peripheral.lpspi2]\nowner = \"ap\"\npin.sin = \"UART1_RXD\"",
        );
        assert!(Session::from_toml(&manifest).is_ok());
    }

    /// The package comes from `[profile] chip`; a chip name too short to pick
    /// one leaves the package check off.
    #[test]
    fn rejects_a_pad_the_package_does_not_bond_out() {
        let peripheral = "[peripheral.i2c1]\nowner = \"ap\"\npin.sda = \"PJ10\"";
        match Session::from_toml(&pins_manifest("stm32mp257fak3", peripheral)) {
            Err(CfgError::PinNotInPackage { package, .. }) => assert_eq!(package, "VFBGA424"),
            other => panic!("expected PinNotInPackage, got {other:?}"),
        }
        assert!(Session::from_toml(&pins_manifest("stm32mp257fai3", peripheral)).is_ok());
        assert!(Session::from_toml(&pins_manifest("stm32mp257", peripheral)).is_ok());
    }

    /// One pad, two signals: PE4 carries both SPI1_MOSI and FDCAN1_TX.
    #[test]
    fn rejects_a_pad_assigned_twice() {
        let manifest = pins_manifest(
            "stm32mp257fak3",
            "[peripheral.spi1]\nowner = \"ap\"\npin.mosi = \"PE4\"\n\n\
             [peripheral.fdcan1]\nowner = \"ap\"\npin.tx = \"PE4\"",
        );
        match Session::from_toml(&manifest) {
            Err(CfgError::PinConflict { first, second, .. }) => {
                assert_eq!(
                    (first.as_str(), second.as_str()),
                    ("fdcan1.tx", "spi1.mosi")
                );
            }
            other => panic!("expected PinConflict, got {other:?}"),
        }
    }
}
