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

//! TPM one-shot output.

use super::{CaptureEdge, Channel, InputFilter, Timer};

/// Active-high pulse driven by a TPM compare and stopped on overflow.
pub struct OnePulse<'d, T> {
    timer: Timer<'d, T>,
    output: Channel,
    trigger_input: Option<Channel>,
}

impl<'d, T> OnePulse<'d, T> {
    /// Configure a pulse that starts after `delay` ticks and lasts `pulse`
    /// ticks. Both must be nonzero. The prescaler is the TPM's log2 divider
    /// in the range 0 through 7.
    pub fn new(
        mut timer: Timer<'d, T>,
        prescaler: u16,
        channel: Channel,
        delay: u32,
        pulse: u32,
    ) -> Self {
        assert!(prescaler < 8, "TPM prescaler must fit three bits");
        assert!(
            delay > 0 && pulse > 0,
            "TPM pulse and delay must be nonzero"
        );
        // MOD=0 means free running on this block.
        let modulo = consortium_core::log::unwrap!(
            delay.checked_add(pulse - 1),
            "one-pulse period overflow"
        );

        timer.stop();
        let regs = timer.regs();
        regs.QDCTRL().write_value(Default::default());
        regs.SC().write(|w| w.set_PS(prescaler as u8));
        regs.CONF().write(|w| w.set_CSOO(true));
        regs.COMBINE().write_value(Default::default());
        for index in 0..4 {
            regs.CONTROLS_CnSC(index).write_value(Default::default());
        }
        regs.POL().modify(|w| w.0 &= !(1 << channel.index()));
        regs.MOD().write(|w| w.set_MOD(modulo));
        regs.CNT().write(|w| w.set_COUNT(0));
        regs.CONTROLS_CnV(channel.index())
            .write(|w| w.set_VAL(delay));
        // Low-true PWM drives low at reload and high after the compare.
        regs.CONTROLS_CnSC(channel.index()).write(|w| {
            w.set_MSB(true);
            w.set_ELSA(true);
        });

        let mut pulse = Self {
            timer,
            output: channel,
            trigger_input: None,
        };
        pulse.clear_complete();
        pulse
    }

    /// Arm a pin-triggered shot on channel 0 or 1. The trigger pin must be
    /// separate from the output pin. A new trigger reloads the counter.
    pub fn set_trigger(&mut self, channel: Channel, edge: CaptureEdge, filter: InputFilter) {
        assert!(
            channel.index() < 2 && channel != self.output,
            "invalid TPM trigger channel"
        );
        self.timer.stop();
        self.clear_complete();
        let regs = self.timer.regs();
        if let Some(previous) = self.trigger_input.replace(channel) {
            regs.CONTROLS_CnSC(previous.index())
                .write_value(Default::default());
        }
        regs.FILTER().modify(|w| match channel {
            Channel::Ch0 => w.set_CH0FVAL(filter.bits()),
            Channel::Ch1 => w.set_CH1FVAL(filter.bits()),
            _ => unreachable!(),
        });
        regs.CONTROLS_CnSC(channel.index()).write(|w| {
            w.set_ELSA(edge != CaptureEdge::Falling);
            w.set_ELSB(edge != CaptureEdge::Rising);
            w.set_CHF(true);
        });
        regs.CONF().modify(|w| {
            w.set_CSOT(true);
            w.set_CROT(true);
            w.set_TRGSRC(true);
            w.set_TRGSEL((channel.index() + 1) as u8);
        });
        regs.CNT().write(|w| w.set_COUNT(0));
        regs.SC().modify(|w| {
            w.set_CMOD(1);
            w.set_TOF(false);
        });
    }

    /// Start or restart the pulse in software and disarm any pin trigger.
    pub fn trigger(&mut self) {
        self.timer.stop();
        let regs = self.timer.regs();
        if let Some(channel) = self.trigger_input.take() {
            regs.CONTROLS_CnSC(channel.index())
                .write_value(Default::default());
        }
        regs.CONF().write(|w| w.set_CSOO(true));
        regs.CNT().write(|w| w.set_COUNT(0));
        self.clear_complete();
        regs.SC().modify(|w| {
            w.set_CMOD(1);
            w.set_TOF(false);
        });
    }

    /// Whether the timer has reached the overflow terminating the shot.
    pub fn is_complete(&self) -> bool {
        self.timer.regs().SC().read().TOF()
    }

    /// Acknowledge the shot's overflow flag.
    pub fn clear_complete(&mut self) {
        self.timer.regs().SC().modify(|w| w.set_TOF(true));
    }

    /// Stop the one-shot and return the timer.
    pub fn free(mut self) -> Timer<'d, T> {
        self.timer.stop();
        let regs = self.timer.regs();
        regs.CONF().write_value(Default::default());
        regs.CONTROLS_CnSC(self.output.index())
            .write_value(Default::default());
        if let Some(channel) = self.trigger_input {
            regs.CONTROLS_CnSC(channel.index())
                .write_value(Default::default());
        }
        self.timer
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{pac::peripherals::tpm::TPM, peripherals::TPM1};

    #[test]
    fn programs_compare_overflow_and_pin_trigger() {
        let mut registers = [0u32; 32];
        // SAFETY: the buffer covers all registers used by OnePulse.
        let regs = unsafe { TPM::from_ptr(registers.as_mut_ptr().cast()) };
        let timer = Timer::<TPM1>::over(regs, 24_000_000);
        let mut pulse = OnePulse::new(timer, 3, Channel::Ch2, 40, 20);
        assert_eq!(regs.MOD().read().MOD(), 59);
        assert_eq!(regs.CONTROLS_CnV(2).read().VAL(), 40);
        assert!(regs.CONTROLS_CnSC(2).read().ELSA());
        assert_eq!(regs.SC().read().PS(), 3);
        assert!(regs.CONF().read().CSOO());
        pulse.set_trigger(Channel::Ch1, CaptureEdge::Falling, InputFilter::NONE);
        assert_eq!(regs.CONF().read().TRGSEL(), 2);
        assert!(regs.CONF().read().CSOT());
        assert!(regs.CONTROLS_CnSC(1).read().ELSB());
        pulse.trigger();
        assert!(!regs.CONF().read().CSOT());
        assert_eq!(regs.SC().read().CMOD(), 1);
        drop(pulse.free());
        assert_eq!(regs.SC().read().CMOD(), 0);
        assert!(!regs.CONF().read().CSOO());
    }
}
