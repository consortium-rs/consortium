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

//! Implementations of every Consortium procedural macro.
//!
//! `consortium-macros` is the `proc-macro = true` facade: each of its entry points
//! converts `proc_macro::TokenStream` to `proc_macro2` and calls the function of the
//! same name here. Keeping the logic in an ordinary library is what lets
//! `tests/*.rs` snapshot the expansions with `insta` (a proc-macro crate cannot be
//! called from its own tests).
//!
//! | Family  | Functions                                             | Facade feature |
//! | ------- | ----------------------------------------------------- | -------------- |
//! | IPC     | [`derive_ipc_safe`], [`derive_schema`]                | `ipc`          |
//! | logging | [`expand_captures`]                                   | `log`          |
//! | runtime | [`mcu_main`], [`app_main`]                            | `runtime`      |
//! | TEE     | [`tee_service`], [`tee_command`], [`derive_tee_param`] | `tee`          |
//!
//! Every family is always compiled here: this crate runs only on the build host, and
//! the facade's features decide which macros a dependent can name. Reusable `syn`
//! predicates live in the private `helpers` module; domain policy stays in each
//! family's module. Expansions name their runtime crates by absolute path
//! (`::consortium_core::ipc::…`), except the log macro, which threads `$crate` through
//! from its caller.
//!
//! # Place in the architecture
//!
//! **Contract kernel**, the expansion half of the proc-macro exception: every family's
//! expansion lives here behind the facade's feature, but its meaning belongs to the layer
//! that re-exports it (`tee_service!`'s dispatch is a TEE protocol). It depends on no
//! workspace crate.
//!
//! The development notes' Architecture page describes the layers and their rules.

mod entry;
mod helpers;
mod ipc_safe;
mod log_captures;
mod tee_command;
mod tee_param;
mod tee_service;

pub use entry::{app_main, mcu_main};
pub use ipc_safe::{derive_ipc_safe, derive_schema};
pub use log_captures::expand_captures;
pub use tee_command::tee_command;
pub use tee_param::derive_tee_param;
pub use tee_service::tee_service;
