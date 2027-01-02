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

//! An Embassy time driver over a down-counting reload timer (SUP-D5).
//!
//! A reload timer counts down from its reload value to zero, raises its interrupt as it
//! reaches zero, and reloads on the next clock. It has no compare register, so it is not
//! a timer an alarm can be set on; the Cortex-M SysTick is the one it exists for. A chip
//! HAL implements [`ReloadCounter`] on it, and [`ReloadTimeDriver`] does the rest once:
//!
//! - **Time** is the counter extended in software. Each lap (the cycles from one
//!   zero to the next) adds its length to a 64-bit cycle count, and the driver converts
//!   that to ticks with the exact ratio `tick_hz / clock_hz`, reduced once at start.
//!   Ticks always come from the total count, so rounding never accumulates, and an
//!   alarm's deadline rounds up to a cycle, so it never fires early. The counter clock
//!   need not be a multiple of the tick rate (the i.MX 93 M33 runs at a rate 24 MHz
//!   ticks do not divide, FRDM-IMX93, 2026-12-21). A lap starts as the counter reaches zero, so a counter
//!   value `v` in a lap of `n` cycles has run `(n - v) % n` cycles of it.
//! - **Alarms** are lap boundaries. The reload value only takes effect at the next
//!   reload, so an alarm after the current lap sets the length of the next one, which
//!   keeps time exact. An alarm inside the current lap cannot wait for it: the driver
//!   restarts the lap there and then, losing the few cycles between reading the counter
//!   and restarting it. That is the trade Zephyr's tickless `cortex_m_systick` driver
//!   makes too. If zero races a reload write, the active reload is unknown.
//!   Restarting from the observed boundary loses the cycles since that boundary
//!   but keeps subsequent samples on a known lap.
//! - **Idle**, the laps are as long as the counter allows, so the core wakes once per
//!   full lap: about every 42 ms for SysTick's 24 bits at 400 MHz.
//!
//! Two limits follow from a counter that flags only one pending wrap. The wrap interrupt
//! must run before a second lap ends, so critical sections must stay shorter than the
//! shortest lap, which the driver keeps at 50 µs or longer ([`MIN_LAP_US`]).
//!
//! Everything here is behind the `time-driver` feature, because it implements
//! `embassy_time_driver::Driver`.

use core::cell::RefCell;

use critical_section::{CriticalSection, Mutex};
use embassy_time_driver::Driver;
use embassy_time_queue_utils::Queue;

// Only diagnostic binaries opt into these hooks. They must be bounded,
// nonblocking and must never re-enter the time driver or log.
#[cfg(all(feature = "time-trace", target_os = "none"))]
unsafe extern "Rust" {
    safe fn __consortium_reload_irq();
    safe fn __consortium_queue_done();
    safe fn __consortium_rearm_done();
    safe fn __consortium_irq_tail();
    safe fn __consortium_alarm_programmed(waker: &core::task::Waker);
}

/// The shortest lap the driver programs, in microseconds.
pub const MIN_LAP_US: u32 = 50;

/// Cycles of the current lap within which the driver does not write the reload value,
/// to reduce the chance of racing a reload. A delayed write can still cross zero.
const GUARD: u32 = 64;

/// A down-counting reload timer such as the Cortex-M SysTick.
///
/// # Safety
///
/// The implementation must be the only code that touches the timer: the driver keeps
/// its time from the counter, the reload value and the wrap flag, and anything else
/// that reads the flag or writes the counter breaks it. [`take_wrap`](Self::take_wrap)
/// must report each count to zero exactly once, and [`restart`](Self::restart) must
/// start a lap at once without reporting a wrap.
pub unsafe trait ReloadCounter {
    /// The longest lap in counter cycles: the largest reload value plus one
    /// (`1 << 24` for SysTick).
    const MAX_LAP: u32;

    /// The counter, counting down from the reload value to zero.
    fn value(&self) -> u32;

    /// Whether the counter has reached zero since the last call, clearing the flag.
    fn take_wrap(&self) -> bool;

