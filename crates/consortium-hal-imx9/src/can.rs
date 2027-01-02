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

//! Classic CAN and CAN FD driver backed by an i.MX9 FlexCAN instance.
//!
//! Select an instance by handing its peripheral singleton to a constructor.
//! [`Can::new_blocking`] needs nothing else and gives a `Can<'d, Blocking>`
//! with the blocking transfers ([`embedded_can::nb::Can`]). [`Can::new`] also
//! takes the binding that proves the instance's vector reaches
//! [`InterruptHandler`], and gives a `Can<'d, Async>` that adds
//! [`Can::transmit`] and [`Can::receive`]:
//!
//! ```ignore
//! consortium_hal_imx9::bind_interrupts!(struct Irqs {
//!     CAN1 => can::InterruptHandler<peripherals::CAN1>;
//! });
//!
//! let p = consortium_hal_imx9::init();
//! let mut can = Can::new(p.CAN1, Irqs, can::Config::default())?;
//! can.transmit(&frame).await?;
//! ```
//!
//! The async constructor enables the instance's `irq` line; the `error` line is
//! not serviced (bus-off is read from `ESR1` before each transmit).
//!
//! [`Can::split`] hands out independent [`CanTx`] and [`CanRx`] halves for code
//! that transmits and receives concurrently, such as a full-duplex IPC
//! transport. The halves drive disjoint mailboxes and park on separate wakers,
//! so neither starves the other. Dropping the last of the driver's handles
//! disables the module and its line. A driver borrows its singleton for `'d`,
//! so `Can::new_blocking(p.CAN1.reborrow(), …)` hands the instance back once
//! the driver (or both halves) are gone. [`SetConfig`] changes the bit rate or
//! loopback of an unsplit driver.
//!
//! The enhanced RX FIFO holds 20 frames on current i.MX 9 parts. Instances
//! without that engine can use the six-frame legacy FIFO for classic CAN.
//! Configure exact identifiers with [`Filters`] and enable FD with
//! [`Can::new_fd`]. Multiple transmit mailboxes are used in FIFO order.

use core::cell::Cell;
use core::future::poll_fn;
use core::marker::PhantomData;
use core::task::Poll;

pub use crate::hal::bus::can::{FdConfig, FdFrame, Filters};
use crate::hal::bus::can::{Frame as WireFrame, dlc_to_len};
use critical_section::Mutex;
use embassy_embedded_hal::SetConfig;
use embassy_hal_internal::Peri;
use embassy_sync::waitqueue::AtomicWaker;
use embedded_can::{ErrorKind, Frame as _, Id, StandardId};

/// A classic CAN frame.
pub type Frame = WireFrame<8>;
use pac::common::{RW, Reg};
use pac::peripherals::can::{
    CAN, CAN_ERFCR, CAN_ERFIER, CAN_ERFSR, CAN_ERRSR, CAN_FDCBT, CAN_FDCTRL, CAN_IFLAG1, CAN_IMASK1,
};

use crate::hal::interrupt::typelevel::{Binding, Handler, InterruptSignal};
use crate::hal::line::Line;
use crate::mode::{Async, Blocking, Mode};
use crate::pac;

/// The 64-byte mailbox stride fits seven slots in the first 512-byte region.
const MAX_TX_BUFFERS: u8 = 7;
const LEGACY_TX_START: usize = 8;
const LEGACY_RX_AVAILABLE: u32 = 1 << 5;
const LEGACY_RX_OVERRUN: u32 = 1 << 7;
const LEGACY_RX_MASK: u32 = LEGACY_RX_AVAILABLE | LEGACY_RX_OVERRUN;
const ERF_AVAILABLE: u32 = 1 << 28;
const ERF_OVERRUN: u32 = 1 << 30;
const ERF_RX_MASK: u32 = ERF_AVAILABLE | ERF_OVERRUN;

// The common PAC block omits the FD and enhanced FIFO registers. These
// offsets are shared by the i.MX 93/95/952 vendor headers.
const FDCTRL: usize = 0xC00;
const FDCBT: usize = 0xC04;
const ERFCR: usize = 0xC0C;
const ERFIER: usize = 0xC10;
const ERFSR: usize = 0xC14;
const ERF_OUTPUT: usize = 0x2000;
const ERFFEL: usize = 0x3000;
const RXIMR: usize = 0x880;
const ERRSR: usize = 0xAFC;

mod code {
    /// Transmit mailbox is inactive.
    pub const TX_INACTIVE: u32 = 0b1000;
    /// Transmit the mailbox contents (data frame).
    pub const TX_DATA: u32 = 0b1100;
}

/// CS-word bit positions shared by transmit and receive mailboxes.
mod cs {
    pub const EDL: u32 = 1 << 31;
    pub const BRS: u32 = 1 << 30;
    pub const CODE_SHIFT: u32 = 24;
    pub const SRR: u32 = 1 << 22;
    pub const IDE: u32 = 1 << 21;
    pub const RTR: u32 = 1 << 20;
    pub const DLC_SHIFT: u32 = 16;
    pub const DLC_MASK: u32 = 0xF;
}

/// Standard identifiers occupy bits 18..29 of the ID word.
const STD_ID_SHIFT: u32 = 18;
/// Extended identifiers occupy bits 0..29 of the ID word.
const EXT_ID_MASK: u32 = 0x1FFF_FFFF;

/// CAN transfer/bus error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[non_exhaustive]
pub enum Error {
    /// The controller entered the bus-off state.
    BusOff,
    /// The receive FIFO overflowed and lost a frame.
    Overrun,
}

impl embedded_can::Error for Error {
    fn kind(&self) -> ErrorKind {
        match self {
            Error::BusOff => ErrorKind::Other,
            Error::Overrun => ErrorKind::Overrun,
        }
    }
}

/// CAN setup error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[non_exhaustive]
pub enum ConfigError {
    /// Platform clock claim refused.
    NotGranted(crate::claim::ClaimError),
    /// The bit rate is zero, or the protocol-engine clock cannot reach it
    /// with the fixed 16-quantum bit time and the 8-bit prescaler.
    BitrateOutOfRange,
    /// The requested transmit mailbox count is outside 1 through 7.
    InvalidTxBuffers,
    /// CAN FD requires the enhanced receive FIFO.
    FdUnsupported,
    /// The transmit queue or acceptance filters require reconstruction.
    LayoutChanged,
    /// A pending transmit must complete before reconfiguring the controller.
    Busy,
}

