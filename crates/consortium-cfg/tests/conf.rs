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

//! End-to-end `Consortium.toml` -> IR -> codegen snapshots.
//!
//! Every `tests/configs/<name>/Consortium.toml` is parsed, lowered to the
//! `components` IR, and rendered to a per-config Markdown artifact at
//! `tests/configs/<name>/artifacts.snap`. The artifact bundles the three
//! generated outputs a build driver consumes:
//!
//! - `## UIO Definition`: the Linux-side `generic-uio` DTS nodes.
//! - `## NVIC Initialization`: per controller-core Cortex-M NVIC enablement.
//! - `## Initialization code`: per-core IPC endpoint construction, one
//!   `### <core>` aspect each.
//!
//! Outside CI (`CI` unset) a mismatch is accepted: the snapshot is rewritten and
//! the change is reviewed in git. Under CI it fails and writes
//! `artifacts.snap.actual`. `UPDATE_SNAPSHOTS` overrides either way: `0` always
//! fails on mismatch, any other value always accepts.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use consortium_cfg::analysis::Analyses;
use consortium_cfg::dts::ToDts;
use consortium_cfg::emit::linux::uio::RegLayout;
use consortium_cfg::{compile_with_diagnostics, emit::rust};
use consortium_data::config::VisibleCore;
use proc_macro2::TokenStream;

