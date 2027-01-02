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

//! SPI master driver backed by an i.MX9 LPSPI instance.
//!
//! Select an instance by handing its peripheral singleton to a constructor.
//! [`Spi::new_blocking`] needs nothing else and gives an `Spi<'d, Blocking>`
//! with the blocking transfers ([`embedded_hal::spi::SpiBus`]). [`Spi::new`]
//! also takes the binding that proves the instance's vector reaches
//! [`InterruptHandler`], and gives an `Spi<'d, Async>` that adds the async
//! transfers ([`embedded_hal_async::spi::SpiBus`]):
//!
//! ```ignore
//! consortium_hal_imx9::bind_interrupts!(struct Irqs {
//!     LPSPI1 => spi::InterruptHandler<peripherals::LPSPI1>;
//! });
//!
//! let p = consortium_hal_imx9::init();
//! let mut spi = Spi::new(p.LPSPI1, Irqs, spi::Config::default())?;
//! spi.write(&[0x9f]).await?;
//! ```
//!
//! On i.MX 952, whose LPSPI9 reaches the CM7 only through IRQSTEER, bind the
//! IRQSTEER output that carries it instead of a line of its own. The async
//! constructor enables the line, and dropping the driver disables the module
//! and that line again. A driver borrows its singleton for `'d`, so
//! `Spi::new_blocking(p.LPSPI1.reborrow(), …)` hands the instance back when the
//! driver goes out of scope. [`SetConfig`] changes the clock, mode, bit order,
//! chip select, or timeout of a live driver.
//!
//! The controller defaults to full duplex with 8-bit frames. The driver drives one
//! hardware chip-select (`PCS`) and holds it asserted for the duration of each
//! `SpiBus` method call (via the `TCR.CONT` flag), releasing it on the final
//! word so a bus method reads as one framed transaction. A transfer that
//! fails, or an async one dropped mid-flight, soft-resets the module so `PCS`
//! is released and the FIFOs are empty before control returns.
//!
//! Every blocking wait is bounded by [`Config::timeout`] and fails with
//! [`Error::Timeout`] if the module stops shifting — for example because its
//! functional clock was gated.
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
use pac::peripherals::lpspi::{LPSPI, LPSPI_TDR};

use crate::hal::interrupt::typelevel::{Binding, Handler, InterruptSignal};
use crate::hal::line::Line;
use crate::hal::timeout::Timeout;
use crate::mode::{Async, Blocking};
use crate::pac;

/// A FIFO word supported by this SPI controller.
pub trait Word: crate::dma::DmaWord + 'static + Into<u32> {
    #[doc(hidden)]
    fn from_fifo(value: u32) -> Self;
}

impl Word for u8 {
    fn from_fifo(value: u32) -> Self {
        value as Self
    }
}

impl Word for u16 {
    fn from_fifo(value: u32) -> Self {
        value as Self
    }
}

impl Word for u32 {
    fn from_fifo(value: u32) -> Self {
        value as Self
    }
}

use consortium_hal::bus::spi::{AsyncDeviceBus, DeviceBus, Frame, frames, word_count};

consortium_hal::__spi_device!(crate);

type DeviceResult = Result<(), DeviceError<Error, ConfigError>>;

mod dma_transfer;
pub use dma_transfer::SpiTarget;

/// SPI transfer error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[non_exhaustive]
pub enum Error {
    /// The receive FIFO overflowed (a returned word was dropped).
    Overrun,
    /// The transmit FIFO underflowed during a frame.
    Underrun,
    /// A blocking wait ran out of its [`Timeout`] budget.
    Timeout,
    /// The DMA channel reported a transfer error.
    Dma(crate::dma::Error),
    /// The DMA length, direction or peripheral instance is invalid.
    InvalidDma,
    /// The operation requires a data direction disallowed by the wiring.
    Direction,
}

impl embedded_hal::spi::Error for Error {
    fn kind(&self) -> ErrorKind {
        match self {
            Error::Overrun => ErrorKind::Overrun,
            Error::Underrun
            | Error::Timeout
            | Error::Dma(_)
            | Error::InvalidDma
            | Error::Direction => ErrorKind::Other,
        }
    }
}

/// Platform clock and chip-select routing for the controller.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct HwConfig {
    pub clock_hz: u32,
    /// Unrouted hardware PCS used while a GPIO controls chip select.
    pub gpio_pcs: Option<u8>,
    /// Active-high hardware PCS lines. Initialize their idle polarity together.
    pub active_high_pcs: u8,
}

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

