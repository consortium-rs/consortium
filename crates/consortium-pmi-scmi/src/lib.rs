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

#![cfg_attr(not(feature = "std"), no_std)]

//! An SCMI agent (client) for Consortium's platform-management traits.
//!
//! SCMI — Arm's System Control and Management Interface (DEN0056) — is how an
//! agent asks a platform for clocks, pins, power and resets it does not own. On
//! i.MX 95 the platform is the System Manager on the CM33, and the M7 is one of
//! its agents. [`Client`] speaks the agent side and implements
//! `consortium_hal::pmi`'s [`ClockProvider`], [`PinctrlProvider`], [`PowerProvider`]
//! and [`ResetProvider`] on top of it.
//!
//! # Place in the architecture
//!
//! **Support**: a platform-management backend selected by mechanism, not by chip. It
//! implements the kernel's `claim::ClaimBackend` and `pmi` provider traits over the kernel's
//! `Region` and `Doorbell`, and depends on nothing else in the workspace. SCMI and CIPC are
//! two protocols on the same mailbox mechanism and do not depend on each other. It speaks
//! the SCMI specification, not "the System Manager": chip data reaches it as clock ids and
//! pad layouts from the chip HAL and tables from `consortium-cfg`.
//!
//! The development notes' Architecture page describes the layers and their rules.
//!
//! # Transport
//!
//! The transport is the Shared Memory Transport ([`smt`]): a mailbox window the
//! agent writes a request into, plus a doorbell to tell the platform it is there.
//! Both are `consortium-core` primitives — the window is any [`Region`], the
//! doorbell any [`Doorbell`] — so a chip binding is a choice of region and bell
//! (an i.MX MU, an STM32 IPCC, an Arm MHU), not new protocol code. Completion
//! can use polling or a doorbell, including the request line on an i.MX MU
//! ([`Completion`]). NXP System Manager channels configured with `check=crc32`
//! use [`Smt::with_check`] with [`SmtCheck::Crc32`].
//!
//! [`SmtTransport`] packages the window and doorbell as a Consortium transport.
//! One exchange is `consortium-core`'s non-waiting pair — hand a request over if
//! the channel is free, read the reply once the platform frees it again — so the
//! async wait ([`Client::call`]) and the blocking one ([`Client::blocking_call`],
//! for a synchronous `init()`) are core's `park_until` and `spin_until` over the
//! same attempt, exactly as the IPC shared-memory transport's are.
//!
//! # Layout
//!
//! | Module      | Contents                                                    |
//! | ----------- | ----------------------------------------------------------- |
//! | [`header`]  | The 32-bit message header: message id, type, protocol, token |
//! | [`status`]  | The status codes a response carries                         |
//! | [`smt`]     | The SMT channel layout and its volatile accessors           |
//! | [`transport`] | [`SmtTransport`]: the channel and doorbell as a try transport |
//! | [`client`]  | [`Client`] and the BASE/CLOCK/PINCTRL/POWER/RESET commands   |
//! | [`shared`]  | [`SharedClient`]: one client for the claim seam and user code |
//! | [`iomuxc`]  | i.MX IOMUXC routes as the System Manager's OEM pin types     |
//!
//! # Sharing the channel
//!
//! A controller core has one agent channel, and two users of it: the chip HAL's
//! claim seam, which driver constructors call synchronously, and user code, which
//! calls the async providers. [`SharedClient`] holds the client and hands each a
//! handle — [`ScmiClaims`], a `consortium_hal::claim::ClaimBackend`, and
//! [`ScmiPlatform`], the providers — that lease it for one exchange at a time.
//! On i.MX 95/952, generated `init()` builds the agent from the chip database's
//! `platform.scmi` record, installs [`ScmiClaims`] with the chip's IOMUXC
//! layout, so `assign_pins!` routes pads through the System Manager, and hands
//! [`ScmiPlatform`] to user code as `Peripherals::PLATFORM`.
//!
//! Only the agent role exists so far. The platform (server) role — a Consortium
//! core acting as the system manager for others — is planned and fits the same
//! header, status and SMT layers.
//!
//! [`ClockProvider`]: consortium_hal::pmi::ClockProvider
//! [`PinctrlProvider`]: consortium_hal::pmi::PinctrlProvider
//! [`PowerProvider`]: consortium_hal::pmi::PowerProvider
//! [`ResetProvider`]: consortium_hal::pmi::ResetProvider
//! [`Region`]: consortium_core::Region
//! [`Doorbell`]: consortium_core::Doorbell
//!
//! # Features
//!
//! - `std` — provider futures are `Send`.
//! - `defmt` — derive `defmt::Format` on the protocol and error types.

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
