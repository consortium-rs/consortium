// SPDX-License-Identifier: Apache-2.0

use super::*;
use crate::ir::Resource;

pub(super) fn has_dividers(node: &ClockNode) -> bool {
    node.div.is_some() || node.prediv.is_some() || node.findiv.is_some()
}

pub(super) fn define(
    ir: &mut IrBuilder,
    catalog: &Catalog<'_>,
    id: ResourceId,
    name: &str,
    node: &ClockNode,
    at: &ManifestPath,
    report: &mut Report<'_>,
) -> Result<(), CfgError> {
    let invalid = |message: &str| CfgError::ClockOption(message.into());
    if node.mode.is_some() || node.freqsel.is_some() {
        return report(
            invalid("mode and freqsel require an oscillator"),
            at.clone(),
            None,
        );
    }
    if node.tolerance.is_some() && node.expect.is_none() {
        return report(
            invalid("tolerance applies only to expect"),
            at.clone().key("tolerance"),
            None,
        );
    }
    if node.rate.is_some() && (node.source.is_some() || has_dividers(node) || has_pll_options(node))
    {
        return report(
            invalid("a stated rate cannot be combined with clock settings"),
            at.clone(),
            None,
        );
    }
    let stm32 = catalog.target.family == Family::Stm32mp2;
    if let Some(rate) = node.rate {
        if rate == 0 {
            return report(
                invalid("clock rate must be positive"),
                at.clone().key("rate"),
                None,
            );
        }
        let clock = info(ir, id);
        if let Rate::Board(board) = clock.rate {
            if board != rate {
                let origin = clock.board_origin.as_ref().unwrap();
                return report(
                    CfgError::BoardClock {
                        message: format!(
                            "declared {name} rate {rate} Hz disagrees with the BSP rate {board} Hz"
                        ),
                        file: origin.file.clone(),
                        line: origin.line,
                    },
                    at.clone().key("rate"),
                    None,
                );
            }
        } else if matches!(clock.setting, ClockSetting::Gate) {
            return report(
                invalid("declare the rate on the gate's parent clock"),
                at.clone().key("rate"),
                None,
            );
        } else if !clock.requests.is_empty() && clock.rate != Rate::Stated(rate) {
            return report(
                CfgError::ClockConflict(format!(
                    "declared {name} rate conflicts with a peripheral request"
                )),
                at.clone().key("rate"),
                None,
            );
        } else {
            clock.rate = Rate::Stated(rate);
        }
    } else if has_pll_options(node) || name.starts_with("pll") || name.ends_with("_pll") {
        if has_dividers(node) {
            return report(
                invalid("a PLL takes explicit PLL parameters"),
                at.clone(),
                None,
            );
        }
        declare_pll(ir, catalog, id, name, node, at, report)?;
    } else {
        let source = if let Some(source) = &node.source {
            let Some(source_name) = catalog.declaration_name(source) else {
                return report(
                    CfgError::UnknownClock(source.clone()),
                    at.clone().key("source"),
                    None,
                );
            };
            Some(source_name)
        } else {
            None
        };
        let (parent, setting) = if stm32 && let Some((parent, max)) = stm32_divider(name) {
            let Some(div) = node.div.filter(|div| {
                (name == "ck_rtc_hse" || div.is_power_of_two()) && (1..=max).contains(div)
            }) else {
                return report(
                    invalid("invalid effective divider for this clock node"),
                    at.clone().key("div"),
                    None,
                );
            };
            if node.prediv.is_some()
                || node.findiv.is_some()
                || source.as_deref().is_some_and(|s| s != parent)
            {
                return report(
                    invalid("a divider takes div and has a fixed parent"),
                    at.clone(),
                    None,
                );
            }
            (parent.to_owned(), ClockSetting::Divider { div })
        } else if stm32 && name.starts_with("ck_flexgen_")
            || catalog.target.family == Family::Imx93 && name.ends_with("_root")
            // On i.MX 95/952 the System Manager's clock id is the root
            // itself, with the mux sources imx-sm's `g_clockRootMux` lists.
            || catalog.target.family == Family::Imx95 && catalog.roots.contains_key(name)
        {
            let allowed = |source: &str| {
                if stm32 {
                    STM32_FLEXGEN_SOURCES.contains(&source)
                } else {
                    catalog
                        .roots
                        .get(name)
                        .is_some_and(|root| root.sources.iter().any(|parent| parent == source))
                }
            };
            let Some(source) = source.filter(|source| allowed(source)) else {
                return report(
                    invalid("select a source supported by this clock root"),
                    at.clone().key("source"),
                    None,
                );
            };
            let div = match (stm32, node.div, node.prediv, node.findiv) {
                (true, Some(div), None, None)
                    if (1..=64).any(|findiv| {
                        [1, 2, 4, 1024]
                            .into_iter()
                            .any(|prediv| div == prediv * findiv)
                    }) =>
                {
                    div
                }
                (true, None, prediv, findiv)
                    if matches!(prediv.unwrap_or(1), 1 | 2 | 4 | 1024)
                        && (1..=64).contains(&findiv.unwrap_or(1)) =>
                {
                    u32::from(prediv.unwrap_or(1)) * u32::from(findiv.unwrap_or(1))
                }
                (false, div, None, None) if (1..=256).contains(&div.unwrap_or(1)) => {
                    div.unwrap_or(1)
                }
                _ => {
                    return report(
                        invalid("invalid root division; use div or STM32 prediv/findiv"),
                        at.clone(),
                        None,
                    );
                }
            };
            (source, ClockSetting::Root { div })
        } else if let Some(root) = catalog.roots.get(name)
            && stm32
            && !root.sources.is_empty()
        {
            let Some(source) = source.filter(|source| root.sources.contains(source)) else {
                return report(
                    invalid("select a source supported by this clock mux"),
                    at.clone().key("source"),
                    None,
                );
            };
            if has_dividers(node) {
                return report(invalid("a clock mux takes only source"), at.clone(), None);
            }
            (source, ClockSetting::Mux)
        } else {
            return report(
                invalid("no settings are available for this clock node"),
                at.clone(),
                None,
            );
        };
        let parent = intern(ir, &parent, None);
        let clock = info(ir, id);
        clock.parent = Some(parent);
        clock.setting = setting;
    }
    let clock = info(ir, id);
    clock.declaration = Some(at.clone());
    clock.check = node.check.unwrap_or(true);
    if let Some(rate) = node.expect {
        expectation(
            ir,
            id,
            expected(rate, node.tolerance, node.check, at),
            report,
        )?;
    }
    Ok(())
}

