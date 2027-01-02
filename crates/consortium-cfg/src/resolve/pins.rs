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

use std::collections::BTreeSet;

use consortium_data::config::{GpioMode, GpioUse, McoreName, PadConfig, VisibleCore};
use consortium_data::signal::Mux;

use crate::{
    CfgError,
    ir::{Function, Gpio, IrBuilder, Owner, ResourceId, ResourceInfo, ResourceKey},
    source::ManifestPath,
    target::{Family, Target},
};

use super::{Report, Resolver, declared, path};

impl Resolver<'_> {
    pub(super) fn resolve_gpio(
        &self,
        ir: &mut IrBuilder,
        report: &mut Report<'_>,
    ) -> Result<(), CfgError> {
        let mut names = BTreeSet::new();
        for (pad, gpio) in &self.config.gpio {
            let at = path("gpio").key(pad);
            let name = gpio.name.as_deref().unwrap_or(pad);
            if !identifier(name) || !names.insert(name.to_ascii_uppercase()) {
                report(
                    CfgError::InvalidName(format!("invalid or duplicate GPIO name '{name}'")),
                    at.clone().key("name"),
                    None,
                )?;
            }
            if !self.target.has_core(gpio.owner) {
                report(
                    CfgError::OwnerNotVisible(
                        pad.clone(),
                        gpio.owner.to_string(),
                        self.target.chip.clone(),
                    ),
                    at.clone().key("owner"),
                    None,
                )?;
                continue;
            }
            check_pad_config(self.target.family, gpio.electrical, &at, report)?;
            let ap = gpio.owner == VisibleCore::Ap;
            if gpio.use_.is_some() && !ap {
                gpio_error("use", "GPIO consumers require owner = \"ap\"", &at, report)?;
            }
            if ap && gpio.use_.is_none() {
                for (present, field) in [
                    (gpio.mode.is_some(), "mode"),
                    (gpio.initial.is_some(), "initial"),
                    (gpio.interrupt.is_some(), "interrupt"),
                    (gpio.electrical != PadConfig::default(), ""),
                ] {
                    if present {
                        gpio_error(
                            field,
                            "this GPIO setting requires an AP consumer",
                            &at,
                            report,
                        )?;
                    }
                }
            }
            if gpio.initial.is_some() && gpio.mode != Some(GpioMode::Output) {
                gpio_error(
                    "initial",
                    "initial level requires mode = \"output\"",
                    &at,
                    report,
                )?;
            }
            if gpio.interrupt.is_some()
                && (matches!(gpio.mode, Some(GpioMode::Output | GpioMode::Analog))
                    || matches!(gpio.use_, Some(GpioUse::Key(_))))
            {
                gpio_error(
                    "interrupt",
                    "interrupt requires an input-capable pin without an implicit key interrupt",
                    &at,
                    report,
                )?;
            }
            if gpio.interrupt.is_some() && !ap {
                // A controller core waits on the edge through an async
                // `gpio::Input`, which only an input pin has (SUP-D1).
                if gpio.mode == Some(GpioMode::Flex) {
                    gpio_error(
                        "interrupt",
                        "an edge interrupt on a controller core requires mode = \"input\"",
                        &at,
                        report,
                    )?;
                }
                if gpio.owner == VisibleCore::Mcore(McoreName::Cm0p) {
                    gpio_error(
                        "interrupt",
                        "the CM0+ has no generated interrupt table to bind its EXTI2 line; \
                         take the pin as an input and write the vector by hand",
                        &at,
                        report,
                    )?;
                }
            }
            if let Some(GpioUse::Key(key)) = &gpio.use_ {
                if !identifier(&key.code)
                    || !key.code.starts_with("KEY_") && !key.code.starts_with("BTN_")
                {
                    gpio_error(
                        "use",
                        "a GPIO key requires a KEY_* or BTN_* event code",
                        &at,
                        report,
                    )?;
                }
                if matches!(gpio.mode, Some(GpioMode::Output | GpioMode::Analog)) {
                    gpio_error(
                        "mode",
                        "a GPIO key requires an input-capable pin",
                        &at,
                        report,
                    )?;
                }
            }
            if matches!(gpio.use_, Some(GpioUse::Led(_))) {
                if matches!(gpio.mode, Some(mode) if mode != GpioMode::Output) {
                    gpio_error("mode", "a GPIO LED requires output mode", &at, report)?;
                }
                if gpio.interrupt.is_some() {
                    gpio_error(
                        "interrupt",
                        "a GPIO LED cannot request interrupts",
                        &at,
                        report,
                    )?;
                }
            }
            let owner = Owner::Core(gpio.owner);
            let Some(pin) = claim_gpio(ir, pad, owner, gpio.electrical, at.clone(), report)? else {
                continue;
            };
            let ResourceInfo::GpioPin { line, .. } = ir.0[pin].info else {
                unreachable!()
            };
            let exti = (self.target.family == Family::Stm32mp2
                && (gpio.interrupt.is_some() || matches!(gpio.use_, Some(GpioUse::Key(_)))))
            .then(|| {
                // The CM0+ reaches only EXTI2; the A35 and the CM33 take every
                // port through EXTI1 (decided 2026-12-19, SUP-D1).
                let controller = match gpio.owner {
                    VisibleCore::Mcore(McoreName::Cm0p) => 2,
                    _ => 1,
                };
                ir.claim(
                    ResourceKey::ExtiLine { controller, line },
                    ResourceInfo::Intrinsic,
                    declared(
                        owner,
                        at.clone().key(if gpio.use_.is_some() {
                            "use"
                        } else {
                            "interrupt"
                        }),
                    ),
                )
            });
            ir.0.functions.push(Function::Gpio(Gpio {
                name: name.into(),
                pin,
                exti,
                mode: gpio.mode,
                active: gpio.active,
                initial: gpio.initial,
                interrupt: gpio.interrupt,
                use_: gpio.use_.clone(),
            }));
        }
        Ok(())
    }
}

