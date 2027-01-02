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

//! STM32MP2 general-purpose timers and their operating modes.
//!
//! A [`Timer`] owns one timer register block, taken from its peripheral
//! singleton. Consume it with one of the mode drivers, following
//! `embassy-stm32`'s low-level timer plus mode-driver layering:
//!
//! ```ignore
//! let p = consortium_hal_stm32mp2::init();
//! let pwm = Timer::new(p.TIM3).into_pwm(1_000);
//! ```
//!
//! Capture modes also support typed capture interrupts. With the `dma` feature,
//! [`ringbuffered`] adds HPDMA-backed compare, burst and capture streams, whose
//! channel must implement this module's request traits for the timer:
//!
//! ```ignore
//! let mut dma = DmaChannel::new(p.HPDMA1_Channel0, Irqs)?;
//! pwm.write_dma(Ch1, &mut dma, &values).await?;
//! ```

use core::marker::PhantomData;

use embassy_hal_internal::Peri;
use pac::peripherals::timer::TIM;

use crate::pac;

pub(crate) mod capture_interrupt;
pub mod complementary_pwm;
pub mod hall;
pub mod input_capture;
pub mod low_level;
pub mod one_pulse;
pub mod output_compare;
pub mod pwm;
pub mod pwm_input;
pub mod qei;
pub mod ringbuffered;

pub use capture_interrupt::{CaptureInstance, CaptureInterruptHandler};
pub use complementary_pwm::{ComplementaryPwm, ComplementaryPwmChannel};
pub use hall::HallSensor;
pub use input_capture::{Capture, InputCapture};
pub use one_pulse::OnePulse;
pub use output_compare::{OutputCompare, OutputCompareChannel};
pub use pwm::{Pwm, PwmChannel};
pub use pwm_input::{PwmInput, PwmMeasurement};
pub use qei::Qei;
pub use ringbuffered::{
    RingBufferedCapture, RingBufferedPwmBurst, RingBufferedPwmChannel, TimerDmaWord,
};

/// A timer capture/compare channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Channel {
    /// Channel 1.
    Ch1,
    /// Channel 2.
    Ch2,
    /// Channel 3.
    Ch3,
    /// Channel 4.
    Ch4,
}

impl Channel {
    pub(crate) const fn index(self) -> usize {
        match self {
            Self::Ch1 => 0,
            Self::Ch2 => 1,
            Self::Ch3 => 2,
            Self::Ch4 => 3,
        }
    }
}

mod sealed {
    pub trait TimerChannel {}
}

/// A timer channel as a type, for the DMA paths whose request depends on it.
pub trait TimerChannel: sealed::TimerChannel {
    /// The channel this marker stands for.
    const CHANNEL: Channel;
}

macro_rules! timer_channels {
    ($($marker:ident => $channel:ident),+ $(,)?) => {$(
        #[doc = concat!("Marker for [`Channel::", stringify!($channel), "`].")]
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub struct $marker;
        impl sealed::TimerChannel for $marker {}
        impl TimerChannel for $marker {
            const CHANNEL: Channel = Channel::$channel;
        }
    )+};
}

timer_channels!(Ch1 => Ch1, Ch2 => Ch2, Ch3 => Ch3, Ch4 => Ch4);

/// Output polarity of a timer channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Polarity {
    /// Output is high while the channel is active.
    ActiveHigh,
    /// Output is low while the channel is active.
    ActiveLow,
}

/// Width of a timer's counter and auto-reload register.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum TimerWidth {
    /// 16-bit timer.
    Bits16,
    /// 32-bit timer, such as TIM2 or TIM5.
    Bits32,
}

/// Platform-owned hardware configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct HwConfig;

/// Crate-internal half of [`Instance`]: visible to the generated bindings that
/// implement it, sealed against downstream crates.
pub(crate) trait SealedInstance {
    /// This instance's register block, at its database-resolved base.
    fn regs() -> TIM;
}

::consortium_hal::lines! {
    /// Interrupt lines of a TIM instance.
    pub struct Lines {
        /// Global line of a general-purpose or basic timer.
        irq,
        /// Update (advanced timers: `TIMn_UP`).
        up,
        /// Capture/compare (advanced timers: `TIMn_CC`).
        cc,
        /// Break (advanced timers: `TIMn_BRK`).
        brk,
        /// Trigger and commutation (advanced timers: `TIMn_TRG_COM`).
        trg_com,
    }
}

