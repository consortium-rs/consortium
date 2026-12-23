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
    Stage, compile,
    config::VisibleCore,
    diag::DiagCtxt,
    emit::{html, rust, view::View},
    inspect,
    ir::ResourceKey,
};
use std::{fs, path::Path};

#[test]
fn inspect_invalid_manifests() {
    for entry in fs::read_dir("tests/diag").unwrap() {
        let path = entry.unwrap().path().join("Consortium.toml");
        if !path.is_file() {
            continue;
        }
        let src = fs::read_to_string(&path).unwrap();
        let mut dcx = DiagCtxt::default();
        let _ = compile(&src, &path, &mut dcx);
        let inspection = inspect(&src, &path);
        assert_eq!(
            inspection.diagnostics,
            dcx.diagnostics(),
            "{}",
            path.display()
        );
        for view in [View::Clocks, View::Resources, View::Pinout] {
            if let Ok(value) = view.render(&inspection, &src, None) {
                let _ = html::render(&value);
            }
        }
    }
}

#[test]
fn conflict_marks_both_claims() {
    let src = include_str!("diag/cfg0106/Consortium.toml");
    let i = inspect(src, Path::new("Consortium.toml"));
    let grid = View::Resources.render(&i, src, None).unwrap();
    let row = grid["data"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["name"] == "PE4")
        .unwrap();
    let count: usize = row["cells"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["state"] == "error")
        .map(|c| c["grants"].as_array().unwrap().len())
        .sum();
    assert_eq!(count, 2);
}

fn snapshot(name: &str, body: &str) {
    let path = Path::new("tests/snapshots/views").join(name);
    if std::env::var_os("UPDATE_VIEWS").is_some() {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, body).unwrap();
    }
    let expected = fs::read_to_string(&path).unwrap();
    if name.ends_with(".json") {
        let parse = |text: &str| serde_json::from_str::<serde_json::Value>(text).unwrap();
        assert!(parse(&expected) == parse(body), "changed {name}");
    } else {
        assert_eq!(expected, body, "changed {name}");
    }
}

#[test]
fn rich_views() {
    for chip in ["imx93", "imx95", "stm32mp25"] {
        let path = format!("../../examples/melt-pot/{chip}/Consortium.rich.toml");
        let src = fs::read_to_string(&path).unwrap();
        let i = inspect(&src, Path::new(&path));
        assert_eq!(i.stage, Stage::Frozen, "{:?}", i.diagnostics);
        for view in [View::Clocks, View::Resources, View::Pinout] {
            let json = view.render(&i, &src, None).unwrap();
            let data = &json["data"];
            let name = json["view"].as_str().unwrap();
            match view {
                View::Clocks => {
                    let nodes = data["nodes"].as_array().unwrap();
                    for n in nodes {
                        assert!(
                            n["parent"].is_null() || nodes.iter().any(|p| p["name"] == n["parent"])
                        );
                    }
                }
                View::Pinout => {
                    let balls = data["balls"].as_array().unwrap();
                    for r in i.ir.as_ref().unwrap().resources() {
                        if let ResourceKey::Pad(pad) = &r.key {
                            assert_eq!(
                                balls
                                    .iter()
                                    .filter(|b| b["pad"] == *pad
                                        && b["assignments"].as_array().unwrap().len() == 1)
                                    .count(),
                                1,
                                "{chip} {pad}"
                            );
                        }
                    }
                }
                View::Resources => assert!(data["rows"].as_array().unwrap().len() > 100),
            }
            snapshot(&format!("{chip}-{name}.json"), &format!("{json}\n"));
        }
    }
}

