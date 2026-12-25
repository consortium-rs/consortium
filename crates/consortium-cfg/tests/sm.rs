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

//! The i.MX 95/952 System Manager snippet and report staged under
//! `dist/platform/` (SUP-C3.5), and the host-side proof that the boards'
//! fixed System Manager configurations already grant what the melt-pot
//! board tests ask for.

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

use consortium_cfg::{compile_with_diagnostics, emit::platform};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn files(source: &str, path: &Path) -> Vec<(String, String)> {
    let frozen = compile_with_diagnostics(source, path).unwrap_or_else(|error| panic!("{error}"));
    platform::files(&frozen).unwrap()
}

fn snippet(files: &[(String, String)]) -> &str {
    &files
        .iter()
        .find(|(name, _)| name.ends_with("-sm.cfg.snippet"))
        .expect("an i.MX 95/952 manifest with an M7 stages a snippet")
        .1
}

fn rendered(files: &[(String, String)]) -> String {
    files
        .iter()
        .map(|(name, contents)| format!("==> {name}\n{contents}"))
        .collect()
}

/// One line of a logical machine: a resource with its grant keyword, or a
/// memory range (inclusive end).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Entry {
    name: String,
    keyword: String,
    range: Option<(u64, u64)>,
}

/// A configuration's (or snippet's) lines by logical machine name.
type Machines = BTreeMap<String, Vec<Entry>>;

/// Reads `configtool.pl` syntax far enough to compare grants. A snippet marks
/// its machines with `# LM name="..."` comments, a configuration with `LM<n>`
/// lines; `DOM<n>` lines end a machine.
fn parse(text: &str) -> Machines {
    let mut machines = Machines::new();
    let mut current: Option<String> = None;
    let mut pending = String::new();
    for raw in text.lines() {
        if let Some(name) = raw.strip_prefix("# LM name=\"") {
            current = Some(name.trim_end_matches('"').to_owned());
            continue;
        }
        let line = raw.split('#').next().unwrap().trim_end();
        if let Some(head) = line.strip_suffix('\\') {
            pending.push_str(head);
            pending.push(' ');
            continue;
        }
        let line = format!("{pending}{line}");
        pending.clear();
        let line = line.trim();
        let Some((name, rest)) = line.split_once(char::is_whitespace) else {
            continue;
        };
        let rest = rest.trim();
        if name.starts_with("LM") && name[2..].chars().all(|c| c.is_ascii_digit()) {
            current = rest
                .split(',')
                .find_map(|field| field.trim().strip_prefix("name="))
                .map(|name| name.trim_matches('"').to_owned());
            continue;
        }
        if name.starts_with("DOM") && name[3..].chars().all(|c| c.is_ascii_digit()) {
            current = None;
            continue;
        }
        let Some(machine) = &current else { continue };
        if name.ends_with(':') {
            continue;
        }
        let mut fields = rest.split(',').map(str::trim);
        let keyword = fields.next().unwrap_or_default().to_owned();
        let mut begin = None;
        let mut end = None;
        for field in fields {
            if let Some(value) = field.strip_prefix("begin=") {
                begin = Some(number(value));
            } else if let Some(value) = field.strip_prefix("end=") {
                end = Some(number(value));
            } else if let Some(value) = field.strip_prefix("size=") {
                end = Some(begin.expect("size after begin") + size(value) - 1);
            }
        }
        machines.entry(machine.clone()).or_default().push(Entry {
            name: name.to_owned(),
            keyword,
            range: begin.zip(end),
        });
    }
    machines
}

fn number(value: &str) -> u64 {
    u64::from_str_radix(value.trim_start_matches("0x").trim_start_matches("0X"), 16).unwrap()
}

fn size(value: &str) -> u64 {
    let (digits, unit) = value.split_at(value.len() - 1);
    match unit {
        "K" => digits.parse::<u64>().unwrap() << 10,
        "M" => digits.parse::<u64>().unwrap() << 20,
        _ => value.parse().unwrap(),
    }
}

