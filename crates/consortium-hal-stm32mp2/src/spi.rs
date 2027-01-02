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

//! SPI master driver backed by an STM32MP2 SPI (full-feature "SPI2S v2")
//! instance.
//!
//! Select an instance by handing its peripheral singleton to a constructor.
//! [`Spi::new_blocking`] needs nothing else and gives an `Spi<'d, Blocking>`
//! with the blocking transfers ([`embedded_hal::spi::SpiBus`]). [`Spi::new`]
//! also takes the binding that proves the instance's vector reaches
//! [`InterruptHandler`], and gives an `Spi<'d, Async>` that adds the async
//! transfers ([`embedded_hal_async::spi::SpiBus`]):
//!
//! ```ignore
//! consortium_hal_stm32mp2::bind_interrupts!(struct Irqs {
//!     SPI2 => spi::InterruptHandler<peripherals::SPI2>;
//! });
//!
//! let p = consortium_hal_stm32mp2::init();
//! let mut spi = Spi::new(p.SPI2, Irqs, spi::Config::default())?;
//! spi.write(&[0x9f]).await?;
//! ```
//!
//! The async constructor enables the instance's interrupt line, and dropping
//! the driver disables the peripheral and that line again. A driver borrows
//! its singleton for `'d`, so `Spi::new_blocking(p.SPI2.reborrow(), …)` hands
//! the instance back when the driver goes out of scope. [`SetConfig`] changes
//! the clock, mode, bit order, or timeout of a live driver.
//!
//! A transaction that fails,
//! or an async one dropped mid-flight, is suspended and the peripheral disabled
//! before control returns, so no half-finished transfer outlives the call.
//!
//! The controller defaults to full duplex with 8-bit frames. Each `SpiBus` method programs
//! `CR2.TSIZE` with the frame count and issues one `CR1.CSTART`, so it reads as
//! a single hardware transaction; buffers longer than the 16-bit `TSIZE` field
//! are split into back-to-back transactions. Software slave management
//! (`CFG2.SSM` + `CR1.SSI`) keeps the peripheral a master without driving a
//! hardware `NSS`, so chip-select is the caller's to manage.
//!
//! Every blocking wait is bounded by [`Config::timeout`] and fails with
//! [`Error::Timeout`] if the peripheral stops shifting — for example because
//! its kernel clock was gated.
//!
//! Use [`Spi::new_word`] or [`Spi::new_blocking_word`] for a wider FIFO word.
//! The async driver also accepts typed DMA channels for transactional I/O.

use core::future::poll_fn;
use core::marker::PhantomData;
use core::task::Poll;

use embassy_embedded_hal::SetConfig;
use embassy_hal_internal::Peri;
use embassy_sync::waitqueue::AtomicWaker;
use embedded_hal::spi::{ErrorKind, ErrorType, MODE_0, Mode, Phase, Polarity};
use pac::peripherals::spi::SPI;

use crate::hal::interrupt::typelevel::{Binding, Handler, InterruptSignal};
use crate::hal::line::Line;
use crate::hal::timeout::Timeout;
use crate::mode::{Async, Blocking};
use crate::pac;

/// A FIFO word supported by this SPI controller.
pub trait Word: crate::dma::DmaWord + 'static {}

impl Word for u8 {}
impl Word for u16 {}
impl Word for u32 {}

use consortium_hal::bus::spi::{AsyncDeviceBus, DeviceBus, Frame, frames, word_count};

consortium_hal::__spi_device!(crate);

type DeviceResult = Result<(), DeviceError<Error, ConfigError>>;

mod dma_transfer;
pub mod i2s;
pub use dma_transfer::SpiTarget;

/// SPI transfer error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[non_exhaustive]
pub enum Error {
    /// The receive FIFO overran (a received frame was dropped).
    Overrun,
    /// A mode fault was detected (`NSS` pulled low while master).
    ModeFault,
    /// The target ran out of transmit data.
    Underrun,
    /// A TI-mode frame format error occurred.
    Frame,
    /// A blocking wait ran out of its [`Timeout`] budget.
    Timeout,
    /// The DMA channel reported a transfer error.
    Dma(crate::dma::Error),
    /// The DMA length, direction or peripheral instance is invalid.
    InvalidDma,
    /// The operation requires a data direction disallowed by the wiring.
    Direction,
    /// The received hardware CRC did not match the calculation.
    Crc,
}

impl embedded_hal::spi::Error for Error {
    fn kind(&self) -> ErrorKind {
        match self {
            Error::Overrun => ErrorKind::Overrun,
            Error::ModeFault => ErrorKind::ModeFault,
            Error::Frame => ErrorKind::FrameFormat,
            Error::Crc => ErrorKind::Other,
            Error::Underrun
            | Error::Timeout
            | Error::Dma(_)
            | Error::InvalidDma
            | Error::Direction => ErrorKind::Other,
        }
    }
}

/// Platform assignment for the SPI controller.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct HwConfig;

/// Data line arrangement for controller transfers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Wiring {
    /// Separate transmit and receive pins, both used on each frame.
    #[default]
    FullDuplex,
    /// Transmit only, with the receive path disabled.
    TransmitOnly,
    /// Receive only, with the transmit path disabled.
    ReceiveOnly,
    /// Shared bidirectional data pin. Use separate reads and writes.
    HalfDuplex,
}

impl Wiring {
    fn directions(self, read: bool, write: bool) -> Result<(bool, bool), Error> {
        match (self, read, write) {
            (Self::FullDuplex, _, _) => Ok((true, true)),
            (Self::TransmitOnly | Self::HalfDuplex, false, true) => Ok((true, false)),
            (Self::ReceiveOnly | Self::HalfDuplex, true, false) => Ok((false, true)),
            _ => Err(Error::Direction),
        }
    }
}

