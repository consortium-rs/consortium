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

//! SUP-C1.8 board run on the STM32MP257F-DK, logged as graded `HIL P<n>` lines.
//!
//! Built only from `../Consortium.platform.toml`, whose generated module hands
//! out `USART6` (see `build.rs`). Runs after `init()` and before the IPC stages:
//!
//! - `HIL P1` ownership: the live RIFSC CID of every resource the manifest
//!   gives the M33 (generated `init()` already refused to start on a wrong one),
//!   and LPTIM1, which the DK's OP-TEE keeps secure and CID1 (the A35), is
//!   refused by the claim seam's RIF check rather than faulting. TIM4, CID1 in
//!   ST's CubeMX configuration, is unfiltered on the board image (2026-12-21).
//! - `HIL P2` clocks: HSE at the manifest's 40 MHz, and each owned node's
//!   snapshot rate equal to the live one. TIM2's counter is also measured
//!   against the core's cycle counter and logged.
//! - `HIL P3` time base: 200 ms of Embassy time, spun on with the core awake,
//!   measured in core cycles. The application's `HIL R1` grades the same
//!   thing on Linux's clock.
//! - `HIL P4` pins: USART6's PF13/PF14 mux (expansion-header pins 8 and 10) read
//!   back from `MODER`/`AFRH`, then 64 bytes sent and `TC` seen. With a jumper
//!   across pins 8 and 10 the bytes are also compared; without one that
//!   sub-check is skipped and says so.
//! - `HIL P5` GPIO: the orange LED (PH6, active low) driven active must read
//!   `ODR` bit 6 low; the USER2 button (PC11, pulled up) reads high.
//!
//! Nothing here reads `CA35SYSCFG`: the M33 is not granted the CA35 subsystem
//! (CA35SS: IAC ID 157, RCC ID 106), and OP-TEE answers that illegal access with
//! a panic and a system reset, before Linux drains the ring (2026-12-21).
//!
//! P2 and P3 take the M33's clock to be flexgen channel 0 (`ck_icn_hs_mcu`,
//! RM0457 §21). If that is wrong, both fail together while `HIL R1` passes,
//! and the logged rates say which node the core runs from.

use consortium_hal_stm32mp2::Assigned;
use consortium_hal_stm32mp2::claim;
use consortium_hal_stm32mp2::gpio::{self, Input, InputMode, Output, OutputMode};
use consortium_hal_stm32mp2::peripherals::{I2C1, LPTIM1, TIM2, USART6};
use consortium_hal_stm32mp2::rcc::{Clock, Clocked, Clocks};
use consortium_hal_stm32mp2::rif::{self, CidFilter, Peripheral};
use consortium_hal_stm32mp2::uart::{self, Uart};
use embassy_time::{Duration, Instant};
use embedded_io::{Read, ReadReady, Write, WriteReady};

/// The HSE crystal the manifest declares (`[clock.hse] rate`).
const HSE_HZ: u32 = 40_000_000;
/// TIM2 (the time driver's timer): `PSC` and `CNT`.
const TIM2_PSC: usize = 0x4000_0028;
const TIM2_CNT: usize = 0x4000_0024;
/// GPIOF (USART6's pads) and GPIOH (the LED): `MODER`, `ODR`, `AFRH`.
const GPIOF: usize = 0x4429_0000;
const GPIOH: usize = 0x442b_0000;
const MODER: usize = 0x00;
const ODR: usize = 0x14;
const AFRH: usize = 0x24;
/// USART6's `ISR`; `TC` is bit 6.
const USART6_ISR: usize = 0x4022_001c;
/// Bytes sent in P4.
const BYTES: usize = 64;

/// Run the stages; never returns early, so every stage prints its verdict.
pub async fn run(
    usart6: Assigned<'static, USART6>,
    led: gpio::Assigned<'static, OutputMode>,
    user2: gpio::Assigned<'static, InputMode>,
) {
    p1_ownership();
    p2_clocks().await;
    p3_time_base();
    p4_pins(usart6).await;
    p5_gpio(led, user2);
}

fn verdict(pass: bool) -> &'static str {
    if pass { "PASS" } else { "FAIL" }
}

fn cid_text(filter: Option<CidFilter>) -> (&'static str, u8) {
    match filter {
        None => ("none", 0),
        Some(CidFilter::Disabled) => ("disabled", 0),
        Some(CidFilter::Static(cid)) => ("static", cid),
        Some(CidFilter::Semaphore) => ("semaphore", 0),
    }
}

fn log_cid(name: &str, index: u8) -> Option<CidFilter> {
    let filter = rif::cid_of(index);
    let (kind, cid) = cid_text(filter);
    defmt::info!(
        "HIL P1 {=str} RIFSC[{=u8}] filter={=str} cid={=u8}",
        name,
        index,
        kind,
        cid
    );
    filter
}

