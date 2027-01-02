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

//! Clock ownership and rate contracts, before family-specific clock programming.

use std::collections::BTreeMap;

use crate::dts::{Cell, Node, PropValue};
use consortium_data::config::{
    ClockNode, ClockOptions, Config, LintLevel, OscillatorMode, VisibleCore,
};
use consortium_data::{
    chipmap::{ClockGate, ClockRoot},
    clock::{STM32_FLEXGEN_SOURCES, stm32_divider, stm32_timer_group, stm32_timer_group_mul},
    oscillator::{self, Kind},
};

use crate::{
    CfgError,
    diag::Level,
    ir::{
        Access, ClockBoardOrigin, ClockExpectation, ClockInfo, ClockRequest, ClockSetting,
        Function, Grant, IrBuilder, Origin, Owner, PlatformUser, Rate, Reason, ResourceId,
        ResourceInfo, ResourceKey,
    },
    source::ManifestPath,
    target::{Family, Target},
};

use super::{Report, declared, path};

mod accuracy;
mod board;
mod oscillators;

type Notice = (CfgError, ManifestPath, Level);

pub(crate) fn resolve(
    config: &Config,
    ir: &mut IrBuilder,
    report: &mut Report<'_>,
) -> Result<Vec<Notice>, CfgError> {
    let target = ir.0.target.clone();
    let mut catalog = Catalog::new(&target);
    let mut notices = Vec::new();
    import_board(&target, ir, &mut catalog);
    oscillators::initialize(ir, oscillator::for_die(&target.database.name), report)?;

    let mut functions = std::mem::take(&mut ir.0.functions);
    for function in &mut functions {
        match function {
            Function::Driver(driver) => {
                let peripheral = &config.peripheral[&driver.name];
                let options = peripheral.clock.as_ref().map(|clock| clock.options());
                let at = path("peripheral").key(&driver.name).key("clock");
                let device = catalog.peripheral(&driver.name, peripheral.owner);
                if peripheral.owner != VisibleCore::Ap
                    && let Some(options) = &options
                    && (options.rate.is_some() || options.source.is_some())
                {
                    let at = if options.source.is_some() {
                        at.key("source")
                    } else {
                        // Integer shorthand points at the clock key itself.
                        match peripheral.clock {
                            Some(consortium_data::config::PeripheralClock::Options(_)) => {
                                at.key("rate")
                            }
                            _ => at,
                        }
                    };
                    report(
                        CfgError::BoardClockClaim(
                            "a controller-core peripheral cannot request a clock rate or source; use expect to check the board rate".into(),
                        ),
                        at,
                        None,
                    )?;
                    continue;
                }
                if device.gate.is_none() && options.is_none() {
                    continue;
                }
                let owner = Owner::Core(peripheral.owner);
                let origin = Origin {
                    path: path("peripheral").key(&driver.name),
                    reason: Reason::Implied {
                        by: ir.0[driver.instance].key.clone(),
                    },
                };
                let gate = claim_gate(ir, &device, owner, origin, report)?;
                driver.clock = Some(gate);
                if let Some(options) = options {
                    apply_options(
                        ir,
                        &catalog,
                        &device,
                        gate,
                        owner,
                        options,
                        at,
                        config.lints.unchecked_clock,
                        report,
                        &mut notices,
                    )?;
                }
            }
            Function::TimeDriver { core, timer, clock } => {
                // SysTick is in the core and has no gate.
                let Some(timer) = timer else {
                    continue;
                };
                // The peripheral verifier reports a declaration of the reserved
                // time driver timer, with both origins.
                if ir.0[*timer].grants.len() > 1 {
                    continue;
                }
                let ResourceKey::Peripheral(timer_name) = &ir.0[*timer].key else {
                    continue;
                };
                let device = catalog.peripheral(timer_name, *core);
                if device.gate.is_some() {
                    *clock = Some(claim_gate(
                        ir,
                        &device,
                        Owner::Platform(PlatformUser::TimeDriver),
                        Origin {
                            path: path("profile").key("time_driver"),
                            reason: Reason::Generated {
                                by: PlatformUser::TimeDriver,
                            },
                        },
                        report,
                    )?);
                }
            }
            _ => {}
        }
    }
    ir.0.functions = functions;

    let mut declared_nodes = BTreeMap::new();
    for (name, declaration) in &config.clock {
        let at = path("clock").key(name);
        let Some(name) = catalog.declaration_name(name) else {
            report(CfgError::UnknownClock(name.clone()), at, None)?;
            continue;
        };
        if let Some(first) = declared_nodes.insert(name.clone(), at.clone()) {
            report(
                CfgError::ClockConflict(format!("clock '{name}' is declared more than once")),
                at,
                Some(first),
            )?;
            continue;
        }
        if declaration.owner.is_some() {
            report(
                CfgError::BoardClockClaim("board clock declarations cannot have an owner".into()),
                at.key("owner"),
                None,
            )?;
            continue;
        }
        let node = intern(ir, &name, catalog.scmi.get(&name).cloned());
        if info(ir, node).parent.is_none()
            && let Some(parent) = catalog.gate_parents.get(&name)
        {
            let parent = intern(ir, parent, None);
            let clock = info(ir, node);
            clock.parent = Some(parent);
            clock.setting = ClockSetting::Gate;
        }
        let oscillator = oscillator::for_die(&target.database.name)
            .iter()
            .find(|osc| osc.name == name);
        let has_settings = declaration.rate.is_some()
            || declaration.mode.is_some()
            || declaration.freqsel.is_some()
            || declaration.source.is_some()
            || board::has_dividers(declaration)
            || has_pll_options(declaration);

        if !has_settings && let Some(rate) = declaration.expect {
            expectation(
                ir,
                node,
                expected(rate, declaration.tolerance, declaration.check, &at),
                report,
            )?;
        } else if let Some(oscillator) = oscillator {
            oscillators::define(ir, node, oscillator, declaration, &at, report)?;
            info(ir, node).declaration = Some(at);
            info(ir, node).check = declaration.check.unwrap_or(true);
        } else {
            board::define(ir, &catalog, node, &name, declaration, &at, report)?;
        }
    }

    if target.family == Family::Stm32mp2 {
        board::connect_dividers(ir);
        board::check_readable(ir, report)?;
    } else if target.family == Family::Imx93
        && let Some(core) = config
            .endpoints
            .keys()
            .map(|party| party.core())
            .find(|core| matches!(core, VisibleCore::Mcore(_)))
    {
        board::check_ccm_expectations(ir, core, report)?;
    } else if target.family == Family::Imx95
        && config
            .endpoints
            .keys()
            .any(|party| matches!(party.core(), VisibleCore::Mcore(_)))
    {
        // Only a controller core reads rates; without one an `expect` states
        // accuracy and nothing checks it.
        board::check_scmi_expectations(ir, report)?;
    }
    accuracy::evaluate(ir, config.lints.imprecise_clock, report, &mut notices)?;
    if target.family == Family::Stm32mp2 {
        board::report_unknown(ir, &mut notices);
    }
    Ok(notices)
}

