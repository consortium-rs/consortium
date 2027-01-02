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

//! Validation and deterministic, per-bus service address allocation.

use super::*;
use crate::ir::RpmsgChannel;

impl Resolver<'_> {
    pub(super) fn validate_rpmsg(
        &self,
        layouts: &HashMap<VisibleCore, RemoteprocMemoryLayout>,
        shared: &[&SharedWindow],
        report: &mut Report<'_>,
    ) -> Result<(), CfgError> {
        let channels = &self.config.ipc.channels;
        let mut addresses = HashMap::new();
        let mut services = HashMap::new();
        let mut seen = HashMap::new();
        for (i, ch) in channels
            .iter()
            .enumerate()
            .filter(|(_, c)| c.pattern == IpcPattern::Rpmsg)
        {
            let at = path("ipc").key("channel").index(i);
            let core = ch.secondary.core();
            let mut error = |msg: &str, field: ManifestPath| {
                report(
                    CfgError::Manifest(format!("RPMsg channel '{}': {msg}", ch.name)),
                    field,
                    None,
                )
            };
            if ch.primary != Party::AcoreNonSecure
                || !matches!(ch.secondary, Party::Mcore { secure: false, .. })
            {
                error(
                    "requires Linux as primary and a controller as secondary",
                    at,
                )?;
                continue;
            }
            let Some(bus) = self
                .target
                .database
                .remoteproc
                .get(&core.to_string())
                .and_then(|d| d.rpmsg.as_ref())
                .filter(|b| b.doorbell.eq_ignore_ascii_case(&ch.doorbell))
            else {
                error(
                    "no RPMsg mailbox data for this block and core",
                    at.key("doorbell"),
                )?;
                continue;
            };
            if !self.target.doorbell(&ch.doorbell).is_some_and(|d| {
                [ch.primary, ch.secondary]
                    .iter()
                    .all(|p| d.parties.iter().any(|e| e.core == *p))
                    && bus.lines.iter().all(|l| u32::from(*l) < d.channels)
            }) {
                error("mailbox is unavailable to this pair", at.key("doorbell"))?;
                continue;
            }
            if channels.iter().any(|c| {
                c.pattern == IpcPattern::Memory && c.doorbell.eq_ignore_ascii_case(&ch.doorbell)
            }) || self
                .target
                .database
                .platform
                .scmi
                .iter()
                .any(|a| a.doorbell.eq_ignore_ascii_case(&ch.doorbell))
            {
                error(
                    "requires a dedicated mailbox block, shared with neither UIO nor SCMI",
                    at.clone().key("doorbell"),
                )?;
            }
            if ch.config.memory.is_some() || ch.config.cache.is_some() || ch.config.ack.is_some() {
                error(
                    "config.memory, config.cache and config.ack are only available for memory channels",
                    at.clone().key("config"),
                )?;
            }
            let (Some(host), Some(remote)) = (
                ch.endpoints.get(&ch.primary),
                ch.endpoints.get(&ch.secondary),
            ) else {
                error("declare both party types, including foreign peers", at)?;
                continue;
            };
            if ch.endpoints.len() != 2 || (host.foreign && remote.foreign) {
                error(
                    "requires exactly two parties and at most one foreign party",
                    at.clone(),
                )?;
            }
            for (party, ep) in [(ch.primary, host), (ch.secondary, remote)] {
                let party_at = at.clone().key("party").key(party.to_string());
                if ep.chan.is_some() || ep.ack_chan.is_some() {
                    error(
                        "chan and ack_chan are reserved for memory channels",
                        party_at.clone(),
                    )?;
                }
                if !ep.foreign && !self.config.endpoints.contains_key(&party) {
                    error(
                        "non-foreign party needs an [endpoints] entry",
                        party_at.clone(),
                    )?;
                }
                if syn::parse_str::<syn::Ident>(&ep.r#type).is_err() {
                    error(
                        "expected a Rust message type identifier",
                        party_at.key("type"),
                    )?;
                }
            }
            if syn::parse_str::<syn::Ident>(&ch.name.to_ascii_uppercase()).is_err()
                || channels
                    .iter()
                    .enumerate()
                    .any(|(j, other)| i != j && ch.name.eq_ignore_ascii_case(&other.name))
            {
                error(
                    "expected a unique Rust channel identifier",
                    at.clone().key("name"),
                )?;
            }
            let max = if host.foreign || remote.foreign {
                496
            } else {
                495
            };
            if !(1..=max).contains(&ch.mtu) {
                error(&format!("mtu must be in 1..={max}"), at.clone().key("mtu"))?;
            }
            let service = ch.config.service.as_deref().unwrap_or("rpmsg-raw");
            if remote.foreign && ch.config.service.is_none() {
                error("foreign firmware requires config.service", at.clone())?;
            }
            if service.is_empty() || service.len() > 31 || service.contains('\0') {
                error(
                    "service must contain 1 to 31 non-NUL bytes",
                    at.clone().key("config").key("service"),
                )?;
            }
            if let Some(addr) = ch.config.address {
                if addr == 53 || addr >= 1024 || addresses.insert((core, addr), i).is_some() {
                    error(
                        "address must be unique on this core, below 1024 and different from 53",
                        at.clone().key("config").key("address"),
                    )?;
                }
            }
            if remote.foreign
                && services
                    .insert((core, service), ch.config.address)
                    .is_some_and(|previous: Option<u32>| {
                        previous.is_none() || ch.config.address.is_none()
                    })
            {
                error(
                    "foreign services sharing a name require distinct addresses",
                    at.clone(),
                )?;
            }
            if let Some(previous) = seen.insert(core, remote.foreign) {
                if previous != remote.foreign {
                    error("a controller cannot be both foreign and generated", at)?;
                }
                continue;
            }
            if !remote.foreign
                && channels
                    .iter()
                    .filter(|c| {
                        c.secondary.core() == core
                            && c.pattern == IpcPattern::Rpmsg
                            && c.config.address.is_none_or(|v| v >= 256)
                    })
                    .count()
                    > 768
                        - usize::from(self.config.dbg.cores.get(&core).is_some_and(|d| {
                            d.link.is_some() && d.address.is_none_or(|a| a >= 256)
                        }))
            {
                error("automatic address range is exhausted", at.clone())?;
            }
            for window in bus.windows {
                let overlaps = |start: u64, len: u64| {
                    start < u64::from(window.base) + u64::from(window.length)
                        && u64::from(window.base) < start.saturating_add(len)
                };
                if layouts
                    .values()
                    .flat_map(|l| l.load_windows())
                    .any(|w| overlaps(w.origin, w.length))
                    || shared
                        .iter()
                        .any(|s| overlaps(s.memory.base.into(), s.memory.length.into()))
                {
                    error(
                        &format!(
                            "RPMsg reservation at {:#x} overlaps another memory window",
                            window.base
                        ),
                        at.clone().key("doorbell"),
                    )?;
                }
            }
        }
        Ok(())
    }

    pub(super) fn resolve_rpmsg(&self, ir: &mut IrBuilder) {
        let mut channels: Vec<_> = self
            .config
            .ipc
            .channels
            .iter()
            .enumerate()
            .filter(|(_, ch)| ch.pattern == IpcPattern::Rpmsg)
            .collect();
        channels.sort_by_key(|(_, ch)| &ch.name);
        let mut used: BTreeSet<_> = channels
            .iter()
            .filter_map(|(_, ch)| Some((ch.secondary.core().to_string(), ch.config.address?)))
            .collect();
        for (core, dbg) in &self.config.dbg.cores {
            if let Some(addr) = dbg.address {
                used.insert((core.to_string(), addr));
            }
        }
        let mut claimed = BTreeSet::new();
        for (i, ch) in channels {
            let core = ch.secondary.core();
            let name = core.to_string();
            let Some(db) = self.target.database.remoteproc.get(&name) else {
                continue;
            };
            let Some(bus) = db.rpmsg.as_ref() else {
                continue;
            };
            let (Some(host), Some(remote)) = (
                ch.endpoints.get(&ch.primary),
                ch.endpoints.get(&ch.secondary),
            ) else {
                continue;
            };
            let mut address = ch.config.address;
            if !remote.foreign {
                if address.is_none() {
                    address = (0x100..1024).find(|a| used.insert((name.clone(), *a)));
                }
                if claimed.insert(name.clone()) {
                    let Some((database_index, d)) = self
                        .target
                        .database
                        .peripheral
                        .doorbells
                        .iter()
                        .enumerate()
                        .find(|(_, d)| d.name.eq_ignore_ascii_case(&bus.doorbell))
                    else {
                        continue;
                    };
                    let block = d.name.to_uppercase();
                    let side = match (d.window_length, bus.window) {
                        (None, _) => WindowSide::Shared,
                        (Some(_), Some(DoorbellWindow::A)) => WindowSide::A,
                        (Some(_), Some(DoorbellWindow::B) | None) => WindowSide::B,
                    };
                    let info = ResourceInfo::Doorbell { database_index };
                    let grant = declared(
                        Owner::Core(core),
                        path("ipc").key("channel").index(i).key("doorbell"),
                    );
                    ir.claim(
                        ResourceKey::DoorbellWindow {
                            block: block.clone(),
                            side,
                        },
                        info.clone(),
                        grant.clone(),
                    );
                    for chan in bus.lines.into_iter().collect::<BTreeSet<_>>() {
                        ir.claim(
                            ResourceKey::DoorbellChannel {
                                block: block.clone(),
                                chan: chan.into(),
                            },
                            info.clone(),
                            grant.clone(),
                        );
                    }
                }
            }
            ir.0.rpmsg.push(RpmsgChannel {
                name: ch.name.clone(),
                core,
                address,
                mtu: ch.mtu,
                codec: ch.codec,
                service: ch
                    .config
                    .service
                    .clone()
                    .unwrap_or_else(|| "rpmsg-raw".into()),
                host_type: host.r#type.clone(),
                remote_type: remote.r#type.clone(),
                host_foreign: host.foreign,
                remote_foreign: remote.foreign,
                index: self
                    .config
                    .remoteproc
                    .get(&name)
                    .and_then(|c| c.index)
                    .unwrap_or(0),
                compatible: db.compatible.clone(),
                bus: bus.clone(),
                debug: None,
            });
        }
        // Allocate automatic debug addresses after application addresses so
        // turning on diagnostics does not renumber existing services.
        for link in &mut ir.0.rpmsg {
            if let Some(dbg) = self.config.dbg.cores.get(&link.core)
                && dbg.link.as_ref() == Some(&link.name)
                && let Some(address) = dbg
                    .address
                    .or_else(|| (256..1024).find(|a| used.insert((link.core.to_string(), *a))))
            {
                link.debug = Some((address, dbg.mtu as u8));
            }
        }
    }
}
