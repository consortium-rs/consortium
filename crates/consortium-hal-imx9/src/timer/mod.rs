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

//! i.MX 9 TPM timers and their operating modes.
//!
//! A [`Timer`] owns one TPM register block, taken from its peripheral
//! singleton. Consume it with [`Timer::into_pwm`] to select PWM mode,
//! mirroring Embassy's timer-driver ownership model:
//!
//! ```ignore
//! let p = consortium_hal_imx9::init();
//! let pwm = Timer::new(p.TPM1).into_pwm(1_000);
//! ```

use core::marker::PhantomData;

use embassy_hal_internal::Peri;
use pac::peripherals::tpm::TPM;

use crate::pac;

pub mod one_pulse;
pub mod pwm;
pub mod qei;
pub mod ringbuffered;

pub use one_pulse::OnePulse;
pub use pwm::{Pwm, PwmChannel};
pub use qei::Qei;
pub use ringbuffered::{
    CaptureEdge, CaptureTransfer, InputCapture, PwmTransfer, RingBufferedCapture, RingBufferedPwm,
};

/// A TPM channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Channel {
    /// Channel 0.
    Ch0,
    /// Channel 1.
    Ch1,
    /// Channel 2.
    Ch2,
    /// Channel 3.
    Ch3,
}

impl Channel {
    pub(crate) const fn index(self) -> usize {
        match self {
            Self::Ch0 => 0,
            Self::Ch1 => 1,
            Self::Ch2 => 2,
            Self::Ch3 => 3,
        }
    }
}

mod sealed {
    pub trait TimerChannel {}
}

/// A TPM channel as a type, for the DMA paths whose request depends on it.
///
/// One TPM request serves a channel pair (channels 0/2 share one, 1/3 the
/// other), so [`Dma<T, C>`] is keyed by the channel and the generated impls
/// map it to the right request.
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

timer_channels!(Ch0 => Ch0, Ch1 => Ch1, Ch2 => Ch2, Ch3 => Ch3);

/// Digital filter setting for a TPM channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct InputFilter(u8);

impl InputFilter {
    /// Bypass the input filter.
    pub const NONE: Self = Self(0);

    /// Construct a filter from its four-bit hardware encoding.
    pub const fn new(bits: u8) -> Self {
        assert!(bits < 16, "input filter encoding must fit four bits");
        Self(bits)
    }

    const fn bits(self) -> u8 {
        self.0
    }
}

/// Platform-owned hardware configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct HwConfig {
    pub clock_hz: u32,
}

/// Crate-internal half of [`Instance`]: visible to the generated bindings that
/// implement it, sealed against downstream crates.
pub(crate) trait SealedInstance: crate::claim::Clocked {
    /// This instance's register block, at its database-resolved base.
    fn regs() -> TPM;
}

::consortium_hal::lines! {
    /// Interrupt lines of a TPM instance.
    pub struct Lines {
        /// This instance's interrupt line.
        irq,
    }
}

/// A TPM the [`Timer`] driver can drive.
///
/// Implemented by the generated peripheral singletons; sealed so the base
/// address stays single-sourced from the chip database.
#[allow(private_bounds)]
pub trait Instance: SealedInstance + consortium_hal::Instance<Hw = HwConfig> {
    /// Every interrupt line this instance raises toward this core.
    const LINES: Lines;
}

/// Bind a generated peripheral singleton to this driver. Invoked only by the
/// generated `peripherals` module.
macro_rules! impl_tpm {
    ($instance:ident, $base:expr, $lines:tt) => {
        ::consortium_hal::impl_signals!(crate, timer, $instance, $lines);

        crate::claim::clocked!($instance);

        impl crate::timer::SealedInstance for crate::peripherals::$instance {
            #[inline]
            fn regs() -> crate::pac::peripherals::tpm::TPM {
                // SAFETY: `$base` is this instance's TPM base as extracted from
                // the chip database, and the singleton this impl is keyed to
                // can be held by only one driver at a time.
                unsafe { crate::pac::peripherals::tpm::TPM::from_ptr($base as *mut ()) }
            }
        }

        impl ::consortium_hal::Instance for crate::peripherals::$instance {
            type Hw = crate::timer::HwConfig;
        }

        impl crate::timer::Instance for crate::peripherals::$instance {
            const LINES: crate::timer::Lines =
                ::consortium_hal::lines_value!(crate::timer::Lines $lines);
        }
    };
}
pub(crate) use impl_tpm;

