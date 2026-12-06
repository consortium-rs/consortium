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

use std::collections::BTreeSet;

use consortium_cfg_common::config::LintLevel;

use crate::{
    CfgError,
    diag::Level,
    ir::{ClockAccuracy, ClockInfo, ClockSetting, IrBuilder, Rate, ResourceId, ResourceKey},
};

use super::{Notice, Report, info, path};

pub(super) fn evaluate(
    ir: &mut IrBuilder,
    lint: LintLevel,
    report: &mut Report<'_>,
    notices: &mut Vec<Notice>,
) -> Result<(), CfgError> {
    for id in parent_order(ir, report)? {
        if let Some(parent) = ir.0.clock(id).and_then(|clock| clock.parent) {
            let parent =
                ir.0.clock(parent)
                    .expect("clock links reference clock resources");
            let upstream = (parent.rate, parent.accuracy, parent.board_origin.clone());
            let clock = info(ir, id);
            let Some(ratio) = ratio(clock) else {
                if upstream.1 != ClockAccuracy::Unspecified {
                    // The request pins a source, but its divider is not yet known.
                    clock.accuracy = ClockAccuracy::Unbounded;
                }
                continue;
            };
            if let Some(parent_hz) = upstream.0.hertz()
                && !matches!(upstream.0, Rate::Stated(_))
                && matches!(clock.rate, Rate::Unknown)
            {
                let Some(hz) = ratio.scale(parent_hz, false) else {
                    let resource = &ir.0[id];
                    let at = resource
                        .grants
                        .first()
                        .map_or_else(|| path("clock"), |grant| grant.origin.path.clone());
                    report(
                        CfgError::ClockPll(format!(
                            "derived rate for {} is outside the supported integer range",
                            resource.key
                        )),
                        at,
                        None,
                    )?;
                    continue;
                };
                clock.rate = Rate::Derived(hz);
            }
            clock.accuracy = match upstream.1 {
                ClockAccuracy::Range { min_hz, max_hz } => {
                    match (ratio.scale(min_hz, false), ratio.scale(max_hz, true)) {
                        (Some(min_hz), Some(max_hz)) => ClockAccuracy::Range { min_hz, max_hz },
                        _ => ClockAccuracy::Unbounded,
                    }
                }
                other => other,
            };
            if clock.board_origin.is_none() {
                clock.board_origin = upstream.2;
            }
        }
    }

    for id in 0..ir.0.resources.len() {
        let Some(clock) = ir.0.clock(ResourceId(id)) else {
            continue;
        };
        for expectation in &clock.expectations {
            let (min, max) = match clock.accuracy {
                ClockAccuracy::Range { min_hz, max_hz } => (min_hz, max_hz),
                ClockAccuracy::Unbounded => {
                    emit_lint(
                        CfgError::ImpreciseClock {
                            message: "clock has no verified accuracy bound at this setting".into(),
                            tolerance: None,
                        },
                        &expectation.origin,
                        lint,
                        report,
                        notices,
                    )?;
                    continue;
                }
                ClockAccuracy::Unspecified => match clock.rate {
                    Rate::Fixed(rate) | Rate::Board(rate) | Rate::Derived(rate) => (rate, rate),
                    Rate::Stated(_) | Rate::Unknown => {
                        notices.push((
                            CfgError::ClockExpectation(
                                "clock expectation needs a live rate".into(),
                            ),
                            expectation.origin.clone(),
                            Level::Note,
                        ));
                        continue;
                    }
                },
            };
            if max < expectation.min || expectation.max < min {
                let message = format!(
                    "clock range {min}..={max} Hz does not overlap the expected range {}..={} Hz",
                    expectation.min, expectation.max
                );
                let error = if let Some(origin) = &clock.board_origin {
                    CfgError::BoardClockExpectation {
                        message,
                        file: origin.file.clone(),
                        line: origin.line,
                    }
                } else {
                    CfgError::ClockExpectation(message)
                };
                report(error, expectation.origin.clone(), None)?;
            } else if min < expectation.min || expectation.max < max {
                emit_lint(
                    CfgError::ImpreciseClock {
                        message: format!(
                            "clock range {min}..={max} Hz extends beyond the expected range {}..={} Hz",
                            expectation.min, expectation.max
                        ),
                        tolerance: Some(
                            expectation
                                .rate
                                .abs_diff(min)
                                .max(expectation.rate.abs_diff(max)),
                        ),
                    },
                    &expectation.origin,
                    lint,
                    report,
                    notices,
                )?;
            }
        }
    }
    Ok(())
}

