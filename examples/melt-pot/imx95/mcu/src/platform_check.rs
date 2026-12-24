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

//! SUP-C3.6 board run on the FRDM-i.MX95: what generated `init()` did over SCMI.
//!
//! Only the `Consortium.platform.toml` and `Consortium.refusal.toml` builds
//! compile this (`build.rs` keys on the generated `CAN1` field). It runs once
//! after `init()` and before the IPC stages, and prints graded `HIL P<n>`
//! lines that `scripts/hil/run.sh` collects:
//!
//! | Stage | Checks                                                                 |
//! | ----- | ---------------------------------------------------------------------- |
//! | P1    | the agent reached user code; an async `CLOCK_RATE_GET` matches the snapshot |
//! | P2    | LPUART3's and CAN1's roots, the `expect`, LPIT1 at 400/3 MHz              |
//! | P3    | LPUART3 on its SCMI-routed pads: 64 bytes through internal loopback      |
//! | P4    | async LPUART3 from the generated `Irqs`: line masking and `SetConfig`    |
//! | P5    | (`Consortium.refusal.toml` only) LPI2C1's claim is `NotGranted(Denied)`  |
//!
//! The time base itself is the application's `HIL R1`: the CM7 sends one
//! reading per second of its LPIT1 time driver, measured on Linux's clock.

use consortium_hal_imx9::hal::pmi::{ClockId, ClockProvider};
use consortium_hal_imx9::pac::peripherals::lpuart::LPUART;
use consortium_hal_imx9::peripherals::LPUART3;
use consortium_hal_imx9::uart::{self, Uart};
use consortium_hal_imx9::{Assigned, Interrupt, clock};
use cortex_m::peripheral::NVIC;
use embassy_embedded_hal::SetConfig;
use embassy_time::{Duration, Instant, with_timeout};
use embedded_io::{Read as _, ReadReady as _, Write as _};

/// LPUART3 at its non-secure alias (`0x42570000`, IMX95RM).
const LPUART3_BASE: usize = 0x4257_0000;
/// System Manager clock ids (`SCMI_CLOCKS` in the generated singleton map).
const BUSAON: u32 = 43;
const CAN1: u32 = 44;
const LPUART3_CLOCK: u32 = 142;
/// `[peripheral.lpuart3] clock.expect`.
const LPUART3_EXPECT: u64 = 24_000_000;
/// LPIT1's root on the FRDM's Linux settings: 400/3 MHz, as SCMI's whole hertz.
const BUSAON_EXPECT: u64 = 133_333_333;
const PAYLOAD_LEN: usize = 64;

/// Runs P1..P4 (and P5 when given LPI2C1), each printing its verdict.
pub async fn run(
    mut lpuart3: Assigned<'static, LPUART3>,
    mut platform: crate::PlatformProvider,
) {
    agent(&mut platform).await;
    clocks(&mut platform).await;
    pins(&mut lpuart3);
    async_driver(&mut lpuart3).await;
}

fn verdict(pass: bool) -> &'static str {
    if pass { "PASS" } else { "FAIL" }
}

fn snapshot(id: u32) -> u64 {
    clock::frequency(match id {
        BUSAON => "LPIT1",
        CAN1 => "CAN1",
        _ => "LPUART3",
    })
    .map_or(0, |rate| rate.whole_hz())
}

/// P1: generated `init()` built the agent, checked BASE and handed it over.
/// The handle answers doorbell-completed, and agrees with the polled read
/// `init()` took for the snapshot.
async fn agent(platform: &mut crate::PlatformProvider) {
    let mut pass = true;
    for id in [BUSAON, LPUART3_CLOCK] {
        let live = with_timeout(Duration::from_millis(100), platform.rate(ClockId(id))).await;
        let snap = snapshot(id);
        let ok = matches!(live, Ok(Ok(hz)) if hz == snap && hz != 0);
        pass &= ok;
        match live {
            Ok(Ok(hz)) => defmt::info!(
                "HIL P1 clock {=u32}: async {=u64} Hz, snapshot {=u64} Hz",
                id,
                hz,
                snap
            ),
            Ok(Err(error)) => defmt::error!(
                "HIL P1 clock {=u32}: async CLOCK_RATE_GET failed: {}",
                id,
                defmt::Debug2Format(&error)
            ),
            Err(_) => defmt::error!(
                "HIL P1 clock {=u32}: no doorbell completion in 100 ms (is MU5_A's vector bound?)",
                id
            ),
        }
    }
    defmt::info!(
        "HIL P1 {=str} SCMI agent handed to user code; doorbell-completed CLOCK_RATE_GET matches init()'s snapshot",
        verdict(pass)
    );
}

