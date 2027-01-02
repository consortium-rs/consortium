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

//! PWM output mode for an i.MX 9 [`Timer`].
//!
//! This follows the shape of the STM32MP2 PWM driver: the caller supplies the
//! timer and desired output frequency. IOMUX routing remains the caller's
//! responsibility.

use core::convert::Infallible;

use super::{Channel, Polarity, Timer};

const MAX_MOD: u32 = u16::MAX as u32 - 1;

/// Select the smallest power-of-two prescaler that keeps the modulo value in
/// the 16-bit duty-cycle range.
const fn compute_prescale_mod(clock_hz: u32, freq_hz: u32) -> (u8, u16) {
    assert!(freq_hz > 0, "PWM frequency must be non-zero");
    let ticks = clock_hz / freq_hz;
    assert!(ticks > 0, "PWM frequency exceeds the TPM clock");

    let mut ps = 0u8;
    while ps < 7 && ticks.div_ceil(1u32 << ps) > MAX_MOD + 1 {
        ps += 1;
    }
    let period = ticks / (1u32 << ps);
    assert!(
        period > 0 && period <= MAX_MOD + 1,
        "PWM frequency is below the TPM range"
    );
    (ps, (period - 1) as u16)
}

/// PWM driver over one TPM instance, `T`, and its four channels.
///
/// Dropping this driver stops the timer counter.
pub struct Pwm<'d, T> {
    pub(crate) timer: Timer<'d, T>,
    modulo: u16,
}

impl<'d, T> Pwm<'d, T> {
    /// Configure a timer in edge-aligned PWM mode.
    ///
    /// All channels begin disabled with 0% duty.
    pub fn new(timer: Timer<'d, T>, freq_hz: u32) -> Self {
        let tpm = timer.regs();
        tpm.SC().modify(|w| w.set_CMOD(0));
        tpm.CNT().write(|w| w.set_COUNT(0));

        for channel in 0..4 {
            tpm.CONTROLS_CnSC(channel).write_value(Default::default());
            tpm.CONTROLS_CnV(channel).write(|w| w.set_VAL(0));
        }

        let mut pwm = Self { timer, modulo: 0 };
        pwm.set_frequency(freq_hz);
        pwm.timer.regs().SC().modify(|w| w.set_CMOD(1));
        pwm
    }

    /// Change the output frequency while preserving channel duty ratios.
    pub fn set_frequency(&mut self, freq_hz: u32) {
        let (prescale, modulo) = compute_prescale_mod(self.timer.clock_hz(), freq_hz);
        let old_modulo = self.modulo;
        let tpm = self.timer.regs();

        tpm.SC().modify(|w| w.set_CMOD(0));
        tpm.SC().modify(|w| w.set_PS(prescale));
        tpm.MOD().write(|w| w.set_MOD(modulo as u32));

        if old_modulo != 0 {
            for channel in 0..4 {
                let old = tpm.CONTROLS_CnV(channel).read().VAL();
                let scaled = old as u64 * (modulo as u64 + 1) / (old_modulo as u64 + 1);
                tpm.CONTROLS_CnV(channel)
                    .write(|w| w.set_VAL(scaled as u32));
            }
        }

        self.modulo = modulo;
        tpm.CNT().write(|w| w.set_COUNT(0));
        tpm.SC().modify(|w| w.set_CMOD(1));
    }

    /// The duty value corresponding to 100%.
    pub fn max_duty_cycle(&self) -> u16 {
        self.modulo + 1
    }

    /// Borrow one output channel.
    pub fn channel(&mut self, channel: Channel) -> PwmChannel<'_, 'd, T> {
        PwmChannel { pwm: self, channel }
    }
}

/// A borrowed TPM PWM channel.
pub struct PwmChannel<'a, 'd, T> {
    pwm: &'a mut Pwm<'d, T>,
    channel: Channel,
}

impl<T> PwmChannel<'_, '_, T> {
    /// Enable edge-aligned high-true pulses on this channel.
    pub fn enable(&mut self) {
        self.pwm
            .timer
            .regs()
            .CONTROLS_CnSC(self.channel.index())
            .modify(|w| {
                w.set_MSA(false);
                w.set_MSB(true);
                w.set_ELSA(false);
                w.set_ELSB(true);
            });
    }

    /// Disable this channel's output.
    pub fn disable(&mut self) {
        self.pwm
            .timer
            .regs()
            .CONTROLS_CnSC(self.channel.index())
            .modify(|w| {
                w.set_ELSA(false);
                w.set_ELSB(false);
            });
    }

    /// Set channel polarity using TPM's output-polarity register.
    pub fn set_polarity(&mut self, polarity: Polarity) {
        let mask = 1u32 << self.channel.index();
        let active_low = matches!(polarity, Polarity::ActiveLow);
        self.pwm.timer.regs().POL().modify(|w| {
            if active_low {
                w.0 |= mask;
            } else {
                w.0 &= !mask;
            }
        });
    }

    /// The duty value corresponding to 100%.
    pub fn max_duty_cycle(&self) -> u16 {
        self.pwm.max_duty_cycle()
    }

    /// Set a raw duty-cycle value, clamped to 100%.
    pub fn set_duty_cycle(&mut self, duty: u16) {
        let duty = duty.min(self.pwm.max_duty_cycle());
        self.pwm
            .timer
            .regs()
            .CONTROLS_CnV(self.channel.index())
            .write(|w| w.set_VAL(duty as u32));
    }
}

impl<T> embedded_hal::pwm::ErrorType for PwmChannel<'_, '_, T> {
    type Error = Infallible;
}

impl<T> embedded_hal::pwm::SetDutyCycle for PwmChannel<'_, '_, T> {
    fn max_duty_cycle(&self) -> u16 {
        PwmChannel::max_duty_cycle(self)
    }

    fn set_duty_cycle(&mut self, duty: u16) -> Result<(), Self::Error> {
        PwmChannel::set_duty_cycle(self, duty);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::compute_prescale_mod;

    #[test]
    fn dropping_pwm_stops_the_counter() {
        use crate::pac::peripherals::tpm::TPM;
        use crate::peripherals::TPM1;
        use crate::timer::Timer;

        let mut registers = [0u32; 256];
        // SAFETY: the array covers the registers used by PWM and outlives the driver.
        let regs = unsafe { TPM::from_ptr(registers.as_mut_ptr().cast()) };
        let pwm = Timer::<TPM1>::over(regs, 24_000_000).into_pwm(1_000);
        assert!(regs.SC().read().CMOD() != 0);
        drop(pwm);
        assert_eq!(regs.SC().read().CMOD(), 0);
    }

    #[test]
    fn selects_smallest_prescaler() {
        assert_eq!(compute_prescale_mod(24_000_000, 20_000), (0, 1199));
        let (ps, modulo) = compute_prescale_mod(24_000_000, 100);
        assert_eq!(ps, 2);
        assert_eq!(modulo, 59_999);
    }

    #[test]
    #[should_panic]
    fn rejects_unachievable_low_frequency() {
        compute_prescale_mod(24_000_000, 1);
    }
}
