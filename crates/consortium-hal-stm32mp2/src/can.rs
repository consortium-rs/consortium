//! Classic CAN driver backed by an STM32MP2 FDCAN (Bosch M_CAN) instance.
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
//! The message RAM is the SoC's shared `CAN_SRAM` window (`0x4031_0000`, 10 KiB
//! split across the FDCAN instances). Each instance's start-address registers
//! are programmed relative to that window, so the caller partitions the window
//! by passing a distinct `msg_ram_offset` per instance. The driver lays out a
//! [`REGION_BYTES`]-byte region for that offset: an eight-element receive FIFO 0
//! followed by a single dedicated transmit buffer, both 8-byte (classic)
//! elements, with the global filter set to accept every identifier into FIFO 0.
//! The FIFO is deep enough that a burst of back-to-back frames — what a
//! segmenting transport emits for one large message — survives a receiver that
//! is not already parked in `receive`. FD frames, extra transmit buffers, and
//! hardware acceptance filters are intentionally out of scope for this first
//! cut; the element accessors leave room to add them later.

use core::cell::Cell;
use core::future::poll_fn;
use core::marker::PhantomData;
use core::task::Poll;

use critical_section::Mutex;
use embassy_embedded_hal::SetConfig;
use embassy_hal_internal::Peri;
use embassy_sync::waitqueue::AtomicWaker;
use embedded_can::{ErrorKind, Id, StandardId};
use pac::peripherals::fdcan::{FDCAN, FDCAN_IR, FDCAN_RXF0A, FDCAN_TXBAR, FDCAN_TXBCR};

use crate::hal::interrupt::typelevel::{Binding, Handler, InterruptSignal};
use crate::hal::line::Line;
use crate::mode::{Async, Blocking, Mode};
use crate::pac;

/// Receive FIFO 0 depth, in elements.
const RX_FIFO0_ELEMS: usize = 8;
/// Words per 8-byte-payload element: two header words plus two data words.
const ELEM_WORDS: usize = 4;
/// Bytes per element.
const ELEM_BYTES: usize = ELEM_WORDS * 4;
/// Local byte offset of receive FIFO 0 within this instance's region.
const RX_FIFO0_LOCAL: usize = 0;
/// Local byte offset of the transmit buffer within this instance's region.
const TX_BUF_LOCAL: usize = RX_FIFO0_ELEMS * ELEM_BYTES;

/// Bytes of message RAM one instance's layout occupies.
///
/// Callers partitioning the shared `CAN_SRAM` window must leave at least this
/// much room between the `msg_ram_offset` values they hand to [`Can::new`].
pub const REGION_BYTES: usize = TX_BUF_LOCAL + ELEM_BYTES;

/// `RXESC`/`TXESC` data-field-size code for an 8-byte payload.
const DATA_SIZE_8B: u8 = 0;

/// Element header bit positions (shared by the RX and TX element layouts).
mod elem {
    /// Remote-transmission-request flag in the first header word.
    pub const RTR: u32 = 1 << 29;
    /// Extended-identifier flag in the first header word.
    pub const XTD: u32 = 1 << 30;
    /// Data-length-code shift in the second header word.
    pub const DLC_SHIFT: u32 = 16;
    pub const DLC_MASK: u32 = 0xF;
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

/// A classic CAN frame (up to eight data bytes).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    id: Id,
    remote: bool,
    dlc: u8,
    data: [u8; 8],
}

// `embedded_can::Id` has no `defmt` support, so the identifier is written out here.
#[cfg(feature = "defmt")]
impl defmt::Format for Frame {
    fn format(&self, f: defmt::Formatter<'_>) {
        let data = &self.data[..usize::from(self.dlc.min(8))];
        match self.id {
            Id::Standard(id) => defmt::write!(
                f,
                "Frame {{ id: Standard({=u16:#05x}), remote: {}, data: {=[u8]:02x} }}",
                id.as_raw(),
                self.remote,
                data
            ),
            Id::Extended(id) => defmt::write!(
                f,
                "Frame {{ id: Extended({=u32:#010x}), remote: {}, data: {=[u8]:02x} }}",
                id.as_raw(),
                self.remote,
                data
            ),
        }
    }
}

impl embedded_can::Frame for Frame {
    fn new(id: impl Into<Id>, data: &[u8]) -> Option<Self> {
        if data.len() > 8 {
            return None;
        }
        let mut buf = [0u8; 8];
        buf[..data.len()].copy_from_slice(data);
        Some(Self {
            id: id.into(),
            remote: false,
            dlc: data.len() as u8,
            data: buf,
        })
    }