crate::dma::dma_trait!(
    /// A DMA channel that can serve `T`'s request for channel `C`, which the
    /// TPM raises on that channel's compare or capture event.
    Dma,
    C: TimerChannel
);
crate::dma::dma_trait!(
    /// A DMA channel that can serve `T`'s counter-overflow request.
    OverflowDma
);

/// Output polarity of a timer channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Polarity {
    /// Active-high output.
    ActiveHigh,
    /// Active-low output.
    ActiveLow,
}

/// Exclusive ownership of one i.MX 9 TPM timer, `T`.
///
/// `T` is the TPM singleton the timer was built from; the DMA paths use it to
/// require a channel that serves `T`'s requests.
///
/// Dropping this handle stops the counter and leaves the channel configuration in place.
pub struct Timer<'d, T> {
    _claim: crate::claim::Claim,
    tpm: TPM,
    clock_hz: u32,
    _instance: PhantomData<&'d mut T>,
}

impl<'d, T: Instance> Timer<'d, T> {
    /// Bind a TPM from its peripheral singleton.
    ///
    /// The platform must leave the instance's clock root enabled; `clock_hz` is
    /// the frequency it runs at.
    pub fn new(
        peri: impl crate::IntoAssigned<Assigned = crate::Assigned<'d, T>>,
    ) -> Result<Self, crate::claim::ClaimError>
    where
        T: 'd,
    {
        let peri = peri.into_assigned();
        let (peri, hw) = peri.into_parts();
        // SAFETY: Assigned proves this singleton's platform configuration.
        unsafe { Self::new_raw(peri, hw) }
    }

    /// Initialize with a raw singleton and explicit hardware settings.
    ///
    /// # Safety
    ///
    /// The singleton must have its platform access grants, clock, and resources
    /// configured as specified by `hw`.
    pub unsafe fn new_raw(
        _peri: Peri<'d, T>,
        hw: HwConfig,
    ) -> Result<Self, crate::claim::ClaimError> {
        // The singleton borrow keeps register access exclusive for the handle's lifetime.
        assert!(hw.clock_hz > 0, "timer clock must be non-zero");
        // On i.MX 93 Linux closes the gate of every peripheral no kernel
        // driver claims; the first register access would BusFault without this.
        let claim = crate::claim::enable::<T>()?;
        Ok(Self {
            _claim: claim,
            tpm: T::regs(),
            clock_hz: hw.clock_hz,
            _instance: PhantomData,
        })
    }
}

impl<'d, T> Timer<'d, T> {
    /// Build a timer over an arbitrary register block, for tests that stand a
    /// plain array in for the TPM.
    #[cfg(test)]
    pub(crate) fn over(tpm: TPM, clock_hz: u32) -> Self {
        Self {
            _claim: crate::claim::Claim::unclaimed(),
            tpm,
            clock_hz,
            _instance: PhantomData,
        }
    }

    /// Consume this timer and configure it for PWM output.
    pub fn into_pwm(self, freq_hz: u32) -> Pwm<'d, T> {
        Pwm::new(self, freq_hz)
    }

    /// Timer input-clock frequency.
    pub const fn clock_hz(&self) -> u32 {
        self.clock_hz
    }

    pub(crate) const fn regs(&self) -> TPM {
        self.tpm
    }
}

impl<T> Timer<'_, T> {
    fn stop(&mut self) {
        // The counter clock domain acknowledges the CMOD write before
        // registers that require a stopped timer can be programmed.
        self.tpm.SC().modify(|w| {
            w.set_CMOD(0);
            // Writing one would acknowledge a pending overflow.
            w.set_TOF(false);
        });
        while self.tpm.SC().read().CMOD() != 0 {
            core::hint::spin_loop();
        }
    }
}

impl<T> Drop for Timer<'_, T> {
    fn drop(&mut self) {
        self.stop();
        self.tpm.QDCTRL().write_value(Default::default());
        self.tpm.CONF().modify(|w| {
            w.set_CSOO(false);
            w.set_CSOT(false);
            w.set_CROT(false);
        });
    }
}
