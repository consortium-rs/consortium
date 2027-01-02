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

//! SUP-A4 hardware check (STM32MP257F-DK), logged as `HWCHK-I2C` lines: an
//! async driver built from the generated `Irqs`, and a reborrow round trip.
//!
//! Built from `../hil/dma/Consortium.toml` and `../hil/platform/Consortium.toml`, which
//! give the CM33 `[peripheral.i2c1]`; Linux's DK device tree uses only I2C2 and
//! I2C8. No device answers the probe address, so each probe write to
//! [`PROBE_ADDRESS`] is expected to end in an error (a NACK, most likely)
//! that the driver can only observe through its interrupt. The check passes
//! if:
//!
//! 1. the line is masked before the driver exists;
//! 2. `I2c::new(p.I2C1, Irqs, …)` enables it;
//! 3. the probe resolves (with any result) before [`DEADLINE`];
//! 4. dropping the driver masks the line again;
//! 5. the same singleton, reborrowed, builds a second driver, `set_config`
//!    moves it to a different poll budget, and its probe also resolves; dropping it masks the
//!    line.
//!
//! A timeout logs `ISR`, `CR1`, `CR2` and the line's NVIC state while the
//! transfer is still pending: dropping it runs the driver's `recover()`, which
//! resets the controller and clears every flag, so a read after
//! `with_timeout` always looks idle (2026-12-21). `BUSY` or `NACKF` with the
//! interrupt pending or masked separates a stalled bus from a lost wake, and
//! `START` still set in `CR2` means the transfer never began. `I2c::new` checks I2C1's RIF grant and opens its RCC gate
//! through the claim seam (SUP-C1.3a), so the check writes no RCC register;
//! the kernel rate is the one the HAL reads from flexgen. The platform build
//! (`../hil/platform/Consortium.toml`, SUP-C1.8) re-runs it with the pads muxed on
//! PG13/PI1; a NACK is still the expected result there.

use core::future::{Future, poll_fn};
use core::pin::pin;
use core::task::Poll;

use consortium_hal_stm32mp2::Assigned;
use consortium_hal_stm32mp2::i2c::{self, I2c};
use consortium_hal_stm32mp2::interrupt::typelevel::{I2C1 as Line, Interrupt};
use consortium_hal_stm32mp2::peripherals::I2C1;
use embassy_embedded_hal::SetConfig;
use embassy_time::{Duration, Instant, Timer};
use embedded_hal_async::i2c::I2c as _;

/// A 7-bit address nothing answers on an unwired bus.
const PROBE_ADDRESS: u8 = 0x3F;
/// Far longer than one address byte at 100 kHz (about 0.1 ms).
const DEADLINE: Duration = Duration::from_millis(50);
/// I2C1's `CR1`, `CR2` and `ISR`, read raw when a probe times out.
const CR1: usize = 0x4012_0000;
const CR2: usize = 0x4012_0004;
const ISR: usize = 0x4012_0018;

/// Run after the DMA check, before the IPC bring-up.
pub async fn run(mut peri: Assigned<'static, I2C1>) {
    defmt::info!(
        "HWCHK-I2C probe I2C1 kernel_hz={=u32}",
        <I2C1 as consortium_hal_stm32mp2::rcc::Clocked>::frequency()
    );
    let before = Line::is_enabled();

    let config = i2c::Config::default();
    let first = match I2c::new(peri.reborrow(), crate::Irqs, config) {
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

    let second = match I2c::new(peri.reborrow(), crate::Irqs, config) {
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

/// The controller and its line, read while a timed-out transfer is still pending.
struct Stuck {
    cr1: u32,
    cr2: u32,
    isr: u32,
    pending: bool,
    enabled: bool,
}

fn snapshot() -> Stuck {
    // SAFETY: I2C1's own registers, owned by this check; reads have no side
    // effect on these three.
    let read = |addr: usize| unsafe { core::ptr::read_volatile(addr as *const u32) };
    Stuck {
        cr1: read(CR1),
        cr2: read(CR2),
        isr: read(ISR),
        pending: Line::is_pending(),
        enabled: Line::is_enabled(),
    }
}

/// One probe write; true if it resolved before the deadline.
///
/// The deadline is raced by hand rather than with `with_timeout`, so that the
/// registers are read before the transfer is dropped (see the module docs).
async fn probe(
    i2c: &mut I2c<'_, I2C1, consortium_hal_stm32mp2::hal::mode::Async>,
    step: &str,
) -> bool {
    let start = Instant::now();
    let mut write = pin!(i2c.write(PROBE_ADDRESS, &[0]));
    let mut timer = pin!(Timer::after(DEADLINE));
    let outcome = poll_fn(|cx| {
        if let Poll::Ready(result) = write.as_mut().poll(cx) {
            return Poll::Ready(Ok(result));
        }
        if timer.as_mut().poll(cx).is_ready() {
            return Poll::Ready(Err(snapshot()));
        }
        Poll::Pending
    })
    .await;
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
        Err(stuck) => {
            defmt::error!(
                "HWCHK-I2C {=str} FAIL no result after {=u64} us, transfer still pending: ISR={=u32:#010x} CR1={=u32:#010x} CR2={=u32:#010x} nvic_pending={=bool} nvic_enabled={=bool}",
                step,
                elapsed,
                stuck.isr,
                stuck.cr1,
                stuck.cr2,
                stuck.pending,
                stuck.enabled
            );
            false
        }
    }
}

fn verdict(pass: bool) -> &'static str {
    if pass { "PASS" } else { "FAIL" }
}
