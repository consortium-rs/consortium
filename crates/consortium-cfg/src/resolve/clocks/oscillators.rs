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

use consortium_cfg_common::config::ClockNode;
use consortium_data::oscillator::{InternalRate, Kind, Oscillator};

use crate::{
    CfgError,
    ir::{
        ClockAccuracy, ClockInfo, ClockSetting, IrBuilder, Owner, PlatformUser, Rate, ResourceId,
        ResourceInfo, ResourceKey,
    },
    source::ManifestPath,
};

use super::{Report, declared, has_pll_options, info, intern, path};

pub(super) fn initialize(
    ir: &mut IrBuilder,
    oscillators: &[Oscillator],
    report: &mut Report<'_>,
) -> Result<(), CfgError> {
    for oscillator in oscillators {
        let id = intern(ir, oscillator.name, None);
        let clock = info(ir, id);
        let board = match clock.rate {
            Rate::Board(hz) => Some(hz),
            _ => None,
        };
        let valid = match oscillator.kind {
            Kind::External {
                min_hz,
                max_hz,
                default_hz,
                ..
            } => {
                if let Some(hz) = default_hz.filter(|_| board.is_none()) {
                    clock.rate = Rate::Fixed(hz);
                    clock.setting = ClockSetting::Oscillator(None);
                }
                board.is_none_or(|hz| (min_hz..=max_hz).contains(&hz))
            }
            Kind::Internal { rates, selectable } => {
                let setting = if selectable {
                    board.and_then(|hz| rates.iter().find(|rate| rate.nominal_hz == hz))
                } else {
                    rates.first()
                };
                if let Some(setting) = setting {
                    set_internal(clock, setting);
                } else {
                    clock.accuracy = ClockAccuracy::Unbounded;
                }
                board.is_none_or(|hz| setting.is_some_and(|rate| rate.nominal_hz == hz))
            }
            Kind::BoardTrimmed {
                min_hz,
                max_hz,
                ref accuracy,
            } => {
                clock.accuracy = board.and_then(|hz| accuracy.range(hz)).map_or(
                    ClockAccuracy::Unbounded,
                    |range| ClockAccuracy::Range {
                        min_hz: *range.start(),
                        max_hz: *range.end(),
                    },
                );
                board.is_none_or(|hz| (min_hz..=max_hz).contains(&hz))
            }
        };
        if !valid {
            let hz = board.expect("only an imported rate can fail");
            report(
                board_error(
                    clock,
                    format!(
                        "BSP declares an unsupported {} rate of {hz} Hz",
                        oscillator.name
                    ),
                ),
                path("dts").key("base"),
                None,
            )?;
        }
    }
    Ok(())
}

fn set_internal(clock: &mut ClockInfo, rate: &InternalRate) {
    clock.rate = Rate::Fixed(rate.nominal_hz);
    clock.setting = ClockSetting::InternalOscillator {
        freqsel: rate.freqsel,
    };
    clock.accuracy = ClockAccuracy::Range {
        min_hz: rate.min_hz,
        max_hz: rate.max_hz,
    };
}

