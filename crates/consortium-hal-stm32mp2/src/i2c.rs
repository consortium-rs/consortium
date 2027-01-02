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

//! I2C master driver backed by an STM32MP2 I2C (v2) instance.
//!
//! Select an instance by handing its peripheral singleton to a constructor.
//! [`I2c::new_blocking`] needs nothing else and gives an `I2c<'d, T, Blocking>`
//! with the blocking transfers ([`embedded_hal::i2c::I2c`]). [`I2c::new`] also
//! takes the binding that proves the instance's vector reaches
//! [`InterruptHandler`], and gives an `I2c<'d, T, Async>` that adds the async
//! transfers ([`embedded_hal_async::i2c::I2c`]):
//!
//! ```ignore
//! consortium_hal_stm32mp2::bind_interrupts!(struct Irqs {
//!     I2C2 => i2c::InterruptHandler<peripherals::I2C2>;
//! });
//!
//! let p = consortium_hal_stm32mp2::init();
//! let hw = i2c::HwConfig { frequency: 100_000 };
//! // SAFETY: The clock and SCL rates match this instance's platform setup.
//! let mut i2c = unsafe { I2c::new_raw(p.I2C2, Irqs, hw, I2C2_CLOCK_HZ, i2c::Config::default()) }?;
//! i2c.write(0x50u8, &[0x00]).await?;
//! ```
//!
//! The async constructor enables the instance's interrupt line, and dropping
//! the driver disables the controller and that line again. A driver borrows
//! its singleton for `'d`, so `I2c::new_blocking(p.I2C2.reborrow(), …)` hands
//! the instance back when the driver goes out of scope.
//! [`SetConfig`] changes
//! the timeout of a live driver.
//!
//! The controller accepts seven-bit (`u8`) and ten-bit (`u16`) addresses.
//! A transaction follows the `embedded-hal` contract: each run of consecutive
//! same-direction operations goes out as one segment, with a repeated START
//! only where the direction changes, and a single STOP at the end. A transfer
//! that fails, or an async one that is dropped mid-flight, releases the bus and
//! resets the controller before returning, so the next transaction starts from
//! idle.
//!
//! Every blocking wait, including the DMA paths, is bounded by
//! [`Config::timeout`] and fails with [`Error::Timeout`] if the bus stalls.
//!
//! [`I2c::write_dma`] and [`I2c::read_dma`] stream a
//! transfer through an HPDMA channel instead of byte by byte, in either mode.
//! The channel must implement [`TxDma<T>`] or [`RxDma<T>`] for the instance, so
//! the request line comes from the chip's signal database rather than the
//! caller:
//!
//! ```ignore
//! let hw = i2c::HwConfig { frequency: 100_000 };
//! // SAFETY: The clock and SCL rates match this instance's platform setup.
//! let mut i2c = unsafe { I2c::new_blocking_raw(p.I2C2, hw, I2C2_CLOCK_HZ, i2c::Config::default()) }?;
//! let mut dma = DmaChannel::new_blocking(p.HPDMA1_Channel0)?;
//! i2c.write_dma(0x50, &bytes, &mut dma)?;
//! ```

use core::future::poll_fn;
use core::marker::PhantomData;
use core::task::Poll;

use embassy_embedded_hal::SetConfig;
use embassy_hal_internal::Peri;
use embassy_sync::waitqueue::AtomicWaker;
use embedded_hal::i2c::{
    ErrorKind, ErrorType, NoAcknowledgeSource, Operation, SevenBitAddress, TenBitAddress,
};
use pac::peripherals::i2c::{I2C, I2C_CR1, I2C_ISR, I2C_TXDR};

use crate::hal::interrupt::typelevel::{Binding, Handler, InterruptSignal};
use crate::hal::line::Line;
use crate::hal::timeout::Timeout;
use crate::mode::{Async, Blocking, Mode};
use crate::pac;

/// `CR2.RD_WRN` (bit 10) selects a read transfer; the PAC does not name it.
const CR2_RD_WRN: u32 = 1 << 10;

/// Maximum byte count a single transfer setup can request (`NBYTES` is 8-bit).
const MAX_NBYTES: usize = 255;

pub use consortium_hal::bus::i2c::{Address, Device, DeviceHwConfig, I2cDevice};
pub use consortium_hal::bus::{DeviceError, SharedBus};

mod dma_transfer;
mod target;
pub use target::{Command, I2cTarget};

/// I2C transfer error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[non_exhaustive]
pub enum Error {
    /// The address does not fit the selected address mode.
    InvalidAddress,
    /// The target response does not match the pending command.
    UnexpectedCommand,
    /// The controller sent more bytes than the target's buffer could hold.
    TargetBufferTooSmall,
    /// A byte was not acknowledged by the target.
    Nack,
    /// Arbitration was lost to another master.
    ArbitrationLoss,
    /// A bus error (misplaced START/STOP) was detected.
    Bus,
    /// A blocking wait ran out of its [`Timeout`] budget.
    Timeout,
    /// The DMA channel reported a transfer error.
    Dma(crate::dma::Error),
}

impl embedded_hal::i2c::Error for Error {
    fn kind(&self) -> ErrorKind {
        match self {
            Error::Nack => ErrorKind::NoAcknowledge(NoAcknowledgeSource::Unknown),
            Error::ArbitrationLoss => ErrorKind::ArbitrationLoss,
            Error::Bus => ErrorKind::Bus,
            Error::InvalidAddress
            | Error::UnexpectedCommand
            | Error::TargetBufferTooSmall
            | Error::Timeout => ErrorKind::Other,
            Error::Dma(_) => ErrorKind::Other,
        }
    }
}

/// AUTOEND is off. Only the explicit STOP at the end of a transfer
/// may complete successfully with STOPF set.
#[derive(Clone, Copy)]
enum Event {
    Tx,
    Rx,
    Complete,
    Reload,
    Stop,
}