/// P2: the clocks generated `init()` read and checked.
async fn clocks(platform: &mut crate::PlatformProvider) {
    let uart = snapshot(LPUART3_CLOCK);
    let busaon = snapshot(BUSAON);
    let can = snapshot(CAN1);
    let can_live = platform.rate(ClockId(CAN1)).await.ok();
    // `init()` read these before any driver claimed a gate; P3 and P4 then
    // run LPUART3 on the rate checked here.
    let uart_ok = uart == LPUART3_EXPECT;
    let busaon_ok = busaon.abs_diff(BUSAON_EXPECT) <= 1;
    let can_ok = can != 0 && can_live == Some(can);
    defmt::info!(
        "HIL P2 LPUART3 root {=u64} Hz (expect {=u64}), BUSAON/LPIT1 {=u64} Hz (expect {=u64}), CAN1 {=u64} Hz (async {=?})",
        uart,
        LPUART3_EXPECT,
        busaon,
        BUSAON_EXPECT,
        can,
        can_live
    );
    defmt::info!(
        "HIL P2 {=str} clocks: the snapshot meets every expect, LPIT1 runs at 400/3 MHz",
        verdict(uart_ok && busaon_ok && can_ok)
    );
}

/// The UART's registers, for the loopback switch the driver does not expose.
fn regs() -> LPUART {
    // SAFETY: LPUART3 is this endpoint's (the manifest and `mx95frdmrpmsg`
    // give it to the M7), and only `CTRL.LOOPS` is changed, between transfers.
    unsafe { LPUART::from_ptr(LPUART3_BASE as *mut ()) }
}

fn payload() -> [u8; PAYLOAD_LEN] {
    core::array::from_fn(|i| (i as u8).wrapping_mul(37).wrapping_add(11))
}

/// P3: `assign_pins!` routed GPIO_IO14/15 through the System Manager (a refusal
/// would have stopped `init()` with `peripheral.lpuart3.pin.<signal>`), and
/// the instance it configured moves data.
fn pins(lpuart3: &mut Assigned<'static, LPUART3>) {
    let mut uart = match Uart::new_blocking(lpuart3.reborrow(), uart::Config::default()) {
        Ok(uart) => uart,
        Err(error) => {
            defmt::error!(
                "HIL P3 FAIL LPUART3 driver refused: {}",
                defmt::Debug2Format(&error)
            );
            return;
        }
    };
    let verid = regs().VERID().read().0;
    regs().CTRL().modify(|w| w.set_LOOPS(true));
    let sent = payload();
    let mut received = [0u8; PAYLOAD_LEN];
    let mut count = 0;
    let deadline = Instant::now() + Duration::from_millis(50);
    // One byte out, then wait for it to come back: the receive FIFO is
    // shallower than the payload.
    for (i, &byte) in sent.iter().enumerate() {
        if uart.write_all(&[byte]).is_err() {
            break;
        }
        while count <= i && Instant::now() < deadline {
            if uart.read_ready().unwrap_or(false) {
                match uart.read(&mut received[count..=count]) {
                    Ok(n) => count += n,
                    Err(_) => break,
                }
            }
        }
    }
    regs().CTRL().modify(|w| w.set_LOOPS(false));
    drop(uart);
    let pass = verid != 0 && count == PAYLOAD_LEN && received == sent;
    defmt::info!(
        "HIL P3 {=str} LPUART3 on SCMI-routed GPIO_IO14/15: VERID {=u32:#x}, {=usize}/{=usize} bytes back through internal loopback",
        verdict(pass),
        verid,
        count,
        PAYLOAD_LEN
    );
}

