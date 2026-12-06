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

use std::collections::{BTreeMap, BTreeSet};

use consortium_cfg_common::config::{BusDevice, ChipSelect, Peripheral, VisibleCore};

use crate::{
    CfgError,
    ir::{AttachedDevice, DeviceKind, HwConfig, IrBuilder, Owner, Select},
    source::ManifestPath,
    target::Family,
};

use super::{
    Report, Resolver,
    pins::{claim_gpio, identifier},
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Bus {
    Spi,
    I2c,
    I3c,
    Uart,
}

fn bus(kind: Option<&str>) -> Option<Bus> {
    Some(match kind? {
        "spi" | "lpspi" => Bus::Spi,
        "i2c" | "lpi2c" => Bus::I2c,
        "i3c" => Bus::I3c,
        "uart" | "usart" | "lpuart" => Bus::Uart,
        _ => return None,
    })
}

pub(super) fn hardware_config(
    kind: Option<&str>,
    peripheral: &Peripheral,
    at: &ManifestPath,
    family: Family,
    report: &mut Report<'_>,
) -> Result<HwConfig, CfgError> {
    let bus = bus(kind);
    let timer = matches!(kind, Some("tim" | "tpm" | "lptim" | "lpit" | "gpt"));
    let watchdog = matches!(kind, Some("wdog" | "rtwdog" | "iwdg" | "wwdg"));
    for (field, present, valid) in [
        (
            "clock",
            peripheral.clock.is_some(),
            bus == Some(Bus::I2c) || kind == Some("adc"),
        ),
        (
            "frequency",
            peripheral.frequency.is_some(),
            matches!(bus, Some(Bus::I2c | Bus::I3c)),
        ),
        (
            "i2c_frequency",
            peripheral.i2c_frequency.is_some(),
            bus == Some(Bus::I3c),
        ),
        (
            "scl_rising_time_ns",
            peripheral.scl_rising_time_ns.is_some(),
            bus == Some(Bus::I2c),
        ),
        (
            "scl_falling_time_ns",
            peripheral.scl_falling_time_ns.is_some(),
            bus == Some(Bus::I2c),
        ),
        (
            "swap_rx_tx",
            peripheral.swap_rx_tx.is_some(),
            bus == Some(Bus::Uart) && family == Family::Stm32mp2,
        ),
        (
            "rs485_rts_delay",
            peripheral.rs485_rts_delay.is_some(),
            bus == Some(Bus::Uart),
        ),
        ("timeout", peripheral.timeout.is_some(), watchdog),
        ("function", peripheral.function.is_some(), timer),
    ] {
        if present && !valid {
            report(
                CfgError::PeripheralProperty(format!(
                    "`{field}` is unavailable for this peripheral on this chip"
                )),
                at.clone().key(field),
                None,
            )?;
        }
    }
    for (field, value) in [
        ("clock", peripheral.clock),
        ("frequency", peripheral.frequency),
        ("i2c_frequency", peripheral.i2c_frequency),
        ("timeout", peripheral.timeout),
    ] {
        if value == Some(0) {
            report(
                CfgError::PeripheralProperty(format!("`{field}` must be positive")),
                at.clone().key(field),
                None,
            )?;
        }
    }
    if !peripheral.channel.is_empty() && !matches!(kind, Some("adc" | "dac")) {
        report(
            CfgError::PeripheralProperty("named channels require an ADC or DAC".into()),
            at.clone().key("channel"),
            None,
        )?;
    }
    let mut indices = BTreeMap::new();
    let mut names = BTreeSet::new();
    for (name, index) in &peripheral.channel {
        let channel_at = at.clone().key("channel").key(name);
        if !identifier(name) || !names.insert(name.to_ascii_uppercase()) {
            report(
                CfgError::InvalidName(format!("invalid or duplicate channel name '{name}'")),
                channel_at.clone(),
                None,
            )?;
        }
        if let Some(first) = indices.insert(*index, channel_at.clone()) {
            report(
                CfgError::PeripheralProperty(format!("duplicate channel index {index}")),
                channel_at,
                Some(first),
            )?;
        }
    }
    Ok(HwConfig {
        clock: peripheral.clock,
        frequency: peripheral.frequency,
        i2c_frequency: peripheral.i2c_frequency,
        scl_rising_time_ns: peripheral.scl_rising_time_ns,
        scl_falling_time_ns: peripheral.scl_falling_time_ns,
        swap_rx_tx: peripheral.swap_rx_tx,
        rs485_rts_delay: peripheral.rs485_rts_delay,
        timeout: peripheral.timeout,
        timer_function: peripheral.function,
        channels: peripheral.channel.clone(),
    })
}

impl Resolver<'_> {
    pub(super) fn resolve_devices(
        &self,
        ir: &mut IrBuilder,
        bus_name: &str,
        kind: Option<&str>,
        peripheral: &Peripheral,
        at: &ManifestPath,
        report: &mut Report<'_>,
    ) -> Result<Vec<AttachedDevice>, CfgError> {
        if peripheral.device.is_empty() {
            return Ok(Vec::new());
        }
        let at = at.clone().key("device");
        let Some(bus) = bus(kind) else {
            report(
                CfgError::BusDevice("devices require an SPI, I2C, I3C or UART controller".into()),
                at,
                None,
            )?;
            return Ok(Vec::new());
        };
        let mut devices: Vec<_> = peripheral.device.iter().collect();
        devices.sort_by_key(|(name, _)| *name);
        let mut result = Vec::new();
        let mut names = BTreeSet::new();
        let mut addresses = BTreeMap::new();
        let mut pids = BTreeMap::new();
        let mut selects = BTreeMap::new();
        for (name, device) in devices {
            let at = at.clone().key(name);
            if !identifier(name) || !names.insert(name.to_ascii_uppercase()) {
                report(
                    CfgError::InvalidName(format!("invalid or duplicate device name '{name}'")),
                    at.clone(),
                    None,
                )?;
            }
            if !device_shape(bus, device, peripheral.owner, &at, report)? {
                continue;
            }
            let kind = match bus {
                Bus::Spi => {
                    let Some(cs) = &device.cs else {
                        reject("an SPI device requires a chip select", "cs", &at, report)?;
                        continue;
                    };
                    let selected = match cs {
                        ChipSelect::Hardware(hw) => {
                            let field = at.clone().key("cs").key("hw");
                            let mut routes = self
                                .target
                                .signals()?
                                .into_iter()
                                .flat_map(|map| map.signals().iter())
                                .filter(|route| {
                                    route
                                        .peripheral
                                        .as_deref()
                                        .is_some_and(|name| name.eq_ignore_ascii_case(bus_name))
                                });
                            if !routes.any(|route| {
                                route.signal.as_deref().is_some_and(|signal| {
                                    (signal == "NSS" && hw.hw == 0)
                                        || signal
                                            .strip_prefix("PCS")
                                            .and_then(|index| index.parse().ok())
                                            == Some(hw.hw)
                                })
                            }) {
                                reject(
                                    "this controller has no such hardware chip select",
                                    "cs",
                                    &at,
                                    report,
                                )?;
                            }
                            unique(&mut selects, hw.hw, field, "SPI chip select", report)?;
                            Select::Hardware(hw.hw)
                        }
                        ChipSelect::Gpio(gpio) => {
                            let Some(pin) = claim_gpio(
                                ir,
                                &gpio.pin,
                                Owner::Core(peripheral.owner),
                                Default::default(),
                                at.clone().key("cs").key("pin"),
                                report,
                            )?
                            else {
                                continue;
                            };
                            Select::Gpio(pin)
                        }
                    };
                    if device.mode.is_some_and(|mode| mode > 3) {
                        reject("SPI mode must be in 0..=3", "mode", &at, report)?;
                    }
                    DeviceKind::Spi {
                        cs: selected,
                        mode: device.mode.unwrap_or(0),
                        bit_order: device.bit_order.unwrap_or_default(),
                        frequency: device.frequency,
                        active: device
                            .cs_active
                            .unwrap_or(consortium_cfg_common::config::Polarity::Low),
                    }
                }
                Bus::I2c => {
                    let Some(address) = device.address else {
                        reject("an I2C device requires an address", "address", &at, report)?;
                        continue;
                    };
                    if address > 0x3ff {
                        reject("I2C address exceeds 10 bits", "address", &at, report)?;
                    }
                    unique(
                        &mut addresses,
                        address,
                        at.clone().key("address"),
                        "I2C address",
                        report,
                    )?;
                    DeviceKind::I2c { address }
                }
                Bus::I3c => {
                    if device.static_address.is_none() && device.pid.is_none() {
                        reject(
                            "an I3C device requires a static address or PID",
                            "",
                            &at,
                            report,
                        )?;
                    }
                    for (field, address) in [
                        ("static_address", device.static_address),
                        ("assigned_address", device.assigned_address),
                    ] {
                        if let Some(address) = address {
                            if !(0x08..=0x77).contains(&address)
                                && !(field == "static_address" && address != 0 && address <= 0x7f)
                            {
                                reject("invalid I3C address", field, &at, report)?;
                            }
                            if field == "static_address" || Some(address) != device.static_address {
                                unique(
                                    &mut addresses,
                                    u16::from(address),
                                    at.clone().key(field),
                                    "I3C address",
                                    report,
                                )?;
                            }
                        }
                    }
                    if let Some(pid) = device.pid {
                        if pid >= 1 << 48 {
                            reject("I3C PID exceeds 48 bits", "pid", &at, report)?;
                        }
                        unique(&mut pids, pid, at.clone().key("pid"), "I3C PID", report)?;
                    }
                    DeviceKind::I3c {
                        static_address: device.static_address,
                        pid: device.pid,
                        assigned_address: device.assigned_address,
                    }
                }
                Bus::Uart => {
                    if !result.is_empty() {
                        reject(
                            "a UART controller can have only one device",
                            "",
                            &at,
                            report,
                        )?;
                    }
                    if let (Some(baud), Some(max)) = (device.baud, device.max_baud)
                        && baud > max
                    {
                        reject("baud exceeds max_baud", "baud", &at, report)?;
                    }
                    DeviceKind::Uart {
                        baud: device.baud,
                        max_baud: device.max_baud,
                    }
                }
            };
            result.push(AttachedDevice {
                name: name.clone(),
                compatible: device.compatible.clone(),
                kind,
            });
        }
        Ok(result)
    }
}

