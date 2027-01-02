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

//! Digital GPIO drivers over individually assigned pads.

use core::marker::PhantomData;

use embassy_hal_internal::{Peri, PeripheralType};
use pac::peripherals::exti::EXTI;
use pac::peripherals::gpio::{GPIO, GPIO_BRR, GPIO_BSRR};

use crate::interrupt::typelevel::{Handler, Interrupt};
use crate::pac;

/// Crate-internal half of [`Instance`]: visible to the generated bindings that
/// implement it, sealed against downstream crates.
pub(crate) trait SealedInstance {
    /// This port's register block, at its database-resolved base.
    fn regs() -> GPIO;
}

::consortium_hal::lines! {
    /// Interrupt lines of a GPIO port: none. A pin's edges reach the core
    /// through its EXTI line, which [`EdgePin`] names (SUP-D1).
    pub struct Lines {}
}

/// A GPIO register bank.
///
/// Implemented by the generated peripheral singletons; sealed so the base
/// address and interrupt state stay single-sourced from the chip database.
#[allow(private_bounds)]
pub trait Instance: SealedInstance + crate::rcc::Clocked + PeripheralType {
    /// Every interrupt line this instance raises toward this core.
    const LINES: Lines;
}

/// Bind a generated peripheral singleton to this driver. Invoked only by the
/// generated `peripherals` module.
macro_rules! impl_gpio {
    ($instance:ident, $base:expr, $lines:tt) => {
        ::consortium_hal::impl_signals!(crate, gpio, $instance, $lines);

        impl crate::gpio::SealedInstance for crate::peripherals::$instance {
            #[inline]
            fn regs() -> crate::pac::peripherals::gpio::GPIO {
                // SAFETY: `$base` is this port's GPIO base as extracted from the
                // chip database, and the singleton this impl is keyed to can be
                // held by only one driver at a time.
                unsafe { crate::pac::peripherals::gpio::GPIO::from_ptr($base as *mut ()) }
            }
        }

        impl crate::gpio::Instance for crate::peripherals::$instance {
            const LINES: crate::gpio::Lines =
                ::consortium_hal::lines_value!(crate::gpio::Lines $lines);
        }
    };
}
pub(crate) use impl_gpio;

use crate::pinctrl::{self, Mux, PadError, PinConfig};

pub use consortium_hal::gpio::{
    Edge, EdgeSlot, Error, FlexMode, Initial, InputMode, InterruptMode, OutputMode, PinHw, Polarity,
};

/// Manifest mode for a pad with its digital input and output disabled.
pub enum AnalogMode {}

pub(crate) mod sealed {
    use crate::pinctrl::Pad;
    pub trait Pin: Pad {
        type Bank: super::Instance;
        const INDEX: u8;
        /// The port's `EXTICR` selection value on this die (RM0457 §34.7.22).
        const SELECT: u8;
        /// The EXTI controller this core takes the pin's edges through.
        const EXTI: usize;
    }
}

/// A pad with an STM32 GPIO line.
pub trait GpioPin: sealed::Pin {}

/// A pad whose edges can interrupt this core: its EXTI line and that line's
/// handler, which a binding for [`Input::new`] must route.
///
/// The CM33 takes every port through EXTI1, as Linux does (decided 2026-12-19,
/// SUP-D1). The CM0+ reaches only EXTI2 and has no generated interrupt table, so
/// it has no typed binding: generated code rejects `interrupt` on its pins.
pub trait EdgePin: GpioPin {
    /// The NVIC line of the pin's EXTI line.
    type Interrupt: Interrupt;
    /// The handler that line's vector must call.
    type Handler: Handler<Self::Interrupt>;
    /// [`Self::Interrupt`] as [`Line`](consortium_hal::line::Line) data.
    const LINE: consortium_hal::line::Line;
}

