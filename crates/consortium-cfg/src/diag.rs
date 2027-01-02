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

//! Structured configuration diagnostics shared by validation and the builder.

use std::{fmt, path::Path};

use codespan_reporting::{
    diagnostic,
    files::{Files, SimpleFiles},
    term,
};

use crate::{
    CfgError,
    source::{ManifestPath, Origin, SourceMap},
};

/// Stable identifier for a configuration diagnostic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Code(&'static str);

impl Code {
    pub(crate) const NETLIST: Self = Self("CFG1101");
    pub(crate) const PART: Self = Self("CFG1102");
    pub(crate) const UNCONNECTED: Self = Self("CFG1103");
    pub(crate) const FUNCTION: Self = Self("CFG1104");
    pub(crate) const SHORT: Self = Self("CFG1105");
    pub(crate) const BUS_SWAP: Self = Self("CFG1106");
    pub(crate) const UNUSED_FUNCTION: Self = Self("CFG1107");

    pub(crate) const MANIFEST: Self = Self("CFG0001");
    pub(crate) const UNKNOWN_RESOURCE: Self = Self("CFG0004");
    pub(crate) const TIME_DRIVER: Self = Self("CFG0901");
    pub(crate) const EXECUTOR: Self = Self("CFG1001");

    pub fn as_str(self) -> &'static str {
        self.0
    }
}

