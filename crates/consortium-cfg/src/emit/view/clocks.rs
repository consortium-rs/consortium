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

use super::{grant_json, relative};
use crate::emit::clocks::frequency;
use crate::ir::{
    ClockAccuracy, ClockInfo, ClockSetting, Grant, Owner, PlatformUser, Rate, ResourceInfo,
    ResourceKey, SystemIr,
};
use serde_json::{Value, json};
use std::{collections::BTreeSet, path::Path};

pub struct ClockView<'a> {
    graph: &'a SystemIr,
    pub(crate) nodes: Vec<Node<'a>>,
}
pub(crate) struct Node<'a> {
    pub name: &'a String,
    pub clock: &'a ClockInfo,
    pub grants: &'a [Grant],
    pub owners: BTreeSet<String>,
    pub fill: &'static str,
    pub board: bool,
}

impl<'a> ClockView<'a> {
    pub fn new(graph: &'a SystemIr) -> Self {
        let nodes = graph
            .resources()
            .iter()
            .filter_map(|resource| {
                let (ResourceKey::Clock(name), ResourceInfo::Clock(clock)) =
                    (&resource.key, &resource.info)
                else {
                    return None;
                };
                let mut owners = BTreeSet::new();
                let mut fills = BTreeSet::new();
                let mut board = clock.board_origin.is_some();
                for grant in &resource.grants {
                    let (owner, fill) = match grant.owner {
                        Owner::Core(core) => (core.to_string(), "#dbeafe"),
                        Owner::Platform(PlatformUser::TimeDriver) => {
                            ("Time driver".into(), "#ffedd5")
                        }
                        Owner::Platform(PlatformUser::ScmiAgent) => {
                            ("SCMI agent".into(), "#ede9fe")
                        }
                        Owner::Platform(PlatformUser::SecureStage) => {
                            ("Secure stage".into(), "#ede9fe")
                        }
                        Owner::Platform(PlatformUser::ClockTree) => {
                            ("Clock tree".into(), "#ede9fe")
                        }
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
                let fill = match fills.len() {
                    0 => "#f8fafc",
                    1 => fills.first().copied().unwrap(),
                    _ => "#f3e8ff",
                };

                Some(Node {
                    name,
                    clock,
                    grants: &resource.grants,
                    owners,
                    fill,
                    board,
                })
            })
            .collect();
        Self { graph, nodes }
    }
    pub fn json(&self, linux: Option<&Path>) -> Value {
        let name = |id| {
            self.graph
                .resource(id)
                .and_then(|r| match (&r.key, &r.info) {
                    (ResourceKey::Clock(n), ResourceInfo::Clock(_)) => Some(n),
                    _ => None,
                })
        };
        let mut nodes = Vec::with_capacity(self.nodes.len());
        for node in &self.nodes {
            let clock = node.clock;
            let tag = match clock.rate {
                Rate::Fixed(_) => "fixed",
                Rate::Board(_) => "board",
                Rate::Derived(_) => "derived",
                Rate::Stated(_) => "stated",
                Rate::Unknown => "unknown",
            };
            let accuracy = match clock.accuracy {
                ClockAccuracy::Range { min_hz, max_hz } => {
                    json!({"min_hz": min_hz, "max_hz": max_hz, "display": frequency(min_hz,Some(max_hz))})
                }
                ClockAccuracy::Unbounded => json!("unbounded"),
                ClockAccuracy::Unspecified => Value::Null,
            };
            let grants: Vec<_> = node.grants.iter().map(|g| grant_json(g, linux)).collect();
            let requests: Vec<_> = clock
                .requests
                .iter()
                .map(|r| {
                    json!({
                        "rate": r.rate, "display": frequency(r.rate,None),
                        "source": r.source.and_then(name), "check": r.check, "path": r.origin
                    })
                })
                .collect();
            let expectations: Vec<_> = clock
                .expectations
                .iter()
                .map(|e| {
                    json!({
                        "rate": e.rate, "min": e.min, "max": e.max,
                        "display": frequency(e.min,Some(e.max)), "check": e.check, "path": e.origin
                    })
                })
                .collect();
            let board = clock.board_origin.as_ref().map(|b| {
                json!({
                    "file": relative(&b.file, linux), "line": b.line
                })
            });
            nodes.push(json!({
                "name": node.name, "parent": clock.parent.and_then(name),
                "rate": clock.rate.hertz(), "display": clock.rate.hertz().map(|hz|frequency(hz,None)),
                "tag": tag, "accuracy": accuracy,
                "gate": clock.gate, "setting": setting(&clock.setting), "path": clock.declaration,
                "owners": node.owners, "fill": node.fill, "grants": grants,
                "requests": requests, "expectations": expectations, "board": board
            }));
        }
        json!({"nodes":nodes})
    }
}

fn setting(setting: &ClockSetting) -> Value {
    use ClockSetting::*;
    match setting {
        Board => json!({"kind":"board"}),
        Gate => json!({"kind":"gate"}),
        Mux => json!({"kind":"mux"}),
        Oscillator(mode) => json!({"kind":"oscillator","mode":mode}),
        InternalOscillator { freqsel } => json!({"kind":"internal","freqsel":freqsel}),
        Root { div } => json!({"kind":"root","div":div}),
        Divider { div } => json!({"kind":"divider","div":div}),
        TimerGroup { mul } => json!({"kind":"timer-group","mul":mul}),
        Stm32Pll {
            frefdiv,
            fbdiv,
            frac,
            postdiv1,
            postdiv2,
        } => {
            json!({"kind":"stm32-pll","frefdiv":frefdiv,"fbdiv":fbdiv,"frac":frac,"postdiv1":postdiv1,"postdiv2":postdiv2})
        }
        ImxPll {
            mfi,
            mfn,
            mfd,
            rdiv,
            odiv,
        } => json!({"kind":"imx-pll","mfi":mfi,"mfn":mfn,"mfd":mfd,"rdiv":rdiv,"odiv":odiv}),
    }
}
