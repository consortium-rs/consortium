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

//! Linux device-tree changes derived from resource ownership.

use std::collections::{BTreeMap, BTreeSet};

use crate::dts::{
    Cell, Deletion, File, Node, NodeOverlay, PropValue, Property, Reference, ToDts,
    resolve::ResolvedTree,
};
use consortium_data::config::{
    GpioUse, Initial, PadConfig, Polarity, VisibleCore,
    pin::{Bias, Drive, Speed},
};
use consortium_data::signal::Mux;

use crate::{
    CfgError,
    ir::{Function, Gpio, Owner, ResourceInfo, ResourceKey, SystemIr},
    resolve::bsp,
    target::Family,
};

#[derive(Debug, Clone, Default)]
pub(crate) struct Ownership {
    disabled: BTreeSet<u64>,
    dma: BTreeMap<u64, u64>,
    gpio: BTreeMap<String, GpioBank>,
    signals: BTreeMap<String, SignalGroup>,
    reserved: BTreeMap<String, BTreeSet<u64>>,
    stm32: bool,
    imx93: bool,
}

#[derive(Debug, Clone)]
struct SignalGroup {
    address: u64,
    pins: Vec<(String, Mux, PadConfig)>,
}

#[derive(Debug, Clone)]
struct GpioBank {
    address: Option<u64>,
    pins: BTreeMap<u8, (Gpio, Mux, PadConfig)>,
}