/// Hardware NSS output on the platform-assigned NSS pin.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct HardwareNss {
    /// Drive NSS high while selected.
    pub active_high: bool,
    /// Pulse NSS inactive between frames.
    pub pulse_between_words: bool,
    /// Delay from NSS assertion to the first clock, in SCK cycles (0–15).
    pub setup_cycles: u8,
    /// Idle time between frames, in SCK cycles (0–15).
    pub inter_word_cycles: u8,
}

/// SPI master configuration, applied by the constructors and by
/// [`SetConfig::set_config`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[non_exhaustive]
pub struct Config {
    /// Target SCK frequency in Hz.
    pub frequency: u32,
    /// Clock polarity and phase.
    pub mode: Mode,
    /// Transmit the least-significant bit first when `true`.
    pub lsb_first: bool,
    /// Wiring of the data lines. Default is full duplex.
    pub wiring: Wiring,
    /// Frame size in bits. The default is the width of the selected word type.
    pub frame_bits: Option<u8>,
    /// Hardware CRC polynomial with the leading coefficient omitted.
    /// The CRC width equals the frame width.
    pub crc_polynomial: Option<u32>,
    /// Enable hardware NSS on the pin assigned to the SPI controller.
    pub nss: Option<HardwareNss>,
    /// Bound on every blocking wait: one TX slot, one received frame.
    /// Default [`Timeout::DEFAULT`].
    pub timeout: Timeout,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            frequency: 1_000_000,
            mode: MODE_0,
            lsb_first: false,
            wiring: Wiring::FullDuplex,
            frame_bits: None,
            crc_polynomial: None,
            nss: None,
            timeout: Timeout::DEFAULT,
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
    /// [`Config::frequency`] is zero, or below the slowest SCK the baud
    /// generator reaches from the kernel clock (`f_clk / 256`). A frequency
    /// above the fastest (`f_clk / 2`) runs at the fastest, which stays within
    /// it.
    FrequencyOutOfRange,
    /// The instance or FIFO access width does not support this frame size.
    InvalidFrameSize,
    /// The selected polynomial or frame size cannot be used for hardware CRC.
    InvalidCrc,
    /// An NSS delay does not fit in its four-bit register field.
    InvalidNssTiming,
    /// The instance has no I²S mode.
    NoI2s,
}

/// Compute `CFG1.MBR` for a target SCK frequency.
///
/// The master baud generator divides the kernel clock by `2^(MBR + 1)`, so this
/// picks the smallest `MBR` (3-bit field) whose resulting clock does not exceed
/// the requested frequency.
const fn mbr(clock_hz: u32, frequency: u32) -> Result<u8, ConfigError> {
    if clock_hz == 0 || frequency == 0 {
        return Err(ConfigError::FrequencyOutOfRange);
    }
    let mut mbr = 0u8;
    while clock_hz / (1 << (mbr + 1)) > frequency {
        if mbr == 7 {
            return Err(ConfigError::FrequencyOutOfRange);
        }
        mbr += 1;
    }
    Ok(mbr)
}

/// Validate the frame size against the FIFO access width and hardware limits.
fn frame_size<W: Word>(r: SPI, config: &Config) -> Result<u8, ConfigError> {
    let width = (core::mem::size_of::<W>() * 8) as u8;
    let bits = config.frame_bits.unwrap_or(width);
    let minimum = if width == 8 { 4 } else { width / 2 + 1 };
    let features = r.HWCFGR1().read();
    let max_bits = if features.DSCFG() == 1 { 32 } else { 16 };
    if !(minimum..=width.min(max_bits)).contains(&bits) {
        return Err(ConfigError::InvalidFrameSize);
    }
    if let Some(polynomial) = config.crc_polynomial {
        let min_crc = if max_bits == 32 { 5 } else { 9 };
        if bits < min_crc
            || features.CRCCFG() == 0
            || polynomial & 1 == 0
            || (bits < 32 && polynomial >> bits != 0)
            || config.wiring != Wiring::FullDuplex
        {
            return Err(ConfigError::InvalidCrc);
        }
    }
    if let Some(nss) = config.nss
        && (nss.setup_cycles > 15 || nss.inter_word_cycles > 15)
    {
        return Err(ConfigError::InvalidNssTiming);
    }
    Ok(bits)
}

/// Program a disabled peripheral. The controller sets SPE and CSTART at the
/// beginning of each transaction.
fn program(r: SPI, mbr: u8, bits: u8, config: &Config) {
    let (cpol, cpha) = mode_bits(config.mode);
    let nss = config.nss.unwrap_or_default();
    r.CR1().write(|w| w.set_SSI(config.nss.is_none()));
    if r.HWCFGR1().read().I2SCFG() != 0 {
        r.I2SCFGR().write(|w| w.set_I2SMOD(false));
    }
    r.CFG1().write(|w| {
        w.set_DSIZE(bits - 1);
        w.set_FTHLV(0);
        w.set_MBR(mbr);
        w.set_CRCEN(config.crc_polynomial.is_some());
        if config.crc_polynomial.is_some() {
            w.set_CRCSIZE(bits - 1);
        }
    });
    if let Some(poly) = config.crc_polynomial {
        r.CRCPOLY().write(|w| w.set_CRCPOLY(poly));
    }
    r.CFG2().write(|w| {
        w.set_MASTER(true);
        w.set_CPOL(cpol);
        w.set_CPHA(cpha);
        w.set_LSBFRST(config.lsb_first);
        w.set_SSM(config.nss.is_none());
        w.set_SSOE(config.nss.is_some());
        w.set_SSIOP(nss.active_high);
        w.set_SSOM(nss.pulse_between_words);
        w.set_MSSI(nss.setup_cycles);
        w.set_MIDI(nss.inter_word_cycles);
        w.set_AFCNTR(true);
    });
}

