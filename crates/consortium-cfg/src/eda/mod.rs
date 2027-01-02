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

//! Compare an exported KiCad netlist with the assignments in a frozen manifest.

mod sexpr;

use crate::{
    Frozen,
    diag::{Code, DiagCtxt, Diagnostic, Label, Level},
    source::{ManifestPath, Origin},
};
use consortium_data::{config::LintLevel, package, signal::SignalMap};
use sexpr::Node;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

#[derive(Default, Debug)]
pub struct Coverage {
    pub assigned: usize,
    pub stated: usize,
}

struct Board<'a> {
    path: &'a Path,
    frozen: &'a Frozen,
}

fn chip_path() -> ManifestPath {
    ManifestPath::default().key("profile").key("chip")
}

fn external(path: &Path, line: usize) -> Label {
    Label {
        origin: Origin::External {
            file: path.to_owned(),
            line,
        },
        message: String::new(),
        primary: false,
    }
}

/// Check one netlist. Fatal input errors leave coverage unavailable.
pub fn check(
    frozen: &Frozen,
    path: &Path,
    input: Result<&str, &std::io::Error>,
    reference: Option<&str>,
    dcx: &mut DiagCtxt,
) -> Option<Coverage> {
    let board = Board { path, frozen };
    let result = if path.extension().is_some_and(|e| e == "kicad_sch") {
        let mut d = board.error(Code::NETLIST, 1, "expected an exported KiCad netlist");
        d.help = Some(format!(
            "kicad-cli sch export netlist -o board.net \"{}\"",
            path.display()
        ));
        Err(d)
    } else {
        input
            .map_err(|e| {
                board.error(
                    Code::NETLIST,
                    1,
                    format!("cannot read {}: {e}", path.display()),
                )
            })
            .and_then(|src| board.inspect(src, reference, dcx))
    };
    match result {
        Ok(c) => Some(c),
        Err(d) => {
            dcx.emit(d);
            None
        }
    }
}

struct Pin<'a> {
    node: &'a Node,
    net: &'a Node,
    name: &'a str,
}
type Pins<'a> = BTreeMap<&'a str, Pin<'a>>;

