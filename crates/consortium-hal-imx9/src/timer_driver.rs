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

//! Embassy time driver backed by an i.MX9 LPIT instance.
//!
//! Any LPIT instance can back the driver; select it by handing its peripheral
//! singleton to [`init_timer`] along with its functional clock [`Rate`].
//!
//! The LPIT has no prescaler, so it counts at its functional clock, which need
//! not be any `embassy-time` `tick-hz-*` rate (i.MX 93's LPIT1 counts at
//! 400/3 MHz). The driver therefore keeps time in LPIT counts and converts with
//! the exact ratio `TICK_HZ / rate`, reduced once at init: ticks are always
//! derived from the total count (so rounding never accumulates), and alarm
//! deadlines round *up* to a count (so an alarm never fires early).

use core::cell::{Cell, RefCell};
use core::sync::atomic::{AtomicPtr, AtomicU32, Ordering, compiler_fence};

use critical_section::{CriticalSection, Mutex};
use embassy_hal_internal::{Peri, PeripheralType};
use embassy_time_driver::{Driver, TICK_HZ};
use embassy_time_queue_utils::Queue;
use pac::peripherals::lpit::LPIT;

use crate::pac;

const PERIOD_CH: usize = 0;
const ALARM_CH: usize = 1;
const HALF_PERIOD: u64 = 0x8000_0000;
const LPIT_MCR_M_CEN: u32 = 1 << 0;
const LPIT_TCTRL_T_EN: u32 = 1 << 0;
const LPIT_TCTRL_MODE_PERIODIC: u32 = 0 << 2;
const LPIT_TCTRL_TSOI: u32 = 1 << 17;

/// An LPIT functional clock rate, `num / den` hertz.
///
/// Kept as a fraction because the rates an i.MX bus clock produces are often
/// not integers (`bus_aon_root` = 800 MHz / 2 / 3), and the driver's time base
/// is only as exact as this value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Rate {
    num: u32,
    den: u32,
}

impl Rate {
    /// An integral rate in hertz.
    pub const fn hz(hz: u32) -> Self {
        Self::ratio(hz, 1)
    }

    /// `num / den` hertz.
    ///
    /// # Panics
    ///
    /// Panics if either part is zero.
    pub const fn ratio(num: u32, den: u32) -> Self {
        assert!(num != 0 && den != 0, "LPIT rate must be non-zero");
        Self { num, den }
    }
}

/// `ticks = counts * tick / count`, the reduced form of `TICK_HZ / rate`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Scale {
    tick: u64,
    count: u64,
}

impl Scale {
    const fn new(tick_hz: u64, rate: Rate) -> Self {
        // TICK_HZ / (num / den) = TICK_HZ * den / num.
        let tick = tick_hz * rate.den as u64;
        let count = rate.num as u64;
        let g = gcd(tick, count);
        Self {
            tick: tick / g,
            count: count / g,
        }
    }

    /// Whole ticks elapsed after `counts` LPIT counts (rounds down).
    const fn ticks(self, counts: u64) -> u64 {
        match counts.checked_mul(self.tick) {
            Some(n) => n / self.count,
            None => saturate((counts as u128 * self.tick as u128) / self.count as u128),
        }
    }

    /// The first LPIT count at which `ticks` ticks have elapsed (rounds up).
    const fn counts(self, ticks: u64) -> u64 {
        match ticks.checked_mul(self.count) {
            Some(n) => n.div_ceil(self.tick),
            None => saturate((ticks as u128 * self.count as u128).div_ceil(self.tick as u128)),
        }
    }
}

