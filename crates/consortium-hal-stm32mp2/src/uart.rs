//! UART driver backed by an STM32MP2 USART or LPUART instance.
//!
//! Use [`Uart::new_blocking`] for polling I/O, or bind the instance's interrupt
//! to [`InterruptHandler`] and pass the binding to [`Uart::new`] for async I/O.
//! [`BufferedUart`] uses [`BufferedInterruptHandler`] to drain RX into a ring.
//! If an instance needs both async variants, bind both handlers to its line.
//!
//! Async reads and writes move bytes only in the poll that completes them.
//! An interrupt left armed by a cancelled operation is masked by the handler
//! the first time it fires.

use core::cell::Cell;
use core::future::poll_fn;
use core::marker::PhantomData;
#[cfg(target_has_atomic = "ptr")]
use core::sync::atomic::AtomicBool;
use core::sync::atomic::Ordering;
use core::task::Poll;

use critical_section::Mutex;
use embassy_embedded_hal::SetConfig;
use embassy_hal_internal::Peri;
use embassy_hal_internal::atomic_ring_buffer::RingBuffer;
use embassy_sync::waitqueue::AtomicWaker;
use pac::peripherals::usart::USART;
#[cfg(not(target_has_atomic = "ptr"))]
use portable_atomic::AtomicBool;

use crate::hal::line::Line;
use crate::hal::mode::{Async, Blocking, Mode};
use crate::interrupt::typelevel::{Binding, Handler, InterruptSignal};
use crate::pac;

/// UART line error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[non_exhaustive]
pub enum Error {
    /// Received data was lost because the receive register was full.
    Overrun,
    /// A stop bit was sampled low.
    Framing,
    /// The received parity bit did not match.
    Parity,
    /// Noise was detected on a received character.
    Noise,
}

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Error::Overrun => f.write_str("receive overrun"),
            Error::Framing => f.write_str("framing error"),
            Error::Parity => f.write_str("parity error"),
            Error::Noise => f.write_str("noise error"),
        }
    }
}

impl core::error::Error for Error {}

impl embedded_io::Error for Error {
    fn kind(&self) -> embedded_io::ErrorKind {
        embedded_io::ErrorKind::Other
    }
}

impl embedded_hal_nb::serial::Error for Error {
    fn kind(&self) -> embedded_hal_nb::serial::ErrorKind {
        match self {
            Error::Overrun => embedded_hal_nb::serial::ErrorKind::Overrun,
            Error::Framing => embedded_hal_nb::serial::ErrorKind::FrameFormat,
            Error::Parity => embedded_hal_nb::serial::ErrorKind::Parity,
            Error::Noise => embedded_hal_nb::serial::ErrorKind::Noise,
        }
    }
}

pub use consortium_hal::bus::uart::DeviceHwConfig;

/// Platform-owned hardware configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct HwConfig {
    pub swap_rx_tx: bool,
    pub device: Option<DeviceHwConfig>,
}

/// UART configuration. The frame format is fixed at 8N1.
#[derive(Debug, Clone, Copy)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Config {
    /// Baud rate in bits per second.
    pub baudrate: u32,
}

impl Default for Config {
    fn default() -> Self {
        Self { baudrate: 115_200 }
    }
}

/// Invalid UART configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[non_exhaustive]
pub enum ConfigError {
    /// The claim was refused: the RIF CID filter grants the instance to another
    /// compartment, or an installed claim backend refused its clock gate.
    NotGranted(crate::claim::ClaimError),
    /// The baud rate exceeds the attached device's maximum.
    DeviceBaudExceeded,
    /// The baud rate is outside the range of the supplied clock.
    BaudrateOutOfRange,
    /// The buffered receiver requires at least one byte of storage.
    EmptyRxBuffer,
}

impl core::fmt::Display for ConfigError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Self::NotGranted(error) => return write!(f, "claim refused: {error}"),
            Self::BaudrateOutOfRange => "UART baud rate out of range",
            Self::EmptyRxBuffer => "UART receive buffer is empty",
            Self::DeviceBaudExceeded => "UART baud exceeds the device maximum",
        })
    }
}

impl core::error::Error for ConfigError {}

#[derive(Clone, Copy)]
struct Active {
    halves: u8,
    line: Option<Line>,
    buffered: bool,
}

/// Per-instance interrupt state shared between a UART driver and its IRQ
/// handler.
///
/// One `static` per instance is created by `impl_uart` and reached through
/// the instance type, so callers never supply or name it. The receive ring is
/// initialized only in buffered mode.
pub struct State {
    // Serializes lifetime changes with both handlers, including shared vectors.
    active: Mutex<Cell<Option<Active>>>,
    rx_waker: AtomicWaker,
    tx_waker: AtomicWaker,
    /// Receive ring, filled by [`BufferedInterruptHandler`] and drained by
    /// [`BufferedUartRx`]. Left uninitialized for the plain [`Uart`].
    rx_ring: RingBuffer,
    /// Latched when the ring overflowed or a line error was seen. Corrupt
    /// bytes are caught by the transport's frame CRC, so reads never fail on
    /// this; integrators can poll [`BufferedUartRx::take_overrun`].
    overrun: AtomicBool,
}

impl State {
    /// Create an empty state suitable for a `static`.
    pub(crate) const fn new() -> Self {
        Self {
            active: Mutex::new(Cell::new(None)),
            rx_waker: AtomicWaker::new(),
            tx_waker: AtomicWaker::new(),
            rx_ring: RingBuffer::new(),
            overrun: AtomicBool::new(false),
        }
    }

    fn prepare(&self, r: USART, baud: Baud, buffered: bool, swap_rx_tx: bool) {
        critical_section::with(|cs| {
            // Reinitialization also recovers a previous driver whose halves
            // were forgotten. No safe code can still use those handles.
            self.stop(r, cs);
            reset(r, swap_rx_tx);
            program(r, baud, false);
            self.active.borrow(cs).set(Some(Active {
                halves: 2,
                line: None,
                buffered,
            }));
        });
    }

    /// # Safety
    /// The line must be bound to the handler for the active driver.
    unsafe fn enable_interrupt(&self, line: Line) {
        critical_section::with(|cs| {
            // SAFETY: the caller proved the binding. Keep the handler gated
            // until the line is configured and recorded.
            unsafe { crate::interrupt::enable_line(line) };
            let active = self.active.borrow(cs);
            let mut current = consortium_core::log::unwrap!(active.get());
            current.line = Some(line);
            active.set(Some(current));
        });
    }

    fn release_half(&self, r: USART) {
        critical_section::with(|cs| {
            let active = self.active.borrow(cs);
            if let Some(mut current) = active.get() {
                current.halves -= 1;
                if current.halves == 0 {
                    self.stop(r, cs);
                } else {
                    active.set(Some(current));
                }
            }
        });
    }

