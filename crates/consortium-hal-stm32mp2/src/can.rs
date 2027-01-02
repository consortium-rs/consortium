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

//! Classic CAN and CAN FD driver backed by an STM32MP2 FDCAN (Bosch M_CAN) instance.
//!
//! Select an instance by handing its peripheral singleton to a constructor,
//! along with the shared CAN message-RAM base and this instance's byte offset
//! within it. The raw constructors require the caller to reserve that window
//! for the lifetime of the driver. [`Can::new_blocking`] gives a
//! `Can<'d, Blocking>` with the blocking transfers
//! ([`embedded_can::nb::Can`]). [`Can::new`] also takes the binding that
//! proves the instance's `FDCANx_IT0` vector reaches [`InterruptHandler`], and
//! gives a `Can<'d, Async>` that adds [`Can::transmit`] and [`Can::receive`]:
//!
//! ```ignore
//! consortium_hal_stm32mp2::bind_interrupts!(struct Irqs {
//!     FDCAN1_IT0 => can::InterruptHandler<peripherals::FDCAN1>;
//! });
//!
//! let p = consortium_hal_stm32mp2::init();
//! // SAFETY: CAN_SRAM base, this instance's reserved region, exclusively owned.
//! let hw = can::HwConfig { msg_ram_base: CAN_SRAM, msg_ram_offset: 0 };
//! let mut can = unsafe { Can::new_raw(p.FDCAN1, Irqs, hw, 80_000_000, can::Config::default()) }?;
//! ```
//!
//! The driver routes every interrupt group to line 0 (`ILS` reset value) and
//! enables only that line, so `FDCANx_IT1` is never raised.
//!
//! [`Can::split`] hands out independent [`CanTx`] and [`CanRx`] halves for code
//! that transmits and receives concurrently, such as a full-duplex IPC
//! transport. The halves drive disjoint registers and message-RAM regions and
//! park on separate wakers, so neither starves the other. Dropping the last of
//! the driver's handles stops the controller and disables its line. A driver
//! borrows its singleton for `'d`, so a `p.FDCAN1.reborrow()` comes back once
//! the driver (or both halves) are gone. [`SetConfig`] changes the bit rate or
//! loopback of an unsplit driver.
//!
//! The shared 10 KiB `CAN_SRAM` window starts at `0x4031_0000`. Use
//! [`region_bytes`] when reserving a custom slice. Each slice holds its
//! acceptance filters, an eight-element RX FIFO, and up to 32 TX FIFO slots.
//! Use [`Can::new_fd`] to enable CAN FD with 64-byte elements.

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
use pac::peripherals::fdcan::{FDCAN, FDCAN_IR, FDCAN_RXF0A, FDCAN_TXBAR, FDCAN_TXBCR};

use crate::hal::interrupt::typelevel::{Binding, Handler, InterruptSignal};
use crate::hal::line::Line;
use crate::mode::{Async, Blocking, Mode};
use crate::pac;

/// Receive FIFO 0 depth, in elements.
const RX_FIFO0_ELEMS: usize = 8;
const MAX_TX_BUFFERS: u8 = 32;
const CAN_SRAM_BYTES: usize = 10 * 1024;

/// Bytes of CAN_SRAM occupied by the default classic configuration.
pub const REGION_BYTES: usize = (RX_FIFO0_ELEMS + 1) * 16;

/// Calculate the CAN_SRAM reservation in bytes for this configuration.
/// Set `fd` when using an FD constructor.
pub fn region_bytes(config: &Config, fd: bool) -> usize {
    RamLayout::new(config, if fd { 64 } else { 8 }).end
}

#[derive(Clone, Copy)]
struct RamLayout {
    std_count: usize,
    ext_count: usize,
    rx: usize,
    tx: usize,
    end: usize,
}

impl RamLayout {
    fn new(config: &Config, payload: usize) -> Self {
        let ids = config.filters.ids();
        let std_count = ids
            .iter()
            .filter(|id| matches!(id, Id::Standard(_)))
            .count();
        let ext_count = ids.len() - std_count;
        let rx = std_count * 4 + ext_count * 8;
        let tx = rx + RX_FIFO0_ELEMS * (8 + payload);
        let end = tx + usize::from(config.tx_buffers) * (8 + payload);
        Self {
            std_count,
            ext_count,
            rx,
            tx,
            end,
        }
    }
}

/// Element header bit positions (shared by the RX and TX element layouts).
mod elem {
    /// Remote-transmission-request flag in the first header word.
    pub const RTR: u32 = 1 << 29;
    /// Extended-identifier flag in the first header word.
    pub const XTD: u32 = 1 << 30;
    /// Data-length-code shift in the second header word.
    pub const DLC_SHIFT: u32 = 16;
    pub const DLC_MASK: u32 = 0xF;
    pub const BRS: u32 = 1 << 20;
    pub const FDF: u32 = 1 << 21;
}

/// Standard identifiers occupy bits 18..29 of the first header word.
const STD_ID_SHIFT: u32 = 18;
/// Extended identifiers occupy bits 0..29 of the first header word.
const EXT_ID_MASK: u32 = 0x1FFF_FFFF;

/// CAN transfer/bus error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[non_exhaustive]
pub enum Error {
    /// The controller entered the bus-off state.
    BusOff,
    /// Receive FIFO 0 overflowed (a frame was lost).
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
    /// The claim was refused: the RIF CID filter grants the instance to another
    /// compartment, or an installed claim backend refused its clock gate.
    NotGranted(crate::claim::ClaimError),
    /// The bit rate is zero, or the kernel clock cannot reach it with the
    /// 8 to 25 quanta per bit and the 9-bit prescaler.
    BitrateOutOfRange,
    /// The requested transmit buffer count is outside 1 through 32.
    InvalidTxBuffers,
    /// The CAN_SRAM address or offset is unaligned or the layout exceeds the window.
    InvalidMessageRam,
    /// The transmit queue or acceptance filters require reconstruction.
    LayoutChanged,
    /// A pending transmit must complete before reconfiguring the controller.
    Busy,
}

