#![no_std]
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

//! RPMsg framing and allocation-free split rings for non-cacheable shared memory.
//! [remote] manages the controller end of a Linux-hosted link. The `unix`
//! feature exposes the Linux character-device adapter on Linux. Use the
//! same [Params] on both Consortium ends, connect and then split the link.

pub mod remote;
pub mod vring;
pub mod wire;

mod session;
pub use session::{Params, RAW_SERVICE};

#[cfg(all(feature = "unix", target_os = "linux"))]
extern crate std;
#[cfg(all(feature = "unix", target_os = "linux"))]
pub mod linux;
