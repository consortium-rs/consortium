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
use pac::peripherals::rgpio::{RGPIO, RGPIO_ICR, RGPIO_ISFR, RGPIO_PCOR, RGPIO_PSOR, RGPIO_PTOR};

use crate::interrupt::typelevel::{Handler, InterruptSignal};
use crate::pac;

/// Number of pins in an RGPIO port.
const PIN_COUNT: u8 = 32;

/// Per-port edge state shared by a bank's pins and its interrupt handler: one
/// wait per pin.
pub struct State {
    slots: [EdgeSlot; PIN_COUNT as usize],
}

impl State {
    /// Create an empty state suitable for a `static`.
    pub(crate) const fn new() -> Self {
        Self {
            slots: [const { EdgeSlot::new() }; PIN_COUNT as usize],
        }
    }

    /// Clear the port's interrupt-1 flags and record each flagged pin's edge.
    ///
    /// Only this core's pins select interrupt 1 (`ICR.IRQS`): Linux's
    /// `gpio-vf610` uses interrupt 0 alone and never sets `IRQS`, so the
    /// flags in `ISFR1` are this core's (decided 2026-12-19, SUP-D1).
    fn service(&self, port: RGPIO) {
        let pending = port.ISFR(1).read().0;
        if pending == 0 {
            return;
        }
        port.ISFR(1).write_value(RGPIO_ISFR(pending));
        let mut mask = pending;
        while mask != 0 {
            let pin = mask.trailing_zeros() as usize;
            self.slots[pin].record();
            mask &= mask - 1;
        }
    }
}

/// Crate-internal half of [`Instance`]: visible to the generated bindings that
/// implement it, sealed against downstream crates.
pub(crate) trait SealedInstance {
    /// This port's register block, at its database-resolved base.
    fn regs() -> RGPIO;
    /// This port's edge state.
    fn state() -> &'static State;
    /// The clock claim for this bank, if the chip supplies a key.
    fn clock() -> Option<&'static crate::claim::BankClock>;
}

::consortium_hal::lines! {
    /// Interrupt lines of an RGPIO port.
    pub struct Lines {
        /// Interrupt 0 (`GPIOn_0`), for the pins whose `ICR.IRQS` selects it.
        int0,
        /// Interrupt 1 (`GPIOn_1`), for the pins whose `ICR.IRQS` selects it.
        int1,
    }
}

/// An RGPIO register bank.
///
/// Implemented by the generated peripheral singletons; sealed so the base
/// address and interrupt state stay single-sourced from the chip database.
#[allow(private_bounds)]
pub trait Instance: SealedInstance + PeripheralType {
    /// Every interrupt line this instance raises toward this core.
    const LINES: Lines;
}

/// Bind a generated peripheral singleton to this driver. Invoked only by the
/// generated `peripherals` module.
macro_rules! impl_gpio {
    ($instance:ident, $base:expr, $key:expr, $lines:tt) => {
        ::consortium_hal::impl_signals!(crate, gpio, $instance, $lines);

        crate::claim::clocked!($instance);

        impl crate::gpio::SealedInstance for crate::peripherals::$instance {
            fn clock() -> Option<&'static crate::claim::BankClock> {
                static CLOCK: Option<crate::claim::BankClock> = match $key {
                    Some(key) => Some(crate::claim::BankClock::new(key)),
                    None => None,
                };
                CLOCK.as_ref()
            }

            #[inline]
            fn regs() -> crate::pac::peripherals::rgpio::RGPIO {
                // SAFETY: `$base` is this port's RGPIO base as extracted from
                // the chip database, and the singleton this impl is keyed to
                // can be held by only one driver at a time.
                unsafe { crate::pac::peripherals::rgpio::RGPIO::from_ptr($base as *mut ()) }
            }

            #[inline]
            fn state() -> &'static crate::gpio::State {
                static STATE: crate::gpio::State = crate::gpio::State::new();
                &STATE
            }
        }

        impl crate::gpio::Instance for crate::peripherals::$instance {
            const LINES: crate::gpio::Lines =
                ::consortium_hal::lines_value!(crate::gpio::Lines $lines);
        }
    };
}
pub(crate) use impl_gpio;

