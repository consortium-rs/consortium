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

//! SUP-D runtime run on the STM32MP257F-DK, logged as graded `HIL D<n>` lines.
//!
//! Built only from `../../Consortium.toml`, whose generated module hands
//! out `EDGE_SENSE`. That manifest also puts the Embassy time
//! driver on SysTick and declares `[executor.fast]`. Runs after `init()` and
//! before the IPC stages:
//!
//! - `HIL D1` GPIO edges (SUP-D1): PF13 drives PF14 through a jumper. 100 toggles
//!   must complete 100 armed waits, alternately rising and falling. A wait with
//!   no edge must time out. An edge that arrives while no wait is armed must not
//!   complete the next wait.
//! - `HIL D2` interrupt executor (SUP-D2): a task on `executors::fast()` keeps
//!   running at its 2 ms period (at least half of 50 periods) while the thread-mode
//!   executor spins for 100 ms.
//! - No `HIL D3`: `uid::uid()` reads BSEC, which the DK's OP-TEE does not grant
//!   the M33. The access is an illegal access (IAC ID 177), and OP-TEE panics and
//!   resets the board before Linux drains the ring (2026-12-21). `run.sh` grades
//!   D3 only for a firmware that prints it.
//! - `HIL D4` SysTick time base (SUP-D5): 200 ms of Embassy time against the
//!   core's cycle counter (both count the core clock, so this checks the
//!   driver's lap arithmetic), and alarms from 60 µs to 100 ms, past a full
//!   SysTick lap, waking no earlier than asked and at most 1 ms late. SysTick is
//!   not a deadline timer, so wake latency is not graded. The application's
//!   `HIL R1` then grades the rate on Linux's clock.

use core::future::Future;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use core::task::Poll;

use consortium_hal_stm32mp2::gpio::{self, Input, Output, OutputMode};
use consortium_hal_stm32mp2::mode::Async;
use consortium_hal_stm32mp2::peripherals::PF14;
use consortium_hal_stm32mp2::systick;
use embassy_time::{Duration, Instant, Timer, with_timeout};

/// Toggles in D1; even, so the pad ends where it started.
const TOGGLES: u32 = 100;
/// How long D1 waits for one edge, and the latency it passes.
const EDGE_TIMEOUT: Duration = Duration::from_millis(5);
const EDGE_LATENCY_US: u64 = 1_000;
/// D2's task period, and how long thread mode spins while the task runs.
const FAST_PERIOD_US: u64 = 2_000;
const SPIN_MS: u64 = 100;
/// D4's alarms, in µs: the shortest lap, inside one lap, and past a full lap
/// (2^24 cycles is about 42 ms at 400 MHz).
const ALARMS_US: [u64; 6] = [60, 500, 5_000, 30_000, 45_000, 100_000];
/// How late a D4 alarm may wake. SysTick is a convenience time base, not a
/// deadline timer: the grade is never early and never a lap late (a lap is
/// 42 ms or more), and executor and interrupt latency are not graded.
const ALARM_SLACK_US: u64 = 1_000;

static FAST_TICKS: AtomicU32 = AtomicU32::new(0);
static TRACE_NEXT: AtomicBool = AtomicBool::new(false);
static FAST_STOP: AtomicBool = AtomicBool::new(false);

/// Run the stages; never returns early, so every stage prints its verdict.
pub async fn run(
    drive: gpio::Assigned<'static, OutputMode>,
    sense: gpio::Assigned<'static, gpio::InterruptMode<PF14>>,
) {
    defmt::info!("HIL D0 runtime run: SysTick time driver, executor fast, PF13->PF14 jumper");
    d1_edges(drive, sense).await;
    let dwt = enable_cycle_counter();
    d2_executor(dwt).await;
    d4_time_base(dwt).await;
    if dwt {
        crate::dwt_trace::probes().await;
    }
}

fn verdict(pass: bool) -> &'static str {
    if pass { "PASS" } else { "FAIL" }
}

