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

//! STM32MP2 low-power timer (LPTIM).
//!
//! The v2 LPTIM block provides two PWM/capture channels, one-shot and
//! continuous counting, external trigger/counter/encoder modes, repetition,
//! interrupt-driven waits, and HPDMA capture/update streams. RCC, RIF,
//! low-power clock selection, and pin muxing remain application-owned.
//!
//! Select an instance by handing its peripheral singleton to
//! [`LowPowerTimer::new`]:
//!
//! ```ignore
//! let p = consortium_hal_stm32mp2::init();
//! let timer = LowPowerTimer::new_blocking(p.LPTIM1, 64_000_000);
//! ```

use core::convert::Infallible;
use core::future::Future;
use core::marker::PhantomData;
use core::pin::Pin;
#[cfg(target_has_atomic = "ptr")]
use core::sync::atomic::AtomicU32;
use core::sync::atomic::{AtomicBool, Ordering};
use core::task::{Context, Poll};

use embassy_hal_internal::Peri;
use embassy_sync::waitqueue::AtomicWaker;
use pac::peripherals::lptim::LPTIM;
#[cfg(not(target_has_atomic = "ptr"))]
use portable_atomic::AtomicU32;

use crate::hal::line::Line;
use crate::hal::mode::{Async, Blocking};
use crate::interrupt::typelevel::{Binding, Handler, InterruptSignal};
use crate::pac;

use crate::dma::{
    DmaChannel, DmaNode, ReadableRingBuffer, RingError, Transfer, WritableRingBuffer,
};

const CR_ENABLE: u32 = 1 << 0;
const CR_SNGSTRT: u32 = 1 << 1;
const CR_CNTSTRT: u32 = 1 << 2;
const CR_COUNTRST: u32 = 1 << 3;
const CR_RSTARE: u32 = 1 << 4;

// Write-completion flags in ISR (cleared by the same bits in ICR).
const ISR_CMP1OK: u32 = 1 << 3;
const ISR_ARROK: u32 = 1 << 4;
const ISR_REPOK: u32 = 1 << 8;
const ISR_CMP2OK: u32 = 1 << 19;
const ISR_DIEROK: u32 = 1 << 24;

/// Polls of a write-completion flag before giving up on it.
///
/// The flag takes a few LPTIM kernel clock cycles, about 100 us at a 32 kHz
/// LSE. If it never comes (the kernel clock is gated), carry on rather than
/// hang: the write is merely late or lost, as in upstream Embassy's
/// `dier_modify`.
const SYNC_POLLS: u32 = 100_000;

/// Write a register that the LPTIM synchronizes into its kernel clock domain,
/// then wait for its completion flag `ok`.
///
/// RM0457 and STM32CubeMP2: `ARR`, `RCR`, `CCRx`, and `DIER` take effect only
/// while `ENABLE` is set, and a second write before the flag is set has
/// unpredictable results. Callers guarantee `ENABLE`.
fn write_synced(regs: LPTIM, ok: u32, write: impl FnOnce()) {
    regs.ICR().write(|w| w.0 = ok);
    write();
    for _ in 0..SYNC_POLLS {
        if regs.ISR().read().0 & ok != 0 {
            return;
        }
    }
}

/// Modify `DIER` and wait for `DIEROK`. A write that changes nothing is
/// skipped, so it costs no wait. The timer must be enabled.
///
/// Task context only: every caller holds the timer mutably (or a transfer
/// borrowing it), which serializes the read-modify-write, and the interrupt
/// handler never writes `DIER` (see `State::on_interrupt`).
fn dier_modify(regs: LPTIM, f: impl FnOnce(u32) -> u32) {
    let old = regs.DIER().read().0;
    let new = f(old);
    if new != old {
        write_synced(regs, ISR_DIEROK, || regs.DIER().write(|w| w.0 = new));
    }
}

const DIER_CC1DE: u32 = 1 << 16;
const DIER_UEDE: u32 = 1 << 23;
const DIER_CC2DE: u32 = 1 << 25;

/// Capture/compare channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Channel {
    Ch1,
    Ch2,
}

impl Channel {
    const fn event(self) -> Event {
        match self {
            Self::Ch1 => Event::CaptureCompare1,
            Self::Ch2 => Event::CaptureCompare2,
        }
    }
}

mod sealed {
    pub trait LptimChannel {}
}

/// An LPTIM channel as a type, for the capture DMA paths whose request
/// depends on it.
pub trait LptimChannel: sealed::LptimChannel {
    /// The channel this marker stands for.
    const CHANNEL: Channel;
}

/// Marker for [`Channel::Ch1`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Ch1;
impl sealed::LptimChannel for Ch1 {}
impl LptimChannel for Ch1 {
    const CHANNEL: Channel = Channel::Ch1;
}

/// Marker for [`Channel::Ch2`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Ch2;
impl sealed::LptimChannel for Ch2 {}
impl LptimChannel for Ch2 {
    const CHANNEL: Channel = Channel::Ch2;
}

/// Counter event which may be awaited.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[repr(u8)]
pub enum Event {
    CaptureCompare1 = 0,
    AutoReloadMatch = 1,
    ExternalTrigger = 2,
    Update = 7,
    CaptureCompare2 = 9,
    OverCapture1 = 12,
    OverCapture2 = 13,
}

impl Event {
    const fn mask(self) -> u32 {
        1 << self as u8
    }
}

/// External trigger edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[repr(u8)]
pub enum TriggerEdge {
    Software = 0,
    Rising = 1,
    Falling = 2,
    Both = 3,
}

/// Capture/output polarity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[repr(u8)]
pub enum Edge {
    Rising = 0,
    Falling = 1,
    Both = 2,
}

/// PWM output polarity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Polarity {
    ActiveHigh,
    ActiveLow,
}

/// LPTIM configuration error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Error {
    FrequencyOutOfRange,
}

/// IRQ state dedicated to one LPTIM.
///
/// One `static` per instance is created by `impl_lptim` and reached through
/// the instance type, so callers never supply or name it.
pub struct State {
    waiting: AtomicBool,
    pending: AtomicU32,
    waker: AtomicWaker,
}

