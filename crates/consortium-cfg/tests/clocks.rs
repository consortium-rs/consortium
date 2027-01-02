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

use std::{fs, path::Path};

use consortium_cfg::{
    compile_with_diagnostics,
    config::OscillatorMode,
    emit::clocks,
    ir::{ClockSetting, Function, Origin, Owner, PlatformUser, Rate, Reason, ResourceKey},
    pipeline::{Frozen, compile_for_linux},
};

fn compile(source: &str) -> Frozen {
    compile_with_diagnostics(source, Path::new("Consortium.toml")).unwrap()
}

const STM: &str = r#"
[profile]
chip = "stm32mp257fak3"
shared = "./shared"
deploy_root = "/opt/consortium"
"#;

const MP25: &str = r#"
[endpoints]
cm33 = "./mcu"

[peripheral.i2c1]
owner = "cm33"
frequency = 100_000

[peripheral.usart3]
owner = "cm33"
clock = { expect = 100_000_000, check = false }

[peripheral.uart5]
owner = "cm33"

[peripheral.usart2]
owner = "cm33"
clock = { expect = 80_000_000, tolerance = 800_000 }

[clock.hse]
rate = 32_000_000
mode = "crystal"

[clock.ck_flexgen_09]
source = "pll7"
prediv = 2
findiv = 4

[clock.ck_flexgen_12]
rate = 64_000_000

[clock.pll7]
source = "hse"
frefdiv = 1
fbdiv = 25
postdiv1 = 1
postdiv2 = 1

[clock.pll4]
expect = 800_000_000
check = false
"#;

#[test]
fn board_declarations_resolve_shared_roots_without_claims() {
    let frozen = compile(&format!("{STM}{MP25}"));
    let ir = frozen.ir();
    let id = |name: &str| ir.resource_id(&ResourceKey::Clock(name.into())).unwrap();
    let hse = id("hse");
    assert!(ir[hse].grants.is_empty());
    assert_eq!(ir.clock(hse).unwrap().rate, Rate::Fixed(32_000_000));
    assert!(matches!(
        ir.clock(hse).unwrap().setting,
        ClockSetting::Oscillator(Some(OscillatorMode::Crystal))
    ));
    let pll4 = id("pll4");
    assert!(ir[pll4].grants.is_empty());
    assert!(!ir.clock(pll4).unwrap().expectations[0].check);
    assert_eq!(ir.clock(pll4).unwrap().rate, Rate::Unknown);
    let pll7 = id("pll7");
    assert_eq!(ir.clock(pll7).unwrap().parent, Some(hse));
    let flexgen = id("ck_flexgen_09");
    let clock = ir.clock(flexgen).unwrap();
    assert_eq!(clock.rate, Rate::Derived(100_000_000));
    assert_eq!(clock.parent, Some(pll7));
    assert!(clock.requests.is_empty());
    assert!(ir[flexgen].grants.is_empty());
    assert!(ir[pll7].grants.is_empty());
    assert_eq!(
        ir.clock(id("ck_ker_uart5")).unwrap().rate,
        Rate::Derived(100_000_000)
    );
    assert_eq!(
        ir.clock(id("ck_ker_i2c1")).unwrap().rate,
        Rate::Stated(64_000_000)
    );
    let uart = ir.clock(id("ck_ker_usart2")).unwrap();
    assert_eq!(
        (uart.expectations[0].min, uart.expectations[0].max),
        (79_200_000, 80_800_000)
    );
    let timer = id("ck_ker_tim2");
    assert_eq!(
        ir[timer].grants[0].owner,
        Owner::Platform(PlatformUser::TimeDriver)
    );
    assert!(
        ir.functions()
            .iter()
            .any(|f| matches!(f, Function::TimeDriver { clock: Some(clk), .. } if *clk == timer))
    );
    assert!(ir.verify());
}

