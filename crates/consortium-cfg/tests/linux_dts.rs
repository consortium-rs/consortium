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

//! BSP integration and snapshot tests against a local Linux source tree.

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicUsize, Ordering},
};

use consortium_cfg::{
    config::Party,
    emit::{
        bsp,
        linux::{self, FRAGMENT_NAME, RenderedDts},
    },
    pipeline::compile_for_linux,
};

#[test]
fn melt_pot_wrappers_compile_with_kernel_includes() {
    let Some(kernel) = std::env::var_os("CONSORTIUM_TEST_KERNEL") else {
        return;
    };
    let kernel = PathBuf::from(kernel);
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/melt-pot");
    let mut errors = Vec::new();
    let mut verified = 0;
    for family in ["imx93", "imx95", "stm32mp25"] {
        for entry in fs::read_dir(root.join(family)).unwrap() {
            let path = entry.unwrap().path();
            if !path
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("Consortium")
                || path.extension().is_none_or(|ext| ext != "toml")
            {
                continue;
            }
            match verify(&path, &kernel) {
                Ok(_) => verified += 1,
                Err(error) => errors.push(format!("{}: {error}", path.display())),
            }
        }
    }
    assert!(
        errors.is_empty(),
        "{} succeeded\n{}",
        verified,
        errors.join("\n")
    );
    assert!(verified > 0);
    eprintln!("Compiled {verified} melt-pot device trees.");
}

#[test]
fn board_fragments_match_snapshots() {
    let Some(kernel) = std::env::var_os("CONSORTIUM_SNAPSHOT_KERNEL") else {
        return;
    };
    let kernel = PathBuf::from(kernel);
    let crate_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let examples = crate_dir.join("../../examples/melt-pot");
    let snapshots = crate_dir.join("tests/snapshots/dts_fragments");
    let update = std::env::var_os("UPDATE_SNAPSHOTS").is_some_and(|flag| flag == "1");
    if update {
        fs::create_dir_all(&snapshots).unwrap();
    }
    for (family, board) in [
        ("imx93", "imx93-11x11-frdm"),
        ("imx95", "imx95-15x15-frdm"),
        ("stm32mp25", "stm32mp257f-dk"),
    ] {
        let manifest = examples.join(family).join("Consortium.toml");
        let dts = verify(&manifest, &kernel).unwrap_or_else(|error| panic!("{board}: {error}"));
        assert_eq!(dts.wrapper_name, format!("{board}-consortium.dts"));
        assert_eq!(
            dts.wrapper,
            format!("#include \"{board}.dts\"\n#include \"{FRAGMENT_NAME}\"\n")
        );
        let snapshot = snapshots.join(format!("{board}.dtsi"));
        if update {
            fs::write(&snapshot, &dts.fragment).unwrap();
        } else {
            let expected = fs::read_to_string(&snapshot)
                .unwrap_or_else(|error| panic!("{}: {error}", snapshot.display()));
            assert!(
                dts.fragment == expected,
                "{} differs from generated DTS; regenerate with UPDATE_SNAPSHOTS=1",
                snapshot.display()
            );
        }
    }
}

fn verify(path: &Path, kernel: &Path) -> Result<RenderedDts, String> {
    let src = fs::read_to_string(path).map_err(|error| error.to_string())?;
    let frozen = compile_for_linux(&src, path, Some(kernel)).map_err(|error| error.to_string())?;
    let cores: Vec<_> = frozen
        .manifest()
        .endpoints
        .keys()
        .filter(|party| matches!(party, Party::Mcore { .. }))
        .map(|party| party.core().to_string())
        .collect();
    let dts = linux::render(&frozen, kernel, &cores, false)
        .map_err(|error| error.to_string())?
        .ok_or("no generated tree")?;
    assert!(!dts.fragment.contains("#include"));
    assert!(!dts.fragment.contains("/dts-v1/"));
    let kernel_files = bsp::kernel_files(&frozen).map_err(|error| error.to_string())?;
    assert!(kernel_files[0].1.contains("CONFIG_UIO_PDRV_GENIRQ=m"));
    compile_wrapper(kernel, &dts)?;
    Ok(dts)
}

