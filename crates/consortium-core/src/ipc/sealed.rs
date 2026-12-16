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

//! Sealing primitive for marker traits.
//!
//! [`Sealed`] is only implemented for the types defined inside this module.
//! Because [`crate::ipc::channel::Direction`] requires `Sealed` as a supertrait,
//! downstream crates can use it as a bound but cannot implement it for their
//! own types. ([`crate::Side`] is sealed the same way in `consortium-core`.)

/// Private supertrait used to seal [`crate::ipc::channel::Direction`] against
/// external implementations.
pub trait Sealed {}

impl Sealed for crate::ipc::channel::Tx {}
impl Sealed for crate::ipc::channel::Rx {}