impl State {
    /// Create empty state suitable for a `static`.
    pub(crate) const fn new() -> Self {
        Self {
            waiting: AtomicBool::new(false),
            pending: AtomicU32::new(0),
            waker: AtomicWaker::new(),
        }
    }

    /// Handle the global interrupt of the LPTIM at `regs`.
    ///
    /// Latches and clears the enabled flags, then masks this instance's NVIC
    /// line (`irq`), so each wait gets one interrupt. [`LowPowerTimer::wait_event`]
    /// unmasks it again.
    ///
    /// The source is masked at the NVIC rather than in `DIER`, because `DIER` is
    /// a synchronized register: a write must wait for `DIEROK`, and a second
    /// write before then has unpredictable results. Writing it here would let
    /// the vector interleave with a task-side [`dier_modify`] (losing one of the
    /// two updates, or overlapping their synchronization) and would spin for
    /// several kernel-clock cycles inside the interrupt. NVIC set/clear-enable
    /// writes are single and unsynchronized. Leaving the source unmasked
    /// instead would let a fast-recurring event (a short period, a high-rate
    /// capture input) tail-chain this handler and starve the task that
    /// disables it.
    ///
    /// The line is masked only when something was latched, so a stale pend
    /// with nothing enabled cannot mask the line under the next wait.
    fn on_interrupt(&self, regs: LPTIM, line: Option<Line>) {
        let pending = regs.ISR().read().0 & regs.DIER().read().0 & 0x0000_ffff;
        if pending != 0 {
            self.pending.fetch_or(pending, Ordering::AcqRel);
            regs.ICR().write(|w| w.0 = pending);
            if let Some(line) = line {
                crate::interrupt::disable_line(line);
            }
            self.waker.wake();
        }
    }
}

/// Platform-owned hardware configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct HwConfig;

/// Crate-internal half of [`Instance`]: visible to the generated bindings that
/// implement it, sealed against downstream crates.
pub(crate) trait SealedInstance {
    /// This instance's register block, at its database-resolved base.
    fn regs() -> LPTIM;
    /// This instance's dedicated interrupt state.
    fn state() -> &'static State;
}

::consortium_hal::lines! {
    /// Interrupt lines of an LPTIM instance.
    pub struct Lines {
        /// This instance's interrupt line.
        irq,
    }
}

/// An LPTIM the [`LowPowerTimer`] driver can drive.
///
/// Implemented by the generated peripheral singletons; sealed so the base
/// address and interrupt state stay single-sourced from the chip database.
#[allow(private_bounds)]
pub trait Instance:
    SealedInstance
    + crate::rcc::Clocked
    + crate::rif::Peripheral
    + consortium_hal::Instance<Hw = HwConfig>
{
    /// Every interrupt line this instance raises toward this core.
    const LINES: Lines;
}

/// Bind a generated peripheral singleton to this driver. Invoked only by the
/// generated `peripherals` module.
macro_rules! impl_lptim {
    ($instance:ident, $base:expr, $lines:tt) => {
        ::consortium_hal::impl_signals!(crate, lptim, $instance, $lines);

        impl crate::lptim::SealedInstance for crate::peripherals::$instance {
            #[inline]
            fn regs() -> crate::pac::peripherals::lptim::LPTIM {
                // SAFETY: `$base` is this instance's LPTIM base as extracted
                // from the chip database, and the singleton this impl is keyed
                // to can be held by only one driver at a time.
                unsafe { crate::pac::peripherals::lptim::LPTIM::from_ptr($base as *mut ()) }
            }

            #[inline]
            fn state() -> &'static crate::lptim::State {
                static STATE: crate::lptim::State = crate::lptim::State::new();
                &STATE
            }
        }

        impl ::consortium_hal::Instance for crate::peripherals::$instance {
            type Hw = crate::lptim::HwConfig;
        }

        impl crate::lptim::Instance for crate::peripherals::$instance {
            const LINES: crate::lptim::Lines =
                ::consortium_hal::lines_value!(crate::lptim::Lines $lines);
        }
    };
}
pub(crate) use impl_lptim;

crate::dma::dma_trait!(
    /// A DMA channel that can serve `T`'s input-capture request for channel
    /// `C`. LPTIM5 raises none, so no channel serves it.
    Dma,
    C: LptimChannel
);
crate::dma::dma_trait!(
    /// A DMA channel that can serve `T`'s update-event request, which drives
    /// compare-value streams.
    UpdateDma
);

/// Handler for the LPTIM interrupt of instance `T`.
pub struct InterruptHandler<T>(PhantomData<T>);

// Only the line generated for T can bind this handler.
impl<T: Instance + InterruptSignal<signal::irq>> Handler<T::Interrupt> for InterruptHandler<T> {
    unsafe fn on_interrupt() {
        let state = T::state();
        if state.waiting.load(Ordering::Acquire) {
            state.on_interrupt(T::regs(), T::LINES.irq);
        }
    }
}

/// Low-level LPTIM driver over instance `T`.
pub struct LowPowerTimer<'d, T, M> {
    regs: LPTIM,
    clock_hz: u32,
    state: &'static State,
    line: Option<Line>,
    /// Counting continuously, so a configuration change that has to disable
    /// the timer restarts it.
    continuous: bool,
    /// The RCC gate, released after [`Drop`] has stopped the timer. `None`
    /// only for fake-register tests.
    _claim: Option<crate::claim::Claim>,
    _instance: PhantomData<(&'d mut T, M)>,
}

impl<'d, T: Instance> LowPowerTimer<'d, T, Blocking> {
    /// Configure a timer for polling, claiming its RCC gate. The platform sets
    /// its kernel clock.
    pub fn new_blocking(
        peri: impl crate::IntoAssigned<Assigned = crate::Assigned<'d, T>>,
    ) -> Result<Self, crate::claim::ClaimError>
    where
        T: 'd,
    {
        crate::claim::check::<T>()?;
        let peri = peri.into_assigned();
        let (peri, _) = peri.into_parts();
        // SAFETY: Assigned proves this singleton's platform configuration.
        unsafe { Self::new_blocking_raw(peri, T::frequency()) }
    }

    /// Initialize with a raw singleton and explicit hardware settings.
    ///
    /// # Safety
    ///
    /// The singleton must have its platform access grants, clock, and resources
    /// configured for the supplied kernel rate.
    pub unsafe fn new_blocking_raw(
        peri: Peri<'d, T>,
        clock_hz: u32,
    ) -> Result<Self, crate::claim::ClaimError> {
        Self::new_inner(peri, clock_hz, None)
    }
}

