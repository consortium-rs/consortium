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

//! P2.5 hardware check (STM32MP257F-DK): one typed DMA transfer through a
//! generated request impl, and a wrong-request control.
//!
//! Built only from `../Consortium.dma.toml`, which declares `[peripheral.tim3]`;
//! `build.rs` sets `cfg(dma_check)` when the generated module hands out `TIM3`.
//!
//! TIM3 runs PWM at 1 kHz and HPDMA3 channel 0 streams eight duty values into
//! `CCR1`, one per CC1 request. HPDMA routes any request, so the typed call is
//! where the request number comes from: `timer::Dma<TIM3, Ch1>` is request 96.
//! The transfer passes if it completes, takes about eight PWM periods (paced
//! by the request, not instant), and leaves the last value in `CCR1`. The
//! control then arms HPDMA3 channel 1 with request 97 (TIM3 CC2) against the
//! same register while only `CC1DE` is set: it must time out.
//!
//! Reaching this check at all also runs the cut 1 refusal in `init()` on the
//! board: a cut 2 DK passes it silently.
//!
//! HPDMA cannot read the M33's TCM-like code RAM aliases, so the source values
//! live at the tail of the `sensor` IPC window in SRAM: the transport uses
//! only its first 0x280 bytes, Linux maps the window but touches only those,
//! and HPDMA reaches it at the M33's address (the AP's DTS maps the same
//! `0x2006_4000`). The board's RIF configuration decides whether the M33 owns
//! TIM3, its RCC configuration register, and HPDMA3 channels 0/1: a denied
//! access faults (see the `HardFault` report) or reads as zero.

use core::pin::pin;
use core::ptr::{read_volatile, write_volatile};
use core::sync::atomic::{AtomicU32, Ordering};

use consortium_hal_stm32mp2::Peri;
use consortium_hal_stm32mp2::bind_interrupts;
use consortium_hal_stm32mp2::dma::{self, AnyDmaChannel, DmaChannel, DmaRequest};
use consortium_hal_stm32mp2::interrupt::{self, typelevel::Handler};
use consortium_hal_stm32mp2::pac::peripherals::dma::DMA;
use consortium_hal_stm32mp2::pac::peripherals::dma_channel::DMA_Channel;
use consortium_hal_stm32mp2::pac::peripherals::rcc::RCC;
use consortium_hal_stm32mp2::peripherals::{HPDMA3_Channel0, HPDMA3_Channel1, TIM3};
use consortium_hal_stm32mp2::timer::{Ch1, Channel, Timer};
use embassy_time::{Duration, Instant, Timer as Delay, with_timeout};

/// Non-secure RCC, as the time driver uses it.
const RCC_BASE_NS: usize = 0x4420_0000;
/// TIM3, from the chip database.
const TIM3_BASE: usize = 0x4001_0000;
const CR1: usize = TIM3_BASE;
const DIER: usize = TIM3_BASE + 0x0C;
const CNT: usize = TIM3_BASE + 0x24;
const PSC: usize = TIM3_BASE + 0x28;
const ARR: usize = TIM3_BASE + 0x2C;
const CCR1: usize = TIM3_BASE + 0x34;
const DIER_CC1DE: u32 = 1 << 9;
const HPDMA3_BASE: usize = 0x4042_0000;
const HPDMA3_CH0: usize = HPDMA3_BASE + 0x50;
const HPDMA3_CH1: usize = HPDMA3_BASE + 0xD0;
/// TIM3's kernel clock, assumed equal to TIM2's (64 MHz, the time driver's);
/// the measured duration checks it.
const TIM_CLOCK_HZ: u32 = 64_000_000;
const PWM_HZ: u32 = 1_000;
/// Tail of the `sensor` window (SRAM `0x2006_4000`, length `0x4000`).
const SCRATCH: usize = 0x2006_7F00;
const COUNT: usize = 8;
/// Expected duration, eight PWM periods.
const EXPECTED_US: u64 = COUNT as u64 * 1_000_000 / PWM_HZ as u64;
/// `timer::Dma<TIM3, Ch1>`'s request (generated), and TIM3 CC2's.
const REQUEST_CC1: u8 = 96;
const REQUEST_CC2: u8 = 97;

/// Entries into channel 0's vector: the P2.7 evidence that the generated
/// `LINES.ch` is the line the channel raises.
static CH0_HITS: AtomicU32 = AtomicU32::new(0);

struct CountCompletion;

impl Handler<interrupt::typelevel::HPDMA3_Channel0> for CountCompletion {
    unsafe fn on_interrupt() {
        CH0_HITS.fetch_add(1, Ordering::Relaxed);
    }
}

