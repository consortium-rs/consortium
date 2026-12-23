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

use consortium_cfg::{
    compile_with_diagnostics,
    diag::{DiagCtxt, Level},
    eda,
    source::Origin,
};
use std::path::Path;

const MANIFEST: &str = include_str!("../../../examples/melt-pot/stm32mp25/Consortium.rich.toml");
const NET: &str = include_str!("eda/rich.net");

fn check(src: &str, net: &str, reference: Option<&str>) -> Vec<(String, Level)> {
    let frozen = compile_with_diagnostics(src, Path::new("Consortium.toml")).unwrap();
    let mut dcx = DiagCtxt::default();
    let coverage = eda::check(&frozen, Path::new("rich.net"), Ok(net), reference, &mut dcx);
    if net == NET && src == MANIFEST && reference.is_none() {
        let c = coverage.unwrap();
        assert_eq!((c.assigned, c.stated), (7, 7));
    }
    dcx.diagnostics()
        .iter()
        .map(|d| {
            assert!(
                d.labels
                    .iter()
                    .any(|l| matches!(l.origin, Origin::Manifest(_)))
            );
            assert!(
                d.labels
                    .iter()
                    .any(|l| matches!(l.origin, Origin::External { line: 1.., .. }))
            );
            (d.code.as_str().into(), d.level)
        })
        .collect()
}

#[test]
fn rich_export() {
    assert_eq!(check(MANIFEST, NET, None), vec![]);
    assert_eq!(
        check(
            MANIFEST,
            &NET.replace("PF13/USART6_TX_P2", "PF13_P2"),
            Some("U1")
        ),
        vec![]
    );
}

#[test]
fn single_faults() {
    for (code, net) in [
        ("CFG1101", NET[..NET.len() - 5].to_string()),
        ("CFG1102", NET.replace("STM32MP257FAK3", "STM32MP257FAI3")),
        (
            "CFG1103",
            NET.replace("/TEST_PF13", "unconnected-(U1-PadP2)"),
        ),
        ("CFG1104", NET.replace("PF13/USART6_TX_P2", "USART6_RX_P2")),
        ("CFG1105", NET.replace("/TEST_PF14", "/TEST_PF13")),
        ("CFG1107", NET.replace("PB5_C14", "I2C2_SCL_C14")),
    ] {
        let level = if code == "CFG1107" {
            Level::Warning
        } else {
            Level::Error
        };
        assert_eq!(check(MANIFEST, &net, None), vec![(code.into(), level)]);
    }
    assert_eq!(
        check(MANIFEST, NET, Some("U2")),
        vec![("CFG1101".into(), Level::Error)]
    );
    let wrong = NET.replace("(pin \"P2\")", "(pin \"ZZ1\")");
    assert_eq!(
        check(MANIFEST, &wrong, Some("U1")),
        vec![("CFG1102".into(), Level::Error)]
    );
}

#[test]
fn linux_bus_and_lints() {
    let src = MANIFEST.replace("[peripheral.i2c2]", "[peripheral.i2c2]\npin.scl = \"PB5\"");
    let net = NET.replace("unconnected-(U1-PB5-PadC14)", "/BUS").replace(
        "(name \"/BUS\")",
        "(name \"/BUS\") (node (ref U2) (pin 1) (pinfunction SDA_1))",
    );
    assert_eq!(
        check(&src, &net, None),
        vec![("CFG1106".into(), Level::Warning)]
    );
    assert_eq!(
        check(&format!("{src}\n[lints]\nbus_swap='allow'"), &net, None),
        vec![]
    );
    let tie = NET.replace("/TEST_PF14", "/TEST_PF13");
    assert_eq!(
        check(
            &format!("{MANIFEST}\n[lints]\nallowed_ties=['/TEST_PF13']"),
            &tie,
            None
        ),
        vec![]
    );
}