/// Pretty-print generated tokens by wrapping them in a function body, so both
/// item sequences (struct + impl) and statements (NVIC unmask blocks) format
/// cleanly and the snapshot fails if the output stops being valid Rust.
fn pretty(tokens: TokenStream) -> String {
    let wrapped: TokenStream = quote::quote! { fn _generated() { #tokens } };
    consortium_cfg::render(wrapped).expect("generated code should parse as Rust")
}

/// The `ty_crate` path used for generated message types in these fixtures.
fn ty_crate() -> syn::Path {
    syn::parse_str("::shared").unwrap()
}

/// Every distinct core that participates in any transceiver or owns a peripheral,
/// ordered with the AP first and controller cores sorted by name for stable
/// snapshots.
fn cores(ir: &Analyses) -> Vec<VisibleCore> {
    let mut seen: BTreeMap<String, VisibleCore> = BTreeMap::new();
    let mut has_ap = false;
    for t in ir.cores.ipc.transceivers() {
        for (core, _) in [&t.channel_primary, &t.channel_secondary] {
            if *core == VisibleCore::Ap {
                has_ap = true;
            } else {
                seen.insert(core.to_string(), *core);
            }
        }
    }

    // A controller core that owns a `[peripheral.*]` but sits on no channel
    // still gets generated bring-up (time driver, peripheral singletons), so
    // render it too: a peripheral-only manifest would otherwise snapshot nothing.
    for instance in &ir.cores.peripherals.instances {
        if instance.owner != VisibleCore::Ap {
            seen.insert(instance.owner.to_string(), instance.owner);
        }
    }

    let mut out = Vec::new();
    if has_ap {
        out.push(VisibleCore::Ap);
    }
    out.extend(seen.into_values());
    out
}

/// Renders the full Markdown artifact for one lowered manifest.
fn render(ir: &Analyses) -> String {
    let ty_crate = ty_crate();
    let mut md = String::new();

    md.push_str("# Generated artifacts\n\n");

    // ## UIO Definition
    md.push_str("## UIO Definition\n\n");
    if ir.linux.uio.devices.is_empty() {
        md.push_str("_No UIO devices._\n\n");
    } else {
        // Reserved-memory carveouts for the RAM-backed devices are aggregated
        // into one `/reserved-memory` container, rendered first.
        let carveouts: Vec<_> = ir
            .linux
            .uio
            .devices
            .iter()
            .flat_map(|(name, device)| device.reserved_memory_nodes(name.as_str()))
            .collect();
        if let Some(container) =
            consortium_cfg::emit::linux::uio::reserved_memory_container(carveouts, RegLayout::Wide)
        {
            md.push_str("### reserved-memory\n\n");
            md.push_str("```dts\n");
            md.push_str(container.to_dts().trim_end());
            md.push_str("\n```\n\n");
        }

        for (name, device) in &ir.linux.uio.devices {
            writeln!(md, "### {name}\n").unwrap();
            md.push_str("```dts\n");
            md.push_str(device.to_node(name.as_str()).to_dts().trim_end());
            md.push_str("\n```\n\n");
        }
    }

    // ## NVIC Initialization
    md.push_str("## NVIC Initialization\n\n");
    let mut any_nvic = false;
    for core in cores(ir) {
        if core == VisibleCore::Ap {
            continue;
        }
        if let Some(tokens) = ir
            .vectors
            .doorbells
            .nvic_enable(&core, &ir.cores.peripherals.hal_crate)
        {
            any_nvic = true;
            writeln!(md, "### {core}\n").unwrap();
            md.push_str("```rust\n");
            md.push_str(pretty(tokens).trim_end());
            md.push_str("\n```\n\n");
        }
    }
    if !any_nvic {
        md.push_str("_No controller-core doorbell interrupts._\n\n");
    }

    // ## Initialization code
    md.push_str("## Initialization code\n\n");
    for core in cores(ir) {
        // The AP renders its UIO bring-up + `init` wrapper; controller cores
        // render their per-core singleton resources and endpoint installers.
        writeln!(md, "### {core}\n").unwrap();
        md.push_str("```rust\n");
        md.push_str(pretty(rust::initialize(ir, core, &ty_crate)).trim_end());
        md.push_str("\n```\n\n");
    }

    md.trim_end().to_string()
}

/// Compares `actual` against the committed `path`, regenerating it when
/// [`accept_snapshots`] says so (or when the file is absent on first run).
fn assert_artifact(path: &Path, actual: &str) {
    let actual = format!("{}\n", actual.trim_end());
    let update = accept_snapshots();

    match fs::read_to_string(path) {
        Ok(expected) if expected == actual => {}
        Ok(_) if update => {
            eprintln!("accepted snapshot change: {}", path.display());
            fs::write(path, &actual).expect("write updated snapshot");
        }
        Ok(expected) => {
            // Deliberately *not* `.snap.new`: that is the reject extension insta
            // claims, and `cargo insta accept`/`review` walks the whole project
            // accepting every `*.snap.new` it finds. These artifacts are plain
            // Markdown with no insta metadata header, so insta parses them with its
            // legacy-format reader, which silently eats leading lines as `key: value`
            // metadata until the first blank line — swallowing the `# Generated
            // artifacts` title — and rewrites the file with an empty `---\n{}\n---`
            // header. Keeping our rejects out of insta's namespace avoids that.
            let new_path = path.with_extension("snap.actual");
            fs::write(&new_path, &actual).expect("write .actual snapshot");
            panic!(
                "snapshot mismatch for {}\nwrote new output to {}\nrerun with UPDATE_SNAPSHOTS=1 (or outside CI) to accept\n\n--- expected ---\n{expected}\n--- actual ---\n{actual}",
                path.display(),
                new_path.display(),
            );
        }
        Err(_) => fs::write(path, &actual).expect("write initial snapshot"),
    }
}

/// Whether a snapshot mismatch rewrites the snapshot instead of failing:
/// `UPDATE_SNAPSHOTS` when set (`0` = never), otherwise whenever this is not a
/// CI run (GitHub Actions and most CI systems export `CI`).
fn accept_snapshots() -> bool {
    match std::env::var_os("UPDATE_SNAPSHOTS") {
        Some(value) => value != "0",
        None => std::env::var_os("CI").is_none(),
    }
}

/// The `tests/configs` directory next to this test file.
fn configs_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("configs")
}

#[test]
fn config_artifacts_match_snapshots() {
    let dir = configs_dir();
    let mut entries: Vec<_> = fs::read_dir(&dir)
        .expect("configs dir exists")
        .map(|e| e.expect("dir entry").path())
        .filter(|p| p.is_dir())
        .collect();
    entries.sort();

    assert!(!entries.is_empty(), "no config fixtures under {dir:?}");

    for config in entries {
        let manifest = config.join("Consortium.toml");
        let toml = fs::read_to_string(&manifest)
            .unwrap_or_else(|e| panic!("read {}: {e}", manifest.display()));

        let frozen = compile_with_diagnostics(&toml, &manifest)
            .unwrap_or_else(|e| panic!("parse {}: {e}", manifest.display()));
        let ir = frozen
            .analyses()
            .unwrap_or_else(|e| panic!("analyze {}: {e}", manifest.display()));

        let artifact = render(ir);
        assert!(
            !artifact.contains("impl Drop for Peripherals"),
            "generated Peripherals must support partial moves"
        );
        assert!(
            !artifact.contains("impl Drop for Channels"),
            "generated Channels must support partial moves"
        );
        assert_artifact(&config.join("artifacts.snap"), &artifact);
    }
}
