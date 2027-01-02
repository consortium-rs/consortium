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

//! Validate `Consortium.toml` and generate Rust and Linux configuration.
//!
//! Use [`compile_with_diagnostics`] to get a validated [`Frozen`] system or
//! rendered errors. For a view that retains partial results, use [`pipeline::inspect`].
//!
//! [`analysis`] computes shared layouts for [`emit`]. [`dts`] provides device tree
//! tools and [`eda`] checks exported netlists against pin assignments.
//!
//! [Consortium guide](https://book.csti.dev/content/guide/manifest.html)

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
