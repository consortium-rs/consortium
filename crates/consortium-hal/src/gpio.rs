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

//! Shared configuration for GPIO pins assigned by the platform.

/// The physical level that represents an active GPIO.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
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
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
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
/// GPIO manifest mode for an input with an edge interrupt (`interrupt` in the
/// manifest) on pad `P`.
///
/// Only a pin assigned in this mode builds `Input<'d, Async>`, and the pad type
/// names the interrupt line its binding must route (SUP-D1).
pub struct InterruptMode<P>(core::marker::PhantomData<P>, core::convert::Infallible);

/// The edges a manifest `interrupt` enables.
///
/// The hardware is armed for these edges once, when `Input::new` builds the
/// driver, and they stay fixed for its life (decided 2026-12-19, SUP-D1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Edge {
    /// Low to high.
    Rising,
    /// High to low.
    Falling,
    /// Either.
    Both,
}

impl Edge {
    /// Whether a rising edge raises the interrupt.
    pub fn rising(self) -> bool {
        matches!(self, Self::Rising | Self::Both)
    }

    /// Whether a falling edge raises the interrupt.
    pub fn falling(self) -> bool {
        matches!(self, Self::Falling | Self::Both)
    }
}

/// The error of an async input's waits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[non_exhaustive]
pub enum Error {
    /// The wait needs an edge the manifest's `interrupt` does not enable, such
    /// as a falling edge on an `interrupt = "rising"` pin.
    EdgeNotEnabled,
}

#[cfg(feature = "embedded-hal")]
impl embedded_hal::digital::Error for Error {
    fn kind(&self) -> embedded_hal::digital::ErrorKind {
        embedded_hal::digital::ErrorKind::Other
    }
}

/// Configuration carried by an assigned GPIO pin.
pub struct PinHw<'d, M> {
    #[doc(hidden)]
    pub polarity: Polarity,
    #[doc(hidden)]
    pub initial: Initial,
    #[doc(hidden)]
    pub config: &'d [crate::pinctrl::PinConfig],
    /// The manifest's `interrupt`; `Some` exactly in [`InterruptMode`].
    #[doc(hidden)]
    pub edge: Option<Edge>,
    #[doc(hidden)]
    pub mode: core::marker::PhantomData<M>,
}

impl<M> Copy for PinHw<'_, M> {}
impl<M> Clone for PinHw<'_, M> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<'d, M> PinHw<'d, M> {
    /// The same settings under another manifest mode.
    #[doc(hidden)]
    pub fn retype<N>(self) -> PinHw<'d, N> {
        PinHw {
            polarity: self.polarity,
            initial: self.initial,
            config: self.config,
            edge: self.edge,
            mode: core::marker::PhantomData,
        }
    }
}

/// One pin's edge wait, shared by its interrupt handler and the waiting task.
///
/// A wait completes on an edge the handler [recorded](Self::record) after the
/// wait was [armed](Self::arm), never on the state of a hardware mask, which
/// another core can change (i.MX's `gpio-vf610` zeroes every `ICR` on a port
/// when it probes). Edges before `arm` are ignored, so a wait sees only edges
/// that happen after it starts. One waiter at a time: the drivers take `&mut self`.
pub struct EdgeSlot {
    waker: embassy_sync::waitqueue::AtomicWaker,
    armed: core::sync::atomic::AtomicBool,
    fired: core::sync::atomic::AtomicBool,
}

impl Default for EdgeSlot {
    fn default() -> Self {
        Self::new()
    }
}

impl EdgeSlot {
    /// An idle slot, for a `static`.
    pub const fn new() -> Self {
        Self {
            waker: embassy_sync::waitqueue::AtomicWaker::new(),
            armed: core::sync::atomic::AtomicBool::new(false),
            fired: core::sync::atomic::AtomicBool::new(false),
        }
    }

    /// Note an edge, from the pin's interrupt handler, and wake its waiter if
    /// a wait is armed. Edges with no armed wait are dropped.
    pub fn record(&self) {
        use core::sync::atomic::Ordering::SeqCst;
        if self.armed.load(SeqCst) {
            self.fired.store(true, SeqCst);
            self.waker.wake();
        }
    }

    /// Start a wait: forget earlier edges and accept the next one.
    ///
    /// The returned guard disarms on drop, so a cancelled wait leaves nothing
    /// armed. Call this before sampling a level the wait depends on, so an edge
    /// between the sample and the wait is not lost.
    pub fn arm(&self) -> Armed<'_> {
        use core::sync::atomic::Ordering::SeqCst;
        self.fired.store(false, SeqCst);
        self.armed.store(true, SeqCst);
        Armed(self)
    }
}

