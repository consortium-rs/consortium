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

//! ADC driver for the i.MX 9 SAR ADC.
//!
//! Select an instance by handing its peripheral singleton to [`Adc::new`]:
//!
//! ```ignore
//! let p = consortium_hal_imx9::init();
//! let hw = adc::HwConfig { full_speed_clock: false };
//! // SAFETY: The platform configures the ADC to use its divided bus clock.
//! let adc = unsafe { Adc::new_blocking_raw(p.ADC, hw, Config::default()) };
//! let mut dma = DmaChannel::new(p.DMA3_CH7, Irqs); // the ADC request's eDMA3 channel
//! let transfer = adc.read_dma(&mut dma, 3, &mut samples, DmaTrigger::SoftwareContinuous)?;
//! ```
//!
//! Clock-root and pin-mux configuration are intentionally left to the caller.

use core::future::poll_fn;
use core::marker::PhantomData;
use core::sync::atomic::{AtomicBool, Ordering};

use embassy_hal_internal::Peri;
use embassy_sync::waitqueue::AtomicWaker;
use pac::peripherals::adc::{ADC, ADC_NCMR0, ADC_NCMR1};

use crate::hal::line::Line;
use crate::hal::mode::{Async, Blocking};
use crate::hal::timeout::Timeout;
use crate::interrupt::typelevel::{Binding, Handler, InterruptSignal};
use crate::pac;

use crate::dma::{DmaChannel, ReadableRingBuffer, RingError, Transfer};
use core::future::Future;
use core::pin::Pin;
use core::task::{Context, Poll};

/// Platform-owned hardware configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct HwConfig {
    pub full_speed_clock: bool,
}

/// ADC configuration shared by i.MX93 and i.MX95.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Config {
    /// Sampling-time selector (`0..=3`).
    pub sample_time: u8,
    /// Number-of-samples selector (`0..=3`).
    pub sample_count: u8,
    /// Enable hardware averaging.
    pub averaging: bool,
}

/// ADC operation error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Error {
    /// Only precision channels 0-7 and internal channels 32-39 are available.
    InvalidChannel,
    /// A conversion is already active.
    Busy,
    /// Hardware calibration failed.
    CalibrationFailed,
}

/// Normal-conversion trigger used by DMA sampling.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum DmaTrigger {
    /// Start immediately and scan continuously.
    SoftwareContinuous,
    /// Perform a conversion on each rising external trigger.
    ExternalRising,
    /// Perform a conversion on each falling external trigger.
    ExternalFalling,
}

pub(crate) struct State {
    waiting: AtomicBool,
    waker: AtomicWaker,
}

/// Crate-internal half of [`Instance`]: visible to the generated bindings that
/// implement it, sealed against downstream crates.
pub(crate) trait SealedInstance: crate::claim::Clocked {
    /// This instance's register block, at its database-resolved base.
    fn regs() -> ADC;
    fn state() -> &'static State;
}

::consortium_hal::lines! {
    /// Interrupt lines of an ADC instance.
    pub struct Lines {
        /// End of conversion (`ADC_EOC`).
        eoc,
        /// Analog watchdog (`ADC_WD`).
        wd,
        /// Error (`ADC_ER`).
        er,
    }
}

/// An ADC instance the [`Adc`] driver can drive.
///
/// Implemented by the generated peripheral singletons; sealed so the base
/// address stays single-sourced from the chip database.
#[allow(private_bounds)]
pub trait Instance: SealedInstance + consortium_hal::Instance<Hw = HwConfig> {
    /// Every interrupt line this instance raises toward this core.
    const LINES: Lines;
}