/// Poll `wait` once, which arms its slot, then run `act` and wait for the edge.
/// `Err(true)` means the wait completed before `act` (a stale or spurious edge),
/// `Err(false)` that it timed out.
async fn edge_after<F: Future>(wait: F, act: impl FnOnce()) -> Result<u64, bool> {
    let mut wait = core::pin::pin!(wait);
    let early = core::future::poll_fn(|cx| Poll::Ready(wait.as_mut().poll(cx).is_ready())).await;
    if early {
        return Err(true);
    }
    let start = Instant::now();
    act();
    match with_timeout(EDGE_TIMEOUT, wait).await {
        Ok(_) => Ok(start.elapsed().as_micros()),
        Err(_) => Err(false),
    }
}

async fn d1_edges(
    drive: gpio::Assigned<'static, OutputMode>,
    sense: gpio::Assigned<'static, gpio::InterruptMode<PF14>>,
) {
    let mut drive = Output::new(drive);
    let mut sense: Input<'_, Async> = Input::new(sense, crate::Irqs);

    // The jumper: the input must follow the output both ways.
    drive.set_high();
    Timer::after_micros(20).await;
    let high = sense.is_high();
    drive.set_low();
    Timer::after_micros(20).await;
    let low = !sense.is_high();
    if !(high && low) {
        defmt::error!(
            "HIL D1 FAIL PF14 does not follow PF13 (high={=bool} low={=bool}): fit the jumper",
            high,
            low
        );
        return;
    }

    // One completed wait per toggle, alternately rising and falling.
    let (mut seen, mut order_ok, mut max_us) = (0u32, true, 0u64);
    for n in 0..TOGGLES {
        let rising = n % 2 == 0;
        match edge_after(sense.wait_for_any_edge(), || drive.toggle()).await {
            Ok(us) => {
                seen += 1;
                max_us = max_us.max(us);
                order_ok &= sense.is_high() == rising;
            }
            Err(early) => defmt::warn!(
                "HIL D1 toggle {=u32}: {=str}",
                n,
                if early {
                    "completed before the edge"
                } else {
                    "timed out"
                }
            ),
        }
    }
    let count_ok = seen == TOGGLES && order_ok && max_us <= EDGE_LATENCY_US;
    defmt::info!(
        "HIL D1 toggles seen={=u32}/{=u32} alternating={=bool} max_latency_us={=u64}",
        seen,
        TOGGLES,
        order_ok,
        max_us
    );

    // No edge: an armed wait must time out.
    let quiet = with_timeout(Duration::from_millis(20), sense.wait_for_any_edge())
        .await
        .is_err();
    defmt::info!("HIL D1 no edge, wait timed out={=bool}", quiet);

    // Cancel-safe: a wait dropped by its timeout, then an edge with nothing
    // armed, must leave the next wait pending until its own edge.
    let _ = with_timeout(Duration::from_millis(1), sense.wait_for_any_edge()).await;
    drive.toggle();
    Timer::after_micros(100).await;
    let stale = edge_after(sense.wait_for_any_edge(), || {}).await;
    let fresh = edge_after(sense.wait_for_any_edge(), || drive.toggle()).await;
    let cancel_ok = stale == Err(false) && fresh.is_ok();
    defmt::info!(
        "HIL D1 cancel: unarmed edge forgotten={=bool}, next edge seen={=bool}",
        stale == Err(false),
        fresh.is_ok()
    );

    // A level wait on the level already present completes at once.
    let level_ok = with_timeout(Duration::from_millis(1), sense.wait_for_low())
        .await
        .is_ok_and(|r| r.is_ok());
    defmt::info!(
        "HIL D1 {=str} {=u32} edges on PF14 from PF13, none spurious, cancel-safe, level wait={=bool}",
        verdict(count_ok && quiet && cancel_ok && level_ok),
        seen,
        level_ok
    );
}