macro_rules! impl_gpio_pin {
    ($pad:ident, $bank:ident, $pin:literal, $line:ident, $select:literal) => {
        impl crate::gpio::sealed::Pin for crate::peripherals::$pad {
            type Bank = crate::peripherals::$bank;
            const INDEX: u8 = $pin;
            const SELECT: u8 = $select;
            const EXTI: usize = crate::chip::EXTI;
        }
        impl crate::gpio::GpioPin for crate::peripherals::$pad {}
        impl crate::gpio::EdgePin for crate::peripherals::$pad {
            type Interrupt = crate::interrupt::typelevel::$line;
            type Handler = crate::gpio::InterruptHandler<crate::peripherals::$pad>;
            const LINE: ::consortium_hal::line::Line = ::consortium_hal::line::Line::Nvic(
                <crate::interrupt::typelevel::$line as crate::interrupt::typelevel::Interrupt>::IRQ
                    .0,
            );
        }
    };
}
pub(crate) use impl_gpio_pin;

/// The handler of pad `P`'s EXTI line: clears the line's pending flags and
/// records the edge for the pin's waiter. Bind it with
/// `EXTI1_<n> => gpio::InterruptHandler<peripherals::P<x><n>>`; the generated
/// `Irqs` does.
pub struct InterruptHandler<P: EdgePin> {
    _pad: PhantomData<P>,
}

impl<P: EdgePin> Handler<P::Interrupt> for InterruptHandler<P> {
    unsafe fn on_interrupt() {
        // SAFETY: `P::EXTI` is the EXTI controller's base from the chip
        // database. The handler touches only line `P::INDEX`, which the
        // manifest gives this core alone.
        let exti = unsafe { EXTI::from_ptr(P::EXTI as *mut ()) };
        exti::service(exti, P::INDEX);
    }
}

/// EXTI register sequences for GPIO lines 0-15 of the controller this core
/// uses.
///
/// `RTSR1`, `FTSR1`, `RPR1`, `FPR1` and `EXTICR` are shared with the other
/// processors. Each access touches only this pin's bit or field, and RIF CID
/// filtering (RM0457 §34.6.3) discards another processor's writes to the
/// line's bits and reads them as zero, so a read-modify-write here and one on
/// the A35 cannot undo each other. That holds once the line's RIF entry from
/// the staged snippet is applied. The mask is this core's own: `C2IMR1`, the
/// CM33's.
mod exti {
    use super::{EXTI, Edge, EdgeSlot};

    /// One wait per EXTI line: the resolver gives each line one pin.
    pub(super) static SLOTS: [EdgeSlot; 16] = [const { EdgeSlot::new() }; 16];

    /// Route pin `line` of the port `select` names to its EXTI line, set its
    /// edges, clear stale flags, then unmask it for this core.
    pub(super) fn enable(exti: EXTI, line: u8, select: u8, edge: Edge) {
        let mask = 1u32 << line;
        let shift = u32::from(line % 4) * 8;
        critical_section::with(|_| {
            exti.EXTICR(usize::from(line / 4)).modify(|w| {
                *w = (*w & !(0xff << shift)) | (u32::from(select) << shift);
            });
            exti.RTSR1().modify(|w| set(w, mask, edge.rising()));
            exti.FTSR1().modify(|w| set(w, mask, edge.falling()));
            exti.RPR1().write_value(mask);
            exti.FPR1().write_value(mask);
            exti.C2IMR1().modify(|w| *w |= mask);
        });
    }

    /// Mask the line for this core and clear its edges.
    pub(super) fn disable(exti: EXTI, line: u8) {
        let mask = 1u32 << line;
        critical_section::with(|_| {
            exti.C2IMR1().modify(|w| *w &= !mask);
            exti.RTSR1().modify(|w| *w &= !mask);
            exti.FTSR1().modify(|w| *w &= !mask);
        });
    }

    /// Clear the line's pending flags and record the edge.
    pub(super) fn service(exti: EXTI, line: u8) {
        let mask = 1u32 << line;
        if (exti.RPR1().read() | exti.FPR1().read()) & mask != 0 {
            exti.RPR1().write_value(mask);
            exti.FPR1().write_value(mask);
            SLOTS[usize::from(line)].record();
        }
    }

    fn set(word: &mut u32, mask: u32, on: bool) {
        if on {
            *word |= mask;
        } else {
            *word &= !mask;
        }
    }
}