/// Bind a generated peripheral singleton to this driver. Invoked only by the
/// generated `peripherals` module.
macro_rules! impl_adc {
    ($instance:ident, $base:expr, $lines:tt) => {
        ::consortium_hal::impl_signals!(crate, adc, $instance, $lines);

        crate::claim::clocked!($instance);

        impl crate::adc::SealedInstance for crate::peripherals::$instance {
            #[inline]
            fn regs() -> crate::pac::peripherals::adc::ADC {
                // SAFETY: `$base` is this instance's ADC base as extracted from
                // the chip database, and the singleton this impl is keyed to
                // can be held by only one driver at a time.
                unsafe { crate::pac::peripherals::adc::ADC::from_ptr($base as *mut ()) }
            }

            fn state() -> &'static crate::adc::State {
                static STATE: crate::adc::State = crate::adc::State::new();
                &STATE
            }
        }

        impl ::consortium_hal::Instance for crate::peripherals::$instance {
            type Hw = crate::adc::HwConfig;
        }

        impl crate::adc::Instance for crate::peripherals::$instance {
            const LINES: crate::adc::Lines =
                ::consortium_hal::lines_value!(crate::adc::Lines $lines);
        }
    };
}
pub(crate) use impl_adc;

crate::dma::dma_trait!(
    /// A DMA channel that can serve `T`'s conversion request.
    Dma
);

/// ADC driver over instance `T`.
pub struct Adc<'d, T, M> {
    _claim: crate::claim::Claim,
    adc: ADC,
    active_channel: Option<u8>,
    irq: Option<(&'static State, Line)>,
    _instance: PhantomData<(&'d mut T, M)>,
}

impl State {
    pub(crate) const fn new() -> Self {
        Self {
            waiting: AtomicBool::new(false),
            waker: AtomicWaker::new(),
        }
    }
}

/// Handler for the ADC's regular conversion completion interrupt.
pub struct InterruptHandler<T>(PhantomData<T>);

// Only the line generated for this ADC can bind the handler.
impl<T: Instance + InterruptSignal<signal::eoc>> Handler<T::Interrupt> for InterruptHandler<T> {
    unsafe fn on_interrupt() {
        let state = T::state();
        if !state.waiting.load(Ordering::Acquire) {
            return;
        }
        let adc = T::regs();
        if adc.IMR().read().MSKECH() && adc.ISR().read().ECH() {
            adc.IMR().modify(|w| w.set_MSKECH(false));
            adc.ISR().write(|w| w.set_ECH(true));
            state.waker.wake();
        }
    }
}

impl<'d, T: Instance> Adc<'d, T, Blocking> {
    /// Configure the ADC for polling. The platform supplies its clock.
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
    /// The platform must grant access and apply the pins and clocks described by
    /// this instance's configuration.
    pub unsafe fn new_blocking_raw(
        peri: Peri<'d, T>,
        hw: HwConfig,
        config: Config,
    ) -> Result<Self, crate::claim::ClaimError> {
        Self::new_inner(peri, hw, config)
    }
}

impl<'d, T: Instance + InterruptSignal<signal::eoc>> Adc<'d, T, Async> {
    /// Configure the ADC for interrupt-driven reads and enable its bound line.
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
        unsafe { Self::new_raw(peri, irqs, hw, config) }
    }

    /// Initialize with a raw singleton and explicit hardware settings.
    ///
    /// # Safety
    ///
    /// The platform must grant access and apply the pins and clocks described by
    /// this instance's configuration.
    pub unsafe fn new_raw(
        peri: Peri<'d, T>,
        _irqs: impl Binding<T::Interrupt, InterruptHandler<T>>,
        hw: HwConfig,
        config: Config,
    ) -> Result<Self, crate::claim::ClaimError> {
        let mut adc = Self::new_inner(peri, hw, config)?;
        adc.irq = Some((T::state(), T::LINE));
        // SAFETY: the binding proves the vector calls this ADC's handler.
        unsafe { crate::interrupt::enable_line(T::LINE) };
        Ok(adc)
    }
}

impl<'d, T: Instance, M> Adc<'d, T, M> {
    fn new_inner(
        _peri: Peri<'d, T>,
        hw: HwConfig,
        config: Config,
    ) -> Result<Self, crate::claim::ClaimError> {
        assert!(config.sample_time <= 3);
        assert!(config.sample_count <= 3);
        // On i.MX 93 Linux closes the gate of every peripheral no kernel
        // driver claims; the first register access would BusFault without this.
        let claim = crate::claim::enable::<T>()?;
        let adc = T::regs();
        adc.IMR().write_value(Default::default());
        adc.ISR().write(|w| w.set_ECH(true));
        adc.MCR().modify(|w| {
            w.set_PWDN(false);
            w.set_ADCLKSE(hw.full_speed_clock);
            w.set_TSAMP(config.sample_time);
            w.set_NRSMPL(config.sample_count);
            w.set_AVGEN(config.averaging);
            w.set_MODE(false);
        });
        Ok(Self {
            _claim: claim,
            adc,
            active_channel: None,
            irq: None,
            _instance: PhantomData,
        })
    }
}

