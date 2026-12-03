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

//! FRDM-i.MX95 DMA check under NXP's RPMsg System Manager configuration.
//!
//! EDMA2 channels 2/3 and LPUART3 belong to the M7. Route LPUART3 TX
//! request 17 to EDMA5_2_CH2, poll its TCD completion, and compare the
//! bytes received through LPUART3's internal loopback.
//!
//! The loopback also enables the channel's completion line from the generated
//! `LINES.ch` (P2.7) and counts entries into its vector, `DMA5_2_2_3`.

use core::sync::atomic::{AtomicU32, Ordering};

use consortium_hal_imx9::Peri;
use consortium_hal_imx9::dma::{self, AnyDmaChannel, DmaRequest};
use consortium_hal_imx9::hal::nvic;
use consortium_hal_imx9::interrupt;
use consortium_hal_imx9::pac::peripherals::{dma5::DMA5, lpuart::LPUART};
use consortium_hal_imx9::peripherals::{EDMA5_2_CH2, LPUART3};
use embassy_time::{Duration, Instant, Timer};

const UART_BASE: usize = 0x4257_0000;
const DMA_BASE: usize = 0x4200_0000;
const CHANNEL: usize = 2;
/// LPUART3 TX's request, from the generated `uart::TxDma` impl (17 on eDMA2,
/// the HAL's `EDMA5_2`), so the run checks the signal database's number.
const REQUEST: DmaRequest = <EDMA5_2_CH2 as consortium_hal_imx9::uart::TxDma<LPUART3>>::REQUEST;
const TX_REQUEST: u8 = REQUEST.source();
/// Tail of the non-cacheable sensor IPC window in DDR, reachable by eDMA5.
const SCRATCH: usize = 0x8830_3F00;
const PAYLOAD: &[u8] = b"i.MX95 LPUART3 DMA loopback 012345";

/// Entries into the channel pair's vector while the loopback runs.
static CH2_HITS: AtomicU32 = AtomicU32::new(0);

/// EDMA5_2 channels 2 and 3 share this line; channel 3 is never claimed, so
/// its state is empty and its `on_interrupt` would return at once.
#[interrupt]
fn DMA5_2_2_3() {
    CH2_HITS.fetch_add(1, Ordering::Relaxed);
    dma::on_interrupt::<EDMA5_2_CH2>();
}