/// An armed [`EdgeSlot`]; await it for the next edge. Dropping it disarms.
pub struct Armed<'a>(&'a EdgeSlot);

impl Armed<'_> {
    /// Wait for the next recorded edge. The slot stays armed, so an edge that
    /// arrives before the next call is kept for it.
    pub async fn edge(&mut self) {
        let slot = self.0;
        core::future::poll_fn(|cx| {
            slot.waker.register(cx.waker());
            if slot.take() {
                core::task::Poll::Ready(())
            } else {
                core::task::Poll::Pending
            }
        })
        .await;
    }
}

impl EdgeSlot {
    /// Consume a recorded edge. A critical section, because `AtomicBool::swap`
    /// is missing on Armv6-M and a load then a store could drop an edge the
    /// handler records between them.
    fn take(&self) -> bool {
        use core::sync::atomic::Ordering::SeqCst;
        critical_section::with(|_| {
            let fired = self.fired.load(SeqCst);
            self.fired.store(false, SeqCst);
            fired
        })
    }
}

impl Drop for Armed<'_> {
    fn drop(&mut self) {
        use core::sync::atomic::Ordering::SeqCst;
        self.0.armed.store(false, SeqCst);
        self.0.fired.store(false, SeqCst);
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

        impl<'d> Input<'d, $crate::mode::Async> {
            /// Arm the manifest's edge interrupt and build an async input.
            ///
            /// Only a pin whose manifest entry sets `interrupt` is assigned in
            /// [`InterruptMode`], and `_irq` must route the pad's line to its
            /// handler; the generated `Irqs` does both. The edges are fixed here
            /// for the driver's life.
            pub fn new<P: EdgePin>(
                pin: impl $crate::IntoAssigned<
                    Assigned = Assigned<'d, $crate::gpio::InterruptMode<P>>,
                >,
                _irq: impl $crate::interrupt::typelevel::Binding<P::Interrupt, P::Handler>,
            ) -> Self {
                let pin = pin.into_assigned();
                // SAFETY: `retype` changes only the mode marker; every setting,
                // the edge included, is the assignment's own.
                let pin = unsafe { pin.map_hardware($crate::gpio::PinHw::retype::<InputMode>) };
                let edge = pin.hardware().edge.unwrap_or($crate::gpio::Edge::Both);
                pin.peripheral().set_output(false);
                pin.peripheral().enable_edge(edge);
                // SAFETY: `_irq` proves the line's vector calls `P::Handler`,
                // which clears every flag `enable_edge` can raise on it.
                unsafe { $chip::interrupt::enable_line(<P as EdgePin>::LINE) };
                Self(pin, PhantomData)
            }

            fn edge(&self) -> $crate::gpio::Edge {
                self.0.hardware().edge.unwrap_or($crate::gpio::Edge::Both)
            }

            /// Wait for the next edge the manifest's `interrupt` enables.
            pub async fn wait(&mut self) {
                self.0.peripheral().edge_slot().arm().edge().await;
            }

            /// Wait for a rising edge. Needs `interrupt = "rising"` or `"both"`.
            pub async fn wait_for_rising_edge(&mut self) -> Result<(), $crate::gpio::Error> {
                self.wait_for_edge(true).await
            }

            /// Wait for a falling edge. Needs `interrupt = "falling"` or `"both"`.
            pub async fn wait_for_falling_edge(&mut self) -> Result<(), $crate::gpio::Error> {
                self.wait_for_edge(false).await
            }

            /// Wait for any edge the manifest enables.
            pub async fn wait_for_any_edge(&mut self) -> Result<(), $crate::gpio::Error> {
                self.wait().await;
                Ok(())
            }

            /// Wait until the pad is physically high. Needs a rising edge.
            pub async fn wait_for_high(&mut self) -> Result<(), $crate::gpio::Error> {
                self.wait_for_level(true).await
            }

            /// Wait until the pad is physically low. Needs a falling edge.
            pub async fn wait_for_low(&mut self) -> Result<(), $crate::gpio::Error> {
                self.wait_for_level(false).await
            }

            /// Wait until the pin reads active under its manifest polarity.
            pub async fn wait_for_active(&mut self) -> Result<(), $crate::gpio::Error> {
                self.wait_for_level(self.0.hardware().polarity.apply(true)).await
            }

            /// Wait until the pin reads inactive under its manifest polarity.
            pub async fn wait_for_inactive(&mut self) -> Result<(), $crate::gpio::Error> {
                self.wait_for_level(self.0.hardware().polarity.apply(false)).await
            }

            async fn wait_for_edge(&mut self, rising: bool) -> Result<(), $crate::gpio::Error> {
                let edge = self.edge();
                if !(if rising { edge.rising() } else { edge.falling() }) {
                    return Err($crate::gpio::Error::EdgeNotEnabled);
                }
                let mut armed = self.0.peripheral().edge_slot().arm();
                loop {
                    armed.edge().await;
                    // A single-edge pin raises nothing else. On `Both` the level
                    // after the edge tells which it was; a pulse shorter than the
                    // handler's latency reads as the edge that ended it.
                    if edge != $crate::gpio::Edge::Both || self.0.peripheral().is_high() == rising {
                        return Ok(());
                    }
                }
            }

            async fn wait_for_level(&mut self, high: bool) -> Result<(), $crate::gpio::Error> {
                let edge = self.edge();
                if !(if high { edge.rising() } else { edge.falling() }) {
                    return Err($crate::gpio::Error::EdgeNotEnabled);
                }
                // Arm before sampling, so an edge between the two is kept.
                let mut armed = self.0.peripheral().edge_slot().arm();
                while self.0.peripheral().is_high() != high {
                    armed.edge().await;
                }
                Ok(())
            }
        }

        impl<M: $crate::mode::Mode> Drop for Input<'_, M> {
            fn drop(&mut self) {
                // Only an async input armed its edge.
                if self.0.hardware().edge.is_some() {
                    self.0.peripheral().disable_edge();
                }
            }
        }

        $crate::__gpio_modes!(@output Output);
        $crate::__gpio_modes!(@output Flex);
        $crate::__gpio_modes!(@input Flex<'_>);
        $crate::__gpio_modes!(@input Input<'_, $crate::mode::Blocking>);
        $crate::__gpio_modes!(@input Input<'_, $crate::mode::Async>);

        impl embedded_hal::digital::ErrorType for Input<'_, $crate::mode::Blocking> {
            type Error = core::convert::Infallible;
        }

        impl embedded_hal::digital::ErrorType for Input<'_, $crate::mode::Async> {
            type Error = $crate::gpio::Error;
        }

        impl embedded_hal_async::digital::Wait for Input<'_, $crate::mode::Async> {
            async fn wait_for_high(&mut self) -> Result<(), Self::Error> {
                Input::wait_for_high(self).await
            }

            async fn wait_for_low(&mut self) -> Result<(), Self::Error> {
                Input::wait_for_low(self).await
            }

            async fn wait_for_rising_edge(&mut self) -> Result<(), Self::Error> {
                Input::wait_for_rising_edge(self).await
            }

            async fn wait_for_falling_edge(&mut self) -> Result<(), Self::Error> {
                Input::wait_for_falling_edge(self).await
            }

            async fn wait_for_any_edge(&mut self) -> Result<(), Self::Error> {
                Input::wait_for_any_edge(self).await
            }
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

#[cfg(test)]
mod tests {
    use core::future::Future;
    use core::pin::pin;
    use core::task::{Context, Poll, Waker};

    use super::EdgeSlot;

    fn poll(fut: core::pin::Pin<&mut impl Future<Output = ()>>) -> Poll<()> {
        fut.poll(&mut Context::from_waker(Waker::noop()))
    }

    #[test]
    fn an_edge_before_arming_is_ignored() {
        let slot = EdgeSlot::new();
        slot.record();
        let mut armed = slot.arm();
        assert!(poll(pin!(armed.edge())).is_pending());
    }

    #[test]
    fn an_edge_after_arming_completes_the_wait_once() {
        let slot = EdgeSlot::new();
        let mut armed = slot.arm();
        {
            let mut wait = pin!(armed.edge());
            assert!(poll(wait.as_mut()).is_pending());
            slot.record();
            assert!(poll(wait.as_mut()).is_ready());
        }
        assert!(poll(pin!(armed.edge())).is_pending());
    }

    #[test]
    fn an_edge_between_waits_is_kept_while_armed() {
        let slot = EdgeSlot::new();
        let mut armed = slot.arm();
        slot.record();
        assert!(poll(pin!(armed.edge())).is_ready());
    }

    #[test]
    fn dropping_the_guard_disarms() {
        let slot = EdgeSlot::new();
        drop(slot.arm());
        slot.record();
        let mut armed = slot.arm();
        assert!(poll(pin!(armed.edge())).is_pending());
    }
}
