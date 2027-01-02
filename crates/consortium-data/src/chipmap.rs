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

//! Per-core peripheral and interrupt maps, embedded at compile time from the
//! generated chip dumps (`database/chip/*.json`).
//!
//! Each JSON file is a single core's view of a chip: the peripheral MMIO bases
//! and the NVIC interrupt numbers as extracted from the vendor CMSIS headers.
//! Because there is one file per core, the set of peripherals in a core's file
//! *is* the set that core can reach — this is the filter used when a
//! `[peripheral.<name>]` is assigned to a coprocessor.
//!
//! `scripts/pac/annotate_chips.py` adds three facts per peripheral: every
//! interrupt line it raises ([`PeripheralEntry::irqs`]), the clock gate this
//! core opens for it ([`PeripheralEntry::clock`]), and on STM32MP2 the RIFSC
//! entry that assigns it to a core ([`PeripheralEntry::rifsc`]).

use std::collections::HashMap;

use crate::error::DataError;
use crate::family::{matches, normalize};

/// A chip dump bundled into the binary, paired with the family prefix and core
/// name that select it.
struct Embedded {
    /// Lowercase part-number prefix that selects this family (e.g. `stm32mp25`).
    family: &'static str,
    /// Lowercase core name this dump describes (e.g. `cm33`, `cm7`, `cm0p`).
    core: &'static str,
    /// Whether the chip PAC's shipped `Interrupt` table is generated from *this*
    /// core's dump (see `scripts/pac/gen_interrupts.py`). A PAC carries one
    /// table per chip, so only one core per family is covered; code generation
    /// must not spell `Interrupt::<name>` for any other core, because the
    /// variant exists but carries the covered core's number.
    pac: bool,
    /// The source number of IRQSTEER input 0, on a core whose sources from
    /// [`FIRST_STEERED`] on reach it through IRQSTEER (the i.MX 95/952 CM7):
    /// source `n` is input `n - base`.
    steer_base: Option<u16>,
    /// The raw JSON dump.
    json: &'static str,
}

/// Inputs per IRQSTEER output, as Linux's `irq-imx-irqsteer.c` sizes them for
/// the same IP. `scripts/pac/gen_peripherals.py` uses the same figure.
const INPUTS_PER_OUTPUT: u16 = 64;

/// The first steered source number on the i.MX 937/95/952 CM7, whose NVIC has 240
/// lines. Input 0 is not this number: on the FRDM-IMX95 MU7_A (244),
/// MSGINTR1 (246) and MSGINTR2 (247) assert inputs 10, 12 and 13, so the
/// base is 234 (SUP-A3, December 3, 2026; i.MX 937 and 952 assumed alike).
const FIRST_STEERED: u16 = 240;

/// All bundled per-core chip dumps.
///
/// Ordered most-specific family prefix first, mirroring the chip-family
/// database resolution.
const CHIPS: &[Embedded] = &[
    Embedded {
        family: "stm32mp25",
        core: "cm33",
        pac: true,
        steer_base: None,
        json: include_str!("../database/chip/stm32mp25_cm33.json"),
    },
    Embedded {
        family: "stm32mp25",
        core: "cm0p",
        // The CM0+ has its own, differently numbered NVIC table, and the PAC
        // ships the CM33 one.
        pac: false,
        steer_base: None,
        json: include_str!("../database/chip/stm32mp25_cm0p.json"),
    },
    Embedded {
        family: "stm32mp23",
        core: "cm33",
        // `stm32mp23x` selects the PAC's `stm32mp257` table, whose CM33 lines
        // are numbered identically.
        pac: true,
        steer_base: None,
        json: include_str!("../database/chip/stm32mp23_cm33.json"),
    },
    Embedded {
        family: "stm32mp21",
        core: "cm33",
        pac: true,
        steer_base: None,
        json: include_str!("../database/chip/stm32mp21_cm33.json"),
    },
    Embedded {
        family: "mimx952",
        core: "cm7",
        pac: true,
        steer_base: Some(234),
        json: include_str!("../database/chip/mimx952_cm7.json"),
    },
    Embedded {
        family: "mimx95",
        core: "cm7",
        pac: true,
        steer_base: Some(234),
        json: include_str!("../database/chip/mimx95_cm7.json"),
    },
    Embedded {
        family: "mimx937",
        core: "cm7",
        pac: true,
        steer_base: Some(234),
        json: include_str!("../database/chip/mimx937_cm7.json"),
    },
    Embedded {
        family: "mimx93",
        core: "cm33",
        pac: true,
        steer_base: None,
        json: include_str!("../database/chip/mimx93_cm33.json"),
    },
];

