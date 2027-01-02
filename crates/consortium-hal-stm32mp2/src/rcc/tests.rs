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

use super::*;
use crate::peripherals::{
    ADC1, ADC2, FDCAN1, FDCAN2, GPIOA, HPDMA1_Channel0, HPDMA1_Channel1, I2C1, LPTIM5, TIM2,
};

const DK_INPUTS: Inputs = Inputs {
    hse: 40_000_000,
    ..Inputs::DEFAULT
};

struct Image([u32; 0x1440 / 4]);

impl Image {
    fn new() -> Self {
        Self([0; 0x1440 / 4])
    }

    fn set(&mut self, offset: usize, value: u32) {
        self.0[offset / 4] = value;
    }

    fn clocks(&self) -> Clocks {
        // SAFETY: The aligned image covers every register used in these tests.
        unsafe { Clocks::from_ptr(self.0.as_ptr(), DK_INPUTS) }
    }

    fn flexgen(&mut self, channel: usize, source: u32, pre: u32, final_div: u32) {
        self.set(0x1018 + channel * 4, (1 << 6) | source);
        self.set(0x1118 + channel * 4, pre);
        self.set(0x1224 + channel * 4, (1 << 6) | final_div);
    }
}

#[test]
#[cfg(not(feature = "stm32mp21x"))]
fn dk_optee_clock_tree() {
    // st,pll-4/5/7 and st,flexgen in the DK's OP-TEE -mx-rcc.dtsi.
    let mut image = Image::new();
    image.set(0x04a4, (1 << 8) | 1); // HSE and HSI ready.
    image.set(0x0440, 1 << 2); // LSE ready.
    image.set(0x1000, (1 << 12) | (1 << 4) | 1); // PLL4, PLL5 and PLL7 use HSE.
    image.set(0x1360, 1 << 24);
    image.set(0x1364, (30 << 16) | 1);
    image.set(0x136c, 1 << 9);
    image.set(0x1378, 1);
    image.set(0x137c, 1);
    image.set(0x1388, 1 << 24);
    image.set(0x138c, (133 << 16) | 5);
    image.set(0x1394, 1 << 9);
    image.set(0x13a0, 1);
    image.set(0x13a4, 2);
    image.set(0x13d8, 1 << 24);
    image.set(0x13dc, (167 << 16) | 4);
    image.set(0x13e0, (1 << 26) | 0x1a3337);
    image.set(0x13e4, (1 << 9) | (1 << 8));
    image.set(0x13f0, 1);
    image.set(0x13f4, 2);
    image.flexgen(0, 0, 0, 2);
    image.flexgen(8, 8, 0, 0);
    image.flexgen(10, 3, 0, 16);
    image.flexgen(12, 0, 0, 11);
    image.flexgen(40, 14, 0, 0);
    image.flexgen(47, 1, 0, 3);
    image.set(0x07ec, 2); // ADC3 EN and KERSEL=0 (FLEX47).
    image.set(0x04d0, 1); // DIV_LSMCU = 1 (/2), APB1 and APB2 /1.

    let clocks = image.clocks();
    assert_eq!(clocks.frequency(Clock::Pll(4)), 1_200_000_000);
    // floor(40 MHz × (167 + 0x1a3337 / 2^24) / 4 / 1 / 2)
    assert_eq!(clocks.frequency(Clock::Pll(7)), 835_511_719);
    assert_eq!(clocks.frequency(Clock::Flexgen(10)), 49_147_748);
    assert_eq!(clocks.frequency(TIM2::CLOCK), 200_000_000);
    assert_eq!(clocks.frequency(GPIOA::CLOCK), 200_000_000);
    assert_eq!(clocks.frequency(HPDMA1_Channel0::CLOCK), 200_000_000);
    assert_eq!(clocks.frequency(I2C1::CLOCK), 100_000_000);
    assert_eq!(clocks.frequency(Clock::Flexgen(8)), 64_000_000);
    assert_eq!(clocks.frequency(Clock::Flexgen(40)), 32_768);
    assert_eq!(
        clocks.frequency(crate::peripherals::ADC3::CLOCK),
        133_000_000
    );

    #[cfg(feature = "stm32mp23x")]
    assert_eq!(crate::peripherals::TIM17::RCC.offset(), 0x073c);
    #[cfg(feature = "stm32mp25x")]
    assert_eq!(crate::peripherals::TIM20::CLOCK, Clock::TimerGroup(2));
}

#[test]
#[cfg(feature = "stm32mp21x")]
fn mp21_oscillators_and_kernel_routes() {
    let mut image = Image::new();
    image.set(0x0498, 1 | (1 << 2) | (1 << 8)); // HSI, MSI and HSE ready.
    image.set(0x04a4, 1 << 1); // LSICR, not OCRDYR as on MP23/25.
    image.flexgen(13, 10, 1, 1);
    image.flexgen(42, 9, 0, 0);
    image.flexgen(46, 8, 0, 1);
    image.flexgen(47, 9, 0, 0);

    let clocks = image.clocks();
    assert_eq!(clocks.frequency(Clock::Lsi), 32_000);
    assert_eq!(clocks.frequency(Clock::Pll(3)), 0);
    assert_eq!(clocks.frequency(I2C1::CLOCK), 4_000_000);
    assert_eq!(clocks.frequency(LPTIM5::CLOCK), 40_000_000);
    assert_eq!(clocks.frequency(ADC1::CLOCK), 32_000_000);
    assert_eq!(clocks.frequency(ADC2::CLOCK), 40_000_000);
}

