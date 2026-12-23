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

use std::process::Command;

fn check() -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_csti"));
    cmd.args([
        "eda",
        "check",
        "--manifest",
        "../../examples/melt-pot/stm32mp25/Consortium.rich.toml",
        "--netlist",
    ]);
    cmd
}

#[test]
fn schematic_needs_export() {
    let out = check()
        .arg("../consortium-cfg/tests/eda/rich.kicad_sch")
        .output()
        .unwrap();
    assert!(!out.status.success());
    let err = String::from_utf8(out.stderr).unwrap();
    assert!(
        err.contains("CFG1101") && err.contains("kicad-cli sch export netlist"),
        "{err}"
    );
}

#[test]
fn json_has_coverage_and_both_locations() {
    for reference in ["U1", "U2"] {
        let out = check()
            .args([
                "../consortium-cfg/tests/eda/rich.net",
                "--format",
                "json",
                "--ref",
                reference,
            ])
            .output()
            .unwrap();
        let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(out.status.success(), reference == "U1");
        if reference == "U1" {
            assert_eq!(
                report["coverage"],
                serde_json::json!({"stated":7,"assigned":7})
            );
        } else {
            let d = &report["diagnostics"][0];
            assert_eq!(d["code"], "CFG1101");
            assert_eq!(d["labels"][0]["path"], "profile.chip");
            assert!(d["labels"][0]["range"]["start"].is_number());
            assert!(d["labels"][1]["line"].is_number());
        }
    }
}
