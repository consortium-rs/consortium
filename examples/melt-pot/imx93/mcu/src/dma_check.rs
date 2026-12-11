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

//! SUP-A1 hardware check (FRDM-i.MX93): one typed DMA transfer through a
//! generated request impl, and a wrong-request control.
//!
//! Built only from `../Consortium.dma.toml`, which declares `[peripheral.tpm1]`;
//! `build.rs` sets `cfg(dma_check)` when the generated module hands out `TPM1`.
//!
//! TPM1 runs PWM at 1 kHz and eDMA3 streams eight duty values into `C0V`, one
//! per channel-0 request. `timer::Dma<TPM1, Ch0>` is implemented only for
//! `DMA3_CH23` on this die (request 23; it is 26 on i.MX 95), so the typed
//! call can only be written with that channel. The transfer passes if it
//! completes, takes about eight PWM periods (paced by the request, not
//! instant), and leaves the last value in `C0V`. The control then arms
//! `DMA3_CH24` (request 24, TPM1's odd-channel pair) against the same
//! register: channel 0 never raises request 24, so it must time out.
//!
//! The TPM driver sets `CnSC.DMA` but not `CHIE`. If the typed transfer times
//! out, it is retried with `CHIE` set, to tell a driver gap from a routing one.
//!
//! eDMA3 cannot read the CM33's TCM, so the source values live at the tail of
//! the `sensor` IPC window in OCRAM: the transport uses only its first 0x280
//! bytes, Linux maps the window but touches only those, and eDMA3 reaches
//! OCRAM at the CM33's address. The secure stage grants the non-secure CM33
//! eDMA3 and TPM1 in TRDC (`secure.rs`, under `cfg(dma_check)`).

use core::ptr::{read_volatile, write_volatile};
use core::sync::atomic::{AtomicU32, Ordering};

use consortium_hal_imx9::Peri;
use consortium_hal_imx9::bind_interrupts;
use consortium_hal_imx9::dma::{self, AnyDmaChannel, DmaChannel, DmaController, DmaRequest};
use consortium_hal_imx9::interrupt::{self, typelevel::Handler};
use consortium_hal_imx9::peripherals::{DMA3_CH23, DMA3_CH24, TPM1};
use consortium_hal_imx9::timer::{Ch0, Channel, Timer};
use embassy_time::{Duration, Instant, with_timeout};

/// TPM1 (AONMIX), from the chip database.
const TPM1_BASE: usize = 0x4431_0000;
const C0SC: usize = TPM1_BASE + 0x20;
const C0V: usize = TPM1_BASE + 0x24;
const CNSC_DMA: u32 = 1 << 0;
const CNSC_CHIE: u32 = 1 << 6;
/// TPM1's AON bus clock rate for this check.
const TPM_CLOCK_HZ: u32 = 400_000_000 / 3;
const PWM_HZ: u32 = 1_000;
/// Tail of the `sensor` window (OCRAM `0x2048_0000`, length `0x4000`).
const SCRATCH: usize = 0x2048_3F00;
const COUNT: usize = 8;
/// Expected duration, eight PWM periods.
const EXPECTED_US: u64 = COUNT as u64 * 1_000_000 / PWM_HZ as u64;

/// Entries into channel 23's vector: the SUP-A3 evidence that the generated
/// `LINES.ch` is the line the channel raises.
static CH23_HITS: AtomicU32 = AtomicU32::new(0);

struct CountCompletion;

impl Handler<interrupt::typelevel::DMA3_23> for CountCompletion {
    unsafe fn on_interrupt() {
        CH23_HITS.fetch_add(1, Ordering::Relaxed);
    }
}

bind_interrupts!(struct DmaIrqs {
    DMA3_24 => dma::InterruptHandler<DMA3_CH24>;
    DMA3_23 => CountCompletion, dma::InterruptHandler<DMA3_CH23>;
    DMA3_ERROR => <DMA3_CH23 as dma::Instance>::ErrorHandler;
});

fn rd(address: usize) -> u32 {
    // SAFETY: a TPM1 register; TPM1 is this core's (`[peripheral.tpm1]`).
    unsafe { read_volatile(address as *const u32) }
}

fn wr(address: usize, value: u32) {
    // SAFETY: as in `rd`.
    unsafe { write_volatile(address as *mut u32, value) }
}

/// The source values, written into the OCRAM scratch.
fn values() -> &'static [u32] {
    let base = SCRATCH as *mut u32;
    for i in 0..COUNT {
        // SAFETY: `SCRATCH..SCRATCH + 32` lies inside the `sensor` window past
        // the bytes the transport uses, and nothing else on this core holds it.
        unsafe { write_volatile(base.add(i), 1_000 * (i as u32 + 1)) };
    }
    // SAFETY: as above; the slice is only read, by this check and eDMA3.
    unsafe { core::slice::from_raw_parts(base, COUNT) }
}

