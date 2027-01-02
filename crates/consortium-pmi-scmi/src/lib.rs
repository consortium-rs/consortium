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

#![cfg_attr(not(feature = "std"), no_std)]

//! Allocation-free SCMI agent for clocks, pins, power domains and resets.
//!
//! Create an [`Smt`] mailbox and pair it with a doorbell in [`Client`].
//! [`Completion`] selects polling or a reply interrupt. [`SharedClient`]
//! serializes access by [`ScmiClaims`] and [`ScmiPlatform`].
//!
//! One request owns the channel until the platform releases it, even after a
//! timeout. Match the mailbox size and [`SmtCheck`] to the platform configuration.
//!
//! [Consortium guide](https://book.csti.dev/content/guide/runtime.html)

pub mod client;
pub mod error;
pub mod header;
pub mod iomuxc;
pub mod shared;
pub mod smt;
pub mod status;
pub mod transport;

pub use {
    client::{Client, Completion},
    error::{Error, ProtocolError},
    header::{MessageHeader, MessageType, ProtocolId},
    shared::{Lease, ScmiClaims, ScmiPlatform, SharedClient},
    smt::{Smt, SmtCheck, SmtError},
    status::Status,
    transport::SmtTransport,
};
