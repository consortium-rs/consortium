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

//! Build and stage Linux applications, controller firmware and optional TEE and HMI artifacts.
//!
//! - `run_fetch` downloads project dependencies and target components.
//! - `run_generate` prepares endpoint files without invoking Cargo.
//! - `run_check` generates endpoint sources and type-checks them.
//! - `run_pipeline` builds and stages the selected artifacts.
//!
//! Use `BuildReporter` for progress and `Compiler` for an individual build
//! stage. The `csti` CLI provides the command-line interface.
//!
//! [Consortium guide](https://book.csti.dev/content/guide/build-and-deploy.html)

#[cfg(feature = "build-script")]
pub mod build_script;

#[cfg(feature = "pipeline")]
mod compile;
#[cfg(feature = "pipeline")]
pub mod pipeline;
#[cfg(feature = "pipeline")]
pub mod progress;

#[cfg(feature = "pipeline")]
pub use compile::{
    Compiler,
    application::{
        ApplicationBuilder, ApplicationCompileError, ApplicationCompiler, ApplicationConfiguration,
    },
    deploy::systemd::{
        SystemdRestartPolicy, SystemdUnitConfig, render_unit as render_systemd_unit,
        write_unit as write_systemd_unit,
    },
    env::{CortexMcuCore, CstiWorkspace, HmiConfig},
    firmware::{FirmwareBuilder, FirmwareCompileError, FirmwareCompiler, FirmwareConfiguration},
    optee::{
        OPTEE_TARGET, OpteeBuilder, OpteeCompileError, OpteeCompiler, OpteeConfiguration,
        OpteeEnvironment,
    },
    web::{HmiBuildCommand, HmiCompileError, HmiCompiler, HmiConfiguration},
};
#[cfg(feature = "pipeline")]
pub use pipeline::{
    CargoOptions, PipelineConfig, PipelineError, PipelinePlan,
    check::{CheckConfig, CheckPlan, run as run_check},
    fetch::{FetchConfig, FetchPlan, run as run_fetch},
    generate::run as run_generate,
    run as run_pipeline,
};
#[cfg(feature = "pipeline")]
pub use progress::{BuildReporter, BuildStep};
