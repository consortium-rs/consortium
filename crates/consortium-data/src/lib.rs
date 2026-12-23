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

//! Static chip data for the Consortium project, embedded at compile time.
//!
//! This crate owns the chip-family databases (`database/memory/*.yaml`), the
//! generated per-core chip dumps (`database/chip/*.json`), the generated
//! per-family pin-mux/DMA-request maps (`database/signal/*.json`), and the
//! extracted peripheral register definitions (`database/peri/`).
//! It also owns the resolvers that turn a `[profile] chip` part number into a
//! parsed [`database::ChipDatabase`], a per-core [`chipmap::ChipMap`], or a
//! per-family [`signal::SignalMap`].
//!
//! # Place in the architecture
//!
//! **Toolchain.** The manifest schema and the facts the rest of the toolchain resolves a
//! manifest against. It runs on the build host and links into no target, and it depends
//! on no workspace crate (its dev-dependency on `consortium-pmi-scmi` is a test that checks
//! the SCMI shared-memory records against the agent's minimum window). Its interface with the other layers is its output:
//! the schema users write and the tables generated code is lowered from.
//!
//! The development notes' Architecture page describes the layers and their rules.
//!
//! # Why it is embedded rather than read from disk
//!
//! `csti` is installed as a binary and run from a user's project directory, which
//! has no `database/` in it. Chip YAML and JSON are therefore compiled in through
//! `include_str!`. Linux device-tree sources are intentionally not bundled; the
//! build reads them from the checkout passed to `csti build --linux`.
//!
//! # What each module resolves
//!
//! | Module       | Source                       | Answers                              |
//! | ------------ | ---------------------------- | ------------------------------------ |
//! | [`database`] | `database/memory/*.yaml`      | What does this chip *family* offer — coprocessors, memory regions and aliases, peripherals, doorbells? |
//! | [`chipmap`]  | `database/chip/*.json`        | What can *one core* reach — peripheral MMIO bases, NVIC numbers, each peripheral's interrupt lines and clock gate? |
//! | [`signal`]   | `database/signal/*.json`      | Which *pads* can carry a peripheral signal, how is each muxed, which packages bond it out, and which DMA request does it raise? |
//! | [`sm`]       | `database/platform/*-sm.json` | What does the i.MX 95/952 System Manager call each resource a core can be granted? |
//! | [`package`]  | `database/packages/*/*.json`  | Where does each ball sit on a package, and what does each ball of a part carry? Ball maps, coordinates and mechanical records are embedded. |
//!
//! The split between the first two matters. A family database says the chip *has* an
//! LPUART2; a chip map says *this core* can see it. Because there is one JSON file
//! per core, the set of peripherals in a core's file **is** the set that core can
//! reach — which is exactly the filter `consortium-cfg` applies when validating
//! `[peripheral.<name>] owner`.
//!
//! The same chip dumps also feed `scripts/pac/gen_interrupts.py` and
//! `scripts/pac/gen_peripherals.py`, which generate the PAC's interrupt tables and
//! the chip HAL's singleton map. One source for all three is what keeps a HAL
//! singleton, a PAC interrupt number, and a validated manifest in agreement.
//!
//! # Generated and imported data
//!
//! Treat everything under `database/` as **generated or vendored**, not authored.
//! Change the generation workflow (the `just pac-*` recipes and `scripts/pac/`)
//! rather than editing a large data file by hand.
//!
//! # The schema: [`config`] and [`database`]
//!
//! This crate also owns the types both kinds of input deserialize into — types and
//! `serde` derives only, no logic. Anything with behaviour belongs in
//! `consortium-cfg`, which re-exports [`config`].
//!
//! [`Config`](config::Config) is the root of `Consortium.toml`. **It is the
//! authoritative definition of the current manifest schema** — prefer it over older
//! example manifests, which drift.
//!
//! | Section              | Type                                             |
//! | -------------------- | ------------------------------------------------ |
//! | `[profile]`          | [`Profile`](config::Profile)                      |
//! | `[dts]`              | [`Dts`](config::Dts)                              |
//! | `[endpoints]`        | [`Endpoints`](config::Endpoints)                   |
//! | `[dbg.<core>]`       | [`Dbg`](config::Dbg), [`DbgCore`](config::DbgCore) |
//! | `[[ipc.channel]]`    | [`Ipc`](config::Ipc), [`IpcChannel`](config::IpcChannel) |
//! | `[tee]`              | [`Tee`](config::Tee)                              |
//! | `[hmi]`              | [`Hmi`](config::Hmi)                              |
//! | `[peripheral.<name>]`| [`Peripheral`](config::Peripheral)                 |
//!
//! Core names are newtypes rather than strings ([`AcoreName`](config::AcoreName),
//! [`McoreName`](config::McoreName), …), so a manifest cannot quietly name a core
//! kind the chip does not have, and most structs carry
//! `#[serde(deny_unknown_fields)]`, so a stale field is an error rather than an
//! ignored key. [`database::ChipDatabase`] is what a chip *offers*, against which a
//! manifest's requests are checked.
//!
//! To change the schema, work outward: types here, then validation and resource
//! claims in `consortium-cfg`'s resolvers, then the IR's family rules, then generated
//! code — and update the snapshot tests under `crates/consortium-cfg/tests/`.
//!
pub mod chipmap;
pub mod clock;
pub mod config;
pub mod database;
mod error;
mod family;
pub mod oscillator;
pub mod package;
pub mod signal;
pub mod sm;

pub use error::DataError;