impl Ownership {
    pub(crate) fn from_ir(ir: &SystemIr) -> Result<Self, CfgError> {
        let target = ir.target();
        let stm32 = target.family == Family::Stm32mp2;
        let imx93 = target.family == Family::Imx93;
        let address = |core, name: &str| {
            let entry = target.chipmap(core).ok().flatten()?.peripheral(name)?;
            Some(u64::from(entry.base))
        };
        // The AP usually has no PAC dump. STM32 cores share the non-secure bus map.
        let ap_address = |name: &str| {
            address(VisibleCore::Ap, name).or_else(|| {
                target
                    .database
                    .cp
                    .iter()
                    .find_map(|cp| address(cp.name.parse().ok()?, name))
            })
        };
        // On i.MX 95/952 the System Manager grants eDMA4/5 channels in pairs,
        // so a channel the manifest gives a controller core takes its partner
        // out of Linux's logical machine too; reserve both.
        let sm = if target.family == Family::Imx95 {
            consortium_data::sm::load(&target.chip)?
        } else {
            None
        };
        let mut out = Self {
            stm32,
            imx93,
            ..Self::default()
        };
        for resource in ir.resources() {
            let Some(core) = resource.grants.iter().find_map(|grant| match grant.owner {
                Owner::Core(core @ VisibleCore::Mcore(_)) => Some(core),
                _ => None,
            }) else {
                continue;
            };
            match &resource.key {
                ResourceKey::Peripheral(name) => out.disabled.extend(address(core, name)),
                ResourceKey::GpioPort(name) if !stm32 => out.disabled.extend(address(core, name)),
                ResourceKey::Pad(pad) if stm32 => {
                    if let Some((bank, line)) = stm32_pin(pad) {
                        out.reserved
                            .entry(format!("GPIO{bank}"))
                            .or_default()
                            .insert(line);
                    }
                }
                ResourceKey::DmaChannel(name) => {
                    let Some(map) = target.chipmap(core)? else {
                        continue;
                    };
                    let channel = if stm32 {
                        name.split_once("_Channel").and_then(|(controller, line)| {
                            Some((controller, line.parse::<u8>().ok()?))
                        })
                    } else {
                        map.edma_channel(name)
                            .map(|channel| (channel.controller, channel.index))
                    };
                    if let Some((controller, line)) = channel
                        && let Some(base) = address(core, controller)
                    {
                        let lines = sm.as_ref().map_or_else(
                            || vec![usize::from(line)],
                            |sm| sm.dma_channels_with(controller, usize::from(line)),
                        );
                        for line in lines {
                            if let Some(bit) = u32::try_from(line)
                                .ok()
                                .and_then(|line| 1u64.checked_shl(line))
                            {
                                *out.dma.entry(base).or_default() |= bit;
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        for function in ir.functions() {
            match function {
                Function::TimeDriver {
                    core,
                    timer: Some(timer),
                    ..
                } => {
                    if let ResourceKey::Peripheral(name) = &ir[*timer].key {
                        out.disabled.extend(address(*core, name));
                    }
                }
                Function::Driver(driver)
                    if (stm32 || imx93)
                        && !driver.pins.is_empty()
                        && ir[driver.instance]
                            .grants
                            .iter()
                            .any(|grant| grant.owner == Owner::Core(VisibleCore::Ap)) =>
                {
                    let name = driver.name.to_ascii_lowercase();
                    let Some(address) = ap_address(&name) else {
                        continue;
                    };
                    let mut pins = Vec::new();
                    for (_, id) in &driver.pins {
                        if let (ResourceKey::Pad(pad), ResourceInfo::Pad { mux, electrical }) =
                            (&ir[*id].key, &ir[*id].info)
                            && *mux != Mux::Dedicated
                        {
                            pins.push((pad.clone(), *mux, *electrical));
                        }
                    }
                    if !pins.is_empty() {
                        out.signals.insert(name, SignalGroup { address, pins });
                    }
                }
                Function::Gpio(gpio)
                    if ir[gpio.pin]
                        .grants
                        .iter()
                        .any(|grant| grant.owner == Owner::Core(VisibleCore::Ap)) =>
                {
                    let ResourceInfo::GpioPin { pad, port, line } = &ir[gpio.pin].info else {
                        continue;
                    };
                    let ResourceInfo::Pad { mux, electrical } = ir[*pad].info else {
                        continue;
                    };
                    let bank = out.gpio.entry(port.clone()).or_insert_with(|| GpioBank {
                        address: ap_address(port),
                        pins: BTreeMap::new(),
                    });
                    bank.pins.insert(*line, (gpio.clone(), mux, electrical));
                }
                _ => {}
            }
        }
        Ok(out)
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.disabled.is_empty()
            && self.dma.is_empty()
            && self.gpio.is_empty()
            && self.signals.is_empty()
            && self.reserved.is_empty()
    }

    pub(crate) fn has_keys(&self) -> bool {
        self.gpio.values().any(|bank| {
            bank.pins
                .values()
                .any(|(gpio, _, _)| matches!(gpio.use_, Some(GpioUse::Key(_))))
        })
    }

    fn disables(&self, node: &Node, addresses: &[u64]) -> bool {
        (!node.compatible().is_empty() || node.get_property("gpio-controller").is_some())
            && addresses.iter().any(|addr| self.disabled.contains(addr))
    }

    /// A controller handed to firmware loses all its Linux pinctrl states.
    /// Match the translated register address exactly as the renderer does.
    pub(crate) fn releases_pins(&self, tree: &ResolvedTree, path: &str, node: &Node) -> bool {
        !self.disabled.is_empty() && self.disables(node, &register_addresses(tree, path, node))
    }

    pub(crate) fn render(&self, tree: &ResolvedTree, base: &File) -> Result<String, CfgError> {
        if self.is_empty() {
            return Ok(String::new());
        }
        let mut file = File::new();
        let mut banks = BTreeMap::new();
        let mut consumers = BTreeMap::new();
        let mut masks = Vec::new();
        let mut iomuxc = None;
        super::for_each_node_path(base, &mut |path, node| {
            let target = node
                .labels
                .first()
                .map_or_else(|| Reference::path(path), Reference::label);
            if self.imx93 && node.compatible().contains(&"fsl,imx93-iomuxc") {
                iomuxc = Some(target.clone());
            }
            let addresses = register_addresses(tree, path, node);
            for (name, group) in &self.signals {
                if addresses.contains(&group.address) {
                    consumers
                        .entry(name)
                        .or_insert_with(Vec::new)
                        .push((target.clone(), node));
                }
            }
            if self.disables(node, &addresses) {
                let mut overlay = NodeOverlay::new(target.clone())
                    .property(Property::string("status", "disabled"));
                for property in &node.properties {
                    if property.name == "pinctrl-names"
                        || property
                            .name
                            .strip_prefix("pinctrl-")
                            .is_some_and(|index| index.parse::<u32>().is_ok())
                    {
                        overlay = overlay.deletion(Deletion::Property(property.name.clone()));
                    }
                }
                file.items.push(overlay.into());
            }
            if node.get_property("#dma-cells").is_some()
                && let Some(reserved) = addresses.iter().find_map(|address| self.dma.get(address))
            {
                masks.push((target.clone(), node, *reserved));
            }
            if node.get_property("gpio-controller").is_none() {
                return;
            }
            if let Some(lines) =
                string(node, "st,bank-name").and_then(|bank| self.reserved.get(bank))
            {
                // Keep the BSP's ranges, including expressions and separate cell lists.
                let mut ranges = Vec::new();
                if let Some(existing) = node
                    .get_property("gpio-reserved-ranges")
                    .and_then(|p| p.value.clone())
                {
                    ranges.push(existing);
                }
                for &line in lines {
                    ranges.push(PropValue::Cells(vec![Cell::number(line), Cell::number(1)]));
                }
                file.items.push(
                    NodeOverlay::new(target.clone())
                        .property(Property::compound("gpio-reserved-ranges", ranges))
                        .into(),
                );
            }
            if let Some((name, _)) = self.gpio.iter().find(|(name, bank)| {
                string(node, "st,bank-name") == Some(name.as_str())
                    || bank
                        .address
                        .is_some_and(|address| addresses.contains(&address))
            }) {
                banks.insert(name.as_str(), (path.to_owned(), target, node));
            }
        });

        for (target, node, reserved) in masks {
            file.items.push(
                NodeOverlay::new(target)
                    .property(dma_mask(node, reserved, self.stm32)?)
                    .into(),
            );
        }
        for (name, group) in &self.signals {
            let Some(matches) = consumers.get(name) else {
                continue;
            };
            // Multiple bindings can describe the same block (SPI and I2S).
            let (target, node) = match matches.as_slice() {
                [single] => single,
                _ => matches
                    .iter()
                    .find(|(_, node)| node.labels.contains(name))
                    .ok_or_else(|| {
                        CfgError::Manifest(format!("ambiguous Linux pinctrl consumer for {name}"))
                    })?,
            };
            group.emit(name, target, node, tree, iomuxc.as_ref(), &mut file)?;
        }
        let mut keys = Consumer::new("gpio-keys");
        let mut leds = Consumer::new("gpio-leds");
        for (name, bank) in &self.gpio {
            let (path, target, node) = banks.get(name.as_str()).ok_or_else(|| {
                CfgError::Manifest(format!("Linux device tree has no GPIO bank for {name}"))
            })?;
            let mut names = match node
                .get_property("gpio-line-names")
                .and_then(|property| property.value.as_ref())
            {
                Some(PropValue::Strings(names)) => names.clone(),
                _ => Vec::new(),
            };
            for (&line, (gpio, mux, electrical)) in &bank.pins {
                names.resize(names.len().max(usize::from(line) + 1), String::new());
                names[usize::from(line)] = gpio.name.clone();
                let Some(use_) = &gpio.use_ else {
                    continue;
                };
                let id = if self.stm32 {
                    format!(
                        "{}{line}",
                        char::from(name.as_bytes()[4]).to_ascii_lowercase()
                    )
                } else {
                    format!("{}_{line}", name.to_ascii_lowercase())
                };
                let label = format!("consortium_gpio_{id}");
                let group = Node::new(format!("consortium-gpio-{id}-0")).label(&label);
                let (controller, group) = if self.stm32 {
                    let port = name.as_bytes()[4];
                    let pin = (u64::from(port - b'A') * 16 + u64::from(line)) << 8;
                    let pins = pinconf(
                        Node::new("pins").property(numbers("pinmux", [pin])),
                        *electrical,
                    );
                    let (controller, _) = path.rsplit_once('/').expect("GPIO bank path");
                    (Reference::path(controller), group.child(pins))
                } else if self.imx93 {
                    let controller = imx93_iomuxc(iomuxc.as_ref(), &gpio.name)?;
                    let row = imx93_pin(*mux, *electrical, true, None)?;
                    (controller.clone(), group.property(numbers("fsl,pins", row)))
                } else {
                    return Err(CfgError::Manifest(format!(
                        "Linux pinctrl encoding for GPIO consumer '{}' is unavailable on this chip",
                        gpio.name
                    )));
                };
                file.items
                    .push(NodeOverlay::new(controller).child(group).into());
                let gpios = Property::cells(
                    "gpios",
                    [
                        Cell::reference(target.clone()),
                        Cell::number(u64::from(line)),
                        Cell::number(u64::from(gpio.active == Polarity::Low)),
                    ],
                );
                match use_ {
                    GpioUse::Key(key) => {
                        let mut child = Node::new(format!("button-{id}"))
                            .property(gpios)
                            .property(Property::string("label", &gpio.name))
                            .property(Property::cells("linux,code", [Cell::raw(&key.code)]));
                        if let Some(debounce) = key.debounce {
                            child =
                                child.property(numbers("debounce-interval", [u64::from(debounce)]));
                        }
                        keys.add(label, child);
                    }
                    GpioUse::Led(_) => leds.add(
                        label,
                        Node::new(format!("led-{id}"))
                            .property(gpios)
                            .property(Property::string("label", &gpio.name))
                            .property(Property::string(
                                "default-state",
                                if gpio.initial == Some(Initial::Active) {
                                    "on"
                                } else {
                                    "off"
                                },
                            )),
                    ),
                }
            }
            file.items.push(
                NodeOverlay::new(target.clone())
                    .property(Property::strings("gpio-line-names", names))
                    .into(),
            );
        }
        for consumer in [keys, leds] {
            if !consumer.pins.is_empty() {
                file.items
                    .push(Node::root().child(consumer.finish()).into());
            }
        }
        Ok(file.to_dts())
    }
}

fn stm32_pin(pad: &str) -> Option<(char, u64)> {
    let rest = pad.strip_prefix('P')?;
    let bank = rest.chars().next().filter(char::is_ascii_uppercase)?;
    let line = rest[1..].parse().ok()?;
    (line < 16).then_some((bank, line))
}

impl SignalGroup {
    fn emit(
        &self,
        name: &str,
        target: &Reference,
        node: &Node,
        tree: &ResolvedTree,
        iomuxc: Option<&Reference>,
        file: &mut File,
    ) -> Result<(), CfgError> {
        let mut names = match node
            .get_property("pinctrl-names")
            .and_then(|p| p.value.as_ref())
        {
            Some(PropValue::Strings(names)) => names.clone(),
            _ => Vec::new(),
        };
        let index = names
            .iter()
            .position(|state| state == "default")
            .unwrap_or_else(|| {
                names.push("default".into());
                names.len() - 1
            });
        // This state replaces the board's, so each pad keeps the settings the board
        // gave it there, except those the manifest names.
        let state = format!("pinctrl-{index}");
        let board = node
            .get_property(&state)
            .and_then(|property| property.value.as_ref())
            .map(|value| bsp::groups(value, tree, &bsp::phandles(tree)))
            .unwrap_or_default();
        let refs = if matches!(self.pins[0].1, Mux::Iomuxc { .. }) {
            let controller = imx93_iomuxc(iomuxc, name)?;
            let force_input = name.starts_with("lpi2c") || name.starts_with("i3c");
            let label = format!("consortium_{name}_iomuxc");
            let pins = self
                .pins
                .iter()
                .map(|(_, mux, electrical)| {
                    imx93_pin(
                        *mux,
                        *electrical,
                        force_input,
                        imx93_board_pad(&board, *mux),
                    )
                    .map(|row| row.map(Cell::number))
                })
                .collect::<Result<Vec<_>, _>>()?;
            let group = Node::new(format!("consortium-{name}-0"))
                .label(&label)
                .property(Property::compound(
                    "fsl,pins",
                    pins.into_iter().map(|row| PropValue::Cells(row.into())),
                ));
            file.items
                .push(NodeOverlay::new(controller.clone()).child(group).into());
            vec![Cell::reference(Reference::label(label))]
        } else {
            self.emit_stm32(name, tree, &board, file)?
        };
        file.items.push(
            NodeOverlay::new(target.clone())
                .property(Property::strings("pinctrl-names", names))
                .property(Property::cells(state, refs))
                .status_okay()
                .into(),
        );
        Ok(())
    }

    fn emit_stm32(
        &self,
        name: &str,
        tree: &ResolvedTree,
        board: &[&Node],
        file: &mut File,
    ) -> Result<Vec<Cell>, CfgError> {
        let mut groups = BTreeMap::new();
        for (pad, mux, electrical) in &self.pins {
            let mode = match mux {
                Mux::Af(index) => index + 1,
                Mux::Analog => 17,
                Mux::Additional => 0,
                Mux::Dedicated => unreachable!("dedicated pads are excluded from pinctrl"),
                Mux::Iomuxc { .. } => unreachable!("STM32 pin"),
            };
            let (port, line) = stm32_pin(pad)
                .ok_or_else(|| CfgError::Manifest(format!("invalid STM32 pad {pad}")))?;
            let mux = (u64::from(port as u8 - b'A') * 16 + line) << 8 | u64::from(mode);
            let controller = if port == 'Z' { "pinctrl_z" } else { "pinctrl" };
            let mut pins = Node::new(format!("pins-{}", pad.to_ascii_lowercase()))
                .property(numbers("pinmux", [mux]));
            let electrical = *electrical;
            if let Some(settings) = stm32_board_pad(board, pad) {
                for property in &settings.properties {
                    if !is_overridden(&property.name, &electrical) {
                        pins = pins.property(property.clone());
                    }
                }
            }
            groups
                .entry(controller)
                .or_insert_with(Vec::new)
                .push(pinconf(pins, electrical));
        }
        let mut refs = Vec::new();
        for (controller, pins) in groups {
            let reference = Reference::label(controller);
            if tree.node(&reference).is_none() {
                return Err(CfgError::Manifest(format!(
                    "Linux device tree lacks &{controller} for {name}"
                )));
            }
            let label = format!("consortium_{name}_{controller}");
            let mut group = Node::new(format!("consortium-{name}-0")).label(&label);
            group.children = pins;
            file.items
                .push(NodeOverlay::new(reference).child(group).into());
            refs.push(Cell::reference(Reference::label(label)));
        }
        Ok(refs)
    }
}

/// The board's node that configures `pad` in one of `groups`.
fn stm32_board_pad<'a>(groups: &[&'a Node], pad: &str) -> Option<&'a Node> {
    let mut found = None;
    for group in groups {
        bsp::walk(group, "/", &mut |node, _| {
            if let Some(value) = node.get_property("pinmux").and_then(|p| p.value.as_ref())
                && bsp::cells(value)
                    .into_iter()
                    .any(|cell| bsp::st_pad(cell).as_deref() == Some(pad))
            {
                found = Some(node);
            }
        });
    }
    found
}

/// Whether a board pin property is not a setting, or is one the manifest makes.
fn is_overridden(name: &str, config: &PadConfig) -> bool {
    matches!(name, "pinmux" | "phandle" | "linux,phandle")
        || config.bias.is_some() && name.starts_with("bias-")
        || config.drive.is_some() && matches!(name, "drive-push-pull" | "drive-open-drain")
        || config.speed.is_some() && name == "slew-rate"
        || config.schmitt.is_some() && name.starts_with("input-schmitt")
}

/// The pad-control cell the board gives this pad in one of `groups`.
fn imx93_board_pad(groups: &[&Node], mux: Mux) -> Option<u32> {
    let Mux::Iomuxc {
        mux_register,
        config_register,
        ..
    } = mux
    else {
        return None;
    };
    let pad = [mux_register, config_register].map(|address| u64::from(address & 0xfff));
    groups
        .iter()
        .filter_map(|group| group.get_property("fsl,pins")?.value.as_ref())
        .find_map(|value| {
            bsp::cells(value)
                .chunks_exact(6)
                .find_map(|row| match (row[0], row[1], row[5]) {
                    (Cell::Number(mux), Cell::Number(config), Cell::Number(control))
                        if [*mux, *config] == pad =>
                    {
                        u32::try_from(*control).ok()
                    }
                    _ => None,
                })
        })
}

fn imx93_iomuxc<'a>(
    controller: Option<&'a Reference>,
    consumer: &str,
) -> Result<&'a Reference, CfgError> {
    controller.ok_or_else(|| {
        CfgError::Manifest(format!(
            "Linux device tree lacks an i.MX 93 IOMUXC for {consumer}"
        ))
    })
}

/// `IMX_NO_PAD_CTL`: Linux leaves the pad-control register alone.
const NO_PAD_CTL: u32 = 1 << 31;
/// `Speed::High`: mainline's common `0x31e` without its pull-up. A zero drive
/// strength would leave the pad undriven.
const DEFAULT_PAD_CTL: u32 = 0x11e;

/// One `fsl,pins` row. `board` is the pad-control cell this pad has today.
fn imx93_pin(
    mux: Mux,
    config: PadConfig,
    force_input: bool,
    board: Option<u32>,
) -> Result<[u64; 6], CfgError> {
    let Mux::Iomuxc {
        mux_register,
        config_register,
        input,
        mux_mode,
    } = mux
    else {
        return Err(CfgError::Manifest("missing i.MX 93 IOMUXC route".into()));
    };
    let offset = |address| address & 0xfffu32;
    let (input_register, daisy) =
        input.map_or((0, 0), |(register, daisy)| (offset(register), daisy));
    let (mask, control) = crate::emit::platform::imx93::pad_control(config);
    // Linux writes the whole pad-control word, so the fields the manifest does not
    // set need a value too.
    let control = match board {
        Some(board) if mask == 0 || board & NO_PAD_CTL == 0 => board & !mask | control,
        _ if mask == 0 => NO_PAD_CTL,
        _ => DEFAULT_PAD_CTL & !mask | control,
    };
    let control = control | (u32::from(force_input) << 30);
    Ok([
        offset(mux_register),
        offset(config_register),
        input_register,
        u32::from(mux_mode),
        u32::from(daisy),
        control,
    ]
    .map(u64::from))
}

struct Consumer {
    node: Node,
    pins: Vec<Cell>,
}

impl Consumer {
    fn new(compatible: &str) -> Self {
        Self {
            node: Node::new(format!("{compatible}-consortium"))
                .property(Property::string("compatible", compatible)),
            pins: Vec::new(),
        }
    }

