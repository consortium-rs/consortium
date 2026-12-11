//! Shared configuration for GPIO pins assigned by the platform.

/// The physical level that represents an active GPIO.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Polarity {
    #[default]
    ActiveHigh,
    ActiveLow,
}

impl Polarity {
    /// Convert a logical active state to a physical level, or vice versa.
    pub fn apply(self, state: bool) -> bool {
        state ^ (self == Self::ActiveLow)
    }
}

/// The initial state of a manifest-assigned output.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Initial {
    Active,
    #[default]
    Inactive,
}

impl Initial {
    #[doc(hidden)]
    pub fn is_active(self) -> bool {
        self == Self::Active
    }
}

/// GPIO manifest mode for a dedicated output.
pub enum OutputMode {}
/// GPIO manifest mode for a dedicated input.
pub enum InputMode {}
/// GPIO manifest mode for a pin that can change direction.
pub enum FlexMode {}

/// Configuration carried by an assigned GPIO pin.
pub struct PinHw<'d, M> {
    #[doc(hidden)]
    pub polarity: Polarity,
    #[doc(hidden)]
    pub initial: Initial,
    #[doc(hidden)]
    pub config: &'d [crate::pinctrl::PinConfig],
    #[doc(hidden)]
    pub mode: core::marker::PhantomData<M>,
}

impl<M> Copy for PinHw<'_, M> {}
impl<M> Clone for PinHw<'_, M> {
    fn clone(&self) -> Self {
        *self
    }
}

/// Shared driver wrappers. A chip provides the register-backed `RawPin`.
#[doc(hidden)]
#[macro_export]
macro_rules! __gpio_modes {
    ($chip:ident) => {
        /// An assigned, type-erased GPIO pin carrying its electrical settings.
        pub type Assigned<'d, M> =
            $crate::Assigned<'d, RawPin, $crate::gpio::PinHw<'d, M>, Option<$chip::claim::Claim>>;

        /// Preload the assigned output level before enabling the output driver.
        #[doc(hidden)]
        pub fn prepare_output(pin: &Assigned<'_, OutputMode>) {
            pin.peripheral().write(pin.hardware().polarity.apply(pin.hardware().initial.is_active()));
            pin.peripheral().set_output(true);
        }

        /// A dedicated GPIO output.
        pub struct Output<'d>(Assigned<'d, OutputMode>);

        impl<'d> Output<'d> {
            /// Preload the assigned initial level and enable the output.
            pub fn new(pin: impl $crate::IntoAssigned<Assigned = Assigned<'d, OutputMode>>) -> Self {
                let pin = pin.into_assigned();
                prepare_output(&pin);
                Self(pin)
            }

            /// Initialize a chip select at its inactive level.
            #[doc(hidden)]
            pub fn new_inactive(pin: impl $crate::IntoAssigned<Assigned = Assigned<'d, OutputMode>>) -> Self {
                let pin = pin.into_assigned();
                pin.peripheral().write(pin.hardware().polarity.apply(false));
                pin.peripheral().set_output(true);
                Self(pin)
            }

            /// Whether the latched output level represents active.
            pub fn is_active(&self) -> bool {
                self.0.hardware().polarity.apply(self.is_set_high())
            }
        }

        /// A GPIO with runtime-selectable direction. Starts as an input.
        pub struct Flex<'d>(Assigned<'d, FlexMode>);

        impl<'d> Flex<'d> {
            /// Configure input mode and preload the assigned initial output level.
            pub fn new(pin: impl $crate::IntoAssigned<Assigned = Assigned<'d, FlexMode>>) -> Self {
                let pin = pin.into_assigned();
                pin.peripheral().set_output(false);
                pin.peripheral().write(pin.hardware().polarity.apply(pin.hardware().initial.is_active()));
                Self(pin)
            }

            /// Enable input mode, releasing the line.
            pub fn set_as_input(&mut self) {
                self.0.peripheral().set_output(false);
            }

            /// Enable output mode using the current output latch.
            pub fn set_as_output(&mut self) {
                self.0.peripheral().set_output(true);
            }
        }

        /// A dedicated GPIO input.
        pub struct Input<'d, M: $crate::mode::Mode = $crate::mode::Blocking>(
            Assigned<'d, InputMode>,
            PhantomData<M>,
        );

        impl<'d> Input<'d, $crate::mode::Blocking> {
            /// Enable polling input mode.
            pub fn new_blocking(pin: impl $crate::IntoAssigned<Assigned = Assigned<'d, InputMode>>) -> Self {
                let pin = pin.into_assigned();
                pin.peripheral().set_output(false);
                Self(pin, PhantomData)
            }
        }

        $crate::__gpio_modes!(@output Output);
        $crate::__gpio_modes!(@output Flex);
        $crate::__gpio_modes!(@input Flex<'_>);
        $crate::__gpio_modes!(@input Input<'_, $crate::mode::Blocking>);

        impl embedded_hal::digital::ErrorType for Input<'_, $crate::mode::Blocking> {
            type Error = core::convert::Infallible;
        }
    };
    (@output $driver:ident) => {
        impl $driver<'_> {
            /// Drive physical high.
            pub fn set_high(&mut self) {
                self.0.peripheral().write(true);
            }

            /// Drive physical low.
            pub fn set_low(&mut self) {
                self.0.peripheral().write(false);
            }

            /// Drive the assigned active level.
            pub fn set_active(&mut self) {
                self.0.peripheral().write(self.0.hardware().polarity.apply(true));
            }

            /// Drive the assigned inactive level.
            pub fn set_inactive(&mut self) {
                self.0.peripheral().write(self.0.hardware().polarity.apply(false));
            }

            /// Read the physical output latch.
            pub fn is_set_high(&self) -> bool {
                self.0.peripheral().is_set_high()
            }

            /// Toggle the physical output latch.
            pub fn toggle(&mut self) {
                self.0.peripheral().toggle();
            }
        }

        impl embedded_hal::digital::ErrorType for $driver<'_> {
            type Error = core::convert::Infallible;
        }

        impl embedded_hal::digital::OutputPin for $driver<'_> {
            fn set_high(&mut self) -> Result<(), Self::Error> {
                Self::set_high(self);
                Ok(())
            }

            fn set_low(&mut self) -> Result<(), Self::Error> {
                Self::set_low(self);
                Ok(())
            }
        }

        impl embedded_hal::digital::StatefulOutputPin for $driver<'_> {
            fn is_set_high(&mut self) -> Result<bool, Self::Error> {
                Ok(Self::is_set_high(self))
            }

            fn is_set_low(&mut self) -> Result<bool, Self::Error> {
                Ok(!Self::is_set_high(self))
            }

            fn toggle(&mut self) -> Result<(), Self::Error> {
                Self::toggle(self);
                Ok(())
            }
        }
    };
    (@input $driver:ty) => {
        impl $driver {
            /// Sample the physical pad level.
            pub fn is_high(&self) -> bool {
                self.0.peripheral().is_high()
            }

            /// Sample the physical pad level using the assigned polarity.
            pub fn is_active(&self) -> bool {
                self.0.hardware().polarity.apply(self.is_high())
            }
        }

        impl embedded_hal::digital::InputPin for $driver {
            fn is_high(&mut self) -> Result<bool, Self::Error> {
                Ok(Self::is_high(self))
            }

            fn is_low(&mut self) -> Result<bool, Self::Error> {
                Ok(!Self::is_high(self))
            }
        }
    };
}