    fn stop(&self, r: USART, cs: critical_section::CriticalSection<'_>) {
        let Some(active) = self.active.borrow(cs).take() else {
            return;
        };
        disable(r);
        if let Some(line) = active.line {
            crate::interrupt::disable_line(line);
        }
        if active.buffered {
            // SAFETY: the source is disabled and both handlers are excluded by
            // the critical section. No foreground reader can still run.
            unsafe { self.rx_ring.deinit() };
            self.overrun.store(false, Ordering::Relaxed);
        }
        self.rx_waker.register(core::task::Waker::noop());
        self.tx_waker.register(core::task::Waker::noop());
    }

    fn handle_interrupt(&self, r: USART, buffered: bool) {
        critical_section::with(|cs| {
            // A shared vector can call us before construction or after drop.
            // In particular, an inactive instance may have no peripheral clock.
            if self
                .active
                .borrow(cs)
                .get()
                .is_some_and(|active| active.line.is_some() && active.buffered == buffered)
            {
                if buffered {
                    self.on_buffered_interrupt(r);
                } else {
                    self.on_interrupt(r);
                }
            }
        });
    }

    /// Read and clear the latched overrun/line-error flag.
    fn take_overrun(&self) -> bool {
        self.overrun.swap(false, Ordering::Relaxed)
    }

    /// Handle the interrupt of the instance at `r` in buffered mode.
    ///
    /// Drains the receive FIFO into the ring and wakes the read future when
    /// bytes arrived; then services the transmit half exactly as
    /// `State::on_interrupt` does.
    fn on_buffered_interrupt(&self, r: USART) {
        let flags = r.ISR().read();
        let ctrl = r.CR1().read();
        // RX-ready and overrun can assert this source. Other receive errors
        // are latched only when servicing that source.
        let rx_pending = ctrl.RXFNEIE() && (flags.RXFNE() || flags.ORE());
        if rx_pending && (flags.PE() || flags.FE() || flags.NE() || flags.ORE()) {
            r.ICR().write(|w| {
                w.set_PECF(flags.PE());
                w.set_FECF(flags.FE());
                w.set_NECF(flags.NE());
                w.set_ORECF(flags.ORE());
            });
            self.overrun.store(true, Ordering::Relaxed);
        }
        if rx_pending && flags.RXFNE() {
            // SAFETY: the handler runs only with a live buffered driver and
            // is the sole writer. The receive half owns the sole reader.
            let mut writer = unsafe { self.rx_ring.writer() };
            let mut pushed = false;
            while r.ISR().read().RXFNE() {
                let byte = r.RDR().read().RDR() as u8;
                if writer.push_one(byte) {
                    pushed = true;
                } else {
                    // Reading the data register advanced the FIFO.
                    self.overrun.store(true, Ordering::Relaxed);
                    break;
                }
            }
            if pushed {
                self.rx_waker.wake();
            }
        }
        service_tx(r, &self.tx_waker);
    }

    /// Mask asserted, enabled interrupts and wake their pending futures.
    fn on_interrupt(&self, r: USART) {
        let flags = r.ISR().read();
        let ctrl = r.CR1().read();
        if ctrl.RXFNEIE() && (flags.RXFNE() || flags.ORE()) {
            r.CR1().modify(|w| w.set_RXFNEIE(false));
            self.rx_waker.wake();
        }
        service_tx(r, &self.tx_waker);
    }
}

/// Crate-internal half of [`Instance`]: visible to the generated bindings that
/// implement it, sealed against downstream crates.
pub(crate) trait SealedInstance {
    /// This instance's register block, at its database-resolved base.
    fn regs() -> USART;
    /// This instance's dedicated interrupt state.
    fn state() -> &'static State;
    /// Whether this instance is an LPUART (`BRR = 256 · f / baud`) rather than
    /// a USART/UART (`BRR = f / baud`).
    const LPUART: bool;
}

::consortium_hal::lines! {
    /// Interrupt lines of a USART/UART instance.
    pub struct Lines {
        /// This instance's interrupt line.
        irq,
    }
}

/// An instance the [`Uart`] and [`BufferedUart`] drivers can drive.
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
macro_rules! impl_uart {
    ($instance:ident, $base:expr, $lines:tt) => {
        ::consortium_hal::impl_signals!(crate, uart, $instance, $lines);

        impl crate::uart::SealedInstance for crate::peripherals::$instance {
            const LPUART: bool = crate::uart::is_lpuart(stringify!($instance));

            #[inline]
            fn regs() -> crate::pac::peripherals::usart::USART {
                // SAFETY: `$base` is this instance's base as extracted from the
                // chip database, and the singleton this impl is keyed to can be
                // held by only one driver at a time.
                unsafe { crate::pac::peripherals::usart::USART::from_ptr($base as *mut ()) }
            }

            #[inline]
            fn state() -> &'static crate::uart::State {
                static STATE: crate::uart::State = crate::uart::State::new();
                &STATE
            }
        }

        impl ::consortium_hal::Instance for crate::peripherals::$instance {
            type Hw = crate::uart::HwConfig;
        }

        impl crate::uart::Instance for crate::peripherals::$instance {
            const LINES: crate::uart::Lines =
                ::consortium_hal::lines_value!(crate::uart::Lines $lines);
        }
    };
}
pub(crate) use impl_uart;

crate::dma::dma_trait!(
    /// A DMA channel that can serve `T`'s U(S)ART transmit request.
    TxDma
);
crate::dma::dma_trait!(
    /// A DMA channel that can serve `T`'s U(S)ART receive request.
    RxDma
);

/// Plain UART interrupt handler for [`bind_interrupts!`](crate::bind_interrupts).
pub struct InterruptHandler<T: Instance>(PhantomData<T>);

impl<T: Instance + InterruptSignal<signal::irq>> Handler<T::Interrupt> for InterruptHandler<T> {
    unsafe fn on_interrupt() {
        T::state().handle_interrupt(T::regs(), false);
    }
}

/// Buffered UART interrupt handler for [`bind_interrupts!`](crate::bind_interrupts).
pub struct BufferedInterruptHandler<T: Instance>(PhantomData<T>);

impl<T: Instance + InterruptSignal<signal::irq>> Handler<T::Interrupt>
    for BufferedInterruptHandler<T>
{
    unsafe fn on_interrupt() {
        T::state().handle_interrupt(T::regs(), true);
    }
}

/// Mask the asserted, enabled TX sources and wake the transmitter.
/// Called by either handler inside its critical section.
fn service_tx(r: USART, tx_waker: &AtomicWaker) {
    let isr = r.ISR().read();
    let cr1 = r.CR1().read();
    if cr1.TXFNFIE() && isr.TXFNF() {
        r.CR1().modify(|w| w.set_TXFNFIE(false));
        tx_waker.wake();
    }
    if cr1.TCIE() && isr.TC() {
        r.CR1().modify(|w| w.set_TCIE(false));
        tx_waker.wake();
    }
}