/// Raw JSON shape of a chip dump (only the fields we consume).
#[derive(serde::Deserialize)]
struct RawChip {
    irqs: Vec<RawIrq>,
    peripherals: Vec<RawPeripheral>,
    #[serde(default)]
    clock_nodes: Vec<String>,
    #[serde(default)]
    core_clock: Option<CoreClock>,
}

#[derive(serde::Deserialize)]
struct RawIrq {
    name: String,
    value: u16,
}

#[derive(serde::Deserialize)]
struct RawPeripheral {
    name: String,
    base_address: String,
    block: String,
    #[serde(default)]
    irqs: Vec<RawPeripheralIrq>,
    #[serde(default)]
    clock: Option<ClockGate>,
    #[serde(default)]
    clock_root: Option<ClockRoot>,
    #[serde(default)]
    rifsc: Option<RifscEntry>,
}

#[derive(serde::Deserialize)]
struct RawPeripheralIrq {
    signal: Option<String>,
    name: String,
}

/// A resolved peripheral: its MMIO base and register-block reference.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeripheralEntry {
    /// Instance name exactly as the dump spells it, e.g. `LPI2C1`. Lookups are
    /// case-insensitive, so this is what code generation must use when it needs
    /// to name the matching HAL peripheral singleton.
    pub name: String,
    /// Physical base address as seen by the owning core.
    pub base: u32,
    /// Register-block reference from the dump, e.g. `lpi2c/LPI2C` or `gpio/GPIO`.
    pub block: String,
    /// Every interrupt line of this core that the peripheral raises, in NVIC
    /// order. A line two peripherals share is listed under both.
    pub irqs: Vec<PeripheralIrq>,
    /// The gate this core opens to clock the peripheral, if it has one it can
    /// reach.
    pub clock: Option<ClockGate>,
    /// Verified parent of the peripheral gate, where the topology is known.
    pub clock_root: Option<ClockRoot>,
    /// The RIFSC entry that assigns the peripheral to a core on STM32MP2.
    /// `None` for a block that filters its own resources (GPIO banks, HPDMA,
    /// IPCC, HSEM, EXTI, RTC, ...) and on every other family.
    pub rifsc: Option<RifscEntry>,
}

/// One STM32MP2 RIFSC peripheral entry. Instances with the same entry, such as
/// every FDCAN, can only belong to one core.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
pub struct RifscEntry {
    /// The name ST's device-tree bindings give it, e.g. `STM32MP25_RIFSC_UART5_ID`.
    pub id: String,
    /// Its index in the RIFSC peripheral table.
    pub index: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
pub struct ClockRoot {
    pub name: String,
    pub index: Option<u16>,
    #[serde(default)]
    pub sources: Vec<String>,
}

/// One interrupt line a peripheral raises.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeripheralIrq {
    /// The line's role within the peripheral: the part of its name after the
    /// peripheral's (`FDCAN1_IT1` → `IT1`, `DMA4_0_1` → `0_1`), or `None` when
    /// the line is named after the peripheral alone.
    pub signal: Option<String>,
    /// The line itself.
    pub irq: IrqEntry,
}

/// How a core clocks a peripheral, as `scripts/pac/annotate_chips.py` records it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum ClockGate {
    /// An STM32MP2 `RCC_<X>CFGR` register, read from this die's CMSIS header
    /// (the RCC layout differs between dies).
    Rcc {
        /// Register name, e.g. `FDCANCFGR`.
        register: String,
        /// Byte offset within RCC.
        offset: u32,
        /// Bit of the clock enable.
        enable: u8,
        /// Bit of the peripheral reset, if the register has one.
        reset: Option<u8>,
        /// Bit of the clock enable in CSleep, if the register has one.
        lp_enable: Option<u8>,
        /// Whether another peripheral of this map uses the same register.
        shared: bool,
    },
    /// An i.MX 93 CCM LPCG.
    Lpcg {
        /// LPCG index, MCUX's `clock_ip_name_t`.
        index: u16,
        /// Offset of the gate within `CCM_CTRL` (`0x8000 + index * 0x40`).
        offset: u32,
        /// Whether another peripheral of this map uses the same gate.
        shared: bool,
    },
    /// An i.MX 95/952 System Manager clock, reached over SCMI.
    Scmi {
        /// SCMI clock id of the root that feeds the peripheral.
        id: u32,
        /// System Manager root name, e.g. `LPUART1` or `BUSAON`.
        root: String,
        /// Whether another peripheral of this map uses the same root.
        shared: bool,
    },
}