#[derive(Clone)]
struct PeripheralClock {
    name: String,
    gate: Option<ClockGate>,
    root: Option<ClockRoot>,
}

struct Catalog<'a> {
    target: &'a Target,
    names: BTreeMap<String, String>,
    roots: BTreeMap<String, ClockRoot>,
    gate_parents: BTreeMap<String, String>,
    /// i.MX 95/952 System Manager gates by node name, so a declared node keeps
    /// its clock id even when no peripheral claims it (SUP-C3.3).
    scmi: BTreeMap<String, ClockGate>,
}

impl<'a> Catalog<'a> {
    fn new(target: &'a Target) -> Self {
        let mut catalog = Self {
            target,
            names: BTreeMap::new(),
            roots: BTreeMap::new(),
            gate_parents: BTreeMap::new(),
            scmi: BTreeMap::new(),
        };
        for core in target
            .database
            .cp
            .iter()
            .filter_map(|core| core.name.parse().ok())
        {
            let Some(map) = target.chipmap(core).ok().flatten() else {
                continue;
            };
            for name in map.clock_nodes() {
                catalog.insert(name);
            }
            for peripheral in map.peripheral_entries() {
                if let Some(gate) = &peripheral.clock {
                    let name = gate_name(&peripheral.name, Some(gate), target.family);
                    catalog.insert(&name);
                    if let ClockGate::Scmi { id, .. } = gate {
                        catalog
                            .names
                            .insert(normalize(&format!("scmi_{id}")), name.clone());
                        catalog
                            .scmi
                            .entry(name.clone())
                            .or_insert_with(|| gate.clone());
                    }
                    catalog
                        .names
                        .entry(normalize(&peripheral.name))
                        .or_insert(name);
                }
                if let Some(root) = &peripheral.clock_root {
                    catalog.insert(&root.name);
                    if peripheral.clock.is_some() {
                        let gate =
                            gate_name(&peripheral.name, peripheral.clock.as_ref(), target.family);
                        if gate != root.name {
                            catalog.gate_parents.insert(gate, root.name.clone());
                        }
                    }
                    catalog.roots.insert(root.name.clone(), root.clone());
                    for name in &root.sources {
                        catalog.insert(name);
                    }
                }
            }
        }
        if target.family == Family::Stm32mp2 {
            for channel in 0..64 {
                catalog.insert(&format!("ck_flexgen_{channel:02}"));
            }
            for (alias, name) in [
                ("lsmcu", "icn_ls_mcu"),
                ("ck_icn_ls_mcu", "icn_ls_mcu"),
                ("timg1_ck", "timg1"),
                ("timg2_ck", "timg2"),
            ] {
                catalog.names.insert(normalize(alias), name.to_owned());
            }
            for bus in 1..=4 {
                let name = format!("icn_apb{bus}");
                for alias in [format!("apb{bus}"), format!("ck_{name}")] {
                    catalog.names.insert(normalize(&alias), name.clone());
                }
            }
            for name in [
                "icn_ls_mcu",
                "icn_apb1",
                "icn_apb2",
                "icn_apb3",
                "icn_apb4",
                "timg1",
                "timg2",
                "audio",
                "spdif",
            ] {
                catalog.insert(name);
            }
        }
        for oscillator in oscillator::for_die(&target.database.name) {
            catalog.insert(oscillator.name);
            catalog.names.insert(
                normalize(&format!("clk_{}", oscillator.name)),
                oscillator.name.into(),
            );
        }
        catalog
    }