    fn new_remote(id: impl Into<Id>, dlc: usize) -> Option<Self> {
        if dlc > 8 {
            return None;
        }
        Some(Self {
            id: id.into(),
            remote: true,
            dlc: dlc as u8,
            data: [0u8; 8],
        })
    }

    fn is_extended(&self) -> bool {
        matches!(self.id, Id::Extended(_))
    }

    fn is_remote_frame(&self) -> bool {
        self.remote
    }

    fn id(&self) -> Id {
        self.id
    }

    fn dlc(&self) -> usize {
        self.dlc as usize
    }

    fn data(&self) -> &[u8] {
        &self.data[..self.dlc as usize]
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
    /// fixed 16-quantum bit time and the 9-bit prescaler.
    BitrateOutOfRange,
}

impl core::fmt::Display for ConfigError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Self::NotGranted(error) => return write!(f, "claim refused: {error}"),
            Self::BitrateOutOfRange => "CAN bit rate out of range",
        })
    }
}

impl core::error::Error for ConfigError {}

/// Compute `NBTP.NBRP` for a target nominal bit rate.
///
/// The driver uses a fixed 16-quantum bit time (`SYNC 1 + NTSEG1 12 + NTSEG2
/// 3`), so `NBRP = f_can / (16 * bitrate) - 1`. Sample point sits at 13/16 ≈
/// 81%. A rate the 9-bit field cannot reach is an error rather than a clamp: a
/// node off the bus rate disturbs every other node.
const fn nbrp(clock_hz: u32, bitrate: u32) -> Result<u16, ConfigError> {
    if bitrate == 0 {
        return Err(ConfigError::BitrateOutOfRange);
    }
    let div = clock_hz as u64 / (bitrate as u64 * 16);
    if div < 1 || div > 512 {
        Err(ConfigError::BitrateOutOfRange)
    } else {
        Ok((div - 1) as u16)
    }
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
            if ie.RF0NE() && ir.RF0N() {
                w.set_RF0NE(false);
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
}

impl Default for Config {
    fn default() -> Self {
        Self {
            bitrate: 500_000,
            loopback: false,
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
/// Drives the dedicated transmit buffer and parks on the instance's transmit
/// waker, so it can run concurrently with a [`CanRx`] for the same instance.
pub struct CanTx<'d, M: Mode> {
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
pub struct CanRx<'d, M: Mode> {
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
impl<M: Mode> Drop for CanTx<'_, M> {
    fn drop(&mut self) {
        self.state.release_half(self.regs);
    }
}

/// As for [`CanTx`].
impl<M: Mode> Drop for CanRx<'_, M> {
    fn drop(&mut self) {
        self.state.release_half(self.regs);
    }
}

/// Classic CAN controller over one FDCAN instance, borrowed for `'d`.
///
/// `M` is [`Blocking`] or [`Async`]; see the [module docs](self).
pub struct Can<'d, M: Mode> {
    tx: CanTx<'d, M>,
    rx: CanRx<'d, M>,
    clock_hz: u32,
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
    /// base and offset in `hw` must describe a region of at least [`REGION_BYTES`]
    /// reserved for this instance for `'d`.
    pub unsafe fn new_blocking_raw<T: Instance>(
        peri: Peri<'d, T>,
        hw: HwConfig,
        clock_hz: u32,
        config: Config,
    ) -> Result<Self, ConfigError> {
        // SAFETY: forwarded from the caller.
        unsafe { Self::new_inner(peri, hw.msg_ram_base, hw.msg_ram_offset, clock_hz, config) }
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
        let can =
            unsafe { Self::new_inner(peri, hw.msg_ram_base, hw.msg_ram_offset, clock_hz, config)? };
        // SAFETY: `_irqs` proves the line's vector calls `InterruptHandler<T>`,
        // and `new_inner` cleared every interrupt enable.
        unsafe { T::state().enable_interrupt(T::LINE) };
        Ok(can)
    }
}

impl<'d, M: Mode> Can<'d, M> {
    /// # Safety
    ///
    /// As for [`Can::new_blocking_raw`].
    unsafe fn new_inner<T: Instance>(
        peri: Peri<'d, T>,
        msg_ram_base: *mut (),
        msg_ram_offset: usize,
        clock_hz: u32,
        config: Config,
    ) -> Result<Self, ConfigError> {
        let prescaler = nbrp(clock_hz, config.bitrate)?;
        let claim = crate::claim::enable::<T>().map_err(ConfigError::NotGranted)?;
        // Owning the singleton for `'d` is what makes exclusive register
        // access safe; it is consumed here and handed back when `'d` ends.
        let _ = peri;
        let r = T::regs();
        let state = T::state();
        state.prepare(r);
        let this = Self {
            tx: CanTx {
                regs: r,
                state,
                msg_ram: msg_ram_base as usize,
                ram_offset: msg_ram_offset,
                _claim: claim.duplicate(),
                _phantom: PhantomData,
            },
            rx: CanRx {
                regs: r,
                state,
                msg_ram: msg_ram_base as usize,
                ram_offset: msg_ram_offset,
                _claim: claim,
                _phantom: PhantomData,
            },
            clock_hz,
        };

        // Request initialization and enable configuration changes.
        enter_init(r);
        r.IE().write(|_| {});
        program(r, prescaler, config.loopback);

        // Accept every identifier into FIFO 0; no hardware filter elements.
        r.SIDFC().modify(|w| w.set_LSS(0));
        r.XIDFC().modify(|w| w.set_LSE(0));
        r.GFC().write(|w| {
            w.set_ANFS(0);
            w.set_ANFE(0);
            w.set_RRFS(false);
            w.set_RRFE(false);
        });

        // 8-byte payload elements for FIFO 0 and the transmit buffer.
        r.RXESC().modify(|w| w.set_F0DS(DATA_SIZE_8B));
        r.TXESC().modify(|w| w.set_TBDS(DATA_SIZE_8B));
        r.RXF0C().write(|w| {
            w.set_F0SA(((msg_ram_offset + RX_FIFO0_LOCAL) >> 2) as u16);
            w.set_F0S(RX_FIFO0_ELEMS as u8);
            w.set_F0WM(0);
        });
        r.TXBC().write(|w| {
            w.set_TBSA(((msg_ram_offset + TX_BUF_LOCAL) >> 2) as u16);
            w.set_NDTB(1);
            w.set_TFQS(0);
        });

        // Route all interrupts to line 0 (`ILS` reset default) and enable it.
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
    pub fn split(self) -> (CanTx<'d, M>, CanRx<'d, M>) {
        (self.tx, self.rx)
    }
}

impl Can<'_, Async> {
    /// Transmit `frame`, awaiting completion of the transfer.
    pub async fn transmit(&mut self, frame: &Frame) -> Result<(), Error> {
        self.tx.transmit(frame).await
    }

    /// Await and return the next received frame.
    pub async fn receive(&mut self) -> Result<Frame, Error> {
        self.rx.receive().await
    }
}

/// Reprograms the bit rate and loopback between transfers, in
/// initialization mode. On error nothing changes.
impl<M: Mode> SetConfig for Can<'_, M> {
    type Config = Config;
    type ConfigError = ConfigError;

    fn set_config(&mut self, config: &Config) -> Result<(), ConfigError> {
        let prescaler = nbrp(self.clock_hz, config.bitrate)?;
        let r = self.tx.regs;
        enter_init(r);
        program(r, prescaler, config.loopback);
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
fn program(r: FDCAN, prescaler: u16, loopback: bool) {
    r.CCCR().modify(|w| {
        // Classic CAN only: no FD, no bit-rate switching.
        w.set_FDOE(false);
        w.set_BRSE(false);
        w.set_TEST(loopback);
        w.set_MON(loopback);
    });
    if loopback {
        r.TEST().modify(|w| w.set_LBCK(true));
    }
    // Nominal bit timing: fixed 16-quantum bit, ~81% sample point.
    r.NBTP().write(|w| {
        w.set_NBRP(prescaler);
        w.set_NTSEG1(11);
        w.set_NTSEG2(2);
        w.set_NSJW(2);
    });
}

impl<M: Mode> CanTx<'_, M> {
    /// True while the transmit buffer still has a pending request.
    fn tx_busy(&self) -> bool {
        self.regs.TXBRP().read().0 & 1 != 0
    }

    /// Load `frame` into the transmit buffer and request transmission.
    fn load_tx(&mut self, frame: &Frame) {
        let (xtd, id_word) = encode_id(frame.id);
        let mut t0 = id_word;
        if xtd {
            t0 |= elem::XTD;
        }
        if frame.remote {
            t0 |= elem::RTR;
        }
        let t1 = (u32::from(frame.dlc) & elem::DLC_MASK) << elem::DLC_SHIFT;
        let w0 = u32::from_le_bytes([frame.data[0], frame.data[1], frame.data[2], frame.data[3]]);
        let w1 = u32::from_le_bytes([frame.data[4], frame.data[5], frame.data[6], frame.data[7]]);
        let p = ram_word(self.msg_ram, self.ram_offset, TX_BUF_LOCAL);
        // SAFETY: `p` is header word T0 of this instance's transmit buffer
        // element within the reserved message-RAM region.
        unsafe { p.write_volatile(t0) };
        // SAFETY: header word T1, one word after T0 in the same element.
        unsafe { p.wrapping_add(1).write_volatile(t1) };
        // SAFETY: data word 0, two words after T0 in the same element.
        unsafe { p.wrapping_add(2).write_volatile(w0) };
        // SAFETY: data word 1, three words after T0 in the same element.
        unsafe { p.wrapping_add(3).write_volatile(w1) };
        // Request transmission of buffer 0.
        self.regs.TXBAR().write_value(FDCAN_TXBAR(1));
    }
}

impl CanTx<'_, Async> {
    /// Transmit `frame`, awaiting completion of the transfer.
    pub async fn transmit(&mut self, frame: &Frame) -> Result<(), Error> {
        check_bus(self.regs)?;
        // Wait for the transmit buffer to be free.
        wait_flag(
            &self.state.tx_waker,
            self.regs,
            |r| r.IE().modify(|w| w.set_TCE(true)),
            || (!self.tx_busy()).then_some(Ok(())),
        )
        .await?;
        self.load_tx(frame);
        // A frame no node acknowledges is retransmitted forever and would hold
        // the buffer against every later `transmit`; withdraw it if this future
        // is dropped before it completes.
        let guard = TxCancelGuard {
            regs: self.regs,
            armed: true,
        };
        // Await transmission completion.
        wait_flag(
            &self.state.tx_waker,
            self.regs,
            |r| r.IE().modify(|w| w.set_TCE(true)),
            || (!self.tx_busy()).then_some(Ok(())),
        )
        .await?;
        guard.defuse();
        self.regs.IR().write_value(ir_tc());
        Ok(())
    }
}

