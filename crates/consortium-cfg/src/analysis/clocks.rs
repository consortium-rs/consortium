// SPDX-License-Identifier: Apache-2.0

use std::collections::{BTreeMap, BTreeSet, HashMap};

use consortium_data::chipmap::{ClockGate, ClockRoot, CoreClock};
use consortium_data::config::VisibleCore;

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
            let (used, other_core) = clock_usage(ir, core, false);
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

pub(crate) type CcmChecks = BTreeSet<(String, CcmNode, u32, u32)>;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum CcmNode {
    Root(u16),
    Source(&'static str),
}

fn ccm_source(name: &str) -> Option<CcmNode> {
    // Sources supported by consortium_hal_imx9::clock::source_frequency.
    [
        "osc_24m",
        "sys_pll",
        "sys_pll_pfd0",
        "sys_pll_pfd0_div2",
        "sys_pll_pfd1",
        "sys_pll_pfd1_div2",
        "sys_pll_pfd2",
        "sys_pll_pfd2_div2",
        "audio_pll",
        "video_pll",
    ]
    .into_iter()
    .find(|source| *source == name)
    .map(CcmNode::Source)
}

// The HAL's generated CCM table contains the indexed four-input roots.
pub(crate) fn ccm_readable(root: &ClockRoot) -> bool {
    root.index.is_some() && root.sources.len() == 4
}

pub(crate) fn ccm_roots(ir: &SystemIr, core: VisibleCore) -> BTreeMap<&str, u16> {
    let Some(map) = ir.target().chipmap(core).ok().flatten() else {
        return BTreeMap::new();
    };
    map.peripheral_entries()
        .filter_map(|entry| {
            let root = entry.clock_root.as_ref()?;
            ccm_readable(root).then_some((root.name.as_str(), root.index?))
        })
        .collect()
}

pub(crate) fn ccm_node(
    ir: &SystemIr,
    roots: &BTreeMap<&str, u16>,
    id: ResourceId,
) -> Option<CcmNode> {
    let read = |id: ResourceId| {
        let ResourceKey::Clock(name) = &ir[id].key else {
            return None;
        };
        roots
            .get(name.as_str())
            .copied()
            .map(CcmNode::Root)
            .or_else(|| ccm_source(name))
    };
    read(id).or_else(|| {
        let clock = ir.clock(id)?;
        if matches!(clock.setting, ClockSetting::Gate) {
            clock.parent.and_then(read)
        } else {
            None
        }
    })
}

pub(crate) fn imx93(ir: &SystemIr) -> CcmChecks {
    let mut checks = CcmChecks::new();
    if ir.target().family != Family::Imx93 {
        return checks;
    }
    let core = "cm33".parse().expect("CM33 core");
    let roots = ccm_roots(ir, core);
    let (used, other_core) = clock_usage(ir, core, true);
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
        let Some(node) = ccm_node(ir, &roots, id) else {
            continue;
        };
        if automatic_check(clock, selected)
            && let Some(hz) = clock.rate.hertz()
        {
            checks.insert((name.clone(), node, hz, hz));
        }
        for expectation in clock
            .expectations
            .iter()
            .filter(|expectation| expectation.check)
        {
            checks.insert((name.clone(), node, expectation.min, expectation.max));
        }
    }
    checks
}

/// The clocks an i.MX 95/952 controller core reads over SCMI in `init()`
/// (SUP-C3.3): each by System Manager clock id, with the manifest's checks.
#[derive(Debug, Default)]
pub(crate) struct ScmiClocks {
    /// Clock id to IR node name, for every clock the snapshot reads.
    pub(crate) reads: BTreeMap<u32, String>,
    /// `(node, clock id, min, max)` for every checked rate.
    pub(crate) checks: BTreeSet<(String, u32, u32, u32)>,
}

/// The System Manager clock id behind clock node `id`: its own, or a gate's
/// parent's.
pub(crate) fn scmi_id(ir: &SystemIr, id: ResourceId) -> Option<u32> {
    let own = |id: ResourceId| match &ir.clock(id)?.gate {
        Some(ClockGate::Scmi { id, .. }) => Some(*id),
        _ => None,
    };
    own(id).or_else(|| {
        let clock = ir.clock(id)?;
        if matches!(clock.setting, ClockSetting::Gate) {
            clock.parent.and_then(own)
        } else {
            None
        }
    })
}

/// Every System Manager clock `core` uses or the manifest expects a rate of.
///
/// A used clock is read even with nothing to check against, because
/// `frequency()` and the time driver take their rate from the snapshot. A rate
/// is checked when it is stated or expected, as on i.MX 93.
pub(crate) fn imx95(ir: &SystemIr, core: VisibleCore) -> ScmiClocks {
    let mut clocks = ScmiClocks::default();
    if ir.target().family != Family::Imx95 {
        return clocks;
    }
    let (used, other_core) = clock_usage(ir, core, false);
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
        let Some(scmi) = scmi_id(ir, id) else {
            continue;
        };
        clocks.reads.entry(scmi).or_insert_with(|| name.clone());
        if automatic_check(clock, selected)
            && let Some(hz) = clock.rate.hertz()
        {
            clocks.checks.insert((name.clone(), scmi, hz, hz));
        }
        for expectation in clock
            .expectations
            .iter()
            .filter(|expectation| expectation.check)
        {
            clocks
                .checks
                .insert((name.clone(), scmi, expectation.min, expectation.max));
        }
    }
    // SysTick counts the core's own root, which no clock node stands for
    // (SUP-D5.1): read it so `systick::core_frequency()` finds it.
    let systick = ir.functions().iter().any(|function| {
        matches!(
            function,
            Function::TimeDriver { core: owner, timer: None, .. } if *owner == core
        )
    });
    if systick
        && let Ok(Some(map)) = ir.target().chipmap(core)
        && let Some(CoreClock::Scmi { id, root }) = map.core_clock()
    {
        clocks
            .reads
            .entry(*id)
            .or_insert_with(|| root.to_ascii_lowercase());
    }
    clocks
}

fn clock_usage(
    ir: &SystemIr,
    core: VisibleCore,
    include_other_core_parents: bool,
) -> (BTreeSet<ResourceId>, BTreeSet<ResourceId>) {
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
        let clocks = if owned { &mut used } else { &mut other_core };
        let mut next = clock;
        while let Some(id) = next
            && clocks.insert(id)
            && (owned || include_other_core_parents)
        {
            next = ir.clock(id).and_then(|clock| clock.parent);
        }
    }
    (used, other_core)
}

fn automatic_check(clock: &ClockInfo, selected: bool) -> bool {
    if clock.declaration.is_some() {
        clock.check
    } else {
        // A timer group's rate assumes `TIMGxPRE` at reset, which no
        // manifest field states, so the controller confirms it at boot.
        selected
            && (matches!(clock.rate, Rate::Board(_))
                || matches!(clock.setting, ClockSetting::TimerGroup { .. }))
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