    /// Set the reload value the counter loads when it next leaves zero.
    fn set_reload(&self, reload: u32);

    /// Start a new lap now: the counter is at zero and loads the reload value on the
    /// next clock. No wrap is reported for it, and a pending wrap interrupt is cleared.
    fn restart(&self);

    /// Start counting with `reload`, starting a lap at once as [`restart`](Self::restart)
    /// does, and enable the wrap interrupt.
    fn start(&self, reload: u32);
}

/// The driver's bookkeeping, in counter cycles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Laps {
    /// Cycles from the start to the beginning of the current lap.
    origin: u64,
    /// Length of the current lap.
    lap: u32,
    /// Length programmed for the lap after it.
    next: u32,
}

/// The exact ratio between counter cycles and ticks, `tick_hz / clock_hz` reduced by
/// their greatest common divisor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Scale {
    /// Ticks per `cycles` counter cycles.
    ticks: u64,
    cycles: u64,
}

impl Scale {
    const IDENTITY: Self = Self {
        ticks: 1,
        cycles: 1,
    };

    fn new(tick_hz: u64, clock_hz: u64) -> Self {
        let g = gcd(tick_hz, clock_hz);
        Self {
            ticks: tick_hz / g,
            cycles: clock_hz / g,
        }
    }

    /// Whole ticks elapsed after `cycles` cycles (rounds down).
    fn ticks(self, cycles: u64) -> u64 {
        if self.ticks == 1 {
            return cycles / self.cycles;
        }
        match cycles.checked_mul(self.ticks) {
            Some(n) => n / self.cycles,
            None => saturate(u128::from(cycles) * u128::from(self.ticks) / u128::from(self.cycles)),
        }
    }

    /// The first cycle at which `ticks` ticks have elapsed (rounds up), saturating.
    fn cycles(self, ticks: u64) -> u64 {
        if self.ticks == 1 {
            return ticks.saturating_mul(self.cycles);
        }
        match ticks.checked_mul(self.cycles) {
            Some(n) => n.div_ceil(self.ticks),
            None => saturate(
                (u128::from(ticks) * u128::from(self.cycles)).div_ceil(u128::from(self.ticks)),
            ),
        }
    }
}

fn saturate(n: u128) -> u64 {
    u64::try_from(n).unwrap_or(u64::MAX)
}