    fn add(&mut self, label: String, child: Node) {
        self.pins.push(Cell::reference(Reference::label(label)));
        self.node.children.push(child);
    }

    fn finish(self) -> Node {
        self.node
            .property(Property::string("pinctrl-names", "default"))
            .property(Property::cells("pinctrl-0", self.pins))
    }
}

fn pinconf(mut node: Node, config: PadConfig) -> Node {
    for name in [
        config.bias.map(|bias| match bias {
            Bias::PullUp => "bias-pull-up",
            Bias::PullDown => "bias-pull-down",
            Bias::Disable => "bias-disable",
        }),
        config.drive.map(|drive| match drive {
            Drive::PushPull => "drive-push-pull",
            Drive::OpenDrain => "drive-open-drain",
        }),
        config.schmitt.map(|enabled| {
            if enabled {
                "input-schmitt-enable"
            } else {
                "input-schmitt-disable"
            }
        }),
    ]
    .into_iter()
    .flatten()
    {
        node = node.property(Property::boolean(name));
    }
    if let Some(speed) = config.speed {
        let value = match speed {
            Speed::Low => 0,
            Speed::Medium => 1,
            Speed::High => 2,
            Speed::VeryHigh => 3,
        };
        node = node.property(numbers("slew-rate", [value]));
    }
    node
}

fn dma_mask(node: &Node, reserved: u64, stm32: bool) -> Result<Property, CfgError> {
    let existing = numeric_cells(node, "dma-channel-mask");
    if existing.is_empty() && node.get_property("dma-channel-mask").is_some() {
        return Err(CfgError::Manifest(format!(
            "cannot merge non-numeric dma-channel-mask on {}",
            node.name
        )));
    }
    let values = if stm32 {
        let count = numeric_cells(node, "dma-channels")
            .first()
            .copied()
            .unwrap_or(16)
            .min(32);
        let available = existing.first().copied().unwrap_or((1 << count) - 1);
        vec![available & !reserved]
    } else {
        // The eDMA driver treats set bits as unavailable, with the low word first.
        let low = existing.first().copied().unwrap_or_default() | (reserved & u64::from(u32::MAX));
        let high = existing.get(1).copied().unwrap_or_default() | (reserved >> 32);
        if high != 0 || existing.len() == 2 {
            vec![low, high]
        } else {
            vec![low]
        }
    };
    Ok(numbers("dma-channel-mask", values))
}

fn numbers(name: &str, values: impl IntoIterator<Item = u64>) -> Property {
    Property::cells(name, values.into_iter().map(Cell::number))
}

fn string<'a>(node: &'a Node, name: &str) -> Option<&'a str> {
    let PropValue::Strings(values) = node.get_property(name)?.value.as_ref()? else {
        return None;
    };
    values.first().map(String::as_str)
}

