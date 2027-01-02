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

use consortium_core::ipc::IpcSafe;
use serde::{Deserialize, Serialize};

/// Postcard encodes u8 and fixed byte arrays verbatim. Wider integer
/// fields would be varints, so convert them to little endian explicitly.
#[derive(Clone, Copy, Debug, PartialEq, Eq, IpcSafe, Serialize, Deserialize)]
pub struct Packet {
    version: u8,
    operation: u8,
    sequence: [u8; 2],
    value: [u8; 4],
}

impl Packet {
    pub fn request(sequence: u16, value: u32) -> Self {
        Self {
            version: 1,
            operation: 1,
            sequence: sequence.to_le_bytes(),
            value: value.to_le_bytes(),
        }
    }

    pub fn reply(self) -> Option<Self> {
        if self.version != 1 || self.operation != 1 {
            return None;
        }
        Some(Self {
            operation: 0x81,
            value: u32::from_le_bytes(self.value).wrapping_add(1).to_le_bytes(),
            ..self
        })
    }
}
