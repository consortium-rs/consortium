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

mod example_projects;
use std::path::Path;

use consortium_cfg::{
    compile,
    config::VisibleCore,
    diag::{DiagCtxt, Level},
    ir::{Function, Owner, PlatformUser, Reason, ResourceInfo, ResourceKey, WindowSide},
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
fn imx93_secure_stage_checks_implied_gpio_and_accepts_same_owner_blocks() {
    let manifest = r#"
[profile]
chip = "mimx9352"
shared = "./shared"
deploy_root = "/opt/consortium"

[endpoints]
cm33 = "./mcu"

[peripheral.adc1]
owner = "cm33"

[peripheral.trgmux]
owner = "cm33"

[gpio.GPIO_IO00]
owner = "cm33"
mode = "input"
"#;
    let manifest_path = Path::new("Consortium.toml");
    let frozen = compile(manifest, manifest_path, &mut DiagCtxt::default()).unwrap();
    assert!(frozen.diagnostics().iter().any(|diag| {
        diag.level == Level::Warning
            && diag.code.as_str() == "CFG0113"
            && diag.message.contains("WAKEUPMIX")
            && diag.message.contains("GPIO2")
    }));

    let opted_out = format!(
        "{manifest}\n[remoteproc.cm33]\nsecure_stage = false\n[peripheral.npu]\nowner = \"cm33\""
    );
    let frozen = compile(&opted_out, manifest_path, &mut DiagCtxt::default()).unwrap();
    assert!(
        frozen
            .diagnostics()
            .iter()
            .all(|diag| diag.code.as_str() != "CFG0113")
    );
    assert!(
        frozen
            .ir()
            .functions()
            .iter()
            .all(|function| !matches!(function, Function::SecureStage { .. }))
    );
}

#[test]
fn scmi_reserves_mu5_and_nested_smt_buffers_without_ipc() {
    for chip in ["mimx9596xvt", "mimx95294avzxn", "mimx9375xxvzx"] {
        let source = format!(
            r#"
[profile]
chip = "{chip}"
shared = "./shared"
deploy_root = "/opt/consortium"
"#
        );
        let mut dcx = DiagCtxt::default();
        let frozen = compile(&source, Path::new("Consortium.toml"), &mut dcx).unwrap();
        let ir = frozen.ir();
        assert!(ir.verify());
        let [
            Function::ScmiAgent {
                core,
                window,
                channels,
                ..
            },
        ] = ir.functions()
        else {
            panic!("{chip}: expected one platform agent");
        };
        assert_eq!(core.to_string(), "cm7");
        assert_eq!(
            ir[*window].key,
            ResourceKey::DoorbellWindow {
                block: "MU5".into(),
                side: WindowSide::A,
            }
        );
        assert_eq!(channels.len(), 3);
        for (db, &(line, buffer)) in channels.iter().enumerate() {
            assert_eq!(
                ir[line].key,
                ResourceKey::DoorbellChannel {
                    block: "MU5".into(),
                    chan: db as u32,
                }
            );
            assert!(matches!(
                ir[buffer].info,
                ResourceInfo::SharedMemory(memory)
                    if memory.base == 0x0461_1000 + db as u32 * 0x80 && memory.length == 0x80
            ));
        }
        let ids = std::iter::once(*window)
            .chain(channels.iter().flat_map(|&(line, buffer)| [line, buffer]));
        for id in ids {
            let resource = &ir[id];
            let [grant] = resource.grants.as_slice() else {
                panic!("expected one grant for {}", resource.key);
            };
            assert_eq!(grant.owner, Owner::Platform(PlatformUser::ScmiAgent));
            assert_eq!(
                grant.origin.reason,
                Reason::Generated {
                    by: PlatformUser::ScmiAgent,
                },
            );
        }
    }
}

/// Freeze a CM7 manifest with one reserved firmware RAM window.
fn freeze_with_cm7_ram(chip: &str, origin: u32) -> (bool, DiagCtxt) {
    let source = format!(
        r#"
[profile]
chip = "{chip}"
shared = "./shared"
deploy_root = "/opt/consortium"

[endpoints]
cm7 = "./mcu"

[remoteproc.cm7.ram]
origin = {origin:#010x}
length = 0x1000
"#
    );
    let mut dcx = DiagCtxt::default();
    let legalized = parse(&source, Path::new("Consortium.toml"), &mut dcx)
        .unwrap()
        .resolve(&mut dcx)
        .unwrap()
        .legalize(&mut dcx)
        .unwrap();
    let rejected = legalized.freeze(&mut dcx).is_err();
    (rejected, dcx)
}

/// Remoteproc origins are CPU addresses, so the SMT buffers (canonical
/// `0x04611000` in the record) are compared through the peripheral aliases: the
/// M7 reaches MU5's SRAM at `0x44611000` non-secure and `0x54611000` secure.
#[test]
fn freeze_rejects_a_firmware_reservation_over_an_smt_buffer() {
    for chip in ["mimx9596xvt", "mimx95294avzxn", "mimx9375xxvzx"] {
        for origin in [0x4461_1000, 0x5461_1000] {
            let (rejected, dcx) = freeze_with_cm7_ram(chip, origin);
            assert!(rejected, "{chip} {origin:#x}");
            let [diagnostic] = dcx.diagnostics() else {
                panic!("expected one SCMI conflict, got {:?}", dcx.diagnostics());
            };
            assert_eq!(diagnostic.code.as_str(), "CFG0702");
            assert!(
                diagnostic.message.contains("canonical 0x04611000"),
                "{}",
                diagnostic.message
            );
            assert_eq!(diagnostic.labels.len(), 1);
        }
        // The canonical value is not an M7 address, so a window there leaves
        // the mailbox alone.
        let (_, dcx) = freeze_with_cm7_ram(chip, 0x0461_1000);
        assert!(
            !dcx.diagnostics()
                .iter()
                .any(|d| d.code.as_str() == "CFG0702"),
            "{chip}: {:?}",
            dcx.diagnostics()
        );
    }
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
        let diagnostic = dcx
            .diagnostics()
            .iter()
            .find(|diagnostic| diagnostic.level == consortium_cfg::diag::Level::Error)
            .unwrap();
        assert_eq!(diagnostic.code.as_str(), code);
        assert_eq!(diagnostic.labels.len(), 2);
    }
}

#[test]
fn time_driver_rejects_booleans() {
    let manifest = include_str!("diag/cfg0701/Consortium.toml");
    for (value, message) in [
        ("true", "Omit the key"),
        ("false", "Use `systick` (SUP-D5)"),
    ] {
        let manifest = manifest.replace("\"tim2\"", value);
        let mut dcx = DiagCtxt::default();
        assert!(parse(&manifest, Path::new("Consortium.toml"), &mut dcx).is_err());
        let diagnostic = &dcx.diagnostics()[0];
        assert_eq!(diagnostic.code.as_str(), "CFG0001");
        assert!(diagnostic.message.contains(message), "{diagnostic:?}");
    }
}

#[test]
fn explicit_default_reserves_the_timer_for_the_core_that_can_reach_it() {
    let manifest = include_str!("configs/stm32mp257/Consortium.toml")
        .replace("[profile]", "[profile]\ntime_driver = \"tim2\"");
    let mut dcx = DiagCtxt::default();
    let frozen = compile(&manifest, Path::new("Consortium.toml"), &mut dcx).unwrap();
    let timers: Vec<_> = frozen
        .ir()
        .functions()
        .iter()
        .filter_map(|function| match function {
            Function::TimeDriver { core, timer, .. } => Some((core.to_string(), *timer)),
            _ => None,
        })
        .collect();
    let [(systick, None), (core, Some(timer))] = timers.as_slice() else {
        panic!("expected a timer claim and a SysTick driver, got {timers:?}");
    };
    assert_eq!(core, "cm33");
    assert_eq!(
        frozen.ir()[*timer].key,
        ResourceKey::Peripheral("TIM2".into())
    );
    // The CM0+ reaches no supported timer and falls back to its SysTick (SUP-D5).
    assert_eq!(systick, "cm0p");
    assert!(dcx.diagnostics().iter().any(|diagnostic| {
        diagnostic.level == Level::Note
            && diagnostic
                .message
                .contains("cm0p has no supported time-driver timer, so its SysTick")
    }));
}

#[test]
fn systick_backs_every_controller_core_and_claims_nothing() {
    let manifest = include_str!("configs/stm32mp257/Consortium.toml")
        .replace("[profile]", "[profile]\ntime_driver = \"systick\"");
    let mut dcx = DiagCtxt::default();
    let frozen = compile(&manifest, Path::new("Consortium.toml"), &mut dcx).unwrap();
    let drivers: Vec<_> = frozen
        .ir()
        .functions()
        .iter()
        .filter_map(|function| match function {
            Function::TimeDriver { core, timer, .. } => Some((core.to_string(), *timer)),
            _ => None,
        })
        .collect();
    assert_eq!(
        drivers,
        [("cm0p".to_string(), None), ("cm33".to_string(), None)]
    );
    assert!(
        !frozen
            .ir()
            .resources()
            .iter()
            .any(|resource| { resource.key == ResourceKey::Peripheral("TIM2".into()) })
    );
    // Each SysTick core is kept awake, and the lint says so once per core.
    let warned: Vec<_> = dcx
        .diagnostics()
        .iter()
        .filter(|diagnostic| diagnostic.code.as_str() == "CFG0901")
        .map(|diagnostic| (diagnostic.level, diagnostic.message.clone()))
        .collect();
    assert_eq!(warned.len(), 2, "{warned:?}");
    for (core, (level, message)) in ["cm0p", "cm33"].iter().zip(&warned) {
        assert_eq!(*level, Level::Warning);
        assert!(
            message.contains(&format!("{core} never sleeps")),
            "{message}"
        );
    }
}

#[test]
fn systick_never_sleeps_lint_respects_the_manifest_level() {
    let manifest = include_str!("configs/stm32mp257/Consortium.toml")
        .replace("[profile]", "[profile]\ntime_driver = \"systick\"");
    for (setting, level) in [
        ("", Some(Level::Warning)),
        ("\n[lints]\nsystick_never_sleeps = \"allow\"\n", None),
        (
            "\n[lints]\nsystick_never_sleeps = \"deny\"\n",
            Some(Level::Error),
        ),
    ] {
        let mut dcx = DiagCtxt::default();
        let source = format!("{manifest}{setting}");
        let result = compile(&source, Path::new("Consortium.toml"), &mut dcx);
        assert_eq!(result.is_err(), level == Some(Level::Error), "{setting}");
        let found = dcx
            .diagnostics()
            .iter()
            .find(|diagnostic| diagnostic.message.contains("(systick_never_sleeps)"))
            .map(|diagnostic| diagnostic.level);
        assert_eq!(found, level, "{setting}");
    }
}

#[test]
fn narrow_time_driver_lint_respects_the_manifest_level() {
    let manifest = include_str!("diag/cfg0901/Consortium.toml").replace("tim5", "tim3");
    for (setting, level) in [
        ("", Some(Level::Warning)),
        ("\n[lints]\nnarrow_time_driver = \"allow\"\n", None),
        (
            "\n[lints]\nnarrow_time_driver = \"deny\"\n",
            Some(Level::Error),
        ),
    ] {
        let mut dcx = DiagCtxt::default();
        let source = format!("{manifest}{setting}");
        assert!(compile(&source, Path::new("Consortium.toml"), &mut dcx).is_err());
        assert!(dcx.diagnostics().iter().any(|diagnostic| {
            diagnostic.level == Level::Error
                && diagnostic
                    .message
                    .contains("until TIM3 is validated on hardware")
        }));
        assert_eq!(
            dcx.diagnostics()
                .iter()
                .find(|diagnostic| diagnostic.message.contains("narrow_time_driver"))
                .map(|diagnostic| diagnostic.level),
            level
        );
    }
}

#[test]
fn manifest_ir_matches_snapshots() {
    use std::{fmt::Write as _, fs, path::PathBuf};

    fn manifests(dir: &Path) -> Vec<PathBuf> {
        let mut entries: Vec<_> = fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| {
                path.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with("Consortium")
                    && path.extension().is_some_and(|ext| ext == "toml")
            })
            .collect();
        entries.sort();
        entries
    }

    let crate_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut cases: Vec<_> = manifests(crate_dir)
        .into_iter()
        .map(|input| ("cfg", input))
        .collect();
    cases.extend(example_projects::manifests());

    let snapshots = crate_dir.join("tests/snapshots/ir");
    let update = std::env::var_os("UPDATE_SNAPSHOTS").is_some_and(|flag| flag == "1");
    if update {
        fs::create_dir_all(&snapshots).unwrap();
    }
    assert!(!cases.is_empty());
    for (family, input) in cases {
        let source = fs::read_to_string(&input).unwrap();
        let frozen = consortium_cfg::compile_with_diagnostics(&source, &input)
            .unwrap_or_else(|error| panic!("{}: {error}", input.display()));
        let ir = frozen.ir();
        assert!(ir.verify());
        let mut snapshot = format!(
            "{} {:?}\n\nresources\n",
            ir.target().chip,
            ir.target().family
        );
        for (index, resource) in ir.resources().iter().enumerate() {
            writeln!(snapshot, "{index}: {:?} {:?}", resource.key, resource.info).unwrap();
            for grant in &resource.grants {
                writeln!(
                    snapshot,
                    "  {:?} {:?} {} {:?}",
                    grant.owner, grant.access, grant.origin.path, grant.origin.reason
                )
                .unwrap();
            }
        }
        snapshot.push_str("\nfunctions\n");
        for function in ir.functions() {
            writeln!(snapshot, "{function:?}").unwrap();
        }
        // `.ls-lint.yml` requires snake_case snapshot names.
        let stem = if family == "cfg" {
            input
                .file_stem()
                .unwrap()
                .to_string_lossy()
                .to_lowercase()
                .replace('.', "_")
        } else {
            let path = input
                .strip_prefix(crate_dir.join("../../examples").join(family))
                .unwrap();
            path.parent()
                .unwrap()
                .to_string_lossy()
                .replace(['/', '\\', '-'], "_")
        };
        let path = snapshots.join(format!("{family}_{stem}.snap"));
        if update {
            fs::write(&path, snapshot).unwrap();
        } else {
            let expected = fs::read_to_string(&path)
                .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
            assert!(
                expected == snapshot,
                "IR changed for {}. Regenerate with UPDATE_SNAPSHOTS=1",
                path.display()
            );
        }
    }
}

