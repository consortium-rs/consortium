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

//! Quadrature encoder mode using TPM channels 0 and 1.

use super::{InputFilter, Timer};

/// Hardware quadrature decoder with a wrapping position counter.
///
/// Route phases A and B to the timer's channel 0 and channel 1 pins.
pub struct Qei<'d, T> {
    timer: Timer<'d, T>,
    max_count: u32,
    offset: u32,
}

impl<'d, T> Qei<'d, T> {
    /// Count on both phases, wrapping across `0..=max_count`.
    pub fn new(mut timer: Timer<'d, T>, max_count: u32, filter: InputFilter) -> Self {
        assert!(max_count > 0, "TPM needs a nonzero quadrature modulo");
        timer.stop();
        let regs = timer.regs();
        regs.SC().write_value(Default::default());
        regs.CONF().write_value(Default::default());
        regs.QDCTRL().write_value(Default::default());
        for channel in 0..2 {
            regs.CONTROLS_CnSC(channel).write_value(Default::default());
        }
        regs.POL().modify(|w| w.0 &= !0b11);
        regs.FILTER().modify(|w| {
            w.set_CH0FVAL(filter.bits());
            w.set_CH1FVAL(filter.bits());
        });
        regs.MOD().write(|w| w.set_MOD(max_count));
        regs.CNT().write(|w| w.set_COUNT(0));
        regs.QDCTRL().write(|w| w.set_QUADEN(true));
        // The phases drive the counter, but `CMOD = 0` disables it altogether.
        // Quadrature mode takes precedence over the clock mode selected here.
        regs.SC().write(|w| w.set_CMOD(1));
        Self {
            timer,
            max_count,
            offset: 0,
        }
    }

    /// Read the current logical position.
    pub fn count(&self) -> u32 {
        let raw = self.timer.regs().CNT().read().COUNT();
        let modulus = u64::from(self.max_count) + 1;
        ((u64::from(raw) + u64::from(self.offset)) % modulus) as u32
    }

    /// Set the current position by changing the logical origin.
    pub fn set_count(&mut self, count: u32) {
        assert!(count <= self.max_count);
        let raw = self.timer.regs().CNT().read().COUNT();
        let modulus = u64::from(self.max_count) + 1;
        self.offset = ((modulus + u64::from(count) - u64::from(raw)) % modulus) as u32;
    }

    /// Whether the last quadrature count was down.
    pub fn direction_down(&self) -> bool {
        !self.timer.regs().QDCTRL().read().QUADIR()
    }

    /// Disable quadrature mode and return the timer.
    pub fn free(mut self) -> Timer<'d, T> {
        // Stop first, or the counter would run from its clock without the phases.
        self.timer.stop();
        self.timer.regs().QDCTRL().write_value(Default::default());
        self.timer
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{pac::peripherals::tpm::TPM, peripherals::TPM1};

    #[test]
    fn programs_quadrature_and_wraps_the_logical_origin() {
        let mut registers = [0u32; 32];
        // SAFETY: the buffer covers all registers used by Qei.
        let regs = unsafe { TPM::from_ptr(registers.as_mut_ptr().cast()) };
        let timer = Timer::<TPM1>::over(regs, 24_000_000);
        let mut qei = Qei::new(timer, 255, InputFilter::new(3));
        assert!(regs.QDCTRL().read().QUADEN());
        assert_eq!(regs.SC().read().CMOD(), 1);
        assert_eq!(regs.FILTER().read().CH0FVAL(), 3);
        assert_eq!(regs.FILTER().read().CH1FVAL(), 3);
        assert_eq!(regs.MOD().read().MOD(), 255);
        regs.CNT().write(|w| w.set_COUNT(12));
        qei.set_count(254);
        assert_eq!(qei.count(), 254);
        regs.CNT().write(|w| w.set_COUNT(14));
        assert_eq!(qei.count(), 0);
        assert!(qei.direction_down());
        drop(qei.free());
        assert!(!regs.QDCTRL().read().QUADEN());
        assert_eq!(regs.SC().read().CMOD(), 0);
    }
}