/// The clock of the core itself, as `scripts/pac/annotate_chips.py` records it:
/// what SysTick counts. Read for its rate, never gated (SUP-D5.1).
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum CoreClock {
    /// An i.MX 95/952 System Manager root, reached over SCMI.
    Scmi {
        /// SCMI clock id of the root, e.g. 95 for the M7.
        id: u32,
        /// System Manager root name, e.g. `M7`.
        root: String,
    },
}

impl ClockGate {
    /// Whether another peripheral of the same map uses this gate, so enabling
    /// code must count users before disabling it.
    pub fn shared(&self) -> bool {
        match self {
            Self::Rcc { shared, .. } | Self::Lpcg { shared, .. } | Self::Scmi { shared, .. } => {
                *shared
            }
        }
    }
}

impl PeripheralEntry {
    /// The block *kind* — the part before the `/`, lowercased (e.g. `lpi2c`).
    pub fn kind(&self) -> &str {
        self.block.split('/').next().unwrap_or(&self.block)
    }
}

/// A resolved interrupt: its NVIC number and canonical name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IrqEntry {
    /// External interrupt number (exception number minus 16).
    pub number: u16,
    /// Canonical interrupt name from the dump (e.g. `LPI2C1`). The PAC's
    /// `Interrupt` variants are generated from these same names, so this is what
    /// a `#[interrupt] fn <name>()` vector is called.
    pub name: String,
}

/// How a steered source reaches the core through IRQSTEER: the
/// `consortium_hal::line::Steered` a generated driver binding carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Steering {
    /// Input index within the IRQSTEER block.
    pub input: u16,
    /// IRQSTEER output the input is grouped under.
    pub output: u8,
    /// The NVIC line that output drives.
    pub line: u16,
}

/// A channel singleton synthesized from an i.MX eDMA controller.
#[derive(Debug)]
pub struct EdmaChannel<'map> {
    /// The HAL singleton name, e.g. `EDMA5_2_CH0`.
    pub name: String,
    /// The controller's canonical peripheral name.
    pub controller: &'map str,
    /// Hardware channel number within the controller.
    pub index: u8,
    /// Completion interrupt, including a line shared by a channel pair.
    pub completion: Option<&'map IrqEntry>,
    /// Controller-wide error interrupt, when this core can receive it.
    pub error: Option<&'map IrqEntry>,
}

/// A core's IRQSTEER source numbering.
#[derive(Debug, Clone)]
struct Steer {
    /// Source number of input 0.
    base: u16,
    /// NVIC line of each output, by output index.
    outputs: Vec<u16>,
}

/// A single core's peripheral and interrupt map.
#[derive(Debug, Clone)]
pub struct ChipMap {
    /// Peripheral entries keyed by lowercased instance name.
    peripherals: HashMap<String, PeripheralEntry>,
    /// Interrupt entries keyed by lowercased interrupt name.
    irqs: HashMap<String, IrqEntry>,
    /// Whether the chip PAC's `Interrupt` enum describes *this* core.
    pac_interrupts: bool,
    clock_nodes: Vec<String>,
    core_clock: Option<CoreClock>,
    /// IRQSTEER numbering, on a core that has one.
    steer: Option<Steer>,
}

impl ChipMap {
    pub fn clock_nodes(&self) -> &[String] {
        &self.clock_nodes
    }

    /// The clock the core runs from, where the chip data records one: on the
    /// i.MX 95/952 M7, the System Manager root a controller reads for SysTick.
    pub fn core_clock(&self) -> Option<&CoreClock> {
        self.core_clock.as_ref()
    }

    pub fn peripheral_entries(&self) -> impl Iterator<Item = &PeripheralEntry> {
        self.peripherals.values()
    }

    /// Look up a peripheral instance by name (case-insensitive).
    pub fn peripheral(&self, name: &str) -> Option<&PeripheralEntry> {
        self.peripherals.get(&name.to_ascii_lowercase())
    }

    /// Whether this core can reach the named peripheral instance.
    pub fn contains_peripheral(&self, name: &str) -> bool {
        self.peripherals.contains_key(&name.to_ascii_lowercase())
    }