bind_interrupts!(struct DmaIrqs {
    HPDMA3_Channel1 => dma::InterruptHandler<HPDMA3_Channel1>;
    HPDMA3_Channel0 => CountCompletion, dma::InterruptHandler<HPDMA3_Channel0>;
});

fn rd(address: usize) -> u32 {
    // SAFETY: a TIM3 or RCC register this check reads for diagnosis; TIM3 is
    // this core's (`[peripheral.tim3]`).
    unsafe { read_volatile(address as *const u32) }
}

fn wr(address: usize, value: u32) {
    // SAFETY: a TIM3 register; see `rd`.
    unsafe { write_volatile(address as *mut u32, value) }
}

/// The source values, written into the SRAM scratch.
fn values() -> &'static [u16] {
    let base = SCRATCH as *mut u16;
    for i in 0..COUNT {
        // SAFETY: `SCRATCH..SCRATCH + 16` lies inside the `sensor` window past
        // the bytes the transport uses, and nothing else on this core holds it.
        unsafe { write_volatile(base.add(i), 1_000 * (i as u16 + 1)) };
    }
    // SAFETY: as above; the slice is only read, by this check and HPDMA.
    unsafe { core::slice::from_raw_parts(base, COUNT) }
}

/// Capture the register state while the request and channel are still armed.
fn dma_snapshot(channel: DMA_Channel) -> (u32, u32, u32) {
    let ccr = channel.CCR().read();
    let csr = channel.CSR().read();
    let ctr2 = channel.CTR2().read();
    let cbr1 = channel.CBR1().read();
    defmt::info!(
        "HWCHK-DMA live channel={=usize:#x} DIER={=u32:#x} CCR1={=u32} CCR={=u32:#x} CSR={=u32:#x} CTR2={=u32:#x} CBR1={=u32:#x}",
        channel.as_ptr() as usize,
        rd(DIER),
        rd(CCR1),
        ccr,
        csr,
        ctr2,
        cbr1
    );
    // SAFETY: controller-wide readback for the same HPDMA3 block. The boot
    // policy determines which configuration bits are visible to this core.
    let dma = unsafe { DMA::from_ptr(HPDMA3_BASE as *mut ()) };
    defmt::info!(
        "HWCHK-DMA HPDMA3 SECCFGR={=u32:#x} PRIVCFGR={=u32:#x} CCIDCFGR={=u32:#x} CSEMCR={=u32:#x}",
        dma.SECCFGR().read().0,
        dma.PRIVCFGR().read().0,
        channel.CCIDCFGR().read().0,
        channel.CSEMCR().read().0
    );
    (ccr, ctr2, cbr1)
}

