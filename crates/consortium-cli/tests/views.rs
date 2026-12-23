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

fn emit(manifest: &str, view: &str, format: &str) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_csti"))
        .args([
            "check",
            "--manifest",
            manifest,
            "--emit",
            view,
            "--format",
            format,
        ])
        .output()
        .unwrap()
}

#[test]
fn offline_pages_and_json() {
    for chip in ["imx93", "imx95", "stm32mp25"] {
        let manifest = format!("../../examples/melt-pot/{chip}/Consortium.rich.toml");
        for view in ["clocks", "resources", "pinout"] {
            let output = emit(&manifest, view, "json");
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
            assert_eq!(report["stage"], "frozen");
            assert_eq!(report["view"], view);
            let page = emit(&manifest, view, "html");
            assert!(page.status.success());
            let html = String::from_utf8(page.stdout).unwrap();
            assert!(html.contains("type=module"));
            let data = html
                .split_once("type=application/json>")
                .unwrap()
                .1
                .split_once("</script>")
                .unwrap()
                .0;
            assert_eq!(
                serde_json::from_str::<serde_json::Value>(data).unwrap(),
                report
            );
        }
    }
}

#[test]
fn invalid_manifest_prints_report_and_fails() {
    let out = emit(
        "../consortium-cfg/tests/diag/cfg0106/Consortium.toml",
        "resources",
        "json",
    );
    assert!(!out.status.success());
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(json["diagnostics"][0]["code"], "CFG0106");
    assert_eq!(json["stage"], "frozen");
    assert!(json["data"]["rows"].is_array());
}
