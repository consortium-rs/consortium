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

//! Cargo adapter for generated endpoint modules. Enable only the `build-script` feature.

use std::collections::BTreeMap;
use std::env;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::{Deserialize, Serialize};

// Mirror the config vocabulary without requiring the compiler in build scripts.
const OUT_DIR: &str = "CSTI_OUT_DIR";
const MANIFEST: &str = "CSTI_MANIFEST";
const CLI: &str = "CSTI";
pub(crate) const MODULE: &str = "consortium.gen.rs";
pub(crate) const MEMORY: &str = "memory.x";
pub(crate) const VERSION: u32 = 1;

/// Versioned response from `csti generate`. Paths are absolute for this invocation.
/// The response never needs to be stored in a checkout.
#[derive(Debug, Serialize, Deserialize)]
pub struct Generated {
    pub version: u32,
    pub endpoint: PathBuf,
    pub out_dir: PathBuf,
    pub inputs: Vec<PathBuf>,
    pub outputs: Vec<PathBuf>,
    pub env: BTreeMap<String, String>,
    pub link_search: Option<PathBuf>,
}

/// Files and settings available to the rest of an endpoint build script.
pub struct Configured {
    /// Canonical project cache directory, including the firmware linker map.
    pub out_dir: PathBuf,
    // Cargo directives only affect rustc, not the current build script.
    generated_env: Option<BTreeMap<String, String>>,
}

impl Configured {
    /// Test a manifest setting in both prepared and standalone builds.
    pub fn has_env(&self, key: &str) -> bool {
        match &self.generated_env {
            Some(values) => values.contains_key(key),
            None => {
                println!("cargo::rerun-if-env-changed={key}");
                env::var_os(key).is_some()
            }
        }
    }
}

/// Configure the current endpoint or fail its Cargo build with a diagnostic.
pub fn configure() -> Configured {
    try_configure().unwrap_or_else(|error| panic!("Consortium endpoint setup failed: {error}"))
}

/// Configure a project with a nonstandard default manifest, relative to the crate.
pub fn configure_with_manifest(manifest: impl AsRef<Path>) -> Configured {
    run(Some(manifest.as_ref()))
        .unwrap_or_else(|error| panic!("Consortium endpoint setup failed: {error}"))
}

/// Fallible variant of [`configure`]. A prepared build never launches the CLI.
pub fn try_configure() -> Result<Configured, String> {
    run(None)
}

fn run(default: Option<&Path>) -> Result<Configured, String> {
    for key in [OUT_DIR, MANIFEST, CLI] {
        println!("cargo::rerun-if-env-changed={key}");
    }
    let endpoint =
        PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").ok_or("missing CARGO_MANIFEST_DIR")?);
    if let Some(dir) = env::var_os(OUT_DIR) {
        let dir = PathBuf::from(dir);
        let memory = dir.join(MEMORY);
        track(&dir.join(MODULE))?;
        if memory.exists() {
            track(&memory)?;
            println!("cargo::rustc-link-search={}", dir.display());
        }
        println!("cargo::rustc-env={OUT_DIR}={}", dir.display());
        return Ok(Configured {
            out_dir: dir,
            generated_env: None,
        });
    }
    let manifest = env::var_os(MANIFEST)
        .map(PathBuf::from)
        .or_else(|| default.map(PathBuf::from))
        .map(|path| endpoint.join(path))
        .or_else(|| {
            endpoint
                .ancestors()
                .map(|dir| dir.join("Consortium.toml"))
                .find(|path| path.is_file())
        })
        .ok_or(
            "no Consortium.toml found above this crate. Set CSTI_MANIFEST to the manifest file",
        )?;
    let info = generate(&endpoint, &manifest)?;
    for path in info.inputs.iter().chain(&info.outputs) {
        track(path)?;
    }
    for (key, value) in &info.env {
        if key.contains(['\r', '\n', '=']) || value.contains(['\r', '\n']) {
            return Err("invalid environment directive in csti response".into());
        }
        println!("cargo::rustc-env={key}={value}");
    }
    if let Some(dir) = info.link_search {
        println!("cargo::rustc-link-search={}", dir.display());
    }
    // rust-analyzer indexes Cargo's OUT_DIR, but the project cache may be
    // outside the endpoint's source roots. Stage the already-rendered Rust
    // module there for direct Cargo builds. The linker uses the original map.
    let cargo_out = PathBuf::from(env::var_os("OUT_DIR").ok_or("missing Cargo OUT_DIR")?);
    let staged = cargo_out.join(MODULE);
    let module = std::fs::read(info.out_dir.join(MODULE)).map_err(|e| e.to_string())?;
    if !std::fs::read(&staged).is_ok_and(|old| old == module) {
        std::fs::write(&staged, module).map_err(|e| e.to_string())?;
    }
    track(&staged)?;
    println!("cargo::rustc-env={OUT_DIR}={}", cargo_out.display());
    Ok(Configured {
        out_dir: info.out_dir,
        generated_env: Some(info.env),
    })
}

fn generate(endpoint: &Path, manifest: &Path) -> Result<Generated, String> {
    let exe = env::var_os(CLI).unwrap_or_else(|| "csti".into());
    let result = Command::new(&exe)
        .arg("generate")
        .arg("--manifest")
        .arg(manifest)
        .arg("--endpoint-path")
        .arg(endpoint)
        .args(["--format", "json"])
        .stderr(Stdio::inherit())
        .output()
        .map_err(|e| {
            format!("cannot run {exe:?}: {e}. Install csti or set CSTI to its executable path")
        })?;
    if !result.status.success() {
        return Err(format!(
            "csti generate failed for {} ({}). Check the manifest and installed csti version",
            manifest.display(),
            result.status
        ));
    }
    let info: Generated = serde_json::from_slice(&result.stdout).map_err(|e| {
        format!(
            "incompatible csti generate response ({e}). Update csti and consortium-builder together"
        )
    })?;
    if info.version != VERSION || info.endpoint.canonicalize().ok() != endpoint.canonicalize().ok()
    {
        return Err(
            "unexpected endpoint or metadata version. Check CSTI_MANIFEST and update csti".into(),
        );
    }
    Ok(info)
}

fn track(path: &Path) -> Result<(), String> {
    if path.to_string_lossy().contains(['\r', '\n']) {
        return Err("Cargo paths cannot contain newlines".into());
    }
    if !path.is_file() {
        return Err(format!(
            "{} missing. Rerun csti or unset CSTI_OUT_DIR",
            path.display()
        ));
    }
    println!("cargo::rerun-if-changed={}", path.display());
    Ok(())
}

#[cfg(all(test, feature = "pipeline"))]
#[test]
fn adapter_matches_config_names() {
    use consortium_cfg::config::{CSTI_ENV, CSTI_MANIFEST_ENV, CSTI_OUT_DIR_ENV};
    assert_eq!(
        [CLI, MANIFEST, OUT_DIR],
        [CSTI_ENV, CSTI_MANIFEST_ENV, CSTI_OUT_DIR_ENV]
    );
}