/// SPI configuration, applied by the constructors and by [`SetConfig::set_config`].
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
    /// Peripheral chip-select line (`PCS[n]`) asserted during transfers.
    pub pcs: u8,
    /// Bound on every blocking wait: one FIFO slot, one received word, the
    /// end of a flush. Default [`Timeout::DEFAULT`].
    pub timeout: Timeout,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            frequency: 1_000_000,
            mode: MODE_0,
            lsb_first: false,
            wiring: Wiring::FullDuplex,
            pcs: 0,
            timeout: Timeout::DEFAULT,
        }
    }
}

/// A [`Config`] the instance cannot run at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[non_exhaustive]
pub enum ConfigError {
    /// Platform clock claim refused.
    NotGranted(crate::claim::ClaimError),
    /// The PCS index or polarity mask is outside this controller's capabilities.
    InvalidChipSelect,
    /// [`Config::frequency`] is zero, or below the slowest SCK the divider
    /// reaches from the functional clock (`f_clk / 257`). A frequency above
    /// the fastest (`f_clk / 2`) runs at the fastest, which stays within it.
    FrequencyOutOfRange,
}

/// Compute `CCR.SCKDIV` for a target SCK frequency.
///
/// LPSPI derives `f_sck = f_clk / (SCKDIV + 2)`, so `SCKDIV = f_clk/f_sck - 2`
/// in an 8-bit field. The divider is rounded up so the actual clock never
/// exceeds the requested frequency.
const fn sckdiv(clock_hz: u32, frequency: u32) -> Result<u8, ConfigError> {
    if frequency == 0 {
        return Err(ConfigError::FrequencyOutOfRange);
    }
    let div = clock_hz.div_ceil(frequency);
    if div < 2 {
        Ok(0)
    } else if div - 2 > 255 {
        Err(ConfigError::FrequencyOutOfRange)
    } else {
        Ok((div - 2) as u8)
    }
}

/// Program a disabled module with SCK divider `div`, then enable
/// it. `CFGR1` and `CCR` are only writable while `CR.MEN` is clear.
fn program(r: LPSPI, div: u8, active_high_pcs: u8, wiring: Wiring, master: bool) {
    r.CR().modify(|w| w.set_MEN(false));
    r.CFGR1().modify(|w| {
        w.set_MASTER(master);
        w.set_PCSPOL(active_high_pcs);
        // On a shared line both input and output use SDO. Release the output
        // between frames and whenever the transmit path is masked.
        w.set_PINCFG(if wiring == Wiring::HalfDuplex { 1 } else { 0 });
        w.set_OUTCFG(wiring == Wiring::HalfDuplex);
    });
    r.CCR().modify(|w| w.set_SCKDIV(div));
    // Watermarks at zero: `TDF` asserts when the TX FIFO is empty and `RDF`
    // asserts as soon as a word is received, which suits word-at-a-time
    // full-duplex framing.
    r.FCR().write(|w| {
        w.set_TXWATER(0);
        w.set_RXWATER(0);
    });
    r.CR().modify(|w| w.set_MEN(true));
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

    /// Handle the LPSPI instance's interrupt.
    ///
    /// Masks every enabled interrupt whose flag is asserted and wakes the
    /// pending transfer, which re-arms the ones it still needs on the next poll.
    fn on_interrupt(&self, r: LPSPI) {
        let sr = r.SR().read();
        let ier = r.IER().read();
        let fire = (ier.TDIE() && sr.TDF())
            || (ier.RDIE() && sr.RDF())
            || (ier.TEIE() && sr.TEF())
            || (ier.REIE() && sr.REF());
        if fire {
            r.IER().modify(|w| {
                w.set_TDIE(false);
                w.set_RDIE(false);
                w.set_TEIE(false);
                w.set_REIE(false);
            });
            self.waker.wake();
        }
    }
}

/// Crate-internal half of [`Instance`]: visible to the generated bindings that
/// implement it, sealed against downstream crates.
pub(crate) trait SealedInstance: crate::claim::Clocked {
    const PCS_COUNT: u8;
    /// This instance's register block, at its database-resolved base.
    fn regs() -> LPSPI;
    /// This instance's dedicated interrupt state.
    fn state() -> &'static State;
}