pub(super) fn check_pad_config(
    family: Family,
    config: PadConfig,
    at: &ManifestPath,
    report: &mut Report<'_>,
) -> Result<(), CfgError> {
    if let Some(strength) = config.vendor.dse {
        let message = if family == Family::Stm32mp2 {
            Some("vendor.dse is unavailable on STM32MP2")
        } else if !(1..=6).contains(&strength) {
            Some("vendor.dse must be in 1..=6")
        } else {
            None
        };
        if let Some(message) = message {
            report(
                CfgError::PadConfig(message.into()),
                at.clone().key("vendor").key("dse"),
                None,
            )?;
        }
    }
    if config.schmitt.is_some() && family == Family::Stm32mp2 {
        report(
            CfgError::PadConfig("Schmitt trigger configuration is unavailable on STM32MP2".into()),
            at.clone().key("schmitt"),
            None,
        )?;
    }
    Ok(())
}

fn gpio_error(
    field: &str,
    message: &str,
    at: &ManifestPath,
    report: &mut Report<'_>,
) -> Result<(), CfgError> {
    let at = if field.is_empty() {
        at.clone()
    } else {
        at.clone().key(field)
    };
    report(CfgError::GpioRule(message.into()), at, None)
}

pub(super) fn identifier(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|ch| ch.is_ascii_alphabetic() || ch == '_')
        && name != "_"
        && chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
        && syn::parse_str::<syn::Ident>(name).is_ok()
}

pub(super) fn claim_gpio(
    ir: &mut IrBuilder,
    pad: &str,
    owner: Owner,
    electrical: PadConfig,
    at: ManifestPath,
    report: &mut Report<'_>,
) -> Result<Option<ResourceId>, CfgError> {
    let pad = pad.to_ascii_uppercase();
    let Some((port, line, mux)) = gpio_route(&ir.0.target, &pad)? else {
        gpio_error(
            "",
            &format!("pad '{pad}' is not a GPIO pin on this chip"),
            &at,
            report,
        )?;
        ir.claim(
            ResourceKey::Pad(pad),
            ResourceInfo::Error,
            declared(owner, at),
        );
        return Ok(None);
    };
    let target = &ir.0.target;
    if let Some(package) = target.package()?
        && target
            .signals()?
            .and_then(|map| map.pad(&pad))
            .and_then(|pad| pad.packages.as_ref())
            .is_some_and(|packages| !packages.contains(&package.name))
    {
        gpio_error(
            "",
            &format!("GPIO pad '{pad}' is not bonded out in {}", package.name),
            &at,
            report,
        )?;
    }
    if let Owner::Core(core) = owner
        && core != VisibleCore::Ap
        && target
            .chipmap(core)?
            .is_some_and(|map| !map.contains_peripheral(&port))
    {
        gpio_error(
            "",
            &format!("GPIO port '{port}' is unavailable to {core}"),
            &at,
            report,
        )?;
    }
    let pad_id = ir.claim(
        ResourceKey::Pad(pad.clone()),
        ResourceInfo::Pad { mux, electrical },
        declared(owner, at.clone()),
    );
    Ok(Some(ir.claim(
        ResourceKey::GpioPin(pad),
        ResourceInfo::GpioPin {
            pad: pad_id,
            port,
            line,
        },
        declared(owner, at),
    )))
}

fn gpio_route(target: &Target, pad: &str) -> Result<Option<(String, u8, Mux)>, CfgError> {
    let Some(map) = target.signals()? else {
        return Ok(None);
    };
    if !map.pad(pad).is_some_and(|pad| !pad.dedicated) {
        return Ok(None);
    }
    if target.family == Family::Stm32mp2 {
        let Some(rest) = pad.strip_prefix('P') else {
            return Ok(None);
        };
        let Some(port) = rest
            .get(..1)
            .filter(|port| port.as_bytes()[0].is_ascii_uppercase())
        else {
            return Ok(None);
        };
        return Ok(rest[1..]
            .parse::<u8>()
            .ok()
            .filter(|line| *line < 16)
            .map(|line| (format!("GPIO{port}"), line, Mux::Additional)));
    }
    Ok(map
        .signals()
        .iter()
        .filter(|route| route.pad == pad)
        .find_map(|route| {
            let port = route.peripheral.as_ref()?.strip_prefix("GPIO")?;
            if port.parse::<u8>().is_err() {
                return None;
            }
            let signal = route.signal.as_deref()?;
            let digits = signal.trim_start_matches(|ch: char| !ch.is_ascii_digit());
            let line = digits.parse().ok()?;
            Some((format!("GPIO{port}"), line, route.mux))
        }))
}
