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

//! Allocation-free Connect decisions. One observation per step, so the host
//! checker can schedule a restart between any two handshake words.
//! The transport owns fences, descriptor validation and all device effects.

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) enum Store {
    Primary(u32),
    Confirm(u32),
    ClearAck,
    Ack(u32),
    Secondary(u32),
    SchemaLow(u32),
    SchemaHigh(u32),
}

// TLA: Memory.PrimaryStep
pub(crate) fn publication(p: u32) -> [Store; 3] {
    [Store::Primary(p), Store::Confirm(0), Store::ClearAck]
}

// TLA: Memory.SecondaryStep
pub(crate) fn echo(p: u32, s: u32, schema: u64) -> [Store; 4] {
    [
        Store::Secondary(s),
        Store::SchemaLow(schema as u32),
        Store::SchemaHigh((schema >> 32) as u32),
        Store::Ack(p),
    ]
}

pub(crate) fn next_nonce(previous: u32) -> u32 {
    previous.wrapping_add(1).max(1)
}

/// Each probe starts at Ack, Magic or CheckPrimary. Park restarts that
/// probe after notification. Retry revalidates the whole publication.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) enum Probe {
    Ack,
    Peer,
    Magic,
    Primary,
    ValidateMagic,
    ValidatePrimary,
    CheckPrimary,
    CheckMagic,
    CheckSecondary,
    CheckAck,
    Confirm,
    Park,
    Retry,
    Ready,
}

impl Probe {
    #[inline]
    // TLA: Memory.PrimaryStep Memory.SecondaryStep
    pub(crate) fn advance(self, word: u32, p: u32, s: u32) -> Self {
        use Probe::*;
        match self {
            Ack if word == p => Peer,
            Ack => Park,
            Peer if word != 0 => Ready,
            Peer => Park,
            Magic if word != 0 => Primary,
            Magic => Park,
            Primary => ValidateMagic,
            ValidateMagic if word != 0 => ValidatePrimary,
            ValidatePrimary if word == p => Ready,
            ValidateMagic | ValidatePrimary => Retry,
            CheckPrimary if word == p => CheckMagic,
            CheckMagic if word != 0 => CheckSecondary,
            CheckSecondary if word == s => CheckAck,
            CheckAck if word == p => Confirm,
            // A zeroed window can reuse p while erasing the earlier echo.
            CheckPrimary | CheckMagic | CheckSecondary | CheckAck => Retry,
            Confirm if word == s => Ready,
            Confirm => Park,
            Park | Retry | Ready => self,
        }
    }
}