#[embassy_executor::task]
async fn fast_ticker() {
    while !FAST_STOP.load(Ordering::Relaxed) {
        if TRACE_NEXT.load(Ordering::Relaxed) {
            TRACE_NEXT.store(false, Ordering::Relaxed);
            crate::dwt_trace::begin().await;
        }
        Timer::after_micros(FAST_PERIOD_US).await;
        FAST_TICKS.fetch_add(1, Ordering::Relaxed);
    }
}

async fn d2_executor(dwt: bool) {
    let spawner = crate::executors::fast();
    match fast_ticker() {
        Ok(token) => spawner.spawn(token),
        Err(_) => {
            defmt::error!("HIL D2 FAIL the fast task could not be spawned");
            return;
        }
    }
    // Let the task start, then keep thread mode busy without awaiting.
    Timer::after_millis(5).await;
    // Sample one fast-executor period while thread mode is spinning.
    TRACE_NEXT.store(dwt, Ordering::Relaxed);
    let before = FAST_TICKS.load(Ordering::Relaxed);
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(SPIN_MS) {}
    let during = FAST_TICKS.load(Ordering::Relaxed) - before;
    FAST_STOP.store(true, Ordering::Relaxed);
    if dwt {
        crate::dwt_trace::report("D2", FAST_PERIOD_US);
    }
    let expect = (SPIN_MS * 1_000 / FAST_PERIOD_US) as u32;
    // Half: each period also pays SysTick's wake latency, which is not graded.
    // An executor that does not preempt thread mode runs about zero.
    let pass = during * 2 >= expect && during <= expect + 1;
    defmt::info!(
        "HIL D2 {=str} executor fast on SPI8 ran {=u32}/{=u32} periods at {=u64} us while thread mode spun {=u64} ms",
        verdict(pass),
        during,
        expect,
        FAST_PERIOD_US,
        SPIN_MS
    );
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

async fn d4_time_base(dwt: bool) {
    let core_hz = systick::core_frequency();
    defmt::info!("HIL D4 SysTick counts the core clock at {=u32} Hz", core_hz);

    // Spin, rather than await, so the core stays awake: the cycle counter stops
    // in WFI. Both sides count the core clock, so they agree to well within 0.5%
    // unless the driver loses or double-counts a lap.
    let spin_ok = if dwt && core_hz != 0 {
        let cyc0 = cortex_m::peripheral::DWT::cycle_count();
        let start = Instant::now();
        let deadline = start + Duration::from_millis(200);
        while Instant::now() < deadline {}
        let embassy_us = start.elapsed().as_micros();
        let cycles = cortex_m::peripheral::DWT::cycle_count().wrapping_sub(cyc0);
        let core_us = u64::from(cycles) * 1_000_000 / u64::from(core_hz);
        let ok = core_us * 1000 >= embassy_us * 995 && core_us * 1000 <= embassy_us * 1005;
        defmt::info!(
            "HIL D4 200 ms spin: embassy_us={=u64} core_us={=u64} {=str}",
            embassy_us,
            core_us,
            verdict(ok)
        );
        ok
    } else {
        defmt::error!("HIL D4 no cycle counter or core clock to measure against");
        false
    };

    // Alarms: never early, never a lap late.
    let mut alarms_ok = true;
    for us in ALARMS_US {
        if dwt {
            crate::dwt_trace::begin().await;
        }
        let start = Instant::now();
        Timer::after_micros(us).await;
        let took = start.elapsed().as_micros();
        let ok = took >= us && took <= us + ALARM_SLACK_US;
        alarms_ok &= ok;
        if dwt {
            crate::dwt_trace::report("D4", us);
        }
        defmt::info!(
            "HIL D4 alarm after_us={=u64} took_us={=u64} {=str}",
            us,
            took,
            verdict(ok)
        );
    }
    defmt::info!(
        "HIL D4 {=str} SysTick time base: lap arithmetic and alarms (rate: see HIL R1)",
        verdict(spin_ok && alarms_ok)
    );
}
