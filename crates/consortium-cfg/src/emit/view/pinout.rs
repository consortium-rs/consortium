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

use super::{grant_json, issues};
use crate::{
    diag::Diagnostic,
    ir::{Function, ResourceKey, SystemIr},
};
use consortium_data::package;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

pub(super) fn package(
    ir: &SystemIr,
    diagnostics: &[Diagnostic],
    linux: Option<&Path>,
) -> Result<Value, String> {
    let target = ir.target();
    let signals = target
        .signals()
        .map_err(|e| e.to_string())?
        .ok_or("missing signal database")?;
    let map = package::ball_map(&target.chip)
        .map_err(|e| e.to_string())?
        .filter(|_| signals.package_of(&target.chip).is_some())
        .ok_or_else(|| {
            let choices = signals
                .packages()
                .iter()
                .map(|p| {
                    format!(
                        "{} ({})",
                        p.name,
                        p.parts.first().map_or("", String::as_str)
                    )
                })
                .collect::<Vec<_>>();
            format!(
                "pinout needs a full part number for {}. Choose a package from {}",
                target.chip,
                choices.join(", ")
            )
        })?;
    let (geometry, mechanical) = package::dimensions(&map.package)?;
    let mut routes: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for s in signals.signals() {
        routes.entry(s.pad.as_str()).or_default().push(s);
    }
    let mut balls = Vec::new();
    for (ball, pad) in &map.balls {
        let mut assignments = Vec::new();
        let mut problems = Vec::new();
        if let Some(id) = ir.resource_id(&ResourceKey::Pad(pad.to_ascii_uppercase())) {
            for grant in &ir[id].grants {
                let path = &grant.origin.path;
                let mut assignment = grant_json(grant, linux);
                let function = match (path.key_at(0), path.key_at(1), path.key_at(3)) {
                    (Some("peripheral"), Some(name), Some(signal)) => {
                        Some(signals.signal_route(name, signal, pad).map_or_else(
                            || format!("{name}_{signal}").to_ascii_uppercase(),
                            |route| route.function.clone(),
                        ))
                    }
                    (Some("gpio"), _, _) => ir
                        .functions()
                        .iter()
                        .find_map(|f| match f {
                            Function::Gpio(g)
                                if ir[g.pin].key == ResourceKey::GpioPin(pad.clone()) =>
                            {
                                Some(g.name.clone())
                            }
                            _ => None,
                        })
                        .or_else(|| Some("GPIO".into())),
                    _ => None,
                };
                assignment["function"] = json!(function);
                assignments.push(assignment);
                problems.extend(issues(path, diagnostics));
            }
        }
        problems.sort_unstable();
        problems.dedup();
        let kind = match signals.pad(pad) {
            Some(p) if p.dedicated => "dedicated",
            Some(_) => "general",
            None => special_kind(pad),
        };
        let routes = routes.get(pad.as_str()).map_or(&[][..], Vec::as_slice);
        let functions: Vec<_> = routes.iter().map(|route| &route.function).collect();
        let mut entry = json!({
            "ball": ball, "xy_um": geometry.xy_um.get(ball), "pad": pad, "kind": kind,
            "functions": functions,
            "assignments": assignments, "diagnostics": problems
        });
        if kind == "dedicated" {
            let peripherals: BTreeSet<_> = routes
                .iter()
                .filter_map(|route| route.peripheral.as_deref())
                .collect();
            entry["peripherals"] = json!(peripherals);
        }
        balls.push(entry);
    }
    Ok(json!({
        "package": map.package, "width_um": mechanical.body.width_um,
        "length_um": mechanical.body.length_um, "diameter_um": mechanical.ball.diameter_um,
        "balls": balls
    }))
}

/// Supply names in the ST and NXP ball maps. Voltage references, remote
/// sense, regulator feedback and capacitor terminals have distinct roles.
fn special_kind(name: &str) -> &'static str {
    if matches!(name, "VSS" | "VSSA" | "VSSAON" | "GND") {
        "ground"
    } else if (name.starts_with("VDD") || name.starts_with("NVCC_") || name == "VBAT")
        && !["_SENSE", "_FB", "_CAP"]
            .iter()
            .any(|suffix| name.ends_with(suffix))
    {
        "power"
    } else {
        "special"
    }
}

#[test]
fn supply_and_ground_names() {
    for name in ["VDD", "VDDA18PLL1", "VDDQ_DDR", "NVCC_GPIO", "VBAT"] {
        assert_eq!(special_kind(name), "power");
    }
    for name in ["VSS", "VSSA", "VSSAON"] {
        assert_eq!(special_kind(name), "ground");
    }
    for name in [
        "VREF-",
        "VSS_SENSE",
        "VDD_ARM_SENSE",
        "VDD_REG2_FB",
        "VDD_BBSM_0P8_CAP",
        "PWR_ON",
    ] {
        assert_eq!(special_kind(name), "special");
    }
}