const fn gcd(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

struct Inner<C> {
    counter: Option<C>,
    laps: Laps,
    /// Cycles to ticks.
    scale: Scale,
    /// Shortest lap the driver programs, in cycles.
    min_lap: u32,
    queue: Queue,
}

impl<C: ReloadCounter> Inner<C> {
    const fn new() -> Self {
        Self {
            counter: None,
            laps: Laps {
                origin: 0,
                lap: C::MAX_LAP,
                next: C::MAX_LAP,
            },
            scale: Scale::IDENTITY,
            min_lap: 1,
            queue: Queue::new(),
        }
    }

    fn begin(&mut self, counter: C, clock_hz: u32, tick_hz: u64) {
        assert!(
            clock_hz > 0,
            "time-driver counter clock is unknown or stopped"
        );
        assert!(tick_hz > 0, "time-driver tick rate is zero");
        assert!(self.counter.is_none(), "time driver initialized twice");
        self.scale = Scale::new(tick_hz, u64::from(clock_hz));
        self.min_lap = (clock_hz / (1_000_000 / MIN_LAP_US))
            .max(4 * GUARD)
            .min(C::MAX_LAP);
        self.laps = Laps {
            origin: 0,
            lap: C::MAX_LAP,
            next: C::MAX_LAP,
        };
        counter.start(C::MAX_LAP - 1);
        self.counter = Some(counter);
    }

    /// Account for a lap that ended.
    fn wrap(&mut self) {
        self.laps.origin += u64::from(self.laps.lap);
        self.laps.lap = self.laps.next;
    }

    /// Cycles since the start, accounting for any lap that ended. Also returns the
    /// counter value it read.
    fn sample(&mut self) -> (u64, u32) {
        let Some(counter) = self.counter.as_ref() else {
            return (0, 0);
        };
        let mut wrapped = counter.take_wrap();
        loop {
            if wrapped {
                self.wrap();
            }
            let counter = self.counter.as_ref().expect("checked above");
            let value = counter.value();
            // A lap that ended between the first flag read and the value read must be
            // accounted before the value is interpreted against it.
            if counter.take_wrap() {
                wrapped = true;
                continue;
            }
            let lap = self.laps.lap;
            let run = lap.wrapping_sub(value) % lap;
            return (self.laps.origin + u64::from(run), value);
        }
    }

    fn now_ticks(&mut self) -> u64 {
        self.scale.ticks(self.sample().0)
    }

    fn clamp(&self, cycles: u64) -> u32 {
        cycles.clamp(u64::from(self.min_lap), u64::from(C::MAX_LAP)) as u32
    }

    /// Arrange the next wake-up for an alarm at `at` ticks. `false` when it is already
    /// due.
    fn program(&mut self, at: u64) -> bool {
        if self.counter.is_none() {
            return false;
        }
        let at = self.scale.cycles(at);
        loop {
            let (now, value) = self.sample();
            if at <= now {
                return false;
            }
            let end = self.laps.origin + u64::from(self.laps.lap);
            let counter = self.counter.as_ref().expect("checked above");
            if at < end {
                // The current lap runs past the alarm: end it now.
                let lap = self.clamp(at - now);
                counter.set_reload(lap - 1);
                // Computing and writing the reload can be expensive when
                // executing from DDR. Charge that time to the outgoing lap.
                // If zero intervened, the alarm is due and the active reload
                // is ambiguous. Restart from the known boundary in that case.
                let remaining = counter.value();
                let wrapped = counter.take_wrap();
                counter.restart();
                let origin = if wrapped {
                    end
                } else if remaining == 0 {
                    self.laps.origin
                } else {
                    end - u64::from(remaining)
                };
                self.laps = Laps {
                    origin,
                    lap,
                    next: lap,
                };
                return at > origin;
            }
            if value != 0 && value >= GUARD {
                // The current lap already fires at an exact boundary.
                // Preload the idle lap while we dispatch that wake. Clamping
                // zero to min_lap here would retrigger during a slow ISR.
                let next = if at == end {
                    C::MAX_LAP
                } else {
                    self.clamp(at - end)
                };
                if next == self.laps.next {
                    return true;
                }
                counter.set_reload(next - 1);
                if counter.take_wrap() {
                    // Zero raced the write. We cannot tell which reload the
                    // counter latched. Start a known lap at the boundary and
                    // recheck a deadline there: restart clears the pending IRQ.
                    counter.restart();
                    self.laps = Laps {
                        origin: end,
                        lap: next,
                        next,
                    };
                    return at > end;
                }
                self.laps.next = next;
                return true;
            }
            // Too close to the reload to write it safely: let the lap end first.
        }
    }

    fn on_wrap(&mut self) {
        loop {
            let now = self.now_ticks();
            let next = self.queue.next_expiration(now);
            #[cfg(all(feature = "time-trace", target_os = "none"))]
            __consortium_queue_done();
            if self.program(next) {
                return;
            }
        }
    }

    fn schedule_wake(&mut self, at: u64, waker: &core::task::Waker) {
        if self.queue.schedule_wake(at, waker) {
            self.on_wrap();
            // Still under the scheduling critical section, before an IRQ can
            // preempt us. This also covers keeping an existing lap.
            #[cfg(all(feature = "time-trace", target_os = "none"))]
            __consortium_alarm_programmed(waker);
        }
    }
}

/// An Embassy time driver over a [`ReloadCounter`].
///
/// A chip HAL installs one as a `static` with `embassy_time_driver::time_driver_impl!`,
/// starts it with [`start`](Self::start) and calls [`on_interrupt`](Self::on_interrupt)
/// from the counter's interrupt.
pub struct ReloadTimeDriver<C> {
    inner: Mutex<RefCell<Inner<C>>>,
}

impl<C: ReloadCounter> ReloadTimeDriver<C> {
    /// A driver with no counter yet: time reads zero and alarms never fire until
    /// [`start`](Self::start).
    pub const fn new() -> Self {
        Self {
            inner: Mutex::new(RefCell::new(Inner::new())),
        }
    }

    /// Start the time base on `counter`, which counts at `clock_hz`.
    ///
    /// # Panics
    ///
    /// If `clock_hz` is zero, or the driver was already started.
    pub fn start(&self, counter: C, clock_hz: u32) {
        critical_section::with(|cs| {
            self.inner
                .borrow_ref_mut(cs)
                .begin(counter, clock_hz, embassy_time_driver::TICK_HZ);
        });
    }

    /// Handle the counter's wrap interrupt.
    pub fn on_interrupt(&self) {
        #[cfg(all(feature = "time-trace", target_os = "none"))]
        __consortium_reload_irq();
        critical_section::with(|cs| {
            self.with(cs, Inner::on_wrap);
            // SPI8 can preempt immediately on release. Record rearm first.
            #[cfg(all(feature = "time-trace", target_os = "none"))]
            __consortium_rearm_done();
        });
        #[cfg(all(feature = "time-trace", target_os = "none"))]
        __consortium_irq_tail();
    }

    fn with<R>(&self, cs: CriticalSection<'_>, f: impl FnOnce(&mut Inner<C>) -> R) -> R {
        f(&mut self.inner.borrow_ref_mut(cs))
    }
}

impl<C: ReloadCounter> Default for ReloadTimeDriver<C> {
    fn default() -> Self {
        Self::new()
    }
}

impl<C: ReloadCounter + Send + 'static> Driver for ReloadTimeDriver<C> {
    fn now(&self) -> u64 {
        critical_section::with(|cs| self.with(cs, Inner::now_ticks))
    }

    fn schedule_wake(&self, at: u64, waker: &core::task::Waker) {
        critical_section::with(|cs| self.with(cs, |inner| inner.schedule_wake(at, waker)));
    }
}