impl Event {
    fn arm(self, cr1: &mut I2C_CR1) {
        cr1.set_NACKIE(true);
        cr1.set_ERRIE(true);
        cr1.set_STOPIE(true);
        match self {
            Self::Tx => cr1.set_TXIE(true),
            Self::Rx => cr1.set_RXIE(true),
            Self::Complete | Self::Reload => cr1.set_TCIE(true),
            Self::Stop => {}
        }
    }

    fn ready(self, isr: I2C_ISR) -> Result<bool, Error> {
        check_error(isr, matches!(self, Self::Stop))?;
        Ok(match self {
            Self::Tx => isr.TXIS(),
            Self::Rx => isr.RXNE(),
            Self::Complete => isr.TC(),
            Self::Reload => isr.TCR(),
            Self::Stop => isr.STOPF(),
        })
    }
}

// Leave flags for RecoverGuard. In particular a NACK generates a STOP of
// its own, so the more specific errors take precedence over STOPF.
fn check_error(isr: I2C_ISR, expect_stop: bool) -> Result<(), Error> {
    if isr.NACKF() {
        return Err(Error::Nack);
    }
    if isr.ARLO() {
        return Err(Error::ArbitrationLoss);
    }
    if isr.BERR() || isr.OVR() || (isr.STOPF() && !expect_stop) {
        return Err(Error::Bus);
    }
    Ok(())
}

/// Platform-owned hardware configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct HwConfig {
    pub frequency: u32,
}

/// Bus configuration, applied by the constructors and by
/// [`SetConfig::set_config`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[non_exhaustive]
pub struct Config {
    /// Bound on every blocking wait: one byte, the free bus, the STOP, a DMA
    /// transfer. Default [`Timeout::DEFAULT`].
    pub timeout: Timeout,
    /// SCL rise time in nanoseconds. Defaults to the limit for the bus mode.
    pub rise_ns: Option<u32>,
    /// SCL fall time in nanoseconds. Defaults to the limit for the bus mode.
    pub fall_ns: Option<u32>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            timeout: Timeout::DEFAULT,
            rise_ns: None,
            fall_ns: None,
        }
    }
}

/// A [`Config`] the instance cannot run at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[non_exhaustive]
pub enum ConfigError {
    /// The claim was refused: the RIF CID filter grants the instance to another
    /// compartment, or an installed claim backend refused its clock gate.
    NotGranted(crate::claim::ClaimError),
    /// No `TIMINGR` setting reaches [`HwConfig::frequency`] from the kernel
    /// clock while respecting the selected bus mode and edge times.
    FrequencyOutOfRange,
    /// The target address is reserved or exceeds the selected width.
    InvalidTargetAddress,
}

/// I2C `TIMINGR` field values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Timing {
    presc: u8,
    scll: u8,
    sclh: u8,
    scldel: u8,
    sdadel: u8,
    fast_plus: bool,
}

/// Compute the phase counts and setup/hold windows for TIMINGR using the
/// STM32 synchronization and filter delay model (Linux i2c-stm32f7).
fn timing(clock_hz: u32, frequency: u32, config: Config) -> Result<Timing, ConfigError> {
    let (low, high, rise_max, fall_max, setup, valid): (u64, u64, u32, u32, u64, u64) =
        match frequency {
            1..=100_000 => (4700, 4000, 1000, 300, 250, 3450),
            100_001..=400_000 => (1300, 600, 300, 300, 100, 900),
            400_001..=1_000_000 => (500, 260, 120, 120, 50, 450),
            _ => return Err(ConfigError::FrequencyOutOfRange),
        };
    let rise = u64::from(config.rise_ns.unwrap_or(rise_max));
    let fall = u64::from(config.fall_ns.unwrap_or(fall_max));
    if clock_hz == 0 || rise > u64::from(rise_max) || fall > u64::from(fall_max) {
        return Err(ConfigError::FrequencyOutOfRange);
    }

    // Keep sub-nanosecond precision when comparing clock and line timings.
    const PS_PER_SEC: u64 = 1_000_000_000_000;
    let clock = PS_PER_SEC / u64::from(clock_hz);
    let period = PS_PER_SEC.div_ceil(u64::from(frequency));
    let fast_plus = frequency > 400_000;
    // With the analog filter enabled its worst-case delay eats into the
    // Fast-mode Plus data-valid window. Use the digital path for that mode.
    let (filter_min, filter_max) = if fast_plus { (0, 0) } else { (50_000, 260_000) };
    let sync = 2 * clock + filter_min;
    let sdadel_min = (fall * 1000).saturating_sub(filter_min + 3 * clock);
    let sdadel_max = (valid * 1000).saturating_sub(rise * 1000 + filter_max + 4 * clock);
    let minimum_high = (high * 1000).max(clock + 1);
    let minimum_low = (low * 1000).max(4 * clock + 1);
    let required = period.saturating_sub(2 * sync + (rise + fall) * 1000);
    let mut best = None;
    for presc in 0..=15 {
        let tick = clock * (u64::from(presc) + 1);
        let scldel = ((rise + setup) * 1000).div_ceil(tick);
        let sdadel = sdadel_min.saturating_sub(clock).div_ceil(tick);
        if scldel > 16 || sdadel > 15 || sdadel * tick + clock > sdadel_max {
            continue;
        }
        let total = required.div_ceil(tick);
        let high_count = minimum_high.saturating_sub(sync).div_ceil(tick).max(1);
        let low_count = minimum_low.saturating_sub(sync).div_ceil(tick).max(1);
        let sclh = (total / 2)
            .min(total.saturating_sub(low_count))
            .max(high_count)
            .max(total.saturating_sub(256));
        let scll = total.saturating_sub(sclh).max(low_count);
        if sclh > 256 || scll > 256 {
            continue;
        }
        let duration = (sclh + scll) * tick;
        if best.is_none_or(|(previous, _)| duration < previous) {
            best = Some((
                duration,
                Timing {
                    presc,
                    scll: (scll - 1) as u8,
                    sclh: (sclh - 1) as u8,
                    scldel: (scldel - 1) as u8,
                    sdadel: sdadel as u8,
                    fast_plus,
                },
            ));
        }
    }
    best.map(|(_, timing)| timing)
        .ok_or(ConfigError::FrequencyOutOfRange)
}

