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
//!   [`Line`]: its own NVIC line, or on the i.MX 95/952
//!   CM7 an IRQSTEER input.

use crate::hal::line::{Line, Steered};
use crate::nvic::{self, Irq};

pub use crate::nvic::{InterruptExt, Nvic as Controller};
pub use crate::pac::interrupts::Interrupt::{self, *};

/// Type-level interrupts and the traits that bind them.
pub mod typelevel {
    #[cfg(any(feature = "mimx93", feature = "mimx95", feature = "mimx952"))]
    pub use crate::chip::typelevel::*;
    pub use crate::hal::interrupt::typelevel::{Binding, Handler, Interrupt, InterruptSignal};
}

/// Clear a source's pending state and enable it.
///
/// For a direct line, this unpends and unmasks the NVIC line. For a steered
/// source, it unmasks the IRQSTEER input and enables its output and the output's
/// NVIC line. The output line is not unpended, because other inputs share it.
///
/// # Safety
///
/// As for [`nvic::enable`]: the vector that delivers the source must be
/// installed and must call the source's handler. A
/// [`typelevel::Binding`] proves that. Enabling a line may break mask-based
/// critical sections.
///
/// # Panics
///
/// Panics for a steered source on i.MX 93, which has no IRQSTEER.
pub unsafe fn enable_line(line: Line) {
    match line {
        Line::Nvic(number) => {
            nvic::unpend(Irq(number));
            // SAFETY: forwarded to the caller.
            unsafe { nvic::enable(Irq(number)) };
        }
        // SAFETY: forwarded to the caller.
        Line::Steered(steered) => unsafe { enable_steered(steered) },
    }
}

/// Stop a source from reaching the core.
///
/// For a direct line, this masks the NVIC line. For a steered source, it masks
/// only the IRQSTEER input, because the output and its line serve other inputs.
///
/// # Panics
///
/// Panics for a steered source on i.MX 93, which has no IRQSTEER.
pub fn disable_line(line: Line) {
    match line {
        Line::Nvic(number) => nvic::disable(Irq(number)),
        Line::Steered(steered) => disable_steered(steered),
    }
}

#[cfg(any(feature = "mimx95", feature = "mimx952"))]
unsafe fn enable_steered(steered: Steered) {
    // SAFETY: forwarded from `enable_line`'s caller.
    unsafe { crate::irqsteer::enable(steered) }
}

#[cfg(any(feature = "mimx95", feature = "mimx952"))]
fn disable_steered(steered: Steered) {
    crate::irqsteer::disable(steered);
}

#[cfg(not(any(feature = "mimx95", feature = "mimx952")))]
unsafe fn enable_steered(steered: Steered) {
    no_irqsteer(steered)
}

#[cfg(not(any(feature = "mimx95", feature = "mimx952")))]
fn disable_steered(steered: Steered) {
    no_irqsteer(steered)
}

#[cfg(not(any(feature = "mimx95", feature = "mimx952")))]
#[cold]
fn no_irqsteer(steered: Steered) -> ! {
    consortium_core::log::panic!(
        "IRQSTEER input {} is steered, but this chip has no IRQSTEER",
        steered.input
    )
}