::consortium_hal::lines! {
    /// Interrupt lines of an LPSPI instance.
    pub struct Lines {
        /// This instance's interrupt line.
        irq,
    }
}

/// An LPSPI instance the [`Spi`] driver can drive.
///
/// Implemented by the generated peripheral singletons; sealed so the base
/// address and interrupt state stay single-sourced from the chip database.
#[allow(private_bounds)]
pub trait Instance: SealedInstance + consortium_hal::Instance<Hw = HwConfig> {
    /// Every interrupt line this instance raises toward this core.
    const LINES: Lines;
}

/// Bind a generated peripheral singleton to this driver. Invoked only by the
/// generated `peripherals` module.
macro_rules! impl_spi {
    ($instance:ident, $base:expr, $lines:tt) => {
        ::consortium_hal::impl_signals!(crate, spi, $instance, $lines);

        crate::claim::clocked!($instance);

        impl crate::spi::SealedInstance for crate::peripherals::$instance {
            const PCS_COUNT: u8 = match stringify!($instance).as_bytes() {
                b"LPSPI4" => 3,
                _ => 2,
            };

            #[inline]
            fn regs() -> crate::pac::peripherals::lpspi::LPSPI {
                // SAFETY: `$base` is this instance's base as extracted from the
                // chip database, and the singleton this impl is keyed to can be
                // held by only one driver at a time.
                unsafe { crate::pac::peripherals::lpspi::LPSPI::from_ptr($base as *mut ()) }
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
    /// A DMA channel that can serve `T`'s LPSPI transmit request.
    TxDma
);
crate::dma::dma_trait!(
    /// A DMA channel that can serve `T`'s LPSPI receive request.
    RxDma
);

/// The interrupt handler of instance `T`, for [`bind_interrupts!`](crate::bind_interrupts).
///
/// It masks every enabled source whose flag is asserted and wakes the waiting
/// transfer, and leaves alone any source that is not enabled. A call with
/// nothing of its own pending (another input on a shared IRQSTEER output, or a
/// [`Blocking`] driver, which enables none) therefore does nothing.
pub struct InterruptHandler<T: Instance> {
    _instance: PhantomData<T>,
}

impl<T: Instance + InterruptSignal<signal::irq>> Handler<T::Interrupt> for InterruptHandler<T> {
    unsafe fn on_interrupt() {
        T::state().on_interrupt(T::regs());
    }
}

/// SPI master over one LPSPI instance, borrowed for `'d`.
///
/// `M` is [`Blocking`] or [`Async`]; see the [module docs](self).
pub struct Spi<'d, M: crate::mode::Mode, W: Word = u8> {
    _claim: crate::claim::Claim,
    regs: LPSPI,
    state: &'static State,
    clock_hz: u32,
    pcs_count: u8,
    cpol: bool,
    cpha: bool,
    lsb_first: bool,
    pcs: u8,
    gpio_pcs: Option<u8>,
    active_high_pcs: u8,
    timeout: Timeout,
    wiring: Wiring,
    /// The line [`Spi::new`] enabled, which [`Drop`] disables. `None` for a
    /// [`Blocking`] driver.
    line: Option<Line>,
    _phantom: PhantomData<(&'d mut (), M, W)>,
}

impl<'d> Spi<'d, Blocking> {
    /// Initialize an LPSPI instance as a polling master.
    ///
    /// `clock_hz` is the instance's functional clock; the platform must leave
    /// the instance clocked and pinned out. Nothing is touched if `config` is
    /// out of range.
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
        hw: HwConfig,
        config: Config,
    ) -> Result<Self, ConfigError> {
        // SAFETY: Inherits the explicit platform requirements above.
        unsafe { Self::new_blocking_word_raw(peri, hw, config) }
    }
}

impl<'d> Spi<'d, Async> {
    /// Initialize an LPSPI instance as an interrupt-driven master, and enable
    /// its interrupt line.
    ///
    /// `_irqs` is the [`bind_interrupts!`](crate::bind_interrupts) struct that
    /// routes the instance's line to [`InterruptHandler<T>`]. On i.MX 95/952 a
    /// steered instance's line is its IRQSTEER output. Otherwise as
    /// [`Spi::new_blocking`].
    ///
    /// ```compile_fail,E0277
    /// use consortium_hal_imx9::peripherals::{LPSPI1, LPSPI2};
    /// use consortium_hal_imx9::spi::{self, Config, Spi};
    /// use consortium_hal_imx9::{Assigned, bind_interrupts};
    ///
    /// bind_interrupts!(struct Irqs {
    ///     LPSPI2 => spi::InterruptHandler<LPSPI2>;
    /// });
    ///
    /// fn new(peri: Assigned<'static, LPSPI1>) {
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
        hw: HwConfig,
        config: Config,
    ) -> Result<Self, ConfigError> {
        // SAFETY: Inherits the explicit platform requirements above.
        unsafe { Self::new_word_raw(peri, _irqs, hw, config) }
    }
}

impl<'d, W: Word> Spi<'d, Blocking, W> {
    /// Initialize an LPSPI instance as a polling master.
    ///
    /// `clock_hz` is the instance's functional clock; the platform must leave
    /// the instance clocked and pinned out. Nothing is touched if `config` is
    /// out of range.
    pub fn new_blocking_word<T: Instance + 'd>(
        peri: impl crate::IntoAssigned<Assigned = crate::Assigned<'d, T>>,
        config: Config,
    ) -> Result<Self, ConfigError> {
        let peri = peri.into_assigned();
        let (peri, hw) = peri.into_parts();
        // SAFETY: Assigned proves this singleton's platform configuration.
        unsafe { Self::new_blocking_word_raw(peri, hw, config) }
    }

    /// Initialize with a raw singleton and explicit hardware settings.
    ///
    /// # Safety
    ///
    /// The platform must grant access and apply the pins and clocks described by
    /// this instance's configuration.
    pub unsafe fn new_blocking_word_raw<T: Instance>(
        peri: Peri<'d, T>,
        hw: HwConfig,
        config: Config,
    ) -> Result<Self, ConfigError> {
        Self::new_inner(peri, hw, config, None, true)
    }
}