    /// Look up an i.MX eDMA channel synthesized by the HAL generator.
    /// The controller layout matches `IMX9_DMA_CHANNELS` in
    /// `scripts/pac/gen_peripherals.py`. STM32 DMA channels have their own
    /// peripheral entries.
    pub fn edma_channel(&self, name: &str) -> Option<EdmaChannel<'_>> {
        let name = name.to_ascii_lowercase();
        let (controller, index) = name.rsplit_once("_ch")?;
        let channel: u8 = index.parse().ok()?;
        let controller = self.peripheral(controller)?;
        let count = match controller.kind() {
            "dma" if controller.name == "DMA3" => 31,
            "dma4" | "dma5" => 64,
            _ => return None,
        };
        if channel >= count || index != channel.to_string() {
            return None;
        }

        let completion = controller.irqs.iter().find(|line| {
            let Some(signal) = line.signal.as_deref() else {
                return false;
            };
            let (first, last) = signal.split_once('_').unwrap_or((signal, signal));
            matches!((first.parse::<u8>(), last.parse::<u8>()),
                (Ok(first), Ok(last)) if (first..=last).contains(&channel))
        });
        let error = controller
            .irqs
            .iter()
            .find(|line| line.signal.as_deref() == Some("ERROR"));
        Some(EdmaChannel {
            name: format!("{}_CH{channel}", controller.name),
            controller: &controller.name,
            index: channel,
            completion: completion.map(|line| &line.irq),
            error: error.map(|line| &line.irq),
        })
    }

    /// Every peripheral instance name this core can reach, as the dump spells
    /// them. Order is unspecified; callers that emit code must sort.
    pub fn peripheral_names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.peripherals.values().map(|p| p.name.clone()).collect();
        names.sort();
        names
    }

    /// Look up an interrupt by name (case-insensitive).
    pub fn irq(&self, name: &str) -> Option<&IrqEntry> {
        self.irqs.get(&name.to_ascii_lowercase())
    }

    /// Every external interrupt in the core map, in unspecified order.
    pub fn irq_entries(&self) -> impl Iterator<Item = &IrqEntry> {
        self.irqs.values()
    }

    /// Look up an interrupt by its external interrupt number.
    ///
    /// The hardware doorbell database records only the raw NVIC position for a
    /// party, so this is how code generation recovers the line's canonical name.
    /// Numbers are unique within a dump; if one ever repeats, the entry with the
    /// lowest name wins so the result stays deterministic.
    pub fn irq_by_number(&self, number: u16) -> Option<&IrqEntry> {
        self.irqs
            .values()
            .filter(|entry| entry.number == number)
            .min_by(|a, b| a.name.cmp(&b.name))
    }

    /// Whether the chip PAC's `Interrupt` enum is generated from this core's
    /// dump, and therefore whether generated code may name a line as
    /// `Interrupt::<name>` instead of by number.
    ///
    /// A PAC ships one interrupt table per chip (see
    /// `scripts/pac/gen_interrupts.py`), taken from the primary controller core.
    /// On a secondary core such as STM32MP2's CM0+, a shared line name like
    /// `IPCC2_RX` exists in both tables under *different* numbers, so spelling
    /// the variant there would enable the wrong vector.
    pub fn has_pac_interrupts(&self) -> bool {
        self.pac_interrupts
    }

    /// How `irq` reaches this core through IRQSTEER, or `None` when it is an
    /// NVIC line of its own.
    ///
    /// A steered source is not a vector of the core: enabling its number at the
    /// NVIC enables nothing (or another line), and its handler runs from its
    /// output's vector. Code generation must route it through IRQSTEER or
    /// refuse it.
    pub fn steering(&self, irq: &IrqEntry) -> Option<Steering> {
        let steer = self.steer.as_ref()?;
        if irq.number < FIRST_STEERED {
            return None;
        }
        let input = irq.number - steer.base;
        let output = input / INPUTS_PER_OUTPUT;
        // `load` checked every steered line of the map against the outputs.
        let line = *steer.outputs.get(usize::from(output))?;
        Some(Steering {
            input,
            output: u8::try_from(output).ok()?,
            line,
        })
    }
}

