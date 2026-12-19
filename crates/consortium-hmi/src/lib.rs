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
#![cfg_attr(not(any(feature = "std", test)), no_std)]

//! Backend-neutral HMI: the command bridge and the input event model.
//!
//! Rendering backends live in adapter crates such as `consortium-hmi-webkit` and
//! `consortium-hmi-pocket`. This crate owns only what they share, so product
//! services depend on neither a browser nor a native UI runtime:
//!
//! - [`bridge`] (feature `std`, on by default) — command registration, invocation
//!   parsing, and response futures.
//! - [`input`] (always, `no_std`) — [`InputEvent`](input::InputEvent) in logical UI
//!   coordinates and the pull-based [`InputSource`](input::InputSource) contract.
//!   Events derive `IpcSafe`, so a real-time core can forward them over IPC; firmware
//!   depends on this crate with `default-features = false`.
//!
//! # Place in the architecture
//!
//! **Expansion.** It depends only on `consortium-core`: input events derive `IpcSafe`, so a
//! real-time core can forward them over any IPC transport without this crate depending on
//! one. The rendering adapters (`consortium-hmi-webkit`, `consortium-hmi-pocket`) are in
//! the same layer and depend on it.
//!
//! The development notes' Architecture page describes the layers and their rules.

#[cfg(feature = "std")]
pub mod bridge;
pub mod input;

#[cfg(feature = "std")]
pub use bridge::{Bridge, Dispatch, DispatchError, ResponseFuture};
