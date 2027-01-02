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

//! i.MX9 low-power timer (LPTMR).
//!
//! LPTMR is a compare timer or external pulse counter. It has no waveform
//! output channel, so PWM belongs to TPM rather than this module.
//!
//! Select an instance by handing its peripheral singleton to [`Lptmr::new_blocking`]:
//!
//! ```ignore
//! let p = consortium_hal_imx9::init();
//! let timer = Lptmr::new_blocking(p.LPTMR1, Config::default());
//! ```

use core::future::Future;
use core::marker::PhantomData;
use core::pin::Pin;
use core::sync::atomic::{AtomicBool, Ordering};
use core::task::{Context, Poll};

use embassy_hal_internal::Peri;
use embassy_sync::waitqueue::AtomicWaker;
use pac::peripherals::lptmr::LPTMR;

use crate::hal::line::Line;
use crate::hal::mode::{Async, Blocking};
use crate::interrupt::typelevel::{Binding, Handler, InterruptSignal};
use crate::pac;

use crate::dma::{DmaChannel, RingError, Transfer, WritableRingBuffer};

/// Prescaler clock source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[repr(u8)]
pub enum ClockSource {
    Source0 = 0,
    Source1 = 1,
    Source2 = 2,
    Source3 = 3,
}

/// Pulse-counter input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[repr(u8)]
pub enum PulseInput {
    Input0 = 0,
    Input1 = 1,
    Input2 = 2,
    Input3 = 3,
}

/// Pulse-counter edge polarity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum PulsePolarity {
    Rising,
    Falling,
}

/// LPTMR operating configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Config {
    /// Timer-clock source.
    pub clock_source: ClockSource,
    /// Bypass the prescaler/glitch filter.
    pub bypass_prescaler: bool,
    /// Prescaler exponent `0..=15`; division is `2^(value + 1)`.
    pub prescaler: u8,
    /// Continue counting instead of resetting on compare.
    pub free_running: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            clock_source: ClockSource::Source0,
            bypass_prescaler: true,
            prescaler: 0,
            free_running: false,
        }
    }
}

/// IRQ state dedicated to one LPTMR.
///
/// One `static` per LPTMR is created by `impl_lptmr` and reached through the
/// instance type, so callers never supply or name it.
pub struct State {
    waiting: AtomicBool,
    pending: AtomicBool,
    waker: AtomicWaker,
}

impl State {
    /// Create empty state suitable for a `static`.
    pub(crate) const fn new() -> Self {
        Self {
            waiting: AtomicBool::new(false),
            pending: AtomicBool::new(false),
            waker: AtomicWaker::new(),
        }
    }

    /// Handle the interrupt of the LPTMR at `regs`.
    fn on_interrupt(&self, regs: LPTMR) {
        let csr = regs.CSR().read();
        if csr.TIE() && csr.TCF() {
            self.pending.store(true, Ordering::Release);
            regs.CSR().modify(|w| {
                w.set_TIE(false);
                w.set_TCF(true);
            });
            self.waker.wake();
        }
    }
}

/// Platform-owned hardware configuration.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct HwConfig;

/// Crate-internal half of [`Instance`]: visible to the generated bindings that
/// implement it, sealed against downstream crates.
pub(crate) trait SealedInstance: crate::claim::Clocked {
    /// This instance's register block, at its database-resolved base.
    fn regs() -> LPTMR;
    /// This instance's dedicated interrupt state.
    fn state() -> &'static State;
}

::consortium_hal::lines! {
    /// Interrupt lines of an LPTMR instance.
    pub struct Lines {
        /// This instance's interrupt line.
        irq,
    }
}

/// An LPTMR the [`Lptmr`] driver can drive.
///
/// Implemented by the generated peripheral singletons; sealed so the base
/// address and interrupt state stay single-sourced.
#[allow(private_bounds)]
pub trait Instance: SealedInstance + consortium_hal::Instance<Hw = HwConfig> {
    /// Every interrupt line this instance raises toward this core.
    const LINES: Lines;
}