impl<'d, T, M> Adc<'d, T, M> {
    /// Build a driver over an arbitrary register block, for tests that stand a
    /// plain array in for the ADC.
    #[cfg(test)]
    fn over(adc: ADC) -> Self {
        Self {
            _claim: crate::claim::Claim::unclaimed(),
            adc,
            active_channel: None,
            irq: None,
            _instance: PhantomData,
        }
    }

    /// Run the ADC's hardware calibration and wait for completion.
    pub fn calibrate(&mut self) -> Result<(), Error> {
        self.adc.MCR().modify(|w| w.set_CALSTART(true));
        while self.adc.MSR().read().CALBUSY() {}
        if self.adc.MSR().read().CALFAIL() {
            Err(Error::CalibrationFailed)
        } else {
            Ok(())
        }
    }

    /// Start a single software-triggered conversion.
    pub fn start_conversion(&mut self, channel: u8) -> Result<(), Error> {
        if self.active_channel.is_some() || self.adc.MSR().read().NSTART() {
            return Err(Error::Busy);
        }
        match channel {
            0..=7 => {
                self.adc.NCMR0().write_value(ADC_NCMR0(1u32 << channel));
                self.adc.NCMR1().write_value(ADC_NCMR1(0));
                self.adc.CEOCFR0().write_value(1u32 << channel);
            }
            32..=39 => {
                self.adc.NCMR0().write_value(ADC_NCMR0(0));
                self.adc
                    .NCMR1()
                    .write_value(ADC_NCMR1(1u32 << (channel - 32)));
                self.adc.CEOCFR1().write_value(1u32 << (channel - 32));
            }
            _ => return Err(Error::InvalidChannel),
        }
        // Drain a sample left by a cancelled conversion before rearming.
        if channel < 8 {
            let _ = self.adc.PCDR(channel as usize).read();
        } else {
            let _ = self.adc.ICDR((channel - 32) as usize).read();
        }
        self.adc.ISR().write(|w| w.set_ECH(true));
        self.active_channel = Some(channel);
        self.adc.MCR().modify(|w| w.set_NSTART(true));
        Ok(())
    }

    /// Return the completed sample, or `None` while conversion is in progress.
    pub fn try_read(&mut self) -> Option<u16> {
        let channel = self.active_channel?;
        let value = if channel < 8 {
            let data = self.adc.PCDR(channel as usize).read();
            data.VALID().then(|| data.CDATA())
        } else {
            let data = self.adc.ICDR((channel - 32) as usize).read();
            data.VALID().then(|| data.CDATA())
        };
        let value = value?;
        self.active_channel = None;
        Some(value)
    }

    /// Start a conversion and busy-wait for its result.
    pub fn read_blocking(&mut self, channel: u8) -> Result<u16, Error> {
        self.start_conversion(channel)?;
        loop {
            if let Some(value) = self.try_read() {
                return Ok(value);
            }
        }
    }