impl<'d, W: Word> Spi<'d, Async, W> {
    /// Initialize an LPSPI instance as an interrupt-driven master, and enable
    /// its interrupt line.
    ///
    /// `_irqs` is the [`bind_interrupts!`](crate::bind_interrupts) struct that
    /// routes the instance's line to [`InterruptHandler<T>`]. On i.MX 95/952 a
    /// steered instance's line is its IRQSTEER output. Otherwise as
    /// [`Spi::new_blocking`].
    ///
    pub fn new_word<T: Instance + InterruptSignal<signal::irq> + 'd>(
        peri: impl crate::IntoAssigned<Assigned = crate::Assigned<'d, T>>,
        irqs: impl Binding<T::Interrupt, InterruptHandler<T>>,
        config: Config,
    ) -> Result<Self, ConfigError> {
        let peri = peri.into_assigned();
        let (peri, hw) = peri.into_parts();
        // SAFETY: Assigned proves this singleton's platform configuration.
        unsafe { Self::new_word_raw(peri, irqs, hw, config) }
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
        hw: HwConfig,
        config: Config,
    ) -> Result<Self, ConfigError> {
        let spi = Self::new_inner(peri, hw, config, Some(T::LINE), true)?;
        // SAFETY: `_irqs` proves the line's vector calls `InterruptHandler<T>`,
        // and `new_inner`'s software reset left every LPSPI interrupt enable
        // clear.
        unsafe { crate::interrupt::enable_line(T::LINE) };
        Ok(spi)
    }
}

impl<'d, M: crate::mode::Mode, W: Word> Spi<'d, M, W> {
    fn new_inner<T: Instance>(
        peri: Peri<'d, T>,
        hw: HwConfig,
        config: Config,
        line: Option<Line>,
        master: bool,
    ) -> Result<Self, ConfigError> {
        // Owning the singleton for `'d` is what makes exclusive register
        // access safe; it is consumed here and handed back when `'d` ends.
        let _ = peri;
        if config.pcs >= T::PCS_COUNT
            || hw.gpio_pcs.is_some_and(|pcs| pcs >= T::PCS_COUNT)
            || hw.active_high_pcs >= 1 << T::PCS_COUNT
        {
            return Err(ConfigError::InvalidChipSelect);
        }
        let div = sckdiv(hw.clock_hz, config.frequency)?;
        // On i.MX 93 Linux closes the gate of every peripheral no kernel
        // driver claims; the first register access would BusFault without this.
        let claim = crate::claim::enable::<T>().map_err(ConfigError::NotGranted)?;
        let r = T::regs();

        // Software-reset the logic and FIFOs, then release the reset. The
        // reset also clears every interrupt enable.
        r.CR().write(|w| w.set_RST(true));
        r.CR().write(|w| {
            w.set_RST(false);
            w.set_RTF(true);
            w.set_RRF(true);
        });
        program(r, div, hw.active_high_pcs, config.wiring, master);

        let (cpol, cpha) = mode_bits(config.mode);
        Ok(Self {
            _claim: claim,
            regs: r,
            state: T::state(),
            clock_hz: hw.clock_hz,
            pcs_count: T::PCS_COUNT,
            cpol,
            cpha,
            lsb_first: config.lsb_first,
            pcs: config.pcs,
            gpio_pcs: hw.gpio_pcs,
            active_high_pcs: hw.active_high_pcs,
            timeout: config.timeout,
            wiring: config.wiring,
            line,
            _phantom: PhantomData,
        })
    }