impl core::fmt::Display for ConfigError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Self::NotGranted(error) => return core::fmt::Display::fmt(error, f),
            Self::BitrateOutOfRange => "CAN bit rate out of range",
            Self::InvalidTxBuffers => "CAN transmit mailbox count out of range",
            Self::FdUnsupported => "CAN FD requires an enhanced receive FIFO",
            Self::LayoutChanged => "CAN configuration changes the hardware layout",
            Self::Busy => "CAN transmit is pending",
        })
    }
}

impl core::error::Error for ConfigError {}

/// Compute `CTRL1.PRESDIV` for a target bit rate.
///
/// The driver uses a fixed 16-quantum bit time (`SYNC 1 + PROPSEG 7 + PSEG1 4 +
/// PSEG2 4`), so `PRESDIV = f_can / (16 * bitrate) - 1`. Sample point sits at
/// 12/16 = 75%. A rate the 8-bit field cannot reach is an error rather than a
/// clamp: a node off the bus rate disturbs every other node.
const fn presdiv(clock_hz: u32, bitrate: u32) -> Result<u8, ConfigError> {
    if bitrate == 0 {
        return Err(ConfigError::BitrateOutOfRange);
    }
    let div = clock_hz as u64 / (bitrate as u64 * 16);
    if div < 1 || div > 256 {
        Err(ConfigError::BitrateOutOfRange)
    } else {
        Ok((div - 1) as u8)
    }
}

#[derive(Clone, Copy)]
struct DataTiming {
    prescaler: u16,
    prop: u8,
    phase1: u8,
    phase2: u8,
}

fn data_timing(clock_hz: u32, bitrate: u32) -> Result<DataTiming, ConfigError> {
    if bitrate == 0 || !clock_hz.is_multiple_of(bitrate) {
        return Err(ConfigError::BitrateOutOfRange);
    }
    let clocks = clock_hz / bitrate;
    // Target a 75 percent sample point, with up to eight Tq in phase 2.
    for quanta in (4..=32).rev() {
        let div = clocks / quanta;
        if (1..=1024).contains(&div) && clocks.is_multiple_of(quanta) {
            let phase2 = quanta.div_ceil(4);
            let seg1 = quanta - 1 - phase2;
            let phase1 = seg1.min(8);
            return Ok(DataTiming {
                prescaler: div as u16,
                prop: (seg1 - phase1) as u8,
                phase1: phase1 as u8,
                phase2: phase2 as u8,
            });
        }
    }
    Err(ConfigError::BitrateOutOfRange)
}

/// The live driver's bookkeeping: how many of its handles remain, and the line
/// [`Can::new`] enabled.
#[derive(Clone, Copy)]
struct Active {
    halves: u8,
    line: Option<Line>,
    enhanced_fifo: bool,
}

/// Per-instance interrupt state shared between a [`Can`] and its IRQ handler.
///
/// One `static` per FlexCAN instance is created by `impl_can` and reached
/// through the instance type, so callers never supply or name it.
/// The transmit and receive paths park on separate wakers so the [`CanTx`] and
/// [`CanRx`] halves can await concurrently. A single waker would let whichever
/// half registered last clobber the other's, stranding it forever. The line
/// and handle count live here, not in the driver, because the halves are
/// dropped independently and the last one shuts the instance down.
pub struct State {
    active: Mutex<Cell<Option<Active>>>,
    tx_waker: AtomicWaker,
    rx_waker: AtomicWaker,
}

impl State {
    /// Create an empty state suitable for a `static`.
    pub(crate) const fn new() -> Self {
        Self {
            active: Mutex::new(Cell::new(None)),
            tx_waker: AtomicWaker::new(),
            rx_waker: AtomicWaker::new(),
        }
    }

    /// Record a new driver with two handles. A previous driver whose halves
    /// were forgotten is shut down first; no safe code can still use them.
    fn prepare(&self, r: CAN, enhanced_fifo: bool) {
        critical_section::with(|cs| {
            self.stop(r, cs);
            self.active.borrow(cs).set(Some(Active {
                halves: 2,
                line: None,
                enhanced_fifo,
            }));
        });
    }

    /// # Safety
    /// The line must be bound to [`InterruptHandler`] for this instance.
    unsafe fn enable_interrupt(&self, line: Line) {
        critical_section::with(|cs| {
            // SAFETY: the caller proved the binding. The handler stays gated
            // until the line is recorded, which happens in this same section.
            unsafe { crate::interrupt::enable_line(line) };
            let active = self.active.borrow(cs);
            if let Some(mut current) = active.get() {
                current.line = Some(line);
                active.set(Some(current));
            }
        });
    }

    /// Drop one handle; the last one shuts the instance down.
    fn release_half(&self, r: CAN) {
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

    /// Disable the line, mask every mailbox interrupt, and disable the module.
    fn stop(&self, r: CAN, cs: critical_section::CriticalSection<'_>) {
        let Some(active) = self.active.borrow(cs).take() else {
            return;
        };
        if let Some(line) = active.line {
            crate::interrupt::disable_line(line);
        }
        r.IMASK1().write_value(CAN_IMASK1(0));
        if active.enhanced_fifo {
            reg::<CAN_ERFIER>(r, ERFIER).write_value(CAN_ERFIER(0));
        }
        r.MCR().modify(|w| w.set_MDIS(true));
        self.tx_waker.register(core::task::Waker::noop());
        self.rx_waker.register(core::task::Waker::noop());
    }

    /// Service the interrupt only for a live async driver. A shared vector can
    /// call the handler before construction or after drop.
    fn handle_interrupt(&self, r: CAN) {
        critical_section::with(|cs| {
            if let Some(active) = self.active.borrow(cs).get()
                && active.line.is_some()
            {
                self.on_interrupt(r, active.enhanced_fifo);
            }
        });
    }

    fn on_interrupt(&self, r: CAN, enhanced_fifo: bool) {
        let mask = r.IMASK1().read().0;
        let pending = r.IFLAG1().read().0 & mask;
        if pending != 0 {
            r.IMASK1().write_value(CAN_IMASK1(mask & !pending));
        }

        let (tx_pending, rx_pending) = if enhanced_fifo {
            let enable = reg::<CAN_ERFIER>(r, ERFIER);
            let rx_pending = reg::<CAN_ERFSR>(r, ERFSR).read().0 & enable.read().0 & ERF_RX_MASK;
            if rx_pending != 0 {
                enable.write_value(CAN_ERFIER(0));
            }
            (pending != 0, rx_pending != 0)
        } else {
            (
                pending & !LEGACY_RX_MASK != 0,
                pending & LEGACY_RX_MASK != 0,
            )
        };

        if tx_pending {
            self.tx_waker.wake();
        }
        if rx_pending {
            self.rx_waker.wake();
        }
    }
}

/// Platform-owned hardware configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct HwConfig {
    pub clock_hz: u32,
}

