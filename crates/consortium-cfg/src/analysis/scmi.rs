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

//! The SCMI agent a controller core's generated `init()` builds (SUP-C3.1).
//!
//! Every value comes from the chip database's `platform.scmi` record, which
//! [`resolve`](crate::resolve) turned into a [`Function::ScmiAgent`] holding the
//! record's window, lines and SMT buffers: the MU window singleton, the request
//! line, whether the platform rings it back on completion, and the channel's
//! buffer at the core's peripheral alias. Nothing is written by hand.

use std::collections::HashMap;

use consortium_cfg_common::{
    config::VisibleCore,
    database::{DoorbellWindow, ScmiChannelKind, ScmiCompletion, SmtCheck},
};

use super::{party_secure, peripheral_alias, vector_table::HardwareDoorbell};
use crate::{
    emit::rust::{
        address::{Address, ApAddress},
        interrupt::InterruptLine,
        ipc::{DoorbellMeta, DoorbellRingerSide},
    },
    ir::{Function, SystemIr},
    target::Target,
};

/// One core's agent, as its generated `init()` builds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScmiAgent {
    /// The platform's name for the agent (`M7`), for diagnostics.
    pub agent: String,
    /// The doorbell block and instance (`MU5`).
    pub doorbell: DoorbellMeta,
    /// The register window this core drives (`A` is [`DoorbellRingerSide::Primary`]).
    pub side: DoorbellRingerSide,
    /// The agent-to-platform request line.
    pub a2p: u8,
    /// The platform rings the request line back on completion.
    pub doorbell_completion: bool,
    /// The SMT buffer as this core addresses it: the record's canonical offset
    /// plus the core's peripheral alias.
    pub shmem_base: u32,
    /// The SMT buffer's length.
    pub shmem_length: u32,
    /// The channel is configured `check=crc32` on the platform side.
    pub crc32: bool,
    /// This core's interrupt for the window, if the database lists one.
    pub irq: Option<u32>,
}

impl ScmiAgent {
    /// The MU window singleton the agent's doorbell consumes (`MU5_MUA`).
    pub fn singleton(&self) -> syn::Ident {
        self.doorbell.singleton(self.side)
    }

    /// The completion line as a doorbell for the vector table: the generated
    /// vector services it and `init()` unmasks it in the NVIC, like an IPC
    /// doorbell's.
    pub(crate) fn bell(&self, core: VisibleCore) -> Option<HardwareDoorbell> {
        let irq = self.irq.filter(|_| self.doorbell_completion)?;
        Some(HardwareDoorbell {
            name: format!("{}-scmi", self.doorbell.singleton(self.side)).to_ascii_lowercase(),
            address: Address {
                ap: ApAddress {
                    uio_id: 0,
                    mmap_id: 0,
                },
                cp: HashMap::new(),
            },
            r#type: self.doorbell.r#type,
            id: self.doorbell.id,
            channels: vec![self.a2p],
            irq: HashMap::from([(core, InterruptLine::new(irq))]),
            side: HashMap::from([(core, self.side)]),
        })
    }
}

/// Every controller core's agent whose window its chip map can name.
///
/// A core with no bundled chip map has no singleton to build the doorbell from,
/// so it gets no agent: the record is still reserved (`CFG0702`), and firmware
/// builds the agent by hand.
pub(crate) fn agents(ir: &SystemIr) -> HashMap<VisibleCore, ScmiAgent> {
    let target = ir.target();
    ir.functions()
        .iter()
        .filter_map(|function| match function {
            Function::ScmiAgent { core, record, .. } => Some((*core, *record)),
            _ => None,
        })
        .filter_map(|(core, record)| Some((core, agent(target, core, record)?)))
        .collect()
}

fn agent(target: &Target, core: VisibleCore, record: usize) -> Option<ScmiAgent> {
    let database = &target.database;
    let record = &database.platform.scmi[record];
    let channel = record
        .channels
        .iter()
        .find(|channel| channel.kind == ScmiChannelKind::A2p)?;
    let doorbell = database
        .peripheral
        .doorbells
        .iter()
        .find(|doorbell| doorbell.name.eq_ignore_ascii_case(&record.doorbell))?;
    let meta: DoorbellMeta = record.doorbell.to_ascii_lowercase().parse().ok()?;
    let side = match record.window {
        DoorbellWindow::A => DoorbellRingerSide::Primary,
        DoorbellWindow::B => DoorbellRingerSide::Secondary,
    };
    let party = doorbell
        .parties
        .iter()
        .find(|party| party.core.core() == core && party.window == record.window)?;
    let map = target.chipmap(core).ok().flatten()?;
    let singleton = meta.singleton(side).to_string();
    if !map
        .peripheral_names()
        .iter()
        .any(|name| name.eq_ignore_ascii_case(&singleton))
    {
        return None;
    }
    Some(ScmiAgent {
        agent: record.agent.clone(),
        doorbell: meta,
        side,
        a2p: channel.db,
        doorbell_completion: channel.completion == Some(ScmiCompletion::Doorbell),
        shmem_base: channel.shmem.base + peripheral_alias(database, party_secure(party.core)),
        shmem_length: channel.shmem.length,
        crc32: channel.check == SmtCheck::Crc32,
        irq: Some(party.irq),
    })
}
