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

//! Text and Graphviz views of frozen clocks and their provenance.

use std::{collections::BTreeSet, fmt::Write as _};

use crate::ir::{ClockAccuracy, Owner, PlatformUser, Rate, ResourceInfo, ResourceKey, SystemIr};

pub fn render(ir: &SystemIr) -> String {
    let mut text = String::new();
    for resource in ir.resources() {
        let (ResourceKey::Clock(name), ResourceInfo::Clock(clock)) =
            (&resource.key, &resource.info)
        else {
            continue;
        };
        write!(text, "{name}").unwrap();
        if let Some(parent) = clock.parent {
            write!(text, " <- {}", ir[parent].key).unwrap();
        }
        match clock.rate {
            Rate::Fixed(hz) => writeln!(text, "  {hz} Hz [fixed]").unwrap(),
            Rate::Derived(hz) => writeln!(text, "  {hz} Hz [derived]").unwrap(),
            Rate::Board(hz) => writeln!(text, "  {hz} Hz [board]").unwrap(),
            Rate::Stated(hz) => writeln!(text, "  {hz} Hz [stated]").unwrap(),
            Rate::Unknown => writeln!(text, "  [unknown]").unwrap(),
        }
        match clock.accuracy {
            ClockAccuracy::Range { min_hz, max_hz } => {
                writeln!(text, "  accuracy {min_hz}..={max_hz} Hz").unwrap()
            }
            ClockAccuracy::Unbounded => writeln!(text, "  accuracy [unbounded]").unwrap(),
            ClockAccuracy::Unspecified => {}
        }
        if let Some(gate) = &clock.gate {
            writeln!(text, "  gate {gate:?}").unwrap();
        }
        if !matches!(
            clock.setting,
            crate::ir::ClockSetting::Board | crate::ir::ClockSetting::Gate
        ) {
            writeln!(text, "  setting {:?}", clock.setting).unwrap();
        }
        for grant in &resource.grants {
            writeln!(
                text,
                "  {:?} {:?}  {}",
                grant.owner, grant.access, grant.origin.path
            )
            .unwrap();
        }
        for request in &clock.requests {
            write!(text, "  request {} Hz", request.rate).unwrap();
            if let Some(source) = request.source {
                write!(text, " from {}", ir[source].key).unwrap();
            }
            writeln!(text, "  check={}  {}", request.check, request.origin).unwrap();
        }
        for expect in &clock.expectations {
            writeln!(
                text,
                "  expect {}..={} Hz  check={}  {}",
                expect.min, expect.max, expect.check, expect.origin
            )
            .unwrap();
        }
    }
    text
}