/// Requests cancellation of transmit buffer 0 when dropped unless
/// [`defuse`](Self::defuse)d. `TXBRP` clears once the controller has withdrawn
/// the frame (or finished sending it), which is what the next `transmit` waits
/// on.
struct TxCancelGuard {
    regs: FDCAN,
    armed: bool,
}

impl TxCancelGuard {
    /// The frame was sent; nothing to cancel.
    fn defuse(mut self) {
        self.armed = false;
    }
}

impl Drop for TxCancelGuard {
    fn drop(&mut self) {
        if self.armed {
            self.regs.TXBCR().write_value(FDCAN_TXBCR(1));
        }
    }
}

impl<M: Mode> CanRx<'_, M> {
    /// True while receive FIFO 0 holds at least one frame.
    fn rx_pending(&self) -> bool {
        self.regs.RXF0S().read().F0FL() > 0
    }

    /// Read the oldest frame from receive FIFO 0 and acknowledge it.
    fn drain_rx(&mut self) -> Result<Frame, Error> {
        let status = self.regs.RXF0S().read();
        let overrun = status.RF0L();
        let gi = status.F0GI() as usize;
        let p = ram_word(
            self.msg_ram,
            self.ram_offset,
            RX_FIFO0_LOCAL + gi * ELEM_BYTES,
        );
        // SAFETY: `p` is header word R0 of FIFO 0 element `gi` within the
        // reserved message-RAM region (`gi < F0S`).
        let r0 = unsafe { p.read_volatile() };
        // SAFETY: header word R1, one word after R0 in the same element.
        let r1 = unsafe { p.wrapping_add(1).read_volatile() };
        // SAFETY: data word 0, two words after R0 in the same element.
        let w0 = unsafe { p.wrapping_add(2).read_volatile() };
        // SAFETY: data word 1, three words after R0 in the same element.
        let w1 = unsafe { p.wrapping_add(3).read_volatile() };
        // Acknowledge the element so the FIFO advances.
        self.regs.RXF0A().write_value(FDCAN_RXF0A(gi as u32 & 0x3F));

        if overrun {
            return Err(Error::Overrun);
        }
        let extended = r0 & elem::XTD != 0;
        let remote = r0 & elem::RTR != 0;
        let dlc = ((r1 >> elem::DLC_SHIFT) & elem::DLC_MASK).min(8) as u8;
        let mut data = [0u8; 8];
        data[..4].copy_from_slice(&w0.to_le_bytes());
        data[4..].copy_from_slice(&w1.to_le_bytes());
        Ok(Frame {
            id: decode_id(r0, extended),
            remote,
            dlc,
            data,
        })
    }
}

