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

//! Helpers that sit beside the AST rather than inside it.
//!
//! | Module         | Provides                                                       |
//! | -------------- | -------------------------------------------------------------- |
//! | [`edit`]       | Read-only analysis over a parsed [`File`].       |
//! | [`irq_method`] | [`IrqMethod`](irq_method::IrqMethod), the DTS interrupt trigger encoding. |
//!
//! [`edit`] is read-*only* by design: a merged device tree is built by appending
//! [`NodeOverlay`] items to a parsed base, not by rewriting its
//! nodes, so parsed AST values stay immutable and the delta stays visible in the output.
//!
//! [`irq_method`] is the one place a device-tree value and an MCU register value have to
//! agree: its discriminants match the Linux
//! `dt-bindings/interrupt-controller/irq.h` constants, so the same enum can be printed
//! into a DTS `interrupts` cell and used to configure an NVIC line.
//!
//! [`File`]: crate::dts::ast::File
//! [`NodeOverlay`]: crate::dts::ast::NodeOverlay

pub mod edit;
pub mod irq_method;