    /// Spin until `ready` holds, surfacing a latched FIFO error first.
    fn wait_blocking(&self, ready: impl Fn(&LPSPI) -> bool) -> Result<(), Error> {
        let mut deadline = self.timeout.start();
        loop {
            self.check_error()?;
            if ready(&self.regs) {
                return Ok(());
            }
            deadline.tick().map_err(|_| Error::Timeout)?;
        }
    }

    /// Wait for the module to go idle (`SR.MBF` clear).
    fn flush_blocking(&self) -> Result<(), Error> {
        self.wait_blocking(|r| !r.SR().read().MBF())
    }

    /// TX FIFO depth (`PARAM.TXFIFO` encodes `2^n` words).
    fn tx_fifo_len(&self) -> u32 {
        1 << self.regs.PARAM().read().TXFIFO()
    }

    /// Program `TCR` for one frame, choosing whether to keep `PCS`
    /// asserted afterward (`cont`).
    fn set_frame(&self, cont: bool, continuing: bool) {
        self.frame_command(cont, continuing, false, false);
    }

    fn frame_command(&self, cont: bool, continuing: bool, tx_mask: bool, rx_mask: bool) {
        self.regs.TCR().write(|w| {
            w.set_TXMSK(tx_mask);
            w.set_RXMSK(rx_mask);
            w.set_FRAMESZ((core::mem::size_of::<W>() * 8 - 1) as u16);
            w.set_CPOL(self.cpol);
            w.set_CPHA(self.cpha);
            w.set_LSBF(self.lsb_first);
            w.set_PCS(self.pcs);
            w.set_CONT(cont);
            w.set_CONTC(continuing);
        });
    }

    /// Translate and clear a latched FIFO error, if any.
    fn check_error(&self) -> Result<(), Error> {
        let sr = self.regs.SR().read();
        if sr.REF() {
            self.regs.SR().write(|w| w.set_REF(true));
            return Err(Error::Overrun);
        }
        if sr.TEF() {
            self.regs.SR().write(|w| w.set_TEF(true));
            return Err(Error::Underrun);
        }
        Ok(())
    }

    // --- blocking primitives ------------------------------------------------

    /// Transfer one word, holding `PCS` afterward when `cont` is set (blocking).
    fn transfer_word(&mut self, word: W, cont: bool, (tx, rx): (bool, bool)) -> Result<W, Error> {
        // Wait for transmit-FIFO space.
        let depth = self.tx_fifo_len();
        self.wait_blocking(|r| u32::from(r.FSR().read().TXCOUNT()) < depth)?;
        self.frame_command(cont, false, !tx, !rx);
        if tx {
            self.regs.TDR().write_value(LPSPI_TDR(word.into()));
        }
        if !rx {
            return Ok(W::default());
        }
        // Wait for the received word.
        self.wait_blocking(|r| r.FSR().read().RXCOUNT() > 0)?;
        Ok(W::from_fifo(self.regs.RDR().read().DATA()))
    }

    fn transfer_blocking(&mut self, read: &mut [W], write: &[W]) -> Result<(), Error> {
        let guard = AbortGuard::new(self.regs);
        let len = read.len().max(write.len());
        if len == 0 {
            guard.defuse();
            return Ok(());
        }
        let directions = self
            .wiring
            .directions(!read.is_empty(), !write.is_empty())?;
        for i in 0..len {
            let tx = write.get(i).copied().unwrap_or_default();
            let cont = i + 1 < len;
            let rx = self.transfer_word(tx, cont, directions)?;
            if let Some(slot) = read.get_mut(i) {
                *slot = rx;
            }
        }
        if !directions.1 {
            self.flush_blocking()?;
        }
        guard.defuse();
        Ok(())
    }
}

