//! GPIO driver backed by an STM32MP2 GPIO port instance.
//!
//! Select a port by handing its peripheral singleton to [`Gpio::new`], then
//! take individual [`Pin`]s with [`Gpio::pin`]:
//!
//! ```ignore
//! let p = consortium_hal_stm32mp2::init();
//! let heartbeat = Gpio::new(p.GPIOA).pin(0).into_output(Level::Low);
//! ```
//!
//! Each pin is handed out at most once: [`Pin`] is neither `Copy` nor `Clone`,
//! and [`Gpio::pin`] panics (and [`Gpio::try_pin`] returns `None`) for a pin
//! the port already gave away, so two owners can never drive the same line.
//!
//! Pins implement the standard [`embedded_hal::digital`] output/input traits.
//! Pin operations are infallible on this hardware.
//!
//! Edge interrupts (async [`embedded_hal_async::digital::Wait`]) are not wired
//! yet. The [`State`] scaffold below is the seam a future revision will use:
//! the EXTI line handlers read the pending register and forward the pending-pin
//! mask to [`on_interrupt`].

use core::convert::Infallible;
use core::marker::PhantomData;

use embassy_hal_internal::{Peri, PeripheralType};
use embassy_sync::waitqueue::AtomicWaker;
use pac::peripherals::gpio::{GPIO, GPIO_BRR, GPIO_BSRR};

use crate::pac;

/// Number of pins in an STM32 GPIO port.
const PIN_COUNT: u8 = 16;

/// Output level of a pin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    /// Logic low.
    Low,
    /// Logic high.
    High,
}

/// Per-port interrupt state shared between a [`Gpio`] port and its IRQ handler.
///
/// This is the seam for future async edge support: it is `const`-constructible
/// for a `static`, holds one waker per pin, and wakes the tasks selected by a
/// pending-pin mask. Nothing routes an interrupt here yet; the EXTI wiring and
/// the [`embedded_hal_async::digital::Wait`] impl on [`Pin`] are deliberately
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
    /// EXTI, not the port (P3.2).
    pub struct Lines {}
}

/// A GPIO port the [`Gpio`] driver can drive.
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

/// A GPIO port. Hand out [`Pin`]s with [`Gpio::pin`].
pub struct Gpio<'d> {
    port: GPIO,
    /// Bit `n` is set once pin `n` has been handed out.
    taken: u32,
    _lifetime: PhantomData<&'d mut ()>,
}

impl<'d> Gpio<'d> {
    /// Bind a GPIO port from its peripheral singleton.
    ///
    /// Pins carry the peripheral's lifetime, so they can outlive the port
    /// handle and several pins can be used together.
    ///
    /// The platform must leave the port clocked and its pads muxed.
    ///
    /// ```no_run
    /// use consortium_hal_stm32mp2::{Peri, gpio::{Gpio, Instance}};
    ///
    /// fn two_pins<T: Instance>(mut port: Peri<'_, T>) {
    ///     {
    ///         let mut gpio = Gpio::new(port.reborrow());
    ///         let mut first = gpio.pin(0);
    ///         let mut second = gpio.pin(1);
    ///         first.set_high();
    ///         second.set_low();
    ///     }
    ///     let _gpio = Gpio::new(port);
    /// }
    /// ```
    ///
    /// ```compile_fail,E0597
    /// use consortium_hal_stm32mp2::{Peri, gpio::{Gpio, Instance}};
    ///
    /// fn escape<T: Instance>(mut port: Peri<'_, T>) {
    ///     let mut pin = {
    ///         let mut local = port.reborrow();
    ///         Gpio::new(local.reborrow()).pin(0)
    ///     };
    ///     pin.set_high();
    /// }
    /// ```
    pub fn new<T: Instance>(_peri: Peri<'d, T>) -> Self {
        // The singleton borrow keeps register access exclusive for the handle's lifetime.
        Self {
            port: T::regs(),
            taken: 0,
            _lifetime: PhantomData,
        }
    }

    /// Take the [`Pin`] at index `pin` (`0..16`), unconfigured.
    ///
    /// # Panics
    ///
    /// Panics if `pin >= 16` or if this pin was already taken.
    pub fn pin(&mut self, pin: u8) -> Pin<'d> {
        self.try_pin(pin)
            .expect("GPIO pin index out of range or already taken")
    }

    /// Take the [`Pin`] at index `pin`, or `None` if the index is out of range
    /// or the pin was already taken.
    pub fn try_pin(&mut self, pin: u8) -> Option<Pin<'d>> {
        claim(&mut self.taken, pin).then_some(Pin {
            port: self.port,
            pin,
            _lifetime: PhantomData,
        })
    }
}

/// A single GPIO pin.
///
/// Owning a `Pin` is the only way to drive its line, so it deliberately
/// implements neither `Copy` nor `Clone`. Dropping the pin leaves its mode
/// and latched output level in place.
pub struct Pin<'d> {
    port: GPIO,
    pin: u8,
    _lifetime: PhantomData<&'d mut ()>,
}

