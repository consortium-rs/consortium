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

//! Type-state entry points for configuration compilation.

use std::{
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
};

use consortium_cfg_common::config::Config;

use crate::{
    CfgError,
    analysis::{self, Analyses},
    diag::{Code, DiagCtxt, Diagnostic, ErrorGuaranteed, Label, RenderedDiagnostics},
    freeze,
    ir::{IrBuilder, SystemIr},
    legalize,
    resolve::{Report, Resolver, Validation, path},
    source::{ManifestPath, Origin, SourceMap},
    target::Target,
};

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
    analyses: OnceLock<Result<Analyses, CfgError>>,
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

/// Compiles a manifest and renders any diagnostics against the original source.
pub fn compile_with_diagnostics(src: &str, path: &Path) -> Result<Frozen, RenderedDiagnostics> {
    compile_for_linux(src, path, None)
}

/// Compiles a manifest and imports its optional kernel base tree during resolution.
pub fn compile_for_linux(
    src: &str,
    path: &Path,
    linux: Option<&Path>,
) -> Result<Frozen, RenderedDiagnostics> {
    let mut dcx = DiagCtxt::default();
    let compile_for_report = |dcx: &mut DiagCtxt| {
        let manifest = parse_manifest(src, dcx)?;
        let target = load_target(&manifest, dcx)?;
        let mut builder = resolve_inputs(&manifest, &target, Validation::SourceOrder, dcx)?;
        if let Some(linux) = linux
            && (!manifest.ipc.channels.is_empty()
                || !manifest.dbg.cores.is_empty()
                || !builder.0.remoteproc.is_empty())
        {
            let base = crate::emit::linux::BaseTree::load(
                linux,
                &target.chip,
                manifest.profile.devkit.as_deref(),
                manifest.dts.base.as_deref(),
            )
            .map_err(|error| {
                let at = if manifest.dts.base.is_some() {
                    crate::resolve::path("dts").key("base")
                } else {
                    crate::resolve::path("profile").key("devkit")
                };
                dcx.emit_error(Diagnostic::from_cfg_error(&error).at(at))
            })?;
            builder.0.target.base = Some(Arc::new(base));
        }
        Resolved { manifest, builder }.legalize(dcx)?.freeze(dcx)
    };
    compile_for_report(&mut dcx).map_err(|_| dcx.render(path, src, &SourceMap::new(src)))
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
        let builder = resolve_inputs(&self.manifest, &target, Validation::Resolve, dcx)?;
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
        Ok(Frozen {
            manifest,
            ir,
            analyses: OnceLock::new(),
        })
    }
}

impl Frozen {
    pub fn manifest(&self) -> &Config {
        &self.manifest
    }
    pub fn ir(&self) -> &SystemIr {
        &self.ir
    }

    pub fn target(&self) -> &Target {
        self.ir.target()
    }

    /// Computes the shared analysis once, then reuses it for each backend.
    pub fn analyses(&self) -> Result<&Analyses, CfgError> {
        self.analyses
            .get_or_init(|| analysis::compute(self))
            .as_ref()
            .map_err(Clone::clone)
    }
}

fn resolve_inputs(
    config: &Config,
    target: &Target,
    validation: Validation,
    dcx: &mut DiagCtxt,
) -> Result<IrBuilder, ErrorGuaranteed> {
    let resolver = Resolver { config, target };
    let remoteproc = collect(dcx, |report| resolver.validate_with(validation, report))?;
    collect(dcx, |report| resolver.resolve(remoteproc, report))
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

fn parse_manifest(content: &str, dcx: &mut DiagCtxt) -> Result<Config, ErrorGuaranteed> {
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

fn load_target(config: &Config, dcx: &mut DiagCtxt) -> Result<Target, ErrorGuaranteed> {
    Target::load(&config.profile.chip).map_err(|error| report_target_error(&error.into(), dcx))
}

fn report_target_error(error: &CfgError, dcx: &mut DiagCtxt) -> ErrorGuaranteed {
    dcx.emit_error(Diagnostic::from_cfg_error(error).at(path("profile").key("chip")))
}
