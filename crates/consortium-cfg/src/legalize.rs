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

//! The target's implicit claims for the current manifest schema.

use std::collections::BTreeSet;

use consortium_cfg_common::config::{Config, VisibleCore};

use crate::{
    ir::{
        Access, Function, Grant, IrBuilder, Origin, Owner, PlatformUser, Reason, ResourceInfo,
        ResourceKey,
    },
    resolve::path,
    target::Family,
};

pub(crate) fn apply(config: &Config, ir: &mut IrBuilder) {
    imply_gpio_ports(ir);
    ir.0.time_driver = config.profile.time_driver;
    if !ir.0.time_driver {
        return;
    }
    let timer_name = ir.0.target.family.timer();
    let mut cores = BTreeSet::new();
    let mut add = |core: VisibleCore| {
        if let VisibleCore::Mcore(_) = core {
            cores.insert(core.to_string());
        }
    };
    config.endpoints.keys().for_each(|party| add(party.core()));
    config
        .peripheral
        .values()
        .for_each(|peripheral| add(peripheral.owner));
    config.gpio.values().for_each(|gpio| add(gpio.owner));
    for channel in &config.ipc.channels {
        add(channel.primary.core());
        add(channel.secondary.core());
    }
    for core in cores {
        let core: VisibleCore = core.parse().expect("core name round-trips");
        let map = ir.0.target.chipmap(core).ok().flatten();
        if map.is_some_and(|map| !map.contains_peripheral(timer_name)) {
            continue;
        }
        let info = match map {
            Some(_) => ResourceInfo::Peripheral {
                singleton: timer_name.into(),
            },
            None => ResourceInfo::Unknown,
        };
        let timer = ir.claim(
            ResourceKey::Peripheral(timer_name.into()),
            info,
            Grant {
                owner: Owner::Platform(PlatformUser::TimeDriver),
                access: Access::Rw,
                origin: Origin {
                    path: path("profile").key("time_driver"),
                    reason: Reason::Generated {
                        by: PlatformUser::TimeDriver,
                    },
                },
            },
        );
        ir.0.functions.push(Function::TimeDriver { core, timer });
    }
}

fn imply_gpio_ports(ir: &mut IrBuilder) {
    let stm32 = ir.0.target.family == Family::Stm32mp2;
    let claims: Vec<_> =
        ir.0.resources
            .iter()
            .filter_map(|resource| {
                let port = match (&resource.key, &resource.info) {
                    (ResourceKey::Pad(pad), _) if stm32 => {
                        let rest = pad.strip_prefix('P')?;
                        let port = rest.get(..1)?;
                        format!("GPIO{port}")
                    }
                    (_, ResourceInfo::GpioPin { port, .. }) if !stm32 => port.clone(),
                    _ => return None,
                };
                Some((
                    ResourceKey::GpioPort(port),
                    resource.key.clone(),
                    resource.grants.clone(),
                ))
            })
            .collect();
    for (port, by, grants) in claims {
        for grant in grants {
            ir.claim(
                port.clone(),
                ResourceInfo::Intrinsic,
                Grant {
                    origin: Origin {
                        path: grant.origin.path.clone(),
                        reason: Reason::Implied { by: by.clone() },
                    },
                    ..grant
                },
            );
        }
    }
}