/// Per-instance interrupt state shared between a [`Spi`] and its IRQ handler.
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

    /// Handle the SPI instance's interrupt.
    ///
    /// Masks every enabled interrupt whose flag is asserted and wakes the
    /// pending transfer, which re-arms the ones it still needs on the next poll.
    fn on_interrupt(&self, r: SPI) {
        let sr = r.SR().read();
        let ier = r.IER().read();
        let fire = (ier.TXPIE() && sr.TXP())
            || (ier.RXPIE() && sr.RXP())
            || (ier.EOTIE() && sr.EOT())
            || (ier.OVRIE() && sr.OVR())
            || (ier.UDRIE() && sr.UDR())
            || (ier.CRCEIE() && sr.CRCE())
            || (ier.MODFIE() && sr.MODF())
            || (ier.TIFREIE() && sr.TIFRE());
        if fire {
            r.IER().modify(|w| {
                w.set_TXPIE(false);
                w.set_RXPIE(false);
                w.set_EOTIE(false);
                w.set_OVRIE(false);
                w.set_UDRIE(false);
                w.set_CRCEIE(false);
                w.set_MODFIE(false);
                w.set_TIFREIE(false);
            });
            self.waker.wake();
        }
    }
}

/// Crate-internal half of [`Instance`]: visible to the generated bindings that
/// implement it, sealed against downstream crates.
pub(crate) trait SealedInstance {
    const DEVICE_WORDS: usize;
    /// This instance's register block, at its database-resolved base.
    fn regs() -> SPI;
    /// This instance's dedicated interrupt state.
    fn state() -> &'static State;
}

::consortium_hal::lines! {
    /// Interrupt lines of an SPI instance.
    pub struct Lines {
        /// This instance's interrupt line.
        irq,
    }
}

/// An SPI instance the [`Spi`] driver can drive.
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
macro_rules! impl_spi {
    ($instance:ident, $base:expr, $lines:tt) => {
        ::consortium_hal::impl_signals!(crate, spi, $instance, $lines);

        impl crate::spi::SealedInstance for crate::peripherals::$instance {
            const DEVICE_WORDS: usize = match stringify!($instance).as_bytes() {
                b"SPI8" => 1023,
                _ => u16::MAX as usize,
            };
            #[inline]
            fn regs() -> crate::pac::peripherals::spi::SPI {
                // SAFETY: `$base` is this instance's base as extracted from the
                // chip database, and the singleton this impl is keyed to can be
                // held by only one driver at a time.
                unsafe { crate::pac::peripherals::spi::SPI::from_ptr($base as *mut ()) }
            }

            #[inline]
            fn state() -> &'static crate::spi::State {
                static STATE: crate::spi::State = crate::spi::State::new();
                &STATE
            }
        }

        impl ::consortium_hal::Instance for crate::peripherals::$instance {
            type Hw = crate::spi::HwConfig;
        }

        impl crate::spi::Instance for crate::peripherals::$instance {
            const LINES: crate::spi::Lines =
                ::consortium_hal::lines_value!(crate::spi::Lines $lines);
        }
    };
}
pub(crate) use impl_spi;

crate::dma::dma_trait!(
    /// A DMA channel that can serve `T`'s SPI transmit request.
    TxDma
);
crate::dma::dma_trait!(
    /// A DMA channel that can serve `T`'s SPI receive request.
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

/// SPI master over one SPI instance, borrowed for `'d`.
///
/// `M` is [`Blocking`] or [`Async`]; see the [module docs](self).
pub struct Spi<'d, M: crate::mode::Mode, W: Word = u8> {
    /// The RCC gate, released after [`Drop`] has disabled the controller.
    _claim: crate::claim::Claim,
    regs: SPI,
    state: &'static State,
    clock_hz: u32,
    device_words: usize,
    timeout: Timeout,
    wiring: Wiring,
    /// The line [`Spi::new`] enabled, which [`Drop`] disables. `None` for a
    /// [`Blocking`] driver.
    line: Option<Line>,
    _phantom: PhantomData<(&'d mut (), M, W)>,
}

impl<'d> Spi<'d, Blocking> {
    /// Initialize an SPI instance as a polling master.
    ///
    /// The driver reads the kernel clock and claims the RCC gate. The platform
    /// must leave the instance pinned out. Nothing is touched if `config` is out
    /// of range.
    pub fn new_blocking<T: Instance + 'd>(
        peri: impl crate::IntoAssigned<Assigned = crate::Assigned<'d, T>>,
        config: Config,
    ) -> Result<Self, ConfigError> {
        Self::new_blocking_word(peri, config)
    }

    /// Initialize with a raw singleton and explicit hardware settings.
    ///
    /// # Safety
    ///
    /// The platform must grant access and apply the pins and clocks described by
    /// this instance's configuration.
    pub unsafe fn new_blocking_raw<T: Instance>(
        peri: Peri<'d, T>,
        clock_hz: u32,
        config: Config,
    ) -> Result<Self, ConfigError> {
        // SAFETY: Inherits the explicit platform requirements above.
        unsafe { Self::new_blocking_word_raw(peri, clock_hz, config) }
    }
}

