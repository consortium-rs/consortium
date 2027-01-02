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

//! The Cortex-M NVIC, this HAL's interrupt controller.
//!
//! `consortium-hal` names lines and binds them to handlers but touches no
//! controller, so it stays architecture-neutral; every STM32MP2 core is a
//! Cortex-M behind the standard NVIC, and this module is where its registers are
//! driven. [`Nvic`] implements the kernel's
//! [`InterruptController`] and is
//! exposed as `interrupt::Controller`, so the type-level lines reach it.
//!
//! Every helper takes an [`IrqNumber`]: the chip PAC's `Interrupt` variant,
//! which names the same line the vector table and the reference manual do and
//! is what generated bring-up should spell, or an [`Irq`] for a number carried
//! as data, such as a driver's `Line` constant.

use cortex_m::interrupt::InterruptNumber;
use cortex_m::peripheral::NVIC;

use crate::hal::interrupt::InterruptController;
pub use crate::hal::line::Irq;

/// A value that names one external interrupt line.
pub trait IrqNumber: Copy {
    /// The external interrupt number (exception number minus 16).
    fn irq(self) -> Irq;
}

impl IrqNumber for Irq {
    #[inline]
    fn irq(self) -> Irq {
        self
    }
}

impl IrqNumber for crate::pac::interrupts::Interrupt {
    #[inline]
    fn irq(self) -> Irq {
        Irq(InterruptNumber::number(self))
    }
}

/// The raw number handed to `cortex-m`.
#[derive(Clone, Copy)]
struct Raw(u16);

// SAFETY: `Raw` forwards an external interrupt number taken from the chip PAC
// or from generated chip metadata; the NVIC ignores lines a device lacks.
unsafe impl InterruptNumber for Raw {
    fn number(self) -> u16 {
        self.0
    }
}

#[inline]
fn raw(irq: impl IrqNumber) -> Raw {
    Raw(irq.irq().0)
}

/// Enable (unmask) an interrupt.
///
/// # Safety
///
/// Enabling an interrupt may break mask-based critical sections and requires
/// that a handler for it is installed in the active vector table.
pub unsafe fn enable(irq: impl IrqNumber) {
    // SAFETY: Propagates the caller's critical-section/handler contract.
    unsafe { NVIC::unmask(raw(irq)) }
}

/// Disable (mask) an interrupt.
pub fn disable(irq: impl IrqNumber) {
    NVIC::mask(raw(irq));
}

/// Check whether an interrupt is enabled.
pub fn is_enabled(irq: impl IrqNumber) -> bool {
    NVIC::is_enabled(raw(irq))
}

/// Set an interrupt pending in software.
pub fn pend(irq: impl IrqNumber) {
    NVIC::pend(raw(irq));
}

/// Clear an interrupt's pending state.
pub fn unpend(irq: impl IrqNumber) {
    NVIC::unpend(raw(irq));
}

/// Check whether an interrupt is pending.
pub fn is_pending(irq: impl IrqNumber) -> bool {
    NVIC::is_pending(raw(irq))
}

/// Set an interrupt's priority byte.
///
/// The value is the raw 8-bit priority register contents: lower is more
/// urgent, and only the implemented high-order bits are held by hardware
/// (four bits on every supported core, so multiples of `0x10`).
///
/// # Safety
///
/// Changing priorities may break priority-based critical sections.
pub unsafe fn set_priority(irq: impl IrqNumber, priority: u8) {
    // SAFETY: Register access is scoped to the NVIC priority byte; the
    // caller upholds the priority-based critical-section contract.
    #[allow(clippy::multiple_unsafe_ops_per_block)]
    unsafe {
        cortex_m::Peripherals::steal()
            .NVIC
            .set_priority(raw(irq), priority);
    }
}

/// Read an interrupt's raw priority byte.
pub fn priority(irq: impl IrqNumber) -> u8 {
    NVIC::get_priority(raw(irq))
}

/// The NVIC as the kernel's interrupt controller.
#[derive(Clone, Copy, Debug)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Nvic;

// SAFETY: every method acts on exactly the given line of this core's NVIC.
unsafe impl InterruptController for Nvic {
    #[inline]
    unsafe fn enable(irq: Irq) {
        // SAFETY: forwarded to the caller.
        unsafe { enable(irq) }
    }

    #[inline]
    fn disable(irq: Irq) {
        disable(irq);
    }

    #[inline]
    fn is_enabled(irq: Irq) -> bool {
        is_enabled(irq)
    }

    #[inline]
    fn pend(irq: Irq) {
        pend(irq);
    }

    #[inline]
    fn unpend(irq: Irq) {
        unpend(irq);
    }

    #[inline]
    fn is_pending(irq: Irq) -> bool {
        is_pending(irq)
    }

    #[inline]
    unsafe fn set_priority(irq: Irq, priority: u8) {
        // SAFETY: forwarded to the caller.
        unsafe { set_priority(irq, priority) }
    }

    #[inline]
    fn priority(irq: Irq) -> u8 {
        priority(irq)
    }
}

/// NVIC operations on a value-level interrupt, such as a variant of the chip
/// PAC's `Interrupt` enum: `interrupt::LPI2C1.set_priority(0x80)`.
///
/// Implemented for every [`IrqNumber`]. These are this module's helpers as
/// methods.
pub trait InterruptExt: IrqNumber {
    /// Enable (unmask) the interrupt.
    ///
    /// # Safety
    ///
    /// As for [`enable`].
    #[inline]
    unsafe fn enable(self) {
        // SAFETY: forwarded to the caller.
        unsafe { enable(self) }
    }

    /// Disable (mask) the interrupt.
    #[inline]
    fn disable(self) {
        disable(self);
    }

    /// Whether the interrupt is enabled.
    #[inline]
    fn is_enabled(self) -> bool {
        is_enabled(self)
    }

    /// Set the interrupt pending in software.
    #[inline]
    fn pend(self) {
        pend(self);
    }

    /// Clear the interrupt's pending state.
    #[inline]
    fn unpend(self) {
        unpend(self);
    }

    /// Whether the interrupt is pending.
    #[inline]
    fn is_pending(self) -> bool {
        is_pending(self)
    }

    /// Set the raw 8-bit priority (see [`set_priority`]).
    ///
    /// # Safety
    ///
    /// Changing priorities may break priority-based critical sections.
    #[inline]
    unsafe fn set_priority(self, priority: u8) {
        // SAFETY: forwarded to the caller.
        unsafe { set_priority(self, priority) }
    }

    /// The raw 8-bit priority.
    #[inline]
    fn priority(self) -> u8 {
        priority(self)
    }
}

impl<T: IrqNumber> InterruptExt for T {}

#[cfg(test)]
mod tests {
    use super::{Irq, IrqNumber};

    #[test]
    fn irq_forwards_its_number() {
        assert_eq!(Irq(0).irq(), Irq(0));
        assert_eq!(super::raw(Irq(225)).0, 225);
    }
}