fn p1_ownership() {
    // Owned resources: generated `init()` checked TIM2 (the time driver) and
    // the drivers below re-check theirs, so a wrong CID never reaches here
    // silently. A disabled filter is accepted by the HAL with a warning.
    let owned = [
        ("TIM2", TIM2::RIFSC_INDEX),
        ("USART6", USART6::RIFSC_INDEX),
        ("I2C1", I2C1::RIFSC_INDEX),
    ];
    let mut pass = true;
    for (name, index) in owned {
        let ok = matches!(
            log_cid(name, index),
            Some(CidFilter::Static(2) | CidFilter::Disabled)
        );
        pass &= ok;
    }
    let checks = claim::check::<USART6>().is_ok() && claim::check::<I2C1>().is_ok();
    pass &= checks;

    // LPTIM1: secure and CID1 on the board's OP-TEE, which filters it. The
    // seam's check is what every safe constructor runs first, so a refusal here
    // is a refusal there. It reads only RIFSC, never LPTIM1 itself.
    let foreign = log_cid("LPTIM1", LPTIM1::RIFSC_INDEX);
    let refused = claim::check::<LPTIM1>();
    let foreign_ok = match foreign {
        Some(CidFilter::Static(cid)) if cid != 2 => refused == Err(claim::ClaimError::NotGranted),
        Some(CidFilter::Semaphore) => refused == Err(claim::ClaimError::NotGranted),
        _ => {
            defmt::warn!(
                "HIL P1 LPTIM1 is not another compartment's here; pick another CID1 instance"
            );
            false
        }
    };
    defmt::info!(
        "HIL P1 LPTIM1 claim check {} (expect NotGranted)",
        defmt::Debug2Format(&refused)
    );
    pass &= foreign_ok;
    defmt::info!(
        "HIL P1 {=str} owned resources static CID2, LPTIM1 refused={=bool}",
        verdict(pass),
        foreign_ok
    );
}

/// Core clock, taken to be flexgen channel 0 (see the module docs).
fn core_hz() -> u32 {
    Clocks::live().frequency(Clock::Flexgen(0))
}

fn enable_cycle_counter() -> bool {
    // SAFETY: only the debug and DWT blocks are touched, to start the cycle
    // counter; nothing else in this firmware uses them.
    let mut cp = unsafe { cortex_m::Peripherals::steal() };
    cp.DCB.enable_trace();
    if !cortex_m::peripheral::DWT::has_cycle_counter() {
        return false;
    }
    cp.DWT.enable_cycle_counter();
    true
}

fn read(addr: usize) -> u32 {
    // SAFETY: a fixed, aligned register of a block this core owns (or, for
    // the probe, is about to test); reading has no side effect.
    unsafe { core::ptr::read_volatile(addr as *const u32) }
}

async fn p2_clocks() {
    let live = Clocks::live();
    let hse = live.frequency(Clock::Hse);
    let mut pass = hse == HSE_HZ;
    defmt::info!("HIL P2 hse live_hz={=u32} expect={=u32}", hse, HSE_HZ);

    let nodes = [
        ("USART6", USART6::frequency(), live.frequency(USART6::CLOCK)),
        ("I2C1", I2C1::frequency(), live.frequency(I2C1::CLOCK)),
        ("TIM2", TIM2::frequency(), live.frequency(TIM2::CLOCK)),
    ];
    for (name, snapshot, now) in nodes {
        let ok = snapshot != 0 && snapshot == now;
        pass &= ok;
        defmt::info!(
            "HIL P2 {=str} snapshot_hz={=u32} live_hz={=u32} {=str}",
            name,
            snapshot,
            now,
            verdict(ok)
        );
    }
    defmt::info!(
        "HIL P2 flexgen0_hz={=u32} ls_mcu_hz={=u32}",
        core_hz(),
        live.frequency(Clock::LsMcu)
    );

    // TIM2 measured: counter ticks over a cycle-counted window.
    if enable_cycle_counter() && core_hz() != 0 {
        let window = core_hz() / 10;
        let psc = read(TIM2_PSC) + 1;
        let cyc0 = cortex_m::peripheral::DWT::cycle_count();
        let cnt0 = read(TIM2_CNT);
        while cortex_m::peripheral::DWT::cycle_count().wrapping_sub(cyc0) < window {}
        let cnt1 = read(TIM2_CNT);
        let cycles = cortex_m::peripheral::DWT::cycle_count().wrapping_sub(cyc0);
        let ticks = u64::from(cnt1.wrapping_sub(cnt0)) * u64::from(psc);
        let measured = ticks * u64::from(core_hz()) / u64::from(cycles.max(1));
        defmt::info!(
            "HIL P2 TIM2 measured_hz={=u64} expect_hz={=u32} psc={=u32} (against flexgen 0)",
            measured,
            TIM2::frequency(),
            psc
        );
    } else {
        defmt::warn!("HIL P2 TIM2 not measured: no cycle counter or no flexgen 0 rate");
    }
    defmt::info!(
        "HIL P2 {=str} hse and owned snapshots match the live tree",
        verdict(pass)
    );
}

