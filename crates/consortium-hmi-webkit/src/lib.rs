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

//! Linux kiosk applications using Cog and WPE WebKit.
//!
//! Register commands on [`Bridge`], attach it to `KioskApp` and load the
//! frontend before running the GLib main loop. The `cog` module wraps native
//! handles and GLib errors. Only the bridge is available outside Linux.
//!
//! Install the WPE WebKit, WPE, GLib and libsoup development packages and
//! libclang to build the native bindings.
//!
//! [Consortium guide](https://book.csti.dev/content/reference/expansion/index.html#user-interfaces)

pub use consortium_hmi::Bridge;

#[cfg(target_os = "linux")]
mod app;
#[cfg(target_os = "linux")]
mod bridge;
#[cfg(target_os = "linux")]
pub mod cog;

#[cfg(target_os = "linux")]
pub use app::KioskApp;