/// Async primitives: only an [`Async`] driver's line reaches the waker.
impl<W: Word> Spi<'_, Async, W> {
    async fn wait_flag(
        &self,
        arm: fn(&LPSPI),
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

    fn arm_errors(r: &LPSPI) {
        r.IER().modify(|w| {
            w.set_TEIE(true);
            w.set_REIE(true);
        });
    }

    async fn wait_tx_space(&self) -> Result<(), Error> {
        let depth = self.tx_fifo_len();
        self.wait_flag(
            |r| {
                Self::arm_errors(r);
                r.IER().modify(|w| w.set_TDIE(true));
            },
            |s| match s.check_error() {
                Err(e) => Some(Err(e)),
                Ok(()) if u32::from(s.regs.FSR().read().TXCOUNT()) < depth => Some(Ok(())),
                Ok(()) => None,
            },
        )
        .await
    }

    async fn wait_rx(&self) -> Result<(), Error> {
        self.wait_flag(
            |r| {
                Self::arm_errors(r);
                r.IER().modify(|w| w.set_RDIE(true));
            },
            |s| match s.check_error() {
                Err(e) => Some(Err(e)),
                Ok(()) if s.regs.FSR().read().RXCOUNT() > 0 => Some(Ok(())),
                Ok(()) => None,
            },
        )
        .await
    }

    async fn transfer_word_async(
        &mut self,
        word: W,
        cont: bool,
        (tx, rx): (bool, bool),
    ) -> Result<W, Error> {
        self.wait_tx_space().await?;
        self.frame_command(cont, false, !tx, !rx);
        if tx {
            self.regs.TDR().write_value(LPSPI_TDR(word.into()));
        }
        if !rx {
            return Ok(W::default());
        }
        self.wait_rx().await?;
        Ok(W::from_fifo(self.regs.RDR().read().DATA()))
    }

    async fn transfer_async(&mut self, read: &mut [W], write: &[W]) -> Result<(), Error> {
        // Covers an error returned through `?` and a future dropped mid-transfer.
        let guard = AbortGuard::new(self.regs);
        let len = read.len().max(write.len());
        if len == 0 {
            guard.defuse();
            return Ok(());
        }
        let directions = self
            .wiring
            .directions(!read.is_empty(), !write.is_empty())?;
        for i in 0..len {
            let tx = write.get(i).copied().unwrap_or_default();
            let cont = i + 1 < len;
            let rx = self.transfer_word_async(tx, cont, directions).await?;
            if let Some(slot) = read.get_mut(i) {
                *slot = rx;
            }
        }
        if !directions.1 {
            self.flush_blocking()?;
        }
        guard.defuse();
        Ok(())
    }
}

/// Stop a transfer that ended early, by error or by a dropped future.
///
/// A word-at-a-time transfer holds `PCS` asserted between words (`TCR.CONT`),
/// so stopping partway would leave the target selected. A module software
/// reset is the one step that negates `PCS`, empties both FIFOs, and clears the
/// error flags together; it also clears every register but `CR`, so the
/// configuration [`Spi::new`] programmed is saved and restored around it.
fn abort(r: LPSPI) {
    critical_section::with(|_| {
        r.IER().write(|w| {
            w.set_TDIE(false);
            w.set_RDIE(false);
            w.set_TEIE(false);
            w.set_REIE(false);
        })
    });
    let cfgr1 = r.CFGR1().read();
    let ccr = r.CCR().read();
    let fcr = r.FCR().read();
    r.CR().write(|w| w.set_RST(true));
    r.CR().write(|w| {
        w.set_RST(false);
        w.set_RTF(true);
        w.set_RRF(true);
    });
    r.CFGR1().write_value(cfgr1);
    r.CCR().write_value(ccr);
    r.FCR().write_value(fcr);
    r.CR().modify(|w| w.set_MEN(true));
}

/// Runs [`abort`] when dropped unless [`defuse`](Self::defuse)d, so an error
/// propagated with `?` and an async transfer dropped mid-flight both release
/// `PCS` and leave the FIFOs empty.
struct AbortGuard {
    regs: LPSPI,
    armed: bool,
}

impl AbortGuard {
    fn new(regs: LPSPI) -> Self {
        Self { regs, armed: true }
    }