impl CanRx<'_, Async> {
    /// Await and return the next received frame.
    pub async fn receive(&mut self) -> Result<Frame, Error> {
        wait_flag(
            &self.state.rx_waker,
            self.regs,
            |r| r.IE().modify(|w| w.set_RF0NE(true)),
            || self.rx_pending().then_some(Ok(())),
        )
        .await?;
        let frame = self.drain_rx();
        self.regs.IR().write_value(ir_rf0n());
        frame
    }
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

/// Park on `waker` until `ready` reports a result, arming the interrupt source
/// `arm` selects each time the future is polled to `Pending`.
///
/// `ready` is re-checked after registering the waker: the interrupt can fire in
/// the window between the first check and the registration, and a level that is
/// already asserted would otherwise never wake anyone.
async fn wait_flag(
    waker: &AtomicWaker,
    regs: FDCAN,
    arm: fn(&FDCAN),
    ready: impl Fn() -> Option<Result<(), Error>>,
) -> Result<(), Error> {
    poll_fn(|cx| {
        if let Some(res) = ready() {
            return Poll::Ready(res);
        }
        waker.register(cx.waker());
        critical_section::with(|_| arm(&regs));
        if let Some(res) = ready() {
            return Poll::Ready(res);
        }
        Poll::Pending
    })
    .await
}