/// Program the timing of a disabled controller, then enable it.
fn program(r: I2C, t: Timing) {
    r.TIMINGR().write(|w| {
        w.set_PRESC(t.presc);
        w.set_SCLL(t.scll);
        w.set_SCLH(t.sclh);
        w.set_SCLDEL(t.scldel);
        w.set_SDADEL(t.sdadel);
    });
    r.CR1().modify(|w| {
        w.set_FMP(t.fast_plus);
        w.set_ANFOFF(t.fast_plus);
        w.set_PE(true);
    });
}

/// Clear `PE`, which resets the state machine, and wait until it reads back
/// cleared: it takes a few APB cycles.
fn disable(r: I2C) {
    r.CR1().modify(|w| w.set_PE(false));
    let mut spins = RECOVERY_SPINS;
    while spins > 0 && r.CR1().read().PE() {
        spins -= 1;
    }
}

/// Per-instance interrupt state shared between an [`I2c`] and its IRQ handler.
pub struct State {
    waker: AtomicWaker,
}

impl State {
    /// Create an empty state suitable for a `static`.
    pub(crate) const fn new() -> Self {
        Self {
            waker: AtomicWaker::new(),
        }
    }

    /// Handle the I2C instance's interrupt.
    ///
    /// Disables every enabled interrupt whose flag is asserted and wakes the
    /// pending transfer, which re-enables the ones it still needs on the next
    /// poll.
    fn on_interrupt(&self, r: I2C) {
        let isr = r.ISR().read();
        let cr1 = r.CR1().read();
        let fire = (cr1.ADDRIE() && isr.ADDR())
            || (cr1.TXIE() && isr.TXIS())
            || (cr1.RXIE() && isr.RXNE())
            || (cr1.TCIE() && (isr.TC() || isr.TCR()))
            || (cr1.STOPIE() && isr.STOPF())
            || (cr1.NACKIE() && isr.NACKF())
            || (cr1.ERRIE() && (isr.ARLO() || isr.BERR() || isr.OVR()));
        if fire {
            r.CR1().modify(|w| {
                w.set_ADDRIE(false);
                w.set_TXIE(false);
                w.set_RXIE(false);
                w.set_TCIE(false);
                w.set_STOPIE(false);
                w.set_NACKIE(false);
                w.set_ERRIE(false);
            });
            self.waker.wake();
        }
    }
}

/// Crate-internal half of [`Instance`]: visible to the generated bindings that
/// implement it, sealed against downstream crates.
pub(crate) trait SealedInstance {
    /// This instance's register block, at its database-resolved base.
    fn regs() -> I2C;
    /// This instance's dedicated interrupt state.
    fn state() -> &'static State;
}

::consortium_hal::lines! {
    /// Interrupt lines of an I2C instance.
    pub struct Lines {
        /// This instance's interrupt line.
        irq,
    }
}

/// An I2C instance the [`I2c`] driver can drive.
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
macro_rules! impl_i2c {
    ($instance:ident, $base:expr, $lines:tt) => {
        ::consortium_hal::impl_signals!(crate, i2c, $instance, $lines);

        impl crate::i2c::SealedInstance for crate::peripherals::$instance {
            #[inline]
            fn regs() -> crate::pac::peripherals::i2c::I2C {
                // SAFETY: `$base` is this instance's base as extracted from the
                // chip database, and the singleton this impl is keyed to can be
                // held by only one driver at a time.
                unsafe { crate::pac::peripherals::i2c::I2C::from_ptr($base as *mut ()) }
            }

            #[inline]
            fn state() -> &'static crate::i2c::State {
                static STATE: crate::i2c::State = crate::i2c::State::new();
                &STATE
            }
        }

        impl ::consortium_hal::Instance for crate::peripherals::$instance {
            type Hw = crate::i2c::HwConfig;
        }

        impl crate::i2c::Instance for crate::peripherals::$instance {
            const LINES: crate::i2c::Lines =
                ::consortium_hal::lines_value!(crate::i2c::Lines $lines);
        }
    };
}
pub(crate) use impl_i2c;

crate::dma::dma_trait!(
    /// A DMA channel that can serve `T`'s I2C transmit request.
    TxDma
);
crate::dma::dma_trait!(
    /// A DMA channel that can serve `T`'s I2C receive request.
    RxDma
);

/// The interrupt handler of instance `T`, for [`bind_interrupts!`](crate::bind_interrupts).
///
/// It masks every enabled source whose flag is asserted and wakes the waiting
/// transfer, and leaves alone any source that is not enabled. A call with
/// nothing of its own pending (a [`Blocking`] driver enables none) therefore
/// does nothing.
pub struct InterruptHandler<T: Instance> {
    _instance: PhantomData<T>,
}

impl<T: Instance + InterruptSignal<signal::irq>> Handler<T::Interrupt> for InterruptHandler<T> {
    unsafe fn on_interrupt() {
        T::state().on_interrupt(T::regs());
    }
}

