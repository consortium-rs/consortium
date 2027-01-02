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

#![no_std]

//! Typed OP-TEE commands shared by client and trusted applications.
//!
//! Use [`tee_command`] to describe a command and [`tee_service!`] to dispatch
//! commands in the trusted application. [`param`] maps Rust types onto value
//! or memory-reference slots. [`inout`] frames variable-length in/out values.
//!
//! Primitives need no codec. Serialized parameters require an owned decode and
//! a fixed upper bound. The `TeeParam` derive defaults to 1024 bytes. Override
//! it with `#[tee(max_size = N)]`.
//!
//! Default `ca` builds the Linux client with OP-TEE client libraries. For
//! trusted code disable defaults and enable `ta`. The shared types use `alloc`.
//!
//! [Consortium guide](https://book.csti.dev/content/reference/expansion/index.html#trusted-commands)

extern crate alloc;

#[doc(hidden)]
/// Compile-time environment variable carrying the OP-TEE TA UUID.
///
/// `csti`'s OP-TEE compiler sets this before `cargo build`, and each TA's
/// `build.rs` reads it back, so both sides must name the same variable. The name
/// belongs to the toolchain (`consortium_cfg::config::TEE_UUID_ENV`); this copy is
/// for TA build scripts, and `consortium-builder`'s tests keep the two equal.
pub const TEE_UUID_ENV: &str = "CONSORTIUM_TEE_UUID";

pub mod inout;
pub mod param;
pub use param::{NoCodec, TeeParam, TeeParamError, TeeParamRepr, TeeParamReprRef, TeeParamSlot};

pub use consortium_macros::{TeeParam, tee_command, tee_service};

#[cfg(all(target_os = "linux", not(test), feature = "ca"))]
pub mod error;
#[cfg(all(target_os = "linux", not(test), feature = "ca"))]
pub use error::{TeeError, TeeErrorOrigin, TeeResult};