#[cfg(test)]
mod tests {
    extern crate std;

    use super::{GUARD, Inner, ReloadCounter};
    use std::cell::Cell;
    use std::rc::Rc;
    use std::vec::Vec;

    /// A SysTick model: a 24-bit down-counter that flags its count to zero and reloads
    /// on the clock after.
    #[derive(Default)]
    struct Model {
        value: Cell<u32>,
        reload: Cell<u32>,
        flag: Cell<bool>,
        running: Cell<bool>,
        /// Cycles since start.
        cycles: Cell<u64>,
        /// Cycles at each count to zero.
        wraps: std::cell::RefCell<Vec<u64>>,
        /// Cycles each `value` read costs, so samples move time along.
        read_cost: Cell<u32>,
        /// Time spent computing and issuing the next reload write.
        write_cost: Cell<u32>,
    }

    impl Model {
        fn tick(&self, n: u64) {
            for _ in 0..n {
                self.cycles.set(self.cycles.get() + 1);
                if !self.running.get() {
                    continue;
                }
                let v = self.value.get();
                if v == 0 {
                    self.value.set(self.reload.get());
                } else {
                    self.value.set(v - 1);
                    if v == 1 {
                        self.flag.set(true);
                        self.wraps.borrow_mut().push(self.cycles.get());
                    }
                }
            }
        }
    }

    #[derive(Clone, Default)]
    struct Fake(Rc<Model>);

    // SAFETY: the model is the only counter, and only the driver drives it.
    unsafe impl ReloadCounter for Fake {
        const MAX_LAP: u32 = 1 << 24;

        fn value(&self) -> u32 {
            let value = self.0.value.get();
            self.0.tick(u64::from(self.0.read_cost.get()));
            value
        }

        fn take_wrap(&self) -> bool {
            self.0.flag.replace(false)
        }