impl core::fmt::Display for ConfigError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Self::NotGranted(error) => return write!(f, "claim refused: {error}"),
            Self::BitrateOutOfRange => "CAN bit rate out of range",
            Self::InvalidTxBuffers => "CAN transmit buffer count out of range",
            Self::InvalidMessageRam => "invalid CAN message RAM window",
            Self::LayoutChanged => "CAN configuration changes the hardware layout",
            Self::Busy => "CAN transmit is pending",
        })
    }
}

impl core::error::Error for ConfigError {}

/// Nominal (arbitration) bit timing. The fields hold the divider and segment
/// lengths themselves, not the register encodings (one less).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct NominalTiming {
    prescaler: u16,
    seg1: u8,
    seg2: u8,
}

/// Find a nominal bit timing that divides `clock_hz` to exactly `bitrate`.
///
/// Prefers a 16-quantum bit, then 17 to 25 quanta, then 15 down to 8, with the
/// sample point near 81%. A rate that no divider reaches exactly is an error:
/// a rounded one would put the controller on the bus at the wrong speed.
fn nominal_timing(clock_hz: u32, bitrate: u32) -> Result<NominalTiming, ConfigError> {
    if bitrate == 0 || !clock_hz.is_multiple_of(bitrate) {
        return Err(ConfigError::BitrateOutOfRange);
    }
    let clocks = clock_hz / bitrate;
    for quanta in (16..=25).chain((8..16).rev()) {
        let div = clocks / quanta;
        if clocks.is_multiple_of(quanta) && (1..=512).contains(&div) {
            let seg2 = (quanta * 3 + 8) / 16;
            return Ok(NominalTiming {
                prescaler: div as u16,
                seg1: (quanta - 1 - seg2) as u8,
                seg2: seg2 as u8,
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
}

/// Per-instance interrupt state shared between a [`Can`] and its IRQ handler.
///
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
    fn prepare(&self, r: FDCAN) {
        critical_section::with(|cs| {
            self.stop(r, cs);
            self.active.borrow(cs).set(Some(Active {
                halves: 2,
                line: None,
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
    fn release_half(&self, r: FDCAN) {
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

    /// Disable the line and every interrupt source, and put the controller
    /// back into initialization so it leaves the bus.
    fn stop(&self, r: FDCAN, cs: critical_section::CriticalSection<'_>) {
        let Some(active) = self.active.borrow(cs).take() else {
            return;
        };
        if let Some(line) = active.line {
            crate::interrupt::disable_line(line);
        }
        r.IE().write(|_| {});
        r.ILE().write(|_| {});
        r.CCCR().modify(|w| w.set_INIT(true));
        self.tx_waker.register(core::task::Waker::noop());
        self.rx_waker.register(core::task::Waker::noop());
    }

    /// Service the interrupt only for a live async driver. A shared vector can
    /// call the handler before construction or after drop.
    fn handle_interrupt(&self, r: FDCAN) {
        critical_section::with(|cs| {
            if self
                .active
                .borrow(cs)
                .get()
                .is_some_and(|active| active.line.is_some())
            {
                self.on_interrupt(r);
            }
        });
    }

    /// Handle the FDCAN instance's interrupt.
    ///
    /// Masks every enabled interrupt source that is asserted, then wakes the
    /// transfer waiting on it, which re-arms the source it still needs and
    /// clears the underlying flag once it has drained the frame. Bus-off is not
    /// owned by either direction, so it wakes both.
    fn on_interrupt(&self, r: FDCAN) {
        let ir = r.IR().read();
        let ie = r.IE().read();
        let (mut tx, mut rx) = (false, false);
        r.IE().modify(|w| {
            if ie.TCE() && ir.TC() {
                w.set_TCE(false);
                tx = true;
            }
            if (ie.RF0NE() && ir.RF0N()) || (ie.RF0LE() && ir.RF0L()) {
                w.set_RF0NE(false);
                w.set_RF0LE(false);
                rx = true;
            }
            if ie.BOE() && ir.BO() {
                w.set_BOE(false);
                tx = true;
                rx = true;
            }
        });
        if tx {
            self.tx_waker.wake();
        }
        if rx {
            self.rx_waker.wake();
        }
    }
}

/// FDCAN configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[non_exhaustive]
pub struct Config {
    /// Target nominal bit rate in bits per second.
    pub bitrate: u32,
    /// Enable internal loopback (bus-monitoring + loopback) for self-test.
    pub loopback: bool,
    /// Receive acceptance filter programmed during construction.
    pub filters: Filters,
    /// Transmit buffers, from 1 to 32. With more than one, async transmits
    /// return after queueing the frame in the hardware FIFO.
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

/// Platform-owned hardware configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct HwConfig {
    /// CPU address of the shared CAN message RAM.
    pub msg_ram_base: *mut (),
    /// Offset of the region exclusively reserved for this instance.
    ///
    /// A generated assignment reserves a third of CAN_SRAM, enough for every
    /// supported configuration. When constructing an `Assigned` manually,
    /// reserve enough space for every configuration the assignment can accept.
    /// A raw constructor accepts a reservation sized by [`region_bytes`].
    pub msg_ram_offset: usize,
}

/// Crate-internal half of [`Instance`]: visible to the generated bindings that
/// implement it, sealed against downstream crates.
pub(crate) trait SealedInstance {
    /// This instance's register block, at its database-resolved base.
    fn regs() -> FDCAN;
    /// This instance's dedicated interrupt state.
    fn state() -> &'static State;
}

::consortium_hal::lines! {
    /// Interrupt lines of an FDCAN instance.
    pub struct Lines {
        /// Interrupt line 0 (`FDCANn_IT0`), for the groups `ILS` routes to it.
        it0,
        /// Interrupt line 1 (`FDCANn_IT1`), for the groups `ILS` routes to it.
        it1,
    }
}

/// An FDCAN instance the [`Can`] driver can drive.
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
macro_rules! impl_can {
    ($instance:ident, $base:expr, $lines:tt) => {
        ::consortium_hal::impl_signals!(crate, can, $instance, $lines);

        impl crate::can::SealedInstance for crate::peripherals::$instance {
            #[inline]
            fn regs() -> crate::pac::peripherals::fdcan::FDCAN {
                // SAFETY: `$base` is this instance's base as extracted from the
                // chip database, and the singleton this impl is keyed to can be
                // held by only one driver at a time.
                unsafe { crate::pac::peripherals::fdcan::FDCAN::from_ptr($base as *mut ()) }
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

/// The interrupt handler of instance `T`, for [`bind_interrupts!`](crate::bind_interrupts).
///
/// Bind it to the instance's `FDCANx_IT0` line. It masks every interrupt
/// source that is both enabled and asserted and wakes the half waiting on it.
/// It does nothing unless an async driver for `T` is live, and a [`Blocking`]
/// driver enables no source.
pub struct InterruptHandler<T: Instance> {
    _instance: PhantomData<T>,
}

impl<T: Instance + InterruptSignal<signal::it0>> Handler<T::Interrupt> for InterruptHandler<T> {
    unsafe fn on_interrupt() {
        T::state().handle_interrupt(T::regs());
    }
}

/// Transmit half of an FDCAN instance, produced by [`Can::split`].
///
/// Drives the transmit buffer or FIFO and parks on the instance's transmit
/// waker, so it can run concurrently with a [`CanRx`] for the same instance.
pub struct CanTx<'d, M: Mode, const N: usize = 8> {
    count: u8,
    tx_offset: usize,
    regs: FDCAN,
    state: &'static State,
    /// `CAN_SRAM` base, as an address: like `regs`, a plain integer keeps the
    /// half `Send`/`Sync`, so its futures satisfy `MaybeSend` under `std`.
    msg_ram: usize,
    ram_offset: usize,
    /// This half's reference to the shared FDCAN gate, released after [`Drop`].
    _claim: crate::claim::Claim,
    _phantom: PhantomData<(&'d mut (), M)>,
}

/// Receive half of an FDCAN instance, produced by [`Can::split`].
///
/// Drives receive FIFO 0 and parks on the instance's receive waker.
pub struct CanRx<'d, M: Mode, const N: usize = 8> {
    rx_offset: usize,
    regs: FDCAN,
    state: &'static State,
    /// `CAN_SRAM` base, as an address: like `regs`, a plain integer keeps the
    /// half `Send`/`Sync`, so its futures satisfy `MaybeSend` under `std`.
    msg_ram: usize,
    ram_offset: usize,
    /// This half's reference to the shared FDCAN gate, released after [`Drop`].
    _claim: crate::claim::Claim,
    _phantom: PhantomData<(&'d mut (), M)>,
}

/// The last half dropped stops the controller and disables the line
/// [`Can::new`] enabled. A dropped transmit future has already requested
/// cancellation of its frame.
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

/// CAN controller over one FDCAN instance, borrowed for `'d`.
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
    /// Initialize an FDCAN instance for polling classic CAN.
    ///
    /// The assignment carries this instance's exclusive
    /// region of the shared CAN message RAM.
    pub fn new_blocking<T: Instance + 'd>(
        peri: impl crate::IntoAssigned<Assigned = crate::Assigned<'d, T>>,
        config: Config,
    ) -> Result<Self, ConfigError> {
        let peri = peri.into_assigned();
        let (peri, hw) = peri.into_parts();
        crate::claim::check::<T>().map_err(ConfigError::NotGranted)?;
        // SAFETY: Assigned proves this singleton's platform configuration.
        unsafe { Self::new_blocking_raw(peri, hw, T::frequency(), config) }
    }

    /// Initialize with a raw singleton and explicit hardware settings.
    ///
    /// # Safety
    ///
    /// The platform must leave the instance pinned; the constructor claims its
    /// RCC gate. The message RAM
    /// base and offset in `hw` must describe a region of at least [`region_bytes`](&config, false) bytes
    /// reserved for this instance for `'d`.
    pub unsafe fn new_blocking_raw<T: Instance>(
        peri: Peri<'d, T>,
        hw: HwConfig,
        clock_hz: u32,
        config: Config,
    ) -> Result<Self, ConfigError> {
        // SAFETY: forwarded from the caller.
        unsafe { Self::new_inner(peri, hw, clock_hz, config, None) }
    }
}

impl<'d> Can<'d, Async> {
    /// Initialize an FDCAN instance for interrupt-driven classic CAN, and
    /// enable its `FDCANx_IT0` line.
    ///
    /// `_irqs` is the [`bind_interrupts!`](crate::bind_interrupts) struct that
    /// routes that line to [`InterruptHandler<T>`].
    ///
    /// ```compile_fail,E0277
    /// use consortium_hal_stm32mp2::can::{self, Can, Config};
    /// use consortium_hal_stm32mp2::peripherals::{FDCAN1, FDCAN2};
    /// use consortium_hal_stm32mp2::{Assigned, bind_interrupts};
    ///
    /// bind_interrupts!(struct Irqs {
    ///     FDCAN2_IT0 => can::InterruptHandler<FDCAN2>;
    /// });
    ///
    /// fn new(peri: Assigned<'static, FDCAN1>) {
    ///     let _ = Can::new(peri, Irqs, Config::default());
    /// }
    /// ```
    pub fn new<T: Instance + InterruptSignal<signal::it0> + 'd>(
        peri: impl crate::IntoAssigned<Assigned = crate::Assigned<'d, T>>,
        irqs: impl Binding<T::Interrupt, InterruptHandler<T>>,
        config: Config,
    ) -> Result<Self, ConfigError> {
        let peri = peri.into_assigned();
        let (peri, hw) = peri.into_parts();
        crate::claim::check::<T>().map_err(ConfigError::NotGranted)?;
        // SAFETY: Assigned proves this singleton's platform configuration.
        unsafe { Self::new_raw(peri, irqs, hw, T::frequency(), config) }
    }

    /// Initialize with a raw singleton and explicit hardware settings.
    ///
    /// # Safety
    ///
    /// The assignment must meet the requirements of [`Can::new_blocking_raw`].
    pub unsafe fn new_raw<T: Instance + InterruptSignal<signal::it0>>(
        peri: Peri<'d, T>,
        _irqs: impl Binding<T::Interrupt, InterruptHandler<T>>,
        hw: HwConfig,
        clock_hz: u32,
        config: Config,
    ) -> Result<Self, ConfigError> {
        // SAFETY: forwarded from the caller.
        let can = unsafe { Self::new_inner(peri, hw, clock_hz, config, None)? };
        // SAFETY: `_irqs` proves the line's vector calls `InterruptHandler<T>`,
        // and `new_inner` cleared every interrupt enable.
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
        crate::claim::check::<T>().map_err(ConfigError::NotGranted)?;
        // SAFETY: Assigned proves this singleton's platform configuration.
        unsafe { Self::new_blocking_fd_raw(peri, hw, T::frequency(), config, fd) }
    }

    /// Initialize an instance for polled CAN FD.
    ///
    /// # Safety
    /// As for [`Can::new_blocking_raw`], with [`region_bytes`](&config, true)
    /// bytes of exclusive message RAM.
    pub unsafe fn new_blocking_fd_raw<T: Instance>(
        peri: Peri<'d, T>,
        hw: HwConfig,
        clock_hz: u32,
        config: Config,
        fd: FdConfig,
    ) -> Result<Self, ConfigError> {
        // SAFETY: forwarded from the caller.
        unsafe { Self::new_inner(peri, hw, clock_hz, config, Some(fd)) }
    }
}

impl<'d> Can<'d, Async, 64> {
    /// Initialize an assigned instance for interrupt-driven CAN FD.
    pub fn new_fd<T: Instance + InterruptSignal<signal::it0> + 'd>(
        peri: impl crate::IntoAssigned<Assigned = crate::Assigned<'d, T>>,
        irqs: impl Binding<T::Interrupt, InterruptHandler<T>>,
        config: Config,
        fd: FdConfig,
    ) -> Result<Self, ConfigError> {
        let (peri, hw) = peri.into_assigned().into_parts();
        crate::claim::check::<T>().map_err(ConfigError::NotGranted)?;
        // SAFETY: Assigned proves this singleton's platform configuration.
        unsafe { Self::new_fd_raw(peri, irqs, hw, T::frequency(), config, fd) }
    }

    /// Initialize an instance for interrupt-driven CAN FD.
    ///
    /// # Safety
    /// The raw singleton must meet the requirements of [`Can::new_blocking_fd_raw`].
    pub unsafe fn new_fd_raw<T: Instance + InterruptSignal<signal::it0>>(
        peri: Peri<'d, T>,
        _irqs: impl Binding<T::Interrupt, InterruptHandler<T>>,
        hw: HwConfig,
        clock_hz: u32,
        config: Config,
        fd: FdConfig,
    ) -> Result<Self, ConfigError> {
        // SAFETY: forwarded from the caller.
        let can = unsafe { Self::new_inner(peri, hw, clock_hz, config, Some(fd))? };
        // SAFETY: the binding routes this line to the instance's handler.
        unsafe { T::state().enable_interrupt(T::LINE) };
        Ok(can)
    }
}

impl<'d, M: Mode, const N: usize> Can<'d, M, N> {
    /// # Safety
    ///
    /// As for [`Can::new_blocking_raw`].
    unsafe fn new_inner<T: Instance>(
        peri: Peri<'d, T>,
        hw: HwConfig,
        clock_hz: u32,
        config: Config,
        fd: Option<FdConfig>,
    ) -> Result<Self, ConfigError> {
        let nominal = nominal_timing(clock_hz, config.bitrate)?;
        let data_timing = fd
            .map(|fd| data_timing(clock_hz, fd.data_bitrate))
            .transpose()?;
        if !(1..=MAX_TX_BUFFERS).contains(&config.tx_buffers) {
            return Err(ConfigError::InvalidTxBuffers);
        }
        let layout = RamLayout::new(&config, N);
        if hw.msg_ram_base.is_null()
            || !(hw.msg_ram_base as usize).is_multiple_of(4)
            || !(hw.msg_ram_offset).is_multiple_of(4)
            || hw.msg_ram_offset > CAN_SRAM_BYTES - layout.end
        {
            return Err(ConfigError::InvalidMessageRam);
        }
        let claim = crate::claim::enable::<T>().map_err(ConfigError::NotGranted)?;
        // Owning the singleton for `'d` is what makes exclusive register
        // access safe; it is consumed here and handed back when `'d` ends.
        let _ = peri;
        let r = T::regs();
        let state = T::state();
        state.prepare(r);
        let this = Self {
            tx: CanTx {
                count: config.tx_buffers,
                tx_offset: layout.tx,
                regs: r,
                state,
                msg_ram: hw.msg_ram_base as usize,
                ram_offset: hw.msg_ram_offset,
                _claim: claim.duplicate(),
                _phantom: PhantomData,
            },
            rx: CanRx {
                rx_offset: layout.rx,
                regs: r,
                state,
                msg_ram: hw.msg_ram_base as usize,
                ram_offset: hw.msg_ram_offset,
                _claim: claim,
                _phantom: PhantomData,
            },
            clock_hz,
            filters: config.filters,
            fd,
        };

        // Request initialization and enable configuration changes.
        enter_init(r);
        r.IE().write(|_| {});
        program(r, nominal, data_timing, config.loopback);
        // SAFETY: the assigned or raw reservation covers the entire layout.
        unsafe { configure_ram::<N>(r, hw, layout, &config) };

        r.IR().write_value(FDCAN_IR(0x3FFF_FFFF));
        r.ILS().write(|_| {});
        r.ILE().write(|w| w.set_EINT0(true));

        leave_init(r);

        Ok(this)
    }

    /// Split into independent transmit and receive halves.
    ///
    /// The halves touch disjoint registers and disjoint message-RAM regions —
    /// the transmit buffer versus receive FIFO 0 — and park on separate wakers,
    /// so a transport can await a frame and send one at the same time. The
    /// last half dropped shuts the instance down.
    pub fn split(self) -> (CanTx<'d, M, N>, CanRx<'d, M, N>) {
        (self.tx, self.rx)
    }
}

impl<const N: usize> Can<'_, Async, N> {
    /// Transmit `frame`. A FIFO configuration returns after queueing.
    pub async fn transmit(&mut self, frame: &WireFrame<N>) -> Result<(), Error> {
        self.tx.transmit(frame).await
    }

    /// Await and return the next received frame.
    pub async fn receive(&mut self) -> Result<WireFrame<N>, Error> {
        self.rx.receive().await
    }
}

/// Reprograms the bit rate and loopback between transfers, in
/// initialization mode. On error nothing changes.
impl<M: Mode, const N: usize> SetConfig for Can<'_, M, N> {
    type Config = Config;
    type ConfigError = ConfigError;

    fn set_config(&mut self, config: &Config) -> Result<(), ConfigError> {
        let nominal = nominal_timing(self.clock_hz, config.bitrate)?;
        if config.filters != self.filters || config.tx_buffers != self.tx.count {
            return Err(ConfigError::LayoutChanged);
        }
        if self.tx.regs.TXBRP().read().0 != 0 {
            return Err(ConfigError::Busy);
        }
        let data_timing = self
            .fd
            .map(|fd| data_timing(self.clock_hz, fd.data_bitrate))
            .transpose()?;
        let r = self.tx.regs;
        enter_init(r);
        program(r, nominal, data_timing, config.loopback);
        leave_init(r);
        Ok(())
    }
}

/// Request initialization and enable configuration changes.
fn enter_init(r: FDCAN) {
    r.CCCR().modify(|w| w.set_INIT(true));
    while !r.CCCR().read().INIT() {}
    r.CCCR().modify(|w| w.set_CCE(true));
}

/// Leave initialization; the core starts synchronizing to the bus.
fn leave_init(r: FDCAN) {
    r.CCCR().modify(|w| {
        w.set_CCE(false);
        w.set_INIT(false);
    });
    while r.CCCR().read().INIT() {}
}

/// Program classic CAN mode, loopback, and the nominal bit timing. The
/// controller must be in initialization with `CCE` set.
fn program(r: FDCAN, nominal: NominalTiming, data_timing: Option<DataTiming>, loopback: bool) {
    r.CCCR().modify(|w| {
        w.set_FDOE(data_timing.is_some());
        w.set_BRSE(data_timing.is_some());
        w.set_TEST(loopback);
        w.set_MON(loopback);
    });
    if loopback {
        r.TEST().modify(|w| w.set_LBCK(true));
    }
    r.NBTP().write(|w| {
        w.set_NBRP(nominal.prescaler - 1);
        w.set_NTSEG1(nominal.seg1 - 1);
        w.set_NTSEG2(nominal.seg2 - 1);
        w.set_NSJW(nominal.seg2 - 1);
    });
    if let Some(timing) = data_timing {
        r.DBTP().write(|w| {
            w.set_DBRP(timing.prescaler - 1);
            w.set_DTSEG1(timing.seg1 - 1);
            w.set_DTSEG2(timing.seg2 - 1);
            w.set_DSJW(timing.seg2 - 1);
            w.set_TDC(!loopback && timing.tdc_offset.is_some());
        });
        r.TDCR()
            .write(|w| w.set_TDCO(timing.tdc_offset.unwrap_or(0)));
    }
}

#[derive(Clone, Copy)]
struct DataTiming {
    prescaler: u8,
    seg1: u8,
    seg2: u8,
    tdc_offset: Option<u8>,
}

fn data_timing(clock_hz: u32, bitrate: u32) -> Result<DataTiming, ConfigError> {
    if bitrate == 0 || !clock_hz.is_multiple_of(bitrate) {
        return Err(ConfigError::BitrateOutOfRange);
    }
    let clocks = clock_hz / bitrate;
    // Prefer the most time quanta the register fields can describe. The
    // sample point is approximately 75 percent through the bit.
    for quanta in (4..=44).rev() {
        let div = clocks / quanta;
        if (1..=32).contains(&div) && clocks.is_multiple_of(quanta) {
            let seg2 = quanta.div_ceil(4);
            let seg1 = quanta - 1 - seg2;
            let offset = div * (1 + seg1);
            return Ok(DataTiming {
                prescaler: div as u8,
                seg1: seg1 as u8,
                seg2: seg2 as u8,
                tdc_offset: (bitrate > 2_500_000 && offset <= 127).then_some(offset as u8),
            });
        }
    }
    Err(ConfigError::BitrateOutOfRange)
}

/// Write the hardware acceptance tables and set up FIFO 0 and the TX region.
///
/// # Safety
/// `hw` and `layout` must name an exclusive, word-aligned CAN_SRAM slice.
unsafe fn configure_ram<const N: usize>(
    r: FDCAN,
    hw: HwConfig,
    layout: RamLayout,
    config: &Config,
) {
    let base = hw.msg_ram_base as usize;
    let offset = hw.msg_ram_offset;
    // Initialize every allocated word before the controller can read it,
    // including padding and optional filter words in ECC-protected SRAM.
    for byte in (0..layout.end).step_by(4) {
        // SAFETY: the caller owns this aligned slice.
        unsafe { ram_word(base, offset, byte).write_volatile(0) };
    }
    let mut std_offset = 0;
    let ext_start = layout.std_count * 4;
    let mut ext_offset = ext_start;
    // RM0457: dual-ID filters match either identifier. Put the same
    // identifier in both fields to accept exactly one ID.
    for id in config.filters.ids() {
        match id {
            Id::Standard(id) => {
                let raw = u32::from(id.as_raw());
                let word = (1 << 30) | (1 << 27) | (raw << 16) | raw;
                // SAFETY: one word per standard filter in the assigned slice.
                unsafe { ram_word(base, offset, std_offset).write_volatile(word) };
                std_offset += 4;
            }
            Id::Extended(id) => {
                let raw = id.as_raw();
                // SAFETY: two words per extended filter in the assigned slice.
                unsafe {
                    ram_word(base, offset, ext_offset).write_volatile((1 << 29) | raw);
                }
                // SAFETY: two words per extended filter in the assigned slice.
                unsafe {
                    ram_word(base, offset, ext_offset + 4).write_volatile((1 << 30) | raw);
                }
                ext_offset += 8;
            }
        }
    }
    r.SIDFC().write(|w| {
        w.set_FLSSA((offset >> 2) as u16);
        w.set_LSS(layout.std_count as u8);
    });
    r.XIDFC().write(|w| {
        w.set_FLESA(((offset + ext_start) >> 2) as u16);
        w.set_LSE(layout.ext_count as u8);
    });
    r.XIDAM()
        .write_value(pac::peripherals::fdcan::FDCAN_XIDAM(EXT_ID_MASK));
    r.GFC().write(|w| {
        let unmatched = if config.filters.ids().is_empty() {
            0
        } else {
            2
        };
        w.set_ANFS(unmatched);
        w.set_ANFE(unmatched);
    });

    let size = if N == 64 { 7 } else { 0 };
    r.RXESC().write(|w| w.set_F0DS(size));
    r.TXESC().write(|w| w.set_TBDS(size));
    r.RXF0C().write(|w| {
        w.set_F0SA(((offset + layout.rx) >> 2) as u16);
        w.set_F0S(RX_FIFO0_ELEMS as u8);
    });
    r.RXF1C().write(|_| {});
    r.TXEFC().write(|_| {});
    r.TXBC().write(|w| {
        w.set_TBSA(((offset + layout.tx) >> 2) as u16);
        if config.tx_buffers == 1 {
            w.set_NDTB(1);
        } else {
            // FIFO mode keeps submission order, independent of identifier.
            w.set_TFQS(config.tx_buffers);
        }
    });
    r.TXBTIE()
        .write(|w| w.set_TIE(u32::MAX >> (32 - config.tx_buffers)));
}

impl<M: Mode, const N: usize> CanTx<'_, M, N> {
    fn next_slot(&self) -> Option<usize> {
        if self.count == 1 {
            return (self.regs.TXBRP().read().0 & 1 == 0).then_some(0);
        }
        let status = self.regs.TXFQS().read();
        (!status.TFQF() && status.TFFL() != 0).then(|| usize::from(status.TFQPI()))
    }

    fn load_tx(&mut self, slot: usize, frame: &WireFrame<N>) {
        let p = ram_word(
            self.msg_ram,
            self.ram_offset,
            self.tx_offset + slot * (8 + N),
        );
        // SAFETY: the hardware put index selects a free element of this
        // instance's exclusive TX region.
        unsafe { write_tx_element(p, frame) };
        self.regs.TXBAR().write_value(FDCAN_TXBAR(1 << slot));
    }
}

/// Write the TX element before handing it to hardware through TXBAR.
///
/// # Safety
/// `p` must point into CAN_SRAM at the start of a free element with `8 + N` bytes.
unsafe fn write_tx_element<const N: usize>(p: *mut u32, frame: &WireFrame<N>) {
    let (xtd, mut t0) = encode_id(frame.id());
    if xtd {
        t0 |= elem::XTD;
    }
    if frame.is_remote_frame() {
        t0 |= elem::RTR;
    }
    let mut t1 = u32::from(frame.wire_dlc()) << elem::DLC_SHIFT;
    if frame.is_fd() {
        t1 |= elem::FDF;
    }
    if frame.bit_rate_switch() {
        t1 |= elem::BRS;
    }
    #[allow(clippy::multiple_unsafe_ops_per_block)]
    // SAFETY: the hardware put index names a reserved TX element, which
    // becomes visible to the controller only after the TXBAR write.
    unsafe {
        p.write_volatile(t0);
        p.add(1).write_volatile(t1);
        if !frame.is_remote_frame() {
            for (index, chunk) in frame.data().chunks(4).enumerate() {
                let mut data = [0; 4];
                data[..chunk.len()].copy_from_slice(chunk);
                p.add(2 + index).write_volatile(u32::from_le_bytes(data));
            }
        }
    }
}

impl<const N: usize> CanTx<'_, Async, N> {
    /// Transmit a frame. A FIFO configuration returns after queueing.
    pub async fn transmit(&mut self, frame: &WireFrame<N>) -> Result<(), Error> {
        let r = self.regs;
        let slot = wait_flag(
            &self.state.tx_waker,
            || arm_tx(r),
            || check_bus(r).map(|()| self.next_slot()),
        )
        .await?;
        self.load_tx(slot, frame);
        if self.count > 1 {
            return Ok(());
        }

        let mut guard = TxCancelGuard {
            regs: r,
            armed: true,
        };
        wait_flag(
            &self.state.tx_waker,
            || arm_tx(r),
            || check_bus(r).map(|()| (r.TXBRP().read().0 & 1 == 0).then_some(())),
        )
        .await?;
        guard.armed = false;
        Ok(())
    }
}

struct TxCancelGuard {
    regs: FDCAN,
    armed: bool,
}

impl Drop for TxCancelGuard {
    fn drop(&mut self) {
        if self.armed {
            self.regs.TXBCR().write_value(FDCAN_TXBCR(1));
        }
    }
}

impl<M: Mode, const N: usize> CanRx<'_, M, N> {
    fn rx_pending(&self) -> bool {
        self.regs.RXF0S().read().F0FL() > 0 || self.regs.IR().read().RF0L()
    }

    fn drain_rx(&mut self) -> Result<WireFrame<N>, Error> {
        let r = self.regs;
        if r.IR().read().RF0L() {
            r.IR().write(|w| w.set_RF0L(true));
            return Err(Error::Overrun);
        }
        let slot = usize::from(r.RXF0S().read().F0GI());
        let p = ram_word(
            self.msg_ram,
            self.ram_offset,
            self.rx_offset + slot * (8 + N),
        );
        #[allow(clippy::multiple_unsafe_ops_per_block)]
        // SAFETY: FIFO 0's get index names a reserved RX element, kept stable
        // by the controller until the RXF0A acknowledgement.
        let (r0, r1) = unsafe { (p.read_volatile(), p.add(1).read_volatile()) };
        let fd = r1 & elem::FDF != 0;
        let remote = !fd && r0 & elem::RTR != 0;
        let dlc = ((r1 >> elem::DLC_SHIFT) & elem::DLC_MASK) as u8;
        let mut data = [0; N];
        let len = if remote {
            0
        } else {
            dlc_to_len(dlc, fd).min(N)
        };
        for (index, chunk) in data[..len].chunks_mut(4).enumerate() {
            #[allow(clippy::multiple_unsafe_ops_per_block)]
            // SAFETY: the word is in the same RX element.
            let bytes = unsafe { p.add(2 + index).read_volatile() }.to_le_bytes();
            chunk.copy_from_slice(&bytes[..chunk.len()]);
        }
        r.RXF0A().write_value(FDCAN_RXF0A(slot as u32));
        r.IR().write(|w| w.set_RF0N(true));
        Ok(WireFrame::from_wire(
            decode_id(r0, r0 & elem::XTD != 0),
            remote,
            fd,
            fd && r1 & elem::BRS != 0,
            dlc,
            data,
        ))
    }
}

impl<const N: usize> CanRx<'_, Async, N> {
    /// Await and return the next received frame.
    pub async fn receive(&mut self) -> Result<WireFrame<N>, Error> {
        let r = self.regs;
        wait_flag(
            &self.state.rx_waker,
            || {
                r.IE().modify(|w| {
                    w.set_RF0NE(true);
                    w.set_RF0LE(true);
                });
            },
            || Ok(self.rx_pending().then_some(())),
        )
        .await?;
        self.drain_rx()
    }
}

fn arm_tx(r: FDCAN) {
    // Clear a stale completion before arming. The readiness check after
    // arming sees any slot freed between the initial probe and this write.
    r.IR().write(|w| {
        w.set_TC(true);
        w.set_BO(true);
    });
    r.IE().modify(|w| {
        w.set_TCE(true);
        w.set_BOE(true);
    });
}

/// Pointer to a 32-bit word at `byte_off` inside an instance's message-RAM
/// region.
///
/// Building the pointer is safe; it is only dereferenced through the volatile
/// accessors in the halves, which carry their own reasoning.
fn ram_word(msg_ram: usize, ram_offset: usize, byte_off: usize) -> *mut u32 {
    msg_ram.wrapping_add(ram_offset + byte_off) as *mut u32
}

/// Surface a bus-off condition as an error.
fn check_bus(regs: FDCAN) -> Result<(), Error> {
    if regs.PSR().read().BO() {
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

/// Encode an identifier into `(is_extended, first_header_word)`.
fn encode_id(id: Id) -> (bool, u32) {
    match id {
        Id::Standard(s) => (false, u32::from(s.as_raw()) << STD_ID_SHIFT),
        Id::Extended(e) => (true, e.as_raw() & EXT_ID_MASK),
    }
}

/// Decode an identifier from an element's first header word.
fn decode_id(r0: u32, extended: bool) -> Id {
    if extended {
        embedded_can::ExtendedId::new(r0 & EXT_ID_MASK)
            .map(Id::Extended)
            .unwrap_or(Id::Standard(StandardId::ZERO))
    } else {
        StandardId::new(((r0 >> STD_ID_SHIFT) & 0x7FF) as u16)
            .map(Id::Standard)
            .unwrap_or(Id::Standard(StandardId::ZERO))
    }
}

impl<M: Mode, const N: usize> embedded_can::nb::Can for Can<'_, M, N> {
    type Frame = WireFrame<N>;
    type Error = Error;

    fn transmit(&mut self, frame: &WireFrame<N>) -> nb::Result<Option<WireFrame<N>>, Error> {
        check_bus(self.tx.regs)?;
        let slot = self.tx.next_slot().ok_or(nb::Error::WouldBlock)?;
        self.tx.load_tx(slot, frame);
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
    fn nominal_timing_reaches_the_exact_bit_rate() {
        // 16 quanta wherever they divide evenly.
        assert_eq!(
            nominal_timing(80_000_000, 500_000),
            Ok(NominalTiming {
                prescaler: 10,
                seg1: 12,
                seg2: 3
            })
        );
        // The STM32MP257F-DK runs FDCAN at 100 MHz, where 16 quanta would need
        // a divider of 12.5.
        assert_eq!(
            nominal_timing(100_000_000, 500_000),
            Ok(NominalTiming {
                prescaler: 10,
                seg1: 15,
                seg2: 4
            })
        );
        for clock in [40_000_000, 64_000_000, 80_000_000, 100_000_000] {
            for bitrate in [125_000, 250_000, 500_000, 1_000_000] {
                let t = nominal_timing(clock, bitrate).unwrap();
                let quanta = 1 + u32::from(t.seg1) + u32::from(t.seg2);
                assert_eq!(u32::from(t.prescaler) * quanta * bitrate, clock);
                let sample = (1 + u32::from(t.seg1)) * 100 / quanta;
                assert!((75..=85).contains(&sample), "{clock} {bitrate} {sample}");
            }
        }
    }

    #[test]
    fn unreachable_bit_rate_is_rejected() {
        let err = Err(ConfigError::BitrateOutOfRange);
        assert_eq!(nominal_timing(80_000_000, 0), err);
        // Fewer than eight quanta per bit.
        assert_eq!(nominal_timing(4_000_000, 1_000_000), err);
        // Not an exact divisor.
        assert_eq!(nominal_timing(80_000_000, 9_000), err);
        // Slower than the 9-bit prescaler reaches with 25 quanta.
        assert_eq!(nominal_timing(80_000_000, 5_000), err);
    }

    #[test]
    fn standard_id_round_trips() {
        let id = Id::Standard(StandardId::new(0x2AB).unwrap());
        let (ext, word) = encode_id(id);
        assert!(!ext);
        assert_eq!(decode_id(word, ext), id);
    }

    #[test]
    fn extended_id_round_trips() {
        let id = Id::Extended(ExtendedId::new(0x0C0F_FEE1).unwrap());
        let (ext, word) = encode_id(id);
        assert!(ext);
        assert_eq!(decode_id(word, ext), id);
    }
    #[test]
    fn default_layout_preserves_the_classic_partition() {
        let config = Config::default();
        assert_eq!(region_bytes(&config, false), REGION_BYTES);
        assert_eq!(region_bytes(&config, true), 9 * 72);
    }

    #[test]
    fn fd_ram_layout_programs_filters_and_a_32_slot_fifo() {
        let mut registers = [0u32; 0x400 / 4];
        let mut ram = [u32::MAX; CAN_SRAM_BYTES / 4];
        let hw = HwConfig {
            msg_ram_base: ram.as_mut_ptr().cast(),
            msg_ram_offset: 128,
        };
        // SAFETY: registers backs the FDCAN register block.
        let r = unsafe { FDCAN::from_ptr(registers.as_mut_ptr().cast()) };
        let ext = ExtendedId::new(0x123_4567).unwrap();
        let std = StandardId::new(0x234).unwrap();
        let config = Config {
            tx_buffers: 32,
            filters: Filters::from_ids(&[ext.into(), std.into()]).unwrap(),
            ..Config::default()
        };
        let layout = RamLayout::new(&config, 64);
        // SAFETY: ram backs the entire window, including the aligned slice.
        unsafe { configure_ram::<64>(r, hw, layout, &config) };

        assert_eq!(layout.end, 12 + 40 * 72);
        assert_eq!(r.SIDFC().read().LSS(), 1);
        assert_eq!(r.SIDFC().read().FLSSA(), 32);
        assert_eq!(r.XIDFC().read().LSE(), 1);
        assert_eq!(r.XIDFC().read().FLESA(), 33);
        assert_eq!(r.GFC().read().ANFS(), 2);
        assert_eq!(r.GFC().read().ANFE(), 2);
        assert_eq!(ram[32..35], [0x4A34_0234, 0x2123_4567, 0x4123_4567]);
        assert_eq!(r.RXF0C().read().F0SA(), 35);
        assert_eq!(r.TXBC().read().TBSA(), 35 + 8 * 18);
        assert_eq!(r.TXBC().read().NDTB(), 0);
        assert_eq!(r.TXBC().read().TFQS(), 32);
        assert!(!r.TXBC().read().TFQM());
        assert_eq!(r.RXESC().read().F0DS(), 7);
        assert_eq!(r.TXESC().read().TBDS(), 7);
        assert_eq!(r.TXBTIE().read().TIE(), u32::MAX);
        assert_eq!(ram[31], u32::MAX);
        assert_eq!(ram[32 + layout.end / 4], u32::MAX);
    }

    #[test]
    fn fd_timing_and_transmit_image_cover_all_64_bytes() {
        let mut registers = [0u32; 0x400 / 4];
        // SAFETY: registers backs the FDCAN register block.
        let r = unsafe { FDCAN::from_ptr(registers.as_mut_ptr().cast()) };
        program(
            r,
            nominal_timing(40_000_000, 500_000).unwrap(),
            Some(data_timing(40_000_000, 2_000_000).unwrap()),
            true,
        );
        assert!(r.CCCR().read().FDOE() && r.CCCR().read().BRSE());
        let nominal = r.NBTP().read();
        assert_eq!(nominal.NBRP(), 4);
        assert_eq!(nominal.NTSEG1(), 11);
        assert_eq!(nominal.NTSEG2(), 2);
        let timing = r.DBTP().read();
        let quanta = 3 + u32::from(timing.DTSEG1()) + u32::from(timing.DTSEG2());
        assert_eq!(
            40_000_000 / (quanta * (1 + u32::from(timing.DBRP()))),
            2_000_000
        );

        let mut element = [0; 18];
        let ext = ExtendedId::new(0x123_4567).unwrap();
        let bytes = core::array::from_fn::<_, 64, _>(|i| i as u8);
        let frame = FdFrame::new(ext, &bytes).unwrap();
        // SAFETY: element has two header words plus sixteen data words.
        unsafe { write_tx_element(element.as_mut_ptr(), &frame) };
        assert_eq!(element[0], (1 << 30) | ext.as_raw());
        assert_eq!(element[1], 0x003F_0000);
        assert_eq!(element[2], 0x0302_0100);
        assert_eq!(element[17], 0x3F3E_3D3C);
    }
}
