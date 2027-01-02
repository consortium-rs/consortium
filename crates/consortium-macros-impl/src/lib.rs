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

//! Token expansion functions behind `consortium-macros`.
//!
//! [`derive_ipc_safe`] and [`derive_schema`] generate message contracts.
//! [`app_main`] and [`mcu_main`] generate executor entry points.
//! [`tee_command`] and [`tee_service`] generate the two sides of a TEE call.
//! Applications should use the public macro re-exports.
//!
//! [Consortium guide](https://book.csti.dev/content/guide/runtime.html)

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