/// Crate-internal half of [`Instance`]: visible to the generated bindings that
/// implement it, sealed against downstream crates.
pub(crate) trait SealedInstance: crate::claim::Clocked {
    /// This instance's register block, at its database-resolved base.
    fn regs() -> CAN;
    /// All current i.MX 9 instances expose the enhanced RX FIFO.
    const ENHANCED_FIFO: bool = true;
    /// This instance's dedicated interrupt state.
    fn state() -> &'static State;
}

::consortium_hal::lines! {
    /// Interrupt lines of a FlexCAN instance.
    pub struct Lines {
        /// Message buffers and bus state (`CANn`).
        irq,
        /// Error conditions (`CANn_ERROR`).
        error,
    }
}

/// A FlexCAN instance the [`Can`] driver can drive.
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
macro_rules! impl_can {
    ($instance:ident, $base:expr, $lines:tt) => {
        ::consortium_hal::impl_signals!(crate, can, $instance, $lines);

        crate::claim::clocked!($instance);

        impl crate::can::SealedInstance for crate::peripherals::$instance {
            #[inline]
            fn regs() -> crate::pac::peripherals::can::CAN {
                // SAFETY: `$base` is this instance's FlexCAN base as extracted
                // from the chip database, and the singleton this impl is keyed
                // to can be held by only one driver at a time.
                unsafe { crate::pac::peripherals::can::CAN::from_ptr($base as *mut ()) }
            }

            #[inline]
            fn state() -> &'static crate::can::State {
                static STATE: crate::can::State = crate::can::State::new();
                &STATE
            }
        }

        impl ::consortium_hal::Instance for crate::peripherals::$instance {
            type Hw = crate::can::HwConfig;
        }

        impl crate::can::Instance for crate::peripherals::$instance {
            const LINES: crate::can::Lines =
                ::consortium_hal::lines_value!(crate::can::Lines $lines);
        }
    };
}
pub(crate) use impl_can;

crate::dma::dma_trait!(
    /// A DMA channel that can serve `T`'s FlexCAN receive-FIFO request.
    RxDma
);

/// The interrupt handler of instance `T`, for [`bind_interrupts!`](crate::bind_interrupts).
///
/// It masks every mailbox interrupt that is both enabled and asserted and
/// wakes the half that owns the mailbox. It does nothing unless an async
/// driver for `T` is live, and a [`Blocking`] driver enables no mailbox
/// interrupt.
pub struct InterruptHandler<T: Instance> {
    _instance: PhantomData<T>,
}

impl<T: Instance + InterruptSignal<signal::irq>> Handler<T::Interrupt> for InterruptHandler<T> {
    unsafe fn on_interrupt() {
        T::state().handle_interrupt(T::regs());
    }
}

/// FlexCAN configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[non_exhaustive]
pub struct Config {
    /// Target nominal bit rate in bits per second.
    pub bitrate: u32,
    /// Enable internal loopback (and self-reception) for self-test.
    pub loopback: bool,
    /// Receive acceptance filter programmed during construction.
    pub filters: Filters,
    /// Transmit mailboxes, from 1 to 7. With more than one, async transmits
    /// return after queueing the frame.
    pub tx_buffers: u8,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            bitrate: 500_000,
            loopback: false,
            filters: Filters::ALL,
            tx_buffers: 1,
        }
    }
}

/// Transmit half of a FlexCAN instance, produced by [`Can::split`].
///
/// Drives the transmit mailbox pool and parks on the instance's transmit waker, so
/// it can run concurrently with a [`CanRx`] for the same instance.
pub struct CanTx<'d, M: Mode, const N: usize = 8> {
    start: usize,
    count: usize,
    next: usize,
    _claim: crate::claim::Claim,
    regs: CAN,
    state: &'static State,
    _phantom: PhantomData<(&'d mut (), M)>,
}

/// Receive half of a FlexCAN instance, produced by [`Can::split`].
///
/// Drives the receive FIFO and parks on the instance's receive waker.
pub struct CanRx<'d, M: Mode, const N: usize = 8> {
    enhanced_fifo: bool,
    _claim: crate::claim::Claim,
    regs: CAN,
    state: &'static State,
    _phantom: PhantomData<(&'d mut (), M)>,
}

/// The last half dropped disables the module and the line [`Can::new`]
/// enabled. A dropped transmit future has already withdrawn its frame.
impl<M: Mode, const N: usize> Drop for CanTx<'_, M, N> {
    fn drop(&mut self) {
        self.state.release_half(self.regs);
    }
}

/// As for [`CanTx`].
impl<M: Mode, const N: usize> Drop for CanRx<'_, M, N> {
    fn drop(&mut self) {
        self.state.release_half(self.regs);
    }
}

/// CAN controller over one FlexCAN instance, borrowed for `'d`.
///
/// `M` is [`Blocking`] or [`Async`]; see the [module docs](self).
pub struct Can<'d, M: Mode, const N: usize = 8> {
    tx: CanTx<'d, M, N>,
    rx: CanRx<'d, M, N>,
    clock_hz: u32,
    filters: Filters,
    fd: Option<FdConfig>,
}

impl<'d> Can<'d, Blocking> {
    /// Initialize a FlexCAN instance for polling classic CAN.
    ///
    /// `clock_hz` is the CAN protocol-engine clock; the platform must leave the
    /// instance clocked and pinned out. Nothing is touched if the bit rate is
    /// out of range.
    pub fn new_blocking<T: Instance + 'd>(
        peri: impl crate::IntoAssigned<Assigned = crate::Assigned<'d, T>>,
        config: Config,
    ) -> Result<Self, ConfigError> {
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
    pub unsafe fn new_blocking_raw<T: Instance>(
        peri: Peri<'d, T>,
        hw: HwConfig,
        config: Config,
    ) -> Result<Self, ConfigError> {
        Self::new_inner(peri, hw.clock_hz, config, None)
    }
}