#[test]
#[cfg(not(feature = "stm32mp21x"))]
fn msi_frequency_select() {
    let mut image = Image::new();
    image.set(0x0444, 1 << 2);
    assert_eq!(image.clocks().frequency(Clock::Msi), 4_000_000);
    image.set(0x0440, 1 << 24);
    assert_eq!(image.clocks().frequency(Clock::Msi), 16_000_000);
    image.set(0x0444, 0);
    assert_eq!(image.clocks().frequency(Clock::Msi), 0);
    assert_eq!(ADC1::CLOCK, ADC2::CLOCK);
    assert_eq!(LPTIM5::CLOCK, Clock::Flexgen(41));
}

#[test]
fn reads_bus_divider_and_kernel_mux_outputs() {
    let mut image = Image::new();
    let ready = if cfg!(feature = "stm32mp21x") {
        0x0498
    } else {
        0x04a4
    };
    image.set(ready, (1 << 8) | 1); // HSE and HSI ready.
    image.flexgen(0, 5, 0, 0); // HSI / 1.
    image.set(0x04d0, 1); // LS MCU / 2.
    let apb3 = if cfg!(feature = "stm32mp21x") {
        0x04b4
    } else {
        0x04bc
    };
    image.set(apb3, 2); // APB3 / 4.
    assert_eq!(image.clocks().frequency(Clock::Apb(3)), 8_000_000);

    let dts = crate::peripherals::DTS::RCC.offset();
    image.set(usize::from(dts), 1 << 12); // HSE.
    assert_eq!(image.clocks().frequency(Clock::Dts), 40_000_000);
    image.set(usize::from(dts), 3 << 12); // Reserved mux value.
    assert_eq!(image.clocks().frequency(Clock::Dts), 0);
}

#[test]
fn predivider_encodings_and_stopped_clocks() {
    let mut image = Image::new();
    let ready_register = if cfg!(feature = "stm32mp21x") {
        0x0498
    } else {
        0x04a4
    };
    image.set(ready_register, 1);
    for (pre, expected) in [
        (0, 32_000_000),
        (1, 16_000_000),
        (3, 8_000_000),
        (1023, 31_250),
        (2, 0),
    ] {
        image.flexgen(63, 5, pre, 1);
        assert_eq!(image.clocks().frequency(Clock::Flexgen(63)), expected);
    }
    image.flexgen(63, 5, 0, 1);
    image.set(0x1224 + 63 * 4, 1);
    assert_eq!(image.clocks().frequency(Clock::Flexgen(63)), 0);
    assert_eq!(image.clocks().frequency(Clock::Flexgen(64)), 0);
}

#[test]
fn pll_bypass_and_invalid_dividers() {
    let mut image = Image::new();
    let ready_register = if cfg!(feature = "stm32mp21x") {
        0x0498
    } else {
        0x04a4
    };
    image.set(ready_register, 1 << 8);
    image.set(0x1000, 1 << 24); // HSE for PLL2.
    image.set(0x059c, 1 << 10);
    assert_eq!(image.clocks().frequency(Clock::Pll(2)), 40_000_000);
    image.set(0x059c, 1 << 9);
    image.set(0x0590, 1 << 24);
    assert_eq!(image.clocks().frequency(Clock::Pll(2)), 0);
}

#[test]
fn timer_prescaler() {
    let mut image = Image::new();
    let ready_register = if cfg!(feature = "stm32mp21x") {
        0x0498
    } else {
        0x04a4
    };
    image.set(ready_register, 1);
    image.flexgen(0, 5, 0, 0);
    image.set(
        if cfg!(feature = "stm32mp21x") {
            0x04ac
        } else {
            0x04b4
        },
        3,
    ); // APB1 /8.
    assert_eq!(image.clocks().frequency(TIM2::CLOCK), 16_000_000);
    image.set(0x04c8, 1); // TIMG1PRE=1 doubles the rate.
    assert_eq!(image.clocks().frequency(TIM2::CLOCK), 32_000_000);
    assert_eq!(image.clocks().frequency(Clock::TimerGroup(2)), 64_000_000);
}

#[test]
fn shared_gate_and_boot_state() {
    assert_eq!(FDCAN1::RCC, FDCAN2::RCC);
    assert_eq!(HPDMA1_Channel0::RCC, HPDMA1_Channel1::RCC);
    let gate = GPIOA::RCC;
    let enable = 1 << gate.enable_bit();
    let low_power = 1 << gate.low_power_enable_bit().unwrap();
    let mut state = gates::GateState::NEW;
    let mut value = low_power;
    // SAFETY: The local word is aligned and lives for the duration of the test.
    let register = unsafe { crate::pac::common::Reg::from_ptr(&mut value) };
    state.enable(register, gate);
    state.enable(register, gate);
    assert!(!state.reset(register, gate));
    state.disable(register, gate);
    assert_eq!(register.read(), low_power | enable);
    assert!(state.reset(register, gate));
    assert_eq!(register.read(), low_power | enable);
    state.disable(register, gate);
    assert_eq!(register.read(), low_power);

    register.modify(|value| *value |= enable);
    state.enable(register, gate);
    state.disable(register, gate);
    assert_eq!(register.read(), low_power | enable);

    // A closed gate is opened for run and sleep mode, and closed again.
    register.write_value(0);
    state.enable(register, gate);
    assert_eq!(register.read(), low_power | enable);
    state.disable(register, gate);
    assert_eq!(register.read(), 0);
}

#[test]
fn singleton_uses_installed_snapshot() {
    static SNAPSHOT: Snapshot = Snapshot {
        inputs: DK_INPUTS,
        rates: &[(TIM2::CLOCK, 123_456_789)],
    };
    install_snapshot(&SNAPSHOT);
    assert_eq!(TIM2::frequency(), 123_456_789);
    assert_eq!(FDCAN1::frequency(), 0); // No snapshot entry or host RCC mapping.
}