impl<'d, T: Instance + InterruptSignal<signal::irq>> LowPowerTimer<'d, T, Async> {
    /// Configure a timer for interrupt-driven waits and enable its bound line.
    ///
    /// ```no_run
    /// use consortium_hal_stm32mp2::{Assigned, bind_interrupts, peripherals::LPTIM1};
    /// use consortium_hal_stm32mp2::lptim::{LowPowerTimer, InterruptHandler};
    ///
    /// bind_interrupts!(struct Irqs {
    ///     LPTIM1 => InterruptHandler<LPTIM1>;
    /// });
    ///
    /// fn rebuild(mut peri: Assigned<'_, LPTIM1>) {
    ///     drop(LowPowerTimer::new(peri.reborrow(), Irqs));
    ///     let _timer = LowPowerTimer::new_blocking(peri);
    /// }
    /// ```
    ///
    /// ```compile_fail,E0597
    /// use consortium_hal_stm32mp2::Assigned;
    /// use consortium_hal_stm32mp2::peripherals::LPTIM1;
    /// use consortium_hal_stm32mp2::lptim::{LowPowerTimer};
    ///
    /// fn escape(mut peri: Assigned<'_, LPTIM1>) {
    ///     let timer = {
    ///         let mut local = peri.reborrow();
    ///         LowPowerTimer::new_blocking(local.reborrow())
    ///     };
    ///     drop(timer);
    /// }
    /// ```
    pub fn new(
        peri: impl crate::IntoAssigned<Assigned = crate::Assigned<'d, T>>,
        irqs: impl Binding<T::Interrupt, InterruptHandler<T>>,
    ) -> Result<Self, crate::claim::ClaimError>
    where
        T: 'd,
    {
        crate::claim::check::<T>()?;
        let peri = peri.into_assigned();
        let (peri, _) = peri.into_parts();
        // SAFETY: Assigned proves this singleton's platform configuration.
        unsafe { Self::new_raw(peri, irqs, T::frequency()) }
    }

    /// Initialize with a raw singleton and explicit hardware settings.
    ///
    /// # Safety
    ///
    /// The singleton must have its platform access grants, clock, and resources
    /// configured for the supplied kernel rate.
    pub unsafe fn new_raw(
        peri: Peri<'d, T>,
        _irqs: impl Binding<T::Interrupt, InterruptHandler<T>>,
        clock_hz: u32,
    ) -> Result<Self, crate::claim::ClaimError> {
        let timer = Self::new_inner(peri, clock_hz, Some(T::LINE))?;
        // SAFETY: the binding proves the vector calls this timer's handler.
        unsafe { crate::interrupt::enable_line(T::LINE) };
        Ok(timer)
    }
}

impl<'d, T: Instance, M> LowPowerTimer<'d, T, M> {
    fn new_inner(
        _peri: Peri<'d, T>,
        clock_hz: u32,
        line: Option<Line>,
    ) -> Result<Self, crate::claim::ClaimError> {
        assert!(clock_hz > 0);
        let claim = crate::claim::enable::<T>()?;
        let mut timer = Self::over(T::regs(), clock_hz, T::state(), line);
        timer._claim = Some(claim);
        Ok(timer)
    }
}

impl<'d, T, M> LowPowerTimer<'d, T, M> {
    /// Build a timer over a register block: the singleton's in
    /// [`LowPowerTimer::new`], or a plain array standing in for the LPTIM in
    /// tests.
    fn over(regs: LPTIM, clock_hz: u32, state: &'static State, line: Option<Line>) -> Self {
        assert!(clock_hz > 0);
        // DIER is written while enabled, CFGR and CCMR1 while disabled.
        regs.CR().write(|w| w.0 = CR_ENABLE);
        dier_modify(regs, |_| 0);
        regs.CR().write(|w| w.0 = 0);
        regs.ICR().write(|w| w.0 = 0x01ff_ffff);
        regs.CFGR().write(|w| w.0 = 0);
        regs.CCMR1().write(|w| w.0 = 0);
        regs.CR().write(|w| w.0 = CR_ENABLE);
        Self {
            regs,
            clock_hz,
            state,
            line,
            continuous: false,
            _claim: None,
            _instance: PhantomData,
        }
    }

    /// Apply a change to `CFGR`, `CFGR2`, or the `CCMR1` mode/polarity fields,
    /// which RM0457 allows only while `ENABLE` is clear.
    ///
    /// An enabled timer is disabled for the change, which resets its counter,
    /// then re-enabled, and restarted if it was counting continuously.
    fn while_disabled(&mut self, f: impl FnOnce(LPTIM)) {
        let enabled = self.is_enabled();
        if enabled {
            self.regs.CR().write(|w| w.0 = 0);
        }
        f(self.regs);
        if enabled {
            self.regs.CR().write(|w| w.0 = CR_ENABLE);
            if self.continuous {
                self.regs.CR().modify(|w| w.0 |= CR_CNTSTRT);
            }
        }
    }

    /// Write `ARR`, `RCR`, or `CCRx`, which take effect only while `ENABLE` is
    /// set, and wait for the matching completion flag `ok`. A disabled timer is
    /// enabled for the write only.
    fn while_enabled(&mut self, ok: u32, write: impl FnOnce(LPTIM)) {
        let enabled = self.is_enabled();
        if !enabled {
            self.regs.CR().write(|w| w.0 = CR_ENABLE);
        }
        let regs = self.regs;
        write_synced(regs, ok, || write(regs));
        if !enabled {
            self.regs.CR().write(|w| w.0 = 0);
        }
    }

    /// Enable the peripheral.
    pub fn enable(&mut self) {
        self.regs.CR().modify(|w| w.0 |= CR_ENABLE);
    }

    /// Stop and disable the peripheral.
    pub fn disable(&mut self) {
        self.continuous = false;
        self.regs.CR().write(|w| w.0 = 0);
    }

    /// Whether the peripheral is enabled.
    pub fn is_enabled(&self) -> bool {
        self.regs.CR().read().0 & CR_ENABLE != 0
    }

