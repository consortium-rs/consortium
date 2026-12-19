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

//! Procedural macros for Consortium.
//!
//! Each macro family sits behind a feature, enabled by the crate that re-exports it;
//! user code names the macros through those crates, not through this one.
//!
//! | Feature   | Macros                                          | Re-exported by            |
//! | --------- | ----------------------------------------------- | ------------------------- |
//! | `ipc`     | `#[derive(IpcSafe)]`, `#[derive(Schema)]`       | `consortium-core`         |
//! | `log`     | `expand_captures!` (internal)                   | `consortium-core`         |
//! | `runtime` | `#[mcu_main]`, `#[app_main]`                    | the runtime crates        |
//! | `tee`     | `tee_service!`, `#[tee_command]`, `#[derive(TeeParam)]` | `consortium-tee`  |
//!
//! The expansions live in `consortium-macros-impl`, where they are snapshot-tested.
//!
//! # Place in the architecture
//!
//! **Contract kernel.** A proc-macro must be its own crate, so every family shares this one
//! facade, one feature per family. Each family is owned by the layer it serves (`ipc` and
//! `log` by the kernel, `runtime` by the composition roots, `tee` by Expansion), and is
//! enabled only by the crate that re-exports it.
//!
//! The development notes' Architecture page describes the layers and their rules.

#![cfg_attr(
    not(any(feature = "ipc", feature = "log", feature = "runtime", feature = "tee")),
    allow(unused_imports)
)]

use proc_macro::TokenStream;

/// Derives `IpcSafe`, rejecting address-space-local field types.
#[cfg(feature = "ipc")]
#[proc_macro_derive(IpcSafe)]
pub fn derive_ipc_safe(input: TokenStream) -> TokenStream {
    consortium_macros_impl::derive_ipc_safe(input.into()).into()
}

/// Derives `Schema` alone, for message types that cannot be `IpcSafe`.
#[cfg(feature = "ipc")]
#[proc_macro_derive(Schema)]
pub fn derive_schema(input: TokenStream) -> TokenStream {
    consortium_macros_impl::derive_schema(input.into()).into()
}

/// Rewrites implicit format captures for the logging facade. Internal.
#[cfg(feature = "log")]
#[doc(hidden)]
#[proc_macro]
pub fn expand_captures(input: TokenStream) -> TokenStream {
    consortium_macros_impl::expand_captures(input.into()).into()
}

/// The firmware entry point: stacks `embassy_executor::main`.
#[cfg(feature = "runtime")]
#[proc_macro_attribute]
pub fn mcu_main(attr: TokenStream, item: TokenStream) -> TokenStream {
    consortium_macros_impl::mcu_main(attr.into(), item.into()).into()
}

/// The application entry point: stacks `tokio::main`.
#[cfg(feature = "runtime")]
#[proc_macro_attribute]
pub fn app_main(attr: TokenStream, item: TokenStream) -> TokenStream {
    consortium_macros_impl::app_main(attr.into(), item.into()).into()
}

/// Declares a TA's command table and dispatcher.
#[cfg(feature = "tee")]
#[proc_macro]
pub fn tee_service(input: TokenStream) -> TokenStream {
    consortium_macros_impl::tee_service(input.into()).into()
}

/// Marks a function as a TA command handler.
#[cfg(feature = "tee")]
#[proc_macro_attribute]
pub fn tee_command(attr: TokenStream, item: TokenStream) -> TokenStream {
    consortium_macros_impl::tee_command(attr.into(), item.into()).into()
}

/// Derives `TeeParam` for a serialized parameter type.
#[cfg(feature = "tee")]
#[proc_macro_derive(TeeParam, attributes(tee))]
pub fn derive_tee_param(item: TokenStream) -> TokenStream {
    consortium_macros_impl::derive_tee_param(item.into()).into()
}