/// Mark `pin` taken in `taken`, returning whether it was free and in range.
fn claim(taken: &mut u32, pin: u8) -> bool {
    if pin >= PIN_COUNT {
        return false;
    }
    let mask = 1u32 << pin;
    if *taken & mask != 0 {
        return false;
    }
    *taken |= mask;
    true
}

impl Pin<'_> {
    #[inline]
    fn mask(&self) -> u32 {
        1u32 << self.pin
    }

    /// Configure the pin as a push-pull output driving `initial`.
    pub fn into_output(self, initial: Level) -> Self {
        match initial {
            Level::Low => self.write_low(),
            Level::High => self.write_high(),
        }
        // MODER holds two bits per pin: 0b01 selects general-purpose output.
        let shift = u32::from(self.pin) * 2;
        self.port
            .MODER()
            .modify(|w| w.0 = (w.0 & !(0b11 << shift)) | (0b01 << shift));
        self
    }

    /// Configure the pin as a high-impedance input.
    pub fn into_input(self) -> Self {
        // MODER 0b00 selects input mode.
        let shift = u32::from(self.pin) * 2;
        self.port.MODER().modify(|w| w.0 &= !(0b11 << shift));
        self
    }

    #[inline]
    fn write_high(&self) {
        // BSRR low half is atomic bit-set; other pins are unaffected.
        self.port.BSRR().write_value(GPIO_BSRR(self.mask()));
    }

    #[inline]
    fn write_low(&self) {
        // BRR is atomic bit-reset; other pins are unaffected.
        self.port.BRR().write_value(GPIO_BRR(self.mask()));
    }

    /// Drive the output high.
    pub fn set_high(&mut self) {
        self.write_high();
    }

    /// Drive the output low.
    pub fn set_low(&mut self) {
        self.write_low();
    }

    /// Toggle the output.
    pub fn toggle(&mut self) {
        if self.is_set_high() {
            self.write_low();
        } else {
            self.write_high();
        }
    }

    /// Read back the latched output level.
    pub fn is_set_high(&self) -> bool {
        self.port.ODR().read().0 & self.mask() != 0
    }

    /// Read the input level at the pad.
    pub fn is_high(&self) -> bool {
        self.port.IDR().read().0 & self.mask() != 0
    }
}

impl embedded_hal::digital::ErrorType for Pin<'_> {
    type Error = Infallible;
}

impl embedded_hal::digital::OutputPin for Pin<'_> {
    fn set_high(&mut self) -> Result<(), Infallible> {
        Pin::set_high(self);
        Ok(())
    }

    fn set_low(&mut self) -> Result<(), Infallible> {
        Pin::set_low(self);
        Ok(())
    }
}

impl embedded_hal::digital::StatefulOutputPin for Pin<'_> {
    fn is_set_high(&mut self) -> Result<bool, Infallible> {
        Ok(Pin::is_set_high(self))
    }

    fn is_set_low(&mut self) -> Result<bool, Infallible> {
        Ok(!Pin::is_set_high(self))
    }

    fn toggle(&mut self) -> Result<(), Infallible> {
        Pin::toggle(self);
        Ok(())
    }
}

impl embedded_hal::digital::InputPin for Pin<'_> {
    fn is_high(&mut self) -> Result<bool, Infallible> {
        Ok(Pin::is_high(self))
    }

    fn is_low(&mut self) -> Result<bool, Infallible> {
        Ok(!Pin::is_high(self))
    }
}

#[cfg(test)]
mod tests {
    use super::{Gpio, PIN_COUNT, claim};
    use crate::pac::peripherals::gpio::GPIO;
    use core::marker::PhantomData;

    /// `pin`/`try_pin` touch no registers, so a dangling base suffices.
    fn port() -> GPIO {
        // SAFETY: the tests below never dereference the block.
        unsafe { GPIO::from_ptr(core::ptr::NonNull::<u32>::dangling().as_ptr().cast()) }
    }

    #[test]
    fn claim_hands_each_pin_out_once() {
        let mut taken = 0;
        assert!(claim(&mut taken, 3));
        assert!(!claim(&mut taken, 3));
        assert!(claim(&mut taken, 0));
        assert!(claim(&mut taken, PIN_COUNT - 1));
        assert!(!claim(&mut taken, PIN_COUNT));
    }

    #[test]
    fn port_refuses_a_second_handle_to_a_pin() {
        let mut gpio = Gpio {
            port: port(),
            taken: 0,
            _lifetime: PhantomData,
        };
        assert!(gpio.try_pin(5).is_some());
        assert!(gpio.try_pin(5).is_none());
        assert!(gpio.try_pin(6).is_some());
    }

    #[test]
    #[should_panic(expected = "already taken")]
    fn pin_panics_on_reuse() {
        let mut gpio = Gpio {
            port: port(),
            taken: 0,
            _lifetime: PhantomData,
        };
        let _a = gpio.pin(1);
        let _b = gpio.pin(1);
    }
}