/// Assign a pad to GPIO before handing it to the application.
///
/// The platform must grant access to the pin and its bank's clock.
///
/// # Safety
///
/// The pad settings must match the board and this core must have the GPIO and
/// pin-control grants needed to apply them.
#[doc(hidden)]
pub unsafe fn assign<'d, M, P: GpioPin>(
    _pad: Peri<'d, P>,
    polarity: Polarity,
    initial: Initial,
    config: &'d [PinConfig],
) -> Result<Assigned<'d, M>, PadError> {
    let raw = RawPin {
        port: P::Bank::regs(),
        pin: P::INDEX,
        // SAFETY: `P::EXTI` is the controller's base from the chip database;
        // the handle is used only for this pin's line.
        exti: unsafe { EXTI::from_ptr(P::EXTI as *mut ()) },
        select: P::SELECT,
    };
    let claim = crate::claim::gpio_bank(raw.port.as_ptr() as usize).map_err(PadError::BankClock)?;
    // SAFETY: This assignment holds the pad and its bank claim.
    unsafe { crate::claim::apply_pad(P::ID, Mux::Gpio, config) }?;
    // SAFETY: The consumed pad singleton is the unique owner of this line.
    let erased = unsafe { Peri::new_unchecked(raw) };
    let hw = PinHw {
        polarity,
        initial,
        config,
        edge: None,
        mode: PhantomData,
    };
    // SAFETY: The chip applier has applied the supplied GPIO route and pad settings.
    Ok(unsafe { Assigned::new_claimed(erased, hw, claim) })
}

/// Assign a pad as an input whose manifest `interrupt` enables `edge`.
///
/// # Safety
///
/// As for [`assign`]. The pin's EXTI line must be given to this core: the
/// manifest claims it, and its RIF entry must be applied.
#[doc(hidden)]
pub unsafe fn assign_interrupt<'d, P: EdgePin>(
    pad: Peri<'d, P>,
    polarity: Polarity,
    edge: Edge,
    config: &'d [PinConfig],
) -> Result<Assigned<'d, InterruptMode<P>>, PadError> {
    // SAFETY: forwarded to the caller.
    let pin = unsafe { assign::<InterruptMode<P>, P>(pad, polarity, Initial::Inactive, config) }?;
    // SAFETY: Only the edge changes, to the one the caller's manifest grants
    // and that `Input::new` programs; the pad settings are those just applied.
    Ok(unsafe {
        pin.map_hardware(|hw| PinHw {
            edge: Some(edge),
            ..hw
        })
    })
}

/// Type-erased GPIO identity held by an assigned pin.
#[doc(hidden)]
#[derive(Clone, Copy)]
pub struct RawPin {
    port: GPIO,
    pin: u8,
    exti: EXTI,
    select: u8,
}

impl PeripheralType for RawPin {}

impl RawPin {
    fn mask(&self) -> u32 {
        1 << self.pin
    }

    fn set_output(&self, output: bool) {
        critical_section::with(|_| pinctrl::set_mode(self.port, self.pin, u32::from(output)));
    }

    fn write(&self, high: bool) {
        if high {
            self.port.BSRR().write_value(GPIO_BSRR(self.mask()));
        } else {
            self.port.BRR().write_value(GPIO_BRR(self.mask()));
        }
    }

    fn toggle(&self) {
        self.write(!self.is_set_high());
    }

    fn is_set_high(&self) -> bool {
        self.port.ODR().read().0 & self.mask() != 0
    }

    fn is_high(&self) -> bool {
        self.port.IDR().read().0 & self.mask() != 0
    }

    fn enable_edge(&self, edge: Edge) {
        exti::enable(self.exti, self.pin, self.select, edge);
    }

    fn disable_edge(&self) {
        exti::disable(self.exti, self.pin);
    }

    fn edge_slot(&self) -> &'static EdgeSlot {
        &exti::SLOTS[usize::from(self.pin)]
    }
}

consortium_hal::__gpio_modes!(crate);

/// Disable the digital path for the assigned analog pad.
#[doc(hidden)]
pub fn prepare_analog(pin: &Assigned<'_, AnalogMode>) {
    critical_section::with(|_| pinctrl::set_mode(pin.peripheral().port, pin.peripheral().pin, 3));
}

/// Holds a pad in STM32 analog mode.
pub struct Analog<'d> {
    _pin: Assigned<'d, AnalogMode>,
}

