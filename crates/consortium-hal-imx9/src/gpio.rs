//! Digital GPIO drivers over individually assigned pads.

use core::marker::PhantomData;

use embassy_hal_internal::{Peri, PeripheralType};
use embassy_sync::waitqueue::AtomicWaker;
use pac::peripherals::rgpio::{RGPIO, RGPIO_PCOR, RGPIO_PSOR, RGPIO_PTOR};

use crate::pac;

/// Number of pins in an RGPIO port.
const PIN_COUNT: u8 = 32;

/// Per-port interrupt state shared by a bank and its IRQ handler.
///
/// This is the seam for future async edge support: it is `const`-constructible
/// for a `static`, holds one waker per pin, and wakes the tasks selected by a
/// pending-pin mask. Nothing routes an interrupt here yet; the RGPIO `ISFR`
/// wiring and the [`embedded_hal_async::digital::Wait`] impl on GPIO inputs are
/// deliberately left for a later change so this can land without an API break.
pub struct State {
    wakers: [AtomicWaker; PIN_COUNT as usize],
}

impl State {
    /// Create an empty state suitable for a `static`.
    pub(crate) const fn new() -> Self {
        Self {
            wakers: [const { AtomicWaker::new() }; PIN_COUNT as usize],
        }
    }

    /// Wake the tasks waiting on the pins set in `pending_mask`.
    fn wake(&self, pending_mask: u32) {
        let mut mask = pending_mask;
        while mask != 0 {
            let pin = mask.trailing_zeros() as usize;
            self.wakers[pin].wake();
            mask &= mask - 1;
        }
    }
}

/// Crate-internal half of [`Instance`]: visible to the generated bindings that
/// implement it, sealed against downstream crates.
pub(crate) trait SealedInstance {
    /// This port's register block, at its database-resolved base.
    fn regs() -> RGPIO;
    /// This port's dedicated interrupt state.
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

/// Wake the tasks waiting on the pins set in `pending_mask` of port `T`.
///
/// A future RGPIO interrupt handler reads the port's `ISFR`, clears the
/// serviced flags, and passes the pending-pin mask here.
pub fn on_interrupt<T: Instance>(pending_mask: u32) {
    T::state().wake(pending_mask);
}

use crate::pinctrl::{self, Mux, PadError, PinConfig};

pub use consortium_hal::gpio::{FlexMode, Initial, InputMode, OutputMode, PinHw, Polarity};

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
    };
    critical_section::with(|_| {
        #[cfg(feature = "mimx93")]
        raw.port.PCNS().modify(|w| w.0 &= !raw.mask());
        raw.port.PDDR().modify(|w| w.0 &= !raw.mask());
        raw.port.PIDR().modify(|w| w.0 &= !raw.mask());
    });
    // SAFETY: The consumed pad singleton is the unique owner of this line.
    let erased = unsafe { Peri::new_unchecked(raw) };
    let hw = PinHw {
        polarity,
        initial,
        config,
        mode: PhantomData,
    };
    // SAFETY: The chip applier has applied the supplied GPIO route and pad settings.
    Ok(unsafe { Assigned::new_claimed(erased, hw, claim) })
}

/// Type-erased GPIO identity held by an assigned pin.
#[doc(hidden)]
#[derive(Clone, Copy)]
pub struct RawPin {
    port: RGPIO,
    pin: u8,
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
}

consortium_hal::__gpio_modes!(crate);