fn check_and_clear_errors(r: USART) -> Result<(), Error> {
    let isr = r.ISR().read();
    if isr.PE() {
        r.ICR().write(|w| w.set_PECF(true));
        return Err(Error::Parity);
    }
    if isr.FE() {
        r.ICR().write(|w| w.set_FECF(true));
        return Err(Error::Framing);
    }
    if isr.NE() {
        r.ICR().write(|w| w.set_NECF(true));
        return Err(Error::Noise);
    }
    if isr.ORE() {
        r.ICR().write(|w| w.set_ORECF(true));
        return Err(Error::Overrun);
    }
    Ok(())
}

// Each half keeps the erased singleton borrow alive until after its drop.
struct Half<'d, M: Mode> {
    regs: USART,
    state: &'static State,
    /// This half's reference to the RCC gate, released after [`Drop`] has
    /// handed the half back, so the last one closes it after the UART stops.
    _claim: crate::claim::Claim,
    _borrow: PhantomData<(&'d mut (), M)>,
}

impl<M: Mode> Drop for Half<'_, M> {
    fn drop(&mut self) {
        self.state.release_half(self.regs);
    }
}

/// Receive half of a [`Uart`].
pub struct UartRx<'d, M: Mode> {
    half: Half<'d, M>,
}

/// Transmit half of a [`Uart`].
pub struct UartTx<'d, M: Mode> {
    half: Half<'d, M>,
}

/// Full-duplex UART over one USART instance.
pub struct Uart<'d, M: Mode> {
    rx: UartRx<'d, M>,
    tx: UartTx<'d, M>,
    clock_hz: u32,
    max_baud: Option<u32>,
    lpuart: bool,
}

impl<'d> Uart<'d, Blocking> {
    /// Initialize the UART for polling I/O, claiming its RCC gate. The platform
    /// must leave the instance pinned out. Invalid rates leave it untouched.
    pub fn new_blocking<T: Instance + 'd>(
        peri: impl crate::IntoAssigned<Assigned = crate::Assigned<'d, T>>,
        config: Config,
    ) -> Result<Self, ConfigError> {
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
    pub unsafe fn new_blocking_raw<T: Instance>(
        peri: Peri<'d, T>,
        hw: HwConfig,
        clock_hz: u32,
        config: Config,
    ) -> Result<Self, ConfigError> {
        Self::new_inner(peri, hw, clock_hz, config)
    }
}

impl<'d> Uart<'d, Async> {
    /// Initialize the UART for interrupt-driven I/O. The binding must route
    /// the instance's interrupt to [`InterruptHandler<T>`].
    ///
    /// ```compile_fail,E0277
    /// use consortium_hal_stm32mp2::Peri;
    /// use consortium_hal_stm32mp2::peripherals::USART2;
    /// use consortium_hal_stm32mp2::uart::{Config, Uart};
    ///
    /// fn new(peri: Peri<'_, USART2>) {
    ///     let hw = consortium_hal_stm32mp2::uart::HwConfig { swap_rx_tx: false, device: None };
    ///     // SAFETY: The fixture uses a 24 MHz clock and the settings below.
    ///     let _ = unsafe { Uart::new_raw(peri, (), hw, 24_000_000, Config::default()) };
    /// }
    /// ```
    ///
    /// ```compile_fail,E0277
    /// use consortium_hal_stm32mp2::peripherals::{USART2, USART3};
    /// use consortium_hal_stm32mp2::uart::{Config, InterruptHandler, Uart};
    /// use consortium_hal_stm32mp2::{Peri, bind_interrupts};
    ///
    /// bind_interrupts!(struct Irqs {
    ///     USART3 => InterruptHandler<USART3>;
    /// });
    ///
    /// fn new(peri: Peri<'_, USART2>) {
    ///     let hw = consortium_hal_stm32mp2::uart::HwConfig { swap_rx_tx: false, device: None };
    ///     // SAFETY: The fixture uses a 24 MHz clock and the settings below.
    ///     let _ = unsafe { Uart::new_raw(peri, Irqs, hw, 24_000_000, Config::default()) };
    /// }
    /// ```
    pub fn new<T: Instance + InterruptSignal<signal::irq> + 'd>(
        peri: impl crate::IntoAssigned<Assigned = crate::Assigned<'d, T>>,
        irqs: impl Binding<T::Interrupt, InterruptHandler<T>>,
        config: Config,
    ) -> Result<Self, ConfigError> {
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
    pub unsafe fn new_raw<T: Instance + InterruptSignal<signal::irq>>(
        peri: Peri<'d, T>,
        _irqs: impl Binding<T::Interrupt, InterruptHandler<T>>,
        hw: HwConfig,
        clock_hz: u32,
        config: Config,
    ) -> Result<Self, ConfigError> {
        let uart = Self::new_inner(peri, hw, clock_hz, config)?;
        // SAFETY: the binding proves the vector calls the plain handler.
        unsafe { T::state().enable_interrupt(T::LINE) };
        Ok(uart)
    }
}

impl<'d, M: Mode> Uart<'d, M> {
    fn new_inner<T: Instance>(
        _peri: Peri<'d, T>,
        hw: HwConfig,
        clock_hz: u32,
        config: Config,
    ) -> Result<Self, ConfigError> {
        let (baudrate, max_baud) = hw.device.map_or((config.baudrate, None), |device| {
            (device.baud, device.max_baud)
        });
        check_device_baud(baudrate, max_baud)?;
        let baud = baud_divisor(clock_hz, baudrate, T::LPUART)?;

        let claim = crate::claim::enable::<T>().map_err(ConfigError::NotGranted)?;
        let regs = T::regs();
        let state = T::state();
        state.prepare(regs, baud, false, hw.swap_rx_tx);
        Ok(Self {
            rx: UartRx {
                half: Half {
                    regs,
                    state,
                    _claim: claim.duplicate(),
                    _borrow: PhantomData,
                },
            },
            tx: UartTx {
                half: Half {
                    regs,
                    state,
                    _claim: claim,
                    _borrow: PhantomData,
                },
            },
            clock_hz,
            max_baud,
            lpuart: T::LPUART,
        })
    }

    /// Split into independently owned transmit and receive halves. The last
    /// half dropped shuts down the peripheral.
    pub fn split(self) -> (UartTx<'d, M>, UartRx<'d, M>) {
        (self.tx, self.rx)
    }
}

