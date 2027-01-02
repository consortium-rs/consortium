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

//! Polling and DMA-streaming ADC driver for STM32MP2 ADC instances.
//!
//! RCC clock selection and GPIO analog-mode setup remain the caller's
//! responsibility.
//!
//! A useful DMA smoke test configures a TIM trigger output as the ADC regular
//! external trigger, captures a slow ramp into a circular buffer, and checks
//! that every scan contains the configured channel count without overruns.

use core::future::poll_fn;
use core::marker::PhantomData;
use core::sync::atomic::{AtomicBool, Ordering};
use core::task::Poll;

use embassy_hal_internal::Peri;
use embassy_sync::waitqueue::AtomicWaker;
use pac::peripherals::adc::{ADC, ADC_CFGR1, ADC_CR, ADC_PCSEL, ADC_SMPR1, ADC_SMPR2};

use crate::hal::line::Line;
use crate::hal::mode::{Async, Blocking};
use crate::hal::timeout::Timeout;
use crate::interrupt::typelevel::{Binding, Handler, InterruptSignal};
use crate::pac;

/// Conversion resolution.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Resolution {
    /// 12-bit conversion.
    #[default]
    Bits12,
    /// 10-bit conversion.
    Bits10,
    /// 8-bit conversion.
    Bits8,
    /// 6-bit conversion.
    Bits6,
}

impl Resolution {
    const fn bits(self) -> u8 {
        match self {
            Self::Bits12 => 0,
            Self::Bits10 => 1,
            Self::Bits8 => 2,
            Self::Bits6 => 3,
        }
    }
}

/// The shared ADC clock is configured by the platform.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct HwConfig;

/// ADC setup for single regular conversions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Config {
    /// Output resolution.
    pub resolution: Resolution,
    /// Sampling-time selector applied to every channel (`0..=7`).
    pub sample_time: u8,
    /// Calibrate the ADC before enabling it.
    pub calibrate: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            resolution: Resolution::Bits12,
            sample_time: 7,
            calibrate: true,
        }
    }
}

/// ADC operation error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Error {
    /// The STM32MP2 regular sequencer accepts channels 0-19.
    InvalidChannel,
    /// A regular conversion is already active.
    Busy,
    /// A regular sequence must contain between 1 and 16 valid channels.
    InvalidSequence,
    /// A DMA buffer does not contain a whole number of ADC scans.
    InvalidBufferLength,
}

