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

//! The STM32MP2 RIF snippet and report staged under `dist/platform/`.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

use consortium_cfg::{compile_with_diagnostics, emit::platform};

fn files(source: &str) -> Vec<(String, String)> {
    let frozen = compile_with_diagnostics(source, Path::new("Consortium.toml"))
        .unwrap_or_else(|error| panic!("{error}"));
    platform::files(&frozen).unwrap()
}

fn rendered(source: &str) -> String {
    files(source)
        .into_iter()
        .map(|(name, contents)| format!("==> {name}\n{contents}"))
        .collect()
}

const HEADER: &str = r#"
[profile]
chip        = "stm32mp257fak3"
shared      = "./shared"
deploy_root = "/opt/consortium"

[endpoints]
linux = "./app"
cm33  = "./firmware"
"#;

#[test]
fn fixtures_match_snapshots() {
    let configs = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/configs");
    for chip in ["stm32mp257", "stm32mp235"] {
        let source = fs::read_to_string(configs.join(chip).join("Consortium.toml")).unwrap();
        insta::with_settings!({snapshot_path => "snapshots/rif", prepend_module_to_snapshot => false}, {
            insta::assert_snapshot!(chip, rendered(&source));
        });
    }
}

/// The units the fixtures leave out: DMA channels, EXTI lines, HSEM,
/// acknowledgement lines, a swapped IPCC role and a shared RIFSC entry.
#[test]
fn remaining_units_match_snapshot() {
    let source = format!(
        r#"{HEADER}
[peripheral.hpdma3_channel4]
owner = "cm33"
[peripheral.fdcan1]
owner = "cm33"
[peripheral.fdcan2]
owner = "cm33"
[gpio]
PG9 = {{ name = "button", owner = "cm33", mode = "input", interrupt = "falling" }}

[[ipc.channel]]
name          = "acked"
doorbell      = "ipcc1"
pattern       = "memory"
primary       = "cm33"
secondary     = "linux"
party.linux   = {{ chan = 2, ack_chan = 3, type = "A" }}
party.cm33    = {{ chan = 4, ack_chan = 15, type = "B" }}
config        = {{ memory = {{ base = 0x00040000, length = 0x800 }}, ack = true }}
mtu           = 64

[[ipc.channel]]
name          = "sem"
doorbell      = "hsem"
pattern       = "memory"
primary       = "linux"
secondary     = "cm33"
party.linux   = {{ chan = 0, type = "A" }}
party.cm33    = {{ chan = 1, type = "B" }}
config.memory = {{ base = 0x00041800, length = 0x800 }}
mtu           = 64
"#
    );
    insta::with_settings!({snapshot_path => "snapshots/rif", prepend_module_to_snapshot => false}, {
        insta::assert_snapshot!("remaining_units", rendered(&source));
    });
}

#[test]
fn other_families_and_empty_manifests_stage_nothing() {
    let configs = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/configs");
    let source = fs::read_to_string(configs.join("imx93/Consortium.toml")).unwrap();
    assert!(files(&source).is_empty());
}

fn melt_pot(name: &str) -> String {
    let path = root()
        .join("examples/melt-pot/stm32mp25")
        .join(format!("{name}.toml"));
    fs::read_to_string(path).unwrap()
}