fn p3_time_base() {
    if !enable_cycle_counter() || core_hz() == 0 {
        defmt::error!("HIL P3 FAIL no cycle counter to measure against");
        return;
    }
    // Spin on the time driver rather than awaiting a `Timer`: an await lets the
    // executor `wfi`, and the cycle counter stops while the core sleeps.
    let cyc0 = cortex_m::peripheral::DWT::cycle_count();
    let start = Instant::now();
    let deadline = start + Duration::from_millis(200);
    while Instant::now() < deadline {}
    let embassy_us = start.elapsed().as_micros();
    let cycles = cortex_m::peripheral::DWT::cycle_count().wrapping_sub(cyc0);
    let core_us = u64::from(cycles) * 1_000_000 / u64::from(core_hz());
    // 2%, as `run.sh` grades `HIL R1`.
    let pass = core_us * 100 >= embassy_us * 98 && core_us * 100 <= embassy_us * 102;
    defmt::info!(
        "HIL P3 {=str} 200 ms of Embassy time took embassy_us={=u64} core_us={=u64}",
        verdict(pass),
        embassy_us,
        core_us
    );
}

async fn p4_pins(usart6: Assigned<'static, USART6>) {
    // PF13 and PF14: MODER 0b10 (alternate) and AF3 in AFRH.
    let moder = read(GPIOF + MODER);
    let afrh = read(GPIOF + AFRH);
    let mode_ok = (moder >> 26) & 0b11 == 0b10 && (moder >> 28) & 0b11 == 0b10;
    let af_ok = (afrh >> 20) & 0xf == 3 && (afrh >> 24) & 0xf == 3;
    defmt::info!(
        "HIL P4 GPIOF MODER={=u32:#010x} AFRH={=u32:#010x} mode={=bool} af3={=bool}",
        moder,
        afrh,
        mode_ok,
        af_ok
    );

    let mut port = match Uart::new_blocking(usart6, uart::Config::default()) {
        Ok(port) => port,
        Err(e) => {
            defmt::error!("HIL P4 FAIL USART6 refused {}", defmt::Debug2Format(&e));
            return;
        }
    };

    let mut sent = 0usize;
    let mut echoed = 0usize;
    let mut jumper = true;
    for i in 0..BYTES {
        let byte = 0x40 ^ i as u8;
        let deadline = Instant::now() + Duration::from_millis(5);
        while !port.write_ready().unwrap_or(false) {
            if Instant::now() > deadline {
                break;
            }
        }
        if port.write(&[byte]).is_ok() {
            sent += 1;
        }
        if !jumper {
            continue;
        }
        // One byte at 115200 baud takes about 87 us.
        let deadline = Instant::now() + Duration::from_millis(2);
        let mut got = None;
        while Instant::now() < deadline {
            if port.read_ready().unwrap_or(false) {
                let mut buf = [0u8; 1];
                if port.read(&mut buf).is_ok() {
                    got = Some(buf[0]);
                }
                break;
            }
        }
        match got {
            Some(b) if b == byte => echoed += 1,
            Some(_) => {}
            None if i == 0 => jumper = false,
            None => {}
        }
    }
    let deadline = Instant::now() + Duration::from_millis(20);
    let mut tc = false;
    while Instant::now() < deadline {
        if read(USART6_ISR) & (1 << 6) != 0 {
            tc = true;
            break;
        }
    }
    if jumper {
        defmt::info!(
            "HIL P4 loopback PF13->PF14 echoed {=usize}/{=usize}",
            echoed,
            BYTES
        );
    } else {
        defmt::info!("HIL P4 loopback skipped: no jumper across header pins 8 and 10");
    }
    let pass = mode_ok && af_ok && sent == BYTES && tc && (!jumper || echoed == BYTES);
    defmt::info!(
        "HIL P4 {=str} USART6 mux read back, sent {=usize}/{=usize} bytes tc={=bool}",
        verdict(pass),
        sent,
        BYTES,
        tc
    );
}

fn p5_gpio(led: gpio::Assigned<'static, OutputMode>, user2: gpio::Assigned<'static, InputMode>) {
    let mut led = Output::new(led);
    led.set_active();
    let on_odr = read(GPIOH + ODR) & (1 << 6) == 0;
    let on_latch = !led.is_set_high();
    led.set_inactive();
    let off_odr = read(GPIOH + ODR) & (1 << 6) != 0;
    // Leave it lit, so the run is visible on the board.
    led.set_active();
    let led_ok = on_odr && on_latch && off_odr;
    defmt::info!(
        "HIL P5 LED PH6 active->ODR6 low={=bool} inactive->ODR6 high={=bool}",
        on_odr && on_latch,
        off_odr
    );

    let user2 = Input::new_blocking(user2);
    let high = user2.is_high();
    defmt::info!(
        "HIL P5 USER2 PC11 reads high={=bool} (pull-up, not pressed)",
        high
    );
    defmt::info!(
        "HIL P5 {=str} named output and input (LED3 should be lit)",
        verdict(led_ok && high)
    );
    // The LED stays lit for the rest of the run.
    core::mem::forget(led);
}