    /// The transfer completed cleanly; skip the abort.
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

/// Disables the module and the line [`Spi::new`] enabled. A transfer cannot
/// be in flight here: it borrows the driver, and a dropped async one has
/// already released `PCS` through its abort guard.
impl<M: crate::mode::Mode, W: Word> Drop for Spi<'_, M, W> {
    fn drop(&mut self) {
        if let Some(line) = self.line {
            crate::interrupt::disable_line(line);
        }
        critical_section::with(|_| {
            self.regs.IER().write(|w| {
                w.set_TDIE(false);
                w.set_RDIE(false);
                w.set_TEIE(false);
                w.set_REIE(false);
            })
        });
        self.regs.CR().modify(|w| w.set_MEN(false));
    }
}

/// Reprograms the clock, mode, bit order, chip select, and timeout between
/// transfers. On error nothing changes.
impl<M: crate::mode::Mode, W: Word> SetConfig for Spi<'_, M, W> {
    type Config = Config;
    type ConfigError = ConfigError;

    fn set_config(&mut self, config: &Config) -> Result<(), ConfigError> {
        if config.pcs >= self.pcs_count {
            return Err(ConfigError::InvalidChipSelect);
        }
        let div = sckdiv(self.clock_hz, config.frequency)?;
        program(self.regs, div, self.active_high_pcs, config.wiring, true);
        (self.cpol, self.cpha) = mode_bits(config.mode);
        self.lsb_first = config.lsb_first;
        self.pcs = config.pcs;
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
        // A throwaway read side keeps the receive FIFO drained so a write does
        // not trip an overrun; `transfer_blocking` handles the empty read slice.
        self.transfer_blocking(&mut [], words)
    }

    fn transfer(&mut self, read: &mut [W], write: &[W]) -> Result<(), Error> {
        self.transfer_blocking(read, write)
    }

    fn transfer_in_place(&mut self, words: &mut [W]) -> Result<(), Error> {
        if !words.is_empty() {
            self.wiring.directions(true, true)?;
        }
        let guard = AbortGuard::new(self.regs);
        let len = words.len();
        for (i, word) in words.iter_mut().enumerate() {
            let cont = i + 1 < len;
            *word = self.transfer_word(*word, cont, (true, true))?;
        }
        guard.defuse();
        Ok(())
    }

    fn flush(&mut self) -> Result<(), Error> {
        self.flush_blocking()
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
        let guard = AbortGuard::new(self.regs);
        let len = words.len();
        for (i, word) in words.iter_mut().enumerate() {
            let cont = i + 1 < len;
            *word = self.transfer_word_async(*word, cont, (true, true)).await?;
        }
        guard.defuse();
        Ok(())
    }

    async fn flush(&mut self) -> Result<(), Error> {
        // Every async transfer already awaited its last received word, so the
        // shifter drains within a word time; no interrupt signals `MBF` clear.
        self.flush_blocking()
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
        let pcs = select
            .or(self.gpio_pcs)
            .ok_or(DeviceError::UnsupportedChipSelect)?;
        if pcs >= self.pcs_count || (select.is_some() && Some(pcs) == self.gpio_pcs) {
            return Err(DeviceError::UnsupportedChipSelect);
        }
        if select.is_some() {
            use embedded_hal::spi::Operation;
            let active_high = self.active_high_pcs & (1 << pcs) != 0;
            if hw.polarity.apply(true) != active_high {
                return Err(DeviceError::UnsupportedChipSelect);
            }
            // Native PCS asserts with the first frame, so it cannot supply
            // a leading delay while selected.
            if operations
                .iter()
                .take_while(|op| word_count(op) == 0)
                .any(|op| matches!(op, Operation::DelayNs(ns) if *ns != 0))
            {
                return Err(DeviceError::UnsupportedDelay);
            }
        }
        self.flush_blocking().map_err(DeviceError::Bus)?;
        self.set_config(&Config {
            mode: hw.mode,
            frequency: hw.frequency,
            lsb_first: hw.lsb_first,
            pcs,
            timeout: self.timeout,
            ..Config::default()
        })
        .map_err(DeviceError::Configuration)
    }

    fn device_transaction<D: embedded_hal::delay::DelayNs>(
        &mut self,
        operations: &mut [embedded_hal::spi::Operation<'_, u8>],
        delay: &mut Option<D>,
    ) -> DeviceResult {
        let guard = AbortGuard::new(self.regs);
        let mut continuing = false;
        for frame in frames(operations) {
            match frame {
                Frame::Delay(ns) => {
                    if let Some(delay) = delay {
                        delay.delay_ns(ns)
                    }
                }
                Frame::Word(tx, rx) => {
                    let depth = self.tx_fifo_len();
                    self.wait_blocking(|r| u32::from(r.FSR().read().TXCOUNT()) < depth)
                        .map_err(DeviceError::Bus)?;
                    self.set_frame(true, continuing);
                    self.regs.TDR().write_value(LPSPI_TDR(u32::from(tx)));
                    continuing = true;
                    self.wait_blocking(|r| r.FSR().read().RXCOUNT() > 0)
                        .map_err(DeviceError::Bus)?;
                    let value = self.regs.RDR().read().DATA() as u8;
                    if let Some(rx) = rx {
                        *rx = value;
                    }
                }
            }
        }
        self.finish_device(continuing)?;
        guard.defuse();
        Ok(())
    }
}