    /// Start continuous counting.
    pub fn start_continuous(&mut self) {
        self.enable();
        self.continuous = true;
        self.regs.CR().modify(|w| w.0 |= CR_CNTSTRT);
    }

    /// Start one-shot counting.
    pub fn start_single(&mut self) {
        self.enable();
        self.continuous = false;
        self.regs.CR().modify(|w| w.0 |= CR_SNGSTRT);
    }

    /// Reset the counter.
    pub fn reset_counter(&mut self) {
        self.regs.CR().modify(|w| w.0 |= CR_COUNTRST);
    }

    /// Reset the counter after each counter-register read.
    pub fn set_reset_after_read(&mut self, enabled: bool) {
        self.regs.CR().modify(|w| {
            if enabled {
                w.0 |= CR_RSTARE;
            } else {
                w.0 &= !CR_RSTARE;
            }
        });
    }

    /// Current counter value.
    pub fn counter(&self) -> u16 {
        self.regs.CNT().read().CNT()
    }

    /// Program raw prescaler and autoreload values.
    pub fn set_period(&mut self, prescaler_log2: u8, autoreload: u16) {
        assert!(prescaler_log2 <= 7);
        self.while_disabled(|r| r.CFGR().modify(|w| w.set_PRESC(prescaler_log2)));
        self.while_enabled(ISR_ARROK, |r| r.ARR().write(|w| w.set_ARR(autoreload)));
    }

    /// Program the counter overflow frequency.
    pub fn set_frequency(&mut self, frequency_hz: u32) -> Result<(), Error> {
        let (prescaler, autoreload) = compute_period(self.clock_hz, frequency_hz)?;
        self.set_period(prescaler, autoreload);
        Ok(())
    }

    /// Autoreload value.
    pub fn autoreload(&self) -> u16 {
        self.regs.ARR().read().ARR()
    }

    /// Repetition count (`0` means every period).
    pub fn set_repetition(&mut self, repetitions: u8) {
        self.while_enabled(ISR_REPOK, |r| r.RCR().write(|w| w.set_REP(repetitions)));
    }

    /// Configure external-trigger start.
    pub fn configure_trigger(&mut self, source: u8, edge: TriggerEdge, filter: u8) {
        assert!(source <= 7 && filter <= 3);
        self.while_disabled(|r| {
            r.CFGR().modify(|w| {
                w.set_TRIGSEL(source);
                w.set_TRIGEN(edge as u8);
                w.set_TRGFLT(filter);
            })
        });
    }

    /// Enable timeout mode.
    pub fn set_timeout_mode(&mut self, enabled: bool) {
        self.while_disabled(|r| r.CFGR().modify(|w| w.set_TIMOUT(enabled)));
    }

    /// Count external clock edges instead of the internal kernel clock.
    pub fn configure_external_counter(&mut self, polarity: Edge, filter: u8) {
        assert!(filter <= 3);
        self.while_disabled(|r| {
            r.CFGR().modify(|w| {
                w.set_CKSEL(true);
                w.set_CKPOL(polarity as u8);
                w.set_CKFLT(filter);
                w.set_COUNTMODE(true);
                w.set_ENC(false);
            })
        });
    }

    /// Enable quadrature encoder mode.
    pub fn configure_encoder(&mut self, filter: u8) {
        assert!(filter <= 3);
        self.while_disabled(|r| {
            r.CFGR().modify(|w| {
                w.set_CKSEL(true);
                w.set_CKFLT(filter);
                w.set_COUNTMODE(true);
                w.set_ENC(true);
            })
        });
    }

    /// Return to internal-clock timer mode.
    pub fn configure_internal_clock(&mut self) {
        self.while_disabled(|r| {
            r.CFGR().modify(|w| {
                w.set_CKSEL(false);
                w.set_COUNTMODE(false);
                w.set_ENC(false);
            })
        });
    }

    /// Consume the timer into two-channel PWM mode.
    pub fn into_pwm(mut self, frequency_hz: u32) -> Result<Pwm<'d, T, M>, Error> {
        let (prescaler, autoreload) = compute_period(self.clock_hz, frequency_hz)?;
        self.while_disabled(|r| {
            r.CFGR().modify(|w| {
                w.set_PRESC(prescaler);
                w.set_WAVE(false);
                w.set_PRELOAD(true);
            });
            r.CCMR1().modify(|w| {
                w.set_CC1SEL(false);
                w.set_CC2SEL(false);
            });
        });
        self.while_enabled(ISR_ARROK, |r| r.ARR().write(|w| w.set_ARR(autoreload)));
        self.start_continuous();
        Ok(Pwm { timer: self })
    }

    /// Consume the timer into input-capture mode.
    pub fn into_input_capture(mut self) -> InputCapture<'d, T, M> {
        self.set_period(0, u16::MAX);
        self.start_continuous();
        InputCapture { timer: self }
    }

    fn disable_event(&mut self, event: Event) {
        self.state.waiting.store(false, Ordering::Release);
        dier_modify(self.regs, |dier| dier & !event.mask());
    }
}

impl<'d, T> LowPowerTimer<'d, T, Async> {
    /// Wait asynchronously for a timer event.
    pub fn wait_event(&mut self, event: Event) -> WaitEvent<'_, 'd, T> {
        let mask = event.mask();
        self.state.pending.fetch_and(!mask, Ordering::AcqRel);
        self.regs.ICR().write(|w| w.0 = mask);
        self.state.waiting.store(true, Ordering::Release);
        if let Some(line) = self.line {
            // SAFETY: construction proved the binding. The previous wait
            // may have masked the line; the event is still disabled in DIER.
            unsafe { crate::interrupt::enable_line(line) };
        }
        dier_modify(self.regs, |dier| dier | mask);
        WaitEvent {
            timer: self,
            event,
            complete: false,
        }
    }
}

impl<T, M> Drop for LowPowerTimer<'_, T, M> {
    fn drop(&mut self) {
        self.state.waiting.store(false, Ordering::Release);
        if self.is_enabled() {
            dier_modify(self.regs, |_| 0);
        }
        self.disable();
        self.regs.ICR().write(|w| w.0 = 0x01ff_ffff);
        self.state.pending.store(0, Ordering::Release);
        if let Some(line) = self.line {
            crate::interrupt::disable_line(line);
        }
    }
}