/// Run the check once, after `init()` (the defmt ring exists from then on).
pub async fn run(tim3: Peri<'static, TIM3>) {
    // SAFETY: the non-secure RCC block, as `timer_driver::bringup` uses it;
    // only TIM3's own configuration register is written.
    let rcc = unsafe { RCC::from_ptr(RCC_BASE_NS as *mut ()) };
    rcc.TIM3CFGR().modify(|w| {
        w.set_TIM3RST(false);
        w.set_TIM3EN(true);
        w.set_TIM3LPEN(true);
    });
    let tim3cfgr = rcc.TIM3CFGR().read().0;

    // SAFETY: The board grants this timer and configures its kernel clock.
    let timer = unsafe { Timer::new_raw(tim3, TIM_CLOCK_HZ) }.expect("TIM3 clock claim refused");
    let mut pwm = timer.into_pwm(PWM_HZ);
    pwm.channel(Channel::Ch1).enable();
    let cr1 = rd(CR1);
    let psc = rd(PSC);
    let arr = rd(ARR);
    let cnt_before = rd(CNT);
    Delay::after_micros(250).await;
    let cnt_after = rd(CNT);
    defmt::info!(
        "HWCHK-DMA TIM3 RCC_TIM3CFGR={=u32:#x} CR1={=u32:#x} PSC={=u32} ARR={=u32} CNT={=u32}->{=u32}",
        tim3cfgr,
        cr1,
        psc,
        arr,
        cnt_before,
        cnt_after
    );
    if cr1 & 1 == 0 || psc != 0 || arr != TIM_CLOCK_HZ / PWM_HZ - 1 || cnt_before == cnt_after {
        defmt::error!("HWCHK-DMA typed FAIL TIM3 programming or counter readback");
        return;
    }
    let values = values();

    // SAFETY: `Consortium.dma.toml` gives no one else HPDMA3 channels 0/1,
    // and this check is their only user.
    let typed = unsafe { HPDMA3_Channel0::steal() };
    // SAFETY: The MCU owns this DMA channel for the duration of the check.
    let mut typed =
        unsafe { DmaChannel::new_raw(typed, consortium_hal_stm32mp2::dma::HwConfig, DmaIrqs) }
            .expect("HPDMA3 clock claim refused");

    let start = Instant::now();
    let (outcome, elapsed) = {
        let mut transfer = pin!(pwm.write_dma(Ch1, &mut typed, values));
        let outcome = with_timeout(Duration::from_millis(200), transfer.as_mut()).await;
        let elapsed = start.elapsed().as_micros();
        if outcome.is_err() {
            // SAFETY: read-only access to the HPDMA3 channel held by `typed`.
            dma_snapshot(unsafe { DMA_Channel::from_ptr(HPDMA3_CH0 as *mut ()) });
        }
        (outcome, elapsed)
    };
    let ccr1 = rd(CCR1);
    let passed = match outcome {
        Ok(Ok(())) => {
            let paced = elapsed >= EXPECTED_US / 2 && elapsed <= EXPECTED_US * 2;
            let ok = paced && ccr1 == u32::from(values[COUNT - 1]);
            defmt::info!(
                "HWCHK-DMA typed {=str} request={=u8} HPDMA3_Channel0 elapsed_us={=u64} expected_us={=u64} CCR1={=u32}",
                if ok { "PASS" } else { "FAIL" },
                REQUEST_CC1,
                elapsed,
                EXPECTED_US,
                ccr1
            );
            ok
        }
        Ok(Err(error)) => {
            defmt::error!(
                "HWCHK-DMA typed FAIL DMA error CSR={=u32:#010x} DIER={=u32:#x}",
                error.raw_sr,
                rd(DIER)
            );
            false
        }
        Err(_) => {
            defmt::error!(
                "HWCHK-DMA typed FAIL timeout after {=u64} us CCR1={=u32}",
                elapsed,
                ccr1
            );
            false
        }
    };

    let line = <HPDMA3_Channel0 as dma::Instance>::LINES
        .ch
        .and_then(|line| line.nvic());
    let hits = CH0_HITS.load(Ordering::Relaxed);
    defmt::info!(
        "HWCHK-IRQ dma {=str} HPDMA3_Channel0 line={=u16} hits={=u32}",
        if passed && line.is_some() && hits == 1 {
            "PASS"
        } else {
            "FAIL"
        },
        line.map_or(u16::MAX, |irq| irq.0),
        hits
    );

    // The control: CC1 raises its request, but the channel listens for CC2's.
    // SAFETY: see the typed channel.
    let wrong = unsafe { HPDMA3_Channel1::steal() };
    // SAFETY: The MCU owns this DMA channel for the duration of the check.
    let mut wrong =
        unsafe { AnyDmaChannel::new_raw(wrong, consortium_hal_stm32mp2::dma::HwConfig, DmaIrqs) }
            .expect("HPDMA3 clock claim refused");
    wr(DIER, rd(DIER) | DIER_CC1DE);
    // SAFETY: `CCR1` is a TIM3 data register, and the channel only moves data
    // when request 97 fires, which nothing enables.
    let mut transfer =
        unsafe { wrong.write_peripheral(values, CCR1 as *mut u16, DmaRequest::new(REQUEST_CC2)) };
    let control = with_timeout(Duration::from_millis(50), &mut transfer).await;
    let saw_no_requests = if control.is_err() {
        // SAFETY: read-only access to the HPDMA3 channel held by `wrong`.
        let (ccr, ctr2, cbr1) =
            dma_snapshot(unsafe { DMA_Channel::from_ptr(HPDMA3_CH1 as *mut ()) });
        ccr & 1 != 0 && ctr2 as u8 == REQUEST_CC2 && cbr1 & 0xFFFF == size_of_val(values) as u32
    } else {
        false
    };
    drop(transfer);
    wr(DIER, rd(DIER) & !DIER_CC1DE);
    match control {
        Err(_) if saw_no_requests => defmt::info!(
            "HWCHK-DMA control PASS request={=u8} HPDMA3_Channel1 timed out",
            REQUEST_CC2
        ),
        Err(_) => defmt::error!("HWCHK-DMA control FAIL channel setup or remaining-byte readback"),
        Ok(result) => defmt::error!(
            "HWCHK-DMA control FAIL request={=u8} completed ok={=bool}",
            REQUEST_CC2,
            result.is_ok()
        ),
    }
    defmt::info!("HWCHK-DMA done typed_pass={=bool}", passed);
}
