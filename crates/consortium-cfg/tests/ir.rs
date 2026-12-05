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

use std::path::Path;

use consortium_cfg::{
    compile,
    config::VisibleCore,
    diag::DiagCtxt,
    ir::{Function, Owner, PlatformUser, ResourceKey, WindowSide},
    parse,
    target::Family,
};

#[test]
fn freezes_sorted_resources_and_remaps_function_references() {
    let manifest = include_str!("configs/imx95/Consortium.toml");
    let mut dcx = DiagCtxt::default();
    let frozen = parse(manifest, Path::new("Consortium.toml"), &mut dcx)
        .unwrap()
        .resolve(&mut dcx)
        .unwrap()
        .legalize(&mut dcx)
        .unwrap()
        .freeze(&mut dcx)
        .unwrap();
    let ir = frozen.ir();
    assert!(ir.verify());
    assert_eq!(ir.target().family, Family::Imx95);

    let channel = ir
        .functions()
        .iter()
        .find_map(|function| match function {
            Function::IpcChannel(channel) if channel.name == "lp" => Some(channel),
            _ => None,
        })
        .unwrap();
    let [linux, cm7] = &channel.endpoints;
    let window = ir.resource_id(&ResourceKey::DoorbellWindow {
        block: "MU8".into(),
        side: WindowSide::A,
    });
    assert_eq!(Some(linux.window), window);
    assert_ne!(linux.window, cm7.window);
    assert!(linux.ack.is_some());
    assert!(cm7.ack.is_some());
    assert!(
        ir[linux.data]
            .grants
            .iter()
            .any(|grant| grant.owner == Owner::Core(VisibleCore::Ap))
    );
    assert_eq!(ir[channel.memory].grants.len(), 2);

    let timer = ir
        .resource_id(&ResourceKey::Peripheral("LPIT1".into()))
        .unwrap();
    assert_eq!(
        ir[timer].grants[0].owner,
        Owner::Platform(PlatformUser::TimeDriver)
    );
}

#[test]
fn freeze_reports_both_origins_of_conflicting_claims() {
    let cases = [
        ("CFG0106", include_str!("diag/cfg0106/Consortium.toml")),
        ("CFG0205", include_str!("diag/cfg0205/Consortium.toml")),
        ("CFG0404", include_str!("diag/cfg0404/Consortium.toml")),
        ("CFG0606", include_str!("diag/cfg0606/Consortium.toml")),
        ("CFG0701", include_str!("diag/cfg0701/Consortium.toml")),
    ];
    for (code, manifest) in cases {
        let mut dcx = DiagCtxt::default();
        let legalized = parse(manifest, Path::new("Consortium.toml"), &mut dcx)
            .unwrap()
            .resolve(&mut dcx)
            .unwrap()
            .legalize(&mut dcx)
            .unwrap();
        assert!(legalized.freeze(&mut dcx).is_err(), "{code}");
        let diagnostic = &dcx.diagnostics()[0];
        assert_eq!(diagnostic.code.as_str(), code);
        assert_eq!(diagnostic.labels.len(), 2);
    }
}

#[test]
fn disabling_the_time_driver_leaves_its_timer_available() {
    let manifest = include_str!("diag/cfg0701/Consortium.toml")
        .replace("time_driver = true", "time_driver = false");
    let mut dcx = DiagCtxt::default();
    let frozen = compile(&manifest, Path::new("Consortium.toml"), &mut dcx).unwrap();
    assert!(
        frozen
            .ir()
            .functions()
            .iter()
            .all(|function| !matches!(function, Function::TimeDriver { .. }))
    );
}
