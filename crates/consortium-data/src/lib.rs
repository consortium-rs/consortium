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

//! The `Consortium.toml` schema and embedded hardware databases.
//!
//! Deserialize project settings with [`config`]. Look up device resources in
//! [`database`], the chip's peripherals in [`soc`], what one real-time core sees of
//! them in [`chipmap`], and package and pin information in [`package`] and [`signal`]. [`clock`] and [`sm`] describe
//! clock inputs and System Manager resources.
//!
//! Use `consortium-cfg` to validate a complete system and generate output.
//!
//! [Consortium guide](https://book.csti.dev/content/guide/manifest.html)
pub mod chipmap;
pub mod clock;
pub mod config;
pub mod database;
mod error;
mod family;
pub mod oscillator;
pub mod package;
pub mod signal;
pub mod sm;
pub mod soc;

pub use error::DataError;