/// Run the check once, after `init()` (the defmt ring exists from then on).
pub async fn run(tpm1: Peri<'static, TPM1>) {
    // SAFETY: The board grants this timer and configures its kernel clock.
    let timer = unsafe {
        Timer::new_raw(
            tpm1,
            consortium_hal_imx9::timer::HwConfig {
                clock_hz: TPM_CLOCK_HZ,
            },
        )
    };
    let mut pwm = timer.into_pwm(PWM_HZ);
    pwm.channel(Channel::Ch0).enable();
    let values = values();
    defmt::info!(
        "HWCHK-DMA start TPM1 max_duty={=u16} C0SC={=u32:#x} scratch={=usize:#x}",
        pwm.max_duty_cycle(),
        rd(C0SC),
        SCRATCH
    );

    // SAFETY: `Consortium.dma.toml` gives no one else eDMA3 channels 23/24,
    // and this check is their only user.
    let typed = unsafe { DMA3_CH23::steal() };
    // SAFETY: The MCU owns this DMA channel for the duration of the check.
    let mut typed =
        unsafe { DmaChannel::new_raw(typed, consortium_hal_imx9::dma::HwConfig, DmaIrqs) };

    let mut passed = false;
    for chie in [false, true] {
        if chie {
            wr(C0SC, rd(C0SC) | CNSC_CHIE);
        }
        let start = Instant::now();
        let outcome = with_timeout(
            Duration::from_millis(200),
            pwm.write_dma(Ch0, &mut typed, values),
        )
        .await;
        let elapsed = start.elapsed().as_micros();
        let c0v = rd(C0V);
        match outcome {
            Ok(Ok(())) => {
                let paced = elapsed >= EXPECTED_US / 2 && elapsed <= EXPECTED_US * 2;
                let ok = paced && c0v == values[COUNT - 1];
                defmt::info!(
                    "HWCHK-DMA typed {=str} chie={=bool} request=23 DMA3_CH23 elapsed_us={=u64} expected_us={=u64} C0V={=u32}",
                    if ok { "PASS" } else { "FAIL" },
                    chie,
                    elapsed,
                    EXPECTED_US,
                    c0v
                );
                passed = ok;
            }
            Ok(Err(error)) => defmt::error!(
                "HWCHK-DMA typed FAIL chie={=bool} DMA error CH_ES={=u32:#010x} C0SC={=u32:#x}",
                chie,
                error.raw_es,
                rd(C0SC)
            ),
            Err(_) => defmt::error!(
                "HWCHK-DMA typed FAIL chie={=bool} timeout after {=u64} us C0SC={=u32:#x} C0V={=u32}",
                chie,
                elapsed,
                rd(C0SC),
                c0v
            ),
        }
        wr(C0SC, rd(C0SC) & !CNSC_CHIE);
        if passed {
            break;
        }
    }

    let line = <DMA3_CH23 as dma::Instance>::LINES
        .ch
        .and_then(|line| line.nvic());
    let hits = CH23_HITS.load(Ordering::Relaxed);
    defmt::info!(
        "HWCHK-IRQ dma {=str} DMA3_CH23 line={=u16} hits={=u32}",
        if passed && line.is_some() && hits > 0 {
            "PASS"
        } else {
            "FAIL"
        },
        line.map_or(u16::MAX, |irq| irq.0),
        hits
    );

    // The control: request 24 never comes from channel 0. Keep `CHIE` as the
    // passing variant needed it, so only the request differs.
    // SAFETY: see the typed channel.
    let wrong = unsafe { DMA3_CH24::steal() };
    // SAFETY: The MCU owns this DMA channel for the duration of the check.
    let mut wrong =
        unsafe { AnyDmaChannel::new_raw(wrong, consortium_hal_imx9::dma::HwConfig, DmaIrqs) };
    wr(C0SC, rd(C0SC) | CNSC_DMA | CNSC_CHIE);
    // SAFETY: `C0V` is a TPM data register and eDMA3 channel 24 hears only
    // request 24, so the transfer writes nothing unless that request fires.
    let transfer = unsafe {
        wrong.write_peripheral_with_request(
            values,
            C0V as *mut u32,
            DmaRequest::new(DmaController::Dma3, 24),
        )
    };
    let control = with_timeout(Duration::from_millis(50), transfer).await;
    wr(C0SC, rd(C0SC) & !(CNSC_DMA | CNSC_CHIE));
    match control {
        Err(_) => defmt::info!("HWCHK-DMA control PASS request=24 DMA3_CH24 timed out"),
        Ok(result) => defmt::error!(
            "HWCHK-DMA control FAIL request=24 completed ok={=bool}",
            result.is_ok()
        ),
    }
    defmt::info!("HWCHK-DMA done typed_pass={=bool}", passed);
}