/// The snippet lines `board` does not already satisfy, with why.
fn missing(snippet: &Machines, board: &Machines) -> Vec<String> {
    let mut out = Vec::new();
    for (machine, entries) in snippet {
        let granted = board.get(machine).map(Vec::as_slice).unwrap_or_default();
        for entry in entries {
            let satisfied = granted.iter().any(|have| {
                have.name == entry.name
                    && match (entry.keyword.as_str(), entry.range) {
                        ("OWNER", _) => have.keyword == "OWNER",
                        ("ACCESS", _) => matches!(have.keyword.as_str(), "OWNER" | "ACCESS"),
                        (want, Some((begin, end))) => {
                            (have.keyword == want || have.keyword == "EXEC")
                                && have
                                    .range
                                    .is_some_and(|(from, to)| from <= begin && end <= to)
                        }
                        _ => false,
                    }
            });
            if !satisfied {
                let range = entry
                    .range
                    .map_or_else(String::new, |(b, e)| format!(" {b:#x}..={e:#x}"));
                out.push(format!(
                    "LM \"{machine}\" lacks `{} {}`{range}",
                    entry.name, entry.keyword
                ));
            }
            if entry.keyword == "OWNER" {
                for (other, entries) in board {
                    if other != machine
                        && entries
                            .iter()
                            .any(|have| have.name == entry.name && have.keyword == "OWNER")
                    {
                        out.push(format!(
                            "LM \"{other}\" also owns `{}`, which the manifest gives \"{machine}\"",
                            entry.name
                        ));
                    }
                }
            }
        }
    }
    out
}

fn board(config: &str) -> Machines {
    parse(&fs::read_to_string(repo().join("submodules/imx-sm/configs").join(config)).unwrap())
}

// Consortium.rich.toml needs grants beyond the fixed FRDM image.
const MELT_POT: &[&str] = &[
    "Consortium.bringup.toml",
    "Consortium.dma.toml",
    "Consortium.hmi.toml",
    "Consortium.scmi.toml",
    "Consortium.tee.toml",
    "Consortium.toml",
];

/// The fixed FRDM-i.MX95 image boots `mx95frdmrpmsg.cfg`. Every line a
/// board test needs is already in it, so no board run waits on a System
/// Manager rebuild.
#[test]
fn frdm_rpmsg_grants_melt_pot_board_tests() {
    let frdm = board("other/mx95frdmrpmsg.cfg");
    assert!(
        frdm.contains_key("M7") && frdm.contains_key("AP"),
        "{frdm:?}"
    );
    let dir = repo().join("examples/melt-pot/imx95");
    for manifest in MELT_POT {
        let path = dir.join(manifest);
        let files = files(&fs::read_to_string(&path).unwrap(), &path);
        let gaps = missing(&parse(snippet(&files)), &frdm);
        assert!(gaps.is_empty(), "{manifest}: {gaps:#?}");
    }
}

#[test]
fn melt_pot_dma_matches_snapshot() {
    let path = repo().join("examples/melt-pot/imx95/Consortium.dma.toml");
    let files = files(&fs::read_to_string(&path).unwrap(), &path);
    insta::with_settings!({snapshot_path => "snapshots/sm", prepend_module_to_snapshot => false}, {
        insta::assert_snapshot!("melt_pot_dma", rendered(&files));
    });
}

#[test]
fn melt_pot_rich_matches_snapshot() {
    let path = repo().join("examples/melt-pot/imx95/Consortium.rich.toml");
    let files = files(&fs::read_to_string(&path).unwrap(), &path);
    insta::with_settings!({snapshot_path => "snapshots/sm", prepend_module_to_snapshot => false}, {
        insta::assert_snapshot!("melt_pot_rich", rendered(&files));
    });
}

/// The fixtures cover pins, a second MU, CAN and an LPI2C the FRDM keeps for
/// Linux; their gaps against each board are part of the snapshot.
#[test]
fn fixtures_match_snapshots() {
    let configs = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/configs");
    for (chip, board_config) in [
        ("imx95", "other/mx95frdmrpmsg.cfg"),
        ("imx952", "other/mx952frdmrpmsg.cfg"),
    ] {
        let path = configs.join(chip).join("Consortium.toml");
        let files = files(&fs::read_to_string(&path).unwrap(), &path);
        let gaps = missing(&parse(snippet(&files)), &board(board_config));
        let text = format!(
            "{}==> gaps against {board_config}\n{}\n",
            rendered(&files),
            gaps.join("\n")
        );
        insta::with_settings!({snapshot_path => "snapshots/sm", prepend_module_to_snapshot => false}, {
            insta::assert_snapshot!(chip, text);
        });
    }
}