// SAFETY: the message-RAM pointer names a fixed MMIO-like region exclusively
// owned by this instance; `CanTx` carries no thread-local state, so it is safe
// to move across execution contexts like the other single-owner peripheral
// drivers.
unsafe impl<M: Mode> Send for CanTx<'_, M> {}

// SAFETY: as `CanTx`, for the disjoint receive-FIFO region.
unsafe impl<M: Mode> Send for CanRx<'_, M> {}

/// `IR` value that clears only the transmission-complete flag (write-1-to-clear).
fn ir_tc() -> FDCAN_IR {
    let mut v = FDCAN_IR(0);
    v.set_TC(true);
    v
}

/// `IR` value that clears only the FIFO-0-new-message flag (write-1-to-clear).
fn ir_rf0n() -> FDCAN_IR {
    let mut v = FDCAN_IR(0);
    v.set_RF0N(true);
    v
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

impl<M: Mode> embedded_can::nb::Can for Can<'_, M> {
    type Frame = Frame;
    type Error = Error;

    fn transmit(&mut self, frame: &Frame) -> nb::Result<Option<Frame>, Error> {
        check_bus(self.tx.regs)?;
        if self.tx.tx_busy() {
            return Err(nb::Error::WouldBlock);
        }
        self.tx.load_tx(frame);
        Ok(None)
    }

    fn receive(&mut self) -> nb::Result<Frame, Error> {
        if !self.rx.rx_pending() {
            return Err(nb::Error::WouldBlock);
        }
        let frame = self.rx.drain_rx().map_err(nb::Error::Other)?;
        self.rx.regs.IR().write_value(ir_rf0n());
        Ok(frame)
    }
}

// The kernel's frame-link seam, implemented on the halves directly so a wired
// transport (`consortium-ipc-transport-fdcan`) takes them with no adapter.

impl crate::hal::bus::can::CanErrorType for CanTx<'_, Async> {
    type Error = Error;
}

impl crate::hal::bus::can::CanTx for CanTx<'_, Async> {
    type Frame = Frame;

    async fn transmit(&mut self, frame: &Frame) -> Result<(), Error> {
        CanTx::transmit(self, frame).await
    }
}

impl crate::hal::bus::can::CanErrorType for CanRx<'_, Async> {
    type Error = Error;
}

impl crate::hal::bus::can::CanRx for CanRx<'_, Async> {
    type Frame = Frame;

    async fn receive(&mut self) -> Result<Frame, Error> {
        CanRx::receive(self).await
    }
}

#[cfg(test)]
mod tests {
    use super::{ConfigError, decode_id, encode_id, nbrp};
    use embedded_can::{ExtendedId, Id, StandardId};

    #[test]
    fn nbrp_matches_bit_rate() {
        // 80 MHz / (16 * 500 kbit) = 10 => NBRP 9.
        assert_eq!(nbrp(80_000_000, 500_000), Ok(9));
    }

    #[test]
    fn unreachable_bit_rate_is_rejected() {
        let err = Err(ConfigError::BitrateOutOfRange);
        assert_eq!(nbrp(80_000_000, 0), err);
        // Faster than one quantum per clock.
        assert_eq!(nbrp(8_000_000, 1_000_000), err);
        // Slower than the 9-bit prescaler reaches: 80 MHz / (16 * 512).
        assert_eq!(nbrp(80_000_000, 9_000), err);
        assert_eq!(nbrp(80_000_000, 10_000), Ok(499));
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
}
