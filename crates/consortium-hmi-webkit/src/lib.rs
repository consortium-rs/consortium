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

//! Cog/WPE WebKit backend for [`consortium_hmi`].
//!
//! `KioskApp` serves the compiled HMI and mounts the [`Bridge`] into the page.
//! It is built on `cog`, a small safe wrapper over `cogcore-sys` (Cog, GLib/GIO,
//! WPE and WebKit). Both are Linux-only; elsewhere the crate exports only the
//! re-exported [`Bridge`].
//!
//! # Place in the architecture
//!
//! **Expansion.** It depends on `consortium-hmi` and `cogcore-sys`, both in the same layer,
//! and on no kernel or other layer crate: the bridge is the whole interface an application
//! sees.
//!
//! The development notes' Architecture page describes the layers and their rules.

pub use consortium_hmi::Bridge;

#[cfg(target_os = "linux")]
mod app;
#[cfg(target_os = "linux")]
mod bridge;
#[cfg(target_os = "linux")]
pub mod cog;

#[cfg(target_os = "linux")]
pub use app::KioskApp;