/// Resolve and parse the per-core chip map for a chip part number and core name.
///
/// `chip` is the `[profile] chip` part number; `core` is the coprocessor name
/// (e.g. `cm7`). The lookup is a case-insensitive family match, with the
/// `imx*` aliases rewritten to the `mimx*` prefixes, mirroring the chip-family
/// database.
///
/// # Errors
///
/// Returns [`DataError::ChipMapUnavailable`] when no bundled dump matches, or
/// [`DataError::ChipMapParse`] when the dump fails to deserialize.
pub fn load(chip: &str, core: &str) -> Result<ChipMap, DataError> {
    let needle = normalize(chip);
    let core_key = core.to_ascii_lowercase();
    let entry = CHIPS
        .iter()
        .find(|entry| matches(&needle, entry.family) && entry.core == core_key)
        .ok_or_else(|| DataError::ChipMapUnavailable {
            chip: chip.to_string(),
            core: core.to_string(),
        })?;

    let raw: RawChip = serde_json::from_str(entry.json).map_err(|err| DataError::ChipMapParse {
        chip: chip.to_string(),
        core: core.to_string(),
        detail: err.to_string(),
    })?;

    let irqs: HashMap<String, IrqEntry> = raw
        .irqs
        .into_iter()
        .map(|irq| {
            (
                irq.name.to_ascii_lowercase(),
                IrqEntry {
                    number: irq.value,
                    name: irq.name,
                },
            )
        })
        .collect();

    let mut peripherals = HashMap::with_capacity(raw.peripherals.len());
    for p in raw.peripherals {
        let base = parse_hex(&p.base_address).ok_or_else(|| DataError::ChipMapParse {
            chip: chip.to_string(),
            core: core.to_string(),
            detail: format!(
                "peripheral '{}' has invalid base '{}'",
                p.name, p.base_address
            ),
        })?;
        let mut lines = Vec::with_capacity(p.irqs.len());
        for line in p.irqs {
            let irq = irqs.get(&line.name.to_ascii_lowercase()).ok_or_else(|| {
                DataError::ChipMapParse {
                    chip: chip.to_string(),
                    core: core.to_string(),
                    detail: format!(
                        "peripheral '{}' names unknown interrupt '{}'",
                        p.name, line.name
                    ),
                }
            })?;
            lines.push(PeripheralIrq {
                signal: line.signal,
                irq: irq.clone(),
            });
        }
        lines.sort_by_key(|line| line.irq.number);
        peripherals.insert(
            p.name.to_ascii_lowercase(),
            PeripheralEntry {
                name: p.name,
                base,
                block: p.block,
                irqs: lines,
                clock: p.clock,
                clock_root: p.clock_root,
                rifsc: p.rifsc,
            },
        );
    }

    let steer = entry
        .steer_base
        .map(|base| steer_outputs(&peripherals, &irqs, base))
        .transpose()
        .map_err(|detail| DataError::ChipMapParse {
            chip: chip.to_string(),
            core: core.to_string(),
            detail,
        })?;

    Ok(ChipMap {
        peripherals,
        irqs,
        pac_interrupts: entry.pac,
        clock_nodes: raw.clock_nodes,
        core_clock: raw.core_clock,
        steer,
    })
}

/// The IRQSTEER outputs of a map whose sources from `base` on are steered,
/// from the IRQSTEER peripheral's own lines (signal `m` is output `m`).
///
/// Fails when the map has no single IRQSTEER, when its outputs are not
/// numbered `0..n`, or when a steered line falls past the last output.
fn steer_outputs(
    peripherals: &HashMap<String, PeripheralEntry>,
    irqs: &HashMap<String, IrqEntry>,
    base: u16,
) -> Result<Steer, String> {
    let mut blocks = peripherals.values().filter(|p| p.kind() == "irqsteer");
    let (Some(block), None) = (blocks.next(), blocks.next()) else {
        return Err("a steered core needs exactly one IRQSTEER".into());
    };
    let mut outputs = Vec::with_capacity(block.irqs.len());
    for line in &block.irqs {
        let index = line.signal.as_deref().and_then(|s| s.parse::<usize>().ok());
        if index != Some(outputs.len()) {
            return Err(format!("IRQSTEER output {:?} out of order", line.signal));
        }
        outputs.push(line.irq.number);
    }
    let reach = base + INPUTS_PER_OUTPUT * outputs.len() as u16;
    if let Some(past) = irqs.values().find(|irq| irq.number >= reach) {
        return Err(format!(
            "steered source {} ({}) is past IRQSTEER's {} outputs",
            past.name,
            past.number,
            outputs.len()
        ));
    }
    Ok(Steer { base, outputs })
}