/// Future returned by [`LowPowerTimer::wait_event`].
pub struct WaitEvent<'a, 'd, T> {
    timer: &'a mut LowPowerTimer<'d, T, Async>,
    event: Event,
    complete: bool,
}

impl<T> Future for WaitEvent<'_, '_, T> {
    type Output = ();

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        let event = self.event;
        let mask = event.mask();
        if self.timer.state.pending.fetch_and(!mask, Ordering::AcqRel) & mask != 0
            || self.timer.regs.ISR().read().0 & mask != 0
        {
            self.timer.regs.ICR().write(|w| w.0 = mask);
            self.timer.disable_event(event);
            self.complete = true;
            return Poll::Ready(());
        }
        self.timer.state.waker.register(cx.waker());
        if self.timer.state.pending.fetch_and(!mask, Ordering::AcqRel) & mask != 0 {
            self.timer.disable_event(event);
            self.complete = true;
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    }
}

impl<T> Drop for WaitEvent<'_, '_, T> {
    fn drop(&mut self) {
        if !self.complete {
            self.timer.disable_event(self.event);
        }
    }
}

/// Two-channel LPTIM PWM.
pub struct Pwm<'d, T, M> {
    timer: LowPowerTimer<'d, T, M>,
}

impl<'d, T, M> Pwm<'d, T, M> {
    /// Maximum duty value.
    pub fn max_duty_cycle(&self) -> u16 {
        self.timer.autoreload().saturating_add(1)
    }

    /// Change PWM frequency.
    pub fn set_frequency(&mut self, frequency_hz: u32) -> Result<(), Error> {
        self.timer.set_frequency(frequency_hz)
    }

    /// Enable a PWM channel.
    pub fn enable(&mut self, channel: Channel) {
        self.timer.regs.CCMR1().modify(|w| match channel {
            Channel::Ch1 => w.set_CC1E(true),
            Channel::Ch2 => w.set_CC2E(true),
        });
    }

    /// Disable a PWM channel.
    pub fn disable(&mut self, channel: Channel) {
        self.timer.regs.CCMR1().modify(|w| match channel {
            Channel::Ch1 => w.set_CC1E(false),
            Channel::Ch2 => w.set_CC2E(false),
        });
    }

    /// Select output polarity.
    pub fn set_polarity(&mut self, channel: Channel, polarity: Polarity) {
        let value = u8::from(matches!(polarity, Polarity::ActiveLow));
        self.timer.while_disabled(|r| {
            r.CCMR1().modify(|w| match channel {
                Channel::Ch1 => w.set_CC1P(value),
                Channel::Ch2 => w.set_CC2P(value),
            })
        });
    }

    /// Set a raw duty value, clamped to the period.
    pub fn set_duty_cycle(&mut self, channel: Channel, duty: u16) {
        let duty = duty.min(self.max_duty_cycle());
        match channel {
            Channel::Ch1 => self
                .timer
                .while_enabled(ISR_CMP1OK, |r| r.CCR1().write(|w| w.set_CCR1(duty))),
            Channel::Ch2 => self
                .timer
                .while_enabled(ISR_CMP2OK, |r| r.CCR2().write(|w| w.set_CCR2(duty))),
        }
    }

    /// Read a channel duty value.
    pub fn duty_cycle(&self, channel: Channel) -> u16 {
        match channel {
            Channel::Ch1 => self.timer.regs.CCR1().read().CCR1(),
            Channel::Ch2 => self.timer.regs.CCR2().read().CCR2(),
        }
    }

    /// Borrow one output channel for `embedded-hal` PWM control.
    pub fn channel(&mut self, channel: Channel) -> PwmChannel<'_, 'd, T, M> {
        PwmChannel { pwm: self, channel }
    }

    /// Stop PWM and recover the low-power timer.
    pub fn free(mut self) -> LowPowerTimer<'d, T, M> {
        self.timer.disable();
        self.timer
    }

    /// Construct an update-event-driven circular duty stream.
    ///
    /// The update event paces both channels, so `channel` stays a runtime
    /// choice; `dma` must serve `T`'s update request.
    pub fn into_ring_buffered_channel<'a, D: UpdateDma<T>>(
        self,
        channel: Channel,
        dma: &'a mut DmaChannel<'_, D, Async>,
        buffer: &'a mut [u16],
        node: &'a mut DmaNode,
    ) -> RingBufferedPwm<'a, 'd, T, M> {
        let destination = compare_ptr(self.timer.regs, channel);
        // SAFETY: CCR is updated from memory on this LPTIM's UE request, which
        // `D` serves.
        let ring = unsafe { dma.write_circular(buffer, destination, D::REQUEST, node) };
        RingBufferedPwm {
            pwm: self,
            channel,
            ring: Some(ring),
        }
    }

    /// Perform a finite update-event-driven duty transfer.
    pub fn write_dma<'a, D: UpdateDma<T>, DM>(
        &'a mut self,
        channel: Channel,
        dma: &'a mut DmaChannel<'_, D, DM>,
        values: &'a [u16],
    ) -> LptimDmaTransfer<'a, DM> {
        let destination = compare_ptr(self.timer.regs, channel);
        // SAFETY: CCR is updated from memory on this LPTIM's UE request, which
        // `D` serves.
        let transfer = unsafe { dma.write_peripheral(values, destination, D::REQUEST) };
        dier_modify(self.timer.regs, |dier| dier | DIER_UEDE);
        LptimDmaTransfer {
            transfer: Some(transfer),
            regs: self.timer.regs,
            dma_enable: DIER_UEDE,
        }
    }
}

/// Borrowed handle to one LPTIM PWM output.
pub struct PwmChannel<'a, 'd, T, M> {
    pwm: &'a mut Pwm<'d, T, M>,
    channel: Channel,
}

impl<T, M> PwmChannel<'_, '_, T, M> {
    /// Enable the channel output.
    pub fn enable(&mut self) {
        self.pwm.enable(self.channel);
    }

    /// Disable the channel output.
    pub fn disable(&mut self) {
        self.pwm.disable(self.channel);
    }

    /// Select output polarity.
    pub fn set_polarity(&mut self, polarity: Polarity) {
        self.pwm.set_polarity(self.channel, polarity);
    }