    fn insert(&mut self, name: &str) {
        self.names
            .insert(normalize(name), name.to_ascii_lowercase());
    }

    fn name(&self, name: &str) -> Option<String> {
        self.names.get(&normalize(name)).cloned()
    }

    fn declaration_name(&self, name: &str) -> Option<String> {
        if self.target.family == Family::Imx93 {
            let root = format!("{}_root", name.to_ascii_lowercase());
            if self.roots.contains_key(&root) {
                return Some(root);
            }
        }
        self.name(name)
    }

    fn peripheral(&self, name: &str, core: VisibleCore) -> PeripheralClock {
        let own = self
            .target
            .chipmap(core)
            .ok()
            .flatten()
            .and_then(|map| map.peripheral(name));
        // An AP-owned peripheral can share topology with a controller's
        // instance, though the controller gate is not the AP's gate handle.
        let entry = own.or_else(|| {
            (core == VisibleCore::Ap)
                .then(|| {
                    self.target.database.cp.iter().find_map(|core| {
                        self.target
                            .chipmap(core.name.parse().ok()?)
                            .ok()
                            .flatten()?
                            .peripheral(name)
                    })
                })
                .flatten()
        });
        let gate = entry.and_then(|entry| entry.clock.clone());
        PeripheralClock {
            name: gate_name(name, gate.as_ref(), self.target.family),
            gate,
            root: entry.and_then(|entry| entry.clock_root.clone()),
        }
    }
}