impl<'d> Can<'d, Async> {
    /// Initialize a FlexCAN instance for interrupt-driven classic CAN, and
    /// enable its `irq` line.
    ///
    /// `_irqs` is the [`bind_interrupts!`](crate::bind_interrupts) struct that
    /// routes the instance's line to [`InterruptHandler<T>`]. Otherwise as
    /// [`Can::new_blocking`].
    ///
    /// ```compile_fail,E0277
    /// use consortium_hal_imx9::can::{self, Can, Config};
    /// use consortium_hal_imx9::peripherals::{CAN1, CAN2};
    /// use consortium_hal_imx9::{Assigned, bind_interrupts};
    ///
    /// bind_interrupts!(struct Irqs {
    ///     CAN2 => can::InterruptHandler<CAN2>;
    /// });
    ///
    /// fn new(peri: Assigned<'static, CAN1>) {
    ///     let _ = Can::new(peri, Irqs, Config::default());
    /// }
    /// ```
    pub fn new<T: Instance + InterruptSignal<signal::irq> + 'd>(
        peri: impl crate::IntoAssigned<Assigned = crate::Assigned<'d, T>>,
        irqs: impl Binding<T::Interrupt, InterruptHandler<T>>,
        config: Config,
    ) -> Result<Self, ConfigError> {
        let peri = peri.into_assigned();
        let (peri, hw) = peri.into_parts();
        // SAFETY: Assigned proves this singleton's platform configuration.
        unsafe { Self::new_raw(peri, irqs, hw, config) }
    }

    /// Initialize with a raw singleton and explicit hardware settings.
    ///
    /// # Safety
    ///
    /// The singleton must have its platform access grants, clock, and resources
    /// configured as specified by `hw`.
    pub unsafe fn new_raw<T: Instance + InterruptSignal<signal::irq>>(
        peri: Peri<'d, T>,
        _irqs: impl Binding<T::Interrupt, InterruptHandler<T>>,
        hw: HwConfig,
        config: Config,
    ) -> Result<Self, ConfigError> {
        let can = Self::new_inner(peri, hw.clock_hz, config, None)?;
        // SAFETY: `_irqs` proves the line's vector calls `InterruptHandler<T>`,
        // and `new_inner` left every mailbox interrupt masked.
        unsafe { T::state().enable_interrupt(T::LINE) };
        Ok(can)
    }
}

impl<'d> Can<'d, Blocking, 64> {
    /// Initialize an assigned instance for polled CAN FD.
    pub fn new_blocking_fd<T: Instance + 'd>(
        peri: impl crate::IntoAssigned<Assigned = crate::Assigned<'d, T>>,
        config: Config,
        fd: FdConfig,
    ) -> Result<Self, ConfigError> {
        let (peri, hw) = peri.into_assigned().into_parts();
        // SAFETY: Assigned proves this singleton's platform configuration.
        unsafe { Self::new_blocking_fd_raw(peri, hw, config, fd) }
    }

    /// Initialize an instance for polled CAN FD.
    ///
    /// # Safety
    /// The raw singleton must meet the requirements of [`Can::new_blocking_raw`].
    pub unsafe fn new_blocking_fd_raw<T: Instance>(
        peri: Peri<'d, T>,
        hw: HwConfig,
        config: Config,
        fd: FdConfig,
    ) -> Result<Self, ConfigError> {
        Self::new_inner(peri, hw.clock_hz, config, Some(fd))
    }
}

impl<'d> Can<'d, Async, 64> {
    /// Initialize an assigned instance for interrupt-driven CAN FD.
    pub fn new_fd<T: Instance + InterruptSignal<signal::irq> + 'd>(
        peri: impl crate::IntoAssigned<Assigned = crate::Assigned<'d, T>>,
        irqs: impl Binding<T::Interrupt, InterruptHandler<T>>,
        config: Config,
        fd: FdConfig,
    ) -> Result<Self, ConfigError> {
        let (peri, hw) = peri.into_assigned().into_parts();
        // SAFETY: Assigned proves this singleton's platform configuration.
        unsafe { Self::new_fd_raw(peri, irqs, hw, config, fd) }
    }

    /// Initialize an instance for interrupt-driven CAN FD.
    ///
    /// # Safety
    /// The raw singleton must meet the requirements of [`Can::new_blocking_raw`].
    pub unsafe fn new_fd_raw<T: Instance + InterruptSignal<signal::irq>>(
        peri: Peri<'d, T>,
        _irqs: impl Binding<T::Interrupt, InterruptHandler<T>>,
        hw: HwConfig,
        config: Config,
        fd: FdConfig,
    ) -> Result<Self, ConfigError> {
        let can = Self::new_inner(peri, hw.clock_hz, config, Some(fd))?;
        // SAFETY: the binding routes this line to the instance's handler.
        unsafe { T::state().enable_interrupt(T::LINE) };
        Ok(can)
    }
}

impl<'d, M: Mode, const N: usize> Can<'d, M, N> {
    fn new_inner<T: Instance>(
        peri: Peri<'d, T>,
        clock_hz: u32,
        config: Config,
        fd: Option<FdConfig>,
    ) -> Result<Self, ConfigError> {
        let div = presdiv(clock_hz, config.bitrate)?;
        let data_div = fd
            .map(|fd| data_timing(clock_hz, fd.data_bitrate))
            .transpose()?;
        if fd.is_some() && !T::ENHANCED_FIFO {
            return Err(ConfigError::FdUnsupported);
        }
        if !(1..=MAX_TX_BUFFERS).contains(&config.tx_buffers) {
            return Err(ConfigError::InvalidTxBuffers);
        }
        let start = if T::ENHANCED_FIFO { 0 } else { LEGACY_TX_START };
        let count = usize::from(config.tx_buffers);
        // Owning the singleton for `'d` is what makes exclusive register
        // access safe; it is consumed here and handed back when `'d` ends.
        let _ = peri;
        // On i.MX 93 Linux closes the gate of every peripheral no kernel
        // driver claims; the first register access would BusFault without this.
        let claim = crate::claim::enable::<T>().map_err(ConfigError::NotGranted)?;
        let r = T::regs();
        let state = T::state();
        state.prepare(r, T::ENHANCED_FIFO);
        let this = Self {
            tx: CanTx {
                start,
                count,
                next: 0,
                _claim: claim.retain(),
                regs: r,
                state,
                _phantom: PhantomData,
            },
            rx: CanRx {
                enhanced_fifo: T::ENHANCED_FIFO,
                _claim: claim,
                regs: r,
                state,
                _phantom: PhantomData,
            },
            clock_hz,
            filters: config.filters,
            fd,
        };

        // Enable the module and wait for it to leave low-power mode.
        r.MCR().modify(|w| w.set_MDIS(false));
        while r.MCR().read().LPMACK() {}

        // Soft-reset the logic, then wait for the reset to complete.
        r.MCR().modify(|w| w.set_SOFTRST(true));
        while r.MCR().read().SOFTRST() {}

        // Enter freeze mode to program bit timing and the mailboxes. The soft
        // reset left every mailbox interrupt masked.
        freeze(r);
        if T::ENHANCED_FIFO {
            initialize_message_ram(r);
            r.MCR().modify(|w| w.set_RFEN(false));
            if fd.is_none() {
                r.CBT().modify(|w| w.set_BTF(false));
            }
        }
        program(r, div, data_div, config.loopback);
        r.CTRL1().modify(|w| w.set_LBUF(true));
        r.CTRL2().modify(|w| {
            // NXP SDK default: allow enough time for mailbox arbitration.
            w.set_TASD(0x16);
            w.set_RRS(true);
        });
        r.MCR().modify(|w| w.set_MAXMB((start + count - 1) as u8));
        configure_rx(r, T::ENHANCED_FIFO, &config.filters);
        for mb in start..start + count {
            mb_word::<N>(r, mb, 0).write_value(code::TX_INACTIVE << cs::CODE_SHIFT);
        }
        r.IFLAG1().write_value(CAN_IFLAG1(
            this.tx.mask() | if T::ENHANCED_FIFO { 0 } else { LEGACY_RX_MASK },
        ));
        thaw(r);

        Ok(this)
    }

