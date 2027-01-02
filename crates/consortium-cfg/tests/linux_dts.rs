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

mod example_projects;

#[test]
fn example_wrappers_compile_with_kernel_includes() {
    let Some(kernel) = std::env::var_os("CONSORTIUM_TEST_KERNEL") else {
        return;
    };
    let kernel = PathBuf::from(kernel);
    let mut errors = Vec::new();
    let mut verified = 0;
    for (_, path) in example_projects::manifests() {
        match verify(&path, &kernel) {
            Ok(_) => verified += 1,
            Err(error) => errors.push(format!("{}: {error}", path.display())),
        }
    }
    assert!(
        errors.is_empty(),
        "{} succeeded\n{}",
        verified,
        errors.join("\n")
    );
    assert!(verified > 0);
    eprintln!("Compiled {verified} example device trees.");
}

#[test]
fn board_fragments_match_snapshots() {
    let Some(kernel) = std::env::var_os("CONSORTIUM_SNAPSHOT_KERNEL") else {
        return;
    };
    let kernel = PathBuf::from(kernel);
    let crate_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let examples = crate_dir.join("../../examples");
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
        let manifest = examples.join(family).join("melt-pot/Consortium.toml");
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
    // RPMsg-only projects use kernel drivers and have no UIO node.
    if dts.fragment.contains("generic-uio") {
        assert!(kernel_files[0].1.contains("CONFIG_UIO_PDRV_GENIRQ=m"));
    }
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
    let input = include_str!("../../../examples/stm32mp25/hil/bringup/Consortium.toml");
    let frozen = compile_for_linux(input, Path::new(manifest), Some(&kernel)).unwrap();
    let rendered = linux::render(&frozen, &kernel, &["cm33".into()], true)
        .unwrap()
        .unwrap();
    let dtb = compile_wrapper(&kernel, &rendered).unwrap();
    let decoded = run_dtc(["-I", "dtb", "-O", "dts", "-o", "-", "-"], &dtb).unwrap();
    let dt = consortium_cfg::dts::parse_dts(std::str::from_utf8(&decoded).unwrap()).unwrap();
    let tree = consortium_cfg::dts::resolve::ResolvedTree::new(&dt);
    let m33 = tree
        .node(&consortium_cfg::dts::Reference::path("/remoteproc-m33"))
        .unwrap();
    assert!(m33.properties.iter().any(|p| p.name == "memory-region"));
    assert!(
        !m33.properties
            .iter()
            .any(|p| matches!(p.name.as_str(), "mboxes" | "mbox-names"))
    );
    let ipcc = tree
        .node(&consortium_cfg::dts::Reference::path("/mailbox@40490000"))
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

#[test]
fn handing_a_controller_to_firmware_releases_only_its_own_pinctrl_claim() {
    let kernel = std::env::temp_dir().join(format!("consortium-handoff-{}", std::process::id()));
    let vendor = kernel.join("arch/arm64/boot/dts/st");
    fs::create_dir_all(&vendor).unwrap();
    let path = vendor.join("handoff.dts");
    let board = r#"/dts-v1/;
/ {
    #address-cells = <2>;
    #size-cells = <1>;
    pads: pins { pinmux = <0x5009 0x5209>; };
    bus {
        #address-cells = <1>;
        #size-cells = <1>;
        ranges = <0 0 0x40000000 0x10000000>;
        i2c2: i2c@130000 {
            compatible = "st,stm32mp25-i2c";
            reg = <0x130000 0x400>;
            pinctrl-names = "default";
            pinctrl-0 = <&pads>;
        };
        other { status = "disabled"; pinctrl-0 = <&pads>; };
    };
};
"#;
    fs::write(&path, board).unwrap();
    let input = r#"
[profile]
chip = "stm32mp257fak3"
shared = "./shared"
deploy_root = "/opt/consortium"
[dts]
base = "handoff"
[peripheral.i2c2]
owner = "cm33"
pin.sda = "PF0"
pin.scl = "PF2"
"#;
    let dts = render_ownership(input, &kernel);
    assert!(dts.fragment.contains("&i2c2"));
    assert!(dts.fragment.contains(r#"status = "disabled""#));
    assert!(dts.fragment.contains("/delete-property/ pinctrl-0;"));
    fs::write(&path, board.replace("disabled", "okay")).unwrap();
    let error = compile_for_linux(input, Path::new("Consortium.toml"), Some(&kernel))
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("CFG0111") && error.contains("/bus/other"),
        "{error}"
    );
    fs::remove_dir_all(kernel).unwrap();
}

const OWNERSHIP_MANIFEST: &str = r#"
[profile]
chip = "stm32mp257fak3"
shared = "./shared"
deploy_root = "/opt/consortium"

[dts]
base = "ownership-board"

[peripheral.i2c1]
owner = "cm33"

[peripheral.hpdma1_channel0]
owner = "cm33"

[gpio]
PA0 = { owner = "ap", name = "alarm", active = "low", bias = "pull-up", use.key = { code = "BTN_0", debounce = 20 } }
PA1 = { owner = "ap", name = "status", mode = "output", initial = "active", speed = "medium", use.led = {} }
PA3 = { owner = "ap", name = "spare" }
PA4 = { owner = "cm33", mode = "input" }
"#;

#[test]
fn stm32_ownership_fragment_matches_snapshot() {
    let kernel = std::env::temp_dir().join(format!("consortium-ownership-{}", std::process::id()));
    let vendor = kernel.join("arch/arm64/boot/dts/st");
    let headers = kernel.join("include/dt-bindings/input");
    fs::create_dir_all(&vendor).unwrap();
    fs::create_dir_all(&headers).unwrap();
    fs::write(headers.join("input.h"), "#define BTN_0 0x100\n").unwrap();
    fs::write(
        vendor.join("ownership-board.dts"),
        r#"/dts-v1/;

/ {
    #address-cells = <2>;
    #size-cells = <1>;

    soc {
        #address-cells = <1>;
        #size-cells = <1>;
        ranges = <0 0 0x40000000 0x10000000>;

        i2c@120000 {
            compatible = "st,stm32mp25-i2c";
            reg = <0x120000 0x400>;
        };

        dma: dma-controller@400000 {
            compatible = "st,stm32mp25-dma3";
            reg = <0x400000 0x1000>;
            #dma-cells = <3>;
            dma-channels = <16>;
            dma-channel-mask = <0xff>;
        };

        pinctrl@4240000 {
            compatible = "st,stm32mp257-pinctrl";
            reg = <0x4240000 0x400>;
            #address-cells = <1>;
            #size-cells = <1>;
            ranges = <0 0x4240000 0x400>;

            gpioa: gpio@0 {
                reg = <0 0x400>;
                gpio-controller;
                #gpio-cells = <2>;
                st,bank-name = "GPIOA";
                gpio-line-names = "", "", "board", "", "other";
                gpio-reserved-ranges = <5 2>;
            };
        };
    };
};
"#,
    )
    .unwrap();
    let dts = render_ownership(OWNERSHIP_MANIFEST, &kernel);
    insta::assert_snapshot!("stm32_ownership_fragment", dts.fragment);
    if Command::new("dtc").arg("--version").output().is_ok() {
        compile_wrapper(&kernel, &dts).unwrap();
    }
    fs::remove_dir_all(kernel).unwrap();
}

#[test]
fn stm32_ownership_wrapper_compiles_on_openstlinux() {
    let Some(kernel) = std::env::var_os("CONSORTIUM_TEST_STM32_KERNEL") else {
        return;
    };
    let kernel = PathBuf::from(kernel);
    // The DK routes PA4 to USART2. PG9 is available to the M33.
    let manifest = OWNERSHIP_MANIFEST
        .replace("ownership-board", "stm32mp257f-dk")
        .replace("PA4", "PG9");
    let dts = render_ownership(&manifest, &kernel);
    assert!(
        dts.fragment
            .contains("&hpdma {\n    dma-channel-mask = <65534>;"),
        "{}",
        dts.fragment
    );
    assert!(dts.fragment.contains("&i2c1 {"), "{}", dts.fragment);
    compile_wrapper(&kernel, &dts).unwrap();

    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/stm32mp25/hil/dma/Consortium.toml");
    let dts = verify(&manifest, &kernel).unwrap();
    for label in ["timers3", "i2c1"] {
        assert!(
            dts.fragment.contains(&format!("&{label} {{")),
            "{}",
            dts.fragment
        );
    }
}

const IMX93_OWNERSHIP_MANIFEST: &str = r#"
[profile]
chip = "mimx9352avtxm"
shared = "./shared"
deploy_root = "/opt/consortium"

[dts]
base = "ownership-board"

[peripheral.lpi2c2]
owner = "cm33"

[peripheral.dma3_ch23]
owner = "cm33"
"#;

const IMX93_I2C: &str = r#"

[peripheral.lpi2c3]
owner = "ap"
pin.scl = { pad = "GPIO_IO29", drive = "open-drain", bias = "pull-up", speed = "medium", vendor.dse = 5 }
pin.sda = "GPIO_IO28"
"#;

const IMX93_GPIO: &str = r#"

[gpio]
GPIO_IO00 = { owner = "ap", name = "status", mode = "output", initial = "active", use.led = {} }
"#;

#[test]
fn imx93_ownership_fragment_matches_snapshot() {
    let kernel =
        std::env::temp_dir().join(format!("consortium-ownership-imx93-{}", std::process::id()));
    let vendor = kernel.join("arch/arm64/boot/dts/freescale");
    fs::create_dir_all(&vendor).unwrap();
    fs::write(
        vendor.join("ownership-board.dts"),
        r#"/dts-v1/;

/ {
    #address-cells = <1>;
    #size-cells = <1>;

    iomuxc: pinctrl@443c0000 {
        compatible = "fsl,imx93-iomuxc";
        reg = <0x443c0000 0x10000>;
    };

    gpio2: gpio@43810000 {
        reg = <0x43810000 0x1000>;
        gpio-controller;
        #gpio-cells = <2>;
        gpio-line-names = "", "board";
    };

    lpi2c2: i2c@44350000 {
        compatible = "fsl,imx93-lpi2c";
        reg = <0x44350000 0x1000>;
    };

    lpi2c3: i2c@42530000 {
        compatible = "fsl,imx93-lpi2c";
        reg = <0x42530000 0x1000>;
        status = "disabled";
    };

    edma1: dma-controller@44000000 {
        compatible = "fsl,imx93-edma3";
        reg = <0x44000000 0x200000>;
        #dma-cells = <3>;
        dma-channel-mask = <0x2>;
    };
};
"#,
    )
    .unwrap();
    let source = format!("{IMX93_OWNERSHIP_MANIFEST}{IMX93_I2C}{IMX93_GPIO}");
    let dts = render_ownership(&source, &kernel);
    insta::assert_snapshot!("imx93_ownership_fragment", dts.fragment);
    if Command::new("dtc").arg("--version").output().is_ok() {
        compile_wrapper(&kernel, &dts).unwrap();
    }
    fs::remove_dir_all(kernel).unwrap();
}

#[test]
fn imx93_ownership_wrapper_compiles_on_frdm() {
    let Some(kernel) = std::env::var_os("CONSORTIUM_TEST_KERNEL") else {
        return;
    };
    let kernel = PathBuf::from(kernel);
    // The FRDM already routes LPI2C3 to GPIO_IO28/29. GPIO_IO00 is unclaimed.
    let source = IMX93_OWNERSHIP_MANIFEST.replace("ownership-board", "imx93-11x11-frdm");
    let source = format!("{source}{IMX93_GPIO}");
    let dts = render_ownership(&source, &kernel);
    assert!(dts.fragment.contains("&iomuxc {"), "{}", dts.fragment);
    assert!(dts.fragment.contains("&lpi2c2 {"), "{}", dts.fragment);
    assert!(
        dts.fragment.contains("dma-channel-mask = <8388608>;"),
        "{}",
        dts.fragment
    );
    compile_wrapper(&kernel, &dts).unwrap();
}

/// The i.MX 95 System Manager grants eDMA5 channels in pairs (`EDMA2_CH2_3`), so
/// giving the M7 channel 2 takes channel 3 from Linux too: both are masked.
#[test]
fn imx95_edma_reservation_covers_the_system_manager_pair() {
    let manifest = r#"
[profile]
chip = "mimx9596xvt"
shared = "./shared"
deploy_root = "/opt/consortium"

[dts]
base = "ownership-board"

[peripheral.edma5_2_ch2]
owner = "cm7"
"#;
    let board = r#"/dts-v1/;

/ {
    #address-cells = <1>;
    #size-cells = <1>;

    edma2: dma-controller@42000000 {
        compatible = "fsl,imx95-edma5";
        reg = <0x42000000 0x210000>;
        #dma-cells = <3>;
    };
};
"#;
    let fragment = render_board("ownership-imx95-edma", "freescale", board, manifest);
    assert!(fragment.contains("dma-channel-mask = <12>;"), "{fragment}");
}

/// Renders `manifest` against a one-file board in `vendor`.
fn render_board(test: &str, vendor: &str, board: &str, manifest: &str) -> String {
    let kernel = std::env::temp_dir().join(format!("consortium-{test}-{}", std::process::id()));
    let dir = kernel.join("arch/arm64/boot/dts").join(vendor);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("ownership-board.dts"), board).unwrap();
    let dts = render_ownership(manifest, &kernel);
    if Command::new("dtc").arg("--version").output().is_ok() {
        compile_wrapper(&kernel, &dts).unwrap();
    }
    fs::remove_dir_all(kernel).unwrap();
    dts.fragment
}

/// A board may describe a node it leaves disabled. The generated state replaces that
/// node's, so it must carry over what the manifest leaves out.
#[test]
fn stm32_pins_keep_the_board_settings() {
    const BOARD: &str = r#"/dts-v1/;
/ {
    #address-cells = <1>;
    #size-cells = <1>;

    pinctrl: pinctrl@44240000 {
        compatible = "st,stm32mp257-pinctrl";
        reg = <0x44240000 0x400>;

        i2c2_pins: i2c2-0 {
            pins {
                pinmux = <0x150a>, <0x140a>;
                bias-disable;
                drive-open-drain;
                slew-rate = <0>;
            };
        };
        i2c2_sleep: i2c2-sleep-0 {
            pins {
                pinmux = <0x1511>, <0x1411>;
            };
        };
    };

    i2c2: i2c@40130000 {
        compatible = "st,stm32mp25-i2c";
        reg = <0x40130000 0x400>;
        pinctrl-names = "sleep", "default";
        pinctrl-0 = <&i2c2_sleep>;
        pinctrl-1 = <&i2c2_pins>;
        status = "disabled";
    };
};
"#;
    let pins = |fragment: &str, pad: &str| {
        let pins = fragment.split(&format!("pins-{pad} {{")).nth(1).unwrap();
        let body = pins.split('}').next().unwrap();
        body.lines().map(str::trim).collect::<Vec<_>>().concat()
    };
    let manifest = r#"
[profile]
chip = "stm32mp257fak3"
shared = "./shared"
deploy_root = "/opt/consortium"

[dts]
base = "ownership-board"

[peripheral.i2c2]
owner = "ap"
pin.scl = { pad = "PB5", bias = "pull-up" }
pin.sda = "PB4"
"#;
    let fragment = render_board("stm32-pins", "st", BOARD, manifest);
    assert!(fragment.contains("pinctrl-1 = <&consortium_i2c2_pinctrl>;"));
    assert_eq!(
        pins(&fragment, "pb5"),
        "pinmux = <5386>;slew-rate = <0>;bias-pull-up;drive-open-drain;"
    );
    assert_eq!(
        pins(&fragment, "pb4"),
        "pinmux = <5130>;bias-disable;slew-rate = <0>;drive-open-drain;"
    );

    // Only an omitted drive gets the bus default.
    let explicit = manifest.replace(r#"bias = "pull-up""#, r#"drive = "push-pull""#);
    let fragment = render_board("stm32-drive", "st", BOARD, &explicit);
    assert!(pins(&fragment, "pb5").contains("drive-push-pull;"));
    assert!(!pins(&fragment, "pb5").contains("drive-open-drain;"));
    assert!(pins(&fragment, "pb4").contains("drive-open-drain;"));

    // A board that does not route the pads: I2C still needs open-drain.
    let unrouted = BOARD.replace("pinctrl-1 = <&i2c2_pins>;", "pinctrl-1 = <&i2c2_sleep>;");
    let unrouted = unrouted.replace("<0x1511>, <0x1411>", "<0x111>");
    let fragment = render_board("stm32-unrouted", "st", &unrouted, manifest);
    assert_eq!(
        pins(&fragment, "pb5"),
        "pinmux = <5386>;bias-pull-up;drive-open-drain;"
    );
    assert_eq!(pins(&fragment, "pb4"), "pinmux = <5130>;drive-open-drain;");
}

#[test]
fn imx93_pads_keep_the_board_settings() {
    const BOARD: &str = r#"/dts-v1/;
/ {
    #address-cells = <1>;
    #size-cells = <1>;

    iomuxc: pinctrl@443c0000 {
        compatible = "fsl,imx93-iomuxc";
        reg = <0x443c0000 0x10000>;

        lpi2c3_pins: lpi2c3grp {
            fsl,pins = <0x80 0x230 0x3e0 1 1 0x40000b9e
                        0x84 0x234 0x3e0 1 1 0x40000b9e>;
        };
    };

    lpi2c3: i2c@42530000 {
        compatible = "fsl,imx93-lpi2c";
        reg = <0x42530000 0x1000>;
        pinctrl-names = "default";
        pinctrl-0 = <&lpi2c3_pins>;
        status = "disabled";
    };
};
"#;
    // The pad-control cells, as the manifest orders the pins.
    let controls = |fragment: &str| -> Vec<u32> {
        let rows = fragment.split("fsl,pins = ").nth(1).unwrap();
        let rows = rows.split(';').next().unwrap();
        rows.split('>')
            .filter_map(|row| row.split_whitespace().last()?.parse().ok())
            .collect()
    };
    let manifest = r#"
[profile]
chip = "mimx9352avtxm"
shared = "./shared"
deploy_root = "/opt/consortium"

[dts]
base = "ownership-board"

[peripheral.lpi2c3]
owner = "ap"
pin.scl = { pad = "GPIO_IO29", bias = "disable" }
pin.sda = "GPIO_IO28"
"#;
    let fragment = render_board("imx93-pins", "freescale", BOARD, manifest);
    // `bias = "disable"` clears the pull-up (0x200) and nothing else.
    assert_eq!(controls(&fragment), [0x4000_099e, 0x4000_0b9e]);

    // Without board settings both pads get open-drain and a usable drive strength.
    let unrouted = BOARD.replace("pinctrl-0 = <&lpi2c3_pins>;", "");
    let fragment = render_board("imx93-unrouted", "freescale", &unrouted, manifest);
    assert_eq!(controls(&fragment), [0x4000_091e, 0x4000_091e]);
}

/// i.MX 91 has no real-time core and no chip map. The bus address comes from the
/// chip-wide peripheral list and the pads from i.MX 93's pin controller format.
#[test]
fn imx91_routes_a_linux_peripheral() {
    const BOARD: &str = r#"/dts-v1/;
/ {
    #address-cells = <1>;
    #size-cells = <1>;

    iomuxc: pinctrl@443c0000 {
        compatible = "fsl,imx91-iomuxc";
        reg = <0x443c0000 0x10000>;
    };

    lpi2c3: i2c@42530000 {
        compatible = "fsl,imx91-lpi2c", "fsl,imx7ulp-lpi2c";
        reg = <0x42530000 0x1000>;
        status = "okay";
    };
};
"#;
    let manifest = r#"
[profile]
chip = "mimx9131dvvxj"
shared = "./shared"
deploy_root = "/opt/consortium"

[dts]
base = "ownership-board"

[peripheral.lpi2c3]
owner = "ap"
pin.scl = "GPIO_IO29"
pin.sda = "GPIO_IO28"
"#;
    let fragment = render_board("imx91-pins", "freescale", BOARD, manifest);
    assert!(fragment.contains("&lpi2c3"), "{fragment}");
    assert!(fragment.contains("fsl,pins"), "{fragment}");
}

fn render_ownership(input: &str, kernel: &Path) -> RenderedDts {
    let frozen = compile_for_linux(input, Path::new("Consortium.toml"), Some(kernel)).unwrap();
    linux::render(&frozen, kernel, &[], true).unwrap().unwrap()
}