    /// Maximum raw duty value.
    pub fn max_duty_cycle(&self) -> u16 {
        self.pwm.max_duty_cycle()
    }

    /// Set the raw duty value.
    pub fn set_duty_cycle(&mut self, duty: u16) {
        self.pwm.set_duty_cycle(self.channel, duty);
    }
}

impl<T, M> embedded_hal::pwm::ErrorType for PwmChannel<'_, '_, T, M> {
    type Error = Infallible;
}

impl<T, M> embedded_hal::pwm::SetDutyCycle for PwmChannel<'_, '_, T, M> {
    fn max_duty_cycle(&self) -> u16 {
        PwmChannel::max_duty_cycle(self)
    }

    fn set_duty_cycle(&mut self, duty: u16) -> Result<(), Self::Error> {
        PwmChannel::set_duty_cycle(self, duty);
        Ok(())
    }
}

/// LPTIM input capture.
pub struct InputCapture<'d, T, M> {
    timer: LowPowerTimer<'d, T, M>,
}

impl<'d, T, M> InputCapture<'d, T, M> {
    /// Configure a capture channel.
    pub fn configure_channel(
        &mut self,
        channel: Channel,
        edge: Edge,
        filter: u8,
        prescaler: u8,
        input_selection: u8,
    ) {
        assert!(filter <= 3 && prescaler <= 3 && input_selection <= 3);
        self.timer.while_disabled(|r| {
            r.CCMR1().modify(|w| match channel {
                Channel::Ch1 => {
                    w.set_CC1SEL(true);
                    w.set_CC1E(true);
                    w.set_CC1P(edge as u8);
                    w.set_IC1F(filter);
                    w.set_IC1PSC(prescaler);
                }
                Channel::Ch2 => {
                    w.set_CC2SEL(true);
                    w.set_CC2E(true);
                    w.set_CC2P(edge as u8);
                    w.set_IC2F(filter);
                    w.set_IC2PSC(prescaler);
                }
            });
            r.CFGR2().modify(|w| match channel {
                Channel::Ch1 => w.set_IC1SEL(input_selection),
                Channel::Ch2 => w.set_IC2SEL(input_selection),
            });
        });
    }

    /// Latest captured count.
    pub fn capture(&self, channel: Channel) -> u16 {
        match channel {
            Channel::Ch1 => self.timer.regs.CCR1().read().CCR1(),
            Channel::Ch2 => self.timer.regs.CCR2().read().CCR2(),
        }
    }

    /// Whether another edge arrived before the previous capture was consumed.
    pub fn overcaptured(&self, channel: Channel) -> bool {
        let status = self.timer.regs.ISR().read().0;
        status
            & match channel {
                Channel::Ch1 => Event::OverCapture1.mask(),
                Channel::Ch2 => Event::OverCapture2.mask(),
            }
            != 0
    }

    /// Construct a circular capture stream.
    pub fn into_ring_buffered_channel<'a, C: LptimChannel, D: Dma<T, C>>(
        self,
        channel: C,
        dma: &'a mut DmaChannel<'_, D, Async>,
        buffer: &'a mut [u16],
        node: &'a mut DmaNode,
    ) -> RingBufferedCapture<'a, 'd, T, M> {
        let _ = channel;
        let channel = C::CHANNEL;
        let source = compare_ptr(self.timer.regs, channel).cast_const();
        // SAFETY: CCR is the capture register of the IC request `D` serves.
        let ring = unsafe { dma.read_circular(source, buffer, D::REQUEST, node) };
        RingBufferedCapture {
            capture: self,
            channel,
            ring: Some(ring),
        }
    }

    /// Perform a finite capture transfer.
    pub fn read_dma<'a, C: LptimChannel, D: Dma<T, C>, DM>(
        &'a mut self,
        channel: C,
        dma: &'a mut DmaChannel<'_, D, DM>,
        values: &'a mut [u16],
    ) -> LptimDmaTransfer<'a, DM> {
        let _ = channel;
        let channel = C::CHANNEL;
        let source = compare_ptr(self.timer.regs, channel).cast_const();
        // SAFETY: CCR is the capture register of the IC request `D` serves.
        let transfer = unsafe { dma.read_peripheral(source, values, D::REQUEST) };
        let enable = capture_dma_enable(channel);
        dier_modify(self.timer.regs, |dier| dier | enable);
        LptimDmaTransfer {
            transfer: Some(transfer),
            regs: self.timer.regs,
            dma_enable: enable,
        }
    }
}

impl<'d, T> InputCapture<'d, T, Async> {
    /// Wait for the next capture.
    pub fn wait_capture(&mut self, channel: Channel) -> WaitEvent<'_, 'd, T> {
        self.timer.wait_event(channel.event())
    }
}

fn compare_ptr(regs: LPTIM, channel: Channel) -> *mut u16 {
    match channel {
        Channel::Ch1 => regs.CCR1().as_ptr().cast(),
        Channel::Ch2 => regs.CCR2().as_ptr().cast(),
    }
}

const fn capture_dma_enable(channel: Channel) -> u32 {
    match channel {
        Channel::Ch1 => DIER_CC1DE,
        Channel::Ch2 => DIER_CC2DE,
    }
}

/// Finite LPTIM DMA operation.
pub struct LptimDmaTransfer<'a, DM> {
    transfer: Option<Transfer<'a, DM>>,
    regs: LPTIM,
    dma_enable: u32,
}

impl Future for LptimDmaTransfer<'_, Async> {
    type Output = Result<(), crate::dma::Error>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let this = self.get_mut();
        let result = Pin::new(consortium_core::log::unwrap!(
            this.transfer.as_mut(),
            "transfer polled after completion"
        ))
        .poll(cx);
        if result.is_ready() {
            drop(this.transfer.take());
            dier_modify(this.regs, |dier| dier & !this.dma_enable);
        }
        result
    }
}

impl<DM> LptimDmaTransfer<'_, DM> {
    /// Busy-wait for completion.
    pub fn wait_blocking(mut self) -> Result<(), crate::dma::Error> {
        let result =
            consortium_core::log::unwrap!(self.transfer.take(), "transfer already consumed")
                .wait_blocking();
        dier_modify(self.regs, |dier| dier & !self.dma_enable);
        result
    }
}