impl CfgError {
    pub fn code(&self) -> Code {
        Code(match self {
            Self::Manifest(_) => return Code::MANIFEST,
            Self::Data(_) => "CFG0002",
            Self::DtsParse { .. } => "CFG0003",
            Self::OwnerNotVisible(..) => "CFG0101",
            Self::PeripheralNotOnCore { .. } => "CFG0102",
            Self::PinSignalUnknown { .. } => "CFG0103",
            Self::PinCannotCarry { .. } => "CFG0104",
            Self::PinNotInPackage { .. } => "CFG0105",
            Self::PinConflict { .. } => "CFG0106",
            Self::PadConfig(_) => "CFG0107",
            Self::GpioRule(_) => "CFG0108",
            Self::PeripheralProperty(_) => "CFG0109",
            Self::BusDevice(_) => "CFG0110",
            Self::BspPad { .. } => "CFG0111",
            Self::InvalidName(_) => "CFG0112",
            Self::SuspendUnsupported | Self::SecureStageSuspend { .. } => "CFG0113",
            Self::EndpointNotVisible { .. } => "CFG0114",
            Self::UnknownDoorbell { .. } => "CFG0201",
            Self::IpcEndpointNotVisible(..) => "CFG0202",
            Self::DoorbellPartyUnavailable { .. } => "CFG0203",
            Self::DoorbellChannelUnavailable { .. } => "CFG0204",
            Self::DoorbellChannelDuplicate { .. } => "CFG0205",
            Self::IpcCacheUnsupported { .. } => "CFG0206",
            Self::IpcRegionTooSmall { .. } => "CFG0207",
            Self::IpcAckChannelMissing { .. } => "CFG0208",
            Self::IpcAckChannelUnexpected { .. } => "CFG0209",
            Self::DbgHostNotLoggable => "CFG0301",
            Self::DbgCoreNotVisible { .. } => "CFG0302",
            Self::MemoryRegionNotSet => "CFG0401",
            Self::RegionNotVisible { .. } => "CFG0402",
            Self::RegionOutOfBounds { .. } => "CFG0403",
            Self::RegionOverlap { .. } => "CFG0404",
            Self::RegionEmpty { .. } => "CFG0405",
            Self::RegionNotMpuAligned { .. } => "CFG0406",
            Self::RegionNotCacheAligned { .. } => "CFG0407",
            Self::UioMmapLimit { .. } => "CFG0501",
            Self::RemoteprocNoContract { .. } => "CFG0601",
            Self::RemoteprocInvalidCore { .. } => "CFG0602",
            Self::RemoteprocNoEndpoint { .. } => "CFG0603",
            Self::RemoteprocInvalidLayout { .. } => "CFG0604",
            Self::RemoteprocOverlap { .. } => "CFG0606",
            Self::ResourceConflict { .. } => "CFG0701",
            Self::ScmiConflict { .. } => "CFG0702",
            Self::SecureStageUnmapped { .. } => "CFG0703",
            Self::SecureStageConflict { .. } => "CFG0704",
            Self::SecureStagePlan { .. } => "CFG0705",
            Self::RifUnmapped { .. } => "CFG0706",
            Self::RifConflict { .. } => "CFG0707",
            Self::SmUnmapped { .. } => "CFG0708",
            Self::ClockOption(_) => "CFG0801",
            Self::UnknownClock(_) => "CFG0802",
            Self::ClockConflict(_) => "CFG0803",
            Self::ClockPll(_) => "CFG0804",
            Self::UnreadableClock(_) => "CFG0805",
            Self::UncheckedClock(_) => "CFG0806",
            Self::ClockExpectation(_) | Self::BoardClockExpectation { .. } => "CFG0807",
            Self::ClockOscillator(_) => "CFG0808",
            Self::BoardClock { .. } => "CFG0809",
            Self::ImpreciseClock { .. } => "CFG0810",
            Self::BoardClockClaim(_) => "CFG0811",
            Self::ClockLimit(_) => "CFG0812",
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Error,
    Warning,
    Note,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Label {
    pub origin: Origin,
    pub message: String,
    pub primary: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    pub code: Code,
    pub level: Level,
    pub message: String,
    pub labels: Vec<Label>,
    pub notes: Vec<String>,
    pub help: Option<String>,
}

impl Diagnostic {
    pub fn error(code: Code, message: impl Into<String>) -> Self {
        Self {
            code,
            level: Level::Error,
            message: message.into(),
            labels: Vec::new(),
            notes: Vec::new(),
            help: None,
        }
    }

    pub(crate) fn from_cfg_error(error: &CfgError) -> Self {
        let mut diagnostic = Self::error(error.code(), error.to_string());
        if let CfgError::ScmiConflict {
            agent,
            source_configs,
            ..
        } = error
        {
            diagnostic.notes.push(format!(
                "The System Manager assigns this resource to SCMI agent {agent} in {}.",
                source_configs.join(", ")
            ));
        }
        if let CfgError::ImpreciseClock {
            tolerance: Some(hz),
            ..
        } = error
        {
            diagnostic.help = Some(format!(
                "set tolerance = {hz} (Hz) to cover the full clock range"
            ));
        }
        if let CfgError::EndpointNotVisible { .. } = error {
            diagnostic.help = Some(
                "some of the errors below may have the same cause, so check the chip's \
                 available cores before you retry"
                    .into(),
            );
        }
        diagnostic
    }

    pub(crate) fn at(mut self, path: ManifestPath) -> Self {
        self.labels.push(Label {
            origin: Origin::Manifest(path),
            message: String::new(),
            primary: true,
        });
        self
    }
}

/// Proof that the diagnostic context recorded an error.
#[derive(Debug, Clone, Copy)]
pub struct ErrorGuaranteed(());

#[derive(Debug, Default)]
pub struct DiagCtxt {
    diagnostics: Vec<Diagnostic>,
    errors: usize,
}

impl DiagCtxt {
    pub fn diagnostics(&self) -> &[Diagnostic] {
        &self.diagnostics
    }

    pub fn emit(&mut self, diagnostic: Diagnostic) {
        self.errors += usize::from(diagnostic.level == Level::Error);
        self.diagnostics.push(diagnostic);
    }

    pub(crate) fn emit_error(&mut self, diagnostic: Diagnostic) -> ErrorGuaranteed {
        self.emit(Diagnostic {
            level: Level::Error,
            ..diagnostic
        });
        ErrorGuaranteed(())
    }

    pub(crate) fn error_count(&self) -> usize {
        self.errors
    }

    pub(crate) fn result_since(&self, errors: usize) -> Result<(), ErrorGuaranteed> {
        if self.errors > errors {
            Err(ErrorGuaranteed(()))
        } else {
            Ok(())
        }
    }

    /// Renders diagnostics against the original manifest using plain terminal text.
    pub fn render(&self, path: &Path, source: &str, map: &SourceMap) -> RenderedDiagnostics {
        let mut files = SimpleFiles::new();
        let manifest = files.add(path.to_string_lossy().into_owned(), source.to_owned());
        let mut external_files = std::collections::BTreeMap::new();
        let config = term::Config::default();
        let mut output = String::new();
        for diagnostic in &self.diagnostics {
            let severity = match diagnostic.level {
                Level::Error => diagnostic::Severity::Error,
                Level::Warning => diagnostic::Severity::Warning,
                Level::Note => diagnostic::Severity::Note,
            };
            let labels = diagnostic.labels.iter().filter_map(|label| {
                let (file, span) = match &label.origin {
                    Origin::Manifest(path) => (manifest, map.span(path)?),
                    Origin::Parse(span) => (manifest, span.clone()),
                    Origin::External { file, line } => {
                        let id = *external_files.entry(file).or_insert_with(|| {
                            std::fs::read_to_string(file)
                                .ok()
                                .map(|source| files.add(file.display().to_string(), source))
                        });
                        let id = id?;
                        (id, files.line_range(id, line.saturating_sub(1)).ok()?)
                    }
                };
                let style = if label.primary {
                    diagnostic::LabelStyle::Primary
                } else {
                    diagnostic::LabelStyle::Secondary
                };
                Some(diagnostic::Label::new(style, file, span).with_message(&label.message))
            });
            let notes = diagnostic
                .notes
                .iter()
                .cloned()
                .chain(diagnostic.help.iter().map(|help| format!("help: {help}")));
            let rendered = diagnostic::Diagnostic::new(severity)
                .with_code(diagnostic.code.as_str())
                .with_message(&diagnostic.message)
                .with_labels(labels.collect())
                .with_notes(notes.collect());
            term::emit_to_string(&mut output, &config, &files, &rendered)
                .expect("manifest spans and in-memory diagnostic output are valid");
        }
        RenderedDiagnostics(output)
    }
}

/// Terminal text for errors crossing the build pipeline boundary.
#[derive(Debug)]
pub struct RenderedDiagnostics(String);

impl fmt::Display for RenderedDiagnostics {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0.trim_end())
    }
}

impl std::error::Error for RenderedDiagnostics {}

impl From<CfgError> for RenderedDiagnostics {
    fn from(error: CfgError) -> Self {
        Self(format!("error[{}]: {error}", error.code().as_str()))
    }
}