pub(super) fn gpio_chip_select(
    family: Family,
    name: &str,
    peripheral: &Peripheral,
    devices: &[AttachedDevice],
    at: &ManifestPath,
    report: &mut Report<'_>,
) -> Result<Option<u8>, CfgError> {
    if family == Family::Stm32mp2
        || !devices.iter().any(|device| {
            matches!(
                device.kind,
                DeviceKind::Spi {
                    cs: Select::Gpio(_),
                    ..
                }
            )
        })
    {
        return Ok(None);
    }

    // These are the native PCS counts from the i.MX HAL SPI instances.
    let count = if name.eq_ignore_ascii_case("LPSPI4") {
        3
    } else {
        2
    };
    let routed: BTreeSet<_> = peripheral
        .pin
        .keys()
        .filter_map(|signal| {
            signal
                .to_ascii_uppercase()
                .strip_prefix("PCS")?
                .parse::<u8>()
                .ok()
        })
        .collect();
    let hardware: BTreeSet<_> = devices
        .iter()
        .filter_map(|device| match device.kind {
            DeviceKind::Spi {
                cs: Select::Hardware(index),
                ..
            } => Some(index),
            _ => None,
        })
        .collect();
    let index = (0..count).find(|index| !routed.contains(index) && !hardware.contains(index));
    if index.is_none() {
        reject(
            "GPIO chip selects require an unrouted native PCS",
            "device",
            at,
            report,
        )?;
    }
    Ok(index)
}