/// Bind a generated peripheral singleton to this driver. Invoked only by the
/// generated `peripherals` module.
macro_rules! impl_lptmr {
    ($instance:ident, $base:expr, $lines:tt) => {
        ::consortium_hal::impl_signals!(crate, lptmr, $instance, $lines);

        crate::claim::clocked!($instance);

        impl crate::lptmr::SealedInstance for crate::peripherals::$instance {
            #[inline]
            fn regs() -> crate::pac::peripherals::lptmr::LPTMR {
                // SAFETY: `$base` is this instance's LPTMR base as extracted
                // from the chip database, and the singleton this impl is keyed
                // to can be held by only one driver at a time.
                unsafe { crate::pac::peripherals::lptmr::LPTMR::from_ptr($base as *mut ()) }
            }

            #[inline]
            fn state() -> &'static crate::lptmr::State {
                static STATE: crate::lptmr::State = crate::lptmr::State::new();
                &STATE
            }
        }

        impl ::consortium_hal::Instance for crate::peripherals::$instance {
            type Hw = crate::lptmr::HwConfig;
        }

        impl crate::lptmr::Instance for crate::peripherals::$instance {
            const LINES: crate::lptmr::Lines =
                ::consortium_hal::lines_value!(crate::lptmr::Lines $lines);
        }
    };
}
pub(crate) use impl_lptmr;

crate::dma::dma_trait!(
    /// A DMA channel that can serve `T`'s compare request.
    Dma
);

/// Handler for the LPTMR interrupt of instance `T`.
pub struct InterruptHandler<T>(PhantomData<T>);

// Only the line generated for T can bind this handler.
impl<T: Instance + InterruptSignal<signal::irq>> Handler<T::Interrupt> for InterruptHandler<T> {
    unsafe fn on_interrupt() {
        let state = T::state();
        if state.waiting.load(Ordering::Acquire) {
            state.on_interrupt(T::regs());
        }
    }
}

/// Program `regs` from `config`, leaving the timer stopped.
fn program(regs: LPTMR, config: Config) {
    assert!(config.prescaler <= 15);
    regs.CSR().write_value(Default::default());
    regs.PSR().write(|w| {
        w.set_PCS(config.clock_source as u8);
        w.set_PBYP(config.bypass_prescaler);
        w.set_PRESCALE(config.prescaler);
    });
    regs.CSR().modify(|w| w.set_TFC(config.free_running));
}

/// Exclusive LPTMR driver over instance `T`.
pub struct Lptmr<'d, T, M> {
    _claim: crate::claim::Claim,
    regs: LPTMR,
    state: &'static State,
    line: Option<Line>,
    _instance: PhantomData<(&'d mut T, M)>,
}

impl<'d, T: Instance> Lptmr<'d, T, Blocking> {
    /// Configure a timer for polling. The platform must leave its clock available.
    pub fn new_blocking(
        peri: impl crate::IntoAssigned<Assigned = crate::Assigned<'d, T>>,
        config: Config,
    ) -> Result<Self, crate::claim::ClaimError>
    where
        T: 'd,
    {
        let peri = peri.into_assigned();
        let (peri, hw) = peri.into_parts();
        // SAFETY: Assigned proves this singleton's platform configuration.
        unsafe { Self::new_blocking_raw(peri, hw, config) }
    }

    /// Initialize with a raw singleton and explicit hardware settings.
    ///
    /// # Safety
    ///
    /// The singleton must have its platform access grants, clock, and resources
    /// configured as specified by `hw`.
    pub unsafe fn new_blocking_raw(
        peri: Peri<'d, T>,
        _hw: HwConfig,
        config: Config,
    ) -> Result<Self, crate::claim::ClaimError> {
        Self::new_inner(peri, config, None)
    }
}