/// Parse a `0x`-prefixed (or bare) hexadecimal address.
fn parse_hex(value: &str) -> Option<u32> {
    let trimmed = value.trim();
    let digits = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
        .unwrap_or(trimmed);
    u32::from_str_radix(digits, 16).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// i.MX 95's MSGINTR1 (source 246) is input 12 of output 0, NVIC line 224,
    /// as measured; its eDMA5_3 channels sit on later outputs.
    #[test]
    fn imx95_steered_sources_resolve_to_their_output() {
        let map = load("imx95", "cm7").unwrap();
        let msgintr1 = map.irq("MSGINTR1").unwrap();
        assert_eq!(
            map.steering(msgintr1),
            Some(Steering {
                input: 12,
                output: 0,
                line: 224
            })
        );
        let ch0 = map.irq("DMA5_3_0_1").unwrap();
        assert_eq!(
            map.steering(ch0),
            Some(Steering {
                input: 128,
                output: 2,
                line: 226
            })
        );
        // Direct lines, IRQSTEER's own outputs included, are not steered.
        for name in ["LPI2C1", "MU7_B", "DMA5_2_0_1", "IRQSTEER_0"] {
            assert_eq!(map.steering(map.irq(name).unwrap()), None, "{name}");
        }
    }

    /// On i.MX 952 an ordinary peripheral is reachable only through IRQSTEER.
    #[test]
    fn imx952_lpspi9_is_steered_through_the_last_output() {
        let map = load("imx952", "cm7").unwrap();
        let lpspi9 = &map.peripheral("LPSPI9").unwrap().irqs[0].irq;
        assert_eq!(
            map.steering(lpspi9),
            Some(Steering {
                input: 720,
                output: 11,
                line: 235
            })
        );
    }

    /// STM32MP25's CM33 has NVIC lines past 240 of its own; nothing is steered.
    #[test]
    fn cores_without_irqsteer_steer_nothing() {
        let map = load("stm32mp257fak3", "cm33").unwrap();
        let high = map.irq_by_number(260).expect("an NVIC line past 240");
        assert_eq!(map.steering(high), None);
        let map = load("imx93", "cm33").unwrap();
        assert_eq!(map.steering(map.irq("LPI2C1").unwrap()), None);
    }

    #[test]
    fn resolves_imx95_cm7_lpi2c_and_irq() {
        let map = load("imx95", "cm7").expect("imx95 cm7 map should resolve");
        let lpi2c1 = map.peripheral("LPI2C1").expect("LPI2C1 should exist");
        assert_ne!(lpi2c1.base, 0);
        assert_eq!(lpi2c1.kind(), "lpi2c");
        // LPI2C instance name maps 1:1 to its interrupt name.
        assert!(map.irq("LPI2C1").is_some());
    }

    #[test]
    fn resolves_stm32mp25_cm33_gpio() {
        let map = load("stm32mp257fak3", "cm33").expect("stm32mp25 cm33 map should resolve");
        let gpioa = map.peripheral("GPIOA").expect("GPIOA should exist");
        assert_eq!(gpioa.kind(), "gpio");
        assert!(map.contains_peripheral("i2c1"));
    }

    /// An i.MX 952 CM7 shares IP names with the i.MX 95 CM7 but not their
    /// addresses (its LPUART3–8, CAN2/3, and MU7/8 all move), so it must get
    /// its own map. i.MX 937 follows i.MX 952.
    #[test]
    fn imx952_cm7_has_its_own_map() {
        let imx952 = load("mimx95294avzxn", "cm7").expect("i.MX 952 cm7 should resolve");
        let imx95 = load("mimx9596avzxn", "cm7").expect("i.MX 95 cm7 should resolve");
        assert_eq!(imx952.peripheral("LPUART3").unwrap().base, 0x4219_0000);
        assert_eq!(imx95.peripheral("LPUART3").unwrap().base, 0x4257_0000);
        // AON instances keep their i.MX 95 addresses.
        assert_eq!(
            imx952.peripheral("LPUART1").unwrap().base,
            imx95.peripheral("LPUART1").unwrap().base
        );
        assert!(!imx952.contains_peripheral("CAN4"));
        let imx937 = load("mimx9375", "cm7").expect("i.MX 937 cm7 should resolve");
        assert_eq!(imx937.peripheral("LPUART3").unwrap().base, 0x4219_0000);
        assert!(imx937.has_pac_interrupts());
        assert!(imx952.has_pac_interrupts());
    }

    #[test]
    fn rejects_imx91_and_the_imx952_cm33() {
        // i.MX 91 has no real-time core, and Linux's view is not a per-core map.
        assert!(matches!(
            load("mimx9131", "ca55"),
            Err(DataError::ChipMapUnavailable { .. })
        ));
        // The bundled i.MX 952 dump is the CM7's; the CM33 runs the System Manager.
        assert!(matches!(
            load("mimx95294avzxn", "cm33"),
            Err(DataError::ChipMapUnavailable { .. })
        ));
    }

    /// A peripheral lists every line it raises, not only the one named after
    /// it: the advanced timers' four and FDCAN's two (SUP-A3 binds them).
    #[test]
    fn peripherals_list_every_interrupt_line() {
        let map = load("stm32mp257fak3", "cm33").unwrap();
        let signals = |name: &str| -> Vec<Option<String>> {
            let p = map.peripheral(name).unwrap();
            p.irqs.iter().map(|line| line.signal.clone()).collect()
        };
        assert_eq!(
            signals("FDCAN1"),
            [Some("IT0".to_string()), Some("IT1".to_string())]
        );
        let mut tim1 = signals("TIM1");
        tim1.sort();
        assert_eq!(
            tim1,
            ["BRK", "CC", "TRG_COM", "UP"].map(|s| Some(s.to_string()))
        );
        let tim2 = &map.peripheral("TIM2").unwrap().irqs;
        assert_eq!(tim2.len(), 1);
        assert_eq!(tim2[0].signal, None);
        assert_eq!(tim2[0].irq, *map.irq("TIM2").unwrap());

        // i.MX: eDMA lines serve channel pairs, and the MU lines name a window.
        let imx93 = load("mimx93", "cm33").unwrap();
        let dma4 = &imx93.peripheral("DMA4").unwrap().irqs;
        assert!(dma4.iter().any(|l| l.signal.as_deref() == Some("0_1")));
        assert!(dma4.iter().any(|l| l.signal.as_deref() == Some("ERROR")));
        let mub = &imx93.peripheral("MU1_MUB").unwrap().irqs;
        assert_eq!(mub.len(), 1);
        assert_eq!(mub[0].irq.name, "MU1_B");
        // i.MX 93's only ADC instance is `ADC1`, its lines `ADC_*`.
        assert_eq!(imx93.peripheral("ADC1").unwrap().irqs.len(), 3);
    }

    /// Clock gates per family, spot-checked against their vendor sources.
    #[test]
    fn peripherals_carry_their_clock_gate() {
        // STM32MP25: RM0457 `RCC_FDCANCFGR` at 0x7E0, shared by every instance.
        let mp25 = load("stm32mp257fak3", "cm33").unwrap();
        assert_eq!(
            mp25.peripheral("FDCAN2").unwrap().clock,
            Some(ClockGate::Rcc {
                register: "FDCANCFGR".into(),
                offset: 0x7e0,
                enable: 1,
                reset: Some(0),
                lp_enable: Some(2),
                shared: true,
            })
        );
        let tim2 = mp25.peripheral("TIM2").unwrap().clock.clone().unwrap();
        assert!(
            matches!(&tim2, ClockGate::Rcc { register, offset: 0x704, .. } if register == "TIM2CFGR")
        );
        assert!(!tim2.shared());
        // ADC1/ADC2 share one gate on MP25; MP21 gates each on its own.
        let adc1 = |chip: &str| match mp_clock(chip, "ADC1") {
            ClockGate::Rcc { register, .. } => register,
            other => panic!("{other:?}"),
        };
        assert_eq!(adc1("stm32mp257fak3"), "ADC12CFGR");
        assert_eq!(adc1("stm32mp215fan3"), "ADC1CFGR");
        // HPDMA channels gate through their controller.
        assert!(matches!(
            mp_clock("stm32mp257fak3", "HPDMA2_Channel7"),
            ClockGate::Rcc { register, shared: true, .. } if register == "HPDMA2CFGR"
        ));
        // The CM0+ reaches no RCC, so it opens no gate itself.
        let cm0p = load("stm32mp257fak3", "cm0p").unwrap();
        assert_eq!(cm0p.peripheral("LPUART1").unwrap().clock, None);

        // i.MX 93: MCUX `kCLOCK_Lpuart1 = 52`; both MU B windows share one gate.
        let imx93 = load("mimx93", "cm33").unwrap();
        assert_eq!(
            imx93.peripheral("LPUART1").unwrap().clock,
            Some(ClockGate::Lpcg {
                index: 52,
                offset: 0x8d00,
                shared: false,
            })
        );
        assert_eq!(
            imx93.peripheral("MU1_MUB").unwrap().clock,
            imx93.peripheral("MU2_MUB").unwrap().clock
        );
        assert!(
            imx93
                .peripheral("MU1_MUB")
                .unwrap()
                .clock
                .as_ref()
                .unwrap()
                .shared()
        );

        // i.MX 95: imx-sm `DEV_SM_CLK_LPUART1` = 52; GPIO runs from a bus root.
        let imx95 = load("mimx9596avzxn", "cm7").unwrap();
        assert_eq!(
            imx95.peripheral("LPUART1").unwrap().clock,
            Some(ClockGate::Scmi {
                id: 52,
                root: "LPUART1".into(),
                shared: false,
            })
        );
        assert_eq!(imx95.peripheral("GPIO2").unwrap().clock, None);
    }

    #[test]
    fn clock_annotations_cover_mp2_dies_and_imx9_time_root() {
        for (chip, index) in [
            ("stm32mp215fan3", 13),
            ("stm32mp235fai3", 12),
            ("stm32mp257fak3", 12),
        ] {
            let map = load(chip, "cm33").unwrap();
            let root = map.peripheral("I2C1").unwrap().clock_root.as_ref().unwrap();
            assert_eq!(root.name, format!("ck_flexgen_{index}"));
            assert_eq!(root.index, Some(index));
        }
        for chip in ["mimx9596xvt", "mimx95294avzxn", "mimx9375"] {
            let map = load(chip, "cm7").unwrap();
            assert_eq!(
                map.peripheral("LPIT1").unwrap().clock,
                Some(ClockGate::Scmi {
                    id: 43,
                    root: "BUSAON".into(),
                    shared: true,
                })
            );
        }
    }

    #[test]
    fn the_imx95_m7_records_its_own_root_for_systick() {
        // imx-sm `CLOCK_ROOT_M7` (54) + `CLOCK_NUM_SRC` (41), on all three dies.
        for chip in ["mimx9596xvt", "mimx95294avzxn", "mimx9375"] {
            let map = load(chip, "cm7").unwrap();
            assert_eq!(
                map.core_clock(),
                Some(&CoreClock::Scmi {
                    id: 95,
                    root: "M7".into(),
                })
            );
        }
        assert_eq!(load("mimx9352", "cm33").unwrap().core_clock(), None);
        assert_eq!(load("stm32mp257fak3", "cm33").unwrap().core_clock(), None);
    }

    fn mp_clock(chip: &str, name: &str) -> ClockGate {
        load(chip, "cm33")
            .unwrap()
            .peripheral(name)
            .unwrap()
            .clock
            .clone()
            .unwrap()
    }

    #[test]
    fn rejects_unknown_core() {
        assert!(matches!(
            load("stm32mp257fak3", "cm4"),
            Err(DataError::ChipMapUnavailable { .. })
        ));
    }

    /// The STM32MP2 CM0+ must never claim PAC interrupt coverage. The PAC ships
    /// the CM33 table for both, and the two cores number the same line names
    /// differently — so code generation naming `Interrupt::<NAME>` on the CM0+
    /// would install a vector in the CM33's slot while enabling the CM0+ line,
    /// and the interrupt would be enabled but never delivered.
    #[test]
    fn cm0p_does_not_claim_pac_interrupts() {
        let cm0p = load("stm32mp257fak3", "cm0p").expect("stm32mp25 cm0p map should resolve");
        let cm33 = load("stm32mp257fak3", "cm33").expect("stm32mp25 cm33 map should resolve");

        assert!(!cm0p.has_pac_interrupts());
        assert!(cm33.has_pac_interrupts());

        // The divergence this guards against, spelled out: same name, different
        // line. If these ever agree the flag is still correct, but the reason
        // recorded here would no longer be the reason.
        let a = cm0p.irq("IPCC2_RX").expect("cm0p declares IPCC2_RX");
        let b = cm33.irq("IPCC2_RX").expect("cm33 declares IPCC2_RX");
        assert_ne!(a.number, b.number);
    }

    /// `stm32mp23x` and `stm32mp25x` both select the PAC's `stm32mp257`
    /// interrupt table, so both dumps claim coverage. That is only sound while
    /// they agree on every line name they share — one `Interrupt` enum cannot be
    /// right for both otherwise.
    #[test]
    fn dumps_sharing_a_pac_table_agree_on_interrupt_numbers() {
        let mp25 = load("stm32mp257fak3", "cm33").expect("stm32mp25 cm33 map should resolve");
        let mp23 = load("stm32mp235fak3", "cm33").expect("stm32mp23 cm33 map should resolve");
        assert!(mp25.has_pac_interrupts() && mp23.has_pac_interrupts());

        let mut shared = 0usize;
        for (name, entry) in &mp23.irqs {
            if let Some(other) = mp25.irqs.get(name) {
                assert_eq!(
                    entry.number, other.number,
                    "{} is {} on stm32mp23 but {} on stm32mp25, yet both use the PAC's \
                     stm32mp257 interrupt table",
                    entry.name, entry.number, other.number,
                );
                shared += 1;
            }
        }
        assert!(shared > 100, "expected substantial overlap, saw {shared}");
    }
}
