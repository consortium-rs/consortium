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

//! Build, inspect and stage a Consortium project from `Consortium.toml`.
//!
//! `csti` is the command-line frontend for `consortium-builder` and
//! `consortium-cfg`. Use `csti --help` to list operations and `csti <command> --help`
//! for flags. Build output is staged locally.
//!
//! [Consortium guide](https://book.csti.dev/content/guide/build-and-deploy.html)

mod build;
mod check;
mod eda;
mod fetch;
mod new;
mod reporter;

use std::process::ExitCode;

use clap::{Parser, Subcommand};
use consortium_builder::pipeline::PipelineError;

use crate::build::BuildArgs;
use crate::check::CheckArgs;
use crate::fetch::FetchArgs;
use crate::new::NewArgs;

/// Build and package Consortium applications and runtimes.
#[derive(Parser)]
#[command(name = "csti", version, about)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Run the end-to-end build pipeline for a `Consortium.toml` manifest.
    Build(BuildArgs),

    /// Validate the manifest and type-check every Rust endpoint with
    /// `cargo check`, without building or packaging anything.
    Check(CheckArgs),

    /// Generate Rust modules and firmware linker maps without running Cargo.
    Generate {
        #[arg(long, default_value = "Consortium.toml")]
        manifest: std::path::PathBuf,
        /// Select metadata for one endpoint crate.
        #[arg(long)]
        endpoint_path: Option<std::path::PathBuf>,
        #[arg(long, default_value = "text", value_parser = ["text","json"])]
        format: String,
    },

    /// Compare board designs with the manifest.
    #[command(subcommand)]
    Eda(eda::Command),

    /// Download every dependency that build would need, so it can then run
    /// with `--offline`.
    Fetch(FetchArgs),

    /// Create a new Consortium project, from flags or interactively.
    New(NewArgs),
}

enum CliError {
    Message(String),
    Pipeline(Box<PipelineError>),
}

impl From<String> for CliError {
    fn from(message: String) -> Self {
        Self::Message(message)
    }
}

impl From<PipelineError> for CliError {
    fn from(error: PipelineError) -> Self {
        Self::Pipeline(Box::new(error))
    }
}

impl std::fmt::Display for CliError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Message(message) => write!(f, "error: {message}"),
            Self::Pipeline(error) => match error.as_ref() {
                PipelineError::Cfg(diagnostics) => diagnostics.fmt(f),
                error => write!(f, "error: {error}"),
            },
        }
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    let cli = Cli::parse();
    let result = match cli.command {
        Command::Build(args) => build::run(args).await,
        Command::Eda(command) => return eda::run(command),
        Command::Generate {
            manifest,
            endpoint_path,
            format,
        } => consortium_builder::run_generate(&manifest, endpoint_path.as_deref())
            .await
            .map_err(CliError::from)
            .and_then(|entries| {
                if format == "json" {
                    let json = if endpoint_path.is_some() {
                        serde_json::to_string(&entries[0])
                    } else {
                        serde_json::to_string(&entries)
                    };
                    println!("{}", json.map_err(|e| e.to_string())?);
                } else {
                    for entry in entries {
                        println!("{}", entry.out_dir.display());
                    }
                }
                Ok(())
            }),
        Command::Check(args) => check::run(args).await,
        Command::Fetch(args) => fetch::run(args).await,
        Command::New(args) => new::run(args).map_err(CliError::from),
    };

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("{err}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_requires_linux_checkout() {
        assert!(Cli::try_parse_from(["csti", "build"]).is_err());
        assert!(Cli::try_parse_from(["csti", "build", "--linux", "/src/linux"]).is_ok());
    }

    #[test]
    fn check_needs_no_linux_checkout() {
        assert!(Cli::try_parse_from(["csti", "check"]).is_ok());
        assert!(Cli::try_parse_from(["csti", "check", "--linux", "/src/linux"]).is_ok());
        // The remoteproc downgrade only means something when a DTS is rendered.
        assert!(Cli::try_parse_from(["csti", "check", "--skip-remoteproc-check"]).is_err());
    }

    #[test]
    fn new_needs_a_chip_unless_interactive() {
        assert!(Cli::try_parse_from(["csti", "new", "demo"]).is_err());
        assert!(Cli::try_parse_from(["csti", "new", "demo", "--chip", "stm32mp257f"]).is_ok());
        assert!(
            Cli::try_parse_from([
                "csti", "new", "demo", "--chip", "mimx9352", "--tee", "--hmi"
            ])
            .is_ok()
        );
        assert!(Cli::try_parse_from(["csti", "new", "demo", "--chip", "mimx9596"]).is_ok());
        assert!(Cli::try_parse_from(["csti", "new", "demo", "--chip", "mimx95"]).is_err());
        assert!(Cli::try_parse_from(["csti", "new", "-i"]).is_ok());
    }
}