impl<M: Mode> SetConfig for Uart<'_, M> {
    type Config = Config;
    type ConfigError = ConfigError;

    /// Change baud between transfers. Flush TX before calling this method.
    fn set_config(&mut self, config: &Config) -> Result<(), ConfigError> {
        check_device_baud(config.baudrate, self.max_baud)?;
        let baud = baud_divisor(self.clock_hz, config.baudrate, self.lpuart)?;
        critical_section::with(|_| program(self.rx.half.regs, baud, false));
        Ok(())
    }
}

/// Kernel-clock dividers selectable through `PRESC.PRESCALER`, indexed by the
/// field value.
const PRESC_DIVS: [u32; 12] = [1, 2, 4, 6, 8, 10, 12, 16, 32, 64, 128, 256];

type Baud = (u8, u32);

/// `(PRESC.PRESCALER, BRR)` for `baudrate` from kernel clock `clock_hz`.
///
/// A USART oversamples by 16, so `BRR = f / baud` and must lie in
/// `16..=0xffff`. An LPUART has no oversampling and computes
/// `BRR = 256 · f / baud`, which must lie in `0x300..=0xf_ffff` (a 20-bit
/// field). The smallest prescaler that brings `BRR` into range is chosen.
fn check_device_baud(baudrate: u32, max_baud: Option<u32>) -> Result<(), ConfigError> {
    if max_baud.is_some_and(|max| baudrate > max) {
        return Err(ConfigError::DeviceBaudExceeded);
    }
    Ok(())
}

const fn baud_divisor(clock_hz: u32, baudrate: u32, lpuart: bool) -> Result<Baud, ConfigError> {
    if baudrate == 0 {
        return Err(ConfigError::BaudrateOutOfRange);
    }
    let (mul, brr_min, brr_max) = if lpuart {
        (256u64, 0x300u64, 0xf_ffffu64)
    } else {
        (1u64, 0x10u64, 0xffffu64)
    };
    let scaled_clock = clock_hz as u64 * mul;
    let mut i = 0;
    while i < PRESC_DIVS.len() {
        let divisor = PRESC_DIVS[i] as u64 * baudrate as u64;
        // Prescaling only lowers BRR.
        if scaled_clock < brr_min * divisor {
            break;
        }
        if scaled_clock <= brr_max * divisor {
            let brr = (scaled_clock + divisor / 2) / divisor;
            return Ok((i as u8, brr as u32));
        }
        i += 1;
    }
    Err(ConfigError::BaudrateOutOfRange)
}

fn disable(r: USART) {
    r.CR1().write(|_| {});
}

fn reset(r: USART, swap_rx_tx: bool) {
    disable(r);
    r.CR2().write(|w| w.set_SWAP(swap_rx_tx));
    r.CR3().write(|_| {});
}

fn program(r: USART, (presc, brr): Baud, buffered_rx: bool) {
    disable(r);
    r.PRESC().write(|w| w.set_PRESCALER(presc));
    // The generated BRR field covers only the USART's 16 bits.
    r.BRR().write_value(pac::peripherals::usart::USART_BRR(brr));
    r.ICR().write(|w| {
        w.set_PECF(true);
        w.set_FECF(true);
        w.set_NECF(true);
        w.set_ORECF(true);
        w.set_TCCF(true);
    });
    r.CR1().write(|w| {
        w.set_FIFOEN(true);
        w.set_TE(true);
        w.set_RE(true);
        w.set_RXFNEIE(buffered_rx);
        w.set_UE(true);
    });
}

/// Whether the peripheral singleton `name` is an LPUART, whose baud-rate
/// generator differs from a USART's.
pub(crate) const fn is_lpuart(name: &str) -> bool {
    let (name, prefix) = (name.as_bytes(), b"LPUART");
    if name.len() < prefix.len() {
        return false;
    }
    let mut i = 0;
    while i < prefix.len() {
        if name[i] != prefix[i] {
            return false;
        }
        i += 1;
    }
    true
}

impl<M: Mode> UartRx<'_, M> {
    fn try_read(&self, buf: &mut [u8]) -> Option<Result<usize, Error>> {
        let regs = self.half.regs;
        if let Err(e) = check_and_clear_errors(regs) {
            return Some(Err(e));
        }
        if !regs.ISR().read().RXFNE() {
            return None;
        }
        let mut n = 0;
        while n < buf.len() && regs.ISR().read().RXFNE() {
            buf[n] = regs.RDR().read().RDR() as u8;
            n += 1;
        }
        Some(Ok(n))
    }
}

impl UartRx<'_, Async> {
    /// Read into `buf`, waiting until at least one byte is available.
    pub async fn read(&mut self, buf: &mut [u8]) -> Result<usize, Error> {
        if buf.is_empty() {
            return Ok(0);
        }
        let regs = self.half.regs;
        poll_fn(|cx| {
            if let Some(res) = self.try_read(buf) {
                return Poll::Ready(res);
            }
            self.half.state.rx_waker.register(cx.waker());
            critical_section::with(|_| regs.CR1().modify(|w| w.set_RXFNEIE(true)));
            if let Some(res) = self.try_read(buf) {
                critical_section::with(|_| regs.CR1().modify(|w| w.set_RXFNEIE(false)));
                return Poll::Ready(res);
            }
            Poll::Pending
        })
        .await
    }
}

impl<M: Mode> UartTx<'_, M> {
    fn try_write(&self, buf: &[u8]) -> Option<usize> {
        let regs = self.half.regs;
        if !regs.ISR().read().TXFNF() {
            return None;
        }
        let mut n = 0;
        while n < buf.len() && regs.ISR().read().TXFNF() {
            regs.TDR().write(|w| w.set_TDR(buf[n] as u16));
            n += 1;
        }
        Some(n)
    }
}

impl UartTx<'_, Async> {
    /// Write from `buf`, waiting until at least one byte is accepted.
    pub async fn write(&mut self, buf: &[u8]) -> Result<usize, Error> {
        if buf.is_empty() {
            return Ok(0);
        }
        let regs = self.half.regs;
        poll_fn(|cx| {
            if let Some(n) = self.try_write(buf) {
                return Poll::Ready(Ok(n));
            }
            self.half.state.tx_waker.register(cx.waker());
            critical_section::with(|_| regs.CR1().modify(|w| w.set_TXFNFIE(true)));
            if let Some(n) = self.try_write(buf) {
                critical_section::with(|_| regs.CR1().modify(|w| w.set_TXFNFIE(false)));
                return Poll::Ready(Ok(n));
            }
            Poll::Pending
        })
        .await
    }

    /// Wait until all queued data has left the shift register.
    pub async fn flush(&mut self) -> Result<(), Error> {
        let regs = self.half.regs;
        poll_fn(|cx| {
            if regs.ISR().read().TC() {
                return Poll::Ready(Ok(()));
            }
            self.half.state.tx_waker.register(cx.waker());
            critical_section::with(|_| regs.CR1().modify(|w| w.set_TCIE(true)));
            if regs.ISR().read().TC() {
                critical_section::with(|_| regs.CR1().modify(|w| w.set_TCIE(false)));
                return Poll::Ready(Ok(()));
            }
            Poll::Pending
        })
        .await
    }
}