impl<'d> Spi<'d, Async> {
    /// Initialize an SPI instance as an interrupt-driven master, and enable
    /// its interrupt line.
    ///
    /// `_irqs` is the [`bind_interrupts!`](crate::bind_interrupts) struct that
    /// routes the instance's line to [`InterruptHandler<T>`]. Otherwise as
    /// [`Spi::new_blocking`].
    ///
    /// ```compile_fail,E0277
    /// use consortium_hal_stm32mp2::peripherals::{SPI1, SPI2};
    /// use consortium_hal_stm32mp2::spi::{self, Config, Spi};
    /// use consortium_hal_stm32mp2::{Assigned, bind_interrupts};
    ///
    /// bind_interrupts!(struct Irqs {
    ///     SPI2 => spi::InterruptHandler<SPI2>;
    /// });
    ///
    /// fn new(peri: Assigned<'static, SPI1>) {
    ///     let _ = Spi::new(peri, Irqs, Config::default());
    /// }
    /// ```
    pub fn new<T: Instance + InterruptSignal<signal::irq> + 'd>(
        peri: impl crate::IntoAssigned<Assigned = crate::Assigned<'d, T>>,
        irqs: impl Binding<T::Interrupt, InterruptHandler<T>>,
        config: Config,
    ) -> Result<Self, ConfigError> {
        Self::new_word(peri, irqs, config)
    }

    /// Initialize with a raw singleton and explicit hardware settings.
    ///
    /// # Safety
    ///
    /// The platform must grant access and apply the pins and clocks described by
    /// this instance's configuration.
    pub unsafe fn new_raw<T: Instance + InterruptSignal<signal::irq>>(
        peri: Peri<'d, T>,
        _irqs: impl Binding<T::Interrupt, InterruptHandler<T>>,
        clock_hz: u32,
        config: Config,
    ) -> Result<Self, ConfigError> {
        // SAFETY: Inherits the explicit platform requirements above.
        unsafe { Self::new_word_raw(peri, _irqs, clock_hz, config) }
    }
}

impl<'d, W: Word> Spi<'d, Blocking, W> {
    /// Initialize an SPI instance as a polling master.
    ///
    /// The driver reads the kernel clock and claims the RCC gate. The platform
    /// must leave the instance pinned out. Nothing is touched if `config` is out
    /// of range.
    pub fn new_blocking_word<T: Instance + 'd>(
        peri: impl crate::IntoAssigned<Assigned = crate::Assigned<'d, T>>,
        config: Config,
    ) -> Result<Self, ConfigError> {
        crate::claim::check::<T>().map_err(ConfigError::NotGranted)?;
        let peri = peri.into_assigned();
        let (peri, _) = peri.into_parts();
        // SAFETY: Assigned proves this singleton's platform configuration.
        unsafe { Self::new_blocking_word_raw(peri, T::frequency(), config) }
    }

    /// Initialize with a raw singleton and explicit hardware settings.
    ///
    /// # Safety
    ///
    /// The platform must grant access and apply the pins and clocks described by
    /// this instance's configuration.
    pub unsafe fn new_blocking_word_raw<T: Instance>(
        peri: Peri<'d, T>,
        clock_hz: u32,
        config: Config,
    ) -> Result<Self, ConfigError> {
        Self::new_inner(peri, clock_hz, config, None)
    }
}

impl<'d, W: Word> Spi<'d, Async, W> {
    /// Initialize an SPI instance as an interrupt-driven master, and enable
    /// its interrupt line.
    ///
    /// `_irqs` is the [`bind_interrupts!`](crate::bind_interrupts) struct that
    /// routes the instance's line to [`InterruptHandler<T>`]. Otherwise as
    /// [`Spi::new_blocking`].
    ///
    pub fn new_word<T: Instance + InterruptSignal<signal::irq> + 'd>(
        peri: impl crate::IntoAssigned<Assigned = crate::Assigned<'d, T>>,
        irqs: impl Binding<T::Interrupt, InterruptHandler<T>>,
        config: Config,
    ) -> Result<Self, ConfigError> {
        crate::claim::check::<T>().map_err(ConfigError::NotGranted)?;
        let peri = peri.into_assigned();
        let (peri, _) = peri.into_parts();
        // SAFETY: Assigned proves this singleton's platform configuration.
        unsafe { Self::new_word_raw(peri, irqs, T::frequency(), config) }
    }

    /// Initialize with a raw singleton and explicit hardware settings.
    ///
    /// # Safety
    ///
    /// The platform must grant access and apply the pins and clocks described by
    /// this instance's configuration.
    pub unsafe fn new_word_raw<T: Instance + InterruptSignal<signal::irq>>(
        peri: Peri<'d, T>,
        _irqs: impl Binding<T::Interrupt, InterruptHandler<T>>,
        clock_hz: u32,
        config: Config,
    ) -> Result<Self, ConfigError> {
        let spi = Self::new_inner(peri, clock_hz, config, Some(T::LINE))?;
        // SAFETY: `_irqs` proves the line's vector calls `InterruptHandler<T>`,
        // and `new_inner` cleared every SPI interrupt enable.
        unsafe { crate::interrupt::enable_line(T::LINE) };
        Ok(spi)
    }
}

impl<'d, M: crate::mode::Mode, W: Word> Spi<'d, M, W> {
    fn new_inner<T: Instance>(
        peri: Peri<'d, T>,
        clock_hz: u32,
        config: Config,
        line: Option<Line>,
    ) -> Result<Self, ConfigError> {
        // Owning the singleton for `'d` is what makes exclusive register
        // access safe; it is consumed here and handed back when `'d` ends.
        let _ = peri;
        let mbr = mbr(clock_hz, config.frequency)?;
        let claim = crate::claim::enable::<T>().map_err(ConfigError::NotGranted)?;
        let r = T::regs();
        // Start from a stopped transfer with no interrupt enabled: a previous
        // driver of this instance may have been forgotten mid-transfer.
        let bits = frame_size::<W>(r, &config)?;
        abort(r);
        program(r, mbr, bits, &config);

        Ok(Self {
            _claim: claim,
            regs: r,
            state: T::state(),
            clock_hz,
            device_words: T::DEVICE_WORDS,
            timeout: config.timeout,
            wiring: config.wiring,
            line,
            _phantom: PhantomData,
        })
    }