    /// Split into independent transmit and receive halves.
    ///
    /// The halves drive the TX mailboxes and RX FIFO respectively and park
    /// on separate wakers, so a transport can await a frame and send one at the
    /// same time. The last half dropped shuts the instance down.
    pub fn split(self) -> (CanTx<'d, M, N>, CanRx<'d, M, N>) {
        (self.tx, self.rx)
    }
}

impl<const N: usize> Can<'_, Async, N> {
    /// Transmit `frame`. A multi-mailbox configuration returns after queueing.
    pub async fn transmit(&mut self, frame: &WireFrame<N>) -> Result<(), Error> {
        self.tx.transmit(frame).await
    }

    /// Await and return the next received frame.
    pub async fn receive(&mut self) -> Result<WireFrame<N>, Error> {
        self.rx.receive().await
    }
}

/// Reprograms the bit rate and loopback between transfers, in freeze mode. On
/// error nothing changes.
impl<M: Mode, const N: usize> SetConfig for Can<'_, M, N> {
    type Config = Config;
    type ConfigError = ConfigError;

    fn set_config(&mut self, config: &Config) -> Result<(), ConfigError> {
        let div = presdiv(self.clock_hz, config.bitrate)?;
        if config.filters != self.filters || usize::from(config.tx_buffers) != self.tx.count {
            return Err(ConfigError::LayoutChanged);
        }
        let data_div = self
            .fd
            .map(|fd| data_timing(self.clock_hz, fd.data_bitrate))
            .transpose()?;
        if !(self.tx.start..self.tx.start + self.tx.count).all(|mb| self.tx.mb_ready(mb)) {
            return Err(ConfigError::Busy);
        }
        let r = self.tx.regs;
        freeze(r);
        program(r, div, data_div, config.loopback);
        thaw(r);
        Ok(())
    }
}

/// Request freeze mode and wait for the controller to enter it.
fn freeze(r: CAN) {
    r.MCR().modify(|w| {
        w.set_FRZ(true);
        w.set_HALT(true);
    });
    while !r.MCR().read().FRZACK() {}
}

/// Leave freeze mode and wait for the controller to rejoin the bus.
fn thaw(r: CAN) {
    r.MCR().modify(|w| {
        w.set_HALT(false);
        w.set_FRZ(false);
    });
    while r.MCR().read().NOTRDY() {}
}

/// Program the bit timing and loopback. The controller must be frozen.
fn program(r: CAN, div: u8, data: Option<DataTiming>, loopback: bool) {
    // Fixed 16-quantum bit timing (75% sample point) at the requested rate.
    r.CTRL1().modify(|w| {
        w.set_PRESDIV(div);
        w.set_PROPSEG(6);
        w.set_PSEG1(3);
        w.set_PSEG2(3);
        w.set_RJW(3);
        w.set_LPB(loopback);
    });
    // Disable self-reception unless loopback wants the frames echoed back.
    r.MCR().modify(|w| {
        w.set_SRXDIS(!loopback);
        w.set_FDEN(data.is_some());
    });
    if let Some(timing) = data {
        r.CTRL2().modify(|w| {
            w.set_ISOCANFDEN(true);
            // Use CBT/FDCBT rather than enhanced ENCBT/EDCBT timing.
            w.set_BTE(false);
        });
        r.CBT().write(|w| {
            w.set_BTF(true);
            w.set_EPRESDIV(u16::from(div));
            w.set_EPROPSEG(6);
            w.set_EPSEG1(3);
            w.set_EPSEG2(3);
            w.set_ERJW(3);
        });
        reg::<CAN_FDCBT>(r, FDCBT).write(|w| {
            w.set_FPRESDIV(timing.prescaler - 1);
            w.set_FPROPSEG(timing.prop);
            w.set_FPSEG1(timing.phase1 - 1);
            w.set_FPSEG2(timing.phase2 - 1);
            w.set_FRJW(timing.phase2.min(timing.phase1) - 1);
        });
        reg::<CAN_FDCTRL>(r, FDCTRL).write(|w| {
            w.set_FDRATE(true);
            w.set_MBDSR0(3);
            let offset = u16::from(1 + timing.prop + timing.phase1) * timing.prescaler;
            if !loopback && offset <= 31 {
                w.set_TDCEN(true);
                w.set_TDCOFF(offset as u8);
            }
        });
    }
}

/// Initialize the ECC/parity bits before the controller scans mailbox RAM.
/// These are NXP's two unrestricted-write ranges for i.MX 93/95/952.
fn initialize_message_ram(r: CAN) {
    r.CTRL2().modify(|w| w.set_WRMFRZ(true));
    r.RXFIR().write(|_| {});
    for offset in (0x80..0xAE0).chain(0xC20..0x3200).step_by(4) {
        reg::<u32>(r, offset).write_value(0);
    }
    r.CTRL2().modify(|w| w.set_WRMFRZ(false));
    reg::<CAN_ERRSR>(r, ERRSR).write(|w| {
        w.set_CEIOF(true);
        w.set_FANCEIOF(true);
        w.set_HANCEIOF(true);
        w.set_CEIF(true);
        w.set_FANCEIF(true);
        w.set_HANCEIF(true);
    });
}