/// A timer the [`Timer`] driver can drive.
///
/// Implemented by the generated peripheral singletons; sealed so the base
/// address and counter width stay single-sourced from the chip database.
#[allow(private_bounds)]
pub trait Instance:
    SealedInstance
    + crate::rcc::Clocked
    + crate::rif::Peripheral
    + consortium_hal::Instance<Hw = HwConfig>
{
    /// Every interrupt line this instance raises toward this core.
    const LINES: Lines;
    /// Whether this timer's counter and auto-reload register are 32 bits wide.
    const WIDTH: TimerWidth;
}

/// Bind a generated peripheral singleton to this driver. Invoked only by the
/// generated `peripherals` module.
macro_rules! impl_tim {
    ($instance:ident, $base:expr, $width:ident, $lines:tt) => {
        ::consortium_hal::impl_signals!(crate, timer, $instance, $lines);
        crate::timer::impl_capture_instance!($instance, $lines);

        impl crate::timer::SealedInstance for crate::peripherals::$instance {
            #[inline]
            fn regs() -> crate::pac::peripherals::timer::TIM {
                // SAFETY: `$base` is this instance's timer base as extracted
                // from the chip database, and the singleton this impl is keyed
                // to can be held by only one driver at a time.
                unsafe { crate::pac::peripherals::timer::TIM::from_ptr($base as *mut ()) }
            }
        }

        impl ::consortium_hal::Instance for crate::peripherals::$instance {
            type Hw = crate::timer::HwConfig;
        }

        impl crate::timer::Instance for crate::peripherals::$instance {
            const LINES: crate::timer::Lines =
                ::consortium_hal::lines_value!(crate::timer::Lines $lines);
            const WIDTH: crate::timer::TimerWidth = crate::timer::TimerWidth::$width;
        }
    };
}
pub(crate) use impl_tim;

// Channel counts follow the CMSIS IS_TIM_CCx_INSTANCE definitions. Select the
// dedicated CC vector on advanced timers and the global vector on other timers.
macro_rules! impl_capture_instance {
    (TIM6, $lines:tt) => {};
    (TIM7, $lines:tt) => {};
    ($instance:ident, { irq: $line:expr => $irq:ident }) => {
        crate::timer::impl_capture_instance!(@impl $instance, irq);
    };
    ($instance:ident, { cc: $line:expr => $irq:ident $(, $($rest:tt)*)? }) => {
        crate::timer::impl_capture_instance!(@impl $instance, cc);
    };
    ($instance:ident, { $field:ident: $line:expr => $irq:ident, $($rest:tt)+ }) => {
        crate::timer::impl_capture_instance!($instance, { $($rest)+ });
    };
    (@channels TIM10) => { 1 };
    (@channels TIM11) => { 1 };
    (@channels TIM12) => { 2 };
    (@channels TIM13) => { 1 };
    (@channels TIM14) => { 1 };
    (@channels TIM15) => { 2 };
    (@channels TIM16) => { 1 };
    (@channels TIM17) => { 1 };
    (@channels $instance:ident) => { 4 };
    (@impl $instance:ident, $signal:ident) => {
        impl crate::timer::capture_interrupt::CaptureState for crate::peripherals::$instance {
            fn capture_waker() -> &'static ::embassy_sync::waitqueue::AtomicWaker {
                static WAKER: ::embassy_sync::waitqueue::AtomicWaker =
                    ::embassy_sync::waitqueue::AtomicWaker::new();
                &WAKER
            }
        }

        impl crate::timer::CaptureInstance for crate::peripherals::$instance {
            type CaptureInterrupt = <Self as ::consortium_hal::interrupt::typelevel::InterruptSignal<
                crate::timer::signal::$signal,
            >>::Interrupt;
            const CAPTURE_LINE: ::consortium_hal::line::Line =
                <Self as ::consortium_hal::interrupt::typelevel::InterruptSignal<
                    crate::timer::signal::$signal,
                >>::LINE;
            const CAPTURE_CHANNELS: usize = crate::timer::impl_capture_instance!(@channels $instance);
        }
    };
}
pub(crate) use impl_capture_instance;