    /// Spin until `ready` holds, surfacing a latched transfer error first.
    fn wait_blocking(&self, ready: impl Fn(&SPI) -> bool) -> Result<(), Error> {
        let mut deadline = self.timeout.start();
        loop {
            self.check_error()?;
            if ready(&self.regs) {
                return Ok(());
            }
            deadline.tick().map_err(|_| Error::Timeout)?;
        }
    }

    /// Word-wide view of `TXDR` so each store pushes exactly one frame.
    fn txdr(&self) -> *mut W {
        self.regs.TXDR().as_ptr() as *mut W
    }

    /// Word-wide view of `RXDR` so each load pops exactly one frame.
    fn rxdr(&self) -> *const W {
        self.regs.RXDR().as_ptr() as *const W
    }

    /// Translate and clear a latched transfer error, if any.
    fn check_error(&self) -> Result<(), Error> {
        let sr = self.regs.SR().read();
        if sr.CRCE() {
            self.regs.IFCR().write(|w| w.set_CRCEC(true));
            return Err(Error::Crc);
        }
        if sr.UDR() {
            self.regs.IFCR().write(|w| w.set_UDRC(true));
            return Err(Error::Underrun);
        }
        if sr.OVR() {
            self.regs.IFCR().write(|w| w.set_OVRC(true));
            return Err(Error::Overrun);
        }
        if sr.MODF() {
            self.regs.IFCR().write(|w| w.set_MODFC(true));
            return Err(Error::ModeFault);
        }
        if sr.TIFRE() {
            self.regs.IFCR().write(|w| w.set_TIFREC(true));
            return Err(Error::Frame);
        }
        Ok(())
    }

    fn set_direction(&self, tx: bool, rx: bool) {
        let comm = if self.wiring == Wiring::HalfDuplex {
            3
        } else {
            match (tx, rx) {
                (true, false) => 1,
                (false, true) => 2,
                _ => 0,
            }
        };
        self.regs.CFG2().modify(|w| w.set_COMM(comm));
        self.regs.CR1().modify(|w| w.set_HDDIR(tx && !rx));
    }

    /// Arm a transaction of `len` frames (`1..=self.device_words`) and assert `CSTART`.
    fn start(&self, len: usize) {
        self.regs.CR1().modify(|w| w.set_SPE(false));
        self.regs.CR2().modify(|w| w.set_TSIZE(len as u16));
        self.regs.CR1().modify(|w| w.set_SPE(true));
        self.regs.CR1().modify(|w| w.set_CSTART(true));
    }

    /// Clear end-of-transfer flags and drop `SPE` after a transaction.
    fn finish(&self) {
        critical_section::with(|_| self.regs.IER().write(|_| {}));
        self.regs.IFCR().write(|w| {
            w.set_EOTC(true);
            w.set_TXTFC(true);
        });
        self.regs.CR1().modify(|w| w.set_SPE(false));
    }

    // --- blocking primitives ------------------------------------------------

    fn chunk_blocking(&mut self, read: &mut [W], write: &[W]) -> Result<(), Error> {
        let len = read.len().max(write.len());
        let (tx, rx) = self
            .wiring
            .directions(!read.is_empty(), !write.is_empty())?;
        self.set_direction(tx, rx);
        self.start(len);
        let guard = AbortGuard::new(self.regs);
        for i in 0..len {
            if tx {
                let word = write.get(i).copied().unwrap_or_default();
                self.wait_blocking(|r| r.SR().read().TXP())?;
                // SAFETY: The access width matches the configured frame type.
                unsafe { self.txdr().write_volatile(word) };
            }
            if rx {
                self.wait_blocking(|r| r.SR().read().RXP())?;
                // SAFETY: The access width matches the configured frame type.
                let word = unsafe { self.rxdr().read_volatile() };
                if let Some(slot) = read.get_mut(i) {
                    *slot = word;
                }
            }
        }
        self.wait_blocking(|r| r.SR().read().EOT())?;
        self.finish();
        guard.defuse();
        Ok(())
    }

    fn transfer_blocking(&mut self, mut read: &mut [W], mut write: &[W]) -> Result<(), Error> {
        loop {
            let len = read.len().max(write.len());
            if len == 0 {
                return Ok(());
            }
            let chunk = len.min(self.device_words);
            let (r_head, r_tail) = read.split_at_mut(chunk.min(read.len()));
            let (w_head, w_tail) = write.split_at(chunk.min(write.len()));
            self.chunk_blocking(r_head, w_head)?;
            read = r_tail;
            write = w_tail;
        }
    }
}