impl<'d, T: Instance + InterruptSignal<signal::irq>> Lptmr<'d, T, Async> {
    /// Configure a timer for interrupt-driven waits and enable its bound line.
    ///
    /// ```no_run
    /// use consortium_hal_imx9::{Assigned, bind_interrupts, peripherals::LPTMR1};
    /// use consortium_hal_imx9::lptmr::{Lptmr, Config, InterruptHandler};
    ///
    /// bind_interrupts!(struct Irqs {
    ///     LPTMR1 => InterruptHandler<LPTMR1>;
    /// });
    ///
    /// fn rebuild(mut peri: Assigned<'_, LPTMR1>) {
    ///     drop(Lptmr::new(peri.reborrow(), Irqs, Config::default()));
    ///     let _timer = Lptmr::new_blocking(peri, Config::default());
    /// }
    /// ```
    ///
    /// ```compile_fail,E0597
    /// use consortium_hal_imx9::Assigned;
    /// use consortium_hal_imx9::peripherals::LPTMR1;
    /// use consortium_hal_imx9::lptmr::{Lptmr, Config};
    ///
    /// fn escape(mut peri: Assigned<'_, LPTMR1>) {
    ///     let timer = {
    ///         let mut local = peri.reborrow();
    ///         Lptmr::new_blocking(local.reborrow(), Config::default())
    ///     };
    ///     drop(timer);
    /// }
    /// ```
    pub fn new(
        peri: impl crate::IntoAssigned<Assigned = crate::Assigned<'d, T>>,
        irqs: impl Binding<T::Interrupt, InterruptHandler<T>>,
        config: Config,
    ) -> Result<Self, crate::claim::ClaimError>
    where
        T: 'd,
    {
        let peri = peri.into_assigned();
        let (peri, hw) = peri.into_parts();
        // SAFETY: Assigned proves this singleton's platform configuration.
        unsafe { Self::new_raw(peri, hw, irqs, config) }
    }

    /// Initialize with a raw singleton and explicit hardware settings.
    ///
    /// # Safety
    ///
    /// The singleton must have its platform access grants, clock, and resources
    /// configured as specified by `hw`.
    pub unsafe fn new_raw(
        peri: Peri<'d, T>,
        _hw: HwConfig,
        _irqs: impl Binding<T::Interrupt, InterruptHandler<T>>,
        config: Config,
    ) -> Result<Self, crate::claim::ClaimError> {
        let timer = Self::new_inner(peri, config, Some(T::LINE))?;
        // SAFETY: the binding proves the vector calls this timer's handler.
        unsafe { crate::interrupt::enable_line(T::LINE) };
        Ok(timer)
    }
}

impl<'d, T: Instance, M> Lptmr<'d, T, M> {
    fn new_inner(
        _peri: Peri<'d, T>,
        config: Config,
        line: Option<Line>,
    ) -> Result<Self, crate::claim::ClaimError> {
        let claim = crate::claim::enable::<T>()?;
        Ok(Self::over(T::regs(), T::state(), config, line, claim))
    }
}

impl<'d, T, M> Lptmr<'d, T, M> {
    /// Build a driver over a register block: the singleton's in [`Lptmr::new`],
    /// or a plain array standing in for the LPTMR in tests.
    fn over(
        regs: LPTMR,
        state: &'static State,
        config: Config,
        line: Option<Line>,
        claim: crate::claim::Claim,
    ) -> Self {
        program(regs, config);
        Self {
            _claim: claim,
            regs,
            state,
            line,
            _instance: PhantomData,
        }
    }

    /// Configure time-counter mode.
    pub fn configure_timer(&mut self) {
        self.stop();
        self.regs.CSR().modify(|w| w.set_TMS(false));
    }

    /// Configure external pulse-counter mode.
    pub fn configure_pulse_counter(&mut self, input: PulseInput, polarity: PulsePolarity) {
        self.stop();
        self.regs.CSR().modify(|w| {
            w.set_TMS(true);
            w.set_TPS(input as u8);
            w.set_TPP(matches!(polarity, PulsePolarity::Falling));
        });
    }

