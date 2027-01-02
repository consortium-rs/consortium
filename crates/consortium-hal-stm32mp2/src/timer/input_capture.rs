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

//! Input-capture timer mode.

use super::capture_interrupt::{self, CaptureIrq};
use super::low_level::{CaptureEdge, CapturePrescaler, InputCaptureSelection, InputFilter};
use super::{CaptureInstance, CaptureInterruptHandler, Channel, Timer};
use crate::hal::interrupt::typelevel::Binding;
use crate::mode::{Async, Blocking, Mode};

/// One captured counter value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Capture {
    pub value: u32,
    /// A newer edge arrived before the preceding value was consumed.
    pub overcaptured: bool,
}

/// Multi-channel input-capture driver.
pub struct InputCapture<'d, T, M: Mode> {
    // Drop the IRQ first while the timer clock is still claimed.
    irq: Option<CaptureIrq>,
    timer: Timer<'d, T>,
    mode: core::marker::PhantomData<M>,
}

impl<'d, T> InputCapture<'d, T, Blocking> {
    pub fn new_blocking(timer: Timer<'d, T>, prescaler: u16, max_period: u32) -> Self {
        Self::configure(timer, prescaler, max_period)
    }
}

impl<'d, T, M: Mode> InputCapture<'d, T, M> {
    fn configure(mut timer: Timer<'d, T>, prescaler: u16, max_period: u32) -> Self {
        timer.stop();
        timer.set_prescaler(prescaler);
        timer.set_auto_reload(max_period);
        timer.generate_update();
        Self {
            irq: None,
            timer,
            mode: core::marker::PhantomData,
        }
    }

    pub fn configure_channel(
        &mut self,
        channel: Channel,
        selection: InputCaptureSelection,
        edge: CaptureEdge,
        prescaler: CapturePrescaler,
        filter: InputFilter,
    ) {
        self.timer
            .configure_input(channel, selection, edge, prescaler, filter);
        self.timer.clear_capture_flag(channel);
        self.timer.clear_overcapture_flag(channel);
        self.timer.set_channel_enabled(channel, true);
    }

    /// Return a pending capture, or `None` if no edge has arrived.
    pub fn try_capture(&mut self, channel: Channel) -> Option<Capture> {
        try_capture(&mut self.timer, channel)
    }

    pub fn start(&mut self) {
        self.timer.start();
    }

    pub fn stop(&mut self) {
        self.timer.stop();
    }

    pub fn free(self) -> Timer<'d, T> {
        self.timer
    }

    pub(crate) fn timer_mut(&mut self) -> &mut Timer<'d, T> {
        &mut self.timer
    }

    pub(crate) fn into_timer(self) -> Timer<'d, T> {
        self.timer
    }
}

impl<'d, T: CaptureInstance> InputCapture<'d, T, Async> {
    /// Configure a capture timer with its typed capture interrupt binding.
    ///
    /// On TIM1, a binding for the update vector cannot stand in for TIM1_CC.
    ///
    /// ```compile_fail
    /// use consortium_hal_stm32mp2::{interrupt::typelevel::{Binding, TIM1_UP}, peripherals::TIM1};
    /// use consortium_hal_stm32mp2::timer::{CaptureInterruptHandler, InputCapture, Timer};
    ///
    /// fn wrong_line(timer: Timer<'_, TIM1>, irqs: impl Binding<TIM1_UP, CaptureInterruptHandler<TIM1>>) {
    ///     InputCapture::new(timer, irqs, 0, 0xffff);
    /// }
    /// ```
    pub fn new(
        timer: Timer<'d, T>,
        irqs: impl Binding<T::CaptureInterrupt, CaptureInterruptHandler<T>>,
        prescaler: u16,
        max_period: u32,
    ) -> Self {
        let mut capture = Self::configure(timer, prescaler, max_period);
        capture.irq = Some(CaptureIrq::new(&capture.timer, irqs));
        capture
    }

    /// Wait for a fresh rising edge on an already configured capture channel.
    pub async fn wait_for_rising_edge(&mut self, channel: Channel) -> Capture {
        self.wait_for_edge(channel, CaptureEdge::Rising).await
    }

    /// Wait for a fresh falling edge on an already configured capture channel.
    pub async fn wait_for_falling_edge(&mut self, channel: Channel) -> Capture {
        self.wait_for_edge(channel, CaptureEdge::Falling).await
    }

    /// Wait for a fresh edge of either polarity on a configured capture channel.
    pub async fn wait_for_any_edge(&mut self, channel: Channel) -> Capture {
        self.wait_for_edge(channel, CaptureEdge::Both).await
    }

    async fn wait_for_edge(&mut self, channel: Channel, edge: CaptureEdge) -> Capture {
        assert!(
            channel.index() < T::CAPTURE_CHANNELS,
            "timer lacks this capture channel"
        );
        self.timer.set_capture_edge(channel, edge);
        self.timer.clear_capture_flag(channel);
        self.timer.clear_overcapture_flag(channel);
        self.timer.set_channel_enabled(channel, true);
        capture_interrupt::wait(
            self.irq.as_ref().unwrap(),
            &mut self.timer,
            &[channel],
            |timer| try_capture(timer, channel),
        )
        .await
    }
}

pub(super) fn try_capture<T>(timer: &mut Timer<'_, T>, channel: Channel) -> Option<Capture> {
    if !timer.capture_flag(channel) {
        return None;
    }
    // Reading CCR in input mode acknowledges CCIF. Avoid a second write to
    // CCIF, which could acknowledge an edge arriving after the CCR read.
    let value = timer.compare(channel);
    let overcaptured = timer.overcapture_flag(channel);
    if overcaptured {
        timer.clear_overcapture_flag(channel);
    }
    Some(Capture {
        value,
        overcaptured,
    })
}