impl<'d> Analog<'d> {
    /// Disable the digital input and output.
    pub fn new(pin: impl crate::IntoAssigned<Assigned = Assigned<'d, AnalogMode>>) -> Self {
        let pin = pin.into_assigned();
        prepare_analog(&pin);
        Self { _pin: pin }
    }
}

#[cfg(test)]
mod tests {
    use core::future::Future;

    use super::*;

    #[test]
    fn output_drives_initial_and_physical_levels_with_active_low_polarity() {
        let mut regs = [0u32; 12];
        // SAFETY: The array backs all registers used by the test.
        let port = unsafe { GPIO::from_ptr(regs.as_mut_ptr().cast()) };
        // SAFETY: An output never touches its EXTI line.
        let exti = unsafe { EXTI::from_ptr(core::ptr::null_mut()) };
        // SAFETY: This test is the only owner of the fake pad.
        let pin = unsafe {
            Peri::new_unchecked(RawPin {
                port,
                pin: 2,
                exti,
                select: 0,
            })
        };
        let hw = PinHw {
            polarity: Polarity::ActiveLow,
            initial: Initial::Inactive,
            config: &[],
            edge: None,
            mode: PhantomData,
        };
        // SAFETY: The fake pad represents the stated configuration.
        let mut out = Output::new(unsafe { Assigned::new_claimed(pin, hw, None) });
        assert_eq!(regs[0], 1 << 4);
        assert_eq!(regs[6], 1 << 2); // BSRR: inactive is physically high.
        out.set_active();
        assert_eq!(regs[10], 1 << 2); // BRR: active is physically low.
        regs[6] = 0;
        // Observe the fake register via volatile access so this assignment is visible.
        embedded_hal::digital::OutputPin::set_high(&mut out).unwrap();
        assert_eq!(regs[6], 1 << 2);
    }

    #[test]
    fn exti_routes_sets_edges_and_unmasks_only_its_line() {
        let mut regs = [0u32; 0x110 / 4];
        regs[0] = 1 << 9; // Another processor's rising edge on line 9.
        regs[0x60 / 4 + 1] = 0x0000_0b00; // Line 5 already routed to GPIOZ.
        // SAFETY: The array backs every EXTI register the sequence touches.
        let exti = unsafe { EXTI::from_ptr(regs.as_mut_ptr().cast()) };
        exti::enable(exti, 6, 0x09, Edge::Falling);
        assert_eq!(regs[0x60 / 4 + 1], 0x0009_0b00); // EXTICR2 field 2 only.
        assert_eq!(regs[0], 1 << 9); // RTSR1 untouched for line 6.
        assert_eq!(regs[1], 1 << 6); // FTSR1.
        assert_eq!(regs[0x0c / 4], 1 << 6); // RPR1 W1C.
        assert_eq!(regs[0x10 / 4], 1 << 6); // FPR1 W1C.
        assert_eq!(regs[0xc0 / 4], 1 << 6); // C2IMR1, the CM33's mask.
        assert_eq!(regs[0x80 / 4], 0); // C1IMR1, the A35's, untouched.

        exti::disable(exti, 6);
        assert_eq!(regs[0xc0 / 4], 0);
        assert_eq!((regs[0], regs[1]), (1 << 9, 0));
    }

    #[test]
    fn exti_service_records_only_a_pending_line() {
        let mut regs = [0u32; 0x110 / 4];
        // SAFETY: The array backs every EXTI register the sequence touches.
        let exti = unsafe { EXTI::from_ptr(regs.as_mut_ptr().cast()) };
        let mut armed = exti::SLOTS[3].arm();
        exti::service(exti, 3);
        assert_eq!(regs[0x0c / 4], 0, "nothing pending, nothing cleared");
        regs[0x10 / 4] = 1 << 3; // FPR1: a falling edge on line 3.
        exti::service(exti, 3);
        assert_eq!(regs[0x0c / 4], 1 << 3);
        let mut wait = core::pin::pin!(armed.edge());
        let poll = wait.as_mut().poll(&mut core::task::Context::from_waker(
            core::task::Waker::noop(),
        ));
        assert!(poll.is_ready());
    }
}