    /// Set the compare value.
    pub fn set_compare(&mut self, compare: u32) {
        let running = self.is_running();
        if running {
            self.stop();
        }
        self.regs.CMR().write(|w| w.set_COMPARE(compare));
        if running {
            self.start();
        }
    }

    /// Current compare value.
    pub fn compare(&self) -> u32 {
        self.regs.CMR().read().COMPARE()
    }

    /// Read the synchronized counter value.
    pub fn counter(&self) -> u32 {
        self.regs.CNR().write(|w| w.set_COUNTER(0));
        self.regs.CNR().read().COUNTER()
    }

    /// Start counting.
    pub fn start(&mut self) {
        self.regs.CSR().modify(|w| w.set_TEN(true));
    }

    /// Stop counting.
    pub fn stop(&mut self) {
        self.regs.CSR().modify(|w| {
            w.set_TEN(false);
            // Do not acknowledge a pending flag accidentally.
            w.set_TCF(false);
        });
    }

    /// Whether the timer is enabled.
    pub fn is_running(&self) -> bool {
        self.regs.CSR().read().TEN()
    }

    /// Whether compare has occurred.
    pub fn is_compare_pending(&self) -> bool {
        self.regs.CSR().read().TCF()
    }

    /// Acknowledge compare.
    pub fn clear_compare(&mut self) {
        self.regs.CSR().modify(|w| w.set_TCF(true));
        self.state.pending.store(false, Ordering::Release);
    }

    /// Write a finite sequence of future compare values at compare events.
    pub fn write_compare_dma<'a, D: Dma<T>, DM>(
        &'a mut self,
        dma: &'a mut DmaChannel<'_, D, DM>,
        values: &'a [u32],
    ) -> CompareDmaTransfer<'a, 'd, T, M, DM> {
        let request = D::REQUEST;
        let destination = self.regs.CMR().as_ptr().cast::<u32>();
        // SAFETY: CMR is the destination associated with the LPTMR request.
        let transfer = unsafe { dma.write_peripheral_with_request(values, destination, request) };
        self.regs.CSR().modify(|w| {
            w.set_TCF(false);
            w.set_TDRE(true);
        });
        CompareDmaTransfer {
            timer: self,
            transfer: Some(transfer),
        }
    }

    /// Construct a circular compare-value stream.
    pub fn into_ring_buffered_compare<'a, D: Dma<T>>(
        &'a mut self,
        dma: &'a mut DmaChannel<'_, D, Async>,
        buffer: &'a mut [u32],
    ) -> RingBufferedCompare<'a, 'd, T, M> {
        let request = D::REQUEST;
        let destination = self.regs.CMR().as_ptr().cast::<u32>();
        // SAFETY: CMR is the destination associated with the LPTMR request.
        let ring = unsafe { dma.write_circular(buffer, destination, request) };
        RingBufferedCompare {
            timer: self,
            ring: Some(ring),
            started: false,
        }
    }

    fn disable_irq(&mut self) {
        self.state.waiting.store(false, Ordering::Release);
        self.regs.CSR().modify(|w| {
            w.set_TCF(false);
            w.set_TIE(false);
        });
    }

    fn disable_dma(&mut self) {
        self.regs.CSR().modify(|w| {
            w.set_TCF(false);
            w.set_TDRE(false);
        });
    }
}

impl<'d, T> Lptmr<'d, T, Async> {
    /// Wait for the next compare interrupt.
    pub fn wait_compare(&mut self) -> WaitCompare<'_, 'd, T> {
        self.clear_compare();
        self.state.waiting.store(true, Ordering::Release);
        self.regs.CSR().modify(|w| {
            w.set_TCF(false);
            w.set_TIE(true);
        });
        WaitCompare {
            timer: self,
            complete: false,
        }
    }
}