pub(super) fn define(
    ir: &mut IrBuilder,
    id: ResourceId,
    oscillator: &Oscillator,
    declaration: &ClockNode,
    at: &ManifestPath,
    report: &mut Report<'_>,
) -> Result<(), CfgError> {
    if declaration.expect.is_some()
        || declaration.tolerance.is_some()
        || declaration.check.is_some()
        || declaration.source.is_some()
        || has_pll_options(declaration)
    {
        return report(
            CfgError::ClockOption(
                "oscillator settings cannot be combined with an expectation or PLL parameters"
                    .into(),
            ),
            at.clone(),
            None,
        );
    }
    match oscillator.kind {
        Kind::Internal {
            rates,
            selectable: true,
        } => {
            if declaration.rate.is_some() || declaration.mode.is_some() {
                return report(
                    CfgError::ClockOscillator(format!(
                        "{} takes freqsel; its rate and mode are fixed by the chip",
                        oscillator.name
                    )),
                    at.clone(),
                    None,
                );
            }
            let Some(setting) = rates
                .iter()
                .find(|setting| setting.freqsel == declaration.freqsel)
            else {
                return report(
                    CfgError::ClockOscillator(format!(
                        "unsupported freqsel for {}",
                        oscillator.name
                    )),
                    at.clone().key("freqsel"),
                    None,
                );
            };
            let owner = if let Some(core) = declaration.owner {
                if !ir.0.target.has_core(core) {
                    return report(
                        CfgError::ClockOscillator(format!(
                            "owner {core} is not visible on this chip"
                        )),
                        at.clone().key("owner"),
                        None,
                    );
                }
                Owner::Core(core)
            } else {
                Owner::Platform(PlatformUser::ClockTree)
            };
            let clock = info(ir, id);
            set_internal(clock, setting);
            clock.board_origin = None;
            ir.claim(
                ResourceKey::Clock(oscillator.name.into()),
                ResourceInfo::Unknown,
                declared(owner, at.clone().key("freqsel")),
            );
        }
        Kind::Internal { .. } | Kind::BoardTrimmed { .. } => {
            let reason = if matches!(oscillator.kind, Kind::BoardTrimmed { .. }) {
                "its trim is owned by the System Manager"
            } else {
                "its rate is fixed by the chip"
            };
            report(
                CfgError::ClockOscillator(format!(
                    "{} cannot be configured because {reason}",
                    oscillator.name
                )),
                at.clone(),
                None,
            )?;
        }
        Kind::External {
            min_hz,
            max_hz,
            modes,
            ..
        } => {
            let clock = info(ir, id);
            if declaration.owner.is_some() || declaration.freqsel.is_some() {
                return report(
                    CfgError::ClockOption(
                        "an external oscillator accepts only rate and mode".into(),
                    ),
                    at.clone(),
                    None,
                );
            }
            let Some(hz) = declaration.rate else {
                return report(
                    CfgError::ClockOption("an oscillator mode requires its rate".into()),
                    at.clone().key("mode"),
                    None,
                );
            };
            if !(min_hz..=max_hz).contains(&hz) {
                let reason = if min_hz == max_hz {
                    format!("takes only {min_hz} Hz")
                } else {
                    format!("must be within {min_hz}..={max_hz} Hz")
                };
                return report(
                    CfgError::ClockOscillator(format!(
                        "{} on this chip {reason} (got {hz} Hz)",
                        oscillator.name
                    )),
                    at.clone().key("rate"),
                    None,
                );
            }
            if let Some(mode) = declaration.mode
                && !modes.contains(&mode)
            {
                return report(
                    CfgError::ClockOscillator(format!(
                        "{} does not support {mode:?} mode on this chip",
                        oscillator.name
                    )),
                    at.clone().key("mode"),
                    None,
                );
            }
            if let Rate::Board(board) = clock.rate {
                if board != hz {
                    return report(
                        board_error(
                            clock,
                            format!(
                                "declared {} rate {hz} Hz disagrees with the BSP rate {board} Hz",
                                oscillator.name
                            ),
                        ),
                        at.clone().key("rate"),
                        None,
                    );
                }
                if let (Some(requested), ClockSetting::Oscillator(Some(board))) =
                    (declaration.mode, &clock.setting)
                    && requested != *board
                {
                    return report(
                        board_error(
                            clock,
                            format!(
                                "declared {} mode {requested:?} disagrees with the BSP mode {board:?}",
                                oscillator.name
                            ),
                        ),
                        at.clone().key("mode"),
                        None,
                    );
                }
            }
            let default_mode = match clock.setting {
                ClockSetting::Oscillator(mode) => mode,
                _ => modes.first().copied(),
            };
            clock.setting = ClockSetting::Oscillator(declaration.mode.or(default_mode));
            clock.rate = Rate::Fixed(hz);
        }
    }
    Ok(())
}

fn board_error(clock: &ClockInfo, message: String) -> CfgError {
    let origin = clock.board_origin.as_ref().expect("imported board clock");
    CfgError::BoardClock {
        message,
        file: origin.file.clone(),
        line: origin.line,
    }
}