    /// Start a finite DMA sample stream for one ADC channel.
    ///
    /// The SAR ADC stores each channel in a separate `PCDR`/`ICDR`; therefore
    /// this operation repeatedly samples one channel. A heterogeneous scan
    /// requires an eDMA scatter/gather sequence with one source register per
    /// channel.
    pub fn read_dma<'a, D: Dma<T>, DM>(
        &'a mut self,
        dma: &'a mut DmaChannel<'_, D, DM>,
        channel: u8,
        samples: &'a mut [u16],
        trigger: DmaTrigger,
    ) -> Result<AdcDmaTransfer<'a, 'd, T, M, DM>, Error> {
        self.prepare_dma_channel(channel, trigger)?;
        let register = self.channel_data_ptr(channel)?;
        // SAFETY: the selected PCDR/ICDR is the data register of `T`'s
        // request, which `D` serves.
        let transfer = unsafe { dma.read_peripheral_with_request(register, samples, D::REQUEST) };
        self.enable_dma_channel(channel);
        self.start_dma_conversion(trigger);
        Ok(AdcDmaTransfer {
            adc: self,
            channel,
            transfer: Some(transfer),
        })
    }

    /// Construct a circular DMA sampler for one ADC channel.
    pub fn into_ring_buffered<'a, D: Dma<T>>(
        &'a mut self,
        dma: &'a mut DmaChannel<'_, D, Async>,
        channel: u8,
        samples: &'a mut [u16],
        trigger: DmaTrigger,
    ) -> Result<RingBufferedAdc<'a, 'd, T, M>, Error> {
        self.prepare_dma_channel(channel, trigger)?;
        let register = self.channel_data_ptr(channel)?;
        // SAFETY: the selected PCDR/ICDR is the data register of `T`'s
        // request, which `D` serves.
        let ring = unsafe { dma.read_circular(register, samples, D::REQUEST) };
        Ok(RingBufferedAdc {
            adc: self,
            channel,
            trigger,
            ring: Some(ring),
            started: false,
        })
    }

    fn prepare_dma_channel(&mut self, channel: u8, trigger: DmaTrigger) -> Result<(), Error> {
        if self.active_channel.is_some() || self.adc.MSR().read().NSTART() {
            return Err(Error::Busy);
        }
        let (normal0, normal1) = channel_masks(channel)?;
        self.adc.NCMR0().write_value(ADC_NCMR0(normal0));
        self.adc.NCMR1().write_value(ADC_NCMR1(normal1));
        self.adc.CEOCFR0().write_value(normal0);
        self.adc.CEOCFR1().write_value(normal1);
        self.adc.DMAR0().write(|w| w.0 = 0);
        self.adc.DMAR1().write(|w| w.0 = 0);
        self.adc.DMAE().modify(|w| {
            w.set_DMAEN(false);
            // Clear the request by reading its data register. This matches a
            // circular stream where the eDMA request remains enabled.
            w.set_DCLR(true);
        });
        self.adc.MCR().modify(|w| {
            w.set_OWREN(true);
            w.set_TRGEN(!matches!(trigger, DmaTrigger::SoftwareContinuous));
            w.set_EDGE(matches!(trigger, DmaTrigger::ExternalRising));
            w.set_MODE(matches!(trigger, DmaTrigger::SoftwareContinuous));
        });
        Ok(())
    }

    fn channel_data_ptr(&self, channel: u8) -> Result<*const u16, Error> {
        match channel {
            0..=7 => Ok(self.adc.PCDR(channel as usize).as_ptr().cast::<u16>()),
            32..=39 => Ok(self
                .adc
                .ICDR((channel - 32) as usize)
                .as_ptr()
                .cast::<u16>()),
            _ => Err(Error::InvalidChannel),
        }
    }

    fn enable_dma_channel(&mut self, channel: u8) {
        if channel < 8 {
            self.adc.DMAR0().modify(|w| w.0 |= 1u32 << channel);
        } else {
            self.adc.DMAR1().modify(|w| w.0 |= 1u32 << (channel - 32));
        }
        self.adc.DMAE().modify(|w| w.set_DMAEN(true));
    }

    fn start_dma_conversion(&mut self, trigger: DmaTrigger) {
        if matches!(trigger, DmaTrigger::SoftwareContinuous) {
            self.adc.MCR().modify(|w| w.set_NSTART(true));
        }
    }

    fn stop_conversion(&mut self) {
        if self.adc.MSR().read().NSTART() {
            self.adc.MCR().modify(|w| w.set_ABORTCHAIN(true));
            // Best effort: this also runs from `Drop`, which has no error to report.
            let adc = self.adc;
            let _ = Timeout::DEFAULT.spin(|| (!adc.MSR().read().NSTART()).then_some(()));
        }
        self.active_channel = None;
    }

    fn stop_dma(&mut self) {
        self.adc.DMAE().modify(|w| w.set_DMAEN(false));
        self.adc.DMAR0().write(|w| w.0 = 0);
        self.adc.DMAR1().write(|w| w.0 = 0);
        self.stop_conversion();
        self.adc.MCR().modify(|w| {
            w.set_NSTART(false);
            w.set_TRGEN(false);
            w.set_MODE(false);
        });
        self.active_channel = None;
    }
}