impl<T, M> Drop for Lptmr<'_, T, M> {
    fn drop(&mut self) {
        self.state.waiting.store(false, Ordering::Release);
        self.regs.CSR().write(|w| w.set_TCF(true));
        self.state.pending.store(false, Ordering::Release);
        if let Some(line) = self.line {
            crate::interrupt::disable_line(line);
        }
    }
}

/// Future returned by [`Lptmr::wait_compare`].
pub struct WaitCompare<'a, 'd, T> {
    timer: &'a mut Lptmr<'d, T, Async>,
    complete: bool,
}

impl<T> Future for WaitCompare<'_, '_, T> {
    type Output = ();

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        if self.timer.state.pending.swap(false, Ordering::AcqRel)
            || self.timer.regs.CSR().read().TCF()
        {
            self.timer.clear_compare();
            self.timer.disable_irq();
            self.complete = true;
            return Poll::Ready(());
        }
        self.timer.state.waker.register(cx.waker());
        if self.timer.state.pending.swap(false, Ordering::AcqRel) {
            self.timer.disable_irq();
            self.complete = true;
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    }
}

impl<T> Drop for WaitCompare<'_, '_, T> {
    fn drop(&mut self) {
        if !self.complete {
            self.timer.disable_irq();
        }
    }
}

/// Finite LPTMR compare-update DMA transfer.
pub struct CompareDmaTransfer<'a, 'd, T, M, DM> {
    timer: &'a mut Lptmr<'d, T, M>,
    transfer: Option<Transfer<'a, DM>>,
}

impl<T, M> Future for CompareDmaTransfer<'_, '_, T, M, Async> {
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
            this.timer.disable_dma();
        }
        result
    }
}

impl<T, M, DM> CompareDmaTransfer<'_, '_, T, M, DM> {
    /// Busy-wait for the final compare update.
    pub fn wait_blocking(mut self) -> Result<(), crate::dma::Error> {
        let result =
            consortium_core::log::unwrap!(self.transfer.take(), "transfer already consumed")
                .wait_blocking();
        self.timer.disable_dma();
        result
    }
}

impl<T, M, DM> Drop for CompareDmaTransfer<'_, '_, T, M, DM> {
    fn drop(&mut self) {
        drop(self.transfer.take());
        self.timer.disable_dma();
    }
}

/// Circular LPTMR compare-value producer.
pub struct RingBufferedCompare<'a, 'd, T, M> {
    timer: &'a mut Lptmr<'d, T, M>,
    ring: Option<WritableRingBuffer<'a, u32>>,
    started: bool,
}

impl<'a, 'd, T, M> RingBufferedCompare<'a, 'd, T, M> {
    /// Prime unused ring slots.
    pub fn write_immediate(&mut self, values: &[u32]) -> Result<(usize, usize), RingError> {
        self.ring_mut().write_immediate(values)
    }

    /// Enable compare-event DMA and start the timer.
    pub fn start(&mut self) {
        if !self.started {
            self.timer.regs.CSR().modify(|w| {
                w.set_TCF(false);
                w.set_TDRE(true);
            });
            self.ring_mut().start();
            self.timer.start();
            self.started = true;
        }
    }

    /// Queue compare values.
    pub fn write(&mut self, values: &[u32]) -> Result<(usize, usize), RingError> {
        self.ring_mut().write(values)
    }

    /// Queue all values asynchronously.
    pub async fn write_exact(&mut self, values: &[u32]) -> Result<usize, RingError> {
        self.ring_mut().write_exact(values).await
    }

    /// Number of queued compare values.
    pub fn len(&self) -> Result<usize, RingError> {
        consortium_core::log::unwrap!(self.ring.as_ref(), "ring has been released").len()
    }

    /// Whether no compare values are queued.
    pub fn is_empty(&self) -> Result<bool, RingError> {
        consortium_core::log::unwrap!(self.ring.as_ref(), "ring has been released").is_empty()
    }