fn normalize(name: &str) -> String {
    let key = name.to_ascii_lowercase().replace(['_', '-'], "");
    key.replace("syspll1pfd", "syspllpfd")
}

fn gate_name(peripheral: &str, gate: Option<&ClockGate>, family: Family) -> String {
    match gate {
        Some(ClockGate::Rcc { register, .. }) => {
            format!(
                "ck_ker_{}",
                register.trim_end_matches("CFGR").to_ascii_lowercase()
            )
        }
        Some(ClockGate::Lpcg {
            index,
            shared: true,
            ..
        }) => format!("lpcg_{index}"),
        Some(ClockGate::Scmi { root, .. }) => root.to_ascii_lowercase(),
        _ if family == Family::Stm32mp2 => format!("ck_ker_{}", peripheral.to_ascii_lowercase()),
        _ => format!("{}_gate", peripheral.to_ascii_lowercase()),
    }
}

fn intern(ir: &mut IrBuilder, name: &str, gate: Option<ClockGate>) -> ResourceId {
    let id = ir.intern(
        ResourceKey::Clock(name.into()),
        ResourceInfo::Clock(Box::default()),
    );
    let info = info(ir, id);
    if info.gate.is_none() {
        info.gate = gate;
    }
    id
}

fn info(ir: &mut IrBuilder, node: ResourceId) -> &mut ClockInfo {
    let ResourceInfo::Clock(info) = &mut ir.0.resources[node.0].info else {
        unreachable!()
    };
    info
}

fn claim_gate(
    ir: &mut IrBuilder,
    device: &PeripheralClock,
    owner: Owner,
    origin: Origin,
    report: &mut Report<'_>,
) -> Result<ResourceId, CfgError> {
    let id = intern(ir, &device.name, device.gate.clone());
    if let Some(first) = ir.0[id].grants.iter().find(|grant| {
        grant.owner != owner
            && (grant.owner == Owner::Bsp || !device.gate.as_ref().is_some_and(ClockGate::shared))
    }) {
        report(
            CfgError::ClockConflict(format!(
                "clock gate '{}' is already owned by {:?}",
                device.name, first.owner
            )),
            origin.path.clone(),
            (first.owner != Owner::Bsp).then(|| first.origin.path.clone()),
        )?;
    }
    let parent = device
        .root
        .as_ref()
        .filter(|root| root.name != device.name)
        .map(|root| intern(ir, &root.name, None));
    if parent.is_some() {
        let clock = info(ir, id);
        clock.parent = parent;
        clock.setting = ClockSetting::Gate;
    }
    ir.claim(
        ResourceKey::Clock(device.name.clone()),
        ResourceInfo::Unknown,
        Grant {
            owner,
            access: Access::Rw,
            origin,
        },
    );
    Ok(id)
}