/// The handler of port `T`'s interrupt 1 (`GPIOn_1`): clears the port's
/// interrupt-1 flags and records each pin's edge for its waiter. Bind it with
/// `GPIO<n>_1 => gpio::InterruptHandler<peripherals::GPIO<n>>`, once per port;
/// the generated `Irqs` does.
pub struct InterruptHandler<T: Instance> {
    _port: PhantomData<T>,
}

impl<T: Instance + InterruptSignal<signal::int1>> Handler<T::Interrupt> for InterruptHandler<T> {
    unsafe fn on_interrupt() {
        T::state().service(T::regs());
    }
}

use crate::pinctrl::{self, Mux, PadError, PinConfig};

pub use consortium_hal::gpio::{
    Edge, EdgeSlot, Error, FlexMode, Initial, InputMode, InterruptMode, OutputMode, PinHw, Polarity,
};

pub(crate) mod sealed {
    use super::Mux;
    use crate::pinctrl::Pad;
    pub trait Pin: Pad {
        type Bank: super::Instance;
        const INDEX: u8;
        const MUX: Mux;
    }
}

/// A pad with an RGPIO line in the chip database.
pub trait GpioPin: sealed::Pin {}

/// A pad whose edges can interrupt this core: its port's interrupt 1 and that
/// line's handler, which a binding for [`Input::new`] must route.
///
/// The pin selects interrupt 1 (`ICR.IRQS`), leaving interrupt 0 to Linux,
/// whose `gpio-vf610` uses no other (decided 2026-12-19, SUP-D1).
pub trait EdgePin: GpioPin {
    /// The NVIC line of the port's interrupt 1.
    type Interrupt: crate::interrupt::typelevel::Interrupt;
    /// The handler that line's vector must call.
    type Handler: Handler<Self::Interrupt>;
    /// [`Self::Interrupt`] as [`Line`](consortium_hal::line::Line) data.
    const LINE: consortium_hal::line::Line;
}

impl<P: GpioPin> EdgePin for P
where
    P::Bank: InterruptSignal<signal::int1>,
{
    type Interrupt = <P::Bank as InterruptSignal<signal::int1>>::Interrupt;
    type Handler = InterruptHandler<P::Bank>;
    const LINE: consortium_hal::line::Line = <P::Bank as InterruptSignal<signal::int1>>::LINE;
}

macro_rules! impl_gpio_pin {
    ($pad:ident, $bank:ident, $pin:literal, $signal:ident) => {
        impl crate::gpio::sealed::Pin for crate::peripherals::$pad {
            type Bank = crate::peripherals::$bank;
            const INDEX: u8 = $pin;
            const MUX: crate::pinctrl::Mux =
                <Self as crate::pinctrl::PinFor<Self::Bank, crate::signal::$signal>>::MUX;
        }
        impl crate::gpio::GpioPin for crate::peripherals::$pad {}
    };
}
pub(crate) use impl_gpio_pin;

/// Assign a pad to GPIO before handing it to the application.
///
/// The platform must allow both pinmux and GPIO access. The i.MX 93 backend
/// currently runs on the secure CM33.
///
/// # Safety
///
/// The pad settings must match the board and this core must have the GPIO and
/// pin-control grants needed to apply them.
#[doc(hidden)]
pub unsafe fn assign<'d, M, P: GpioPin>(
    pad: Peri<'d, P>,
    polarity: Polarity,
    initial: Initial,
    config: &'d [PinConfig],
) -> Result<Assigned<'d, M>, PadError> {
    assign_inner(pad, polarity, initial, config, |id, mux, config| {
        // SAFETY: assign_inner retains the singleton while supplying its generated route.
        unsafe { pinctrl::apply(id, mux, config) }
    })
}

