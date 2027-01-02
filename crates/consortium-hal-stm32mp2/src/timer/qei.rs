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

//! Quadrature-encoder interface mode.

use super::low_level::{
    CaptureEdge, CapturePrescaler, InputCaptureSelection, InputFilter, SlaveMode, TriggerSource,
};
use super::{Channel, Timer};

/// Hardware quadrature-encoder interface using channels 1 and 2.
pub struct Qei<'d, T> {
    timer: Timer<'d, T>,
}

impl<'d, T> Qei<'d, T> {
    pub fn new(mut timer: Timer<'d, T>, max_count: u32, filter: InputFilter) -> Self {
        timer.stop();
        timer.set_auto_reload(max_count);
        for channel in [Channel::Ch1, Channel::Ch2] {
            timer.configure_input(
                channel,
                InputCaptureSelection::Direct,
                CaptureEdge::Rising,
                CapturePrescaler::Div1,
                filter,
            );
            timer.set_channel_enabled(channel, true);
        }
        timer.set_slave_mode(SlaveMode::Encoder3, TriggerSource::Internal0);
        timer.generate_update();
        timer.start();
        Self { timer }
    }

    pub fn count(&self) -> u32 {
        self.timer.counter()
    }

    pub fn set_count(&mut self, count: u32) {
        self.timer.set_counter(count);
    }

    /// `true` while the timer is counting down.
    pub fn direction_down(&self) -> bool {
        self.timer.regs().CR1().read().DIR()
    }

    pub fn free(self) -> Timer<'d, T> {
        self.timer
    }
}