#[test]
fn stm32mp257_dtb_drops_mailboxes_added_by_bsp_override() {
    if Command::new("dtc").arg("--version").output().is_err() {
        return;
    }
    let kernel = std::env::temp_dir().join(format!("consortium-m3-stm32-{}", std::process::id()));
    let vendor = kernel.join("arch/arm64/boot/dts/st");
    fs::create_dir_all(&vendor).unwrap();
    fs::write(
        vendor.join("stm32mp257f-dk.dts"),
        r#"/dts-v1/;
#include "soc.dtsi"

&{/remoteproc-m33} {
    mboxes = <&ipcc1 0>;
    mbox-names = "tx";
};
"#,
    )
    .unwrap();
    fs::write(
        vendor.join("soc.dtsi"),
        r#"
#define CK_SCMI_IPCC1 105

/ {
    #address-cells = <2>;
    #size-cells = <2>;
    intc: interrupt-controller {
        interrupt-controller;
        #interrupt-cells = <3>;
        #address-cells = <0>;
    };
    scmi_clk: clocks {
        #clock-cells = <1>;
    };
    ipcc1: mailbox@40490000 {
        compatible = "st,stm32mp1-ipcc";
        reg = <0 0x40490000 0 0x400>;
        clocks = <&scmi_clk CK_SCMI_IPCC1>;
        interrupt-parent = <&intc>;
        interrupts = <0 171 4>;
        #mbox-cells = <1>;
    };
    m33: remoteproc-m33 {
        compatible = "st,stm32mp2-m33";
    };
};
"#,
    )
    .unwrap();
    let manifest = "Consortium.bringup.toml";
    let input = include_str!("../../../examples/melt-pot/stm32mp25/Consortium.bringup.toml");
    let frozen = compile_for_linux(input, Path::new(manifest), Some(&kernel)).unwrap();
    let rendered = linux::render(&frozen, &kernel, &["cm33".into()], true)
        .unwrap()
        .unwrap();
    let dtb = compile_wrapper(&kernel, &rendered).unwrap();
    let decoded = run_dtc(["-I", "dtb", "-O", "dts", "-o", "-", "-"], &dtb).unwrap();
    let dt = consortium_dts::parse_dts(std::str::from_utf8(&decoded).unwrap()).unwrap();
    let tree = consortium_dts::resolve::ResolvedTree::new(&dt);
    let m33 = tree
        .node(&consortium_dts::Reference::path("/remoteproc-m33"))
        .unwrap();
    assert!(m33.properties.iter().any(|p| p.name == "memory-region"));
    assert!(
        !m33.properties
            .iter()
            .any(|p| matches!(p.name.as_str(), "mboxes" | "mbox-names"))
    );
    let ipcc = tree
        .node(&consortium_dts::Reference::path("/mailbox@40490000"))
        .unwrap();
    assert!(ipcc.compatible().contains(&"generic-uio"));
    assert!(ipcc.get_property("#mbox-cells").is_none());
    for name in ["reg", "clocks", "interrupts"] {
        assert!(ipcc.get_property(name).is_some(), "missing {name}");
    }
    fs::remove_dir_all(kernel).unwrap();
}