    /// Ring capacity in compare values.
    pub fn capacity(&self) -> usize {
        consortium_core::log::unwrap!(self.ring.as_ref(), "ring has been released").capacity()
    }

    /// Pause DMA requests.
    pub fn pause(&mut self) {
        self.ring_mut().pause();
    }

    /// Resume DMA requests.
    pub fn resume(&mut self) {
        self.ring_mut().resume();
    }

    /// Whether the DMA channel is active.
    pub fn is_running(&self) -> bool {
        consortium_core::log::unwrap!(self.ring.as_ref(), "ring has been released").is_running()
    }

    /// Stop DMA and disable compare requests.
    pub async fn stop(&mut self) {
        self.ring_mut().stop().await;
        self.timer.disable_dma();
        self.started = false;
    }

    fn ring_mut(&mut self) -> &mut WritableRingBuffer<'a, u32> {
        consortium_core::log::unwrap!(self.ring.as_mut(), "ring has been released")
    }
}

impl<T, M> Drop for RingBufferedCompare<'_, '_, T, M> {
    fn drop(&mut self) {
        drop(self.ring.take());
        self.timer.disable_dma();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn configures_timer_and_pulse_modes() {
        static STATE: State = State::new();
        let mut registers = [0u32; 4];
        // SAFETY: `registers` is a word-aligned array covering every offset the
        // driver touches, and it outlives the driver built over it.
        let regs = unsafe { LPTMR::from_ptr(registers.as_mut_ptr().cast()) };
        let mut timer = Lptmr::<crate::peripherals::LPTMR1, Blocking>::over(
            regs,
            &STATE,
            Config {
                clock_source: ClockSource::Source2,
                bypass_prescaler: false,
                prescaler: 3,
                free_running: true,
            },
            None,
            crate::claim::Claim::unclaimed(),
        );
        assert_eq!(registers[1] & 0x7f, 2 | (3 << 3));
        timer.configure_pulse_counter(PulseInput::Input2, PulsePolarity::Falling);
        assert_eq!(
            registers[0] & 0x3e,
            (1 << 1) | (1 << 2) | (1 << 3) | (2 << 4)
        );
    }

    #[test]
    fn compare_wait_ignores_disabled_irq_and_disarms_on_drop() {
        static STATE: State = State::new();
        let mut registers = [0u32; 4];
        // SAFETY: the fake register block remains available for the timer.
        let regs = unsafe { LPTMR::from_ptr(registers.as_mut_ptr().cast()) };
        let mut timer = Lptmr::<crate::peripherals::LPTMR1, Async>::over(
            regs,
            &STATE,
            Config::default(),
            None,
            crate::claim::Claim::unclaimed(),
        );
        regs.CSR().write(|w| w.set_TCF(true));
        STATE.on_interrupt(regs);
        assert!(!STATE.pending.load(Ordering::Acquire));

        let wait = timer.wait_compare();
        assert!(regs.CSR().read().TIE());
        drop(wait);
        assert!(!regs.CSR().read().TIE());
        assert!(!STATE.waiting.load(Ordering::Acquire));

        timer.start();
        drop(timer);
        assert!(!regs.CSR().read().TEN());
    }

    #[test]
    fn start_stop_and_compare() {
        static STATE: State = State::new();
        let mut registers = [0u32; 4];
        // SAFETY: `registers` is a word-aligned array covering every offset the
        // driver touches, and it outlives the driver built over it.
        let regs = unsafe { LPTMR::from_ptr(registers.as_mut_ptr().cast()) };
        let mut timer = Lptmr::<crate::peripherals::LPTMR1, Blocking>::over(
            regs,
            &STATE,
            Config::default(),
            None,
            crate::claim::Claim::unclaimed(),
        );
        timer.set_compare(1234);
        timer.start();
        assert_eq!(registers[2], 1234);
        assert!(timer.is_running());
        timer.stop();
        assert!(!timer.is_running());
    }
}