/// I2C master over instance `T`, borrowed for `'d`.
///
/// `M` is [`Blocking`] or [`Async`]; see the [module docs](self).
pub struct I2c<'d, T: Instance, M: Mode> {
    _peri: Peri<'d, T>,
    /// The RCC gate, released after [`Drop`] has disabled the controller.
    _claim: crate::claim::Claim,
    regs: I2C,
    state: &'static State,
    clock_hz: u32,
    frequency: u32,
    timeout: Timeout,
    /// The line [`I2c::new`] enabled, which [`Drop`] disables. `None` for a
    /// [`Blocking`] driver.
    line: Option<Line>,
    _mode: PhantomData<M>,
}

impl<'d, T: Instance> I2c<'d, T, Blocking> {
    /// Initialize an I2C instance as a polling master.
    ///
    /// The driver reads the instance's kernel clock and claims its RCC gate. The
    /// platform must leave the instance pinned out. Nothing is touched if
    /// `config` is out of range.
    pub fn new_blocking(
        peri: impl crate::IntoAssigned<Assigned = crate::Assigned<'d, T>>,
        config: Config,
    ) -> Result<Self, ConfigError>
    where
        T: 'd,
    {
        crate::claim::check::<T>().map_err(ConfigError::NotGranted)?;
        let peri = peri.into_assigned();
        let (peri, hw) = peri.into_parts();
        // SAFETY: Assigned proves this singleton's platform configuration.
        unsafe { Self::new_blocking_raw(peri, hw, T::frequency(), config) }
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
        clock_hz: u32,
        config: Config,
    ) -> Result<Self, ConfigError> {
        Self::new_inner(peri, hw, clock_hz, config, None)
    }
}

impl<'d, T: Instance + InterruptSignal<signal::irq>> I2c<'d, T, Async> {
    /// Initialize an I2C instance as an interrupt-driven master, and enable
    /// its interrupt line.
    ///
    /// `_irqs` is the [`bind_interrupts!`](crate::bind_interrupts) struct that
    /// routes the instance's line to [`InterruptHandler<T>`]. Otherwise as
    /// [`I2c::new_blocking`].
    ///
    /// ```compile_fail,E0277
    /// use consortium_hal_stm32mp2::i2c::{self, Config, I2c};
    /// use consortium_hal_stm32mp2::peripherals::{I2C1, I2C2};
    /// use consortium_hal_stm32mp2::{Peri, bind_interrupts};
    ///
    /// bind_interrupts!(struct Irqs {
    ///     I2C2 => i2c::InterruptHandler<I2C2>;
    /// });
    ///
    /// fn new(peri: Peri<'static, I2C1>) {
    ///     let hw = consortium_hal_stm32mp2::i2c::HwConfig { frequency: 100_000 };
    ///     // SAFETY: These are the fixture’s clock and SCL rates.
    ///     let _ = unsafe { I2c::new_raw(peri, Irqs, hw, 64_000_000, Config::default()) };
    /// }
    /// ```
    pub fn new(
        peri: impl crate::IntoAssigned<Assigned = crate::Assigned<'d, T>>,
        irqs: impl Binding<T::Interrupt, InterruptHandler<T>>,
        config: Config,
    ) -> Result<Self, ConfigError>
    where
        T: 'd,
    {
        crate::claim::check::<T>().map_err(ConfigError::NotGranted)?;
        let peri = peri.into_assigned();
        let (peri, hw) = peri.into_parts();
        // SAFETY: Assigned proves this singleton's platform configuration.
        unsafe { Self::new_raw(peri, irqs, hw, T::frequency(), config) }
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
        clock_hz: u32,
        config: Config,
    ) -> Result<Self, ConfigError> {
        let i2c = Self::new_inner(peri, hw, clock_hz, config, Some(T::LINE))?;
        // SAFETY: `_irqs` proves the line's vector calls `InterruptHandler<T>`,
        // and `new_inner` left every I2C interrupt enable clear.
        unsafe { crate::interrupt::enable_line(T::LINE) };
        Ok(i2c)
    }
}

impl<'d, T: Instance, M: Mode> I2c<'d, T, M> {
    fn new_inner(
        peri: Peri<'d, T>,
        hw: HwConfig,
        clock_hz: u32,
        config: Config,
        line: Option<Line>,
    ) -> Result<Self, ConfigError> {
        let t = timing(clock_hz, hw.frequency, config)?;
        let claim = crate::claim::enable::<T>().map_err(ConfigError::NotGranted)?;
        let r = T::regs();
        // Configure while the peripheral is disabled, from a clean `CR1`: no
        // interrupt or DMA request is enabled until a transfer asks for one.
        disable(r);
        r.CR1().write_value(pac::peripherals::i2c::I2C_CR1(0));
        r.OAR1().write(|w| w.set_OA1EN(false));
        r.OAR2().write(|w| w.set_OA2EN(false));
        program(r, t);

        Ok(Self {
            _peri: peri,
            _claim: claim,
            regs: r,
            state: T::state(),
            clock_hz,
            frequency: hw.frequency,
            timeout: config.timeout,
            line,
            _mode: PhantomData,
        })
    }

    /// Program `CR2` to start (or reload) a transfer chunk.
    fn setup(&self, address: Address, read: bool, nbytes: u8, reload: bool, restart: bool) {
        self.regs.CR2().write_value({
            let mut cr2 = pac::peripherals::i2c::I2C_CR2(0);
            match address {
                Address::Seven(address) => cr2.set_SADD(u16::from(address) << 1),
                Address::Ten(address) => {
                    cr2.set_SADD(address);
                    cr2.set_ADD10(true);
                    cr2.set_HEAD10R(restart && read);
                }
            }
            cr2.set_NBYTES(nbytes);
            cr2.set_RELOAD(reload);
            cr2.set_AUTOEND(false);
            cr2.set_START(true);
            if read {
                cr2.0 |= CR2_RD_WRN;
            }
            cr2
        });
    }

    // --- blocking primitives ------------------------------------------------

    fn bus_free(&self) -> Result<bool, Error> {
        let start = self.regs.CR2().read().START();
        let isr = self.regs.ISR().read();
        check_error(isr, false)?;
        Ok(!start && !isr.BUSY())
    }

