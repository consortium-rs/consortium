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

//! P2.6/P3.1 hardware check (FRDM-i.MX93), logged as `HWCHK-I2C` lines: an
//! async driver built from the generated `Irqs`, and a reborrow round trip.
//!
//! Built only from `../Consortium.dma.toml`, which gives the CM33
//! `[peripheral.lpi2c2]`; Linux's FRDM device tree uses only LPI2C1. Its
//! pads are not muxed and no device is wired, so each probe write to
//! [`PROBE_ADDRESS`] is expected to end in an error (a NACK, most likely)
//! that the driver can only observe through its interrupt. The check passes
//! if:
//!
//! 1. the line is masked before the driver exists;
//! 2. `I2c::new(p.LPI2C2, Irqs, …)` enables it;
//! 3. the probe resolves (with any result) before [`DEADLINE`];
//! 4. dropping the driver masks the line again;
//! 5. the same singleton, reborrowed, builds a second driver, `set_config`
//!    moves it to a different poll budget, and its probe also resolves; dropping it masks the
//!    line.
//!
//! A timeout logs `MSR`, which separates a stalled bus (`BBF`) from a missing
//! interrupt. The secure stage grants the non-secure CM33 LPI2C2 in TRDC
//! (`secure.rs`, under `cfg(dma_check)`), and the check sets LPI2C2's CCM root
//! to the 24 MHz oscillator first, because Linux switches off the roots no
//! kernel driver claims. A BusFault between `probe` and its `ok` line, or a
//! stalled bus, is the board configuration, not the bindings, and moves the
//! check to stage C.

use consortium_hal_imx9::Peri;
use consortium_hal_imx9::i2c::{self, I2c};
use consortium_hal_imx9::interrupt::typelevel::{Interrupt, LPI2C2 as Line};
use consortium_hal_imx9::peripherals::LPI2C2;
use embassy_embedded_hal::SetConfig;
use embassy_time::{Duration, Instant, with_timeout};
use embedded_hal_async::i2c::I2c as _;

/// A 7-bit address nothing answers on an unwired bus.
const PROBE_ADDRESS: u8 = 0x3F;
/// Far longer than one address byte at 100 kHz (about 0.1 ms).
const DEADLINE: Duration = Duration::from_millis(50);
/// LPI2C2's `MSR`, read raw when a probe times out.
const MSR: usize = 0x4435_0014;

/// LPI2C2's clock root control register (`clk-imx93.c`: `lpi2c2_root` at
/// CCM + 0x1100). Zero selects the 24 MHz oscillator, divides by one, and
/// clears `OFF` (bit 24).
const LPI2C2_ROOT: usize = 0x4445_0000 + 0x1100;

/// Run after the DMA check, before the IPC bring-up.
pub async fn run(peri: Peri<'static, LPI2C2>) {
    // SAFETY: LPI2C2's own clock root; Linux leaves LPI2C2 unused, and the
    // secure stage grants the CM33 the CCM.
    let root = unsafe {
        let before = core::ptr::read_volatile(LPI2C2_ROOT as *const u32);
        core::ptr::write_volatile(LPI2C2_ROOT as *mut u32, 0);
        (before, core::ptr::read_volatile(LPI2C2_ROOT as *const u32))
    };
    defmt::info!(
        "HWCHK-I2C probe LPI2C2 root={=u32:#010x}->{=u32:#010x}",
        root.0,
        root.1
    );
    let before = Line::is_enabled();

    let config = i2c::Config::default();
    let hw = i2c::HwConfig {
        clock_hz: crate::LPI2C2_CLOCK_HZ,
        frequency: crate::LPI2C2_FREQUENCY,
    };
    // SAFETY: The board grants this instance to the MCU. Its clock and pads
    // match the generated manifest configuration.
    let mut peri = unsafe { consortium_hal_imx9::Assigned::new(peri, hw) };
    let first = match I2c::new(peri.reborrow(), crate::Irqs, config) {
        Ok(mut i2c) => {
            defmt::info!("HWCHK-I2C probe LPI2C2 ok");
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

    let second = match I2c::new(peri.reborrow(), crate::Irqs, config) {
        Ok(mut i2c) => {
            let enabled = Line::is_enabled();
            let mut runtime = config;
            runtime.timeout = consortium_hal_imx9::hal::timeout::Timeout::polls(400_000);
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
async fn probe(i2c: &mut I2c<'_, consortium_hal_imx9::hal::mode::Async>, step: &str) -> bool {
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
            // SAFETY: LPI2C2's status register, owned by this check; a read
            // has no side effect.
            let msr = unsafe { core::ptr::read_volatile(MSR as *const u32) };
            defmt::error!(
                "HWCHK-I2C {=str} FAIL no result after {=u64} us MSR={=u32:#010x}",
                step,
                elapsed,
                msr
            );
            false
        }
    }
}

fn verdict(pass: bool) -> &'static str {
    if pass { "PASS" } else { "FAIL" }
}