        fn set_reload(&self, reload: u32) {
            self.0.tick(u64::from(self.0.write_cost.get()));
            assert!(reload < Self::MAX_LAP);
            self.0.reload.set(reload);
        }

        fn restart(&self) {
            self.0.value.set(0);
            self.0.flag.set(false);
        }

        fn start(&self, reload: u32) {
            self.0.reload.set(reload);
            self.0.value.set(0);
            self.0.running.set(true);
        }
    }

    /// A driver at 64 MHz with 1 MHz ticks, as on a slow controller core.
    fn driver() -> (Inner<Fake>, Rc<Model>) {
        let fake = Fake::default();
        let model = fake.0.clone();
        model.read_cost.set(1);
        let mut inner = Inner::new();
        inner.begin(fake, 64_000_000, 1_000_000);
        (inner, model)
    }

    /// Run the model, calling the wrap handler on each count to zero as an interrupt
    /// with `latency` cycles would.
    fn run(inner: &mut Inner<Fake>, model: &Model, cycles: u64, latency: u64) {
        let end = model.cycles.get() + cycles;
        while model.cycles.get() < end {
            model.tick(1);
            if model.flag.get() {
                model.tick(latency);
                inner.on_wrap();
            }
        }
    }

    #[test]
    fn time_tracks_cycles_across_full_laps() {
        let (mut inner, model) = driver();
        let lap = u64::from(Fake::MAX_LAP);
        for _ in 0..3 {
            run(&mut inner, &model, lap + 12_345, 40);
            let cycles = model.cycles.get();
            assert_eq!(inner.now_ticks(), cycles / 64, "at {cycles} cycles");
            model.tick(64);
        }
    }

    #[test]
    fn time_is_monotonic_cycle_by_cycle_around_a_wrap() {
        let (mut inner, model) = driver();
        model.tick(u64::from(Fake::MAX_LAP) - 10);
        let mut last = 0;
        for _ in 0..40 {
            // No interrupt: the wrap is accounted by `now` reading the flag.
            let before = model.cycles.get();
            let (now, _) = inner.sample();
            assert!(now >= last, "{last} -> {now}");
            assert!((before..=before + 2).contains(&now), "{now} at {before}");
            last = now;
            model.tick(1);
        }
    }

    #[test]
    fn an_alarm_beyond_the_lap_sets_the_next_lap_exactly() {
        let (mut inner, model) = driver();
        model.tick(1_000);
        let at_ticks = u64::from(Fake::MAX_LAP) / 64 + 500;
        assert!(inner.program(at_ticks));
        run(&mut inner, &model, 3 * u64::from(Fake::MAX_LAP), 0);
        let wraps = model.wraps.borrow();
        assert_eq!(wraps[1], at_ticks * 64, "second wrap lands on the alarm");
        assert_eq!(inner.now_ticks(), model.cycles.get() / 64, "no time lost");
    }

    #[test]
    fn an_alarm_inside_the_lap_restarts_it() {
        let (mut inner, model) = driver();
        model.tick(500_000);
        let at_ticks = 500_000 / 64 + 1_000; // 1 ms ahead
        assert!(inner.program(at_ticks));
        run(&mut inner, &model, 200_000, 0);
        let wraps = model.wraps.borrow();
        let at = at_ticks * 64;
        assert!(
            wraps[0] >= at && wraps[0] < at + 64,
            "wrap at {} for an alarm at {at}",
            wraps[0]
        );
        // A restart loses at most the cycles between the counter read and the write.
        let lost = model.cycles.get() / 64 - inner.now_ticks();
        assert!(lost <= 1, "lost {lost} ticks");
    }

    #[test]
    fn a_past_alarm_is_due() {
        let (mut inner, model) = driver();
        model.tick(64_000);
        assert!(!inner.program(999));
        assert!(!inner.program(1_000));
        assert!(inner.program(1_001));
    }