#[test]
fn melt_pot_rich_matches_snapshot() {
    let source = melt_pot("Consortium.rich");
    insta::with_settings!({snapshot_path => "snapshots/rif", prepend_module_to_snapshot => false}, {
        insta::assert_snapshot!("melt_pot_rich", rendered(&source));
    });
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Each `RIFPROT` entry by list, ID and owner (`None` when it is unfiltered or
/// behind a semaphore). Comments are dropped.
fn entries(tree: &str) -> BTreeMap<(String, String), Option<String>> {
    let mut node = String::new();
    let mut entries = BTreeMap::new();
    for line in tree.lines().map(str::trim) {
        if let Some(label) = line.strip_prefix('&').and_then(|l| l.strip_suffix(" {")) {
            node = label.into();
        }
        let Some(args) = line.strip_prefix("RIFPROT(") else {
            continue;
        };
        // The ID is itself a macro call, so find the list's end from the right.
        let args = args.split(" /*").next().unwrap().trim_end();
        let args: Vec<_> = args.strip_suffix(')').unwrap().split(", ").collect();
        let [id, _, _, _, _, cid, semaphore, filter] = args[..] else {
            panic!("malformed entry {line}");
        };
        let owner = (filter == "RIF_CFEN" && semaphore == "RIF_SEM_DIS").then(|| cid.to_owned());
        let previous = entries.insert((node.clone(), id.to_owned()), owner);
        assert!(previous.is_none(), "{node} lists {id} twice");
    }
    entries
}

/// Every entry must name an ID of ST's CubeMX project for the DK, which proves the
/// list, macro and spelling. The owners differ where that project gives the
/// resource elsewhere: such a board needs the snippet merged.
#[test]
fn melt_pot_entries_against_the_dk_reference() {
    let directory =
        root().join("references/stm32mp257f-dk/CA35/DeviceTree/stm32mp257f-dk/optee-os");
    let reference = directory.join("stm32mp257f-stm32mp257f-dk-mx-rif.dtsi");
    let reference = entries(&fs::read_to_string(reference).unwrap());

    let spi1 = [
        ("gpiod", "RIF_IOPORT_PIN(1)"),
        ("gpiod", "RIF_IOPORT_PIN(11)"),
        ("gpiod", "RIF_IOPORT_PIN(9)"),
        ("rifsc", "STM32MP25_RIFSC_SPI1_ID"),
    ];
    for (manifest, expected) in [
        ("Consortium.bringup", &[][..]),
        ("Consortium", &spi1),
        ("Consortium.dma", &[("rifsc", "STM32MP25_RIFSC_TIM3_ID")]),
    ] {
        let snippet = &files(&melt_pot(manifest))[0].1;
        let ours = entries(snippet);
        // TIM2 and both halves of the two doorbell lines, at least.
        assert!(ours.len() >= 5, "{snippet}");
        let mut differ = BTreeSet::new();
        for ((node, id), owner) in &ours {
            let theirs = reference
                .get(&(node.clone(), id.clone()))
                .unwrap_or_else(|| panic!("{manifest}: &{node} has no {id} in the reference"));
            if theirs != owner {
                differ.insert((node.as_str(), id.as_str()));
            }
        }
        assert_eq!(differ, expected.iter().copied().collect(), "{manifest}");
    }
}

/// The reference gives all of SRAM2 to the Cortex-M33 alone, so a board built from
/// it needs the IPC and debug window carved out.
#[test]
fn dk_reference_needs_the_shared_window_carved_out() {
    let directory =
        root().join("references/stm32mp257f-dk/CA35/DeviceTree/stm32mp257f-dk/optee-os");
    let read = |name: &str| {
        fs::read_to_string(directory.join(format!("stm32mp257f-stm32mp257f-dk-mx-{name}.dtsi")))
            .unwrap()
    };
    assert!(read("resmem").contains("reg = <0x0 0xa060000 0x0 0x20000>;"));
    let rif = read("rif");
    let sram2 = rif.split("&cm33_sram2 {").nth(1).unwrap();
    assert!(sram2.contains("RIF_CFEN, RIF_CID2_BF, RIF_CID2_BF, RIF_UNUSED)>;"));

    let snippet = &files(&melt_pot("Consortium.bringup"))[0].1;
    // The debug ring and the channel are adjacent and have the same owners.
    assert!(
        snippet.contains("reg = <0x0 0xa062000 0x0 0x6000>;"),
        "{snippet}"
    );
    assert!(snippet.contains("&risab4 {"));
    assert!(snippet.contains("RIF_CID1_BF|RIF_CID2_BF, RIF_CID1_BF|RIF_CID2_BF"));
}

#[test]
fn lpdma_stages_the_channel_grant_and_gate_on_mp25() {
    let source = format!("{HEADER}\n[peripheral.lpdma_channel3]\nowner = \"cm33\"\n");
    let result = rendered(&source);
    assert!(result.contains("lpdma: dma-controller@46210000"));
    assert!(result.contains("clocks = <&rcc CK_BUS_LPDMA>"));
    assert!(result.contains("&lpdma {\n\tst,protreg = <"));
    assert!(
        result
            .contains("RIF_HPDMA_CHANNEL(3), RIF_UNUSED, RIF_UNLOCK, RIF_NSEC, RIF_PRIV, RIF_CID2")
    );
    assert!(
        result.contains(
            "RIF_RCC_RESOURCE(86), RIF_UNUSED, RIF_UNLOCK, RIF_NSEC, RIF_NPRIV, RIF_CID2"
        )
    );

    for unsupported in ["stm32mp235fak3", "stm32mp215fak3"] {
        let source = source.replace("stm32mp257fak3", unsupported);
        assert!(compile_with_diagnostics(&source, Path::new("Consortium.toml")).is_err());
    }
}