pub fn render_dot(ir: &SystemIr) -> String {
    let mut dot = String::from(
        r##"digraph clocks {
  rankdir=LR;
  graph [pad=0.16, nodesep=0.24, ranksep=0.5, pack=12, packmode="array3"];
  node [shape=box, style="rounded,filled", margin="0.16,0.1", fontname="Helvetica", fontsize=11, color="#475569", fontcolor="#0f172a"];
  edge [color="#64748b", arrowsize=0.65];
"##,
    );
    for resource in ir.resources() {
        let (ResourceKey::Clock(name), ResourceInfo::Clock(clock)) =
            (&resource.key, &resource.info)
        else {
            continue;
        };
        let tag = match clock.rate {
            Rate::Fixed(_) => "Fixed",
            Rate::Derived(_) => "Derived",
            Rate::Board(_) => "Board",
            Rate::Stated(_) => "Stated",
            Rate::Unknown => "Unknown",
        };
        let mut label = name.clone();
        if let Some(hz) = clock.rate.hertz() {
            write!(label, "\n{} [{tag}]", frequency(hz, None)).unwrap();
        } else {
            write!(label, "\n[{tag}]").unwrap();
        }
        match clock.accuracy {
            ClockAccuracy::Range { min_hz, max_hz } => {
                write!(label, "\nAccuracy: {}", frequency(min_hz, Some(max_hz))).unwrap();
            }
            ClockAccuracy::Unbounded => label.push_str("\nUnbounded accuracy"),
            ClockAccuracy::Unspecified => {}
        }
        if clock.gate.is_some() {
            label.push_str("\n[Gate]");
        }
        for expectation in &clock.expectations {
            write!(
                label,
                "\n[Expect] {}",
                frequency(expectation.min, Some(expectation.max))
            )
            .unwrap();
        }

        let mut owners = BTreeSet::new();
        let mut fills = BTreeSet::new();
        let mut board = clock.board_origin.is_some();
        for grant in &resource.grants {
            let (owner, fill) = match grant.owner {
                Owner::Core(core) => (core.to_string(), "#dbeafe"),
                Owner::Platform(PlatformUser::TimeDriver) => ("Time driver".into(), "#ffedd5"),
                Owner::Platform(PlatformUser::ScmiAgent) => ("SCMI agent".into(), "#ede9fe"),
                Owner::Platform(PlatformUser::SecureStage) => ("Secure stage".into(), "#ede9fe"),
                Owner::Platform(PlatformUser::ClockTree) => ("Clock tree".into(), "#ede9fe"),
                Owner::Bsp => {
                    board = true;
                    continue;
                }
            };
            owners.insert(owner);
            fills.insert(fill);
        }
        if board {
            owners.insert("Board".into());
            fills.insert("#dcfce7");
        }
        if !owners.is_empty() {
            write!(
                label,
                "\n{}",
                owners.into_iter().collect::<Vec<_>>().join(", ")
            )
            .unwrap();
        }
        let fill = match fills.len() {
            0 => "#f8fafc",
            1 => fills.first().copied().unwrap(),
            _ => "#f3e8ff",
        };
        let style = if board {
            ", style=\"rounded,filled,dashed\""
        } else {
            ""
        };
        let node = dot_string(name);
        writeln!(
            dot,
            "  {node} [label={}, fillcolor=\"{fill}\"{style}];",
            dot_string(&label)
        )
        .unwrap();
        if let Some(parent) = clock.parent
            && let ResourceKey::Clock(parent) = &ir[parent].key
        {
            writeln!(dot, "  {} -> {node};", dot_string(parent)).unwrap();
        }
    }
    dot.push_str("}\n");
    dot
}

/// Use one unit for both ends of a range. Scale by the lower bound so every
/// positive value in the range is at least one in that unit.
fn frequency(hz: u32, max_hz: Option<u32>) -> String {
    let (scale, precision, unit) = match hz {
        1_000_000_000.. => (1_000_000_000, 9, "GHz"),
        1_000_000.. => (1_000_000, 6, "MHz"),
        1_000.. => (1_000, 3, "kHz"),
        _ => (1, 0, "Hz"),
    };
    let amount = |hz: u32| {
        let whole = hz / scale;
        let remainder = hz % scale;
        if remainder == 0 {
            whole.to_string()
        } else {
            let fraction = format!("{remainder:0precision$}");
            format!("{whole}.{}", fraction.trim_end_matches('0'))
        }
    };
    let lower = amount(hz);
    match max_hz {
        Some(max) if max != hz => format!("{lower}–{} {unit}", amount(max)),
        _ => format!("{lower} {unit}"),
    }
}

fn dot_string(value: &str) -> String {
    let mut quoted = String::from("\"");
    for ch in value.chars() {
        match ch {
            '"' => quoted.push_str("\\\""),
            '\\' => quoted.push_str("\\\\"),
            '\n' => quoted.push_str("\\n"),
            '\r' => quoted.push_str("\\r"),
            _ => quoted.push(ch),
        }
    }
    quoted.push('"');
    quoted
}

#[cfg(test)]
mod tests {
    use super::frequency;

    #[test]
    fn scales_rates_and_ranges_without_rounding() {
        for (hz, max, expected) in [
            (1_200_000_000, None, "1.2 GHz"),
            (24_000_000, None, "24 MHz"),
            (32_768, None, "32.768 kHz"),
            (500, None, "500 Hz"),
            (63_680_000, Some(64_320_000), "63.68–64.32 MHz"),
            (999_999, Some(1_000_001), "999.999–1000.001 kHz"),
        ] {
            assert_eq!(frequency(hz, max), expected);
        }
    }
}
