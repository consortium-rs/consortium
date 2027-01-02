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

use consortium_cfg::{
    compile,
    diag::{DiagCtxt, Level},
    eda,
    source::{Origin, SourceMap},
};
use serde_json::json;
use std::{fs, path::PathBuf, process::ExitCode};

#[derive(clap::Subcommand)]
pub enum Command {
    /// Check a KiCad 10 exported netlist against the manifest's pin assignments.
    Check {
        #[arg(long, default_value = "Consortium.toml")]
        manifest: PathBuf,
        #[arg(long)]
        netlist: PathBuf,
        /// SoC reference designator, e.g. U1. Otherwise match by ball set.
        #[arg(long = "ref")]
        reference: Option<String>,
        #[arg(long, value_enum, default_value = "text")]
        format: Format,
    },
}

#[derive(Clone, clap::ValueEnum)]
pub enum Format {
    Text,
    Json,
}

pub fn run(
    Command::Check {
        manifest,
        netlist,
        reference,
        format,
    }: Command,
) -> ExitCode {
    let src = match fs::read_to_string(&manifest) {
        Ok(src) => src,
        Err(e) => {
            eprintln!("{}: {e}", manifest.display());
            return ExitCode::FAILURE;
        }
    };
    let map = SourceMap::new(&src);
    let mut dcx = DiagCtxt::default();
    let coverage = compile(&src, &manifest, &mut dcx).ok().and_then(|frozen| {
        let data = fs::read_to_string(&netlist);
        eda::check(
            &frozen,
            &netlist,
            data.as_deref(),
            reference.as_deref(),
            &mut dcx,
        )
    });
    match format {
        Format::Text => {
            if !dcx.diagnostics().is_empty() {
                eprintln!("{}", dcx.render(&manifest, &src, &map));
            }
            if let Some(c) = coverage {
                println!(
                    "{} of {} assigned pads had a stated function",
                    c.stated, c.assigned
                );
            }
        }
        Format::Json => {
            let diagnostics: Vec<_> = dcx.diagnostics().iter().map(|d| {
                let labels: Vec<_> = d.labels.iter().map(|l| {
                    let mut label = match &l.origin {
                        Origin::Manifest(p) => json!({"file": manifest, "path": p.to_string(), "range": map.span(p)}),
                        Origin::Parse(span) => json!({"file": manifest, "range": span}),
                        Origin::External { file, line } => json!({"file": file, "line": line}),
                    };
                    label["message"] = json!(l.message);
                    label["primary"] = json!(l.primary);
                    label
                }).collect();
                let level = match d.level {
                    Level::Error => "error",
                    Level::Warning => "warning",
                    Level::Note => "note",
                };
                json!({
                    "code": d.code.as_str(), "level": level, "message": d.message,
                    "labels": labels, "notes": d.notes, "help": d.help
                })
            }).collect();
            let coverage = coverage.map(|c| json!({"assigned": c.assigned, "stated": c.stated}));
            println!(
                "{}",
                json!({"schema": 1, "diagnostics": diagnostics, "coverage": coverage})
            );
        }
    }
    if dcx.diagnostics().iter().any(|d| d.level == Level::Error) {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