#[test]
fn m4_resolves_configured_pins_devices_and_per_pin_ownership() {
    use consortium_cfg::{
        config::pin::{Bias, Speed},
        ir::{DeviceKind, ResourceInfo, Select},
    };
    let source = r#"
[profile]
chip = "stm32mp257fak3"
shared = "./shared"
deploy_root = "/opt/consortium"

[peripheral.spi1]
owner = "cm33"
pin.sck = { pad = "PD11", speed = "high", bias = "pull-down" }

[peripheral.spi1.device.imu]
cs = { pin = "PA1" }
mode = 3
bit_order = "lsb"
frequency = 8000000

[peripheral.tim3]
owner = "cm33"
function = "capture"

[gpio]
PA2 = { owner = "ap", name = "push_button", active = "low", bias = "pull-up", use.key = { code = "KEY_ESC", debounce = 20 } }
PA3 = { owner = "cm33", mode = "output", initial = "inactive" }

[lints]
suspend_unsupported = "allow"
"#;
    let frozen =
        consortium_cfg::compile_with_diagnostics(source, Path::new("Consortium.toml")).unwrap();
    let ir = frozen.ir();
    let sck = ir.resource_id(&ResourceKey::Pad("PD11".into())).unwrap();
    assert!(matches!(
        ir[sck].info,
        ResourceInfo::Pad { electrical, .. }
            if electrical.speed == Some(Speed::High) && electrical.bias == Some(Bias::PullDown)
    ));
    let spi = ir
        .functions()
        .iter()
        .find_map(|function| match function {
            Function::Driver(driver) if driver.name == "spi1" => Some(driver),
            _ => None,
        })
        .unwrap();
    let DeviceKind::Spi {
        cs: Select::Gpio(cs),
        mode: 3,
        ..
    } = &spi.devices[0].kind
    else {
        panic!("SPI chip select and mode were not resolved");
    };
    assert_eq!(ir[*cs].key, ResourceKey::GpioPin("PA1".into()));
    let exti = ir
        .resource_id(&ResourceKey::ExtiLine {
            controller: 1,
            line: 2,
        })
        .unwrap();
    assert_eq!(ir[exti].grants[0].owner, Owner::Core(VisibleCore::Ap));
    let port = ir
        .resource_id(&ResourceKey::GpioPort("GPIOA".into()))
        .unwrap();
    assert!(
        ir[port]
            .grants
            .iter()
            .any(|grant| grant.owner == Owner::Core(VisibleCore::Ap))
    );
    assert!(
        ir[port]
            .grants
            .iter()
            .any(|grant| grant.owner == Owner::Core("cm33".parse().unwrap()))
    );
    assert!(
        frozen
            .diagnostics()
            .iter()
            .all(|diag| diag.code.as_str() != "CFG0113")
    );
    assert!(ir.verify());
    let source = source.replace(
        "suspend_unsupported = \"allow\"",
        "suspend_unsupported = \"warn\"",
    );
    let frozen =
        consortium_cfg::compile_with_diagnostics(&source, Path::new("Consortium.toml")).unwrap();
    assert!(
        frozen
            .diagnostics()
            .iter()
            .any(|diag| diag.code.as_str() == "CFG0113"
                && diag.level == consortium_cfg::diag::Level::Warning)
    );
}
