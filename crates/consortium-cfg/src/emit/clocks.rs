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

//! A stable text view of the frozen clock resources and their provenance.

use std::fmt::Write as _;

use crate::ir::{ClockAccuracy, Rate, ResourceInfo, ResourceKey, SystemIr};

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
        if !matches!(clock.setting, crate::ir::ClockSetting::Board) {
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