/// Enhanced filters put the extended entries first, two words each. The
/// remaining words are standard filters, with an odd final slot disabled.
fn enhanced_filters(filters: &Filters) -> ([u32; 2 * Filters::MAX_IDS], usize, u8) {
    let mut words = [u32::MAX; 2 * Filters::MAX_IDS];
    let ids = filters.ids();
    if ids.is_empty() {
        // An extended mask of zero and a standard mask of zero accept all
        // identifiers and both RTR values in their respective formats.
        words[..3].fill(0);
        return (words, 2, 1);
    }
    let mut n = 0;
    for id in ids {
        if let Id::Extended(id) = id {
            words[n] = id.as_raw();
            words[n + 1] = EXT_ID_MASK;
            n += 2;
        }
    }
    let extended = (n / 2) as u8;
    for id in ids {
        if let Id::Standard(id) = id {
            words[n] = (u32::from(id.as_raw()) << 16) | 0x7FF;
            n += 1;
        }
    }
    (words, n.div_ceil(2), extended)
}

fn configure_rx(r: CAN, enhanced: bool, filters: &Filters) {
    if enhanced {
        let (words, pairs, extended) = enhanced_filters(filters);
        reg::<CAN_ERFIER>(r, ERFIER).write_value(CAN_ERFIER(0));
        reg::<CAN_ERFSR>(r, ERFSR).write_value(CAN_ERFSR((1 << 27) | (0xF << 28)));
        for (index, word) in words[..2 * pairs].iter().enumerate() {
            reg::<u32>(r, ERFFEL + index * 4).write_value(*word);
        }
        reg::<CAN_ERFCR>(r, ERFCR).write(|w| {
            w.set_NFE((pairs - 1) as u8);
            w.set_NEXIF(extended);
            w.set_ERFEN(true);
        });
    } else {
        // Legacy filter format A. MB0..5 provide the FIFO, MB6..7 hold
        // eight filter words, and the transmit mailboxes start at MB8.
        r.MCR().modify(|w| {
            w.set_RFEN(true);
            w.set_IDAM(0);
            w.set_IRMQ(true);
        });
        r.CTRL2().modify(|w| {
            w.set_RFFN(0);
            w.set_EACEN(true);
        });
        for index in 0..8 {
            let mut word = 0;
            let mut mask = 0;
            if let Some(id) = filters.ids().get(index).or_else(|| filters.ids().first()) {
                let (extended, raw) = encode_id(*id);
                word = (u32::from(extended) << 30) | (raw << 1);
                mask = (1 << 30)
                    | if extended {
                        EXT_ID_MASK << 1
                    } else {
                        0x7FF << 19
                    };
            }
            reg::<u32>(r, 0xE0 + index * 4).write_value(word);
            reg::<u32>(r, RXIMR + index * 4).write_value(mask);
        }
    }
}

impl<M: Mode, const N: usize> CanTx<'_, M, N> {
    fn mask(&self) -> u32 {
        ((1 << self.count) - 1) << self.start
    }

    fn mb_ready(&self, mb: usize) -> bool {
        (self.regs.IFLAG1().read().0 & (1 << mb)) != 0
            || (mb_word::<N>(self.regs, mb, 0).read() >> cs::CODE_SHIFT) & 0xF == code::TX_INACTIVE
    }

    fn next_mb(&self) -> Option<usize> {
        // LBUF prioritizes the lowest mailbox. Wrap only after the previous
        // batch has fully drained, so a younger frame cannot overtake it.
        if self.next == self.count {
            (self.start..self.start + self.count)
                .all(|mb| self.mb_ready(mb))
                .then_some(self.start)
        } else {
            Some(self.start + self.next)
        }
    }

    fn load_tx(&mut self, mb: usize, frame: &WireFrame<N>) {
        write_tx_mailbox(self.regs, mb, frame);
        self.next = mb - self.start + 1;
    }
}

fn write_tx_mailbox<const N: usize>(r: CAN, mb: usize, frame: &WireFrame<N>) {
    let (ide, id_word) = encode_id(frame.id());
    mb_word::<N>(r, mb, 0).write_value(code::TX_INACTIVE << cs::CODE_SHIFT);
    r.IFLAG1().write_value(CAN_IFLAG1(1 << mb));
    mb_word::<N>(r, mb, 1).write_value(id_word);
    if !frame.is_remote_frame() {
        for (index, chunk) in frame.data().chunks(4).enumerate() {
            let mut bytes = [0; 4];
            bytes[..chunk.len()].copy_from_slice(chunk);
            mb_word::<N>(r, mb, index + 2).write_value(u32::from_be_bytes(bytes));
        }
    }
    let mut word =
        (code::TX_DATA << cs::CODE_SHIFT) | (u32::from(frame.wire_dlc()) << cs::DLC_SHIFT);
    if ide {
        word |= cs::IDE | cs::SRR;
    }
    if frame.is_remote_frame() {
        word |= cs::RTR;
    }
    if frame.is_fd() {
        word |= cs::EDL;
    }
    if frame.bit_rate_switch() {
        word |= cs::BRS;
    }
    mb_word::<N>(r, mb, 0).write_value(word);
}

impl<const N: usize> CanTx<'_, Async, N> {
    /// Transmit a frame. A multi-mailbox configuration returns after queueing.
    pub async fn transmit(&mut self, frame: &WireFrame<N>) -> Result<(), Error> {
        let mb = wait_flag(
            &self.state.tx_waker,
            || {
                // Only the last mailbox needs to signal batch completion.
                arm_mailboxes(self.regs, 1 << (self.start + self.count - 1));
            },
            || check_bus(self.regs).map(|()| self.next_mb()),
        )
        .await?;
        self.load_tx(mb, frame);
        if self.count > 1 {
            return Ok(());
        }

        let mut guard = TxCancelGuard::<N> {
            regs: self.regs,
            mb,
            armed: true,
        };
        wait_flag(
            &self.state.tx_waker,
            || arm_mailboxes(self.regs, 1 << mb),
            || {
                check_bus(self.regs)
                    .map(|()| (self.regs.IFLAG1().read().0 & (1 << mb) != 0).then_some(()))
            },
        )
        .await?;
        guard.armed = false;
        Ok(())
    }
}

