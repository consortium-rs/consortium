// Copyright 2026 Ethan Wu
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

//! P2.6/P3.1 hardware check (STM32MP257F-DK), logged as `HWCHK-I2C` lines: an
//! async driver built from the generated `Irqs`, and a reborrow round trip.
//!
//! Built only from `../Consortium.dma.toml`, which gives the CM33
//! `[peripheral.i2c1]`; Linux's DK device tree uses only I2C2 and I2C8. Its
//! pads are not muxed and no device is wired, so each probe write to
//! [`PROBE_ADDRESS`] is expected to end in an error (a NACK, most likely)
//! that the driver can only observe through its interrupt. The check passes
//! if:
//!
//! 1. the line is masked before the driver exists;
//! 2. `I2c::new_raw(p.I2C1, Irqs, …)` enables it;
//! 3. the probe resolves (with any result) before [`DEADLINE`];
//! 4. dropping the driver masks the line again;
//! 5. the same singleton, reborrowed, builds a second driver, `set_config`
//!    moves it to a different poll budget, and its probe also resolves; dropping it masks the
//!    line.
//!
//! A timeout logs `ISR`, which separates a stalled bus (`BUSY`) from a missing
//! interrupt. The check enables I2C1's RCC kernel clock first, as the DMA
//! check does for TIM3. The manifest's 64 MHz kernel clock is an unverified
//! guess at flexgen channel 12 and only sets the bus rate, which a NACK probe
//! does not depend on. A BusFault between `probe` and its `ok` line, or no
//! progress at all, means RIF does not give the CM33 I2C1: the board
//! configuration, not the bindings, and the check moves to stage C.

use consortium_hal_stm32mp2::Peri;
use consortium_hal_stm32mp2::i2c::{self, I2c};
use consortium_hal_stm32mp2::interrupt::typelevel::{I2C1 as Line, Interrupt};
use consortium_hal_stm32mp2::pac::peripherals::rcc::RCC;
use consortium_hal_stm32mp2::peripherals::I2C1;
use embassy_embedded_hal::SetConfig;
use embassy_time::{Duration, Instant, with_timeout};
use embedded_hal_async::i2c::I2c as _;

/// A 7-bit address nothing answers on an unwired bus.
const PROBE_ADDRESS: u8 = 0x3F;
/// Far longer than one address byte at 100 kHz (about 0.1 ms).
const DEADLINE: Duration = Duration::from_millis(50);
/// I2C1's `ISR`, read raw when a probe times out.
const ISR: usize = 0x4012_0018;
/// The non-secure RCC block, as the DMA check and `timer_driver` use it.
const RCC_BASE_NS: usize = 0x4420_0000;

/// Run after the DMA check, before the IPC bring-up.
pub async fn run(mut peri: Peri<'static, I2C1>) {
    // SAFETY: the non-secure RCC block; only I2C1's own configuration
    // register is written.
    let rcc = unsafe { RCC::from_ptr(RCC_BASE_NS as *mut ()) };
    rcc.I2C1CFGR().modify(|w| {
        w.set_I2C1RST(false);
        w.set_I2C1EN(true);
        w.set_I2C1LPEN(true);
    });
    defmt::info!(
        "HWCHK-I2C probe I2C1 RCC_I2C1CFGR={=u32:#x}",
        rcc.I2C1CFGR().read().0
    );
    let before = Line::is_enabled();

    let config = i2c::Config::default();
    let hw = i2c::HwConfig {
        frequency: crate::I2C1_FREQUENCY,
    };
    // SAFETY: The DK grants this instance to the MCU and the RCC gate is
    // enabled above. The probe reads the live kernel clock.
    let first = match unsafe {
        I2c::new_raw(
            peri.reborrow(),
            crate::Irqs,
            hw,
            consortium_hal_stm32mp2::peripherals::I2C1::frequency(),
            config,
        )
    } {
        Ok(mut i2c) => {
            defmt::info!("HWCHK-I2C probe I2C1 ok");
            let enabled = Line::is_enabled();
            let resolved = probe(&mut i2c, "first").await;
            drop(i2c);
            !before && enabled && resolved && !Line::is_enabled()
        }
        Err(e) => {
            defmt::error!("HWCHK-I2C first FAIL config {}", defmt::Debug2Format(&e));
            false
        }
    };
    defmt::info!(
        "HWCHK-I2C first {=str} masked_before={=bool} masked_after={=bool}",
        verdict(first),
        !before,
        !Line::is_enabled()
    );

    // SAFETY: The first driver released the singleton and the platform setup is unchanged.
    let second = match unsafe {
        I2c::new_raw(
            peri.reborrow(),
            crate::Irqs,
            hw,
            consortium_hal_stm32mp2::peripherals::I2C1::frequency(),
            config,
        )
    } {
        Ok(mut i2c) => {
            let enabled = Line::is_enabled();
            let mut runtime = config;
            runtime.timeout = consortium_hal_stm32mp2::hal::timeout::Timeout::polls(400_000);
            let reconfigured = i2c.set_config(&runtime).is_ok();
            let resolved = probe(&mut i2c, "second").await;
            drop(i2c);
            enabled && reconfigured && resolved && !Line::is_enabled()
        }
        Err(e) => {
            defmt::error!("HWCHK-I2C second FAIL config {}", defmt::Debug2Format(&e));
            false
        }
    };
    defmt::info!(
        "HWCHK-I2C reborrow {=str} set_config=timeout masked_after={=bool}",
        verdict(second),
        !Line::is_enabled()
    );
    defmt::info!("HWCHK-I2C done pass={=bool}", first && second);
}

/// One probe write; true if it resolved before the deadline.
async fn probe(
    i2c: &mut I2c<'_, I2C1, consortium_hal_stm32mp2::hal::mode::Async>,
    step: &str,
) -> bool {
    let start = Instant::now();
    let outcome = with_timeout(DEADLINE, i2c.write(PROBE_ADDRESS, &[0])).await;
    let elapsed = start.elapsed().as_micros();
    match outcome {
        Ok(result) => {
            defmt::info!(
                "HWCHK-I2C {=str} resolved {} elapsed_us={=u64} line_enabled={=bool}",
                step,
                defmt::Debug2Format(&result),
                elapsed,
                Line::is_enabled()
            );
            true
        }
        Err(_) => {
            // SAFETY: I2C1's status register, owned by this check; a read
            // has no side effect.
            let isr = unsafe { core::ptr::read_volatile(ISR as *const u32) };
            defmt::error!(
                "HWCHK-I2C {=str} FAIL no result after {=u64} us ISR={=u32:#010x}",
                step,
                elapsed,
                isr
            );
            false
        }
    }
}

fn verdict(pass: bool) -> &'static str {
    if pass { "PASS" } else { "FAIL" }
}