/// Async primitives: only an [`Async`] driver's line reaches the waker.
impl<W: Word> Spi<'_, Async, W> {
    async fn wait_flag(
        &self,
        arm: fn(&SPI),
        ready: impl Fn(&Self) -> Option<Result<(), Error>>,
    ) -> Result<(), Error> {
        poll_fn(|cx| {
            if let Some(res) = ready(self) {
                return Poll::Ready(res);
            }
            self.state.waker.register(cx.waker());
            critical_section::with(|_| arm(&self.regs));
            if let Some(res) = ready(self) {
                return Poll::Ready(res);
            }
            Poll::Pending
        })
        .await
    }

    fn arm_errors(r: &SPI) {
        r.IER().modify(|w| {
            w.set_OVRIE(true);
            w.set_UDRIE(true);
            w.set_CRCEIE(true);
            w.set_MODFIE(true);
            w.set_TIFREIE(true);
        });
    }

    async fn wait_txp(&self) -> Result<(), Error> {
        self.wait_flag(
            |r| {
                Self::arm_errors(r);
                r.IER().modify(|w| w.set_TXPIE(true));
            },
            |s| match s.check_error() {
                Err(e) => Some(Err(e)),
                Ok(()) if s.regs.SR().read().TXP() => Some(Ok(())),
                Ok(()) => None,
            },
        )
        .await
    }

    async fn wait_rxp(&self) -> Result<(), Error> {
        self.wait_flag(
            |r| {
                Self::arm_errors(r);
                r.IER().modify(|w| w.set_RXPIE(true));
            },
            |s| match s.check_error() {
                Err(e) => Some(Err(e)),
                Ok(()) if s.regs.SR().read().RXP() => Some(Ok(())),
                Ok(()) => None,
            },
        )
        .await
    }

    async fn wait_eot(&self) -> Result<(), Error> {
        self.wait_flag(
            |r| {
                Self::arm_errors(r);
                r.IER().modify(|w| w.set_EOTIE(true));
            },
            |s| match s.check_error() {
                Err(err) => Some(Err(err)),
                Ok(()) => s.regs.SR().read().EOT().then_some(Ok(())),
            },
        )
        .await
    }

    async fn chunk_async(&mut self, read: &mut [W], write: &[W]) -> Result<(), Error> {
        let len = read.len().max(write.len());
        let (tx, rx) = self
            .wiring
            .directions(!read.is_empty(), !write.is_empty())?;
        self.set_direction(tx, rx);
        self.start(len);
        let guard = AbortGuard::new(self.regs);
        for i in 0..len {
            if tx {
                let word = write.get(i).copied().unwrap_or_default();
                self.wait_txp().await?;
                // SAFETY: The access width matches the configured frame type.
                unsafe { self.txdr().write_volatile(word) };
            }
            if rx {
                self.wait_rxp().await?;
                // SAFETY: The access width matches the configured frame type.
                let word = unsafe { self.rxdr().read_volatile() };
                if let Some(slot) = read.get_mut(i) {
                    *slot = word;
                }
            }
        }
        self.wait_eot().await?;
        self.finish();
        guard.defuse();
        Ok(())
    }

    async fn transfer_async(&mut self, mut read: &mut [W], mut write: &[W]) -> Result<(), Error> {
        loop {
            let len = read.len().max(write.len());
            if len == 0 {
                return Ok(());
            }
            let chunk = len.min(self.device_words);
            let (r_head, r_tail) = read.split_at_mut(chunk.min(read.len()));
            let (w_head, w_tail) = write.split_at(chunk.min(write.len()));
            self.chunk_async(r_head, w_head).await?;
            read = r_tail;
            write = w_tail;
        }
    }
}

/// Upper bound on status polls while waiting for a suspend request to take
/// effect. Drop cannot await or read a clock, so this is a spin count: well
/// beyond one frame at the slowest `MBR` divider.
const ABORT_SPINS: u32 = 200_000;

/// Stop a transaction that ended early, by error or by a dropped future.
///
/// RM0457 has a master stop an ongoing transaction by suspending it (`CSUSP`,
/// then `SUSP`) before clearing `SPE`; clearing `SPE` resets the FIFOs. Every
/// interrupt enable and status flag is cleared too, so the next transfer starts
/// from the same state [`Spi::new`] leaves.
fn abort(r: SPI) {
    critical_section::with(|_| {
        r.IER().write(|w| {
            w.set_TXPIE(false);
            w.set_RXPIE(false);
            w.set_EOTIE(false);
            w.set_OVRIE(false);
            w.set_MODFIE(false);
            w.set_TIFREIE(false);
        })
    });
    if r.CR1().read().CSTART() {
        r.CR1().modify(|w| w.set_CSUSP(true));
        let mut spins = ABORT_SPINS;
        while spins > 0 && !r.SR().read().SUSP() && !r.SR().read().EOT() {
            spins -= 1;
        }
    }
    r.IFCR().write(|w| {
        w.set_EOTC(true);
        w.set_TXTFC(true);
        w.set_UDRC(true);
        w.set_CRCEC(true);
        w.set_OVRC(true);
        w.set_TIFREC(true);
        w.set_MODFC(true);
        w.set_SUSPC(true);
    });
    r.CR1().modify(|w| w.set_SPE(false));
    r.CFG1().modify(|w| {
        w.set_TXDMAEN(false);
        w.set_RXDMAEN(false);
    });
    r.CFG2().modify(|w| w.set_COMM(0));
}

/// Runs [`abort`] when dropped unless [`defuse`](Self::defuse)d, so an error
/// propagated with `?` and an async transfer dropped mid-flight both leave the
/// peripheral disabled with empty FIFOs.
struct AbortGuard {
    regs: SPI,
    armed: bool,
}

impl AbortGuard {
    fn new(regs: SPI) -> Self {
        Self { regs, armed: true }
    }

    /// The transaction completed cleanly; skip the abort.
    fn defuse(mut self) {
        self.armed = false;
    }
}

impl Drop for AbortGuard {
    fn drop(&mut self) {
        if self.armed {
            abort(self.regs);
        }
    }
}

/// Split an [`embedded_hal`] [`Mode`] into `(CPOL, CPHA)` register bits.
fn mode_bits(mode: Mode) -> (bool, bool) {
    (
        matches!(mode.polarity, Polarity::IdleHigh),
        matches!(mode.phase, Phase::CaptureOnSecondTransition),
    )
}

/// Disables the peripheral and the line [`Spi::new`] enabled. A transfer
/// cannot be in flight here: it borrows the driver, and a dropped async one
/// has already been suspended through its abort guard.
impl<M: crate::mode::Mode, W: Word> Drop for Spi<'_, M, W> {
    fn drop(&mut self) {
        if let Some(line) = self.line {
            crate::interrupt::disable_line(line);
        }
        // Clears every interrupt enable and `SPE`.
        abort(self.regs);
    }
}