impl<M: Mode> embedded_io::ErrorType for Uart<'_, M> {
    type Error = Error;
}
impl<M: Mode> embedded_io::ErrorType for UartRx<'_, M> {
    type Error = Error;
}
impl<M: Mode> embedded_io::ErrorType for UartTx<'_, M> {
    type Error = Error;
}

impl<M: Mode> embedded_io::Read for UartRx<'_, M> {
    fn read(&mut self, buf: &mut [u8]) -> Result<usize, Error> {
        if buf.is_empty() {
            return Ok(0);
        }
        loop {
            if let Some(res) = self.try_read(buf) {
                return res;
            }
        }
    }
}

impl<M: Mode> embedded_io::ReadReady for UartRx<'_, M> {
    fn read_ready(&mut self) -> Result<bool, Error> {
        check_and_clear_errors(self.half.regs)?;
        Ok(self.half.regs.ISR().read().RXFNE())
    }
}

impl<M: Mode> embedded_io::Write for UartTx<'_, M> {
    fn write(&mut self, buf: &[u8]) -> Result<usize, Error> {
        if buf.is_empty() {
            return Ok(0);
        }
        loop {
            if let Some(n) = self.try_write(buf) {
                return Ok(n);
            }
        }
    }

    fn flush(&mut self) -> Result<(), Error> {
        while !self.half.regs.ISR().read().TC() {}
        Ok(())
    }
}

impl<M: Mode> embedded_io::WriteReady for UartTx<'_, M> {
    fn write_ready(&mut self) -> Result<bool, Error> {
        Ok(self.half.regs.ISR().read().TXFNF())
    }
}

impl<M: Mode> embedded_io::Read for Uart<'_, M> {
    fn read(&mut self, buf: &mut [u8]) -> Result<usize, Error> {
        embedded_io::Read::read(&mut self.rx, buf)
    }
}

impl<M: Mode> embedded_io::ReadReady for Uart<'_, M> {
    fn read_ready(&mut self) -> Result<bool, Error> {
        embedded_io::ReadReady::read_ready(&mut self.rx)
    }
}

impl<M: Mode> embedded_io::Write for Uart<'_, M> {
    fn write(&mut self, buf: &[u8]) -> Result<usize, Error> {
        embedded_io::Write::write(&mut self.tx, buf)
    }

    fn flush(&mut self) -> Result<(), Error> {
        embedded_io::Write::flush(&mut self.tx)
    }
}

impl<M: Mode> embedded_io::WriteReady for Uart<'_, M> {
    fn write_ready(&mut self) -> Result<bool, Error> {
        embedded_io::WriteReady::write_ready(&mut self.tx)
    }
}

impl embedded_io_async::Read for UartRx<'_, Async> {
    async fn read(&mut self, buf: &mut [u8]) -> Result<usize, Error> {
        UartRx::read(self, buf).await
    }
}

impl embedded_io_async::Write for UartTx<'_, Async> {
    async fn write(&mut self, buf: &[u8]) -> Result<usize, Error> {
        UartTx::write(self, buf).await
    }

    async fn flush(&mut self) -> Result<(), Error> {
        UartTx::flush(self).await
    }
}

impl embedded_io_async::Read for Uart<'_, Async> {
    async fn read(&mut self, buf: &mut [u8]) -> Result<usize, Error> {
        UartRx::read(&mut self.rx, buf).await
    }
}

impl embedded_io_async::Write for Uart<'_, Async> {
    async fn write(&mut self, buf: &[u8]) -> Result<usize, Error> {
        UartTx::write(&mut self.tx, buf).await
    }

    async fn flush(&mut self) -> Result<(), Error> {
        UartTx::flush(&mut self.tx).await
    }
}

impl<M: Mode> embedded_hal_nb::serial::ErrorType for Uart<'_, M> {
    type Error = Error;
}
impl<M: Mode> embedded_hal_nb::serial::ErrorType for UartRx<'_, M> {
    type Error = Error;
}
impl<M: Mode> embedded_hal_nb::serial::ErrorType for UartTx<'_, M> {
    type Error = Error;
}

impl<M: Mode> embedded_hal_nb::serial::Read<u8> for UartRx<'_, M> {
    fn read(&mut self) -> embedded_hal_nb::nb::Result<u8, Error> {
        check_and_clear_errors(self.half.regs)?;
        if self.half.regs.ISR().read().RXFNE() {
            Ok(self.half.regs.RDR().read().RDR() as u8)
        } else {
            Err(embedded_hal_nb::nb::Error::WouldBlock)
        }
    }
}

impl<M: Mode> embedded_hal_nb::serial::Write<u8> for UartTx<'_, M> {
    fn write(&mut self, word: u8) -> embedded_hal_nb::nb::Result<(), Error> {
        if self.half.regs.ISR().read().TXFNF() {
            self.half.regs.TDR().write(|w| w.set_TDR(word as u16));
            Ok(())
        } else {
            Err(embedded_hal_nb::nb::Error::WouldBlock)
        }
    }

    fn flush(&mut self) -> embedded_hal_nb::nb::Result<(), Error> {
        if self.half.regs.ISR().read().TC() {
            Ok(())
        } else {
            Err(embedded_hal_nb::nb::Error::WouldBlock)
        }
    }
}

impl<M: Mode> embedded_hal_nb::serial::Read<u8> for Uart<'_, M> {
    fn read(&mut self) -> embedded_hal_nb::nb::Result<u8, Error> {
        embedded_hal_nb::serial::Read::read(&mut self.rx)
    }
}

impl<M: Mode> embedded_hal_nb::serial::Write<u8> for Uart<'_, M> {
    fn write(&mut self, word: u8) -> embedded_hal_nb::nb::Result<(), Error> {
        embedded_hal_nb::serial::Write::write(&mut self.tx, word)
    }

    fn flush(&mut self) -> embedded_hal_nb::nb::Result<(), Error> {
        embedded_hal_nb::serial::Write::flush(&mut self.tx)
    }
}

/// Receive half of a [`BufferedUart`].
pub struct BufferedUartRx<'d> {
    half: Half<'d, Async>,
}

/// Full-duplex UART with an interrupt-buffered receiver and direct TX.
pub struct BufferedUart<'d> {
    rx: BufferedUartRx<'d>,
    tx: UartTx<'d, Async>,
    clock_hz: u32,
    max_baud: Option<u32>,
    lpuart: bool,
}

