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

//! Interrupt lines of the selected chip, as values and as types.
//!
//! - [`Interrupt`] and its variants are the chip PAC's lines. They are
//!   re-exported here so the `#[interrupt]` attribute's existence check
//!   (`interrupt::NAME`) resolves when this module is imported beside it.
//! - [`typelevel`] holds one type per line, which
//!   [`bind_interrupts!`](crate::bind_interrupts) binds to driver handlers, and
//!   the binding traits from `consortium_hal::interrupt`.
//! - [`enable_line`] and [`disable_line`] act on a source's
//!   [`Line`]. Every STM32MP2 source has an NVIC line of
//!   its own, since the family has no IRQSTEER.

use crate::hal::line::Line;
use crate::nvic::{self, Irq};

pub use crate::nvic::{InterruptExt, Nvic as Controller};
pub use crate::pac::interrupts::Interrupt::{self, *};

/// Type-level interrupts and the traits that bind them.
pub mod typelevel {
    #[cfg(any(feature = "stm32mp21x", feature = "stm32mp23x", feature = "stm32mp25x"))]
    pub use crate::chip::typelevel::*;
    pub use crate::hal::interrupt::typelevel::{Binding, Handler, Interrupt, InterruptSignal};
}

/// Clear a source's pending state and enable its NVIC line.
///
/// # Safety
///
/// As for [`nvic::enable`]: the line's vector must be installed and must call
/// the source's handler. A [`typelevel::Binding`] proves that. Enabling a line
/// may break mask-based critical sections.
///
/// # Panics
///
/// Panics for a steered line. The generated maps never hold one on this family.
pub unsafe fn enable_line(line: Line) {
    let irq = nvic_line(line);
    nvic::unpend(irq);
    // SAFETY: forwarded to the caller.
    unsafe { nvic::enable(irq) };
}

/// Mask a source's NVIC line.
///
/// # Panics
///
/// Panics for a steered line, as [`enable_line`] does.
pub fn disable_line(line: Line) {
    nvic::disable(nvic_line(line));
}

fn nvic_line(line: Line) -> Irq {
    match line.nvic() {
        Some(irq) => irq,
        None => consortium_core::log::panic!("STM32MP2 has no IRQSTEER, so no source is steered"),
    }
}