crate::dma::dma_trait!(
    /// A DMA channel that can serve `T`'s capture/compare request for channel
    /// `C`.
    Dma,
    C: TimerChannel
);
crate::dma::dma_trait!(
    /// A DMA channel that can serve `T`'s update request, which also drives
    /// `DMAR` burst transfers.
    UpDma
);
crate::dma::dma_trait!(
    /// A DMA channel that can serve `T`'s trigger request.
    TriggerDma
);
crate::dma::dma_trait!(
    /// A DMA channel that can serve `T`'s commutation request.
    ComDma
);

/// Exclusive ownership of one STM32MP2 timer, `T`.
///
/// `T` is the timer singleton the driver was built from; the DMA paths use it
/// to require a channel that serves `T`'s requests.
///
/// Dropping this handle stops the counter and leaves the channel configuration in place.
pub struct Timer<'d, T> {
    tim: TIM,
    clock_hz: u32,
    width: TimerWidth,
    /// The RCC gate, released after [`Drop`] has stopped the counter. `None`
    /// only for fake-register tests.
    _claim: Option<crate::claim::Claim>,
    _instance: PhantomData<&'d mut T>,
}

impl<'d, T: Instance> Timer<'d, T> {
    /// Bind a timer from its peripheral singleton.
    ///
    /// The counter width comes from the chip database, so 32-bit timers such as
    /// TIM2 and TIM5 are recognized without the caller declaring it. The
    /// constructor claims the instance's RCC gate.
    pub fn new(
        peri: impl crate::IntoAssigned<Assigned = crate::Assigned<'d, T>>,
    ) -> Result<Self, crate::claim::ClaimError>
    where
        T: 'd,
    {
        crate::claim::check::<T>()?;
        let peri = peri.into_assigned();
        let (peri, _) = peri.into_parts();
        // SAFETY: Assigned proves this singleton's platform configuration.
        unsafe { Self::new_raw(peri, T::frequency()) }
    }

    /// Initialize with a raw singleton and explicit hardware settings.
    ///
    /// # Safety
    ///
    /// The singleton must have its platform access grants, clock, and resources
    /// configured for the supplied kernel rate.
    pub unsafe fn new_raw(
        _peri: Peri<'d, T>,
        clock_hz: u32,
    ) -> Result<Self, crate::claim::ClaimError> {
        // The singleton borrow keeps register access exclusive for the handle's lifetime.
        assert!(clock_hz > 0, "timer clock must be non-zero");
        let claim = crate::claim::enable::<T>()?;
        Ok(Self {
            tim: T::regs(),
            clock_hz,
            width: T::WIDTH,
            _claim: Some(claim),
            _instance: PhantomData,
        })
    }
}

impl<'d, T> Timer<'d, T> {
    /// Build a timer over an arbitrary register block, for tests that stand a
    /// plain array in for the timer.
    #[cfg(test)]
    pub(crate) fn over(tim: TIM, clock_hz: u32, width: TimerWidth) -> Self {
        Self {
            tim,
            clock_hz,
            width,
            _claim: None,
            _instance: PhantomData,
        }
    }

    /// Consume this timer and configure it for PWM output.
    pub fn into_pwm(self, freq_hz: u32) -> Pwm<'d, T> {
        Pwm::new(self, freq_hz)
    }

    /// Consume this timer and configure explicitly aligned PWM output.
    pub fn into_pwm_with_mode(
        self,
        freq_hz: u32,
        counting_mode: low_level::CountingMode,
    ) -> Pwm<'d, T> {
        Pwm::new_with_mode(self, freq_hz, counting_mode)
    }

    /// Timer kernel-clock frequency.
    pub const fn clock_hz(&self) -> u32 {
        self.clock_hz
    }

    /// Counter width for this timer.
    pub const fn width(&self) -> TimerWidth {
        self.width
    }

    pub(crate) const fn regs(&self) -> TIM {
        self.tim
    }
}

impl<T> Drop for Timer<'_, T> {
    fn drop(&mut self) {
        self.stop();
    }
}
