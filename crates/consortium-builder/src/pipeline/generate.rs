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

//! Publish rendered endpoint plans without starting Cargo.

use std::collections::hash_map::DefaultHasher;
use std::fs;
use std::hash::{Hash, Hasher};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use super::{ApplicationBuildPlan, FirmwareBuildPlan, PipelineError, check, load_manifest};
use crate::build_script::{Generated, MEMORY, MODULE, VERSION};
use consortium_cfg::Frozen;
use consortium_cfg::config::{NEVER_SLEEP_ENV, RPMSG_ENV, TEE_UUID_ENV};

/// Generate the project for a standalone Cargo invocation or an editor.
pub async fn run(
    manifest: &Path,
    endpoint: Option<&Path>,
) -> Result<Vec<Generated>, PipelineError> {
    let manifest_path = manifest
        .canonicalize()
        .map_err(|source| PipelineError::ManifestRead {
            path: manifest.display().to_string(),
            source,
        })?;
    let frozen = load_manifest(&manifest_path).await?;
    let config = check::CheckConfig {
        manifest_path,
        release: false,
        offline: true,
        linux: None,
        tee_toolchain: None,
        strict_remoteproc: true,
    };
    let mut plan = check::plan_check(&frozen, &config).await?;
    let requested = endpoint
        .map(|path| {
            path.canonicalize()
                .map_err(|e| PipelineError::Codegen(format!("{}: {e}", path.display())))
        })
        .transpose()?;
    if let Some(requested) = &requested {
        let matches = plan
            .firmware
            .iter()
            .map(|fw| &fw.config.path)
            .chain(plan.application.iter().map(|app| &app.config.path))
            .filter(|path| path.canonicalize().is_ok_and(|path| path == *requested))
            .count();
        if matches != 1 {
            return Err(PipelineError::Codegen(format!(
                "expected one Rust endpoint for {}, found {matches}. Check [endpoints] in {}",
                requested.display(),
                manifest.display()
            )));
        }
    }
    let mut entries = prepare(
        &frozen,
        &config.manifest_path,
        &mut plan.firmware,
        plan.application.as_mut(),
        &plan.placeholder_elfs,
    )?;
    if let Some(requested) = requested {
        entries.retain(|entry| entry.endpoint == requested);
    }
    Ok(entries)
}

fn io_error(path: &Path) -> impl FnOnce(io::Error) -> PipelineError + '_ {
    |source| PipelineError::GeneratedWrite {
        path: path.display().to_string(),
        source,
    }
}

// The caller holds the project lock. A reader sees a complete file even
// when another process is restoring an output deleted by cargo clean.
fn publish(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if fs::read(path).is_ok_and(|current| current == bytes) {
        return Ok(());
    }
    let dir = path.parent().expect("output has a directory");
    fs::create_dir_all(dir)?;
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    temp.write_all(bytes)?;
    temp.persist(path)?;
    Ok(())
}

pub(super) fn prepare(
    frozen: &Frozen,
    manifest: &Path,
    firmware: &mut [FirmwareBuildPlan],
    mut application: Option<&mut ApplicationBuildPlan>,
    placeholders: &[PathBuf],
) -> Result<Vec<Generated>, PipelineError> {
    let manifest = manifest.canonicalize().map_err(io_error(manifest))?;
    let root = manifest.parent().expect("manifest file");
    let mut inputs = vec![
        manifest.clone(),
        root.join(&frozen.manifest().profile.shared)
            .join("Cargo.toml"),
        root.join("Cargo.toml"),
    ];
    inputs.extend(firmware.iter().map(|fw| fw.config.path.join("Cargo.toml")));
    if let Some(app) = &application {
        inputs.push(app.config.path.join("Cargo.toml"));
    }
    inputs.retain(|path| path.is_file());

    // Hash the actual products of schema validation and chip lowering too.
    // Development builds with the same package version can render different code.
    let mut hash = DefaultHasher::new();
    env!("CARGO_PKG_VERSION").hash(&mut hash);
    VERSION.hash(&mut hash);
    for path in &inputs {
        fs::read(path).map_err(io_error(path))?.hash(&mut hash);
    }
    let mut maps = Vec::new();
    for fw in firmware.iter() {
        let layout = fw.config.remoteproc.as_ref().ok_or_else(|| {
            PipelineError::Codegen(format!("{} has no remoteproc memory contract", fw.core))
        })?;
        let memory = consortium_cfg::emit::rust::memory_x::render(layout)
            .map_err(|error| PipelineError::Codegen(error.to_string()))?;
        memory.hash(&mut hash);
        fw.generated.hash(&mut hash);
        maps.push(memory);
    }
    if let Some(app) = &application {
        app.generated.hash(&mut hash);
    }
    let base = root.join("target/consortium/generated");
    fs::create_dir_all(&base).map_err(io_error(&base))?;
    let lock = fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(base.join(".lock"))
        .map_err(io_error(&base))?;
    fs2::FileExt::lock_exclusive(&lock).map_err(io_error(&base))?;
    let base = base.join(format!("{:016x}", hash.finish()));
    inputs.push(std::env::current_exe().map_err(io_error(root))?);
    for path in placeholders {
        publish(path, &[]).map_err(io_error(path))?;
    }

    let mut entries = Vec::new();
    for (fw, memory) in firmware.iter_mut().zip(maps) {
        let config = &mut fw.config;
        let mut entry = emit(
            &base.join(fw.core.to_string()),
            &config.path,
            &mut config.workspace,
            &inputs,
            &fw.generated,
        )?;
        let path = entry.out_dir.join(MEMORY);
        publish(&path, memory.as_bytes()).map_err(io_error(&path))?;
        entry.outputs.push(path);
        entry.link_search = Some(entry.out_dir.clone());
        if config.never_sleep {
            entry.env.insert(NEVER_SLEEP_ENV.into(), "1".into());
        }
        if config
            .remoteproc
            .as_ref()
            .is_some_and(|layout| layout.rpmsg)
        {
            entry.env.insert(RPMSG_ENV.into(), "1".into());
        }
        entries.push(entry);
    }
    if let Some(app) = &mut application {
        let config = &mut app.config;
        let mut entry = emit(
            &base.join("linux"),
            &config.path,
            &mut config.workspace,
            &inputs,
            &app.generated,
        )?;
        entry.inputs.extend(app.debug_images.iter().cloned());
        entry.inputs.sort();
        if let Some(hmi) = &config.hmi {
            entry.env.extend(hmi.env_pairs());
        }
        if let Some(uuid) = &config.tee_uuid {
            entry.env.insert(TEE_UUID_ENV.into(), uuid.clone());
        }
        entries.push(entry);
    }
    Ok(entries)
}

fn emit(
    dir: &Path,
    endpoint: &Path,
    workspace: &mut Option<crate::CstiWorkspace>,
    inputs: &[PathBuf],
    code: &str,
) -> Result<Generated, PipelineError> {
    let workspace = workspace
        .as_mut()
        .ok_or_else(|| PipelineError::Codegen("missing endpoint workspace".into()))?;
    let path = dir.join(MODULE);
    publish(&path, code.as_bytes()).map_err(io_error(&path))?;
    let env = workspace
        .env_pairs()
        .into_iter()
        .map(|(key, value)| (key.into(), value.display().to_string()))
        .collect();
    workspace.out_dir = Some(dir.into());
    Ok(Generated {
        version: VERSION,
        endpoint: endpoint.canonicalize().map_err(io_error(endpoint))?,
        out_dir: dir.into(),
        inputs: inputs.to_vec(),
        outputs: vec![path],
        env,
        link_search: None,
    })
}