/// Run after the debug ring is available and before the IPC bring-up.
pub async fn run(_uart: Peri<'static, LPUART3>) {
    // SAFETY: the manifest gives this check LPUART3, and the SM grants the
    // M7 both LPUART3 and EDMA2 channel 2 with access to its management page.
    let (uart, dma) = unsafe {
        (
            LPUART::from_ptr(UART_BASE as *mut ()),
            DMA5::from_ptr(DMA_BASE as *mut ()),
        )
    };
    let verid = uart.VERID().read().0;
    defmt::info!("HWCHK-DMA probe LPUART3 VERID={=u32:#x}", verid);
    if verid == 0 {
        defmt::error!("HWCHK-DMA FAIL LPUART3 unavailable");
        return;
    }

    uart.GLOBAL().write(|w| w.set_RST(true));
    uart.GLOBAL().write(|w| w.set_RST(false));
    uart.BAUD().write(|w| {
        // 115200 nominal at a 24 MHz root. TX and RX share the configured
        // divider in loopback, so the verdict does not assume a root rate.
        w.set_OSR(15);
        w.set_SBR(13);
    });
    uart.FIFO().write(|w| w.set_RXFE(true));
    uart.WATER().write(|w| w.set_RXWATER(0));
    uart.CTRL().write(|w| {
        w.set_LOOPS(true);
        w.set_TE(true);
        w.set_RE(true);
    });

    // SAFETY: only this check uses the sensor window's tail and this DMA
    // channel. The IPC descriptor and slots occupy the start of the window.
    let (mut tx_dma, src) = unsafe {
        let scratch = SCRATCH as *mut u8;
        scratch.copy_from_nonoverlapping(PAYLOAD.as_ptr(), PAYLOAD.len());
        (
            AnyDmaChannel::new(EDMA5_2_CH2::steal()),
            core::slice::from_raw_parts(scratch, PAYLOAD.len()),
        )
    };
    let data = uart.DATA().as_ptr().cast::<u8>();

    // SAFETY: the low byte of DATA is the transmit sink for request 17.
    let control = unsafe { tx_dma.write_peripheral_with_request(src, data, REQUEST) };
    let mux = dma.CH_MUX(CHANNEL).read().SRC();
    // TDMAE is clear. The same programmed route must sit idle without a
    // peripheral request.
    Timer::after_millis(10).await;
    let tdmae = uart.BAUD().read().TDMAE();
    let control_status = control.status();
    let uart_status = uart.STAT().read();
    let control_ok = mux == TX_REQUEST && !tdmae && control_status.is_none() && !uart_status.RDRF();
    drop(control);
    if let Some(Err(error)) = control_status {
        defmt::error!("HWCHK-DMA control CH_ES={=u32:#010x}", error.raw_es);
    }
    defmt::info!(
        "HWCHK-DMA control {=str} EDMA5_2_CH2 mux={=u8} TDMAE={=bool} STAT={=u32:#x}",
        if control_ok { "PASS" } else { "FAIL" },
        mux,
        tdmae,
        uart_status.0
    );

    if control_ok {
        let line = <EDMA5_2_CH2 as dma::Instance>::LINES
            .ch
            .and_then(|line| line.nvic());
        if let Some(line) = line {
            nvic::unpend(line);
            // SAFETY: `DMA5_2_2_3` above is this line's vector and clears the
            // channel's INT flag through the HAL, so the level drops.
            unsafe { nvic::enable(line) };
        }
        // SAFETY: same UART data register and request as the control.
        let transfer = unsafe { tx_dma.write_peripheral_with_request(src, data, REQUEST) };
        let mux = dma.CH_MUX(CHANNEL).read().SRC();
        let start = Instant::now();
        let deadline = start + Duration::from_millis(100);
        let mut received = 0;
        let mut mismatches = 0;
        uart.BAUD().modify(|w| w.set_TDMAE(true));
        let tdmae = uart.BAUD().read().TDMAE();
        let (status, uart_status) = loop {
            let uart_status = uart.STAT().read();
            if uart_status.RDRF() {
                let byte = uart.DATA().read().0 as u8;
                mismatches += usize::from(PAYLOAD.get(received).copied() != Some(byte));
                received += 1;
            }
            let status = transfer.status();
            if status.is_some_and(|result| result.is_err())
                || uart_status.OR()
                || uart_status.NF()
                || uart_status.FE()
                || uart_status.PF()
                || (!uart_status.RDRF()
                    && uart_status.TC()
                    && received >= PAYLOAD.len()
                    && status.is_some())
                || Instant::now() >= deadline
            {
                break (status, uart_status);
            }
            Timer::after_micros(10).await;
        };
        let elapsed = start.elapsed().as_micros();
        uart.BAUD().modify(|w| w.set_TDMAE(false));
        drop(transfer);
        if let Some(line) = line {
            nvic::disable(line);
        }
        let hits = CH2_HITS.load(Ordering::Relaxed);
        defmt::info!(
            "HWCHK-IRQ dma {=str} EDMA5_2_CH2 line={=u16} hits={=u32}",
            if line.is_some() && hits > 0 && matches!(status, Some(Ok(()))) {
                "PASS"
            } else {
                "FAIL"
            },
            line.map_or(u16::MAX, |irq| irq.0),
            hits
        );
        if let Some(Err(ref error)) = status {
            defmt::error!("HWCHK-DMA CH_ES={=u32:#010x}", error.raw_es);
        }
        let dma_done = matches!(status, Some(Ok(())));
        let passed = mux == TX_REQUEST
            && tdmae
            && dma_done
            && received == PAYLOAD.len()
            && mismatches == 0
            && uart_status.TC()
            && !uart_status.OR()
            && !uart_status.NF()
            && !uart_status.FE()
            && !uart_status.PF();
        defmt::info!(
            "HWCHK-DMA loopback {=str} EDMA5_2_CH2 mux={=u8} TDMAE={=bool} done={=bool} rx={=usize}/{=usize} mismatches={=usize} elapsed_us={=u64} STAT={=u32:#x}",
            if passed { "PASS" } else { "FAIL" },
            mux,
            tdmae,
            dma_done,
            received,
            PAYLOAD.len(),
            mismatches,
            elapsed,
            uart_status.0
        );
    }
    uart.CTRL().write(|_| {});
}