impl<T> Adc<'_, T, Async> {
    /// Start one regular conversion and wait for its result.
    pub async fn read(&mut self, channel: u8) -> Result<u16, Error> {
        self.start_conversion(channel)?;
        let (state, _) =
            consortium_core::log::unwrap!(self.irq, "async ADC has an interrupt binding");
        let conversion = Conversion { adc: self, state };
        state.waiting.store(true, Ordering::Release);
        conversion.adc.adc.IMR().modify(|w| w.set_MSKECH(true));
        Ok(poll_fn(|cx| {
            state.waker.register(cx.waker());
            conversion.adc.try_read().map_or(Poll::Pending, Poll::Ready)
        })
        .await)
    }
}

struct Conversion<'a, 'd, T> {
    adc: &'a mut Adc<'d, T, Async>,
    state: &'static State,
}

impl<T> Drop for Conversion<'_, '_, T> {
    fn drop(&mut self) {
        self.state.waiting.store(false, Ordering::Release);
        self.adc.adc.IMR().modify(|w| w.set_MSKECH(false));
        if self.adc.active_channel.is_some() {
            self.adc.stop_conversion();
        }
    }
}

impl<T, M> Drop for Adc<'_, T, M> {
    fn drop(&mut self) {
        if let Some((state, line)) = self.irq {
            state.waiting.store(false, Ordering::Release);
            crate::interrupt::disable_line(line);
        }
        self.adc.IMR().write_value(Default::default());
        self.stop_dma();
        self.adc.MCR().modify(|w| w.set_PWDN(true));
    }
}

fn channel_masks(channel: u8) -> Result<(u32, u32), Error> {
    match channel {
        0..=7 => Ok((1u32 << channel, 0)),
        32..=39 => Ok((0, 1u32 << (channel - 32))),
        _ => Err(Error::InvalidChannel),
    }
}

/// Finite ADC DMA sampling operation.
pub struct AdcDmaTransfer<'a, 'd, T, M, DM> {
    adc: &'a mut Adc<'d, T, M>,
    channel: u8,
    transfer: Option<Transfer<'a, DM>>,
}

impl<T, M, DM> AdcDmaTransfer<'_, '_, T, M, DM> {
    /// Busy-wait for every sample.
    pub fn wait_blocking(mut self) -> Result<(), crate::dma::Error> {
        let result =
            consortium_core::log::unwrap!(self.transfer.take(), "transfer already consumed")
                .wait_blocking();
        self.adc.stop_dma();
        result
    }

    /// Channel being sampled.
    pub const fn channel(&self) -> u8 {
        self.channel
    }
}

impl<T, M> Future for AdcDmaTransfer<'_, '_, T, M, Async> {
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
            this.adc.stop_dma();
        }
        result
    }
}

impl<T, M, DM> Drop for AdcDmaTransfer<'_, '_, T, M, DM> {
    fn drop(&mut self) {
        drop(self.transfer.take());
        self.adc.stop_dma();
    }
}

/// Circular one-channel ADC sample consumer.
pub struct RingBufferedAdc<'a, 'd, T, M> {
    adc: &'a mut Adc<'d, T, M>,
    channel: u8,
    trigger: DmaTrigger,
    ring: Option<ReadableRingBuffer<'a, u16>>,
    started: bool,
}

impl<'a, 'd, T, M> RingBufferedAdc<'a, 'd, T, M> {
    /// Enable the ADC request and begin sampling.
    pub fn start(&mut self) {
        if !self.started {
            self.adc.enable_dma_channel(self.channel);
            self.ring_mut().start();
            self.adc.start_dma_conversion(self.trigger);
            self.started = true;
        }
    }

    /// Read immediately available samples.
    pub fn read(&mut self, output: &mut [u16]) -> Result<(usize, usize), RingError> {
        self.ring_mut().read(output)
    }

    /// Fill `output` asynchronously.
    pub async fn read_exact(&mut self, output: &mut [u16]) -> Result<usize, RingError> {
        self.ring_mut().read_exact(output).await
    }