#[allow(clippy::too_many_arguments)]
fn apply_options(
    ir: &mut IrBuilder,
    catalog: &Catalog<'_>,
    device: &PeripheralClock,
    gate: ResourceId,
    owner: Owner,
    options: ClockOptions,
    at: ManifestPath,
    lint: LintLevel,
    report: &mut Report<'_>,
    notices: &mut Vec<Notice>,
) -> Result<(), CfgError> {
    let rate_at = at.clone().key("rate");
    if options.rate.is_some() == options.expect.is_some() {
        report(
            CfgError::ClockOption("clock requires exactly one of rate or expect".into()),
            at,
            None,
        )?;
        return Ok(());
    }
    if let Some(rate) = options.expect {
        if options.source.is_some() {
            report(
                CfgError::ClockOption("source requires a rate request".into()),
                at.clone().key("source"),
                None,
            )?;
        }
        // Some i.MX driver instances have no clock record in the chip map.
        // Firmware still needs the board's nominal rate for its divisors.
        let nominal_only = options.check == Some(false)
            && matches!(owner, Owner::Core(VisibleCore::Mcore(_)))
            && catalog.target.family != Family::Stm32mp2;
        let ccm_readable = catalog.target.family != Family::Imx93
            || !matches!(owner, Owner::Core(VisibleCore::Mcore(_)))
            || device
                .root
                .as_ref()
                .is_some_and(crate::analysis::clocks::ccm_readable);
        if !nominal_only && (device.gate.is_none() || !ccm_readable) {
            report(
                CfgError::UnreadableClock(format!("the owner cannot read clock '{}'", device.name)),
                at.key("expect"),
                None,
            )?;
        } else {
            expectation(
                ir,
                gate,
                expected(rate, options.tolerance, options.check, &at),
                report,
            )?;
        }
        return Ok(());
    }
    let rate = options.rate.expect("validated clock shape");
    if rate == 0 || options.tolerance.is_some() {
        let (message, field) = if rate == 0 {
            ("clock rate must be positive", "rate")
        } else {
            ("tolerance applies only to expect", "tolerance")
        };
        report(
            CfgError::ClockOption(message.into()),
            at.clone().key(field),
            None,
        )?;
        return Ok(());
    }
    let source = if let Some(source) = options.source {
        let source_at = at.clone().key("source");
        let Some(name) = catalog.name(&source) else {
            report(CfgError::UnknownClock(source), source_at, None)?;
            return Ok(());
        };
        if device.root.as_ref().is_some_and(|root| {
            !root.sources.is_empty()
                && !root
                    .sources
                    .iter()
                    .any(|candidate| normalize(candidate) == normalize(&name))
        }) {
            report(
                CfgError::ClockOption(format!(
                    "'{source}' is not a source of '{}'",
                    device.root.as_ref().unwrap().name
                )),
                source_at,
                None,
            )?;
            return Ok(());
        }
        Some(intern(ir, &name, None))
    } else {
        None
    };
    let chosen =
        ir.0.clock(gate)
            .and_then(|clock| clock.parent)
            .unwrap_or(gate);
    if source == Some(gate) || source == Some(chosen) {
        report(
            CfgError::ClockOption("a clock cannot select itself as a source".into()),
            at.key("source"),
            None,
        )?;
        return Ok(());
    }
    let check = options.check.unwrap_or(true);
    let request = ClockRequest {
        rate,
        source,
        check,
        origin: rate_at.clone(),
    };
    if let Rate::Board(board) = info(ir, chosen).rate {
        if board != rate {
            report(
                CfgError::ClockConflict(format!(
                    "requested {rate} Hz conflicts with the fixed board rate of {board} Hz"
                )),
                rate_at,
                None,
            )?;
        }
        info(ir, gate).rate = Rate::Board(board);
        info(ir, chosen).requests.push(request);
        return Ok(());
    }
    if let Some(first) = info(ir, chosen)
        .requests
        .iter()
        .find(|first| {
            first.rate != rate || matches!((first.source, source), (Some(a), Some(b)) if a != b)
        })
        .cloned()
    {
        report(
            CfgError::ClockConflict(format!(
                "{} has incompatible requests ({} Hz and {rate} Hz, including source constraints)",
                ir.0[chosen].key, first.rate,
            )),
            rate_at.clone(),
            Some(first.origin.clone()),
        )?;
        return Ok(());
    }
    let root = info(ir, chosen);
    root.requests.push(request);
    root.rate = Rate::Stated(rate);
    if source.is_some() {
        root.parent = source;
    }
    let key = ir.0[chosen].key.clone();
    ir.claim(key, ResourceInfo::Unknown, declared(owner, rate_at.clone()));
    if chosen != gate {
        info(ir, gate).rate = Rate::Stated(rate);
    }
    if check && device.gate.is_none() {
        let diagnostic =
            CfgError::UncheckedClock(format!("the owner cannot check clock '{}'", device.name));
        match lint {
            LintLevel::Allow => {}
            LintLevel::Warn => notices.push((diagnostic, rate_at, Level::Warning)),
            LintLevel::Deny => report(diagnostic, rate_at, None)?,
        }
    }
    Ok(())
}