impl<DM> Drop for LptimDmaTransfer<'_, DM> {
    fn drop(&mut self) {
        drop(self.transfer.take());
        dier_modify(self.regs, |dier| dier & !self.dma_enable);
    }
}

/// Circular LPTIM PWM stream.
pub struct RingBufferedPwm<'a, 'd, T, M> {
    pwm: Pwm<'d, T, M>,
    channel: Channel,
    ring: Option<WritableRingBuffer<'a, u16>>,
}

impl<'a, 'd, T, M> RingBufferedPwm<'a, 'd, T, M> {
    /// Prime unused ring slots before starting.
    pub fn write_immediate(&mut self, values: &[u16]) -> Result<(usize, usize), RingError> {
        self.ring_mut().write_immediate(values)
    }

    /// Enable update-event DMA and start the circular transfer.
    pub fn start(&mut self) {
        dier_modify(self.pwm.timer.regs, |dier| dier | DIER_UEDE);
        self.ring_mut().start();
    }

    /// Queue duty values.
    pub fn write(&mut self, values: &[u16]) -> Result<(usize, usize), RingError> {
        self.ring_mut().write(values)
    }

    /// Queue all duty values asynchronously.
    pub async fn write_exact(&mut self, values: &[u16]) -> Result<usize, RingError> {
        self.ring_mut().write_exact(values).await
    }

    /// Number of queued duty values.
    pub fn len(&self) -> Result<usize, RingError> {
        consortium_core::log::unwrap!(self.ring.as_ref(), "ring has been released").len()
    }

    /// Whether no duty values are queued.
    pub fn is_empty(&self) -> Result<bool, RingError> {
        consortium_core::log::unwrap!(self.ring.as_ref(), "ring has been released").is_empty()
    }

    /// Ring capacity in duty values.
    pub fn capacity(&self) -> usize {
        consortium_core::log::unwrap!(self.ring.as_ref(), "ring has been released").capacity()
    }

    /// Pause the DMA channel.
    pub fn pause(&mut self) {
        self.ring_mut().pause();
    }

    /// Resume the DMA channel.
    pub fn resume(&mut self) {
        self.ring_mut().resume();
    }

    /// Whether the DMA channel is active.
    pub fn is_running(&self) -> bool {
        consortium_core::log::unwrap!(self.ring.as_ref(), "ring has been released").is_running()
    }

    /// Stop DMA and disable update-event requests.
    pub async fn stop(&mut self) {
        self.ring_mut().stop().await;
        dier_modify(self.pwm.timer.regs, |dier| dier & !DIER_UEDE);
    }

    /// PWM channel driven by this stream.
    pub const fn channel(&self) -> Channel {
        self.channel
    }

    fn ring_mut(&mut self) -> &mut WritableRingBuffer<'a, u16> {
        consortium_core::log::unwrap!(self.ring.as_mut(), "ring has been released")
    }
}

impl<T, M> Drop for RingBufferedPwm<'_, '_, T, M> {
    fn drop(&mut self) {
        drop(self.ring.take());
        dier_modify(self.pwm.timer.regs, |dier| dier & !DIER_UEDE);
    }
}

/// Circular LPTIM capture stream.
pub struct RingBufferedCapture<'a, 'd, T, M> {
    capture: InputCapture<'d, T, M>,
    channel: Channel,
    ring: Option<ReadableRingBuffer<'a, u16>>,
}

impl<'a, 'd, T, M> RingBufferedCapture<'a, 'd, T, M> {
    /// Enable capture DMA and start the circular transfer.
    pub fn start(&mut self) {
        let enable = capture_dma_enable(self.channel);
        dier_modify(self.capture.timer.regs, |dier| dier | enable);
        self.ring_mut().start();
    }

    /// Read available capture values.
    pub fn read(&mut self, values: &mut [u16]) -> Result<(usize, usize), RingError> {
        self.ring_mut().read(values)
    }

    /// Fill the complete output slice asynchronously.
    pub async fn read_exact(&mut self, values: &mut [u16]) -> Result<usize, RingError> {
        self.ring_mut().read_exact(values).await
    }

    /// Read the newest capture values, discarding older unread values.
    pub fn read_latest(&mut self, values: &mut [u16]) -> Result<usize, RingError> {
        self.ring_mut().read_latest(values)
    }

    /// Number of unread capture values.
    pub fn len(&self) -> Result<usize, RingError> {
        consortium_core::log::unwrap!(self.ring.as_ref(), "ring has been released").len()
    }

    /// Whether there are no unread capture values.
    pub fn is_empty(&self) -> Result<bool, RingError> {
        consortium_core::log::unwrap!(self.ring.as_ref(), "ring has been released").is_empty()
    }

    /// Ring capacity in capture values.
    pub fn capacity(&self) -> usize {
        consortium_core::log::unwrap!(self.ring.as_ref(), "ring has been released").capacity()
    }

    /// Pause the DMA channel.
    pub fn pause(&mut self) {
        self.ring_mut().pause();
    }

    /// Resume the DMA channel.
    pub fn resume(&mut self) {
        self.ring_mut().resume();
    }

    /// Whether the DMA channel is active.
    pub fn is_running(&self) -> bool {
        consortium_core::log::unwrap!(self.ring.as_ref(), "ring has been released").is_running()
    }

    /// Stop DMA and disable capture requests.
    pub async fn stop(&mut self) {
        self.ring_mut().stop().await;
        let enable = capture_dma_enable(self.channel);
        dier_modify(self.capture.timer.regs, |dier| dier & !enable);
    }

    fn ring_mut(&mut self) -> &mut ReadableRingBuffer<'a, u16> {
        consortium_core::log::unwrap!(self.ring.as_mut(), "ring has been released")
    }
}

impl<T, M> Drop for RingBufferedCapture<'_, '_, T, M> {
    fn drop(&mut self) {
        drop(self.ring.take());
        let enable = capture_dma_enable(self.channel);
        dier_modify(self.capture.timer.regs, |dier| dier & !enable);
    }
}

