//! Digital GPIO drivers over individually assigned pads.

use core::marker::PhantomData;

use embassy_hal_internal::{Peri, PeripheralType};
use embassy_sync::waitqueue::AtomicWaker;
use pac::peripherals::gpio::{GPIO, GPIO_BRR, GPIO_BSRR};

use crate::pac;

/// Number of pins in an STM32 GPIO port.
const PIN_COUNT: u8 = 16;

/// Per-port interrupt state shared by a bank and its IRQ handler.
///
/// This is the seam for future async edge support: it is `const`-constructible
/// for a `static`, holds one waker per pin, and wakes the tasks selected by a
/// pending-pin mask. Nothing routes an interrupt here yet; the EXTI wiring and
/// the [`embedded_hal_async::digital::Wait`] impl on GPIO inputs are deliberately
/// left for a later change so this can land without an API break.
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
            if pin < PIN_COUNT as usize {
                self.wakers[pin].wake();
            }
            mask &= mask - 1;
        }
    }
}

/// Crate-internal half of [`Instance`]: visible to the generated bindings that
/// implement it, sealed against downstream crates.
pub(crate) trait SealedInstance {
    /// This port's register block, at its database-resolved base.
    fn regs() -> GPIO;
    /// This port's dedicated interrupt state.
    fn state() -> &'static State;
}

::consortium_hal::lines! {
    /// Interrupt lines of a GPIO port: none. Edges reach the core through
    /// EXTI, not the port (SUP-D1).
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
/// A future EXTI interrupt handler reads the pending register, clears the
/// serviced lines, and passes the pending-pin mask here.
pub fn on_interrupt<T: Instance>(pending_mask: u32) {
    T::state().wake(pending_mask);
}

use crate::pinctrl::{self, Mux, PadError, PinConfig};

pub use consortium_hal::gpio::{FlexMode, Initial, InputMode, OutputMode, PinHw, Polarity};

/// Manifest mode for a pad with its digital input and output disabled.
pub enum AnalogMode {}

pub(crate) mod sealed {
    use crate::pinctrl::Pad;
    pub trait Pin: Pad {
        type Bank: super::Instance;
        const INDEX: u8;
    }
}

/// A pad with an STM32 GPIO line.
pub trait GpioPin: sealed::Pin {}

macro_rules! impl_gpio_pin {
    ($pad:ident, $bank:ident, $pin:literal) => {
        impl crate::gpio::sealed::Pin for crate::peripherals::$pad {
            type Bank = crate::peripherals::$bank;
            const INDEX: u8 = $pin;
        }
        impl crate::gpio::GpioPin for crate::peripherals::$pad {}
    };
}
pub(crate) use impl_gpio_pin;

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
        mode: PhantomData,
    };
    // SAFETY: The chip applier has applied the supplied GPIO route and pad settings.
    Ok(unsafe { Assigned::new_claimed(erased, hw, claim) })
}

/// Type-erased GPIO identity held by an assigned pin.
#[doc(hidden)]
#[derive(Clone, Copy)]
pub struct RawPin {
    port: GPIO,
    pin: u8,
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
    use super::*;

    #[test]
    fn output_drives_initial_and_physical_levels_with_active_low_polarity() {
        let mut regs = [0u32; 12];
        // SAFETY: The array backs all registers used by the test.
        let port = unsafe { GPIO::from_ptr(regs.as_mut_ptr().cast()) };
        // SAFETY: This test is the only owner of the fake pad.
        let pin = unsafe { Peri::new_unchecked(RawPin { port, pin: 2 }) };
        let hw = PinHw {
            polarity: Polarity::ActiveLow,
            initial: Initial::Inactive,
            config: &[],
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
}