    #[test]
    fn a_near_alarm_is_held_to_the_shortest_lap() {
        let (mut inner, model) = driver();
        model.tick(1_000);
        assert!(inner.program(1_000 / 64 + 1));
        assert_eq!(inner.laps.lap, inner.min_lap);
        assert_eq!(inner.min_lap, 64 * 50);
    }

    #[test]
    fn the_reload_is_not_written_next_to_a_reload() {
        let (mut inner, model) = driver();
        // Stop a few cycles before the count to zero, inside the guard.
        model.tick(u64::from(Fake::MAX_LAP) - u64::from(GUARD) / 2);
        let at_ticks = u64::from(Fake::MAX_LAP) * 2 / 64;
        assert!(inner.program(at_ticks));
        // It waited for the lap to end and programmed the one after it.
        assert_eq!(model.wraps.borrow().len(), 1);
        run(&mut inner, &model, 2 * u64::from(Fake::MAX_LAP), 0);
        assert_eq!(model.wraps.borrow()[1], at_ticks * 64);
    }

    #[test]
    fn wrap_during_reload_write_does_not_invent_a_short_lap() {
        let (mut inner, model) = driver();
        let end = u64::from(Fake::MAX_LAP);
        model.tick(end - u64::from(GUARD) - 1);
        model.write_cost.set(GUARD + 8);
        let deadline = end / 64 + 100;
        assert!(inner.program(deadline));
        // The old reload was latched before the write. Interpreting its
        // large current value against the new short lap corrupts time.
        assert_eq!(inner.now_ticks(), end / 64);
        run(&mut inner, &model, 6_500, 0);
        let wraps = model.wraps.borrow();
        assert_eq!(wraps.len(), 2);
        assert!((deadline * 64..deadline * 64 + 64).contains(&wraps[1]));
    }

    #[test]
    fn boundary_alarm_does_not_trigger_extra_interrupts_during_dispatch() {
        let (mut inner, model) = driver();
        let first = u64::from(Fake::MAX_LAP);
        let deadline = first + 5_000 * 64;
        model.tick(100);
        inner.schedule_wake(deadline / 64, core::task::Waker::noop());

        // An intermediate interrupt starts the final 5 ms lap. At the
        // deadline the DK spends over 50 us waking the task before rearming.
        model.tick(first + 20 - model.cycles.get());
        inner.on_wrap();
        model.tick(deadline + 20 - model.cycles.get());
        let now = inner.now_ticks();
        assert_eq!(now, deadline / 64);
        let next = inner.queue.next_expiration(now);
        assert_eq!(next, u64::MAX);
        model.tick(60 * 64);
        assert!(inner.program(next));
        model.tick(60 * 64);
        assert_eq!(&*model.wraps.borrow(), &[first, deadline]);
    }

    #[test]
    fn a_restart_clearing_a_pending_interrupt_reports_the_due_alarm() {
        for ticks_before_end in [0, 1] {
            let (mut inner, model) = driver();
            let end = u64::from(Fake::MAX_LAP);
            // Start with a non-idle reload so a boundary deadline still
            // needs a write, which can race the wrap under test.
            model.tick(100);
            assert!(inner.program(end / 64 + 500));
            model.tick(end - u64::from(GUARD) - 1 - model.cycles.get());
            model.write_cost.set(GUARD + 8);
            let deadline = end / 64 - ticks_before_end;
            assert!(!inner.program(deadline));
            assert_eq!(inner.now_ticks(), end / 64);
        }
    }

    #[test]
    fn restart_accounts_for_time_spent_programming_the_reload() {
        let (mut inner, model) = driver();
        model.tick(64_000);
        model.write_cost.set(640);
        assert!(inner.program(2_000));
        assert_eq!(inner.now_ticks(), model.cycles.get() / 64);
    }

    #[test]
    fn idle_laps_are_full_length() {
        let (mut inner, model) = driver();
        model.tick(1_000);
        assert!(inner.program(u64::MAX));
        assert_eq!(inner.laps.next, Fake::MAX_LAP);
    }

