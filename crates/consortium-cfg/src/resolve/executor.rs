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

//! `[executor.<name>]`: interrupt-mode Embassy executors (SUP-D2).
//!
//! Runs after every other claim, so the line an executor takes can be checked
//! against the peripherals, doorbells, GPIO edges and time driver that already
//! own its source. The checked manifest entries are emitted directly from the
//! manifest by [`crate::emit::rust::executor`].

use std::collections::HashMap;

use consortium_data::chipmap::{ChipMap, PeripheralEntry};
use consortium_data::config::{Config, VisibleCore};

use crate::{
    diag::{Code, DiagCtxt, Diagnostic, ErrorGuaranteed},
    ir::{IrBuilder, Owner, PlatformUser, Resource, ResourceKey},
    resolve::path,
};

pub(crate) fn check(
    config: &Config,
    ir: &IrBuilder,
    dcx: &mut DiagCtxt,
) -> Result<(), ErrorGuaranteed> {
    let errors = dcx.error_count();
    let mut lines = HashMap::<(VisibleCore, u16), &str>::new();
    for (name, executor) in &config.executor {
        let at = path("executor").key(name);
        let error = |message: String| Diagnostic::error(Code::EXECUTOR, message);
        if !super::pins::identifier(name) {
            dcx.emit(error(format!("invalid executor name '{name}'")).at(at.clone()));
            continue;
        }
        let core = executor.core;
        let map = match core {
            VisibleCore::Mcore(_) => ir.0.target.chipmap(core).map_err(|error| {
                dcx.emit_error(Diagnostic::from_cfg_error(&error.into()).at(at.clone()))
            })?,
            _ => None,
        };
        let Some(map) = map.filter(|map| map.has_pac_interrupts()) else {
            dcx.emit(
                error(format!(
                    "{core} has no generated interrupt table to run an executor from"
                ))
                .at(at.clone().key("core")),
            );
            continue;
        };
        let at = at.key("interrupt");
        let Some(irq) = map.irq(&executor.interrupt) else {
            dcx.emit(
                error(format!(
                    "{core} has no interrupt named {}",
                    executor.interrupt
                ))
                .at(at),
            );
            continue;
        };
        if map.steering(irq).is_some() {
            dcx.emit(
                error(format!(
                    "{} reaches {core} through IRQSTEER, so it has no vector of its own",
                    irq.name
                ))
                .at(at),
            );
            continue;
        }
        if let Some(other) = lines.insert((core, irq.number), name) {
            dcx.emit(
                error(format!(
                    "executors {other} and {name} both run from {} on {core}",
                    irq.name
                ))
                .at(at),
            );
            continue;
        }
        for source in sources(map, irq.number) {
            if let Some((resource, owner)) = user(&ir.0.resources, source, irq.number) {
                let mut diagnostic = error(format!(
                    "{} is raised by {}, which {} uses ({})",
                    irq.name,
                    source.name,
                    owner_name(owner),
                    resource.key
                ))
                .at(at.clone());
                diagnostic.help = Some(
                    "run the executor from the line of a peripheral no core or platform service uses"
                        .into(),
                );
                dcx.emit(diagnostic);
            }
        }
    }
    dcx.result_since(errors)
}

/// The peripherals of `map` that raise line `number`.
fn sources(map: &ChipMap, number: u16) -> impl Iterator<Item = &PeripheralEntry> {
    map.peripheral_entries()
        .filter(move |entry| entry.irqs.iter().any(|line| line.irq.number == number))
}

/// The first claimed resource that makes `source` raise line `number`, with
/// its owner.
fn user<'r>(
    resources: &'r [Resource],
    source: &PeripheralEntry,
    number: u16,
) -> Option<(&'r Resource, Owner)> {
    let name = source.name.as_str();
    let signal = source
        .irqs
        .iter()
        .find(|line| line.irq.number == number)
        .and_then(|line| line.signal.as_deref());
    resources.iter().find_map(|resource| {
        let owner = resource.grants.first()?.owner;
        let raises = match &resource.key {
            ResourceKey::Peripheral(peripheral) | ResourceKey::GpioPort(peripheral) => {
                peripheral.eq_ignore_ascii_case(name)
            }
            ResourceKey::DoorbellChannel { block, .. }
            | ResourceKey::DoorbellWindow { block, .. } => block.eq_ignore_ascii_case(name),
            ResourceKey::DmaChannel(channel) => channel
                .to_ascii_uppercase()
                .strip_prefix(&name.to_ascii_uppercase())
                .is_some_and(|rest| rest.starts_with('_')),
            // EXTI1_5 is EXTI1's signal `5`: only that line's edge raises it.
            ResourceKey::ExtiLine { controller, line } => {
                name.eq_ignore_ascii_case(&format!("EXTI{controller}"))
                    && signal.is_some_and(|signal| signal == line.to_string())
            }
            _ => false,
        };
        raises.then_some((resource, owner))
    })
}

fn owner_name(owner: Owner) -> String {
    match owner {
        Owner::Core(core) => core.to_string(),
        Owner::Platform(PlatformUser::TimeDriver) => "the time driver".into(),
        Owner::Platform(PlatformUser::ScmiAgent) => "the SCMI agent".into(),
        Owner::Platform(PlatformUser::ClockTree) => "the clock tree".into(),
        Owner::Platform(PlatformUser::SecureStage) => "the secure stage".into(),
        Owner::Bsp => "the board's Linux device tree".into(),
    }
}