fn emit_lint(
    lint: CfgError,
    at: &crate::source::ManifestPath,
    level: LintLevel,
    report: &mut Report<'_>,
    notices: &mut Vec<Notice>,
) -> Result<(), CfgError> {
    match level {
        LintLevel::Allow => Ok(()),
        LintLevel::Warn => {
            notices.push((lint, at.clone(), Level::Warning));
            Ok(())
        }
        LintLevel::Deny => report(lint, at.clone(), None),
    }
}

fn parent_order(ir: &IrBuilder, report: &mut Report<'_>) -> Result<Vec<ResourceId>, CfgError> {
    let mut order = Vec::new();
    let mut finished = BTreeSet::new();
    for (id, resource) in ir.0.resources.iter().enumerate() {
        if !matches!(resource.key, ResourceKey::Clock(_)) {
            continue;
        }
        let mut members = BTreeSet::new();
        let mut chain = Vec::new();
        let mut next = Some(ResourceId(id));
        while let Some(id) = next {
            if finished.contains(&id) {
                break;
            }
            if !members.insert(id) {
                let resource = &ir.0[id];
                let at = resource
                    .grants
                    .first()
                    .map_or_else(|| path("clock"), |grant| grant.origin.path.clone());
                report(
                    CfgError::ClockConflict(format!("clock source cycle at {}", resource.key)),
                    at,
                    None,
                )?;
                break;
            }
            chain.push(id);
            next = ir.0.clock(id).and_then(|clock| clock.parent);
        }
        finished.extend(members);
        order.extend(chain.into_iter().rev());
    }
    Ok(order)
}

struct Ratio {
    numerator: u128,
    denominator: u128,
}

impl Ratio {
    fn scale(&self, hz: u32, round_up: bool) -> Option<u32> {
        let numerator = u128::from(hz) * self.numerator;
        let scaled = if round_up {
            numerator.div_ceil(self.denominator)
        } else {
            numerator / self.denominator
        };
        u32::try_from(scaled).ok()
    }
}

fn ratio(clock: &ClockInfo) -> Option<Ratio> {
    let (numerator, denominator) = match clock.setting {
        ClockSetting::Stm32Pll {
            frefdiv,
            fbdiv,
            frac,
            postdiv1,
            postdiv2,
        } => {
            let unit = 1_u128 << 24;
            (
                u128::from(fbdiv) * unit + u128::from(frac),
                u128::from(frefdiv) * unit * u128::from(postdiv1) * u128::from(postdiv2),
            )
        }
        ClockSetting::ImxPll {
            mfi,
            mfn,
            mfd,
            rdiv,
            odiv,
        } => {
            // i.MX 93 PLL register encodings documented by clk-fracn-gppll.
            let numerator = i64::from(mfi) * i64::from(mfd) + i64::from(mfn);
            let odiv = match odiv {
                0 => 2,
                1 => 3,
                value => value,
            };
            (
                u128::try_from(numerator).ok()?,
                u128::from(mfd) * u128::from(rdiv.max(1)) * u128::from(odiv),
            )
        }
        ClockSetting::Board if clock.gate.is_some() && clock.requests.is_empty() => (1, 1),
        _ => return None,
    };
    (numerator != 0 && denominator != 0).then_some(Ratio {
        numerator,
        denominator,
    })
}