pub(super) fn connect_dividers(ir: &mut IrBuilder) {
    // Timer groups first, so the APB nodes they add are connected below.
    // Declarations are resolved by now, so an APB parent already carries its
    // declared divider. `TIMGxPRE` is taken at its reset value; the
    // controller's boot check reads the live rate and catches a board that
    // sets it.
    for group in ["timg1", "timg2"] {
        let Some(id) = ir.0.resource_id(&ResourceKey::Clock(group.into())) else {
            continue;
        };
        if ir.0.clock(id).is_none_or(|clock| clock.parent.is_some()) {
            continue;
        }
        let apb = intern(ir, stm32_timer_group(group).unwrap(), None);
        let setting = match ir.0.clock(apb).map(|clock| &clock.setting) {
            Some(ClockSetting::Divider { div }) => ClockSetting::TimerGroup {
                mul: stm32_timer_group_mul(*div, false),
            },
            _ => ClockSetting::Board,
        };
        let clock = info(ir, id);
        clock.parent = Some(apb);
        clock.setting = setting;
    }
    let mut index = 0;
    while index < ir.0.resources.len() {
        let id = ResourceId(index);
        index += 1;
        if ir.0.clock(id).is_some_and(|clock| clock.parent.is_none())
            && let ResourceKey::Clock(name) = &ir.0[id].key
            && let Some((parent, _)) = stm32_divider(name)
        {
            let parent = intern(ir, parent, None);
            info(ir, id).parent = Some(parent);
        }
    }
}