#[test]
fn dedicated_pins_are_claimed_without_firmware_pin_configuration() {
    let src = r#"
[profile]
chip = "stm32mp257fak3"
shared = "./shared"
deploy_root = "/opt/consortium"

[endpoints]
cm33 = "./mcu"

[peripheral.ucpd1]
owner = "cm33"
pin.cc1 = "UCPD1_CC1"
pin.cc2 = "UCPD1_CC2"

[peripheral.lvds]
owner = "cm33"
pin.1_d0p = "LVDS1_D0P"
"#;
    let path = Path::new("Consortium.toml");
    let inspection = inspect(src, path);
    assert_eq!(
        inspection.stage,
        Stage::Frozen,
        "{:?}",
        inspection.diagnostics
    );
    let view = View::Pinout.render(&inspection, src, None).unwrap();
    let balls = view["data"]["balls"].as_array().unwrap();
    for (ball, function, peripheral) in [
        ("AB18", "UCPD1_CC1", "UCPD1"),
        ("AA19", "UCPD1_CC2", "UCPD1"),
        ("G2", "LVDS1_D0P", "LVDS"),
    ] {
        let entry = balls.iter().find(|entry| entry["ball"] == ball).unwrap();
        assert_eq!(entry["pad"], function);
        assert_eq!(entry["kind"], "dedicated");
        assert_eq!(entry["functions"], serde_json::json!([function]));
        assert_eq!(entry["peripherals"], serde_json::json!([peripheral]));
        assert_eq!(entry["assignments"][0]["owner"], "cm33");
        assert_eq!(entry["assignments"][0]["function"], function);
    }

    let mut dcx = DiagCtxt::default();
    let frozen = compile(src, path, &mut dcx).unwrap_or_else(|_| panic!("{:?}", dcx.diagnostics()));
    let output = rust::initialize(
        frozen.analyses().unwrap(),
        "cm33".parse::<VisibleCore>().unwrap(),
        &syn::parse_quote!(shared),
    )
    .to_string();
    assert!(output.contains("UCPD1"));
    assert!(output.contains("LVDS"));
    assert!(!output.contains("assign_pins"));
}

#[test]
fn html_escapes_user_data() {
    let html = html::render(&serde_json::json!({"name":"</script><img>"}));
    assert!(!html.contains("</script><img>"));
    snapshot(
        "shell.html",
        &format!("{}</html>\n", html.split("<script").next().unwrap()),
    );
}

#[test]
fn freeze_conflict_keeps_generated_claims() {
    let src = include_str!("diag/cfg0701/Consortium.toml");
    let i = inspect(src, Path::new("Consortium.toml"));
    assert_eq!(i.stage, Stage::Frozen);
    let grid = View::Resources.render(&i, src, None).unwrap();
    let row = grid["data"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["name"] == "TIM2")
        .unwrap();
    assert_eq!(
        row["cells"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|c| c["state"] == "error")
            .count(),
        2
    );
}

#[test]
fn short_chip_lists_packages() {
    let src = "[profile]\nchip='mimx9352'\nshared='./shared'\ndeploy_root='/opt/test'";
    let i = inspect(src, Path::new("Consortium.toml"));
    let message = View::Pinout.render(&i, src, None).unwrap_err();
    assert!(message.contains("FCBGA306-11x11"), "{message}");
}

#[test]
fn paths_keep_dotted_keys_and_numeric_indices() {
    let path = consortium_cfg::source::ManifestPath::default()
        .key("a.b")
        .index(2);
    assert_eq!(serde_json::json!(path), serde_json::json!(["a.b", 2]));
}

#[test]
fn resolution_error_retains_unreachable_claim() {
    let src = include_str!("diag/cfg0102/Consortium.toml");
    let i = inspect(src, Path::new("Consortium.toml"));
    assert_eq!(i.stage, Stage::Resolved);
    let grid = View::Resources.render(&i, src, None).unwrap();
    let data = &grid["data"];
    let col = data["columns"]
        .as_array()
        .unwrap()
        .iter()
        .position(|v| v == "cm33")
        .unwrap();
    let row = data["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["name"] == "I2C3")
        .unwrap();
    assert_eq!(row["cells"][col]["state"], "error");
}

#[test]
fn board_locations_are_relative() {
    let path = Path::new("tests/diag/cfg0809/Consortium.toml");
    let linux = path.parent().unwrap().join("linux").canonicalize().unwrap();
    let src = fs::read_to_string(path).unwrap();
    for src in [&src, &src.replace("32_000_000", "40_000_000")] {
        let i = consortium_cfg::pipeline::inspect_for_linux(src, path, Some(&linux));
        let view = View::Clocks
            .render(&i, src, Some(&linux))
            .unwrap()
            .to_string();
        assert!(!view.contains(linux.to_str().unwrap()));
        assert!(
            view.contains("arch/arm64/boot/dts/st/test-clock-board.dtsi"),
            "{view}"
        );
    }
}