fn compile_wrapper(kernel: &Path, dts: &RenderedDts) -> Result<Vec<u8>, String> {
    static NEXT_ID: AtomicUsize = AtomicUsize::new(0);
    let dist = std::env::temp_dir().join(format!(
        "consortium-dts-{}-{}",
        std::process::id(),
        NEXT_ID.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir_all(&dist).map_err(|error| error.to_string())?;
    let result = (|| {
        let wrapper = dist.join(&dts.wrapper_name);
        fs::write(&wrapper, &dts.wrapper).map_err(|error| error.to_string())?;
        fs::write(dist.join(FRAGMENT_NAME), &dts.fragment).map_err(|error| error.to_string())?;
        let source =
            linux::preprocess(kernel, dts.vendor, &wrapper).map_err(|error| error.to_string())?;
        run_dtc(
            ["-@", "-I", "dts", "-O", "dtb", "-o", "-", "-"],
            source.as_bytes(),
        )
    })();
    let _ = fs::remove_dir_all(&dist);
    result
}

fn run_dtc<const N: usize>(args: [&str; N], contents: &[u8]) -> Result<Vec<u8>, String> {
    use std::io::Write as _;
    use std::process::Stdio;

    let mut child = Command::new("dtc")
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| error.to_string())?;
    let mut stdin = child.stdin.take().unwrap();
    // Drain stdout while dtc reads its input, even when a compiled tree fills
    // the output pipe.
    let (written, output) = std::thread::scope(|scope| {
        let writer = scope.spawn(move || stdin.write_all(contents));
        let output = child.wait_with_output();
        (writer.join().unwrap(), output)
    });
    let output = output.map_err(|error| error.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned());
    }
    written.map_err(|error| error.to_string())?;
    Ok(output.stdout)
}

#[test]
fn bsp_pinctrl_claims_follow_enabled_consumers_and_report_the_include() {
    use consortium_cfg::ir::{Owner, Reason, ResourceKey};

    let kernel = std::env::temp_dir().join(format!("consortium-m4-bsp-{}", std::process::id()));
    let board = kernel.join("arch/arm64/boot/dts/st");
    fs::create_dir_all(&board).unwrap();
    fs::write(
        board.join("test-board.dts"),
        r#"/dts-v1/;
#include "pins.dtsi"

/ {
    bus {
        sensor {
            pinctrl-0 = <&sensor_pins>;
            status = "okay";
        };
        disabled {
            pinctrl-0 = <&disabled_pins>;
            status = "disabled";
        };
    };
};
"#,
    )
    .unwrap();
    fs::write(
        board.join("pins.dtsi"),
        r#"
#define PIN_NO(port, line) (((port) - 'A') * 0x10 + (line))
#define STM32_PINMUX(port, line, mode) (((PIN_NO(port, line)) << 8) | (mode))
/ {
    pinctrl {
        sensor_pins: sensor {
            pins { pinmux = <STM32_PINMUX('A', 1, 2)>; };
        };
        disabled_pins: disabled {
            pins { pinmux = <0x0202>; };
        };
    };
};
"#,
    )
    .unwrap();
    let input = r#"
[profile]
chip = "stm32mp257fak3"
shared = "./shared"
deploy_root = "/opt/consortium"

[dts]
base = "test-board"

[gpio]
PA2 = { owner = "cm33", mode = "input" }
"#;
    let manifest = Path::new("Consortium.toml");
    let frozen = compile_for_linux(input, manifest, Some(&kernel)).unwrap();
    let pad = frozen
        .ir()
        .resource_id(&ResourceKey::Pad("PA1".into()))
        .unwrap();
    let grant = &frozen.ir()[pad].grants[0];
    assert_eq!(grant.owner, Owner::Bsp);
    assert!(
        matches!(&grant.origin.reason, Reason::Imported { file, line: 6, node }
        if file.ends_with("pins.dtsi") && node == "/bus/sensor")
    );
    let occupied = input.replace("PA2", "PA1");
    let error = compile_for_linux(&occupied, manifest, Some(&kernel))
        .unwrap_err()
        .to_string();
    assert!(
        error.lines().any(|line| line.starts_with("error[CFG0111]")),
        "{error}"
    );
    assert!(error.contains("pins.dtsi:6"), "{error}");
    assert!(error.contains("BSP pinctrl group"), "{error}");
    fs::remove_dir_all(kernel).unwrap();
}