pub(super) fn report_unknown(ir: &IrBuilder, notices: &mut Vec<Notice>) {
    for (index, resource) in ir.0.resources.iter().enumerate() {
        let Resource {
            key: ResourceKey::Clock(_),
            info: ResourceInfo::Clock(clock),
            grants,
        } = resource
        else {
            continue;
        };
        if clock.gate.is_none()
            || clock.rate != Rate::Unknown
            || crate::analysis::clocks::live_node(&ir.0, ResourceId(index)).is_none()
        {
            continue;
        }
        let mut missing = resource;
        let mut current = clock.as_ref();
        let mut visited = std::collections::BTreeSet::new();
        while let Some(parent) = current.parent
            && current.expectations.is_empty()
            && (current.declaration.is_some() || matches!(current.setting, ClockSetting::Gate))
            && visited.insert(parent)
        {
            missing = &ir.0[parent];
            current = ir.0.clock(parent).unwrap();
        }
        if !current.expectations.is_empty() {
            continue;
        }
        let ResourceKey::Clock(name) = &missing.key else {
            continue;
        };
        for grant in grants.iter().filter(|grant| {
            matches!(
                grant.owner,
                Owner::Core(VisibleCore::Mcore(_)) | Owner::Platform(PlatformUser::TimeDriver)
            )
        }) {
            notices.push((
                CfgError::ClockExpectation(format!(
                    "{} needs a live rate; declare [clock.{name}] or add expect",
                    resource.key
                )),
                grant.origin.path.clone(),
                Level::Note,
            ));
        }
    }
}

pub(super) fn check_ccm_expectations(
    ir: &IrBuilder,
    core: VisibleCore,
    report: &mut Report<'_>,
) -> Result<(), CfgError> {
    use crate::analysis::clocks::{ccm_node, ccm_roots};

    let roots = ccm_roots(&ir.0, core);
    for (index, resource) in ir.0.resources.iter().enumerate() {
        let ResourceInfo::Clock(clock) = &resource.info else {
            continue;
        };
        if clock
            .expectations
            .iter()
            .all(|expectation| !expectation.check)
            || resource
                .grants
                .iter()
                .any(|grant| grant.owner == Owner::Core(VisibleCore::Ap))
            || ccm_node(&ir.0, &roots, ResourceId(index)).is_some()
        {
            continue;
        }
        for expectation in clock
            .expectations
            .iter()
            .filter(|expectation| expectation.check)
        {
            report(
                CfgError::UnreadableClock(format!("the controller cannot read {}", resource.key)),
                expectation.origin.clone(),
                None,
            )?;
        }
    }
    Ok(())
}

/// i.MX 95/952: a checked `expect` needs a System Manager clock id to read,
/// since the controller reads rates only with `CLOCK_RATE_GET` (SUP-C3.3).
pub(super) fn check_scmi_expectations(
    ir: &IrBuilder,
    report: &mut Report<'_>,
) -> Result<(), CfgError> {
    for (index, resource) in ir.0.resources.iter().enumerate() {
        let ResourceInfo::Clock(clock) = &resource.info else {
            continue;
        };
        if resource
            .grants
            .iter()
            .any(|grant| grant.owner == Owner::Core(VisibleCore::Ap))
            || crate::analysis::clocks::scmi_id(&ir.0, ResourceId(index)).is_some()
        {
            continue;
        }
        for expectation in clock
            .expectations
            .iter()
            .filter(|expectation| expectation.check)
        {
            report(
                CfgError::UnreadableClock(format!(
                    "the controller cannot read {} over SCMI: it has no System Manager clock id",
                    resource.key
                )),
                expectation.origin.clone(),
                None,
            )?;
        }
    }
    Ok(())
}

pub(super) fn check_readable(ir: &IrBuilder, report: &mut Report<'_>) -> Result<(), CfgError> {
    for (index, resource) in ir.0.resources.iter().enumerate() {
        let ResourceInfo::Clock(clock) = &resource.info else {
            continue;
        };
        if resource
            .grants
            .iter()
            .any(|grant| grant.owner == Owner::Core(VisibleCore::Ap))
            || crate::analysis::clocks::live_node(&ir.0, ResourceId(index)).is_some()
        {
            continue;
        }
        for expectation in &clock.expectations {
            if expectation.check {
                report(
                    CfgError::UnreadableClock(format!(
                        "the controller cannot read {}",
                        resource.key
                    )),
                    expectation.origin.clone(),
                    None,
                )?;
            }
        }
        if clock.check
            && let Some(at) = &clock.declaration
        {
            report(
                CfgError::UnreadableClock(format!("the controller cannot read {}", resource.key)),
                at.clone(),
                None,
            )?;
        }
    }
    Ok(())
}