/// `HIL P5`'s manifest: LPI2C1 belongs to the System Manager itself on the
/// FRDM, so the subset check names the line the board lacks.
#[test]
fn lpi2c1_is_not_granted_on_the_frdm() {
    let path = repo().join("examples/melt-pot/imx95/Consortium.bringup.toml");
    let source = format!(
        "{}\n[peripheral.lpi2c1]\nowner = \"cm7\"\n",
        fs::read_to_string(&path).unwrap()
    );
    let files = files(&source, &path);
    let gaps = missing(&parse(snippet(&files)), &board("other/mx95frdmrpmsg.cfg"));
    assert_eq!(
        gaps,
        [
            "LM \"M7\" lacks `LPI2C1 OWNER`",
            "LM \"SM\" also owns `LPI2C1`, which the manifest gives \"M7\"",
        ]
    );
}

/// `FLEXSPI` and `OTFAD` are one System Manager resource, `FLEXSPI1`: giving them
/// to different machines is a conflict, not two `OWNER` lines.
#[test]
fn one_resource_takes_one_owner() {
    let source = r#"
[profile]
chip        = "mimx9596xvt"
shared      = "./shared"
deploy_root = "/opt/consortium"

[endpoints]
linux = "./app"
cm7   = "./mcu"

[peripheral.flexspi]
owner = "cm7"

[peripheral.otfad]
owner = "ap"
"#;
    let error = compile_with_diagnostics(source, Path::new("Consortium.toml"))
        .expect_err("FLEXSPI1 cannot have two owners")
        .to_string();
    assert!(
        error.contains("share the System Manager resource FLEXSPI1"),
        "{error}"
    );
}

#[test]
fn no_snippet_without_an_m7() {
    let source = r#"
[profile]
chip        = "mimx9596xvt"
shared      = "./shared"
deploy_root = "/opt/consortium"

[endpoints]
linux = "./app"
"#;
    assert!(files(source, Path::new("Consortium.toml")).is_empty());
}

#[test]
fn parser_reads_continuations_and_sizes() {
    let machines = parse(
        "LM1 name=\"M7\", rpc=scmi\nOWNER: perm=rw\nLPUART3 OWNER, test\n\
         OCRAM EXEC, begin=0x020480000, size=256K\nCHANNEL db=0, \\\n  type=a2p\n\
         DOM3 name=\"X\"\nLPUART4 OWNER\n",
    );
    assert_eq!(
        machines["M7"],
        [
            Entry {
                name: "LPUART3".into(),
                keyword: "OWNER".into(),
                range: None
            },
            Entry {
                name: "OCRAM".into(),
                keyword: "EXEC".into(),
                range: Some((0x2048_0000, 0x204b_ffff))
            },
            Entry {
                name: "CHANNEL".into(),
                keyword: "db=0".into(),
                range: None
            },
        ]
    );
    assert_eq!(machines.len(), 1);
}

#[test]
fn steered_m7_peripherals_share_one_irqsteer_grant() {
    let path = repo().join("crates/consortium-cfg/tests/configs/imx952/Consortium.toml");
    let base = fs::read_to_string(&path).unwrap();
    let spi = format!("{base}\n[peripheral.lpspi9]\nowner = \"cm7\"\n");
    let staged = files(&spi, &path);
    let text = snippet(&staged);
    assert!(
        parse(text)["M7"]
            .iter()
            .any(|e| e.name == "IRQSTEER_M7" && e.keyword == "OWNER")
    );
    insta::with_settings!({snapshot_path => "snapshots/sm", prepend_module_to_snapshot => false}, {
        insta::assert_snapshot!("imx952_steered", text);
    });

    let both = format!("{spi}\n[peripheral.wakeup__gpt2]\nowner = \"cm7\"\n");
    let staged = files(&both, &path);
    let mut grants = snippet(&staged)
        .lines()
        .filter(|l| l.starts_with("IRQSTEER_M7 "));
    let grant = grants.next().unwrap();
    assert!(grant.contains("peripheral.lpspi9.owner"));
    assert!(grant.contains("peripheral.wakeup__gpt2.owner"));
    assert!(grants.next().is_none());

    let ap = format!("{base}\n[peripheral.lpspi9]\nowner = \"ap\"\n");
    assert!(!snippet(&files(&ap, &path)).contains("IRQSTEER_M7"));
}