// Kept outside the callback so even forgotten halves cannot leave the IRQ
// holding a pointer into a borrowed buffer.
struct ScopedBuffer {
    regs: USART,
    state: &'static State,
}

impl Drop for ScopedBuffer {
    fn drop(&mut self) {
        critical_section::with(|cs| self.state.stop(self.regs, cs));
    }
}

impl<'d> BufferedUart<'d> {
    /// Initialize buffered UART with static receive storage. The binding must
    /// route the line to [`BufferedInterruptHandler<T>`].
    pub fn new<T: Instance + InterruptSignal<signal::irq> + 'd>(
        peri: impl crate::IntoAssigned<Assigned = crate::Assigned<'d, T>>,
        irqs: impl Binding<T::Interrupt, BufferedInterruptHandler<T>>,
        config: Config,
        rx_buf: &'static mut [u8],
    ) -> Result<Self, ConfigError> {
        crate::claim::check::<T>().map_err(ConfigError::NotGranted)?;
        let peri = peri.into_assigned();
        let (peri, hw) = peri.into_parts();
        // SAFETY: Assigned proves this singleton's platform configuration.
        unsafe { Self::new_raw(peri, irqs, hw, T::frequency(), config, rx_buf) }
    }

    /// Initialize with a raw singleton and explicit hardware settings.
    ///
    /// # Safety
    ///
    /// The platform must grant access and apply the pins and clocks described by
    /// this instance's configuration.
    pub unsafe fn new_raw<T: Instance + InterruptSignal<signal::irq>>(
        peri: Peri<'d, T>,
        _irqs: impl Binding<T::Interrupt, BufferedInterruptHandler<T>>,
        hw: HwConfig,
        clock_hz: u32,
        config: Config,
        rx_buf: &'static mut [u8],
    ) -> Result<Self, ConfigError> {
        // SAFETY: static storage remains valid even if both halves are forgotten.
        let uart = unsafe { Self::new_inner(peri, hw, clock_hz, config, rx_buf) }?;
        // SAFETY: the binding proves the vector calls the buffered handler.
        unsafe { uart.enable_rx(T::LINE) };
        Ok(uart)
    }

    /// Use a borrowed receive buffer for the duration of a synchronous callback.
    ///
    /// The callback may split the driver and drive its futures before returning.
    /// On exit the interrupt loses access to the buffer, even if a half was
    /// forgotten. The callback's return value cannot borrow the driver.
    pub fn with_buffer<T: Instance + InterruptSignal<signal::irq> + 'd, R>(
        peri: impl crate::IntoAssigned<Assigned = crate::Assigned<'d, T>>,
        irqs: impl Binding<T::Interrupt, BufferedInterruptHandler<T>>,
        config: Config,
        rx_buf: &'d mut [u8],
        use_uart: impl for<'scope> FnOnce(BufferedUart<'scope>) -> R,
    ) -> Result<R, ConfigError> {
        crate::claim::check::<T>().map_err(ConfigError::NotGranted)?;
        let peri = peri.into_assigned();
        let (peri, hw) = peri.into_parts();
        // SAFETY: Assigned proves this singleton's platform configuration.
        unsafe {
            Self::with_buffer_raw::<T, R>(peri, irqs, hw, T::frequency(), config, rx_buf, use_uart)
        }
    }

    /// Initialize with a raw singleton and explicit hardware settings.
    ///
    /// # Safety
    ///
    /// The platform must grant access and apply the pins and clocks described by
    /// this instance's configuration.
    pub unsafe fn with_buffer_raw<T: Instance + InterruptSignal<signal::irq>, R>(
        peri: Peri<'d, T>,
        _irqs: impl Binding<T::Interrupt, BufferedInterruptHandler<T>>,
        hw: HwConfig,
        clock_hz: u32,
        config: Config,
        rx_buf: &'d mut [u8],
        use_uart: impl for<'scope> FnOnce(BufferedUart<'scope>) -> R,
    ) -> Result<R, ConfigError> {
        // SAFETY: the guard removes the IRQ's access before this borrow ends.
        // It is installed before the line or peripheral source is enabled.
        let uart = unsafe { Self::new_inner(peri, hw, clock_hz, config, rx_buf) }?;
        let _guard = ScopedBuffer {
            regs: T::regs(),
            state: T::state(),
        };
        // SAFETY: the binding proves the vector calls the buffered handler.
        unsafe { uart.enable_rx(T::LINE) };
        Ok(use_uart(uart))
    }

    /// The caller keeps the buffer valid until shutdown, even if a half is forgotten.
    unsafe fn new_inner<T: Instance>(
        _peri: Peri<'d, T>,
        hw: HwConfig,
        clock_hz: u32,
        config: Config,
        rx_buf: &mut [u8],
    ) -> Result<Self, ConfigError> {
        let (baudrate, max_baud) = hw.device.map_or((config.baudrate, None), |device| {
            (device.baud, device.max_baud)
        });
        check_device_baud(baudrate, max_baud)?;
        let baud = baud_divisor(clock_hz, baudrate, T::LPUART)?;
        if rx_buf.is_empty() {
            return Err(ConfigError::EmptyRxBuffer);
        }

        let claim = crate::claim::enable::<T>().map_err(ConfigError::NotGranted)?;
        let regs = T::regs();
        let state = T::state();
        state.prepare(regs, baud, true, hw.swap_rx_tx);
        // SAFETY: the caller owns the storage until shutdown. The handler is
        // gated off until enable_rx, and no foreground half exists yet.
        unsafe { state.rx_ring.init(rx_buf.as_mut_ptr(), rx_buf.len()) };
        Ok(Self {
            rx: BufferedUartRx {
                half: Half {
                    regs,
                    state,
                    _claim: claim.duplicate(),
                    _borrow: PhantomData,
                },
            },
            tx: UartTx {
                half: Half {
                    regs,
                    state,
                    _claim: claim,
                    _borrow: PhantomData,
                },
            },
            clock_hz,
            max_baud,
            lpuart: T::LPUART,
        })
    }

    /// The line must be bound to the buffered handler for this instance.
    unsafe fn enable_rx(&self, line: Line) {
        let regs = self.rx.half.regs;
        // SAFETY: the caller proved the binding.
        unsafe { self.rx.half.state.enable_interrupt(line) };
        critical_section::with(|_| regs.CR1().modify(|w| w.set_RXFNEIE(true)));
    }

    /// Split into independently owned transmit and receive halves.
    pub fn split(self) -> (UartTx<'d, Async>, BufferedUartRx<'d>) {
        (self.tx, self.rx)
    }
}

impl SetConfig for BufferedUart<'_> {
    type Config = Config;
    type ConfigError = ConfigError;

    /// Change baud between transfers. Flush TX first. Bytes already in the
    /// software receive ring remain available.
    fn set_config(&mut self, config: &Config) -> Result<(), ConfigError> {
        check_device_baud(config.baudrate, self.max_baud)?;
        let baud = baud_divisor(self.clock_hz, config.baudrate, self.lpuart)?;
        critical_section::with(|_| program(self.rx.half.regs, baud, true));
        Ok(())
    }
}