fn numeric_cells(node: &Node, name: &str) -> Vec<u64> {
    fn append(value: &PropValue, numbers: &mut Vec<u64>) -> Option<()> {
        match value {
            PropValue::Cells(cells) => {
                for cell in cells {
                    let Cell::Number(value) = cell else {
                        return None;
                    };
                    numbers.push(*value);
                }
            }
            PropValue::Compound(values) => {
                for value in values {
                    append(value, numbers)?;
                }
            }
            _ => return None,
        }
        Some(())
    }
    let mut numbers = Vec::new();
    if let Some(value) = node.get_property(name).and_then(|prop| prop.value.as_ref())
        && append(value, &mut numbers).is_none()
    {
        numbers.clear();
    }
    numbers
}

fn widths(bus: &Node) -> (usize, usize) {
    let width =
        |name, default| numeric_cells(bus, name).first().copied().unwrap_or(default) as usize;
    (width("#address-cells", 2), width("#size-cells", 1))
}

fn cell_value(cells: &[u64]) -> Option<u64> {
    match cells {
        [] => Some(0),
        [low] => Some(*low),
        [high, low] => Some(high << 32 | low),
        _ => None,
    }
}

fn register_addresses(tree: &ResolvedTree, path: &str, node: &Node) -> Vec<u64> {
    fn parent(path: &str) -> Option<&str> {
        let (parent, _) = path.rsplit_once('/')?;
        (path != "/").then_some(if parent.is_empty() { "/" } else { parent })
    }

    let regs = numeric_cells(node, "reg");
    let Some(mut bus_path) = parent(path).filter(|_| !regs.is_empty()) else {
        return Vec::new();
    };
    let mut bus = tree.node(&Reference::path(bus_path)).expect("parent bus");
    let (address, size) = widths(bus);
    if address == 0 || address > 2 || size == 0 || size > 2 {
        return Vec::new();
    }
    let mut addresses: Vec<_> = regs
        .chunks_exact(address + size)
        .filter_map(|reg| cell_value(&reg[..address]))
        .collect();
    while let Some(parent_path) = parent(bus_path) {
        let outer = tree
            .node(&Reference::path(parent_path))
            .expect("parent bus");
        let (address, size) = widths(bus);
        let (outer_address, _) = widths(outer);
        let ranges = numeric_cells(bus, "ranges");
        if bus.get_property("ranges").is_none() || address == 0 || outer_address == 0 || size == 0 {
            return Vec::new();
        }
        if !ranges.is_empty() {
            addresses.retain_mut(|value| {
                let translated = ranges
                    .chunks_exact(address + outer_address + size)
                    .find_map(|range| {
                        let start = cell_value(&range[..address])?;
                        let dest = cell_value(&range[address..address + outer_address])?;
                        let length = cell_value(&range[address + outer_address..])?;
                        let offset = value.checked_sub(start)?;
                        (offset < length)
                            .then(|| dest.checked_add(offset))
                            .flatten()
                    });
                if let Some(translated) = translated {
                    *value = translated;
                }
                translated.is_some()
            });
        }
        bus_path = parent_path;
        bus = outer;
    }
    addresses
}
