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

//! PWM-input measurement mode.

use super::capture_interrupt::{self, CaptureIrq};
use super::input_capture::{Capture, try_capture};
use super::low_level::{
    CaptureEdge, CapturePrescaler, InputCaptureSelection, InputFilter, SlaveMode, TriggerSource,
};
use super::{CaptureInstance, CaptureInterruptHandler, Channel, Timer};
use crate::hal::interrupt::typelevel::Binding;
use crate::mode::{Async, Blocking, Mode};

/// One PWM period/high-time measurement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct PwmMeasurement {
    pub period_ticks: u32,
    pub high_ticks: u32,
}

impl PwmMeasurement {
    /// Duty cycle scaled to 0..=65535.
    pub fn duty_u16(self) -> u16 {
        if self.period_ticks == 0 {
            0
        } else {
            ((self.high_ticks as u64 * u16::MAX as u64) / self.period_ticks as u64)
                .min(u16::MAX as u64) as u16
        }
    }
}

/// PWM period and high-time capture using channels 1 and 2.
pub struct PwmInput<'d, T, M: Mode> {
    // Drop the IRQ first while the timer clock is still claimed.
    irq: Option<CaptureIrq>,
    timer: Timer<'d, T>,
    mode: core::marker::PhantomData<M>,
}

impl<'d, T> PwmInput<'d, T, Blocking> {
    pub fn new_blocking(
        timer: Timer<'d, T>,
        prescaler: u16,
        max_period: u32,
        filter: InputFilter,
    ) -> Self {
        Self::configure(timer, prescaler, max_period, filter)
    }
}

impl<'d, T, M: Mode> PwmInput<'d, T, M> {
    fn configure(
        mut timer: Timer<'d, T>,
        prescaler: u16,
        max_period: u32,
        filter: InputFilter,
    ) -> Self {
        timer.stop();
        timer.set_prescaler(prescaler);
        timer.set_auto_reload(max_period);
        timer.configure_input(
            Channel::Ch1,
            InputCaptureSelection::Direct,
            CaptureEdge::Rising,
            CapturePrescaler::Div1,
            filter,
        );
        timer.configure_input(
            Channel::Ch2,
            InputCaptureSelection::Indirect,
            CaptureEdge::Falling,
            CapturePrescaler::Div1,
            filter,
        );
        timer.set_channel_enabled(Channel::Ch1, true);
        timer.set_channel_enabled(Channel::Ch2, true);
        timer.set_slave_mode(SlaveMode::Reset, TriggerSource::Ti1Filtered);
        timer.generate_update();
        timer.clear_capture_flag(Channel::Ch1);
        timer.start();
        Self {
            irq: None,
            timer,
            mode: core::marker::PhantomData,
        }
    }

    pub fn try_measure(&mut self) -> Option<PwmMeasurement> {
        try_measure(&mut self.timer)
    }

    pub fn free(self) -> Timer<'d, T> {
        self.timer
    }
}

fn try_measure<T>(timer: &mut Timer<'_, T>) -> Option<PwmMeasurement> {
    let period = try_capture(timer, Channel::Ch1)?;
    Some(PwmMeasurement {
        period_ticks: period.value,
        high_ticks: timer.compare(Channel::Ch2),
    })
}

impl<'d, T: CaptureInstance> PwmInput<'d, T, Async> {
    /// Configure PWM input with the timer's capture interrupt binding.
    pub fn new(
        timer: Timer<'d, T>,
        irqs: impl Binding<T::CaptureInterrupt, CaptureInterruptHandler<T>>,
        prescaler: u16,
        max_period: u32,
        filter: InputFilter,
    ) -> Self {
        assert!(
            T::CAPTURE_CHANNELS >= 2,
            "PWM input needs two capture channels"
        );
        let mut capture = Self::configure(timer, prescaler, max_period, filter);
        capture.irq = Some(CaptureIrq::new(&capture.timer, irqs));
        capture
    }

    /// Return the next rising edge's period capture.
    pub async fn wait_for_rising_edge(&mut self) -> Capture {
        self.wait_for_edge(Channel::Ch1).await
    }

    /// Return the next falling edge's high-time capture.
    pub async fn wait_for_falling_edge(&mut self) -> Capture {
        self.wait_for_edge(Channel::Ch2).await
    }

    /// Return a pending edge with its polarity. If both edges are already
    /// pending, the rising edge is returned first.
    pub async fn wait_for_any_edge(&mut self) -> (CaptureEdge, Capture) {
        capture_interrupt::wait(
            self.irq.as_ref().unwrap(),
            &mut self.timer,
            &[Channel::Ch1, Channel::Ch2],
            |timer| {
                try_capture(timer, Channel::Ch1)
                    .map(|capture| (CaptureEdge::Rising, capture))
                    .or_else(|| {
                        try_capture(timer, Channel::Ch2)
                            .map(|capture| (CaptureEdge::Falling, capture))
                    })
            },
        )
        .await
    }

    /// Wait for a rising edge and read the period and high time. Use after the
    /// input has completed a full cycle, as with [Self::try_measure].
    pub async fn wait_for_measurement(&mut self) -> PwmMeasurement {
        capture_interrupt::wait(
            self.irq.as_ref().unwrap(),
            &mut self.timer,
            &[Channel::Ch1],
            try_measure,
        )
        .await
    }

    async fn wait_for_edge(&mut self, channel: Channel) -> Capture {
        capture_interrupt::wait(
            self.irq.as_ref().unwrap(),
            &mut self.timer,
            &[channel],
            |timer| try_capture(timer, channel),
        )
        .await
    }
}