/// Reprograms the clock, mode, bit order, and timeout between transfers. On
/// error nothing changes.
impl<M: crate::mode::Mode, W: Word> SetConfig for Spi<'_, M, W> {
    type Config = Config;
    type ConfigError = ConfigError;

    fn set_config(&mut self, config: &Config) -> Result<(), ConfigError> {
        let mbr = mbr(self.clock_hz, config.frequency)?;
        let bits = frame_size::<W>(self.regs, config)?;
        program(self.regs, mbr, bits, config);
        self.timeout = config.timeout;
        self.wiring = config.wiring;
        Ok(())
    }
}

impl<M: crate::mode::Mode, W: Word> ErrorType for Spi<'_, M, W> {
    type Error = Error;
}

impl<M: crate::mode::Mode, W: Word> embedded_hal::spi::SpiBus<W> for Spi<'_, M, W> {
    fn read(&mut self, words: &mut [W]) -> Result<(), Error> {
        self.transfer_blocking(words, &[])
    }

    fn write(&mut self, words: &[W]) -> Result<(), Error> {
        self.transfer_blocking(&mut [], words)
    }

    fn transfer(&mut self, read: &mut [W], write: &[W]) -> Result<(), Error> {
        self.transfer_blocking(read, write)
    }

    fn transfer_in_place(&mut self, words: &mut [W]) -> Result<(), Error> {
        if !words.is_empty() {
            self.wiring.directions(true, true)?;
        }
        let len = words.len();
        let mut offset = 0;
        while offset < len {
            let chunk = (len - offset).min(self.device_words);
            let end = offset + chunk;
            self.chunk_in_place_blocking(&mut words[offset..end])?;
            offset = end;
        }
        Ok(())
    }

    fn flush(&mut self) -> Result<(), Error> {
        Ok(())
    }
}

impl<M: crate::mode::Mode, W: Word> Spi<'_, M, W> {
    fn chunk_in_place_blocking(&mut self, words: &mut [W]) -> Result<(), Error> {
        self.set_direction(true, true);
        self.start(words.len());
        let guard = AbortGuard::new(self.regs);
        for word in words.iter_mut() {
            self.wait_blocking(|r| r.SR().read().TXP())?;
            // SAFETY: word-width store to this instance's `TXDR` pushes one frame.
            unsafe { self.txdr().write_volatile(*word) };
            self.wait_blocking(|r| r.SR().read().RXP())?;
            // SAFETY: word-width load from this instance's `RXDR` pops one frame.
            *word = unsafe { self.rxdr().read_volatile() };
        }
        self.wait_blocking(|r| r.SR().read().EOT())?;
        self.finish();
        guard.defuse();
        Ok(())
    }
}

impl<W: Word> Spi<'_, Async, W> {
    async fn chunk_in_place_async(&mut self, words: &mut [W]) -> Result<(), Error> {
        self.set_direction(true, true);
        self.start(words.len());
        let guard = AbortGuard::new(self.regs);
        for word in words.iter_mut() {
            self.wait_txp().await?;
            // SAFETY: word-width store to this instance's `TXDR` pushes one frame.
            unsafe { self.txdr().write_volatile(*word) };
            self.wait_rxp().await?;
            // SAFETY: word-width load from this instance's `RXDR` pops one frame.
            *word = unsafe { self.rxdr().read_volatile() };
        }
        self.wait_eot().await?;
        self.finish();
        guard.defuse();
        Ok(())
    }
}

impl<W: Word> embedded_hal_async::spi::SpiBus<W> for Spi<'_, Async, W> {
    async fn read(&mut self, words: &mut [W]) -> Result<(), Error> {
        self.transfer_async(words, &[]).await
    }

    async fn write(&mut self, words: &[W]) -> Result<(), Error> {
        self.transfer_async(&mut [], words).await
    }

    async fn transfer(&mut self, read: &mut [W], write: &[W]) -> Result<(), Error> {
        self.transfer_async(read, write).await
    }

    async fn transfer_in_place(&mut self, words: &mut [W]) -> Result<(), Error> {
        if !words.is_empty() {
            self.wiring.directions(true, true)?;
        }
        let len = words.len();
        let mut offset = 0;
        while offset < len {
            let chunk = (len - offset).min(self.device_words);
            let end = offset + chunk;
            self.chunk_in_place_async(&mut words[offset..end]).await?;
            offset = end;
        }
        Ok(())
    }

    async fn flush(&mut self) -> Result<(), Error> {
        Ok(())
    }
}

