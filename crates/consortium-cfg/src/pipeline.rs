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

//! Type-state entry points for the M1 configuration pipeline.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use consortium_cfg_common::config::{Config, VisibleCore};

use crate::{
    CfgError,
    components::remoteproc::RemoteprocMemoryLayout,
    diag::{Code, DiagCtxt, Diagnostic, ErrorGuaranteed, Label},
    freeze,
    ir::{IrBuilder, SystemIr},
    legalize,
    resolve::{Report, Resolver, Validation, path},
    source::{ManifestPath, Origin, SourceMap},
    target::Target,
};

type RemoteprocLayouts = HashMap<VisibleCore, RemoteprocMemoryLayout>;

pub struct Parsed {
    manifest: Config,
    source: SourceMap,
    path: PathBuf,
}

pub struct Resolved {
    manifest: Config,
    builder: IrBuilder,
}

pub struct Legalized(Resolved);

#[derive(Debug)]
pub struct Frozen {
    manifest: Config,
    ir: SystemIr,
}

pub fn parse(src: &str, path: &Path, dcx: &mut DiagCtxt) -> Result<Parsed, ErrorGuaranteed> {
    Ok(Parsed {
        manifest: parse_manifest(src, dcx)?,
        source: SourceMap::new(src),
        path: path.to_owned(),
    })
}

pub fn compile(src: &str, path: &Path, dcx: &mut DiagCtxt) -> Result<Frozen, ErrorGuaranteed> {
    parse(src, path, dcx)?
        .resolve(dcx)?
        .legalize(dcx)?
        .freeze(dcx)
}

impl Parsed {
    pub fn manifest(&self) -> &Config {
        &self.manifest
    }
    pub fn source_map(&self) -> &SourceMap {
        &self.source
    }
    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn resolve(self, dcx: &mut DiagCtxt) -> Result<Resolved, ErrorGuaranteed> {
        let target = load_target(&self.manifest, dcx)?;
        let builder = resolve_inputs(&self.manifest, &target, dcx)?;
        Ok(Resolved {
            manifest: self.manifest,
            builder,
        })
    }
}

impl Resolved {
    /// Adds the implicit resources used by the target's generated bring-up.
    pub fn legalize(mut self, _dcx: &mut DiagCtxt) -> Result<Legalized, ErrorGuaranteed> {
        legalize::apply(&self.manifest, &mut self.builder);
        Ok(Legalized(self))
    }
}

impl Legalized {
    pub fn freeze(self, dcx: &mut DiagCtxt) -> Result<Frozen, ErrorGuaranteed> {
        let Resolved { manifest, builder } = self.0;
        let ir = collect(dcx, |report| freeze::freeze(builder, report))?;
        freeze::report_unknowns(&ir, dcx);
        Ok(Frozen { manifest, ir })
    }
}

impl Frozen {
    pub fn manifest(&self) -> &Config {
        &self.manifest
    }
    pub fn ir(&self) -> &SystemIr {
        &self.ir
    }
}

pub(crate) fn freeze_inputs(
    config: &Config,
    target: Target,
    dcx: &mut DiagCtxt,
) -> Result<Frozen, ErrorGuaranteed> {
    let resolver = Resolver {
        config,
        target: &target,
    };
    // Keep the Session diagnostic ordering while it remains a builder entry point.
    let remoteproc = validate(&resolver, dcx)?;
    let builder = collect(dcx, |report| resolver.resolve(remoteproc, report))?;
    Resolved {
        manifest: config.clone(),
        builder,
    }
    .legalize(dcx)?
    .freeze(dcx)
}

pub(crate) fn freeze_first_error(config: &Config, target: Target) -> Result<Frozen, CfgError> {
    let resolver = Resolver {
        config,
        target: &target,
    };
    let report = &mut |error, _, _| Err(error);
    let remoteproc = resolver.validate_with(Validation::Resolve, report)?;
    let mut builder = resolver.resolve(remoteproc, report)?;
    legalize::apply(config, &mut builder);
    let ir = freeze::freeze(builder, report)?;
    Ok(Frozen {
        manifest: config.clone(),
        ir,
    })
}

fn resolve_inputs(
    config: &Config,
    target: &Target,
    dcx: &mut DiagCtxt,
) -> Result<IrBuilder, ErrorGuaranteed> {
    let resolver = Resolver { config, target };
    let remoteproc = collect(dcx, |report| {
        resolver.validate_with(Validation::Resolve, report)
    })?;
    collect(dcx, |report| resolver.resolve(remoteproc, report))
}

pub(crate) fn validate(
    resolver: &Resolver<'_>,
    dcx: &mut DiagCtxt,
) -> Result<RemoteprocLayouts, ErrorGuaranteed> {
    collect(dcx, |report| {
        resolver.validate_with(Validation::Session, report)
    })
}

fn collect<T>(
    dcx: &mut DiagCtxt,
    run: impl FnOnce(&mut Report<'_>) -> Result<T, CfgError>,
) -> Result<T, ErrorGuaranteed> {
    let before = dcx.error_count();
    let result = run(&mut |error, primary, secondary| {
        dcx.emit(diagnostic(&error, primary, secondary));
        Ok(())
    });
    dcx.result_since(before)?;
    result.map_err(|error| dcx.emit_error(Diagnostic::from_cfg_error(&error)))
}

fn diagnostic(
    error: &CfgError,
    primary: ManifestPath,
    secondary: Option<ManifestPath>,
) -> Diagnostic {
    let mut diagnostic = Diagnostic::from_cfg_error(error).at(primary);
    if let Some(path) = secondary {
        diagnostic.labels.push(Label {
            origin: Origin::Manifest(path),
            message: "also declared here".into(),
            primary: false,
        });
    }
    diagnostic
}

pub(crate) fn parse_manifest(content: &str, dcx: &mut DiagCtxt) -> Result<Config, ErrorGuaranteed> {
    toml::from_str(content).map_err(|error| {
        let mut diagnostic = Diagnostic::error(Code::MANIFEST, error.message());
        if let Some(span) = error.span() {
            diagnostic.labels.push(Label {
                origin: Origin::Parse(span),
                message: String::new(),
                primary: true,
            });
        }
        dcx.emit_error(diagnostic)
    })
}

pub(crate) fn load_target(config: &Config, dcx: &mut DiagCtxt) -> Result<Target, ErrorGuaranteed> {
    Target::load(&config.profile.chip).map_err(|error| report_target_error(&error.into(), dcx))
}

pub(crate) fn report_target_error(error: &CfgError, dcx: &mut DiagCtxt) -> ErrorGuaranteed {
    dcx.emit_error(Diagnostic::from_cfg_error(error).at(path("profile").key("chip")))
}