    /// Wakers queued through `schedule_wake` are woken at their deadline, not a lap
    /// later, whichever lap they fall in.
    #[test]
    fn queued_wakers_wake_on_time() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicU64, Ordering};
        use std::task::{Wake, Waker};

        struct At(std::rc::Rc<Model>, AtomicU64);
        impl Wake for At {
            fn wake(self: Arc<Self>) {
                self.1.store(self.0.cycles.get(), Ordering::Relaxed);
            }
        }
        // SAFETY: test only. The model is single-threaded; `Wake` needs `Send + Sync`.
        unsafe impl Send for At {}
        // SAFETY: as above.
        unsafe impl Sync for At {}

        let (mut inner, model) = driver();
        let mut wakers = Vec::new();
        for deadline in [300u64, 70_000, 400_000, 260_000] {
            let at = Arc::new(At(model.clone(), AtomicU64::new(0)));
            inner.schedule_wake(deadline, &Waker::from(at.clone()));
            wakers.push((deadline, at));
            model.tick(10);
        }
        run(&mut inner, &model, 30_000_000, 20);
        for (deadline, at) in wakers {
            let woke = at.1.load(Ordering::Relaxed);
            let due = deadline * 64;
            assert!(
                (due..due + 64 * 4).contains(&woke),
                "deadline {due} woke at {woke}"
            );
        }
    }

    /// The FRDM-IMX93's M33 at 250 MHz under 24 MHz ticks: 12 ticks per 125 cycles,
    /// a ratio no integer divider expresses (2026-12-21).
    fn uneven() -> (Inner<Fake>, Rc<Model>) {
        let fake = Fake::default();
        let model = fake.0.clone();
        model.read_cost.set(1);
        let mut inner = Inner::new();
        inner.begin(fake, 250_000_000, 24_000_000);
        (inner, model)
    }

    #[test]
    fn an_uneven_clock_reduces_to_an_exact_ratio() {
        let (inner, _) = uneven();
        assert_eq!((inner.scale.ticks, inner.scale.cycles), (12, 125));
        let (inner, _) = driver();
        assert_eq!((inner.scale.ticks, inner.scale.cycles), (1, 64));
    }

    #[test]
    fn an_uneven_clock_keeps_time_without_drift() {
        let (mut inner, model) = uneven();
        for _ in 0..3 {
            run(&mut inner, &model, u64::from(Fake::MAX_LAP) + 7_777, 40);
            let cycles = model.cycles.get();
            assert_eq!(inner.now_ticks(), cycles * 12 / 125, "at {cycles} cycles");
        }
    }

    #[test]
    fn an_uneven_alarm_never_wakes_early() {
        // 1 ms and its next three ticks (each a different remainder of 125 / 12),
        // inside the first lap, then one past several full laps.
        for at_ticks in [24_000u64, 24_001, 24_002, 24_003, 1_000_007] {
            let (mut inner, model) = uneven();
            model.tick(100);
            assert!(inner.program(at_ticks));
            let due = (at_ticks * 125).div_ceil(12);
            run(&mut inner, &model, due + 2_000 - model.cycles.get(), 0);
            // The last wrap is the alarm's; earlier ones are full idle laps. It lands
            // on the first cycle at which `at_ticks` have elapsed, give or take the
            // restart's read-and-write cost.
            let wrap = *model.wraps.borrow().last().unwrap();
            assert!(
                (due..due + 8).contains(&wrap),
                "{at_ticks}: due {due}, woke {wrap}"
            );
            assert!(wrap * 12 / 125 >= at_ticks);
        }
    }

    #[test]
    fn the_scale_saturates_instead_of_overflowing() {
        let scale = super::Scale::new(24_000_000, 250_000_000);
        assert_eq!(scale.cycles(u64::MAX), u64::MAX);
        assert_eq!(
            u128::from(scale.ticks(u64::MAX)),
            u128::from(u64::MAX) * 12 / 125
        );
        let identity = super::Scale::new(1_000_000, 64_000_000);
        assert_eq!(identity.cycles(u64::MAX), u64::MAX);
    }
}