struct TxCancelGuard<const N: usize> {
    regs: CAN,
    mb: usize,
    armed: bool,
}

impl<const N: usize> Drop for TxCancelGuard<N> {
    fn drop(&mut self) {
        if self.armed {
            mb_word::<N>(self.regs, self.mb, 0).write_value(code::TX_INACTIVE << cs::CODE_SHIFT);
            self.regs.IFLAG1().write_value(CAN_IFLAG1(1 << self.mb));
        }
    }
}

impl<M: Mode, const N: usize> CanRx<'_, M, N> {
    fn rx_pending(&self) -> bool {
        if self.enhanced_fifo {
            reg::<CAN_ERFSR>(self.regs, ERFSR).read().0 & ERF_RX_MASK != 0
        } else {
            self.regs.IFLAG1().read().0 & LEGACY_RX_MASK != 0
        }
    }

    fn drain_rx(&mut self) -> Result<WireFrame<N>, Error> {
        let r = self.regs;
        let (base, overrun, ack) = if self.enhanced_fifo {
            let status = reg::<CAN_ERFSR>(r, ERFSR);
            if status.read().ERFOVF() {
                status.write_value(CAN_ERFSR(ERF_OVERRUN));
                return Err(Error::Overrun);
            }
            (ERF_OUTPUT, false, ERF_AVAILABLE)
        } else {
            let overrun = r.IFLAG1().read().0 & LEGACY_RX_OVERRUN != 0;
            (0x80, overrun, LEGACY_RX_AVAILABLE)
        };
        if overrun {
            r.IFLAG1().write_value(CAN_IFLAG1(LEGACY_RX_OVERRUN));
            return Err(Error::Overrun);
        }
        let header = reg::<u32>(r, base).read();
        let id = decode_id(reg::<u32>(r, base + 4).read(), header & cs::IDE != 0);
        let fd = header & cs::EDL != 0;
        let remote = !fd && header & cs::RTR != 0;
        let dlc = ((header >> cs::DLC_SHIFT) & cs::DLC_MASK) as u8;
        let mut data = [0; N];
        let len = if remote {
            0
        } else {
            dlc_to_len(dlc, fd).min(N)
        };
        for (index, chunk) in data[..len].chunks_mut(4).enumerate() {
            let bytes = reg::<u32>(r, base + 8 + index * 4).read().to_be_bytes();
            chunk.copy_from_slice(&bytes[..chunk.len()]);
        }
        if self.enhanced_fifo {
            // The filter-hit word follows the actual payload. W1C advances
            // the enhanced FIFO after the complete frame has been read.
            let hit = dlc_to_len(dlc, fd).div_ceil(4);
            let _ = reg::<u32>(r, base + 8 + hit * 4).read();
            reg::<CAN_ERFSR>(r, ERFSR).write_value(CAN_ERFSR(ack));
        } else {
            let _ = r.TIMER().read();
            r.IFLAG1().write_value(CAN_IFLAG1(ack));
        }
        Ok(WireFrame::from_wire(
            id,
            remote,
            fd,
            fd && header & cs::BRS != 0,
            dlc,
            data,
        ))
    }
}

impl<const N: usize> CanRx<'_, Async, N> {
    /// Await and return the next received frame.
    pub async fn receive(&mut self) -> Result<WireFrame<N>, Error> {
        wait_flag(
            &self.state.rx_waker,
            || {
                if self.enhanced_fifo {
                    reg::<CAN_ERFIER>(self.regs, ERFIER).write_value(CAN_ERFIER(ERF_RX_MASK));
                } else {
                    arm_mailboxes(self.regs, LEGACY_RX_MASK);
                }
            },
            || Ok(self.rx_pending().then_some(())),
        )
        .await?;
        self.drain_rx()
    }
}

fn reg<T: Copy>(r: CAN, offset: usize) -> Reg<T, RW> {
    // SAFETY: Callers supply word-aligned FlexCAN register offsets and the
    // corresponding PAC type, or u32 for message RAM words.
    unsafe { Reg::from_ptr(r.as_ptr().cast::<u8>().wrapping_add(offset).cast()) }
}

fn mb_word<const N: usize>(r: CAN, mb: usize, word: usize) -> Reg<u32, RW> {
    reg(r, 0x80 + mb * (8 + N) + word * 4)
}

fn arm_mailboxes(r: CAN, mask: u32) {
    r.IMASK1().modify(|w| w.0 |= mask);
}

/// Surface a bus-off condition as an error.
fn check_bus(regs: CAN) -> Result<(), Error> {
    if regs.ESR1().read().FLTCONF() >= 0b10 {
        Err(Error::BusOff)
    } else {
        Ok(())
    }
}

/// Register and arm before the final probe to avoid losing an interrupt.
async fn wait_flag<T>(
    waker: &AtomicWaker,
    arm: impl Fn(),
    ready: impl Fn() -> Result<Option<T>, Error>,
) -> Result<T, Error> {
    poll_fn(|cx| {
        if let Some(result) = ready()? {
            return Poll::Ready(Ok(result));
        }
        waker.register(cx.waker());
        critical_section::with(|_| arm());
        match ready()? {
            Some(result) => Poll::Ready(Ok(result)),
            None => Poll::Pending,
        }
    })
    .await
}

/// Encode an identifier into `(is_extended, id_word)`.
fn encode_id(id: Id) -> (bool, u32) {
    match id {
        Id::Standard(s) => (false, u32::from(s.as_raw()) << STD_ID_SHIFT),
        Id::Extended(e) => (true, e.as_raw() & EXT_ID_MASK),
    }
}

/// Decode an identifier from the mailbox ID word.
fn decode_id(id_word: u32, extended: bool) -> Id {
    if extended {
        // SAFETY-free: mask keeps the value within the 29-bit range, so the
        // constructor cannot fail.
        embedded_can::ExtendedId::new(id_word & EXT_ID_MASK)
            .map(Id::Extended)
            .unwrap_or(Id::Standard(StandardId::ZERO))
    } else {
        StandardId::new(((id_word >> STD_ID_SHIFT) & 0x7FF) as u16)
            .map(Id::Standard)
            .unwrap_or(Id::Standard(StandardId::ZERO))
    }
}