fn expected(
    rate: u32,
    tolerance: Option<u32>,
    check: Option<bool>,
    at: &ManifestPath,
) -> ClockExpectation {
    let tolerance = tolerance.unwrap_or(0);
    ClockExpectation {
        rate,
        min: rate.saturating_sub(tolerance),
        max: rate.saturating_add(tolerance),
        check: check.unwrap_or(true),
        origin: at.clone().key("expect"),
    }
}

fn expectation(
    ir: &mut IrBuilder,
    node: ResourceId,
    expectation: ClockExpectation,
    report: &mut Report<'_>,
) -> Result<(), CfgError> {
    if expectation.rate == 0 {
        return report(
            CfgError::ClockOption("expected clock rate must be positive".into()),
            expectation.origin,
            None,
        );
    }
    info(ir, node).expectations.push(expectation);
    Ok(())
}

fn has_pll_options(declaration: &ClockNode) -> bool {
    declaration.frefdiv.is_some()
        || declaration.fbdiv.is_some()
        || declaration.frac.is_some()
        || declaration.postdiv1.is_some()
        || declaration.postdiv2.is_some()
        || declaration.mfi.is_some()
        || declaration.mfn.is_some()
        || declaration.mfd.is_some()
        || declaration.rdiv.is_some()
        || declaration.odiv.is_some()
}

fn declare_pll(
    ir: &mut IrBuilder,
    catalog: &Catalog<'_>,
    id: ResourceId,
    name: &str,
    declaration: &ClockNode,
    at: &ManifestPath,
    report: &mut Report<'_>,
) -> Result<(), CfgError> {
    if declaration.tolerance.is_some() {
        return report(
            CfgError::ClockOption("tolerance applies only to expect".into()),
            at.clone().key("tolerance"),
            None,
        );
    }
    let Some(source) = &declaration.source else {
        return report(
            CfgError::ClockPll("a PLL declaration needs a source and explicit parameters".into()),
            at.clone(),
            None,
        );
    };
    let Some(source) = catalog.name(source) else {
        return report(
            CfgError::UnknownClock(source.clone()),
            at.clone().key("source"),
            None,
        );
    };
    let stm = declaration
        .frefdiv
        .zip(declaration.fbdiv)
        .zip(declaration.postdiv1.zip(declaration.postdiv2));
    let imx = declaration.mfi.zip(declaration.rdiv).zip(declaration.odiv);
    let setting = match (catalog.target.family, stm, imx) {
        // Widths come from STM32 RCC PLLxCFGR2/3/6/7 and i.MX 93 PLL DIV,
        // NUMERATOR and DENOMINATOR. Electrical limits are checked after resolving rates.
        // FBDIV is 16..=640 in integer mode and 20..=320 in fractional mode
        // (RM0457 Rev. 5, 21.8.102).
        (Family::Stm32mp2, Some(((frefdiv, fbdiv), (postdiv1, postdiv2))), None)
            if matches!(
                name,
                "pll2" | "pll3" | "pll4" | "pll5" | "pll6" | "pll7" | "pll8"
            ) && matches!(source.as_str(), "hse" | "hsi" | "msi")
                && (1..=63).contains(&frefdiv)
                && if declaration.frac.unwrap_or(0) == 0 {
                    (16..=640).contains(&fbdiv)
                } else {
                    (20..=320).contains(&fbdiv)
                }
                && (1..=7).contains(&postdiv1)
                && (1..=7).contains(&postdiv2)
                && declaration.frac.unwrap_or(0) <= 0xff_ffff
                && [
                    declaration.mfi.is_some(),
                    declaration.mfn.is_some(),
                    declaration.mfd.is_some(),
                    declaration.rdiv.is_some(),
                    declaration.odiv.is_some(),
                ]
                .iter()
                .all(|present| !present) =>
        {
            ClockSetting::Stm32Pll {
                frefdiv,
                fbdiv,
                frac: declaration.frac.unwrap_or(0),
                postdiv1,
                postdiv2,
            }
        }
        (Family::Imx93, None, Some(((mfi, rdiv), odiv)))
            if matches!(name, "arm_pll" | "sys_pll" | "audio_pll" | "video_pll")
                && source == "osc_24m"
                && (1..=511).contains(&mfi)
                && rdiv <= 7
                && declaration.mfd.unwrap_or(1) != 0
                && declaration.mfd.unwrap_or(1) < (1 << 30)
                && (-(1 << 29)..(1 << 29)).contains(&declaration.mfn.unwrap_or(0))
                && [
                    declaration.frefdiv.is_some(),
                    declaration.fbdiv.is_some(),
                    declaration.frac.is_some(),
                    declaration.postdiv1.is_some(),
                    declaration.postdiv2.is_some(),
                ]
                .iter()
                .all(|present| !present) =>
        {
            ClockSetting::ImxPll {
                mfi,
                mfn: declaration.mfn.unwrap_or(0),
                mfd: declaration.mfd.unwrap_or(1),
                rdiv,
                odiv,
            }
        }
        _ => {
            return report(
                CfgError::ClockPll(format!(
                    "invalid PLL source or parameters for '{name}' on this chip"
                )),
                at.clone(),
                None,
            );
        }
    };
    let source = intern(ir, &source, None);
    let clock = info(ir, id);
    clock.setting = setting;
    clock.parent = Some(source);
    Ok(())
}

