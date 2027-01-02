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

//! Type-state entry points for configuration compilation.

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
};

use consortium_data::config::{Board, Config, LintLevel, VisibleCore};

use crate::{
    CfgError,
    analysis::{self, Analyses},
    diag::{Code, DiagCtxt, Diagnostic, ErrorGuaranteed, Label, RenderedDiagnostics},
    freeze,
    ir::{IrBuilder, SystemIr},
    legalize,
    resolve::{Report, Resolver, Validation, bsp, clocks, path},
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
    diagnostics: Vec<Diagnostic>,
}

pub fn parse(src: &str, path: &Path, dcx: &mut DiagCtxt) -> Result<Parsed, ErrorGuaranteed> {
    Ok(Parsed {
        manifest: parse_manifest(src, path, dcx)?,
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
    run(
        src,
        path,
        linux,
        Validation::SourceOrder,
        &mut dcx,
        |_, _| {},
    )
    .map_err(|_| dcx.render(path, src, &SourceMap::new(src)))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Stage {
    Parsed,
    Resolved,
    Frozen,
}

/// A graph for read-only views. Its resources may contain conflicting claims.
pub struct Inspection {
    pub ir: Option<SystemIr>,
    pub stage: Stage,
    pub diagnostics: Vec<Diagnostic>,
}

pub fn inspect(src: &str, path: &Path) -> Inspection {
    inspect_for_linux(src, path, None)
}

pub fn inspect_for_linux(src: &str, path: &Path, linux: Option<&Path>) -> Inspection {
    let mut dcx = DiagCtxt::default();
    let mut ir = None;
    let mut stage = Stage::Parsed;
    let validation = if linux.is_some() {
        Validation::SourceOrder
    } else {
        Validation::Resolve
    };
    let result = run(src, path, linux, validation, &mut dcx, |at, graph| {
        stage = at;
        ir = Some(graph.clone());
    });
    if let Ok(frozen) = result {
        ir = Some(frozen.ir);
        stage = Stage::Frozen;
    }
    Inspection {
        ir,
        stage,
        diagnostics: dcx.diagnostics().to_vec(),
    }
}

fn run(
    src: &str,
    path: &Path,
    linux: Option<&Path>,
    validation: Validation,
    dcx: &mut DiagCtxt,
    mut retain: impl FnMut(Stage, &SystemIr),
) -> Result<Frozen, ErrorGuaranteed> {
    let manifest = parse_manifest(src, path, dcx)?;
    let target = load_target(&manifest, dcx)?;
    let mut builder = resolve_inputs(&manifest, &target, validation, dcx, |ir| {
        retain(Stage::Resolved, ir)
    })?;
    if let Some(linux) = linux
        && (!manifest.ipc.channels.is_empty()
            || !manifest.dbg.cores.is_empty()
            || !builder.0.remoteproc.is_empty()
            || !manifest.gpio.is_empty()
            || !manifest.clock.is_empty()
            || manifest.peripheral.values().any(|driver| {
                !driver.pin.is_empty() || !driver.device.is_empty() || driver.clock.is_some()
            }))
    {
        let base = crate::emit::linux::BaseTree::load(linux, &target.chip, manifest.board.as_ref())
            .map_err(|error| {
                let at = crate::resolve::path("board").key(match manifest.board {
                    Some(Board::Custom { .. }) => "dts",
                    _ => "devkit",
                });
                dcx.emit_error(Diagnostic::from_cfg_error(&error).at(at))
            })?;
        crate::emit::linux::validate_rpmsg(&base, &builder.0.rpmsg).map_err(|error| {
            dcx.emit_error(
                Diagnostic::from_cfg_error(&error).at(crate::resolve::path("ipc").key("channel")),
            )
        })?;
        builder.0.target.base = Some(Arc::new(base));
        bsp::import(&mut builder)
            .map_err(|error| dcx.emit_error(Diagnostic::from_cfg_error(&error)))?;
    }

    let legalized = Resolved { manifest, builder }.legalize(dcx)?;
    legalized.freeze_with(dcx, |ir| retain(Stage::Frozen, ir))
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
        let builder = resolve_inputs(&self.manifest, &target, Validation::Resolve, dcx, |_| {})?;
        Ok(Resolved {
            manifest: self.manifest,
            builder,
        })
    }
}

impl Resolved {
    /// Adds the implicit resources used by the target's generated bring-up.
    pub fn legalize(mut self, dcx: &mut DiagCtxt) -> Result<Legalized, ErrorGuaranteed> {
        legalize::apply(&self.manifest, &mut self.builder, dcx)?;
        crate::resolve::executor::check(&self.manifest, &self.builder, dcx)?;
        let notices = collect(dcx, |report| {
            clocks::resolve(&self.manifest, &mut self.builder, report)
        })?;
        for (error, path, level) in notices {
            let mut diagnostic = Diagnostic::from_cfg_error(&error).at(path);
            diagnostic.level = level;
            dcx.emit(diagnostic);
        }
        Ok(Legalized(self))
    }
}

impl Legalized {
    pub fn freeze(self, dcx: &mut DiagCtxt) -> Result<Frozen, ErrorGuaranteed> {
        self.freeze_with(dcx, |_| {})
    }

    fn freeze_with(
        self,
        dcx: &mut DiagCtxt,
        retain: impl FnOnce(&SystemIr),
    ) -> Result<Frozen, ErrorGuaranteed> {
        let Resolved { manifest, builder } = self.0;
        let ir = collect(dcx, |report| {
            let ir = freeze::freeze(builder, report)?;
            // Conflicts were reported while sorting and remapping the graph.
            // Inspection can display that graph even when collect rejects it.
            retain(&ir);
            Ok(ir)
        })?;
        let notices = collect(dcx, |report| {
            crate::resolve::secure_stage::check(&ir, report)
        })?;
        collect(dcx, |report| {
            crate::emit::platform::stm32mp2::plan(&ir, report)
        })?;
        collect(dcx, |report| {
            crate::emit::platform::imx95::plan(&ir, report)
        })?;
        let previous_errors = dcx.error_count();
        for (error, path) in notices {
            let mut diagnostic = Diagnostic::from_cfg_error(&error).at(path);
            diagnostic.level = match manifest.lints.suspend_unsupported {
                LintLevel::Allow => continue,
                LintLevel::Warn => crate::diag::Level::Warning,
                LintLevel::Deny => crate::diag::Level::Error,
            };
            dcx.emit(diagnostic);
        }
        dcx.result_since(previous_errors)?;
        suspend_lint(&manifest, dcx)?;
        freeze::report_unknowns(&ir, dcx);
        Ok(Frozen {
            manifest,
            ir,
            analyses: OnceLock::new(),
            diagnostics: dcx.diagnostics().to_vec(),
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

    pub fn diagnostics(&self) -> &[Diagnostic] {
        &self.diagnostics
    }

    /// Computes the shared analysis once, then reuses it for each backend.
    pub fn analyses(&self) -> Result<&Analyses, CfgError> {
        self.analyses
            .get_or_init(|| analysis::compute(self))
            .as_ref()
            .map_err(Clone::clone)
    }
}

fn suspend_lint(manifest: &Config, dcx: &mut DiagCtxt) -> Result<(), ErrorGuaranteed> {
    let level = manifest.lints.suspend_unsupported;
    if matches!(level, LintLevel::Allow) {
        return Ok(());
    }
    let at = manifest
        .gpio
        .iter()
        .find(|(_, gpio)| gpio.owner == VisibleCore::Ap && gpio.use_.is_some())
        .map(|(pad, _)| path("gpio").key(pad))
        .or_else(|| {
            manifest
                .peripheral
                .iter()
                .filter(|(_, driver)| driver.owner == VisibleCore::Ap && !driver.pin.is_empty())
                .map(|(name, _)| name)
                .min()
                .map(|name| path("peripheral").key(name).key("pin"))
        });
    if let Some(at) = at {
        let mut diagnostic = Diagnostic::from_cfg_error(&CfgError::SuspendUnsupported).at(at);
        if matches!(level, LintLevel::Deny) {
            return Err(dcx.emit_error(diagnostic));
        }
        diagnostic.level = crate::diag::Level::Warning;
        dcx.emit(diagnostic);
    }
    Ok(())
}

fn resolve_inputs(
    config: &Config,
    target: &Target,
    validation: Validation,
    dcx: &mut DiagCtxt,
    mut retain: impl FnMut(&SystemIr),
) -> Result<IrBuilder, ErrorGuaranteed> {
    let resolver = Resolver { config, target };
    collect(dcx, |report| {
        if target.database.platform.scmi.is_empty() {
            let remoteproc = resolver.validate_with(validation, report)?;
            let builder = resolver.resolve(remoteproc, report)?;
            retain(&builder.0);
            return Ok(builder);
        }

        let mut pending = Vec::new();
        let builder = {
            let mut defer = |error, primary, secondary| {
                pending.push((error, primary, secondary));
                Ok(())
            };
            resolver
                .validate_with(validation, &mut defer)
                .and_then(|remoteproc| resolver.resolve(remoteproc, &mut defer))
        };
        if let Ok(builder) = &builder {
            retain(&builder.0);
        }
        if !pending.is_empty()
            && let Ok(builder) = &builder
        {
            // A reserved mailbox can also lack a requested party or memory
            // grant. Prefer the reservation for that channel, while retaining
            // diagnostics from the rest of the manifest.
            let mut reserved = HashSet::new();
            freeze::check_scmi(&builder.0, &mut |error, primary, secondary| {
                if let Some(index) = primary.ipc_channel_index() {
                    reserved.insert(index);
                }
                report(error, primary, secondary)
            })?;
            pending.retain(|(_, primary, _)| {
                primary
                    .ipc_channel_index()
                    .is_none_or(|index| !reserved.contains(&index))
            });
        }
        for (error, primary, secondary) in pending {
            report(error, primary, secondary)?;
        }
        builder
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
    if let CfgError::BspPad { file, line, .. }
    | CfgError::BoardClock { file, line, .. }
    | CfgError::BoardClockExpectation { file, line, .. } = error
    {
        diagnostic.labels.push(Label {
            origin: Origin::External {
                file: file.clone(),
                line: *line,
            },
            message: if matches!(
                error,
                CfgError::BoardClock { .. } | CfgError::BoardClockExpectation { .. }
            ) {
                "BSP clock declaration"
            } else {
                "BSP pinctrl group"
            }
            .into(),
            primary: false,
        });
    }
    if let Some(path) = secondary {
        diagnostic.labels.push(Label {
            origin: Origin::Manifest(path),
            message: "also declared here".into(),
            primary: false,
        });
    }
    diagnostic
}

fn parse_manifest(
    content: &str,
    manifest_path: &Path,
    dcx: &mut DiagCtxt,
) -> Result<Config, ErrorGuaranteed> {
    let mut config: Config = toml::from_str(content).map_err(|error| {
        let mut diagnostic = Diagnostic::error(Code::MANIFEST, error.message());
        if let Some(span) = error.span() {
            diagnostic.labels.push(Label {
                origin: Origin::Parse(span),
                message: String::new(),
                primary: true,
            });
        }
        dcx.emit_error(diagnostic)
    })?;
    if let Some(board) = &mut config.board {
        match board {
            Board::Custom { dts, include_dirs } => {
                if dts.file_name().is_none() {
                    return Err(dcx.emit_error(
                        Diagnostic::error(Code::MANIFEST, "expected a board DTS file")
                            .at(path("board").key("dts")),
                    ));
                }
                let dir = manifest_path.parent().unwrap_or(Path::new("."));
                *dts = dir.join(&*dts);
                for include in include_dirs {
                    *include = dir.join(&*include);
                }
            }
            Board::Devkit { devkit }
                if consortium_data::config::board::preset(devkit).is_none() =>
            {
                return Err(dcx.emit_error(
                    Diagnostic::error(Code::MANIFEST, format!("unknown development kit {devkit:?}. Use [board] dts for a custom board file"))
                        .at(path("board").key("devkit")),
                ));
            }
            _ => {}
        }
    }
    Ok(config)
}

fn load_target(config: &Config, dcx: &mut DiagCtxt) -> Result<Target, ErrorGuaranteed> {
    let target = Target::load(&config.profile.chip)
        .map_err(|error| report_target_error(&error.into(), dcx))?;
    if let Some(preset) = config.board.as_ref().and_then(Board::preset)
        && target.database.name != preset.family
    {
        return Err(dcx.emit_error(
            Diagnostic::error(
                Code::MANIFEST,
                format!(
                    "{} requires {}, but profile.chip selects {}",
                    preset.source, preset.family, target.database.name
                ),
            )
            .at(path("board").key("devkit")),
        ));
    }
    Ok(target)
}

fn report_target_error(error: &CfgError, dcx: &mut DiagCtxt) -> ErrorGuaranteed {
    dcx.emit_error(Diagnostic::from_cfg_error(error).at(path("profile").key("chip")))
}
