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

//! Turns a `Consortium.toml` manifest into validated configuration, generated Rust,
//! and Linux integration artifacts.
//!
//! This is the crate that makes Consortium's "explicit cross-core contracts" idea
//! pay off. A manifest declares what the system *is* — which cores exist, which
//! memory windows they share, which doorbell rings which — and this crate checks
//! that against the chip's real capabilities, then emits the bring-up code and
//! device-tree nodes that make it so. Firmware and application authors never write
//! the address arithmetic, the UIO ids, or the doorbell wiring by hand.
//!
//! The [pipeline] parses and resolves the manifest, applies implicit target claims,
//! and freezes the resource graph. [analysis] computes shared hardware facts such
//! as memory layouts and UIO indices. [emit] uses those facts to produce Rust and
//! Linux device-tree source.
//!
//! The builder drives the backends and handles compilation, staging, and packaging.
//!
//! # Place in the architecture
//!
//! **Toolchain.** Validation, lowering and the emitters. Its interface with the other
//! layers is what it emits: the names generated code calls in a layer crate
//! (`impl_channel!`, `bind_interrupts!`, `<hal>::nvic::…`, `claim::install`, `stage!`)
//! are part of that crate's public API, so a rename there is a change here too. It links
//! into no target.
//!
//! It depends on a layer crate only for host-buildable facts, each through that crate's
//! `facts` module with default features off: `consortium_ipc_transport_memory::facts` (the
//! CIPC window geometry that sizes and validates channel windows) and
//! `consortium_pmi_cmse::facts` (the secure stage's table records and version hash). Its
//! dev-dependencies on the chip HALs, both `facts` crates' runtime sides and
//! `consortium-runtime-app` are tests that compile or check generated code, which is
//! allowed.
//!
//! The development notes' Architecture page describes the layers and their rules.
//!
//! # Generated code
//!
//! The output is `src/consortium.gen.rs` in each endpoint crate, which the crate
//! `include!`s. It defines `Config`, endpoint-local `Peripherals` and `Channels`,
//! and synchronous `init(config)`. Init performs local platform bring-up and
//! installs unsplit transports; application code connects each channel token
//! independently before use.
//!
//! Because a generated crate cannot be `cargo check`ed before the pipeline has run,
//! the melt-pot endpoint crates are excluded from the workspace.
//!
//! The schema lives in `consortium-data` and is re-exported as [`config`]. Resolver,
//! analysis, and
//! output snapshots under `tests/` cover the existing manifest formats.

pub mod analysis;
pub mod diag;
pub mod dts;
pub mod eda;
pub mod emit;
pub mod error;
mod freeze;
pub mod ir;
mod legalize;
pub mod pipeline;
pub mod render;
mod resolve;
pub mod source;
pub mod target;

pub use render::render;

// The chip-family database and per-core chip maps live in `consortium-data`.
// Re-export them under their historical paths so existing `crate::database` /
// `crate::chipmap` references keep resolving.
pub use consortium_data::{chipmap, database, signal};

pub use consortium_data::config;
pub use error::CfgError;
pub use pipeline::{
    Frozen, Inspection, Legalized, Parsed, Resolved, Stage, compile, compile_with_diagnostics,
    inspect, parse,
};