impl<M: crate::mode::Mode> DeviceBus for Spi<'_, M> {
    type ConfigError = ConfigError;

    fn configure_device(
        &mut self,
        hw: DeviceHwConfig,
        select: Option<u8>,
        operations: &[embedded_hal::spi::Operation<'_, u8>],
    ) -> DeviceResult {
        if select.is_some_and(|index| index != 0) {
            return Err(DeviceError::UnsupportedChipSelect);
        }
        let count = device_word_count(operations);
        if count > self.device_words {
            return Err(DeviceError::TransactionTooLong);
        }
        if count == 0
            && select.is_some()
            && operations
                .iter()
                .any(|op| matches!(op, embedded_hal::spi::Operation::DelayNs(ns) if *ns != 0))
        {
            return Err(DeviceError::UnsupportedDelay);
        }
        self.set_config(&Config {
            mode: hw.mode,
            frequency: hw.frequency,
            lsb_first: hw.lsb_first,
            timeout: self.timeout,
            ..Config::default()
        })
        .map_err(DeviceError::Configuration)?;
        self.regs.CFG2().modify(|w| {
            w.set_SSM(select.is_none());
            w.set_SSOE(select.is_some());
            w.set_SSIOP(hw.polarity.apply(true));
            w.set_SSOM(false);
        });
        Ok(())
    }

    fn device_transaction<D: embedded_hal::delay::DelayNs>(
        &mut self,
        operations: &mut [embedded_hal::spi::Operation<'_, u8>],
        delay: &mut Option<D>,
    ) -> DeviceResult {
        let count = device_word_count(operations);
        let guard = AbortGuard::new(self.regs);
        if count != 0 {
            self.start(count);
        }
        for frame in frames(operations) {
            match frame {
                Frame::Delay(ns) => {
                    if let Some(delay) = delay {
                        delay.delay_ns(ns);
                    }
                }
                Frame::Word(tx, rx) => {
                    self.wait_blocking(|r| r.SR().read().TXP())
                        .map_err(DeviceError::Bus)?;
                    // SAFETY: A byte store to TXDR transmits one 8-bit frame.
                    unsafe { self.txdr().write_volatile(tx) };
                    self.wait_blocking(|r| r.SR().read().RXP())
                        .map_err(DeviceError::Bus)?;
                    // SAFETY: A byte load from RXDR pops the received frame.
                    let value = unsafe { self.rxdr().read_volatile() };
                    if let Some(rx) = rx {
                        *rx = value;
                    }
                }
            }
        }
        self.finish_device(count)?;
        guard.defuse();
        Ok(())
    }
}

fn device_word_count(operations: &[embedded_hal::spi::Operation<'_, u8>]) -> usize {
    operations
        .iter()
        .map(word_count)
        .fold(0, usize::saturating_add)
}

impl<M: crate::mode::Mode> Spi<'_, M> {
    fn finish_device(&self, count: usize) -> DeviceResult {
        if count != 0 {
            self.wait_blocking(|r| r.SR().read().EOT())
                .map_err(DeviceError::Bus)?;
            self.finish();
        }
        Ok(())
    }
}

impl AsyncDeviceBus for Spi<'_, Async> {
    async fn device_transaction_async<D: embedded_hal_async::delay::DelayNs>(
        &mut self,
        operations: &mut [embedded_hal::spi::Operation<'_, u8>],
        delay: &mut Option<D>,
    ) -> DeviceResult {
        let count = device_word_count(operations);
        let guard = AbortGuard::new(self.regs);
        if count != 0 {
            self.start(count);
        }
        for frame in frames(operations) {
            match frame {
                Frame::Delay(ns) => {
                    if let Some(delay) = delay {
                        delay.delay_ns(ns).await;
                    }
                }
                Frame::Word(tx, rx) => {
                    self.wait_txp().await.map_err(DeviceError::Bus)?;
                    // SAFETY: A byte store to TXDR transmits one 8-bit frame.
                    unsafe { self.txdr().write_volatile(tx) };
                    self.wait_rxp().await.map_err(DeviceError::Bus)?;
                    // SAFETY: A byte load from RXDR pops the received frame.
                    let value = unsafe { self.rxdr().read_volatile() };
                    if let Some(rx) = rx {
                        *rx = value;
                    }
                }
            }
        }
        self.finish_device(count)?;
        guard.defuse();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{ConfigError, mbr};

    #[test]
    fn programs_frame_size_crc_and_hardware_nss() {
        use super::{Config, HardwareNss, frame_size, program};

        let mut image = [0u32; 0x400 / 4];
        // SAFETY: image contains the complete SPI register block.
        let regs = unsafe { super::SPI::from_ptr(image.as_mut_ptr().cast()) };
        regs.HWCFGR1().write(|w| {
            w.set_DSCFG(1);
            w.set_CRCCFG(1);
        });
        let config = Config {
            frame_bits: Some(24),
            crc_polynomial: Some(0x86_4cfb),
            nss: Some(HardwareNss {
                active_high: true,
                setup_cycles: 3,
                inter_word_cycles: 4,
                pulse_between_words: true,
            }),
            ..Config::default()
        };
        assert_eq!(
            frame_size::<u16>(regs, &config),
            Err(ConfigError::InvalidFrameSize)
        );
        program(regs, 2, frame_size::<u32>(regs, &config).unwrap(), &config);
        assert_eq!(regs.CFG1().read().DSIZE(), 23);
        assert_eq!(regs.CFG1().read().CRCSIZE(), 23);
        assert_eq!(regs.CRCPOLY().read().CRCPOLY(), 0x86_4cfb);
        assert!(regs.CFG1().read().CRCEN());
        let nss = regs.CFG2().read();
        assert!(nss.SSOE() && nss.SSIOP() && nss.SSOM() && !nss.SSM());
        assert_eq!(nss.MSSI(), 3);
        assert_eq!(nss.MIDI(), 4);
    }

    #[test]
    fn mbr_picks_divider_within_frequency() {
        // 100 MHz kernel, 1 MHz target: /128 (MBR 6) = 781 kHz <= 1 MHz;
        // /64 (MBR 5) = 1.5 MHz > 1 MHz, so MBR 6 is chosen.
        assert_eq!(mbr(100_000_000, 1_000_000), Ok(6));
    }

    #[test]
    fn mbr_floors_fast_and_rejects_slow() {
        // Faster than f_clk / 2 runs at f_clk / 2, still within the request.
        assert_eq!(mbr(1_000_000, 100_000_000), Ok(0));
        // The slowest divider, f_clk / 256, and just below it.
        assert_eq!(mbr(256_000_000, 1_000_000), Ok(7));
        assert_eq!(
            mbr(256_000_256, 1_000_000),
            Err(ConfigError::FrequencyOutOfRange)
        );
        // Used to saturate at MBR 7 and run far faster than asked.
        assert_eq!(mbr(u32::MAX, 1), Err(ConfigError::FrequencyOutOfRange));
        assert_eq!(mbr(64_000_000, 0), Err(ConfigError::FrequencyOutOfRange));
    }
}