impl BufferedUartRx<'_> {
    /// Read and clear the latched overrun/line-error flag.
    ///
    /// Set when the receive ring filled or the USART reported a line error.
    /// Corrupt bytes are caught by the transport's frame CRC, so reads never
    /// fail on this; poll it when you want to observe the loss.
    pub fn take_overrun(&self) -> bool {
        self.half.state.take_overrun()
    }

    /// Copy from the ring into `buf`, popping the bytes.
    ///
    /// Returns 0 when the ring is empty.
    fn drain_ring(&self, buf: &mut [u8]) -> usize {
        // SAFETY: the ring has a single reader, held only by this half.
        let mut reader = unsafe { self.half.state.rx_ring.reader() };
        let data = reader.pop_slice();
        let n = data.len().min(buf.len());
        if n > 0 {
            buf[..n].copy_from_slice(&data[..n]);
            reader.pop_done(n);
        }
        n
    }

    /// Read buffered bytes, waiting until at least one is available.
    pub async fn read(&mut self, buf: &mut [u8]) -> Result<usize, Error> {
        if buf.is_empty() {
            return Ok(0);
        }
        poll_fn(|cx| {
            let n = self.drain_ring(buf);
            if n > 0 {
                return Poll::Ready(Ok(n));
            }
            self.half.state.rx_waker.register(cx.waker());
            // Re-check after registering so a byte buffered in the gap is not
            // missed until the next interrupt.
            let n = self.drain_ring(buf);
            if n > 0 {
                Poll::Ready(Ok(n))
            } else {
                Poll::Pending
            }
        })
        .await
    }
}

impl embedded_io::ErrorType for BufferedUart<'_> {
    type Error = Error;
}
impl embedded_io::ErrorType for BufferedUartRx<'_> {
    type Error = Error;
}

impl embedded_io::Read for BufferedUartRx<'_> {
    fn read(&mut self, buf: &mut [u8]) -> Result<usize, Error> {
        if buf.is_empty() {
            return Ok(0);
        }
        loop {
            let n = self.drain_ring(buf);
            if n > 0 {
                return Ok(n);
            }
        }
    }
}

impl embedded_io::ReadReady for BufferedUartRx<'_> {
    fn read_ready(&mut self) -> Result<bool, Error> {
        Ok(!self.half.state.rx_ring.is_empty())
    }
}

impl embedded_io_async::Read for BufferedUartRx<'_> {
    async fn read(&mut self, buf: &mut [u8]) -> Result<usize, Error> {
        BufferedUartRx::read(self, buf).await
    }
}

impl embedded_io::Read for BufferedUart<'_> {
    fn read(&mut self, buf: &mut [u8]) -> Result<usize, Error> {
        embedded_io::Read::read(&mut self.rx, buf)
    }
}

impl embedded_io::ReadReady for BufferedUart<'_> {
    fn read_ready(&mut self) -> Result<bool, Error> {
        embedded_io::ReadReady::read_ready(&mut self.rx)
    }
}

impl embedded_io::Write for BufferedUart<'_> {
    fn write(&mut self, buf: &[u8]) -> Result<usize, Error> {
        embedded_io::Write::write(&mut self.tx, buf)
    }

    fn flush(&mut self) -> Result<(), Error> {
        embedded_io::Write::flush(&mut self.tx)
    }
}

impl embedded_io::WriteReady for BufferedUart<'_> {
    fn write_ready(&mut self) -> Result<bool, Error> {
        embedded_io::WriteReady::write_ready(&mut self.tx)
    }
}

impl embedded_io_async::Read for BufferedUart<'_> {
    async fn read(&mut self, buf: &mut [u8]) -> Result<usize, Error> {
        BufferedUartRx::read(&mut self.rx, buf).await
    }
}

impl embedded_io_async::Write for BufferedUart<'_> {
    async fn write(&mut self, buf: &[u8]) -> Result<usize, Error> {
        UartTx::write(&mut self.tx, buf).await
    }

    async fn flush(&mut self) -> Result<(), Error> {
        UartTx::flush(&mut self.tx).await
    }
}

#[cfg(test)]
mod tests {
    extern crate std;

    use core::marker::PhantomData;

    use std::boxed::Box;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::task::{Wake, Waker};

    use super::{
        Active, Async, ConfigError, Half, Line, ScopedBuffer, State, baud_divisor, is_lpuart,
        program, reset,
    };
    use crate::pac::peripherals::usart::USART;

    #[test]
    fn changing_baud_preserves_platform_pin_swap() {
        let mut words = [0u32; 12];
        // SAFETY: The backing array covers the UART registers used by the test.
        let regs = unsafe { USART::from_ptr(words.as_mut_ptr().cast()) };
        reset(regs, true);
        program(regs, (0, 208), false);
        assert!(regs.CR2().read().SWAP());
        program(regs, (0, 416), false);
        assert!(regs.CR2().read().SWAP());
    }

    #[test]
    fn usart_brr_rounds_to_nearest() {
        assert_eq!(baud_divisor(64_000_000, 115_200, false), Ok((0, 556)));
        assert_eq!(baud_divisor(1_000_000, 9_600, false), Ok((0, 104)));
    }

    #[test]
    fn usart_prescales_slow_baud() {
        // 200 MHz / 1200 = 166_667 overflows BRR; /4 (PRESCALER = 2) fits.
        assert_eq!(baud_divisor(200_000_000, 1_200, false), Ok((2, 41_667)));
    }

    #[test]
    fn lpuart_brr_is_scaled_by_256() {
        // 256 · 64 MHz / 115200 = 142_222, inside the 20-bit field.
        assert_eq!(baud_divisor(64_000_000, 115_200, true), Ok((0, 142_222)));
        // 256 · 64 MHz / 9600 = 1_706_667 overflows; /2 fits.
        assert_eq!(baud_divisor(64_000_000, 9_600, true), Ok((1, 853_333)));
    }

    #[test]
    fn usart_rejects_too_fast_baud() {
        assert_eq!(
            baud_divisor(100_000, 115_200, false),
            Err(ConfigError::BaudrateOutOfRange)
        );
    }

    #[test]
    fn lpuart_rejects_too_fast_baud() {
        // 256 · 1 MHz / 1 Mbaud = 256 < 0x300.
        assert_eq!(
            baud_divisor(1_000_000, 1_000_000, true),
            Err(ConfigError::BaudrateOutOfRange)
        );
    }

    #[test]
    fn usart_rejects_divider_overflow() {
        assert_eq!(
            baud_divisor(u32::MAX, 1, false),
            Err(ConfigError::BaudrateOutOfRange)
        );
    }