/// P4: the async driver from the generated `Irqs` enables its line, works,
/// changes rate through `SetConfig`, and masks the line on drop.
async fn async_driver(lpuart3: &mut Assigned<'static, LPUART3>) {
    let before = NVIC::is_enabled(Interrupt::LPUART3);
    let mut uart = match Uart::new(lpuart3.reborrow(), crate::Irqs, uart::Config::default()) {
        Ok(uart) => uart,
        Err(error) => {
            defmt::error!(
                "HIL P4 FAIL async LPUART3 refused: {}",
                defmt::Debug2Format(&error)
            );
            return;
        }
    };
    let during = NVIC::is_enabled(Interrupt::LPUART3);
    let mut rounds = [false; 2];
    for (round, baudrate) in [115_200, 230_400].into_iter().enumerate() {
        if round == 1 {
            let _ = embedded_io_async::Write::flush(&mut uart).await;
            if let Err(error) = uart.set_config(&uart::Config {
                baudrate,
                ..uart::Config::default()
            }) {
                defmt::error!(
                    "HIL P4 SetConfig({=u32}) refused: {}",
                    baudrate,
                    defmt::Debug2Format(&error)
                );
                break;
            }
        }
        regs().CTRL().modify(|w| w.set_LOOPS(true));
        rounds[round] = round_trip(&mut uart).await;
        defmt::info!(
            "HIL P4 round trip at {=u32} baud: {=bool}",
            baudrate,
            rounds[round]
        );
    }
    regs().CTRL().modify(|w| w.set_LOOPS(false));
    drop(uart);
    let after = NVIC::is_enabled(Interrupt::LPUART3);
    let pass = !before && during && !after && rounds == [true, true];
    defmt::info!(
        "HIL P4 {=str} async LPUART3 from generated Irqs: line masked {=bool}, enabled {=bool}, masked again {=bool}; reborrowed round trips {=?}",
        verdict(pass),
        !before,
        during,
        !after,
        rounds
    );
}

async fn round_trip(uart: &mut Uart<'_, consortium_hal_imx9::mode::Async>) -> bool {
    use embedded_io_async::{Read, Write};

    let sent = payload();
    let mut received = [0u8; PAYLOAD_LEN];
    // A byte out, the same byte back: in loopback each read completes from
    // the receive interrupt, which is what the generated binding serves.
    let result = with_timeout(Duration::from_millis(200), async {
        for (i, byte) in sent.iter().enumerate() {
            Write::write_all(uart, core::slice::from_ref(byte)).await?;
            Read::read_exact(uart, &mut received[i..=i])
                .await
                .map_err(|error| match error {
                    embedded_io::ReadExactError::Other(error) => error,
                    embedded_io::ReadExactError::UnexpectedEof => uart::Error::Framing,
                })?;
        }
        Write::flush(uart).await
    })
    .await;
    matches!(result, Ok(Ok(()))) && received == sent
}

/// P5, `Consortium.refusal.toml` only: LPI2C1 is the System Manager's own on
/// the FRDM, so its clock claim must come back refused, not fault.
#[cfg(refusal_check)]
pub fn refusal(lpi2c1: Assigned<'static, consortium_hal_imx9::peripherals::LPI2C1>) {
    use consortium_hal_imx9::claim::ClaimError;
    use consortium_hal_imx9::i2c::{self, ConfigError, I2c};

    let result = I2c::new_blocking(lpi2c1, i2c::Config::default());
    let pass = matches!(
        result,
        Err(ConfigError::NotGranted(ClaimError::Denied(_)))
    );
    match &result {
        Err(error) => defmt::info!(
            "HIL P5 LPI2C1 driver returned {}",
            defmt::Debug2Format(error)
        ),
        Ok(_) => defmt::error!("HIL P5 LPI2C1 driver built: the System Manager granted its clock"),
    }
    defmt::info!(
        "HIL P5 {=str} LPI2C1 (not granted on the FRDM) is refused as NotGranted(Denied)",
        verdict(pass)
    );
}