fn compute_period(clock_hz: u32, frequency_hz: u32) -> Result<(u8, u16), Error> {
    if frequency_hz == 0 || frequency_hz > clock_hz {
        return Err(Error::FrequencyOutOfRange);
    }
    let ticks = clock_hz / frequency_hz;
    for prescaler in 0..=7 {
        let divided = ticks / (1u32 << prescaler);
        if (1..=u16::MAX as u32 + 1).contains(&divided) {
            return Ok((prescaler, (divided - 1) as u16));
        }
    }
    Err(Error::FrequencyOutOfRange)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selects_smallest_prescaler() {
        assert_eq!(compute_period(32_768, 1), Ok((0, 32_767)));
        assert_eq!(compute_period(100_000_000, 100), Ok((4, 62_499)));
    }

    #[test]
    fn configures_pwm_and_capture_channels() {
        static STATE: State = State::new();
        let mut registers = [0u32; 256];
        // SAFETY: fake MMIO is exclusively owned by the test.
        let timer = unsafe {
            LowPowerTimer::<crate::peripherals::LPTIM1, Blocking>::over(
                LPTIM::from_ptr(registers.as_mut_ptr().cast()),
                32_768,
                &STATE,
                None,
            )
        };
        let mut pwm = timer.into_pwm(128).unwrap();
        pwm.enable(Channel::Ch2);
        pwm.set_duty_cycle(Channel::Ch2, 64);
        assert_ne!(registers[0x2c / 4] & (1 << 17), 0);
        assert_eq!(registers[0x34 / 4], 64);
    }

    /// The update stream's request comes from the channel's `UpdateDma`
    /// impl, generated from the signal database: LPTIM1's UE row is 145 on
    /// STM32MP23/25 and 113 on STM32MP21.
    #[test]
    fn typed_update_dma_selects_the_generated_request() {
        use crate::dma::{AnyDmaChannel, DmaChannel, DmaState};
        use crate::pac::peripherals::dma_channel::DMA_Channel;

        static STATE: State = State::new();
        static DMA_STATE: DmaState = DmaState::new();
        let mut registers = [0u32; 256];
        let mut dma_registers = [0u32; 128];
        // Idle, so setup resets the channel without waiting.
        dma_registers[0x10 / 4] = 1;
        // SAFETY: fake MMIO is exclusively owned by the test.
        let timer = unsafe {
            LowPowerTimer::<crate::peripherals::LPTIM1, Blocking>::over(
                LPTIM::from_ptr(registers.as_mut_ptr().cast()),
                32_768,
                &STATE,
                None,
            )
        };
        // SAFETY: the array is word-aligned, covers every channel offset,
        // and outlives the channel built over it.
        let ch = unsafe { DMA_Channel::from_ptr(dma_registers.as_mut_ptr().cast()) };
        let mut dma = DmaChannel::<crate::peripherals::HPDMA1_Channel0, Async>::assume(
            AnyDmaChannel::over(ch, &DMA_STATE),
        );
        let mut pwm = timer.into_pwm(128).unwrap();
        let values = [1u16, 2];
        let transfer = pwm.write_dma(Channel::Ch1, &mut dma, &values);
        let expected = if cfg!(feature = "stm32mp21x") {
            113
        } else {
            145
        };
        assert_eq!(dma_registers[0x44 / 4] & 0xff, expected);
        core::mem::forget(transfer);
    }

    /// The vector latches and clears enabled flags but never writes `DIER`,
    /// so it cannot interleave with a task-side `dier_modify`. (Masking the
    /// NVIC line needs a real core, so this host test passes no line.)
    #[test]
    fn interrupt_latches_without_writing_dier() {
        static STATE: State = State::new();
        let mut registers = [0u32; 256];
        // SAFETY: fake MMIO is exclusively owned by the test.
        let regs = unsafe { LPTIM::from_ptr(registers.as_mut_ptr().cast()) };
        let arrm = Event::AutoReloadMatch.mask();
        let cmp1 = Event::CaptureCompare1.mask();
        registers[0x08 / 4] = arrm;
        registers[0] = arrm | cmp1; // ISR at offset 0x00
        STATE.on_interrupt(regs, None);
        assert_eq!(STATE.pending.load(Ordering::Acquire), arrm);
        assert_eq!(
            registers[0x04 / 4],
            arrm,
            "only the enabled flag is cleared"
        );
        assert_eq!(registers[0x08 / 4], arrm, "DIER is left to the waiter");
    }

    #[test]
    fn cancelled_wait_disarms_event_and_drop_stops_timer() {
        static STATE: State = State::new();
        let mut registers = [0u32; 256];
        // SAFETY: the fake register block remains available for the timer.
        let regs = unsafe { LPTIM::from_ptr(registers.as_mut_ptr().cast()) };
        let mut timer = LowPowerTimer::<crate::peripherals::LPTIM1, Async>::over(
            regs,
            100_000_000,
            &STATE,
            None,
        );
        regs.ISR().write(|w| w.0 = ISR_DIEROK);
        timer.start_continuous();
        let event = Event::AutoReloadMatch;
        let wait = timer.wait_event(event);
        assert_eq!(regs.DIER().read().0, event.mask());

        drop(wait);
        assert_eq!(regs.DIER().read().0, 0);
        assert!(!STATE.waiting.load(Ordering::Acquire));
        drop(timer);
        assert_eq!(regs.CR().read().0, 0);
    }

    /// `CFGR` is written with `ENABLE` clear and `ARR` with it set (RM0457),
    /// so a frequency change on running PWM disables the timer for the
    /// prescaler and must leave it enabled and counting afterwards.
    #[test]
    fn frequency_change_keeps_pwm_running() {
        static STATE: State = State::new();
        let mut registers = [0u32; 256];
        // SAFETY: fake MMIO is exclusively owned by the test.
        let timer = unsafe {
            LowPowerTimer::<crate::peripherals::LPTIM1, Blocking>::over(
                LPTIM::from_ptr(registers.as_mut_ptr().cast()),
                100_000_000,
                &STATE,
                None,
            )
        };
        let mut pwm = timer.into_pwm(100_000).unwrap();
        pwm.set_frequency(100).unwrap();
        let (cfgr, cr, arr) = (
            registers[0x0c / 4],
            registers[0x10 / 4],
            registers[0x18 / 4],
        );
        assert_eq!((cfgr >> 9) & 0b111, 4);
        assert_eq!(arr, 62_499);
        assert_eq!(cr, CR_ENABLE | CR_CNTSTRT);
    }
}