#[test]
fn clock_dot_renders_topology_and_annotations() {
    let frozen = compile(&format!("{STM}{MP25}"));
    let dot = clocks::render_dot(frozen.ir());
    assert!(dot.starts_with("digraph clocks {\n"));
    assert!(dot.contains(r#""hse" -> "pll7";"#));
    assert!(dot.contains(r#""pll7" -> "ck_flexgen_09";"#));
    assert!(dot.contains(r#""ck_flexgen_09" -> "ck_ker_usart3";"#));
    for label in [
        r"hse\n32 MHz [Fixed]",
        r"pll7\n800 MHz [Derived]",
        r"ck_ker_uart5\n100 MHz [Derived]\n[Gate]\ncm33",
        r"ck_ker_tim2\n[Unknown]\n[Gate]\nTime driver",
        r"ck_ker_usart2\n[Unknown]\n[Gate]\n[Expect] 79.2–80.8 MHz",
        r"Accuracy: 63.68–64.32 MHz",
    ] {
        assert!(dot.contains(label), "missing {label} in {dot}");
    }
}

#[test]
fn imx_oscillator_is_fixed_and_has_no_owner() {
    for chip in ["mimx9352avtxm", "mimx9596xvt", "mimx95294avzxn"] {
        let input = STM.replace("stm32mp257fak3", chip);
        let frozen = compile(&input);
        let ir = frozen.ir();
        let osc = ir
            .resource_id(&ResourceKey::Clock("osc_24m".into()))
            .unwrap();
        assert!(ir[osc].grants.is_empty());
        assert_eq!(ir.clock(osc).unwrap().rate, Rate::Fixed(24_000_000));

        let invalid = format!("{input}\n[clock.OSC24M]\nrate = 25_000_000\n");
        let error = compile_with_diagnostics(&invalid, Path::new("Consortium.toml"))
            .unwrap_err()
            .to_string();
        assert!(error.contains("takes only 24000000 Hz"), "{error}");
    }
}

#[test]
fn board_clock_matches_or_reports_both_oscillator_origins() {
    let kernel = std::env::temp_dir().join(format!("consortium-m5-clocks-{}", std::process::id()));
    let board = kernel.join("arch/arm64/boot/dts/st");
    fs::create_dir_all(&board).unwrap();
    fs::write(
        board.join("clock-board.dts"),
        r#"/dts-v1/;
#include "clock-board.dtsi"
"#,
    )
    .unwrap();
    fs::write(
        board.join("clock-board.dtsi"),
        r#"/ {
    clk_hse: hse {
        compatible = "fixed-clock";
        #clock-cells = <0>;
        clock-frequency = <40000000>;
        st,digbypass;
    };
    clk_msi: msi {
        compatible = "fixed-clock";
        #clock-cells = <0>;
        clock-frequency = <16000000>;
    };
};
"#,
    )
    .unwrap();
    let input = format!(
        "{STM}\n[board]\ndts = \"clock-board.dts\"\n\n[clock.hse]\nexpect = 39_900_000\ntolerance = 100_000\n"
    );
    let manifest = &board.join("Consortium.toml");
    let frozen = compile_for_linux(&input, manifest, Some(&kernel)).unwrap();
    let ir = frozen.ir();
    let hse = ir.resource_id(&ResourceKey::Clock("hse".into())).unwrap();
    assert!(ir[hse].grants.is_empty());
    assert_eq!(ir.clock(hse).unwrap().rate, Rate::Board(40_000_000));
    let dot = clocks::render_dot(ir);
    let node = dot
        .lines()
        .find(|line| line.starts_with("  \"hse\" ["))
        .unwrap();
    assert!(node.contains(r"40 MHz [Board]\n[Expect] 39.8–40 MHz\nBoard"));
    assert!(node.contains(r#"style="rounded,filled,dashed""#));
    assert!(matches!(
        ir.clock(hse).unwrap().setting,
        ClockSetting::Oscillator(Some(OscillatorMode::DigitalBypass))
    ));
    let base = input.split("[clock.hse]").next().unwrap();
    assert_eq!(accuracy(&frozen, "msi").0, Rate::Fixed(16_000_000));
    let claimed = format!("{base}[clock.msi]\nfreqsel = 0");
    let updated = compile_for_linux(&claimed, manifest, Some(&kernel)).unwrap();
    assert_eq!(accuracy(&updated, "msi").0, Rate::Fixed(4_000_000));
    let same = format!("{base}[clock.hse]\nrate = 40_000_000");
    let frozen = compile_for_linux(&same, manifest, Some(&kernel)).unwrap();
    let info = frozen.ir().clock(hse).unwrap();
    assert_eq!(info.rate, Rate::Fixed(40_000_000));
    let fragment = consortium_cfg::emit::linux::render(&frozen, &kernel, &[], false)
        .unwrap()
        .unwrap()
        .fragment;
    assert!(fragment.contains("&clk_hse {"));
    assert!(fragment.contains("clock-frequency = <40000000>;"));
    assert!(fragment.contains("st,digbypass;"));
    assert!(matches!(
        info.setting,
        ClockSetting::Oscillator(Some(OscillatorMode::DigitalBypass))
    ));
    let different = format!("{base}[clock.hse]\nrate = 32_000_000\nmode = \"crystal\"");
    let error = compile_for_linux(&different, manifest, Some(&kernel))
        .unwrap_err()
        .to_string();
    assert!(error.contains("CFG0809"), "{error}");
    assert!(error.contains("clock-board.dtsi:2"), "{error}");
    assert!(error.contains("BSP clock declaration"), "{error}");
    let failure = input.replace("100_000", "99_999");
    let error = compile_for_linux(&failure, manifest, Some(&kernel))
        .unwrap_err()
        .to_string();
    assert!(error.contains("CFG0807"), "{error}");
    // Linux may expose the oscillator through SCMI without a local fixed-clock node.
    fs::write(board.join("clock-board.dtsi"), "/ {};").unwrap();
    let frozen = compile_for_linux(&same, manifest, Some(&kernel)).unwrap();
    let fragment = consortium_cfg::emit::linux::render(&frozen, &kernel, &[], false)
        .unwrap()
        .unwrap()
        .fragment;
    assert!(!fragment.contains("clk_hse"));
    assert_eq!(accuracy(&frozen, "hse").0, Rate::Fixed(40_000_000));
    fs::remove_dir_all(kernel).unwrap();
}

#[test]
fn clock_dumps_match_snapshots() {
    let imx93 = STM.replace("stm32mp257fak3", "mimx9352avtxm");
    let imx95 = STM.replace("stm32mp257fak3", "mimx9596xvt");
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/snapshots/clocks");
    let update = std::env::var_os("UPDATE_SNAPSHOTS").is_some_and(|value| value == "1");
    if update {
        fs::create_dir_all(&dir).unwrap();
    }
    for (name, input) in [
        ("stm32mp257", format!("{STM}{MP25}")),
        (
            "imx93",
            format!(
                "{imx93}\n[peripheral.lpi2c1]\nowner = \"cm33\"\n[clock.lpi2c1]\nsource = \"OSC24M\"\ndiv = 1\n"
            ),
        ),
        (
            "imx95",
            format!(
                "{imx95}\n[peripheral.lpi2c1]\nowner = \"cm7\"\n[clock.lpi2c1]\nrate = 24_000_000\n"
            ),
        ),
    ] {
        let frozen = compile(&input);
        let actual = clocks::render(frozen.ir());
        let path = dir.join(format!("{name}.snap"));
        if update {
            fs::write(path, actual).unwrap();
        } else {
            assert_eq!(fs::read_to_string(path).unwrap(), actual);
        }
    }
}

fn accuracy(frozen: &Frozen, name: &str) -> (Rate, consortium_cfg::ir::ClockAccuracy) {
    let ir = frozen.ir();
    let id = ir.resource_id(&ResourceKey::Clock(name.into())).unwrap();
    let clock = ir.clock(id).unwrap();
    (clock.rate, clock.accuracy)
}

#[test]
fn stm32_internal_oscillator_ranges_and_msi_selection() {
    use consortium_cfg::ir::ClockAccuracy::{Range, Unbounded};

    for chip in ["stm32mp215fan3", "stm32mp235fai3", "stm32mp257fak3"] {
        let source = STM.replace("stm32mp257fak3", chip);
        let frozen = compile(&source);
        assert_eq!(
            accuracy(&frozen, "hsi"),
            (
                Rate::Fixed(64_000_000),
                Range {
                    min_hz: 63_680_000,
                    max_hz: 64_320_000
                }
            )
        );
        assert_eq!(
            accuracy(&frozen, "lsi"),
            (
                Rate::Fixed(32_000),
                Range {
                    min_hz: 28_800,
                    max_hz: 33_600
                }
            )
        );
        let hsi = frozen
            .ir()
            .resource_id(&ResourceKey::Clock("hsi".into()))
            .unwrap();
        assert!(frozen.ir()[hsi].grants.is_empty());
        let direct = format!("{source}\n[clock.hsi]\nrate = 64_000_000\n");
        assert!(
            compile_with_diagnostics(&direct, Path::new("Consortium.toml"))
                .unwrap_err()
                .to_string()
                .contains("CFG0808")
        );
        let select = format!("{source}\n[clock.msi]\nfreqsel = 0\n");
        if chip.starts_with("stm32mp21") {
            assert_eq!(
                accuracy(&frozen, "msi"),
                (
                    Rate::Fixed(16_000_000),
                    Range {
                        min_hz: 15_824_000,
                        max_hz: 16_176_000
                    }
                )
            );
            assert!(
                compile_with_diagnostics(&select, Path::new("Consortium.toml"))
                    .unwrap_err()
                    .to_string()
                    .contains("CFG0808")
            );
        } else {
            assert_eq!(accuracy(&frozen, "msi"), (Rate::Unknown, Unbounded));
            let selected = compile(&select);
            assert_eq!(
                accuracy(&selected, "msi"),
                (
                    Rate::Fixed(4_000_000),
                    Range {
                        min_hz: 3_956_000,
                        max_hz: 4_044_000
                    }
                )
            );
            let msi = selected
                .ir()
                .resource_id(&ResourceKey::Clock("msi".into()))
                .unwrap();
            assert!(selected.ir()[msi].grants.is_empty());
        }
    }
}

#[test]
fn pll_scales_the_oscillator_bounds_and_lint_suggests_hertz() {
    use consortium_cfg::{diag::Level, ir::ClockAccuracy::Range};

    let pll = r#"
[clock.pll4]
source = "hsi"
frefdiv = 2
fbdiv = 25
postdiv1 = 4
postdiv2 = 1
"#;
    let frozen = compile(&format!("{STM}{pll}"));
    assert_eq!(
        accuracy(&frozen, "pll4"),
        (
            Rate::Derived(200_000_000),
            Range {
                min_hz: 199_000_000,
                max_hz: 201_000_000
            }
        )
    );
    let expected = |rate, tolerance, level: &str| {
        format!(
            "{STM}\n[lints]\nimprecise_clock = \"{level}\"\n[clock.hsi]\nexpect = {rate}\ntolerance = {tolerance}\n"
        )
    };
    let frozen = compile(&expected(64_000_000, 300_000, "warn"));
    let warning = frozen
        .diagnostics()
        .iter()
        .find(|diag| diag.code.as_str() == "CFG0810")
        .unwrap();
    assert_eq!(warning.level, Level::Warning);
    assert!(
        warning
            .help
            .as_ref()
            .unwrap()
            .contains("tolerance = 320000")
    );
    for covered in [
        expected(64_000_000, 320_000, "warn"),
        expected(64_000_000, 0, "allow"),
    ] {
        assert!(
            compile(&covered)
                .diagnostics()
                .iter()
                .all(|diag| diag.code.as_str() != "CFG0810")
        );
    }
    let err = |source: String| {
        compile_with_diagnostics(&source, Path::new("Consortium.toml"))
            .unwrap_err()
            .to_string()
    };
    assert!(err(expected(64_000_000, 0, "deny")).starts_with("error[CFG0810]"));
    assert!(err(expected(60_000_000, 0, "allow")).starts_with("error[CFG0807]"));
}

#[test]
fn imx_rtc_crystal_and_fro_qualification_points() {
    use consortium_cfg::ir::ClockAccuracy::{Range, Unbounded, Unspecified};

    let kernel = std::env::temp_dir().join(format!("consortium-fro-{}", std::process::id()));
    let vendor = kernel.join("arch/arm64/boot/dts/freescale");
    fs::create_dir_all(&vendor).unwrap();
    for (chip, hz, bounds) in [
        (
            "mimx9596xvt",
            400_000_000,
            Range {
                min_hz: 384_000_000,
                max_hz: 416_000_000,
            },
        ),
        (
            "mimx95294avzxn",
            256_000_000,
            Range {
                min_hz: 240_640_000,
                max_hz: 271_360_000,
            },
        ),
        ("mimx9596xvt", 256_000_000, Unbounded),
        ("mimx95294avzxn", 400_000_000, Unbounded),
    ] {
        fs::write(vendor.join("fro-test.dts"), format!(r#"/dts-v1/;
            / {{
                clk_fro: oscillator-fro {{ compatible = "fixed-clock"; #clock-cells = <0>; clock-frequency = <{hz}>; }};
            }};
        "#)).unwrap();
        let input = STM.replace("stm32mp257fak3", chip);
        let source = format!(
            r#"{input}
[board]
dts = "fro-test.dts"

[clock.OSC32K]
rate = 32_768

[clock.FRO]
expect = {hz}
tolerance = 20_000_000
"#
        );
        let manifest = &vendor.join("Consortium.toml");
        let frozen = compile_for_linux(&source, manifest, Some(&kernel)).unwrap();
        assert_eq!(
            accuracy(&frozen, "osc_32k"),
            (Rate::Fixed(32_768), Unspecified)
        );
        assert_eq!(accuracy(&frozen, "fro"), (Rate::Board(hz), bounds));
        let warning = frozen
            .diagnostics()
            .iter()
            .find(|diag| diag.code.as_str() == "CFG0810");
        assert_eq!(warning.is_some(), bounds == Unbounded);
    }
    let imx93 = STM.replace("stm32mp257fak3", "mimx9352avtxm");
    let unsupported = format!("{imx93}\n[clock.fro]\nexpect = 400_000_000");
    assert!(
        compile_with_diagnostics(&unsupported, Path::new("Consortium.toml"))
            .unwrap_err()
            .to_string()
            .contains("CFG0802")
    );
    fs::remove_dir_all(kernel).unwrap();
}

#[test]
fn clock_gate_claims_keep_their_peripheral_and_platform_origins() {
    for (chip, parent) in [
        ("stm32mp215fan3", "ck_flexgen_13"),
        ("stm32mp235fai3", "ck_flexgen_12"),
        ("stm32mp257fak3", "ck_flexgen_12"),
    ] {
        let source = STM.replace("stm32mp257fak3", chip);
        let frozen = compile(&format!("{source}\n[peripheral.i2c1]\nowner = \"ap\"\n"));
        let ir = frozen.ir();
        let gate = ir
            .resource_id(&ResourceKey::Clock("ck_ker_i2c1".into()))
            .unwrap();
        let root = ir.clock(gate).unwrap().parent.unwrap();
        assert_eq!(ir[root].key, ResourceKey::Clock(parent.into()));
        let origin = &ir[gate].grants[0].origin;
        assert_eq!(origin.path.to_string(), "peripheral.i2c1");
        assert_eq!(
            origin.reason,
            Reason::Implied {
                by: ResourceKey::Peripheral("I2C1".into())
            }
        );
        assert!(ir[root].grants.is_empty());
    }

    for chip in ["mimx9596xvt", "mimx95294avzxn"] {
        let source = STM.replace("stm32mp257fak3", chip);
        let frozen = compile(&format!(
            "{source}\n[endpoints]\ncm7 = \"./mcu\"\n[peripheral.lpspi6]\nowner = \"cm7\"\n"
        ));
        let ir = frozen.ir();
        let timer = ir
            .functions()
            .iter()
            .find_map(|f| match f {
                Function::TimeDriver { clock, .. } => *clock,
                _ => None,
            })
            .unwrap();
        assert_eq!(ir[timer].key, ResourceKey::Clock("busaon".into()));
        let grant = &ir[timer].grants[0];
        assert_eq!(grant.owner, Owner::Platform(PlatformUser::TimeDriver));
        assert!(
            matches!(&grant.origin, Origin { path, reason: Reason::Generated { by: PlatformUser::TimeDriver } } if path.to_string() == "profile.time_driver")
        );
        let spi = ir
            .resource_id(&ResourceKey::Clock("lpspi6".into()))
            .unwrap();
        assert_eq!(
            ir[spi].grants[0].origin.reason,
            Reason::Implied {
                by: ResourceKey::Peripheral("LPSPI6".into())
            }
        );
    }
}

#[test]
fn stm32_controller_chains_resolve_can_adc_and_timers() {
    for (chip, adc, mux) in [
        ("stm32mp215fan3", "adc2", "ck_ker_adc2"),
        ("stm32mp235fai3", "adc3", "ck_ker_adc3"),
        ("stm32mp257fak3", "adc3", "ck_ker_adc3"),
    ] {
        let profile = STM.replace("stm32mp257fak3", chip);
        let source = format!(
            r#"{profile}
[endpoints]
cm33 = "./mcu"

[peripheral.fdcan1]
owner = "cm33"
clock = {{ expect = 32_000_000, tolerance = 200_000 }}

[peripheral.{adc}]
owner = "cm33"

[clock.ck_flexgen_26]
source = "hsi"
div = 2

[clock.{mux}]
source = "icn_ls_mcu"

[clock.icn_ls_mcu]
div = 2

[clock.ck_flexgen_00]
source = "hsi"
div = 1

# APB1 at icn_ls_mcu / 4: with TIMG1PRE at reset the timers run at twice
# APB1, icn_ls_mcu / 2 (RM0457 Rev. 5, 21.8.65).
[clock.icn_apb1]
div = 4
"#
        );
        let frozen = compile(&source);
        assert_eq!(
            accuracy(&frozen, "ck_ker_fdcan").0,
            Rate::Derived(32_000_000)
        );
        assert_eq!(accuracy(&frozen, mux).0, Rate::Derived(32_000_000));
        assert_eq!(
            accuracy(&frozen, "ck_ker_tim2").0,
            Rate::Derived(16_000_000)
        );
        assert!(
            frozen.diagnostics().is_empty(),
            "{:?}",
            frozen.diagnostics()
        );
    }
}

#[test]
fn stm32_timer_group_is_not_a_divider() {
    let source = format!("{STM}\n[endpoints]\ncm33 = \"./mcu\"\n\n[clock.timg1]\ndiv = 2\n");
    let error = compile_with_diagnostics(&source, Path::new("Consortium.toml"))
        .expect_err("a timer group takes no divider");
    assert!(
        error.to_string().contains("no settings are available"),
        "{error}"
    );
}

#[test]
fn clock_check_and_snapshot_are_lowered_separately() {
    let frozen = compile(&format!("{STM}{MP25}"));
    let rust = consortium_cfg::emit::rust::initialize(
        frozen.analyses().unwrap(),
        "cm33".parse().unwrap(),
        &syn::parse_quote!(::shared),
    )
    .to_string();
    assert!(rust.contains("pub clock_check : ClockCheck"));
    assert!(rust.contains("ClockCheck :: Off"));
    assert!(rust.contains("Clock :: Flexgen (12u8) , 64000000u32"));
    assert!(rust.contains("79200000u32 , 80800000u32"));
    assert!(rust.contains("pll_config (pll)"));
    assert!(!rust.contains("\"ck_ker_usart3\""));
    assert!(rust.find("install_snapshot").unwrap() < rust.find("Clocks :: live").unwrap());
}

#[test]
fn imx93_check_reads_the_ccm_snapshot_with_manifest_bounds() {
    let profile = STM.replace("stm32mp257fak3", "mimx9352avtxm");
    let frozen = compile(&format!(
        r#"{profile}
[endpoints]
cm33 = "./mcu"

[peripheral.lpi2c1]
owner = "cm33"
clock = {{ expect = 24_000_000, tolerance = 500_000 }}

[clock.bus_aon_root]
expect = 133_333_333

[clock.audio_pll]
expect = 393_216_000

[peripheral.lpi2c2]
owner = "cm33"
clock = {{ expect = 12_000_000, check = false }}

[peripheral.lpi2c3]
owner = "ap"

[clock.lpi2c3]
rate = 32_000_000

[clock.lpi2c1]
source = "osc_24m"
div = 1
"#
    ));
    let rust = consortium_cfg::emit::rust::initialize(
        frozen.analyses().unwrap(),
        "cm33".parse().unwrap(),
        &syn::parse_quote!(::shared),
    )
    .to_string();
    assert!(rust.contains("pub clock_check : ClockCheck"));
    assert!(rust.contains("ClockCheck :: Off"));
    assert!(rust.contains("ClockCheck :: Panic"));
    assert!(rust.contains(r#""lpi2c1_gate" , 23500000u64 , 24500000u64 , :: consortium_hal_imx9 :: clock :: root_frequency (33u16)"#));
    assert!(rust.contains(r#""lpi2c1_root" , 24000000u64 , 24000000u64 , :: consortium_hal_imx9 :: clock :: root_frequency (33u16)"#));
    assert!(rust.contains(r#""bus_aon_root" , 133333333u64 , 133333333u64 , :: consortium_hal_imx9 :: clock :: root_frequency (6u16)"#));
    assert!(rust.contains(r#""audio_pll" , 393216000u64 , 393216000u64 , :: consortium_hal_imx9 :: clock :: source_frequency ("audio_pll")"#));
    assert!(!rust.contains("12000000u64"));
    assert!(!rust.contains("32000000u64"));
    let snapshot = rust.find("Clocks :: snapshot").unwrap();
    let check = rust.find("clock :: root_frequency").unwrap();
    let timer = rust.find("timer_driver :: bringup").unwrap();
    assert!(snapshot < check && check < timer);
}

#[test]
fn imx93_checked_expectation_requires_a_readable_clock() {
    let profile = STM.replace("stm32mp257fak3", "mimx9352avtxm");
    let source = format!(
        r#"{profile}
[endpoints]
cm33 = "./mcu"

[clock.clk_ext1]
expect = 24_000_000
"#
    );
    let error = compile_with_diagnostics(&source, Path::new("Consortium.toml"))
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("CFG0805") && error.contains("clk_ext1"),
        "{error}"
    );
    compile(&format!("{source}check = false"));
}

#[test]
fn imx95_snapshot_reads_over_scmi_and_checks_manifest_rates() {
    for chip in ["mimx9596xvt", "mimx95294avzxn"] {
        let profile = STM.replace("stm32mp257fak3", chip);
        // No stated rate on either driver: the snapshot supplies it at boot.
        let frozen = compile(&format!(
            r#"{profile}
[endpoints]
cm7 = "./mcu"

[peripheral.lpuart3]
owner = "cm7"
clock = {{ expect = 24_000_000, tolerance = 240_000 }}

[peripheral.can1]
owner = "cm7"

[clock.busaon]
expect = 133_333_333
tolerance = 1_000_000
"#
        ));
        let rust = consortium_cfg::emit::rust::initialize(
            frozen.analyses().unwrap(),
            "cm7".parse().unwrap(),
            &syn::parse_quote!(::shared),
        )
        .to_string();
        assert!(rust.contains("pub clock_check : ClockCheck"), "{chip}");
        assert!(rust.contains("clock :: ClockCheck"), "{chip}");
        // Every used clock is read, LPIT1's shared BUSAON root included.
        assert!(rust.contains(r#"("busaon" , 43u32)"#), "{chip}");
        assert!(rust.contains(r#"("can1" , 44u32)"#), "{chip}");
        assert!(rust.contains(r#"("lpuart3" , 142u32)"#), "{chip}");
        assert!(rust.contains("clock_rate (:: consortium_hal_imx9 :: hal :: pmi :: ClockId (id))"));
        // Only stated or expected rates are checked.
        assert!(
            rust.contains(r#"("lpuart3" , 142u32 , 23760000u64 , 24240000u64)"#),
            "{chip}"
        );
        assert!(
            rust.contains(r#"("busaon" , 43u32 , 132333333u64 , 134333333u64)"#),
            "{chip}"
        );
        assert!(!rust.contains(r#"("can1" , 44u32 ,"#), "{chip}");
        // Drivers take their rate from the snapshot.
        assert!(rust.contains(r#"clock :: frequency ("LPUART3")"#), "{chip}");
        assert!(rust.contains(r#"clock :: frequency ("CAN1")"#), "{chip}");

        let agent = rust.find("let __scmi").unwrap();
        let read = rust.find("Clocks :: new").unwrap();
        let install = rust.find("__clocks . install").unwrap();
        let timer = rust.find("timer_driver :: bringup").unwrap();
        let drivers = rust.find(r#"clock :: frequency ("LPUART3")"#).unwrap();
        assert!(agent < read && read < install && install < timer && timer < drivers);
    }
}

#[test]
fn imx95_checked_expectation_requires_a_system_manager_clock() {
    let profile = STM.replace("stm32mp257fak3", "mimx9596xvt");
    let source = format!(
        r#"{profile}
[endpoints]
cm7 = "./mcu"

[clock.ext1]
expect = 24_000_000
"#
    );
    let error = compile_with_diagnostics(&source, Path::new("Consortium.toml"))
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("CFG0805") && error.contains("ext1") && error.contains("SCMI"),
        "{error}"
    );
    compile(&format!("{source}check = false"));

    // A System Manager clock no peripheral claims is still read and checked.
    let frozen = compile(&format!(
        "{profile}\n[endpoints]\ncm7 = \"./mcu\"\n\n[clock.lpuart3]\nexpect = 24_000_000\n"
    ));
    let rust = consortium_cfg::emit::rust::initialize(
        frozen.analyses().unwrap(),
        "cm7".parse().unwrap(),
        &syn::parse_quote!(::shared),
    )
    .to_string();
    assert!(rust.contains(r#"("lpuart3" , 142u32)"#), "{rust}");
    assert!(rust.contains(r#"("lpuart3" , 142u32 , 24000000u64 , 24000000u64)"#));
}

#[test]
fn controller_requests_are_rejected_on_every_family() {
    for (chip, core, peripheral) in [
        ("stm32mp257fak3", "cm33", "i2c1"),
        ("mimx9352avtxm", "cm33", "lpi2c1"),
        ("mimx9596xvt", "cm7", "lpi2c1"),
        ("mimx95294avzxn", "cm7", "lpi2c3"),
    ] {
        let profile = STM.replace("stm32mp257fak3", chip);
        for clock in ["24_000_000", r#"{ expect = 24_000_000, source = "hse" }"#] {
            let source = format!(
                "{profile}\n[peripheral.{peripheral}]\nowner = \"{core}\"\nclock = {clock}\n"
            );
            let error = compile_with_diagnostics(&source, Path::new("Consortium.toml"))
                .unwrap_err()
                .to_string();
            assert!(
                error.contains("CFG0811") && error.contains("use expect"),
                "{error}"
            );
        }
    }
}

#[test]
fn pll_and_root_limits_follow_the_declared_oscillator() {
    let source = format!("{STM}{MP25}");
    assert_eq!(
        accuracy(&compile(&source), "pll7").0,
        Rate::Derived(800_000_000)
    );
    let faster = source
        .replace("32_000_000", "40_000_000")
        .replace("findiv = 4", "findiv = 5");
    assert_eq!(
        accuracy(&compile(&faster), "pll7").0,
        Rate::Derived(1_000_000_000)
    );

    for (invalid, diagnostic) in [
        (source.replace("fbdiv = 25", "fbdiv = 20"), "PLL VCO"),
        (
            source.replace("frefdiv = 1", "frefdiv = 8"),
            "PLL phase detector",
        ),
        (
            source.replace("findiv = 4", "findiv = 2"),
            "ck_flexgen_09 runs at",
        ),
    ] {
        let error = compile_with_diagnostics(&invalid, Path::new("Consortium.toml"))
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("CFG0812") && error.contains(diagnostic),
            "{error}"
        );
    }
}