fn import_board(target: &Target, ir: &mut IrBuilder, catalog: &mut Catalog<'_>) {
    let Some(base) = &target.base else { return };
    fn visit(
        node: &Node,
        base: &crate::emit::linux::BaseTree,
        ir: &mut IrBuilder,
        catalog: &mut Catalog<'_>,
    ) {
        if node.compatible().contains(&"fixed-clock")
            && let Some(PropValue::Cells(cells)) = node
                .get_property("clock-frequency")
                .and_then(|prop| prop.value.as_ref())
            && let [Cell::Number(hz)] = cells.as_slice()
            && let Ok(hz) = u32::try_from(*hz)
            && hz != 0
        {
            let output = match node
                .get_property("clock-output-names")
                .and_then(|prop| prop.value.as_ref())
            {
                Some(PropValue::Strings(names)) => names.first(),
                _ => None,
            };
            if let Some(name) = output.or_else(|| node.labels.first()) {
                let name = catalog
                    .name(name)
                    .or_else(|| node.labels.iter().find_map(|label| catalog.name(label)))
                    .unwrap_or_else(|| name.to_ascii_lowercase());
                catalog.insert(&name);
                let id = intern(ir, &name, None);
                if !matches!(info(ir, id).rate, Rate::Board(_)) {
                    let (file, line) =
                        base.definition_location(node.labels.first().map(String::as_str));
                    let clock = info(ir, id);
                    clock.rate = Rate::Board(hz);
                    clock.board_origin = Some(ClockBoardOrigin {
                        file: file.clone(),
                        line,
                    });
                    if let Some(osc) = oscillator::for_die(&catalog.target.database.name)
                        .iter()
                        .find(|osc| osc.name == name)
                    {
                        if let Kind::External { modes, .. } = osc.kind {
                            clock.setting = ClockSetting::Oscillator(
                                if node.get_property("st,digbypass").is_some() {
                                    Some(OscillatorMode::DigitalBypass)
                                } else if node.get_property("st,bypass").is_some() {
                                    Some(OscillatorMode::Bypass)
                                } else {
                                    modes.first().copied()
                                },
                            );
                        }
                    } else {
                        ir.claim(
                            ResourceKey::Clock(name),
                            ResourceInfo::Unknown,
                            Grant {
                                owner: Owner::Bsp,
                                access: Access::Ro,
                                origin: Origin {
                                    path: path("dts").key("base"),
                                    reason: Reason::Imported {
                                        file,
                                        line,
                                        node: node.name.clone(),
                                    },
                                },
                            },
                        );
                    }
                }
            }
        }
        for child in &node.children {
            visit(child, base, ir, catalog);
        }
    }
    visit(base.resolved().root(), base, ir, catalog);
}
