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

//! The target's implicit claims for the current manifest schema.

use std::collections::BTreeSet;

use consortium_data::config::{Config, LintLevel, VisibleCore};

use crate::{
    diag::{Code, DiagCtxt, Diagnostic, ErrorGuaranteed, Level},
    ir::{
        Access, Function, Grant, IrBuilder, Origin, Owner, PlatformUser, Reason, ResourceInfo,
        ResourceKey,
    },
    resolve::path,
    target::Family,
};

pub(crate) fn apply(
    config: &Config,
    ir: &mut IrBuilder,
    dcx: &mut DiagCtxt,
) -> Result<(), ErrorGuaranteed> {
    imply_gpio_ports(ir);
    let family = ir.0.target.family;
    let default = family.timer();
    let selection = config.profile.time_driver.as_deref();
    let timer_name = selection.unwrap_or(default).to_ascii_uppercase();
    let at = path("profile").key("time_driver");
    let diagnostic = |message| Diagnostic::error(Code::TIME_DRIVER, message).at(at.clone());
    let systick = timer_name == "SYSTICK";
    let width = timer_width(family, &timer_name);
    if width.is_none() && !systick {
        return Err(dcx.emit_error(diagnostic(format!(
            "{timer_name} is unsupported by the {family:?} time driver"
        ))));
    }

    let errors = dcx.error_count();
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
    config.dbg.cores.keys().copied().for_each(&mut add);
    for channel in &config.ipc.channels {
        for party in [channel.primary, channel.secondary] {
            if !channel.endpoints.get(&party).is_some_and(|ep| ep.foreign) {
                add(party.core());
            }
        }
    }
    let mut narrow = false;
    for core in cores {
        let core: VisibleCore = core.parse().expect("core name round-trips");
        // SysTick is in the core: it claims nothing and needs no chip map (SUP-D5).
        let systick_driver = |ir: &mut IrBuilder, dcx: &mut DiagCtxt| {
            ir.0.functions.push(Function::TimeDriver {
                core,
                timer: None,
                clock: None,
            });
            // SysTick stops, or wakes late, while the i.MX 93 CM33 sleeps
            // (2026-12-21), so every SysTick core is kept awake.
            if !matches!(config.lints.systick_never_sleeps, LintLevel::Allow) {
                let mut notice = diagnostic(format!(
                    "SysTick backs the {core} time driver, so {core} never sleeps: its executor stays busy at full power. Use {default} for a core that sleeps (systick_never_sleeps)"
                ));
                if matches!(config.lints.systick_never_sleeps, LintLevel::Warn) {
                    notice.level = Level::Warning;
                }
                dcx.emit(notice);
            }
        };
        // On i.MX 95/952 SysTick's rate is the core's System Manager root, read
        // over SCMI at boot (SUP-D5.1), so the chip data must name that root.
        let systick_rate_known = |ir: &IrBuilder| {
            family != Family::Imx95
                || ir
                    .0
                    .target
                    .chipmap(core)
                    .ok()
                    .flatten()
                    .is_some_and(|map| map.core_clock().is_some())
        };
        if systick {
            if !systick_rate_known(ir) {
                // As for a timer: a core with no chip map gets a note, a map
                // without the core's root an error.
                let mapped = matches!(ir.0.target.chipmap(core), Ok(Some(_)));
                let mut notice = diagnostic(if mapped {
                    format!(
                        "SysTick cannot back the {core} time driver: the chip data names no System Manager clock for the core"
                    )
                } else {
                    format!("{core} has no chip map to read its SysTick rate from")
                });
                if !mapped {
                    notice.level = Level::Note;
                }
                dcx.emit(notice);
                continue;
            }
            systick_driver(ir, dcx);
            continue;
        }
        let map = ir.0.target.chipmap(core).map_err(|error| {
            dcx.emit_error(Diagnostic::from_cfg_error(&error.into()).at(at.clone()))
        })?;
        let Some(map) = map else {
            let mut notice = diagnostic(format!(
                "{core} has no chip map to verify its time-driver timer"
            ));
            if selection.is_none() {
                notice.level = Level::Note;
            }
            dcx.emit(notice);
            continue;
        };
        let Some(timer) = map.peripheral(&timer_name) else {
            let mut notice = diagnostic(format!(
                "{core} cannot access the time-driver timer {timer_name}"
            ));
            if !map
                .peripheral_entries()
                .any(|entry| timer_width(family, &entry.name).is_some())
            {
                // The STM32MP25 CM0+ reaches no TIM2-5/12/15: it falls back to its
                // SysTick, so every controller core keeps a time driver.
                notice.level = Level::Note;
                if systick_rate_known(ir) {
                    notice.message = format!(
                        "{core} has no supported time-driver timer, so its SysTick backs the time driver"
                    );
                    // The note says why SysTick was chosen, before the lint says
                    // what that costs.
                    dcx.emit(notice);
                    systick_driver(ir, dcx);
                    continue;
                }
                notice.message = format!("{core} has no supported time-driver timer");
            }
            dcx.emit(notice);
            continue;
        };
        if !map.has_pac_interrupts()
            || !timer
                .irqs
                .first()
                .is_some_and(|line| map.steering(&line.irq).is_none())
        {
            dcx.emit(diagnostic(format!(
                "time-driver timer {timer_name} has no direct NVIC vector available on {core}"
            )));
            continue;
        }
        narrow |= width == Some(16);
        let info = ResourceInfo::Peripheral {
            singleton: timer.name.clone(),
        };
        let timer = ir.claim(
            ResourceKey::Peripheral(timer_name.clone()),
            info,
            Grant {
                owner: Owner::Platform(PlatformUser::TimeDriver),
                access: Access::Rw,
                origin: Origin {
                    path: at.clone(),
                    reason: Reason::Generated {
                        by: PlatformUser::TimeDriver,
                    },
                },
            },
        );
        ir.0.functions.push(Function::TimeDriver {
            core,
            timer: Some(timer),
            clock: None,
        });
    }
    if timer_name != default && !systick {
        let message = match family {
            Family::Stm32mp2 => format!(
                "only TIM2 can back the STM32MP2 time driver until {timer_name} is validated on hardware in SUP-C1.8"
            ),
            Family::Imx93 | Family::Imx95 => format!(
                "only {default} can back the time driver until SUP-C resolves its rate from the clock IR. The current HAL bring-up assumes {default} at 400/3 MHz"
            ),
        };
        dcx.emit(diagnostic(message));
    }
    if narrow && !matches!(config.lints.narrow_time_driver, LintLevel::Allow) {
        let mut notice = diagnostic(format!(
            "{timer_name} is a 16-bit timer and wakes the core on every counter overflow (narrow_time_driver)"
        ));
        if matches!(config.lints.narrow_time_driver, LintLevel::Warn) {
            notice.level = Level::Warning;
        }
        dcx.emit(notice);
    }
    dcx.result_since(errors)
}

fn timer_width(family: Family, name: &str) -> Option<u8> {
    match (family, name) {
        (Family::Stm32mp2, "TIM2" | "TIM5")
        | (Family::Imx93 | Family::Imx95, "LPIT1" | "LPIT2") => Some(32),
        (Family::Stm32mp2, "TIM3" | "TIM4" | "TIM12" | "TIM15") => Some(16),
        _ => None,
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