/// Assign a GPIO pad using an explicit pinmux backend.
///
/// # Safety
///
/// The caller must meet the board and access requirements of [`assign`].
#[doc(hidden)]
pub unsafe fn assign_with<'d, M, P: GpioPin>(
    applier: &mut impl pinctrl::PadApplier,
    pad: Peri<'d, P>,
    polarity: Polarity,
    initial: Initial,
    config: &'d [PinConfig],
) -> Result<Assigned<'d, M>, PadError> {
    assign_inner(pad, polarity, initial, config, |id, mux, config| {
        // SAFETY: assign_inner retains the singleton while supplying its generated route.
        unsafe { applier.apply(id, mux, config) }
    })
}

fn assign_inner<'d, M, P: GpioPin>(
    _pad: Peri<'d, P>,
    polarity: Polarity,
    initial: Initial,
    config: &'d [PinConfig],
    apply: impl FnOnce(pinctrl::PadId, Mux, &[PinConfig]) -> Result<(), PadError>,
) -> Result<Assigned<'d, M>, PadError> {
    let claim = P::Bank::clock()
        .map(crate::claim::BankClock::enable)
        .transpose()
        .map_err(PadError::BankClock)?;
    apply(P::ID, P::MUX, config)?;
    let raw = RawPin {
        port: P::Bank::regs(),
        pin: P::INDEX,
        state: P::Bank::state(),
    };
    critical_section::with(|_| {
        raw.port.PDDR().modify(|w| w.0 &= !raw.mask());
        raw.port.PIDR().modify(|w| w.0 &= !raw.mask());
    });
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
/// As for [`assign`]. The pin's `ICR` and its port's `ISFR1` must be this
/// core's to write: on i.MX 93, the secure stage marks interrupt 1
/// non-secure (`ICNS.NSE1`) when this core runs non-secure.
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

/// [`assign_interrupt`] through an explicit pinmux backend.
///
/// # Safety
///
/// As for [`assign_interrupt`].
#[doc(hidden)]
pub unsafe fn assign_interrupt_with<'d, P: EdgePin>(
    applier: &mut impl pinctrl::PadApplier,
    pad: Peri<'d, P>,
    polarity: Polarity,
    edge: Edge,
    config: &'d [PinConfig],
) -> Result<Assigned<'d, InterruptMode<P>>, PadError> {
    // SAFETY: forwarded to the caller.
    let pin = unsafe {
        assign_with::<InterruptMode<P>, P>(applier, pad, polarity, Initial::Inactive, config)
    }?;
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
    port: RGPIO,
    pin: u8,
    state: &'static State,
}

impl PeripheralType for RawPin {}

impl RawPin {
    fn mask(&self) -> u32 {
        1 << self.pin
    }

    fn set_output(&self, output: bool) {
        critical_section::with(|_| {
            self.port.PDDR().modify(|w| {
                w.0 = (w.0 & !self.mask()) | (u32::from(output) << self.pin);
            });
        });
    }

    fn write(&self, high: bool) {
        if high {
            self.port.PSOR().write_value(RGPIO_PSOR(self.mask()));
        } else {
            self.port.PCOR().write_value(RGPIO_PCOR(self.mask()));
        }
    }

    fn toggle(&self) {
        self.port.PTOR().write_value(RGPIO_PTOR(self.mask()));
    }

    fn is_set_high(&self) -> bool {
        self.port.PDOR().read().0 & self.mask() != 0
    }

    fn is_high(&self) -> bool {
        self.port.PDIR().read().0 & self.mask() != 0
    }