    fn wait_blocking(&self, ready: impl Fn() -> Result<bool, Error>) -> Result<(), Error> {
        let mut deadline = self.timeout.start();
        while !ready()? {
            deadline.tick().map_err(|_| Error::Timeout)?;
        }
        Ok(())
    }

    fn wait_event(&self, event: Event) -> Result<(), Error> {
        self.wait_blocking(|| event.ready(self.regs.ISR().read()))
    }

    /// Run one segment: a START (or repeated START) addressing `address`, then
    /// `total` bytes moved one at a time by `byte`, reloading `NBYTES` every
    /// [`MAX_NBYTES`].
    ///
    /// A first segment waits for the bus to be free; a later one waits for the
    /// previous segment's `TC` so the repeated START is not requested while its
    /// last byte is still on the wire.
    fn segment_blocking(
        &self,
        address: Address,
        read: bool,
        total: usize,
        restart: bool,
        mut byte: impl FnMut(&Self) -> Result<(), Error>,
    ) -> Result<(), Error> {
        if restart {
            self.wait_event(Event::Complete)?;
        } else {
            self.wait_blocking(|| self.bus_free())?;
        }
        let mut remaining = total;
        let mut chunk = remaining.min(MAX_NBYTES);
        self.setup(address, read, chunk as u8, remaining > MAX_NBYTES, restart);
        loop {
            for _ in 0..chunk {
                byte(self)?;
            }
            remaining -= chunk;
            if remaining == 0 {
                return Ok(());
            }
            self.wait_event(Event::Reload)?;
            chunk = remaining.min(MAX_NBYTES);
            self.regs.CR2().modify(|w| {
                w.set_NBYTES(chunk as u8);
                w.set_RELOAD(remaining > MAX_NBYTES);
            });
        }
    }

    /// Wait for the last segment to complete, then generate a STOP.
    fn finish_blocking(&self) -> Result<(), Error> {
        self.wait_event(Event::Complete)?;
        self.regs.CR2().modify(|w| w.set_STOP(true));
        self.wait_event(Event::Stop)?;
        self.regs.ICR().write(|w| w.set_STOPCF(true));
        Ok(())
    }

    fn transaction_blocking(
        &mut self,
        address: Address,
        operations: &mut [Operation<'_>],
    ) -> Result<(), Error> {
        if !address.is_valid() {
            return Err(Error::InvalidAddress);
        }
        if operations.is_empty() {
            return Ok(());
        }
        let guard = RecoverGuard::new(self.regs);
        let mut start = 0;
        while start < operations.len() {
            let end = group_end(operations, start);
            let group = &mut operations[start..end];
            let total = group_len(group);
            let restart = start > 0;
            if is_read(&group[0]) {
                let mut bytes = read_bytes(group);
                self.segment_blocking(address, true, total, restart, |s| {
                    s.wait_event(Event::Rx)?;
                    *consortium_core::log::unwrap!(bytes.next()) = s.regs.RXDR().read().RXDATA();
                    Ok(())
                })?;
            } else {
                let mut bytes = write_bytes(group);
                self.segment_blocking(address, false, total, restart, |s| {
                    s.wait_event(Event::Tx)?;
                    let b = *consortium_core::log::unwrap!(bytes.next());
                    s.regs.TXDR().write_value(I2C_TXDR(u32::from(b)));
                    Ok(())
                })?;
            }
            start = end;
        }
        self.finish_blocking()?;
        guard.defuse();
        Ok(())
    }
}

/// Async primitives: only an [`Async`] driver's line reaches the waker.
impl<T: Instance> I2c<'_, T, Async> {
    /// Check the same ISR snapshot for faults and readiness on both sides
    /// of registration so a STOP during arming cannot strand the waiter.
    async fn wait_async(&self, event: Event) -> Result<(), Error> {
        poll_fn(|cx| {
            if event.ready(self.regs.ISR().read())? {
                return Poll::Ready(Ok(()));
            }
            self.state.waker.register(cx.waker());
            critical_section::with(|_| self.regs.CR1().modify(|w| event.arm(w)));
            if event.ready(self.regs.ISR().read())? {
                return Poll::Ready(Ok(()));
            }
            Poll::Pending
        })
        .await
    }

    /// Async counterpart of [`Self::segment_blocking`]. Waiting for a free bus
    /// before the first START has no interrupt to park on, so it yields between
    /// polls instead.
    async fn begin_segment_async(&self, restart: bool) -> Result<(), Error> {
        if restart {
            self.wait_async(Event::Complete).await
        } else {
            poll_fn(|cx| {
                if self.bus_free()? {
                    return Poll::Ready(Ok(()));
                }
                cx.waker().wake_by_ref();
                Poll::Pending
            })
            .await
        }
    }

    /// Reload `NBYTES` for the next chunk of a segment longer than
    /// [`MAX_NBYTES`], once the hardware has drained the previous one.
    async fn reload_async(&self, remaining: usize) -> Result<usize, Error> {
        self.wait_async(Event::Reload).await?;
        let chunk = remaining.min(MAX_NBYTES);
        self.regs.CR2().modify(|w| {
            w.set_NBYTES(chunk as u8);
            w.set_RELOAD(remaining > MAX_NBYTES);
        });
        Ok(chunk)
    }

    async fn finish_async(&self) -> Result<(), Error> {
        self.wait_async(Event::Complete).await?;
        self.regs.CR2().modify(|w| w.set_STOP(true));
        self.wait_async(Event::Stop).await?;
        self.regs.ICR().write(|w| w.set_STOPCF(true));
        Ok(())
    }