fn device_shape(
    bus: Bus,
    device: &BusDevice,
    owner: VisibleCore,
    at: &ManifestPath,
    report: &mut Report<'_>,
) -> Result<bool, CfgError> {
    let mut valid = true;
    for (field, present, allowed) in [
        ("cs", device.cs.is_some(), Bus::Spi),
        ("mode", device.mode.is_some(), Bus::Spi),
        ("bit_order", device.bit_order.is_some(), Bus::Spi),
        ("frequency", device.frequency.is_some(), Bus::Spi),
        ("cs_active", device.cs_active.is_some(), Bus::Spi),
        ("address", device.address.is_some(), Bus::I2c),
        ("static_address", device.static_address.is_some(), Bus::I3c),
        (
            "assigned_address",
            device.assigned_address.is_some(),
            Bus::I3c,
        ),
        ("pid", device.pid.is_some(), Bus::I3c),
        ("baud", device.baud.is_some(), Bus::Uart),
        ("max_baud", device.max_baud.is_some(), Bus::Uart),
    ] {
        if present && bus != allowed {
            reject(
                "device property is unavailable on this bus",
                field,
                at,
                report,
            )?;
            valid = false;
        }
    }
    if let Some(compatible) = &device.compatible {
        let reason = if owner != VisibleCore::Ap {
            Some("`compatible` requires owner = \"ap\"")
        } else if compatible.trim().is_empty() || bus == Bus::Spi && compatible == "spidev" {
            Some("expected a Linux device compatible string other than bare \"spidev\"")
        } else {
            None
        };
        if let Some(reason) = reason {
            reject(reason, "compatible", at, report)?;
            valid = false;
        }
    }
    for (field, rate) in [
        ("frequency", device.frequency),
        ("baud", device.baud),
        ("max_baud", device.max_baud),
    ] {
        if rate == Some(0) {
            reject("device rate must be positive", field, at, report)?;
            valid = false;
        }
    }
    Ok(valid)
}

fn unique<K: Ord>(
    values: &mut BTreeMap<K, ManifestPath>,
    key: K,
    at: ManifestPath,
    label: &str,
    report: &mut Report<'_>,
) -> Result<(), CfgError> {
    if let Some(first) = values.get(&key) {
        return report(
            CfgError::BusDevice(format!("duplicate {label} on one bus")),
            at,
            Some(first.clone()),
        );
    }
    values.insert(key, at);
    Ok(())
}

fn reject(
    message: &str,
    field: &str,
    at: &ManifestPath,
    report: &mut Report<'_>,
) -> Result<(), CfgError> {
    let at = if field.is_empty() {
        at.clone()
    } else {
        at.clone().key(field)
    };
    report(CfgError::BusDevice(message.into()), at, None)
}