    #[test]
    fn lpuart_instances_are_recognized() {
        assert!(is_lpuart("LPUART1"));
        assert!(!is_lpuart("USART1"));
        assert!(!is_lpuart("UART4"));
        assert!(!is_lpuart("LPU"));
    }

    /// Word-aligned backing store standing in for the USART register block.
    /// Covers offsets through RDR (0x24).
    struct FakeRegs {
        mem: Box<[u32; 0x40]>,
    }

    impl FakeRegs {
        fn new() -> Self {
            Self {
                mem: Box::new([0; 0x40]),
            }
        }

        fn regs(&mut self) -> USART {
            // SAFETY: `mem` is word-aligned and large enough for every register
            // the buffered driver touches; it outlives the returned handle.
            unsafe { USART::from_ptr(self.mem.as_mut_ptr() as *mut ()) }
        }
    }

    struct CountingWaker(AtomicUsize);
    impl Wake for CountingWaker {
        fn wake(self: Arc<Self>) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
        fn wake_by_ref(self: &Arc<Self>) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }

    #[test]
    fn on_interrupt_drains_fifo_into_ring() {
        let mut fake = FakeRegs::new();
        let r = fake.regs();
        // A persistent RXFNE with a fixed data word models a FIFO the fake
        // never empties; the drain stops once the ring fills.
        r.ISR().write(|w| w.set_RXFNE(true));
        r.CR1().write(|w| w.set_RXFNEIE(true));
        r.RDR().write(|w| w.set_RDR(0xab));

        let state = State::new();
        let mut ring = [0u8; 4];
        // SAFETY: single init, `ring` outlives all ring access below.
        unsafe { state.rx_ring.init(ring.as_mut_ptr(), ring.len()) };

        let counter = Arc::new(CountingWaker(AtomicUsize::new(0)));
        let waker = Waker::from(counter.clone());
        state.rx_waker.register(&waker);

        state.on_buffered_interrupt(r);

        // The ring filled to capacity, so the reader sees four bytes.
        assert_eq!(state.rx_ring.available(), 4);
        // The read future was woken.
        assert_eq!(counter.0.load(Ordering::SeqCst), 1);
        // Filling the ring latched an overrun.
        assert!(state.take_overrun());
        assert!(!state.take_overrun());
    }

    #[test]
    fn on_interrupt_noop_without_rx_data() {
        let mut fake = FakeRegs::new();
        let r = fake.regs();

        let state = State::new();
        let mut ring = [0u8; 4];
        // SAFETY: single init, `ring` outlives all ring access below.
        unsafe { state.rx_ring.init(ring.as_mut_ptr(), ring.len()) };

        state.on_buffered_interrupt(r);

        assert_eq!(state.rx_ring.available(), 0);
        assert!(!state.take_overrun());
    }

    #[test]
    fn last_split_half_disables_uart_and_detaches_ring() {
        static STATE: State = State::new();
        let mut fake = FakeRegs::new();
        let regs = fake.regs();
        let mut ring = [0u8; 4];

        STATE.prepare(regs, (0, 208), true, false);
        // SAFETY: IRQ routing is disabled and the storage outlives both halves.
        unsafe { STATE.rx_ring.init(ring.as_mut_ptr(), ring.len()) };
        let first = Half::<'_, Async> {
            regs,
            state: &STATE,
            _claim: crate::claim::enable::<crate::peripherals::USART2>().unwrap(),
            _borrow: PhantomData,
        };
        let second = Half::<'_, Async> {
            regs,
            state: &STATE,
            _claim: crate::claim::enable::<crate::peripherals::USART2>().unwrap(),
            _borrow: PhantomData,
        };

        drop(first);
        assert!(regs.CR1().read().TE());
        drop(second);
        assert_eq!(regs.CR1().read().0, 0);
        // SAFETY: no reader or writer exists after the last half drops.
        assert!(unsafe { STATE.rx_ring.try_reader() }.is_none());
    }

    #[test]
    fn scope_cleans_up_a_forgotten_half() {
        static STATE: State = State::new();
        let mut fake = FakeRegs::new();
        let regs = fake.regs();
        let mut ring = [0u8; 4];

        STATE.prepare(regs, (0, 208), true, false);
        let guard = ScopedBuffer {
            regs,
            state: &STATE,
        };
        // SAFETY: the guard shuts down the ring before the storage expires.
        unsafe { STATE.rx_ring.init(ring.as_mut_ptr(), ring.len()) };
        let first = Half::<'_, Async> {
            regs,
            state: &STATE,
            _claim: crate::claim::enable::<crate::peripherals::USART2>().unwrap(),
            _borrow: PhantomData,
        };
        let second = Half::<'_, Async> {
            regs,
            state: &STATE,
            _claim: crate::claim::enable::<crate::peripherals::USART2>().unwrap(),
            _borrow: PhantomData,
        };

        drop(first);
        core::mem::forget(second);
        drop(guard);

        assert_eq!(regs.CR1().read().0, 0);
        // SAFETY: the scope ended and no reader or writer can access the ring.
        assert!(unsafe { STATE.rx_ring.try_reader() }.is_none());
        STATE.prepare(regs, (0, 208), false, false);
        assert!(regs.CR1().read().TE());
        STATE.release_half(regs);
        STATE.release_half(regs);
    }

    #[test]
    fn shared_vector_obeys_mode_and_rx_enable() {
        let mut fake = FakeRegs::new();
        let regs = fake.regs();
        let state = State::new();
        regs.CR1().write(|w| w.set_RXFNEIE(true));
        regs.ISR().write(|w| {
            w.set_RXFNE(true);
            w.set_ORE(true);
        });

        // An inactive handler skips all sources. A buffered handler also skips
        // a plain UART, even though its receiver has an asserted IRQ.
        state.handle_interrupt(regs, false);
        assert!(regs.CR1().read().RXFNEIE());
        critical_section::with(|cs| {
            state.active.borrow(cs).set(Some(Active {
                halves: 2,
                line: Some(Line::Nvic(0)),
                buffered: false,
            }));
        });
        state.handle_interrupt(regs, true);
        assert!(regs.CR1().read().RXFNEIE());
        state.handle_interrupt(regs, false);
        assert!(!regs.CR1().read().RXFNEIE());

        // A buffered driver does not clear unrelated receive flags or access
        // the ring on a shared-vector call while RX is disabled.
        critical_section::with(|cs| {
            let active = state.active.borrow(cs);
            active.set(Some(Active {
                buffered: true,
                ..active.get().unwrap()
            }));
        });
        state.handle_interrupt(regs, true);
        assert!(!state.take_overrun());
        assert!(regs.ISR().read().ORE());
    }
}