impl<M: Mode, const N: usize> embedded_can::nb::Can for Can<'_, M, N> {
    type Frame = WireFrame<N>;
    type Error = Error;

    fn transmit(&mut self, frame: &WireFrame<N>) -> nb::Result<Option<WireFrame<N>>, Error> {
        check_bus(self.tx.regs)?;
        let mb = self.tx.next_mb().ok_or(nb::Error::WouldBlock)?;
        self.tx.load_tx(mb, frame);
        Ok(None)
    }

    fn receive(&mut self) -> nb::Result<WireFrame<N>, Error> {
        if !self.rx.rx_pending() {
            return Err(nb::Error::WouldBlock);
        }
        self.rx.drain_rx().map_err(nb::Error::Other)
    }
}

// The kernel's frame-link seam, implemented on the halves directly so a wired
// transport (`consortium-ipc-can`) takes them with no adapter.

impl<const N: usize> crate::hal::bus::can::CanErrorType for CanTx<'_, Async, N> {
    type Error = Error;
}

impl<const N: usize> crate::hal::bus::can::CanTx for CanTx<'_, Async, N> {
    type Frame = WireFrame<N>;

    const MAX_PAYLOAD: usize = N;

    async fn transmit(&mut self, frame: &WireFrame<N>) -> Result<(), Error> {
        CanTx::transmit(self, frame).await
    }
}

impl<const N: usize> crate::hal::bus::can::CanErrorType for CanRx<'_, Async, N> {
    type Error = Error;
}

impl<const N: usize> crate::hal::bus::can::CanRx for CanRx<'_, Async, N> {
    type Frame = WireFrame<N>;

    async fn receive(&mut self) -> Result<WireFrame<N>, Error> {
        CanRx::receive(self).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use embedded_can::ExtendedId;

    #[test]
    fn presdiv_matches_bit_rate() {
        // 40 MHz / (16 * 500 kbit) = 5 => PRESDIV 4.
        assert_eq!(presdiv(40_000_000, 500_000), Ok(4));
    }

    #[test]
    fn unreachable_bit_rate_is_rejected() {
        let err = Err(ConfigError::BitrateOutOfRange);
        assert_eq!(presdiv(40_000_000, 0), err);
        // Faster than one quantum per clock.
        assert_eq!(presdiv(8_000_000, 1_000_000), err);
        // Slower than the 8-bit prescaler reaches: 40 MHz / (16 * 256).
        assert_eq!(presdiv(40_000_000, 9_000), err);
        assert_eq!(presdiv(40_000_000, 10_000), Ok(249));
    }

    #[test]
    fn standard_id_round_trips() {
        let id = Id::Standard(StandardId::new(0x123).unwrap());
        let (ext, word) = encode_id(id);
        assert!(!ext);
        assert_eq!(decode_id(word, ext), id);
    }

    #[test]
    fn extended_id_round_trips() {
        let id = Id::Extended(ExtendedId::new(0x1AB_CDEF).unwrap());
        let (ext, word) = encode_id(id);
        assert!(ext);
        assert_eq!(decode_id(word, ext), id);
    }
    #[test]
    fn enhanced_fifo_programs_standard_and_extended_filters_in_hardware_order() {
        let mut image = [0u32; 0x3200 / 4];
        // SAFETY: image backs all FlexCAN offsets used by configure_rx.
        let r = unsafe { CAN::from_ptr(image.as_mut_ptr().cast()) };
        let std = StandardId::new(0x123).unwrap();
        let ext = ExtendedId::new(0x123_4567).unwrap();
        let filters = Filters::from_ids(&[std.into(), ext.into()]).unwrap();

        configure_rx(r, true, &filters);
        assert_eq!(image[ERFCR / 4], (1 << 31) | (1 << 16) | (1 << 8));
        assert_eq!(
            image[ERFFEL / 4..ERFFEL / 4 + 4],
            [ext.as_raw(), EXT_ID_MASK, 0x0123_07FF, u32::MAX],
        );
        assert_eq!(image[ERFSR / 4], 0xF800_0000);

        configure_rx(r, true, &Filters::ALL);
        assert_eq!(image[ERFFEL / 4..ERFFEL / 4 + 4], [0, 0, 0, u32::MAX]);
    }

    #[test]
    fn legacy_fifo_preserves_ide_in_its_acceptance_mask() {
        let mut image = [0u32; 0x900 / 4];
        // SAFETY: image backs all FlexCAN offsets used by configure_rx.
        let r = unsafe { CAN::from_ptr(image.as_mut_ptr().cast()) };
        let filters = Filters::exact(StandardId::new(0x123).unwrap().into());
        configure_rx(r, false, &filters);
        assert!(r.MCR().read().RFEN());
        assert!(r.MCR().read().IRMQ());
        assert_eq!(image[0xE0 / 4..0x100 / 4], [0x123 << 19; 8]);
        assert_eq!(image[RXIMR / 4], (1 << 30) | (0x7FF << 19));
    }

    #[test]
    fn fd_timing_and_mailbox_image_use_the_full_payload() {
        let mut image = [0u32; 0xC20 / 4];
        // SAFETY: image backs the timing registers and first mailbox region.
        let r = unsafe { CAN::from_ptr(image.as_mut_ptr().cast()) };
        let timing = data_timing(24_000_000, 2_000_000).unwrap();
        program(r, 2, Some(timing), true);
        assert_eq!(r.CBT().read().EPRESDIV(), 2);
        assert!(r.MCR().read().FDEN());
        let fdctrl = reg::<CAN_FDCTRL>(r, FDCTRL).read();
        assert!(fdctrl.FDRATE());
        assert!(!fdctrl.TDCEN());
        assert_eq!(fdctrl.MBDSR0(), 3);
        let fdcbt = reg::<CAN_FDCBT>(r, FDCBT).read();
        let quanta =
            3 + u32::from(fdcbt.FPROPSEG()) + u32::from(fdcbt.FPSEG1()) + u32::from(fdcbt.FPSEG2());
        assert_eq!(
            24_000_000 / (quanta * (1 + u32::from(fdcbt.FPRESDIV()))),
            2_000_000
        );

        let bytes = core::array::from_fn::<_, 64, _>(|i| i as u8);
        let frame = FdFrame::new(StandardId::new(0x321).unwrap(), &bytes).unwrap();
        write_tx_mailbox(r, 1, &frame);
        let slot = (0x80 + 72) / 4;
        assert_eq!(image[slot], 0xC000_0000 | (0xC << 24) | (15 << 16));
        assert_eq!(image[slot + 1], 0x321 << 18);
        assert_eq!(image[slot + 2], 0x0001_0203);
        assert_eq!(image[slot + 17], 0x3C3D_3E3F);
        assert_eq!(image[slot + 18], 0);
    }
}
