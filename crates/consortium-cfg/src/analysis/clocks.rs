// SPDX-License-Identifier: Apache-2.0

use std::collections::{BTreeMap, BTreeSet, HashMap};

use consortium_cfg_common::config::VisibleCore;

use crate::{
    ir::{
        ClockAccuracy, ClockInfo, ClockSetting, Function, Owner, Rate, ResourceId, ResourceKey,
        SystemIr,
    },
    target::Family,
};

#[derive(Debug, Default)]
pub(crate) struct ClockSetup {
    pub(crate) inputs: [Option<u32>; 4],
    pub(crate) rates: BTreeMap<RccNode, u32>,
    pub(crate) checks: BTreeSet<(String, RccNode, u32, u32)>,
    pub(crate) plls: Vec<(u8, RccNode, ClockSetting)>,
}

pub(crate) fn stm32(ir: &SystemIr) -> HashMap<VisibleCore, ClockSetup> {
    if ir.target().family != Family::Stm32mp2 {
        return HashMap::new();
    }
    let inputs = ["hse", "lse", "audio", "spdif"].map(|name| {
        ir.resource_id(&ResourceKey::Clock(name.into()))
            .and_then(|id| ir.clock(id)?.rate.hertz())
    });
    ir.target()
        .database
        .cp
        .iter()
        .filter_map(|core| {
            let core: VisibleCore = core.name.parse().ok()?;
            // MP25's Cortex-M0+ cannot access the RCC register block.
            ir.target()
                .chipmap(core)
                .ok()
                .flatten()?
                .peripheral("RCC")?;
            let mut setup = ClockSetup {
                inputs,
                ..ClockSetup::default()
            };
            let mut used = BTreeSet::new();
            let mut other_core = BTreeSet::new();
            for function in ir.functions() {
                let (owned, clock) = match function {
                    Function::Driver(driver) => (
                        ir[driver.instance]
                            .grants
                            .iter()
                            .any(|grant| grant.owner == Owner::Core(core)),
                        driver.clock,
                    ),
                    Function::TimeDriver {
                        core: owner, clock, ..
                    } => (*owner == core, *clock),
                    _ => continue,
                };
                if owned {
                    let mut next = clock;
                    while let Some(id) = next
                        && used.insert(id)
                    {
                        next = ir.clock(id).and_then(|clock| clock.parent);
                    }
                } else if let Some(clock) = clock {
                    other_core.insert(clock);
                }
            }
            for (index, resource) in ir.resources().iter().enumerate() {
                let ResourceKey::Clock(name) = &resource.key else {
                    continue;
                };
                let id = ResourceId(index);
                let Some(clock) = ir.clock(id) else { continue };
                let selected = used.contains(&id);
                if !selected
                    && (other_core.contains(&id)
                        || clock.declaration.is_none() && clock.expectations.is_empty())
                {
                    continue;
                }
                let Some(node) = live_node(ir, id) else {
                    continue;
                };
                if let Some(hz) = clock.rate.hertz() {
                    setup.rates.insert(node, hz);
                    if automatic_check(clock, selected) {
                        let (min, max) = match clock.accuracy {
                            ClockAccuracy::Range { min_hz, max_hz } => (min_hz, max_hz),
                            _ => (hz, hz),
                        };
                        setup.checks.insert((name.clone(), node, min, max));
                    }
                }
                if clock.check
                    && matches!(clock.setting, ClockSetting::Stm32Pll { .. })
                    && let Some(pll) = name.strip_prefix("pll").and_then(|pll| pll.parse().ok())
                    && let Some(source) = clock.parent.and_then(|parent| live_node(ir, parent))
                {
                    setup.plls.push((pll, source, clock.setting.clone()));
                }
                for expectation in &clock.expectations {
                    if expectation.check {
                        setup
                            .checks
                            .insert((name.clone(), node, expectation.min, expectation.max));
                    }
                }
            }
            Some((core, setup))
        })
        .collect()
}

fn automatic_check(clock: &ClockInfo, selected: bool) -> bool {
    if clock.declaration.is_some() {
        clock.check
    } else {
        selected && matches!(clock.rate, Rate::Board(_))
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum RccNode {
    Hse,
    Hsi,
    Msi,
    Lsi,
    Lse,
    Audio,
    Spdif,
    Pll(u8),
    Flexgen(u8),
    LsMcu,
    Apb(u8),
    TimerGroup(u8),
    Adc { second: bool },
    Dts,
    Rtc,
    RtcHse,
}

impl RccNode {
    fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "hse" => Self::Hse,
            "hsi" => Self::Hsi,
            "msi" => Self::Msi,
            "lsi" => Self::Lsi,
            "lse" => Self::Lse,
            "audio" => Self::Audio,
            "spdif" => Self::Spdif,
            "icn_ls_mcu" => Self::LsMcu,
            "timg1" => Self::TimerGroup(1),
            "timg2" => Self::TimerGroup(2),
            "ck_ker_adc1" | "ck_ker_adc12" => Self::Adc { second: false },
            "ck_ker_adc2" | "ck_ker_adc3" => Self::Adc { second: true },
            "ck_ker_dts" => Self::Dts,
            "ck_ker_rtc" => Self::Rtc,
            "ck_rtc_hse" => Self::RtcHse,
            name => {
                if let Some(channel) = name.strip_prefix("ck_flexgen_") {
                    Self::Flexgen(channel.parse::<u8>().ok().filter(|channel| *channel < 64)?)
                } else if let Some(pll) = name.strip_prefix("pll") {
                    Self::Pll(pll.parse::<u8>().ok().filter(|pll| (2..=8).contains(pll))?)
                } else {
                    let apb = name.strip_prefix("icn_apb")?;
                    Self::Apb(apb.parse::<u8>().ok().filter(|apb| (1..=4).contains(apb))?)
                }
            }
        })
    }
}

/// Resolve pass-through gate names to the RCC node that produces their rate.
pub(crate) fn live_node(ir: &SystemIr, mut id: ResourceId) -> Option<RccNode> {
    let mut visited = BTreeSet::new();
    while visited.insert(id) {
        let ResourceKey::Clock(name) = &ir[id].key else {
            return None;
        };
        if let Some(node) = RccNode::from_name(name) {
            return Some(node);
        }
        id = ir.clock(id)?.parent?;
    }
    None
}
