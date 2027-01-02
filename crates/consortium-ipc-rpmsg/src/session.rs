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

//! Common framing for the two ends of a Linux-hosted link.
use crate::wire::MTU;
use consortium_core::ipc::hello;

pub const RAW_SERVICE: &str = "rpmsg-raw";
const CONTROL: u8 = 0;
const DATA: u8 = 1;

/// Select the peer protocol when connecting. Use the canonical channel
/// fingerprint (Linux first) for two Consortium peers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Params {
    Consortium(u64),
    Foreign,
}

impl Params {
    pub const fn mtu(self) -> usize {
        match self {
            Self::Consortium(_) => MTU - 1,
            Self::Foreign => MTU,
        }
    }

    pub(crate) fn data<'a>(self, data: &'a [u8], scratch: &'a mut [u8; MTU]) -> Option<&'a [u8]> {
        if data.len() > self.mtu() {
            return None;
        }
        if self == Self::Foreign {
            return Some(data);
        }
        scratch[0] = DATA;
        scratch[1..][..data.len()].copy_from_slice(data);
        Some(&scratch[..1 + data.len()])
    }

    pub(crate) fn decode(self, bytes: &[u8]) -> Option<Packet<'_>> {
        if self == Self::Foreign {
            return Some(Packet::Data(bytes));
        }
        match bytes.split_first()? {
            (&DATA, data) => Some(Packet::Data(data)),
            (&CONTROL, payload) => hello::decode(payload).map(Packet::Control),
            _ => None,
        }
    }
}

pub(crate) enum Packet<'a> {
    Data(&'a [u8]),
    Control(hello::Frame),
}

pub(crate) fn control(payload: [u8; hello::LEN]) -> [u8; 1 + hello::LEN] {
    let mut frame = [CONTROL; 1 + hello::LEN];
    frame[1..].copy_from_slice(&payload);
    frame
}