impl<M: crate::mode::Mode> Spi<'_, M> {
    fn finish_device(&self, started: bool) -> DeviceResult {
        if started {
            // MCUX LPSPI_MasterTransferBlocking uses this terminating TCR command
            // to release continuous PCS without clocking another word.
            let depth = self.tx_fifo_len();
            self.wait_blocking(|r| u32::from(r.FSR().read().TXCOUNT()) < depth)
                .map_err(DeviceError::Bus)?;
            self.set_frame(false, false);
            self.flush_blocking().map_err(DeviceError::Bus)?;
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
        let guard = AbortGuard::new(self.regs);
        let mut continuing = false;
        for frame in frames(operations) {
            match frame {
                Frame::Delay(ns) => {
                    if let Some(delay) = delay {
                        delay.delay_ns(ns).await
                    }
                }
                Frame::Word(tx, rx) => {
                    self.wait_tx_space().await.map_err(DeviceError::Bus)?;
                    self.set_frame(true, continuing);
                    self.regs.TDR().write_value(LPSPI_TDR(u32::from(tx)));
                    continuing = true;
                    self.wait_rx().await.map_err(DeviceError::Bus)?;
                    let value = self.regs.RDR().read().DATA() as u8;
                    if let Some(rx) = rx {
                        *rx = value;
                    }
                }
            }
        }
        self.finish_device(continuing)?;
        guard.defuse();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{ConfigError, sckdiv};

    #[test]
    fn half_duplex_uses_sdo_for_input_and_output() {
        let mut image = [0u32; 0x200 / 4];
        // SAFETY: image contains the complete LPSPI register block.
        let regs = unsafe { super::LPSPI::from_ptr(image.as_mut_ptr().cast()) };
        super::program(regs, 11, 0b10, super::Wiring::HalfDuplex, true);
        let config = regs.CFGR1().read();
        assert!(config.MASTER() && config.OUTCFG());
        assert_eq!(config.PINCFG(), 1);
        assert_eq!(config.PCSPOL(), 0b10);
        super::program(regs, 11, 0, super::Wiring::FullDuplex, false);
        assert_eq!(regs.CFGR1().read().PINCFG(), 0);
        assert!(!regs.CFGR1().read().OUTCFG());
        assert!(!regs.CFGR1().read().MASTER());
    }

    #[test]
    fn sckdiv_rounds_up_to_stay_within_frequency() {
        // 100 MHz / 1 MHz => divider 100 => SCKDIV 98.
        assert_eq!(sckdiv(100_000_000, 1_000_000), Ok(98));
    }

    #[test]
    fn sckdiv_floors_fast_and_rejects_slow() {
        // Faster than f_clk / 2 runs at f_clk / 2, still within the request.
        assert_eq!(sckdiv(1_000_000, 100_000_000), Ok(0));
        // The slowest divider, f_clk / 257, and just below it.
        assert_eq!(sckdiv(257_000_000, 1_000_000), Ok(255));
        assert_eq!(
            sckdiv(257_000_001, 1_000_000),
            Err(ConfigError::FrequencyOutOfRange)
        );
        // Used to clamp to 255 and run far faster than asked.
        assert_eq!(sckdiv(u32::MAX, 1), Err(ConfigError::FrequencyOutOfRange));
        assert_eq!(sckdiv(24_000_000, 0), Err(ConfigError::FrequencyOutOfRange));
    }
}