const fn gcd(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

const fn saturate(value: u128) -> u64 {
    if value > u64::MAX as u128 {
        u64::MAX
    } else {
        value as u64
    }
}

struct AlarmState {
    timestamp: Cell<u64>,
}

// SAFETY: the `Cell` is only accessed through the driver's
// `critical_section::Mutex`, which serializes access across threads
// and interrupts, so moving an `AlarmState` between contexts is sound.
unsafe impl Send for AlarmState {}

impl AlarmState {
    const fn new() -> Self {
        Self {
            timestamp: Cell::new(u64::MAX),
        }
    }
}

pub struct LpitTimeDriver {
    base: AtomicPtr<()>,
    period: AtomicU32,
    // `Scale` halves, set once by `init` before `base` is published (thumbv8m
    // has no 64-bit atomics, and the reduced parts fit 32 bits; `init` checks).
    scale_tick: AtomicU32,
    scale_count: AtomicU32,
    alarm: Mutex<AlarmState>,
    queue: Mutex<RefCell<Queue>>,
}

static DRIVER: LpitTimeDriver = LpitTimeDriver {
    base: AtomicPtr::new(core::ptr::null_mut()),
    period: AtomicU32::new(0),
    scale_tick: AtomicU32::new(1),
    scale_count: AtomicU32::new(1),
    alarm: Mutex::new(AlarmState::new()),
    queue: Mutex::new(RefCell::new(Queue::new())),
};

/// The registered face of the LPIT driver: [`time_driver!`](crate::time_driver)
/// installs one as the global Embassy driver, and it forwards to the HAL's own
/// LPIT state. Registration is the firmware's (its generated code), as on
/// STM32MP2, so a core on its SysTick (SUP-D5) links no LPIT driver.
#[doc(hidden)]
pub struct Registered;

impl Driver for Registered {
    fn now(&self) -> u64 {
        DRIVER.now()
    }

    fn schedule_wake(&self, at: u64, waker: &core::task::Waker) {
        DRIVER.schedule_wake(at, waker);
    }
}

#[doc(hidden)]
pub use embassy_time_driver::time_driver_impl as __time_driver_impl;

/// Install the LPIT time driver as the global Embassy time driver.
///
/// Generated `init()` emits this beside [`bringup`] and the timer vector.
#[macro_export]
macro_rules! time_driver {
    ($driver:ident) => {
        $crate::timer_driver::__time_driver_impl!(
            static $driver: $crate::timer_driver::Registered = $crate::timer_driver::Registered
        );
    };
}

fn lpit() -> Option<LPIT> {
    let ptr = DRIVER.base.load(Ordering::Acquire);
    if ptr.is_null() {
        None
    } else {
        // SAFETY: `init_timer` installs the MMIO base for the selected LPIT instance.
        Some(unsafe { LPIT::from_ptr(ptr) })
    }
}

// LPIT timeout is `TVAL + 1` clock cycles, so a HALF_PERIOD-tick period needs
// TVAL = HALF_PERIOD - 1 and CVAL counts down from TVAL to 0.
const PERIOD_TVAL: u32 = (HALF_PERIOD - 1) as u32;

const fn calc_now(period: u32, elapsed: u32) -> u64 {
    ((period as u64) * HALF_PERIOD) + elapsed as u64
}

fn elapsed_in_period(r: LPIT) -> u32 {
    let remaining = r.CHANNEL_CVAL(PERIOD_CH).read().VAL();
    PERIOD_TVAL.saturating_sub(remaining)
}

const fn lpit_alarm_ticks(now: u64, timestamp: u64) -> Option<u32> {
    if timestamp <= now {
        None
    } else {
        let diff = timestamp - now;
        if diff > u32::MAX as u64 {
            Some(u32::MAX)
        } else {
            Some(diff as u32)
        }
    }
}

impl LpitTimeDriver {
    unsafe fn init(&'static self, base: *mut (), rate: Rate) {
        // The LPIT has no prescaler, so it counts at `rate` whatever the
        // embassy tick is; convert with the exact reduced ratio.
        let scale = Scale::new(TICK_HZ, rate);
        assert!(
            scale.tick <= u32::MAX as u64 && scale.count <= u32::MAX as u64,
            "TICK_HZ / LPIT rate does not reduce to a 32-bit ratio"
        );
        self.scale_tick.store(scale.tick as u32, Ordering::Relaxed);
        self.scale_count
            .store(scale.count as u32, Ordering::Relaxed);

        self.base.store(base, Ordering::Release);
        self.period.store(0, Ordering::Release);

        // SAFETY: Caller guarantees `base` is a valid LPIT register block for exclusive
        // timer-driver use.
        let r = unsafe { LPIT::from_ptr(base) };

        r.MCR().write_value(LPIT_MCR_M_CEN);
        r.CLRTEN().write_value((1 << PERIOD_CH) | (1 << ALARM_CH));
        r.MIER().write(|w| {
            w.set_TIE0(true);
            w.set_TIE1(false);
        });
        r.MSR().write(|w| {
            w.set_TIF0(true);
            w.set_TIF1(true);
        });
        r.CHANNEL_TVAL(PERIOD_CH).write_value(PERIOD_TVAL);
        r.CHANNEL_TCTRL(PERIOD_CH)
            .write_value(LPIT_TCTRL_T_EN | LPIT_TCTRL_MODE_PERIODIC);
        r.SETTEN().write_value(1 << PERIOD_CH);
    }

    fn scale(&self) -> Scale {
        Scale {
            tick: self.scale_tick.load(Ordering::Relaxed) as u64,
            count: self.scale_count.load(Ordering::Relaxed) as u64,
        }
    }

    fn set_alarm(&self, cs: CriticalSection, timestamp: u64) -> bool {
        let Some(r) = lpit() else {
            return false;
        };

        self.alarm.borrow(cs).timestamp.set(timestamp);

        // Work in LPIT counts: the deadline's first count, rounded up so the
        // alarm never fires before `timestamp`. `target <= now` is exactly
        // `timestamp <= self.now()`, since both round the same boundary.
        let now = self.now_counts();
        let target = self.scale().counts(timestamp);
        if target <= now {
            r.MIER().modify(|w| w.set_TIE1(false));
            r.CLRTEN().write_value(1 << ALARM_CH);
            self.alarm.borrow(cs).timestamp.set(u64::MAX);
            return false;
        }

        let ticks = lpit_alarm_ticks(now, target).unwrap_or(0);
        if ticks == u32::MAX {
            r.MIER().modify(|w| w.set_TIE1(false));
            r.CLRTEN().write_value(1 << ALARM_CH);
            return true;
        }

        r.CLRTEN().write_value(1 << ALARM_CH);
        r.MSR().write(|w| w.set_TIF1(true));
        // Timeout is TVAL + 1 cycles; `ticks >= 1`, so this fires at most one
        // tick late, never early. TSOI makes the channel one-shot; TSOT must
        // stay clear so the channel starts on SETTEN rather than waiting for
        // a hardware trigger that is never routed.
        r.CHANNEL_TVAL(ALARM_CH).write_value(ticks);
        r.CHANNEL_TCTRL(ALARM_CH)
            .write_value(LPIT_TCTRL_T_EN | LPIT_TCTRL_MODE_PERIODIC | LPIT_TCTRL_TSOI);
        r.MIER().modify(|w| w.set_TIE1(true));
        r.SETTEN().write_value(1 << ALARM_CH);

        true
    }

    fn trigger_alarm(&self, cs: CriticalSection) {
        let mut next = self
            .queue
            .borrow(cs)
            .borrow_mut()
            .next_expiration(self.now());
        while !self.set_alarm(cs, next) {
            next = self
                .queue
                .borrow(cs)
                .borrow_mut()
                .next_expiration(self.now());
        }
    }

    fn on_interrupt(&self) {
        let Some(r) = lpit() else {
            return;
        };

        critical_section::with(|cs| {
            let sr = r.MSR().read();
            let ier = r.MIER().read();

            if sr.TIF0() {
                self.period.fetch_add(1, Ordering::Relaxed);
                r.MSR().write(|w| w.set_TIF0(true));
                self.trigger_alarm(cs);
            }

            if sr.TIF1() && ier.TIE1() {
                r.MIER().modify(|w| w.set_TIE1(false));
                r.MSR().write(|w| w.set_TIF1(true));
                self.trigger_alarm(cs);
            }
        });
    }
}

impl LpitTimeDriver {
    /// LPIT counts since `init`, extended past the 32-bit counter.
    fn now_counts(&self) -> u64 {
        // The counter reloads at the end of each period, but `period` is only
        // incremented by the interrupt handler, so a wrap racing these reads
        // (or observed with interrupts masked) must be detected here or time
        // would jump backwards by a whole period.
        loop {
            let period = self.period.load(Ordering::Relaxed);
            compiler_fence(Ordering::Acquire);
            let Some(r) = lpit() else {
                return calc_now(period, 0);
            };
            let elapsed = elapsed_in_period(r);
            compiler_fence(Ordering::Acquire);
            let wrapped = r.MSR().read().TIF0();
            compiler_fence(Ordering::Acquire);
            if self.period.load(Ordering::Relaxed) != period {
                // The period interrupt ran mid-sequence; retry.
                continue;
            }
            return if wrapped {
                // Wrap not yet serviced: the counter has reloaded, so re-read
                // the post-wrap elapsed value and account the period here.
                calc_now(period + 1, elapsed_in_period(r))
            } else {
                calc_now(period, elapsed)
            };
        }
    }
}

impl Driver for LpitTimeDriver {
    fn now(&self) -> u64 {
        self.scale().ticks(self.now_counts())
    }

    fn schedule_wake(&self, at: u64, waker: &core::task::Waker) {
        critical_section::with(|cs| {
            let mut queue = self.queue.borrow(cs).borrow_mut();
            if queue.schedule_wake(at, waker) {
                let mut next = queue.next_expiration(self.now());
                while !self.set_alarm(cs, next) {
                    next = queue.next_expiration(self.now());
                }
            }
        });
    }
}

/// Crate-internal half of [`Instance`]: visible to the generated bindings that
/// implement it, sealed against downstream crates.
pub(crate) trait SealedInstance: crate::claim::Clocked {
    /// This instance's register block, at its database-resolved base.
    fn regs() -> LPIT;
}

::consortium_hal::lines! {
    /// Interrupt lines of an LPIT instance.
    pub struct Lines {
        /// This instance's interrupt line.
        irq,
    }
}

/// An LPIT instance that can back the Embassy time driver.
///
/// Implemented by the generated peripheral singletons; sealed so the base
/// address stays single-sourced from the chip database.
#[allow(private_bounds)]
pub trait Instance: SealedInstance + PeripheralType {
    /// Every interrupt line this instance raises toward this core.
    const LINES: Lines;
}

/// Bind a generated peripheral singleton to this driver. Invoked only by the
/// generated `peripherals` module.
macro_rules! impl_lpit {
    ($instance:ident, $base:expr, $lines:tt) => {
        ::consortium_hal::impl_signals!(crate, timer_driver, $instance, $lines);

        crate::claim::clocked!($instance);

        impl crate::timer_driver::SealedInstance for crate::peripherals::$instance {
            #[inline]
            fn regs() -> crate::pac::peripherals::lpit::LPIT {
                // SAFETY: `$base` is this instance's LPIT base as extracted
                // from the chip database, and the singleton this impl is keyed
                // to can be held by only one driver at a time.
                unsafe { crate::pac::peripherals::lpit::LPIT::from_ptr($base as *mut ()) }
            }
        }

        impl crate::timer_driver::Instance for crate::peripherals::$instance {
            const LINES: crate::timer_driver::Lines =
                ::consortium_hal::lines_value!(crate::timer_driver::Lines $lines);
        }
    };
}
pub(crate) use impl_lpit;

/// Initialize the global Embassy time driver from an LPIT peripheral singleton.
///
/// `rate` is the LPIT functional clock; any `embassy-time` tick rate works, the
/// driver converts between the two. The caller must also route and enable the
/// instance's interrupt to [`on_timer_interrupt`].
///
/// # Panics
///
/// Panics if `TICK_HZ / rate` does not reduce to a ratio of 32-bit integers.
pub fn init_timer<T: Instance>(
    peri: Peri<'static, T>,
    rate: Rate,
) -> Result<(), crate::claim::ClaimError> {
    // Owning the singleton for the program's lifetime is what makes the
    // driver's exclusive register access safe; it is consumed here.
    let _ = peri;
    // On i.MX 93 Linux has closed the gate of a peripheral no kernel driver
    // claims; the first register write would BusFault without this.
    core::mem::forget(crate::claim::enable::<T>()?);
    // SAFETY: `T::regs()` is the instance's database-resolved LPIT block, and
    // the consumed singleton guarantees nothing else drives it.
    unsafe { DRIVER.init(T::regs().as_ptr(), rate) };
    Ok(())
}

/// Handle the selected LPIT interrupt.
pub fn on_timer_interrupt() {
    DRIVER.on_interrupt();
}

/// Bring up the conventional i.MX9 Embassy time driver (LPIT1) and route its
/// interrupt line.
///
/// LPIT1's functional rate is [`Clocked::frequency`](crate::clock::Clocked):
/// read through CCM on i.MX 93, and taken from the installed
/// [`Clocks`](crate::clock::Clocks) snapshot on i.MX 95/952, where generated
/// `init()` reads BUSAON with `CLOCK_RATE_GET` before calling this (400/3 MHz on
/// the FRDM-IMX95's System Manager configuration). The driver uses NVIC
/// priority `0x80`. Any `embassy-time` `tick-hz-*` rate works; the driver
/// converts. On i.MX 95/952 the System Manager must leave LPIT1 clocked and
/// accessible to the CM7, since its root is shared and the M7 never gates it;
/// on i.MX 93 [`init_timer`] opens the LPIT1 gate itself (see [`crate::clock`]). The caller (the generated `init`) still owns the
/// `#[interrupt] fn LPIT1()` vector that forwards to [`on_timer_interrupt`]. Firmware
/// whose board clocks LPIT1 differently, or that manages its own time base,
/// should disable the generated time driver (`time_driver = false`) and call
/// [`init_timer`] directly instead.
///
/// Takes the LPIT1 singleton so the reservation is visible in the type system:
/// nothing else can build a driver over it afterwards.
///
/// # Panics
///
/// Panics if the instance has no NVIC line on this core, if LPIT1's rate is
/// unknown (on i.MX 95/952: no snapshot is installed, or it did not read
/// BUSAON), or if the tick rate and the LPIT1 rate do not reduce to a 32-bit
/// ratio.
pub fn bringup(lpit1: Peri<'static, crate::peripherals::LPIT1>) {
    let irq = consortium_core::log::unwrap!(
        <crate::peripherals::LPIT1 as Instance>::LINES
            .irq
            .and_then(|line| line.nvic()),
        "LPIT1 has no direct NVIC line on this core"
    );

    let rate = {
        use crate::clock::Clocked;
        let rate = consortium_core::log::unwrap!(
            crate::peripherals::LPIT1::frequency(),
            "cannot read the LPIT1 functional clock"
        );
        match (
            u32::try_from(rate.numerator),
            u32::try_from(rate.denominator),
        ) {
            (Ok(num), Ok(den)) => Rate::ratio(num, den),
            // Some fractional PLLs exceed the timer scaler's representation.
            // Keep the full fraction whenever it fits; otherwise use whole Hz.
            _ => Rate::hz(consortium_core::log::unwrap!(
                u32::try_from(rate.whole_hz()),
                "LPIT1 clock exceeds u32"
            )),
        }
    };
    init_timer(lpit1, rate).expect("LPIT1 clock claim refused");

    // SAFETY: `irq` is LPIT1's vector from the chip database; the handler
    // forwarding to the time driver is installed by the generated code.
    unsafe { crate::nvic::set_priority(irq, 0x80) };
    // SAFETY: see above; enabling the same reserved LPIT1 vector.
    unsafe { crate::nvic::enable(irq) };
}

#[cfg(test)]
mod tests {
    use super::{HALF_PERIOD, Rate, Scale, calc_now, lpit_alarm_ticks};

    #[test]
    fn imx93_bus_aon_reduces_to_a_small_ratio() {
        // 24 MHz ticks over 400/3 MHz counts: 72e6 / 4e8 = 9 / 50.
        let scale = Scale::new(24_000_000, Rate::ratio(400_000_000, 3));
        assert_eq!(scale, Scale { tick: 9, count: 50 });
        // 400e6 counts are exactly 3 s, i.e. 72e6 ticks.
        assert_eq!(scale.ticks(400_000_000), 3 * 24_000_000);
        assert_eq!(scale.counts(3 * 24_000_000), 400_000_000);
    }

    #[test]
    fn matching_rates_are_identity() {
        let scale = Scale::new(24_000_000, Rate::hz(24_000_000));
        assert_eq!(scale, Scale { tick: 1, count: 1 });
        assert_eq!(scale.ticks(12345), 12345);
        assert_eq!(scale.counts(12345), 12345);
    }

    #[test]
    fn ticks_round_down_and_counts_round_up() {
        let scale = Scale { tick: 9, count: 50 };
        // 6 counts = 1.08 ticks; tick 1 is first reached at count 6 (5.55..).
        assert_eq!(scale.ticks(5), 0);
        assert_eq!(scale.ticks(6), 1);
        assert_eq!(scale.counts(1), 6);
        // Round-tripping a deadline never lands before it.
        for t in 0..1000 {
            assert!(scale.ticks(scale.counts(t)) >= t);
        }
    }

    #[test]
    fn conversions_saturate_instead_of_overflowing() {
        let scale = Scale { tick: 9, count: 50 };
        assert_eq!(scale.counts(u64::MAX), u64::MAX);
        assert_eq!(scale.ticks(u64::MAX), (u64::MAX as u128 * 9 / 50) as u64);
    }

    #[test]
    fn calc_now_extends_half_periods() {
        assert_eq!(calc_now(0, 7), 7);
        assert_eq!(calc_now(1, 0), HALF_PERIOD);
        assert_eq!(calc_now(2, 3), HALF_PERIOD * 2 + 3);
    }

    #[test]
    fn alarm_ticks_reject_past_deadlines() {
        assert_eq!(lpit_alarm_ticks(10, 10), None);
        assert_eq!(lpit_alarm_ticks(10, 9), None);
    }

    #[test]
    fn alarm_ticks_program_near_deadlines() {
        assert_eq!(lpit_alarm_ticks(10, 11), Some(1));
        assert_eq!(lpit_alarm_ticks(10, 42), Some(32));
    }

    #[test]
    fn alarm_ticks_clamp_far_deadlines() {
        assert_eq!(
            lpit_alarm_ticks(10, 10 + u32::MAX as u64 + 1),
            Some(u32::MAX)
        );
    }
}