impl Board<'_> {
    fn error(&self, code: Code, line: usize, message: impl Into<String>) -> Diagnostic {
        let mut d = Diagnostic::error(code, message).at(chip_path());
        d.labels.push(external(self.path, line));
        d
    }

    fn inspect(
        &self,
        src: &str,
        reference: Option<&str>,
        dcx: &mut DiagCtxt,
    ) -> Result<Coverage, Diagnostic> {
        let invalid = |line, msg| self.error(Code::NETLIST, line, msg);
        let root = sexpr::parse(src).map_err(|(line, msg)| invalid(line, msg))?;
        if root.tag() != Some("export") {
            return Err(invalid(root.line, "expected KiCad (export ...)"));
        }
        let nets = root
            .child("nets")
            .ok_or_else(|| invalid(root.line, "missing nets"))?;
        let mut parts: BTreeMap<&str, Pins> = BTreeMap::new();
        for net in nets.children("net") {
            let name = net
                .field("name")
                .ok_or_else(|| invalid(net.line, "missing net name"))?;
            for node in net.children("node") {
                let r = node
                    .field("ref")
                    .ok_or_else(|| invalid(node.line, "missing reference"))?;
                let ball = node
                    .field("pin")
                    .ok_or_else(|| invalid(node.line, "missing pin"))?;
                if parts
                    .entry(r)
                    .or_default()
                    .insert(ball, Pin { node, net, name })
                    .is_some()
                {
                    return Err(invalid(node.line, "duplicate pin on component"));
                }
            }
        }
        let target = self.frozen.target();
        let chip = &target.chip;
        let missing = || {
            self.error(
                Code::PART,
                root.line,
                format!("a full ordering part number with package is required for {chip}"),
            )
        };
        let signals = target
            .signals()
            .map_err(|e| self.error(Code::PART, root.line, e.to_string()))?
            .ok_or_else(missing)?;
        signals.package_of(chip).ok_or_else(missing)?;
        let map = package::ball_map(chip)
            .map_err(|e| self.error(Code::PART, root.line, e.to_string()))?
            .ok_or_else(missing)?;
        let matches = |pins: &Pins| {
            pins.keys()
                .copied()
                .eq(map.balls.keys().map(String::as_str))
        };
        let candidates: Vec<_> = parts
            .iter()
            .filter(|(_, pins)| matches(pins))
            .map(|(&r, _)| r)
            .collect();
        let selected = reference.or(match candidates.as_slice() {
            [r] => Some(*r),
            _ => None,
        });
        let Some((r, pins)) = selected.and_then(|r| parts.get_key_value(r)) else {
            let names = if candidates.is_empty() {
                parts.keys().copied().collect()
            } else {
                candidates
            };
            return Err(self.error(
                Code::NETLIST,
                nets.line,
                format!(
                    "cannot identify SoC for {chip}, specify --ref (candidates: {})",
                    names.join(", ")
                ),
            ));
        };
        let comp = root
            .child("components")
            .and_then(|cs| cs.children("comp").find(|c| c.field("ref") == Some(r)));
        let line = comp.map_or(nets.line, |c| c.line);
        if !matches(pins) {
            return Err(self.error(
                Code::PART,
                line,
                format!("{r} balls do not match {}", map.package),
            ));
        }
        if let Some(c) = comp {
            let mpn = c
                .child("fields")
                .and_then(|fields| {
                    fields
                        .children("field")
                        .find(|f| f.field("name") == Some("MPN"))
                })
                .and_then(Node::last)
                .filter(|s| !s.is_empty());
            if let Some(part) = mpn.or_else(|| c.field("value").filter(|v| is_part(v)))
                && normalize(part) != normalize(chip)
            {
                return Err(self.error(
                    Code::PART,
                    line,
                    format!("{r} is {part}, expected {chip}"),
                ));
            }
        }
        Ok(self.compare(pins, &map, signals, dcx))
    }

    fn compare(
        &self,
        pins: &Pins,
        map: &package::BallMap,
        signals: &SignalMap,
        dcx: &mut DiagCtxt,
    ) -> Coverage {
        let config = self.frozen.manifest();
        let mut assignments = BTreeMap::new();
        for (name, p) in &config.peripheral {
            for (signal, pin) in &p.pin {
                let path = ManifestPath::default()
                    .key("peripheral")
                    .key(name)
                    .key("pin")
                    .key(signal);
                let function = signals.signal_route(name, signal, pin.pad()).map_or_else(
                    || format!("{name}_{signal}").to_ascii_uppercase(),
                    |route| route.function.clone(),
                );
                assignments.insert(pin.pad().to_ascii_uppercase(), (function, path));
            }
        }
        for pad in config.gpio.keys() {
            assignments.insert(
                pad.to_ascii_uppercase(),
                (
                    "GPIO".to_owned(),
                    ManifestPath::default().key("gpio").key(pad),
                ),
            );
        }
        let functions: BTreeSet<_> = signals
            .signals()
            .iter()
            .map(|s| s.function.as_str())
            .collect();
        let mut coverage = Coverage {
            assigned: assignments.len(),
            stated: 0,
        };
        let mut connected = BTreeMap::new();
        for (ball, pad) in &map.balls {
            let pin = &pins[ball.as_str()];
            let line = pin.node.line;
            let label = pin_label(pin.node, ball);
            // A bare pad is not evidence of the selected mux. Some i.MX
            // pad names are also legal function names.
            let function = match label.split_once('/') {
                Some((prefix, f)) if signals.pad(prefix).is_some() => Some(f),
                None if signals.pad(label).is_none() => Some(label),
                _ => None,
            }
            .filter(|f| functions.contains(f) || *f == "GPIO");
            let Some((expected, path)) = assignments.remove(&pad.to_ascii_uppercase()) else {
                if let Some(f) = function
                    && signals.pad(pad).is_some()
                {
                    lint(
                        dcx,
                        config.lints.unused_function,
                        self.error(
                            Code::UNUSED_FUNCTION,
                            line,
                            format!("{ball} ({pad}) selects {f} but is unassigned"),
                        ),
                    );
                }
                continue;
            };
            let report = |code, msg: String| {
                let mut d = Diagnostic::error(code, format!("{ball} ({pad}, {expected}): {msg}"))
                    .at(path.clone());
                d.labels.push(external(self.path, line));
                d
            };
            if let Some(f) = function {
                coverage.stated += 1;
                if f != expected
                    && !(expected == "GPIO"
                        && f.starts_with("GPIO")
                        && signals
                            .signals()
                            .iter()
                            .any(|s| s.pad == *pad && s.function == f))
                {
                    dcx.emit(report(Code::FUNCTION, format!("symbol selects {f}")));
                }
            }
            if pin.name.starts_with("unconnected-(")
                || pin
                    .node
                    .field("pintype")
                    .is_some_and(|t| t.contains("+no_connect"))
            {
                dcx.emit(report(Code::UNCONNECTED, "unconnected".into()));
                continue;
            }
            if let Some((other, other_path, other_line)) =
                connected.insert(pin.name, (ball, path.clone(), line))
                && !config.lints.allowed_ties.iter().any(|n| n == pin.name)
            {
                let mut d =
                    report(Code::SHORT, format!("tied to {other} on {}", pin.name)).at(other_path);
                d.labels.push(external(self.path, other_line));
                dcx.emit(d);
            }
            if let Some(opposite) = opposite(&expected) {
                for peer in pin.net.children("node") {
                    if peer.field("ref") == pin.node.field("ref") {
                        continue;
                    }
                    let peer_label = pin_label(peer, peer.field("pin").unwrap_or_default());
                    if peer_label.rsplit(['_', '/']).next() == Some(opposite) {
                        let mut d = report(
                            Code::BUS_SWAP,
                            format!("connected to {peer_label} on {}", pin.name),
                        );
                        d.labels.push(external(self.path, peer.line));
                        lint(dcx, config.lints.bus_swap, d);
                    }
                }
            }
        }
        for (pad, (_, path)) in assignments {
            dcx.emit(
                Diagnostic::error(Code::PART, format!("{pad} has no ball in {}", map.package))
                    .at(path),
            );
        }
        coverage
    }
}

fn normalize(part: &str) -> String {
    let part = part.to_ascii_uppercase();
    if part.starts_with("IMX") {
        format!("M{part}")
    } else {
        part
    }
}
fn is_part(value: &str) -> bool {
    let p = normalize(value);
    p.starts_with("STM32MP") || p.starts_with("MIMX")
}
fn pin_label<'a>(node: &'a Node, ball: &str) -> &'a str {
    let s = node.field("pinfunction").unwrap_or_default();
    s.strip_suffix(ball)
        .and_then(|s| s.strip_suffix('_'))
        .unwrap_or(s)
}
fn opposite(function: &str) -> Option<&'static str> {
    match function.rsplit('_').next()? {
        "SCL" => Some("SDA"),
        "SDA" => Some("SCL"),
        "MOSI" => Some("MISO"),
        "MISO" => Some("MOSI"),
        _ => None,
    }
}
fn lint(dcx: &mut DiagCtxt, level: LintLevel, mut d: Diagnostic) {
    match level {
        LintLevel::Allow => return,
        LintLevel::Warn => d.level = Level::Warning,
        LintLevel::Deny => {}
    }
    dcx.emit(d);
}