    /// Program the pin's edges on interrupt 1 and lock its `ICR`, clearing a
    /// stale flag in the same write.
    ///
    /// `ICR.LK` holds the configuration until reset, so Linux's probe, which
    /// writes 0 to every pin's `ICR`, cannot disarm it (decided 2026-12-19,
    /// SUP-D1). If a board must not lock, the fallback is to keep the port
    /// from Linux altogether.
    fn enable_edge(&self, edge: Edge) {
        let mut icr = RGPIO_ICR(0);
        icr.set_IRQC(match edge {
            Edge::Rising => ICR_IRQC_RISING,
            Edge::Falling => ICR_IRQC_FALLING,
            Edge::Both => ICR_IRQC_EITHER,
        });
        icr.set_IRQS(true);
        icr.set_LK(true);
        icr.set_ISF(true);
        self.port.ICR(usize::from(self.pin)).write_value(icr);
    }

    /// Ask the pin to stop interrupting. A locked `ICR` ignores this until
    /// reset, so the edges stay armed; the handler then records into a slot
    /// no wait is armed on, which costs an interrupt and nothing else.
    fn disable_edge(&self) {
        self.port
            .ICR(usize::from(self.pin))
            .write_value(RGPIO_ICR(0));
    }

    fn edge_slot(&self) -> &'static EdgeSlot {
        &self.state.slots[usize::from(self.pin)]
    }
}

/// `ICR.IRQC`: interrupt on a rising edge.
const ICR_IRQC_RISING: u8 = 0b1001;
/// `ICR.IRQC`: interrupt on a falling edge.
const ICR_IRQC_FALLING: u8 = 0b1010;
/// `ICR.IRQC`: interrupt on either edge.
const ICR_IRQC_EITHER: u8 = 0b1011;

consortium_hal::__gpio_modes!(crate);

#[cfg(test)]
mod tests {
    use core::future::Future;

    use super::*;

    #[test]
    fn enable_edge_selects_interrupt_1_locks_and_clears_the_flag() {
        let mut regs = [0u32; 0x128 / 4];
        // SAFETY: The array backs every RGPIO register the sequence touches.
        let port = unsafe { RGPIO::from_ptr(regs.as_mut_ptr().cast()) };
        static STATE: State = State::new();
        let raw = RawPin {
            port,
            pin: 5,
            state: &STATE,
        };
        raw.enable_edge(Edge::Both);
        // ISF | LK | IRQS | IRQC = either edge.
        assert_eq!(
            regs[0x80 / 4 + 5],
            1 << 24 | 1 << 23 | 1 << 20 | 0b1011 << 16
        );
        raw.enable_edge(Edge::Rising);
        assert_eq!(regs[0x80 / 4 + 5] >> 16 & 0xf, 0b1001);
        raw.enable_edge(Edge::Falling);
        assert_eq!(regs[0x80 / 4 + 5] >> 16 & 0xf, 0b1010);
    }

    #[test]
    fn service_clears_isfr1_and_records_each_flagged_pin() {
        let mut regs = [0u32; 0x128 / 4];
        // SAFETY: The array backs every RGPIO register the sequence touches.
        let port = unsafe { RGPIO::from_ptr(regs.as_mut_ptr().cast()) };
        static STATE: State = State::new();
        let mut armed = STATE.slots[7].arm();
        regs[0x120 / 4] = 1 << 7; // ISFR0: Linux's flag, not ours.
        STATE.service(port);
        assert_eq!(regs[0x124 / 4], 0, "nothing in ISFR1, nothing cleared");
        regs[0x124 / 4] = 1 << 7 | 1 << 2;
        STATE.service(port);
        assert_eq!(regs[0x124 / 4], 1 << 7 | 1 << 2); // W1C of what was read.
        assert_eq!(regs[0x120 / 4], 1 << 7, "ISFR0 left alone");
        let mut wait = core::pin::pin!(armed.edge());
        let poll = wait.as_mut().poll(&mut core::task::Context::from_waker(
            core::task::Waker::noop(),
        ));
        assert!(poll.is_ready());
    }
}