    async fn transaction_async(
        &mut self,
        address: Address,
        operations: &mut [Operation<'_>],
    ) -> Result<(), Error> {
        if !address.is_valid() {
            return Err(Error::InvalidAddress);
        }
        if operations.is_empty() {
            return Ok(());
        }
        // Covers an error returned through `?` and a future dropped mid-transfer.
        let guard = RecoverGuard::new(self.regs);
        let mut start = 0;
        while start < operations.len() {
            let end = group_end(operations, start);
            let group = &mut operations[start..end];
            let total = group_len(group);
            let read = is_read(&group[0]);
            self.begin_segment_async(start > 0).await?;
            let mut remaining = total;
            let mut chunk = remaining.min(MAX_NBYTES);
            self.setup(
                address,
                read,
                chunk as u8,
                remaining > MAX_NBYTES,
                start > 0,
            );
            if read {
                let mut bytes = read_bytes(group);
                loop {
                    for _ in 0..chunk {
                        self.wait_async(Event::Rx).await?;
                        *consortium_core::log::unwrap!(bytes.next()) =
                            self.regs.RXDR().read().RXDATA();
                    }
                    remaining -= chunk;
                    if remaining == 0 {
                        break;
                    }
                    chunk = self.reload_async(remaining).await?;
                }
            } else {
                let mut bytes = write_bytes(group);
                loop {
                    for _ in 0..chunk {
                        self.wait_async(Event::Tx).await?;
                        let b = *consortium_core::log::unwrap!(bytes.next());
                        self.regs.TXDR().write_value(I2C_TXDR(u32::from(b)));
                    }
                    remaining -= chunk;
                    if remaining == 0 {
                        break;
                    }
                    chunk = self.reload_async(remaining).await?;
                }
            }
            start = end;
        }
        self.finish_async().await?;
        guard.defuse();
        Ok(())
    }
}

/// Whether `op` reads from the target.
fn is_read(op: &Operation<'_>) -> bool {
    matches!(op, Operation::Read(_))
}

/// One past the last operation of the run starting at `start` whose operations
/// all move data in the same direction.
///
/// `embedded-hal` requires such a run to go out as one segment, with no
/// repeated START between its operations.
fn group_end(operations: &[Operation<'_>], start: usize) -> usize {
    let read = is_read(&operations[start]);
    let mut end = start + 1;
    while end < operations.len() && is_read(&operations[end]) == read {
        end += 1;
    }
    end
}

/// Total byte count of a run of operations.
fn group_len(group: &[Operation<'_>]) -> usize {
    group
        .iter()
        .map(|op| match op {
            Operation::Read(buf) => buf.len(),
            Operation::Write(buf) => buf.len(),
        })
        .sum()
}

/// The bytes of a run of write operations, in bus order.
fn write_bytes<'a>(group: &'a [Operation<'_>]) -> impl Iterator<Item = &'a u8> {
    group.iter().flat_map(|op| match op {
        Operation::Write(buf) => buf.iter(),
        Operation::Read(_) => [].iter(),
    })
}

/// The buffer slots of a run of read operations, in bus order.
fn read_bytes<'a>(group: &'a mut [Operation<'_>]) -> impl Iterator<Item = &'a mut u8> {
    group.iter_mut().flat_map(|op| match op {
        Operation::Read(buf) => buf.iter_mut(),
        Operation::Write(_) => [].iter_mut(),
    })
}

/// Upper bound on status polls while waiting for a recovery STOP to reach the
/// bus. Drop cannot await or read a clock, so this is a spin count: comfortably
/// more than one byte time plus STOP at 100 kHz on a CM33 at 400 MHz.
const RECOVERY_SPINS: u32 = 200_000;

/// Return the controller to idle after a failed or abandoned transfer.
///
/// Follows STM32CubeMP2's `I2C_IsErrorOccurred`: after a NACK the hardware
/// sends STOP by itself, so wait for it, and request one by hand only if the
/// bus is still held — which is also the state a cancelled transfer leaves.
/// Then toggle `PE`, which resets the state machine, releases SCL/SDA, and
/// clears the status flags whatever the failure was, and reset `CR2` so no
/// half-programmed transfer survives.
fn recover(r: I2C) {
    critical_section::with(|_| {
        r.CR1().modify(|w| {
            w.set_TXIE(false);
            w.set_RXIE(false);
            w.set_TCIE(false);
            w.set_STOPIE(false);
            w.set_NACKIE(false);
            w.set_ERRIE(false);
            w.set_TXDMAEN(false);
            w.set_RXDMAEN(false);
        })
    });
    let isr = r.ISR().read();
    if isr.BUSY() && !isr.STOPF() && !isr.ARLO() && !isr.BERR() {
        let mut spins = RECOVERY_SPINS;
        if !isr.NACKF() && !r.CR2().read().STOP() {
            r.CR2().modify(|w| w.set_STOP(true));
        }
        while spins > 0 && !r.ISR().read().STOPF() {
            spins -= 1;
        }
    }
    disable(r);
    r.ICR().write(|w| {
        w.set_STOPCF(true);
        w.set_NACKCF(true);
        w.set_BERRCF(true);
        w.set_ARLOCF(true);
        w.set_OVRCF(true);
    });
    r.CR2().write_value(pac::peripherals::i2c::I2C_CR2(0));
    r.CR1().modify(|w| w.set_PE(true));
}

/// Runs [`recover`] when dropped unless [`defuse`](Self::defuse)d, so an
/// error propagated with `?` and an async transfer dropped mid-flight both
/// leave the controller idle and the bus released.
struct RecoverGuard {
    regs: I2C,
    armed: bool,
}

impl RecoverGuard {
    fn new(regs: I2C) -> Self {
        Self { regs, armed: true }
    }

    /// The transfer completed cleanly; skip recovery.
    fn defuse(mut self) {
        self.armed = false;
    }
}

impl Drop for RecoverGuard {
    fn drop(&mut self) {
        if self.armed {
            recover(self.regs);
        }
    }
}

/// DMA-backed transfers.
///
/// These reuse the shared [`crate::dma`] channel primitives: the I2C DMA
/// request lines (`CR1.TXDMAEN` / `CR1.RXDMAEN`) are enabled here, and the
/// bytes are streamed through the channel against `TXDR`/`RXDR`. The transfers
/// are blocking today; an async variant can be layered on the same primitives.
///
/// A NACKed target never raises another DMA request, so the channel would never
/// complete; the wait therefore polls the I2C error flags alongside the
/// channel status and gives up on either an error or the [`Timeout`].
impl<T: Instance, M: Mode> I2c<'_, T, M> {
    /// Wait for `transfer` to complete, failing early on an I2C error flag.
    fn wait_dma<DM>(&self, transfer: &crate::dma::Transfer<'_, DM>) -> Result<(), Error> {
        let mut deadline = self.timeout.start();
        loop {
            check_error(self.regs.ISR().read(), false)?;
            if let Some(result) = transfer.status() {
                return result.map_err(Error::Dma);
            }
            deadline.tick().map_err(|_| Error::Timeout)?;
        }
    }

    /// Write `bytes` to `address` using DMA, then generate a STOP (blocking).
    ///
    /// `dma` must serve this instance's transmit request.
    ///
    /// # Panics
    ///
    /// Panics if `bytes` is empty or longer than 255 (a single-shot `NBYTES`).
    pub fn write_dma<D: TxDma<T>, DM>(
        &mut self,
        address: SevenBitAddress,
        bytes: &[u8],
        dma: &mut crate::dma::DmaChannel<'_, D, DM>,
    ) -> Result<(), Error> {
        assert!(!bytes.is_empty() && bytes.len() <= MAX_NBYTES);
        let guard = RecoverGuard::new(self.regs);
        self.wait_blocking(|| self.bus_free())?;
        self.setup(
            Address::Seven(address),
            false,
            bytes.len() as u8,
            false,
            false,
        );
        self.regs.CR1().modify(|w| w.set_TXDMAEN(true));
        let txdr = self.regs.TXDR().as_ptr() as *mut u8;
        // SAFETY: `txdr` is this instance's transmit data register, and `D`
        // serves its transmit request.
        let transfer = unsafe { dma.write_peripheral(bytes, txdr, D::REQUEST) };
        let result = self.wait_dma(&transfer);
        // Dropping the transfer halts the channel, also on the error path.
        drop(transfer);
        self.regs.CR1().modify(|w| w.set_TXDMAEN(false));
        result?;
        self.finish_blocking()?;
        guard.defuse();
        Ok(())
    }

    /// Read `buffer.len()` bytes from `address` using DMA, then generate a STOP
    /// (blocking).
    ///
    /// `dma` must serve this instance's receive request.
    ///
    /// # Panics
    ///
    /// Panics if `buffer` is empty or longer than 255 (a single-shot `NBYTES`).
    pub fn read_dma<D: RxDma<T>, DM>(
        &mut self,
        address: SevenBitAddress,
        buffer: &mut [u8],
        dma: &mut crate::dma::DmaChannel<'_, D, DM>,
    ) -> Result<(), Error> {
        assert!(!buffer.is_empty() && buffer.len() <= MAX_NBYTES);
        let guard = RecoverGuard::new(self.regs);
        self.wait_blocking(|| self.bus_free())?;
        self.setup(
            Address::Seven(address),
            true,
            buffer.len() as u8,
            false,
            false,
        );
        self.regs.CR1().modify(|w| w.set_RXDMAEN(true));
        let rxdr = self.regs.RXDR().as_ptr() as *const u8;
        // SAFETY: `rxdr` is this instance's receive data register, and `D`
        // serves its receive request.
        let transfer = unsafe { dma.read_peripheral(rxdr, buffer, D::REQUEST) };
        let result = self.wait_dma(&transfer);
        // Dropping the transfer halts the channel, also on the error path.
        drop(transfer);
        self.regs.CR1().modify(|w| w.set_RXDMAEN(false));
        result?;
        self.finish_blocking()?;
        guard.defuse();
        Ok(())
    }
}

/// Disables the controller and the line [`I2c::new`] enabled. A transfer
/// cannot be in flight here: it borrows the driver, and a dropped async one
/// has already recovered the bus through its recovery guard.
impl<T: Instance, M: Mode> Drop for I2c<'_, T, M> {
    fn drop(&mut self) {
        if let Some(line) = self.line {
            crate::interrupt::disable_line(line);
        }
        // Clears every interrupt and DMA-request enable along with `PE`.
        disable(self.regs);
        self.regs
            .CR1()
            .write_value(pac::peripherals::i2c::I2C_CR1(0));
    }
}

/// Reconfigures bus timing and the poll budget between transactions.
impl<T: Instance, M: Mode> SetConfig for I2c<'_, T, M> {
    type Config = Config;
    type ConfigError = ConfigError;

    fn set_config(&mut self, config: &Config) -> Result<(), Self::ConfigError> {
        let timing = timing(self.clock_hz, self.frequency, *config)?;
        disable(self.regs);
        program(self.regs, timing);
        self.timeout = config.timeout;
        Ok(())
    }
}

impl<T: Instance, M: Mode> ErrorType for I2c<'_, T, M> {
    type Error = Error;
}

impl<T: Instance, M: Mode> embedded_hal::i2c::I2c<SevenBitAddress> for I2c<'_, T, M> {
    fn transaction(
        &mut self,
        address: SevenBitAddress,
        operations: &mut [Operation<'_>],
    ) -> Result<(), Error> {
        self.transaction_blocking(Address::Seven(address), operations)
    }
}

impl<T: Instance> embedded_hal_async::i2c::I2c<SevenBitAddress> for I2c<'_, T, Async> {
    async fn transaction(
        &mut self,
        address: SevenBitAddress,
        operations: &mut [Operation<'_>],
    ) -> Result<(), Error> {
        self.transaction_async(Address::Seven(address), operations)
            .await
    }
}

impl<T: Instance, M: Mode> embedded_hal::i2c::I2c<TenBitAddress> for I2c<'_, T, M> {
    fn transaction(
        &mut self,
        address: TenBitAddress,
        operations: &mut [Operation<'_>],
    ) -> Result<(), Error> {
        self.transaction_blocking(Address::Ten(address), operations)
    }
}

impl<T: Instance> embedded_hal_async::i2c::I2c<TenBitAddress> for I2c<'_, T, Async> {
    async fn transaction(
        &mut self,
        address: TenBitAddress,
        operations: &mut [Operation<'_>],
    ) -> Result<(), Error> {
        self.transaction_async(Address::Ten(address), operations)
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::Config;

    use embedded_hal::i2c::Operation;

    use super::{ConfigError, group_end, group_len, read_bytes, timing, write_bytes};

    #[test]
    fn timingr_images_cover_the_dk_bus_modes() {
        let mut image = [0u32; 0x400 / 4];
        // SAFETY: image contains the complete I2C register block.
        let regs = unsafe { super::I2C::from_ptr(image.as_mut_ptr().cast()) };
        for (rate, timingr, fast_plus) in [
            (100_000, 0x8082_1b20, false),
            (400_000, 0x10c6_1026, false),
            (1_000_000, 0x00a4_0e1d, true),
        ] {
            super::disable(regs);
            super::program(regs, timing(64_000_000, rate, Config::default()).unwrap());
            assert_eq!(regs.TIMINGR().read().0, timingr);
            assert_eq!(regs.CR1().read().FMP(), fast_plus);
        }
    }

    #[test]
    fn unexpected_stop_wakes_every_transfer_wait() {
        use super::{Error, Event, I2C_CR1, I2C_ISR};

        // STM32MP25 DK Run 4: TXE and STOPF, with no NACK or bus fault.
        let mut isr = I2C_ISR(0x21);
        for event in [
            Event::Tx,
            Event::Rx,
            Event::Complete,
            Event::Reload,
            Event::Stop,
        ] {
            let mut cr1 = I2C_CR1(0);
            event.arm(&mut cr1);
            assert!(cr1.STOPIE() && cr1.NACKIE() && cr1.ERRIE());
            assert_eq!(event.ready(I2C_ISR(0)), Ok(false));
            assert_eq!(
                event.ready(isr),
                if matches!(event, Event::Stop) {
                    Ok(true)
                } else {
                    Err(Error::Bus)
                }
            );
        }
        isr.set_TXIS(true);
        assert_eq!(Event::Tx.ready(isr), Err(Error::Bus));
        isr.set_ARLO(true);
        assert_eq!(Event::Tx.ready(isr), Err(Error::ArbitrationLoss));
        isr.set_ARLO(false);
        isr.set_NACKF(true);
        assert_eq!(Event::Tx.ready(isr), Err(Error::Nack));
        assert_eq!(Event::Stop.ready(isr), Err(Error::Nack));
    }

    #[test]
    fn timing_fits_all_three_bus_modes() {
        for frequency in [100_000, 400_000, 1_000_000] {
            assert!(timing(64_000_000, frequency, Config::default()).is_ok());
        }
    }

    #[test]
    fn timing_uses_board_edges_and_rejects_out_of_range_inputs() {
        let default = Config::default();
        let measured = Config {
            rise_ns: Some(70),
            fall_ns: Some(50),
            ..default
        };
        assert_ne!(
            timing(64_000_000, 400_000, default).unwrap(),
            timing(64_000_000, 400_000, measured).unwrap(),
        );
        let out_of_range = Err(ConfigError::FrequencyOutOfRange);
        assert_eq!(timing(64_000_000, 1, default), out_of_range);
        assert_eq!(timing(1_000_000, 600_000, default), out_of_range);
        assert_eq!(timing(64_000_000, 0, default), out_of_range);
        assert_eq!(timing(64_000_000, 1_000_001, default), out_of_range);
        assert_eq!(timing(0, 100_000, default), out_of_range);
        let slow_edges = Config {
            rise_ns: Some(121),
            ..default
        };
        assert_eq!(timing(64_000_000, 1_000_000, slow_edges), out_of_range);
    }

    #[test]
    fn same_direction_operations_form_one_segment() {
        let (a, b, c) = ([1u8, 2], [3u8], [4u8, 5, 6]);
        let (mut r1, mut r2) = ([0u8; 2], [0u8; 1]);
        let ops = [
            Operation::Write(&a),
            Operation::Write(&b),
            Operation::Read(&mut r1),
            Operation::Read(&mut r2),
            Operation::Write(&c),
        ];
        assert_eq!(group_end(&ops, 0), 2);
        assert_eq!(group_end(&ops, 2), 4);
        assert_eq!(group_end(&ops, 4), 5);
        assert_eq!(group_len(&ops[0..2]), 3);
        assert_eq!(group_len(&ops[2..4]), 3);
    }

    #[test]
    fn segment_bytes_span_operations_in_order() {
        let (a, b) = ([1u8, 2], [3u8]);
        let writes = [Operation::Write(&a), Operation::Write(&b)];
        assert!(write_bytes(&writes).copied().eq([1, 2, 3]));

        let (mut r1, mut r2) = ([0u8; 2], [0u8; 1]);
        {
            let mut reads = [Operation::Read(&mut r1), Operation::Read(&mut r2)];
            for (slot, value) in read_bytes(&mut reads).zip([7u8, 8, 9]) {
                *slot = value;
            }
        }
        assert_eq!((r1, r2), ([7, 8], [9]));
    }
}