    /// Return the newest samples.
    pub fn read_latest(&mut self, output: &mut [u16]) -> Result<usize, RingError> {
        self.ring_mut().read_latest(output)
    }

    /// Number of unread samples.
    pub fn len(&self) -> Result<usize, RingError> {
        consortium_core::log::unwrap!(self.ring.as_ref(), "ring has been released").len()
    }

    /// Whether no samples are available.
    pub fn is_empty(&self) -> Result<bool, RingError> {
        consortium_core::log::unwrap!(self.ring.as_ref(), "ring has been released").is_empty()
    }

    /// Pause eDMA requests.
    pub fn pause(&mut self) {
        self.ring_mut().pause();
    }

    /// Resume eDMA requests.
    pub fn resume(&mut self) {
        self.ring_mut().resume();
    }

    /// Stop eDMA before disabling the ADC request.
    pub async fn stop(&mut self) {
        self.ring_mut().stop().await;
        self.adc.stop_dma();
        self.started = false;
    }

    fn ring_mut(&mut self) -> &mut ReadableRingBuffer<'a, u16> {
        consortium_core::log::unwrap!(self.ring.as_mut(), "ring has been released")
    }
}

impl<T, M> Drop for RingBufferedAdc<'_, '_, T, M> {
    fn drop(&mut self) {
        drop(self.ring.take());
        self.adc.stop_dma();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dma::{AnyDmaChannel, DmaState};

    #[cfg(feature = "mimx93")]
    const ADC_DMA_CHANNEL: usize = 30;
    #[cfg(any(feature = "mimx95", feature = "mimx952"))]
    const ADC_DMA_CHANNEL: usize = 7;

    #[cfg(feature = "mimx93")]
    type AdcInstance = crate::peripherals::ADC1;
    #[cfg(any(feature = "mimx95", feature = "mimx952"))]
    type AdcInstance = crate::peripherals::ADC;
    #[cfg(feature = "mimx93")]
    type AdcDmaChannel = crate::peripherals::DMA3_CH30;
    #[cfg(any(feature = "mimx95", feature = "mimx952"))]
    type AdcDmaChannel = crate::peripherals::DMA3_CH7;

    /// The ADC request is on eDMA3, so only the channel of its number serves it.
    #[test]
    fn adc_request_is_its_edma3_channel() {
        let request = <AdcDmaChannel as Dma<AdcInstance>>::REQUEST;
        assert_eq!(request.controller(), crate::dma::DmaController::Dma3);
        assert_eq!(usize::from(request.source()), ADC_DMA_CHANNEL);
    }

    #[test]
    fn finite_dma_configures_and_cleans_adc_requests() {
        static STATE: DmaState = DmaState::new();
        let mut adc_registers = [0u32; 0x100];
        let words = ((ADC_DMA_CHANNEL + 2) * 0x1_0000) / 4;
        let mut dma_registers = std::vec![0u32; words];

        // SAFETY: both fake register blocks are exclusively owned by the test.
        // SAFETY: the fake ADC registers are word-aligned, cover every offset
        // the driver touches, and outlive the driver built over them.
        let mut adc = Adc::<AdcInstance, Blocking>::over(unsafe {
            ADC::from_ptr(adc_registers.as_mut_ptr().cast())
        });
        // The allocation covers the management page plus every channel page.
        let mut dma = DmaChannel::<AdcDmaChannel, Async>::assume(AnyDmaChannel::claim(
            crate::dma::DmaController::Dma3,
            dma_registers.as_mut_ptr().cast(),
            ADC_DMA_CHANNEL,
            &STATE,
        ));
        let mut samples = [0u16; 4];

        {
            let transfer = adc
                .read_dma(&mut dma, 3, &mut samples, DmaTrigger::SoftwareContinuous)
                .unwrap();
            assert_eq!(adc_registers[0x44 / 4], 1 << 3);
            assert_eq!(adc_registers[0x40 / 4] & 0x3, 0x3);
            assert_ne!(adc_registers[0] & (1 << 24), 0);
            drop(transfer);
        }

        assert_eq!(adc_registers[0x44 / 4], 0);
        assert_eq!(adc_registers[0x40 / 4] & 0x1, 0);
        assert_eq!(adc_registers[0] & (1 << 24), 0);
    }
}