/// Polling ADC driver over instance `T`.
pub struct Adc<'d, T, M> {
    adc: ADC,
    /// The RCC gate, released after [`Drop`] has disabled the converter.
    _claim: crate::claim::Claim,
    active: bool,
    irq: Option<(&'static State, Line)>,
    _instance: PhantomData<(&'d mut T, M)>,
}

pub(crate) struct State {
    waiting: AtomicBool,
    waker: AtomicWaker,
}

/// Crate-internal half of [`Instance`]: visible to the generated bindings that
/// implement it, sealed against downstream crates.
pub(crate) trait SealedInstance {
    /// This instance's register block, at its database-resolved base.
    fn regs() -> ADC;
    fn state() -> &'static State;
}

::consortium_hal::lines! {
    /// Interrupt lines of an ADC instance.
    pub struct Lines {
        /// This instance's interrupt line.
        irq,
    }
}

/// An ADC instance the [`Adc`] driver can drive.
///
/// Implemented by the generated peripheral singletons; sealed so the base
/// address stays single-sourced from the chip database.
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
macro_rules! impl_adc {
    ($instance:ident, $base:expr, $lines:tt) => {
        ::consortium_hal::impl_signals!(crate, adc, $instance, $lines);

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
    /// A DMA channel that can serve `T`'s regular-conversion request.
    Dma
);

// CR[5:0] are set-only commands. Carrying a read-back 1 into another
// command can reissue it, for example ADSTART while requesting ADSTP.
fn write_control(adc: ADC, configure: impl FnOnce(&mut ADC_CR)) {
    adc.CR().modify(|w| {
        w.0 &= !0x3f;
        configure(w);
    });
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
impl<T: Instance + InterruptSignal<signal::irq>> Handler<T::Interrupt> for InterruptHandler<T> {
    unsafe fn on_interrupt() {
        let state = T::state();
        if !state.waiting.load(Ordering::Acquire) {
            return;
        }
        let adc = T::regs();
        if adc.IER().read().EOCIE() && adc.ISR().read().EOC() {
            // Leave EOC and the sample for try_read().
            adc.IER().modify(|w| w.set_EOCIE(false));
            state.waker.wake();
        }
    }
}

impl<'d, T: Instance> Adc<'d, T, Blocking> {
    /// Configure the ADC for polling, claiming its RCC gate. The platform sets
    /// its kernel clock.
    pub fn new_blocking(
        peri: impl crate::IntoAssigned<Assigned = crate::Assigned<'d, T>>,
        config: Config,
    ) -> Result<Self, crate::claim::ClaimError>
    where
        T: 'd,
    {
        crate::claim::check::<T>()?;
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
        _hw: HwConfig,
        config: Config,
    ) -> Result<Self, crate::claim::ClaimError> {
        Self::new_inner(peri, config)
    }
}

impl<'d, T: Instance + InterruptSignal<signal::irq>> Adc<'d, T, Async> {
    /// Configure the ADC for interrupt-driven reads and enable its bound line.
    pub fn new(
        peri: impl crate::IntoAssigned<Assigned = crate::Assigned<'d, T>>,
        irqs: impl Binding<T::Interrupt, InterruptHandler<T>>,
        config: Config,
    ) -> Result<Self, crate::claim::ClaimError>
    where
        T: 'd,
    {
        crate::claim::check::<T>()?;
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
        _hw: HwConfig,
        config: Config,
    ) -> Result<Self, crate::claim::ClaimError> {
        let mut adc = Self::new_inner(peri, config)?;
        adc.irq = Some((T::state(), T::LINE));
        // SAFETY: the binding proves the vector calls this ADC's handler.
        unsafe { crate::interrupt::enable_line(T::LINE) };
        Ok(adc)
    }
}

impl<'d, T: Instance, M> Adc<'d, T, M> {
    fn new_inner(_peri: Peri<'d, T>, config: Config) -> Result<Self, crate::claim::ClaimError> {
        assert!(config.sample_time <= 7);
        let claim = crate::claim::enable::<T>()?;
        let adc = T::regs();

        adc.IER().write_value(Default::default());
        adc.ISR().write(|w| w.set_ADRDY(true));
        write_control(adc, |w| w.set_DEEPPWD(false));
        if config.calibrate {
            write_control(adc, |w| {
                w.set_ADCALDIF(false);
                w.set_ADCAL(true);
            });
            while adc.CR().read().ADCAL() {}
        }

        adc.CFGR1()
            .write_value(ADC_CFGR1((config.resolution.bits() as u32) << 2));
        adc.SMPR1()
            .write_value(ADC_SMPR1(repeat_sample_time(config.sample_time, 10)));
        adc.SMPR2()
            .write_value(ADC_SMPR2(repeat_sample_time(config.sample_time, 10)));
        write_control(adc, |w| w.set_ADEN(true));
        while !adc.ISR().read().ADRDY() {}
        // ADRDY is write-one-to-clear.
        adc.ISR().write(|w| w.set_ADRDY(true));

        Ok(Self::over(adc, claim))
    }
}

impl<'d, T, M> Adc<'d, T, M> {
    /// Build a driver over a register block: the singleton's in [`Adc::new`],
    /// or a plain array standing in for the ADC in tests.
    fn over(adc: ADC, claim: crate::claim::Claim) -> Self {
        Self {
            adc,
            _claim: claim,
            active: false,
            irq: None,
            _instance: PhantomData,
        }
    }

    /// Start one software-triggered regular conversion.
    pub fn start_conversion(&mut self, channel: u8) -> Result<(), Error> {
        if channel > 19 {
            return Err(Error::InvalidChannel);
        }
        if self.active || self.adc.CR().read().ADSTART() {
            return Err(Error::Busy);
        }

        self.adc.PCSEL().write_value(ADC_PCSEL(1u32 << channel));
        self.adc.SQR1().write(|w| {
            w.set_L(0);
            w.set_SQ1(channel);
        });
        // Clear stale completion/overrun flags before starting.
        self.adc.ISR().write(|w| {
            w.set_EOC(true);
            w.set_EOS(true);
            w.set_OVR(true);
        });
        self.active = true;
        write_control(self.adc, |w| w.set_ADSTART(true));
        Ok(())
    }

    /// Return the completed sample, or `None` while conversion is in progress.
    pub fn try_read(&mut self) -> Option<u16> {
        if !self.active || !self.adc.ISR().read().EOC() {
            return None;
        }
        self.active = false;
        Some(self.adc.DR().read().RDATA() as u16)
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

    fn stop_conversion(&mut self) {
        if self.adc.CR().read().ADSTART() {
            write_control(self.adc, |w| w.set_ADSTP(true));
            // Best effort: this also runs from `Drop`, which has no error to report.
            let adc = self.adc;
            let _ = Timeout::DEFAULT.spin(|| (!adc.CR().read().ADSTART()).then_some(()));
        }
        self.active = false;
    }

    /// Configure the regular conversion sequence.
    pub fn configure_sequence(&mut self, channels: &[u8]) -> Result<(), Error> {
        if channels.is_empty() || channels.len() > 16 || channels.iter().any(|&ch| ch > 19) {
            return Err(Error::InvalidSequence);
        }
        let mut selected = 0u32;
        for &channel in channels {
            selected |= 1 << channel;
        }
        self.adc.PCSEL().write_value(ADC_PCSEL(selected));
        self.adc.SQR1().write(|w| {
            w.set_L((channels.len() - 1) as u8);
            if let Some(&value) = channels.first() {
                w.set_SQ1(value);
            }
            if let Some(&value) = channels.get(1) {
                w.set_SQ2(value);
            }
            if let Some(&value) = channels.get(2) {
                w.set_SQ3(value);
            }
            if let Some(&value) = channels.get(3) {
                w.set_SQ4(value);
            }
        });
        self.adc.SQR2().write(|w| {
            if let Some(&value) = channels.get(4) {
                w.set_SQ5(value);
            }
            if let Some(&value) = channels.get(5) {
                w.set_SQ6(value);
            }
            if let Some(&value) = channels.get(6) {
                w.set_SQ7(value);
            }
            if let Some(&value) = channels.get(7) {
                w.set_SQ8(value);
            }
            if let Some(&value) = channels.get(8) {
                w.set_SQ9(value);
            }
        });
        self.adc.SQR3().write(|w| {
            if let Some(&value) = channels.get(9) {
                w.set_SQ10(value);
            }
            if let Some(&value) = channels.get(10) {
                w.set_SQ11(value);
            }
            if let Some(&value) = channels.get(11) {
                w.set_SQ12(value);
            }
            if let Some(&value) = channels.get(12) {
                w.set_SQ13(value);
            }
            if let Some(&value) = channels.get(13) {
                w.set_SQ14(value);
            }
        });
        self.adc.SQR4().write(|w| {
            if let Some(&value) = channels.get(14) {
                w.set_SQ15(value);
            }
            if let Some(&value) = channels.get(15) {
                w.set_SQ16(value);
            }
        });
        Ok(())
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
        conversion.adc.adc.IER().modify(|w| w.set_EOCIE(true));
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
        self.adc.adc.IER().modify(|w| w.set_EOCIE(false));
        if self.adc.active {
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
        self.adc.IER().write_value(Default::default());
        self.stop_dma();
        if self.adc.CR().read().ADEN() {
            write_control(self.adc, |w| w.set_ADDIS(true));
            let adc = self.adc;
            let _ = Timeout::DEFAULT.spin(|| (!adc.CR().read().ADEN()).then_some(()));
        }
    }
}

mod dma_support {
    use crate::dma::{DmaChannel, DmaNode, Error as TransferError, ReadableRingBuffer, RingError};

    use super::{Adc, Async, Dma, Error, write_control};

    /// ADC regular trigger configuration.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    #[cfg_attr(feature = "defmt", derive(defmt::Format))]
    pub enum Trigger {
        /// Run scans continuously after a software start.
        SoftwareContinuous,
        /// Start a scan on an ADC external trigger selector.
        External {
            /// Raw `EXTSEL` value from the reference manual.
            source: u8,
            /// Active edge.
            edge: TriggerEdge,
        },
    }

    /// External trigger edge.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    #[cfg_attr(feature = "defmt", derive(defmt::Format))]
    #[repr(u8)]
    pub enum TriggerEdge {
        Rising = 1,
        Falling = 2,
        Both = 3,
    }

    /// Finite ADC DMA error.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    #[cfg_attr(feature = "defmt", derive(defmt::Format))]
    pub enum DmaError {
        Adc(Error),
        Transfer(TransferError),
    }

    impl From<Error> for DmaError {
        fn from(value: Error) -> Self {
            Self::Adc(value)
        }
    }

    impl From<TransferError> for DmaError {
        fn from(value: TransferError) -> Self {
            Self::Transfer(value)
        }
    }

    struct AdcDmaGuard<'a, 'd, T, M> {
        adc: &'a mut Adc<'d, T, M>,
    }

    impl<T, M> Drop for AdcDmaGuard<'_, '_, T, M> {
        fn drop(&mut self) {
            self.adc.stop_dma();
        }
    }

    impl<'d, T, M> Adc<'d, T, M> {
        fn prepare_dma(
            &mut self,
            channels: &[u8],
            samples: usize,
            circular: bool,
            trigger: Trigger,
        ) -> Result<(), Error> {
            if self.active || self.adc.CR().read().ADSTART() {
                return Err(Error::Busy);
            }
            self.configure_sequence(channels)?;
            if samples == 0 || !samples.is_multiple_of(channels.len()) {
                return Err(Error::InvalidBufferLength);
            }
            self.adc.CFGR1().modify(|w| {
                w.set_DMNGT(if circular { 3 } else { 1 });
                w.set_OVRMOD(circular);
                match trigger {
                    Trigger::SoftwareContinuous => {
                        w.set_CONT(circular || samples > channels.len());
                        w.set_EXTEN(0);
                    }
                    Trigger::External { source, edge } => {
                        assert!(source < 32);
                        w.set_CONT(false);
                        w.set_EXTSEL(source);
                        w.set_EXTEN(edge as u8);
                    }
                }
            });
            self.adc.ISR().write(|w| {
                w.set_EOC(true);
                w.set_EOS(true);
                w.set_OVR(true);
            });
            self.active = true;
            Ok(())
        }

        pub(super) fn stop_dma(&mut self) {
            self.stop_conversion();
            self.adc.CFGR1().modify(|w| {
                w.set_DMNGT(0);
                w.set_CONT(false);
                w.set_EXTEN(0);
            });
            self.active = false;
        }

        fn data_pointer(&self) -> *const u16 {
            self.adc.DR().as_ptr().cast()
        }

        /// Read one or more complete regular scans with HPDMA.
        pub async fn read_dma<D: Dma<T>>(
            &mut self,
            dma: &mut DmaChannel<'_, D, Async>,
            channels: &[u8],
            samples: &mut [u16],
        ) -> Result<(), DmaError> {
            self.prepare_dma(channels, samples.len(), false, Trigger::SoftwareContinuous)?;
            let pointer = self.data_pointer();
            let guard = AdcDmaGuard { adc: self };
            // SAFETY: DR is the regular ADC data register associated with
            // `T`'s request, which `D` serves.
            let transfer = unsafe { dma.read_peripheral(pointer, samples, D::REQUEST) };
            write_control(guard.adc.adc, |w| w.set_ADSTART(true));
            let result = transfer.await;
            guard.adc.active = false;
            result.map_err(Into::into)
        }

        /// Blocking form of [`Adc::read_dma`].
        pub fn read_dma_blocking<D: Dma<T>, DM>(
            &mut self,
            dma: &mut DmaChannel<'_, D, DM>,
            channels: &[u8],
            samples: &mut [u16],
        ) -> Result<(), DmaError> {
            self.prepare_dma(channels, samples.len(), false, Trigger::SoftwareContinuous)?;
            let pointer = self.data_pointer();
            let guard = AdcDmaGuard { adc: self };
            // SAFETY: DR is the regular ADC DMA source of the request `D`
            // serves.
            let transfer = unsafe { dma.read_peripheral(pointer, samples, D::REQUEST) };
            write_control(guard.adc.adc, |w| w.set_ADSTART(true));
            let result = transfer.wait_blocking();
            guard.adc.active = false;
            result.map_err(Into::into)
        }

        /// Consume this ADC into a continuous DMA sampling stream.
        pub fn into_ring_buffered<'a, D: Dma<T>>(
            mut self,
            dma: &'a mut DmaChannel<'_, D, Async>,
            node: &'a mut DmaNode,
            buffer: &'a mut [u16],
            channels: &[u8],
            trigger: Trigger,
        ) -> Result<RingBufferedAdc<'a, 'd, T, M>, Error> {
            if buffer.len() < 2
                || !buffer.len().is_multiple_of(2)
                || buffer.len() > crate::dma::MAX_TRANSFER / core::mem::size_of::<u16>()
            {
                return Err(Error::InvalidBufferLength);
            }
            self.prepare_dma(channels, buffer.len(), true, trigger)?;
            let pointer = self.data_pointer();
            // SAFETY: DR and the request `D` serves form a valid DMA source.
            let ring = unsafe { dma.read_circular(pointer, buffer, D::REQUEST, node) };
            Ok(RingBufferedAdc {
                adc: self,
                ring,
                channels: channels.len() as u8,
            })
        }
    }

    /// Continuous ADC scan ring.
    pub struct RingBufferedAdc<'a, 'd, T, M> {
        adc: Adc<'d, T, M>,
        ring: ReadableRingBuffer<'a, u16>,
        channels: u8,
    }

    impl<T, M> RingBufferedAdc<'_, '_, T, M> {
        pub fn start(&mut self) {
            self.ring.start();
            write_control(self.adc.adc, |w| w.set_ADSTART(true));
        }

        pub fn read(&mut self, samples: &mut [u16]) -> Result<(usize, usize), RingError> {
            self.ring.read(samples)
        }

        pub async fn read_exact(&mut self, samples: &mut [u16]) -> Result<usize, RingError> {
            self.ring.read_exact(samples).await
        }

        pub fn read_latest(&mut self, samples: &mut [u16]) -> Result<usize, RingError> {
            self.ring.read_latest(samples)
        }

        pub const fn channels_per_scan(&self) -> u8 {
            self.channels
        }

        pub const fn capacity(&self) -> usize {
            self.ring.capacity()
        }

        pub fn pause(&mut self) {
            self.ring.pause();
        }

        pub fn resume(&mut self) {
            self.ring.resume();
        }

        pub async fn stop(&mut self) {
            self.ring.stop().await;
            self.adc.stop_dma();
        }
    }

    impl<T, M> Drop for RingBufferedAdc<'_, '_, T, M> {
        fn drop(&mut self) {
            self.adc.stop_dma();
        }
    }

    #[cfg(test)]
    mod tests {
        use super::{Adc, Trigger, TriggerEdge};
        use crate::pac::peripherals::adc::ADC;

        fn adc(
            registers: &mut [u32; 128],
        ) -> Adc<'_, crate::peripherals::ADC1, crate::hal::mode::Blocking> {
            // SAFETY: `registers` is a 512-byte, 4-byte-aligned array standing in
            // for the ADC register block; it covers every offset the driver
            // touches, and the `&mut` borrow keeps it alive and unaliased for the
            // returned driver's lifetime.
            let adc = unsafe { ADC::from_ptr(registers.as_mut_ptr().cast()) };
            Adc::over(
                adc,
                crate::claim::enable::<crate::peripherals::ADC1>().unwrap(),
            )
        }

        #[test]
        fn circular_external_trigger_configures_data_management() {
            let mut registers = [0u32; 128];
            let mut adc = adc(&mut registers);
            adc.prepare_dma(
                &[2, 3],
                8,
                true,
                Trigger::External {
                    source: 7,
                    edge: TriggerEdge::Falling,
                },
            )
            .unwrap();
            let cfgr = adc.adc.CFGR1().read().0;
            assert_eq!(cfgr & 0x3, 3);
            assert_eq!((cfgr >> 5) & 0x1f, 7);
            assert_eq!((cfgr >> 10) & 0x3, 2);
            assert_ne!(cfgr & (1 << 12), 0);
            assert_eq!(cfgr & (1 << 13), 0);
        }

        #[test]
        fn rejects_partial_scan_buffer() {
            let mut registers = [0u32; 128];
            let mut adc = adc(&mut registers);
            assert!(
                adc.prepare_dma(&[1, 2, 3], 8, true, Trigger::SoftwareContinuous)
                    .is_err()
            );
        }
    }
}

pub use dma_support::{DmaError, RingBufferedAdc, Trigger, TriggerEdge};

const fn repeat_sample_time(sample_time: u8, channels: u8) -> u32 {
    let mut value = 0u32;
    let mut channel = 0u8;
    while channel < channels {
        value |= (sample_time as u32) << (channel * 3);
        channel += 1;
    }
    value
}

#[cfg(test)]
mod tests {
    use super::{Adc, repeat_sample_time, write_control};
    use crate::pac::peripherals::adc::ADC;

    #[test]
    fn sample_time_is_repeated_for_all_channels() {
        assert_eq!(repeat_sample_time(0b101, 3), 0b101_101_101);
        assert_eq!(repeat_sample_time(7, 10), 0x3fff_ffff);
    }

    #[test]
    fn stop_command_does_not_reissue_start() {
        let mut registers = [0u32; 128];
        // SAFETY: the fake ADC register block is exclusively owned by the test.
        let adc = unsafe { ADC::from_ptr(registers.as_mut_ptr().cast()) };
        adc.CR().write(|w| {
            w.set_ADEN(true);
            w.set_ADSTART(true);
        });
        write_control(adc, |w| w.set_ADSTP(true));
        assert_eq!(adc.CR().read().0 & 0x3f, 1 << 4);
    }

    #[test]
    fn sequence_spans_all_four_registers() {
        let mut registers = [0u32; 128];
        // SAFETY: `registers` is a 512-byte, 4-byte-aligned array standing in for the
        // ADC register block; it covers every offset `configure_sequence` writes, and
        // it outlives `driver`, which is the only holder of the pointer.
        let adc = unsafe { ADC::from_ptr(registers.as_mut_ptr().cast()) };
        let claim = crate::claim::enable::<crate::peripherals::ADC1>().unwrap();
        let mut driver =
            Adc::<crate::peripherals::ADC1, crate::hal::mode::Blocking>::over(adc, claim);
        let channels = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15];
        driver.configure_sequence(&channels).unwrap();
        assert_eq!(registers[0x30 / 4] & 0xf, 15);
        assert_eq!((registers[0x30 / 4] >> 6) & 0x1f, 0);
        assert_eq!((registers[0x34 / 4] >> 24) & 0x1f, 8);
        assert_eq!((registers[0x38 / 4] >> 24) & 0x1f, 13);
        assert_eq!(registers[0x3c / 4] & 0x1f, 14);
        assert_eq!((registers[0x3c / 4] >> 6) & 0x1f, 15);
    }
}
