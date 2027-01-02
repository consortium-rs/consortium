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

//! Typed interrupt bindings, against a stand-in chip HAL: the vectors
//! `bind_interrupts!` emits call every bound handler, the line types carry the
//! PAC's numbers, and a missing or wrong binding fails to compile.

include!("support/mini_hal.rs");

use core::sync::atomic::Ordering;

use consortium_hal::interrupt::typelevel::{Interrupt, InterruptSignal};
use consortium_hal::line::Irq;
use consortium_hal::line::Line;

consortium_hal::bind_interrupts!(crate; struct Irqs {
    LPI2C1 => i2c::InterruptHandler<peripherals::LPI2C1>;
    IRQSTEER_3 => spi::InterruptHandler<peripherals::LPSPI9>, spi::InterruptHandler<peripherals::LPSPI10>;
});

fn calls() -> [u32; 4] {
    i2c::CALLS.each_ref().map(|c| c.load(Ordering::Relaxed))
}

#[test]
fn line_types_carry_the_pac_numbers() {
    assert_eq!(interrupt::typelevel::LPI2C1::IRQ, Irq(23));
    assert_eq!(interrupt::typelevel::IRQSTEER_3::IRQ, Irq(227));
}

#[test]
fn line_types_reach_the_hal_controller() {
    // SAFETY: the stand-in controller only records the number.
    unsafe { interrupt::typelevel::LPI2C1::enable() };
    assert!(interrupt::typelevel::LPI2C1::is_enabled());
    assert!(!interrupt::typelevel::IRQSTEER_3::is_enabled());
}

#[test]
fn signals_name_their_line_and_type() {
    use peripherals::{LPI2C1, LPSPI9};
    assert_eq!(
        <LPI2C1 as InterruptSignal<i2c::signal::irq>>::LINE,
        Line::Nvic(23)
    );
    assert_eq!(
        <LPSPI9 as InterruptSignal<spi::signal::irq>>::LINE,
        Line::steered(200, 3, 227)
    );
    // A steered source's line type is its IRQSTEER output's.
    assert_eq!(
        <<LPSPI9 as InterruptSignal<spi::signal::irq>>::Interrupt as Interrupt>::IRQ,
        Irq(227)
    );
}

#[test]
fn vectors_call_every_bound_handler() {
    let before = calls();
    // SAFETY: The host vector is a plain function whose handler only counts.
    unsafe { LPI2C1() };
    for _ in 0..2 {
        // SAFETY: The host IRQSTEER vector only calls handlers that count.
        unsafe { IRQSTEER_3() };
    }
    let after = calls();
    assert_eq!(after[0] - before[0], 1, "LPI2C1's handler");
    assert_eq!(after[1] - before[1], 0, "LPI2C2 is not bound");
    assert_eq!(after[2] - before[2], 2, "LPSPI9 shares IRQSTEER_3");
    assert_eq!(after[3] - before[3], 2, "LPSPI10 shares IRQSTEER_3");
}

#[test]
fn a_binding_satisfies_the_constructor() {
    // SAFETY: the only handle to LPI2C1 in this test binary.
    let peri = unsafe { peripherals::LPI2C1::steal() };
    assert_eq!(i2c::new_async(peri, Irqs), Line::Nvic(23));
}

#[test]
fn compile_errors() {
    let t = trybuild::TestCases::new();
    t.pass("tests/ui/interrupt/pass/*.rs");
    t.compile_fail("tests/ui/interrupt/fail/*.rs");
}
