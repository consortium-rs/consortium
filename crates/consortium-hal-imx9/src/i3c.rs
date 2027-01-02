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

//! I3C controller driver for the NXP I3C block used by i.MX 9.
//!
//! The controller engine follows Embassy MCXA's NXP I3C implementation. It
//! supports controller-mode I3C SDR and legacy I2C private transfers, repeated
//! starts, broadcast CCCs, and dynamic address assignment.
//!
//! Select an instance by handing its peripheral singleton to a constructor.
//! [`I3c::new_blocking`] needs nothing else and gives an `I3c<'d, Blocking>`
//! with the blocking transfers. [`I3c::new`] also takes the binding that
//! proves the instance's vector reaches [`InterruptHandler`], and gives an
//! `I3c<'d, Async>` that adds the async ones:
//!
//! ```ignore
//! consortium_hal_imx9::bind_interrupts!(struct Irqs {
//!     I3C1 => i3c::InterruptHandler<peripherals::I3C1>;
//! });
//!
//! let p = consortium_hal_imx9::init();
//! let hw = i3c::HwConfig { clock_hz: 24_000_000, push_pull_hz: 4_000_000, i2c_hz: 400_000 };
//! // SAFETY: The clock and bus rates match this instance's platform setup.
//! let mut i3c = unsafe { I3c::new_raw(p.I3C1, Irqs, hw, i3c::Config::default()) }?;
//! i3c.write(0x30, &[0x00], i3c::BusMode::I3cSdr).await?;
//! ```
//!
//! The async constructor enables the instance's `irq` line, and dropping the
//! driver disables the controller and that line again. The `wakeup` line is
//! not serviced. A driver borrows its singleton for `'d`, so
//! `I3c::new_blocking(p.I3C1.reborrow(), …)` hands the instance back when the
//! driver goes out of scope. [`SetConfig`] changes the open-drain rate and
//! timeout of a live driver.
//!
//! Every blocking wait is bounded by [`Config::timeout`] and fails with
//! [`Error::Timeout`] if the bus stalls.

use core::future::poll_fn;
use core::marker::PhantomData;
use core::task::Poll;

use embassy_embedded_hal::SetConfig;
use embassy_hal_internal::Peri;
use embassy_sync::waitqueue::AtomicWaker;
use pac::peripherals::i3c::{I3C, I3C_MWDATAB, I3C_MWDATABE};

use crate::hal::interrupt::typelevel::{Binding, Handler, InterruptSignal};
use crate::hal::line::Line;
use crate::hal::timeout::Timeout;
use crate::mode::{Async, Blocking};
use crate::pac;

const REQUEST_START: u8 = 1;
const REQUEST_STOP: u8 = 2;
const REQUEST_DAA: u8 = 4;
const TYPE_I3C: u8 = 0;
const TYPE_I2C: u8 = 1;
const MASTER_ON: u8 = 1;
const MAX_READ_CHUNK: usize = 256;

/// Protocol used for a private transfer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum BusMode {
    /// I3C single-data-rate transfer to a dynamic address.
    #[default]
    I3cSdr,
    /// Legacy I2C transfer to a static address.
    I2c,
}

impl BusMode {
    const fn type_bits(self) -> u8 {
        match self {
            Self::I3cSdr => TYPE_I3C,
            Self::I2c => TYPE_I2C,
        }
    }
}

/// One operation in a repeated-start transaction.
pub enum Operation<'a> {
    /// Read into the supplied buffer.
    Read(&'a mut [u8]),
    /// Write the supplied bytes.
    Write(&'a [u8]),
}

/// Information returned by dynamic address assignment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct DeviceInfo {
    /// 15-bit MIPI manufacturer identifier.
    pub manufacturer_id: u16,
    /// PID bit 32 distinguishes a random value from a fixed part identifier.
    pub random_pid: bool,
    /// 32-bit part number portion of the provisional ID.
    pub part_number: u32,
    /// Bus Characteristics Register.
    pub bcr: u8,
    /// Device Characteristics Register.
    pub dcr: u8,
    /// Assigned dynamic address.
    pub dynamic_address: u8,
}

impl DeviceInfo {
    /// The complete 48-bit provisional ID returned by ENTDAA.
    pub const fn pid(self) -> u64 {
        ((self.manufacturer_id as u64) << 33)
            | ((self.random_pid as u64) << 32)
            | self.part_number as u64
    }
}

consortium_hal::__i3c_device!();

/// I3C setup error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[non_exhaustive]
pub enum ConfigError {
    /// Platform clock claim refused.
    NotGranted(crate::claim::ClaimError),
    /// A requested frequency is zero or cannot fit the hardware dividers.
    InvalidFrequency,
}

/// I3C transfer error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[non_exhaustive]
pub enum Error {
    /// A target did not acknowledge.
    Nack,
    /// Transmit underrun.
    Underrun,
    /// A write was aborted.
    WriteAbort,
    /// A target terminated a transfer.
    Terminated,
    /// FIFO over-read or overwrite.
    Fifo,
    /// A malformed message or invalid controller request.
    Protocol,
    /// The hardware timeout expired, or a blocking wait ran out of its
    /// [`Timeout`] budget.
    Timeout,
    /// Address or buffer arguments are invalid.
    InvalidArgument,
}

/// Platform-owned hardware configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct HwConfig {
    pub clock_hz: u32,
    pub push_pull_hz: u32,
    pub i2c_hz: u32,
}

/// Controller bus configuration, applied by the constructors and by
/// [`SetConfig::set_config`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[non_exhaustive]
pub struct Config {
    /// I3C open-drain SCL frequency.
    pub open_drain_hz: u32,
    /// Poll budget of every blocking wait (one FIFO slot, one byte, a control
    /// request, message completion).
    pub timeout: Timeout,
}

impl Default for Config {
    /// 1 MHz open-drain and [`Timeout::DEFAULT`].
    fn default() -> Self {
        Self {
            open_drain_hz: 1_000_000,
            timeout: Timeout::DEFAULT,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Baud {
    pp: u8,
    od: u8,
    i2c: u8,
}

fn baud(hw: HwConfig, config: &Config) -> Result<Baud, ConfigError> {
    let clock_hz = hw.clock_hz;
    if clock_hz == 0
        || hw.push_pull_hz == 0
        || config.open_drain_hz == 0
        || hw.i2c_hz == 0
        || hw.push_pull_hz > clock_hz / 2
    {
        return Err(ConfigError::InvalidFrequency);
    }

    // NXP: push-pull frequency is fclk / (2 * (PPBAUD + 1)).
    let pp_div = clock_hz.div_ceil(hw.push_pull_hz.saturating_mul(2));
    if !(1..=16).contains(&pp_div) {
        return Err(ConfigError::InvalidFrequency);
    }
    let pp = pp_div - 1;
    let actual_pp = clock_hz / (2 * (pp + 1));
    if config.open_drain_hz > actual_pp {
        return Err(ConfigError::InvalidFrequency);
    }

    // Use high-speed open-drain mode, matching Embassy MCXA: OD frequency is
    // 2 * PP / (ODBAUD + 2).
    let od_div = actual_pp
        .saturating_mul(2)
        .div_ceil(config.open_drain_hz)
        .max(2);
    if od_div > 257 {
        return Err(ConfigError::InvalidFrequency);
    }
    let od = od_div - 2;

    // The I2C divider is a four-bit multiplier on the OD timing. Select the
    // first value that does not exceed the requested rate.
    let od_rate = actual_pp.saturating_mul(2) / od_div;
    if hw.i2c_hz > od_rate {
        return Err(ConfigError::InvalidFrequency);
    }
    let i2c_div = od_rate.div_ceil(hw.i2c_hz).clamp(1, 16);

    Ok(Baud {
        pp: pp as u8,
        od: od as u8,
        i2c: (i2c_div - 1) as u8,
    })
}

/// Per-instance interrupt state.
pub struct State {
    waker: AtomicWaker,
}

impl State {
    /// Create state suitable for a `static`.
    pub(crate) const fn new() -> Self {
        Self {
            waker: AtomicWaker::new(),
        }
    }

    /// Mask asserted controller interrupts and wake the pending async transfer.
    fn on_interrupt(&self, r: I3C) {
        let pending = r.MINTMASKED().read().0;
        if pending != 0 {
            r.MINTCLR()
                .write_value(pac::peripherals::i3c::I3C_MINTCLR(pending));
            self.waker.wake();
        }
    }
}

/// Crate-internal half of [`Instance`]: visible to the generated bindings that
/// implement it, sealed against downstream crates.
pub(crate) trait SealedInstance: crate::claim::Clocked {
    /// This instance's register block, at its database-resolved base.
    fn regs() -> I3C;
    /// This instance's dedicated interrupt state.
    fn state() -> &'static State;
}

::consortium_hal::lines! {
    /// Interrupt lines of an I3C instance.
    pub struct Lines {
        /// This instance's interrupt line.
        irq,
        /// Wake-up after double synchronisation (`I3Cn_WAKEUP` on i.MX 93,
        /// `I3Cn_RAW_IRQ_GLUE` on i.MX 952).
        wakeup,
    }
}

/// An I3C instance the [`I3c`] driver can drive.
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
macro_rules! impl_i3c {
    ($instance:ident, $base:expr, $lines:tt) => {
        ::consortium_hal::impl_signals!(crate, i3c, $instance, $lines);

        crate::claim::clocked!($instance);

        impl crate::i3c::SealedInstance for crate::peripherals::$instance {
            #[inline]
            fn regs() -> crate::pac::peripherals::i3c::I3C {
                // SAFETY: `$base` is this instance's base as extracted from the
                // chip database, and the singleton this impl is keyed to can be
                // held by only one driver at a time.
                unsafe { crate::pac::peripherals::i3c::I3C::from_ptr($base as *mut ()) }
            }

            #[inline]
            fn state() -> &'static crate::i3c::State {
                static STATE: crate::i3c::State = crate::i3c::State::new();
                &STATE
            }
        }

        impl ::consortium_hal::Instance for crate::peripherals::$instance {
            type Hw = crate::i3c::HwConfig;
        }

        impl crate::i3c::Instance for crate::peripherals::$instance {
            const LINES: crate::i3c::Lines =
                ::consortium_hal::lines_value!(crate::i3c::Lines $lines);
        }
    };
}
pub(crate) use impl_i3c;

crate::dma::dma_trait!(
    /// A DMA channel that can serve `T`'s I3C (to-bus/from-bus) transmit request.
    TxDma
);
crate::dma::dma_trait!(
    /// A DMA channel that can serve `T`'s I3C (to-bus/from-bus) receive request.
    RxDma
);

/// The interrupt handler of instance `T`, for [`bind_interrupts!`](crate::bind_interrupts).
///
/// It clears the enable of every controller source that is both enabled and
/// asserted (`MINTMASKED`) and wakes the waiting transfer. A call with nothing
/// of its own pending, such as one on a [`Blocking`] driver, which enables
/// none, does nothing.
pub struct InterruptHandler<T: Instance> {
    _instance: PhantomData<T>,
}

impl<T: Instance + InterruptSignal<signal::irq>> Handler<T::Interrupt> for InterruptHandler<T> {
    unsafe fn on_interrupt() {
        T::state().on_interrupt(T::regs());
    }
}

/// Controller over one i.MX9 I3C instance, borrowed for `'d`.
///
/// `M` is [`Blocking`] or [`Async`]; see the [module docs](self).
pub struct I3c<'d, M: crate::mode::Mode> {
    _claim: crate::claim::Claim,
    regs: I3C,
    state: &'static State,
    hw: HwConfig,
    timeout: Timeout,
    /// The line [`I3c::new`] enabled, which [`Drop`] disables. `None` for a
    /// [`Blocking`] driver.
    line: Option<Line>,
    _phantom: PhantomData<(&'d mut (), M)>,
}

impl<'d> I3c<'d, Blocking> {
    /// Configure an instance as a polling controller.
    ///
    /// `hw` supplies the instance's functional clock; the platform must leave
    /// the instance clocked and pinned out. Nothing is touched if `config` does
    /// not fit the dividers.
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
    /// The platform must grant access and apply the pins and clocks described by
    /// this instance's configuration.
    pub unsafe fn new_blocking_raw<T: Instance>(
        peri: Peri<'d, T>,
        hw: HwConfig,
        config: Config,
    ) -> Result<Self, ConfigError> {
        Self::new_inner(peri, hw, config, None)
    }
}

impl<'d> I3c<'d, Async> {
    /// Configure an instance as an interrupt-driven controller, and enable its
    /// `irq` line.
    ///
    /// `_irqs` is the [`bind_interrupts!`](crate::bind_interrupts) struct that
    /// routes the instance's line to [`InterruptHandler<T>`]. Otherwise as
    /// [`I3c::new_blocking`].
    ///
    /// ```compile_fail,E0277
    /// use consortium_hal_imx9::i3c::{self, Config, I3c};
    /// use consortium_hal_imx9::peripherals::{I3C1, I3C2};
    /// use consortium_hal_imx9::{Peri, bind_interrupts};
    ///
    /// bind_interrupts!(struct Irqs {
    ///     I3C2 => i3c::InterruptHandler<I3C2>;
    /// });
    ///
    /// fn new(peri: Peri<'static, I3C1>) {
    ///     let hw = consortium_hal_imx9::i3c::HwConfig { clock_hz: 24_000_000, push_pull_hz: 4_000_000, i2c_hz: 400_000 };
    ///     // SAFETY: These are the fixture’s kernel and bus rates.
    ///     let _ = unsafe { I3c::new_raw(peri, Irqs, hw, Config::default()) };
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
    /// The platform must grant access and apply the pins and clocks described by
    /// this instance's configuration.
    pub unsafe fn new_raw<T: Instance + InterruptSignal<signal::irq>>(
        peri: Peri<'d, T>,
        _irqs: impl Binding<T::Interrupt, InterruptHandler<T>>,
        hw: HwConfig,
        config: Config,
    ) -> Result<Self, ConfigError> {
        let i3c = Self::new_inner(peri, hw, config, Some(T::LINE))?;
        // SAFETY: `_irqs` proves the line's vector calls `InterruptHandler<T>`,
        // and `new_inner` cleared every controller interrupt enable.
        unsafe { crate::interrupt::enable_line(T::LINE) };
        Ok(i3c)
    }
}

impl<'d, M: crate::mode::Mode> I3c<'d, M> {
    fn new_inner<T: Instance>(
        peri: Peri<'d, T>,
        hw: HwConfig,
        config: Config,
        line: Option<Line>,
    ) -> Result<Self, ConfigError> {
        let b = baud(hw, &config)?;
        // Owning the singleton for `'d` is what makes exclusive register
        // access safe; it is consumed here and handed back when `'d` ends.
        let _ = peri;
        // On i.MX 93 Linux closes the gate of every peripheral no kernel
        // driver claims; the first register access would BusFault without this.
        let claim = crate::claim::enable::<T>().map_err(ConfigError::NotGranted)?;
        let regs = T::regs();

        regs.MCONFIG().write(|w| w.set_MSTENA(0));
        regs.MINTCLR()
            .write_value(pac::peripherals::i3c::I3C_MINTCLR(u32::MAX));
        regs.MDATACTRL().write(|w| {
            w.set_FLUSHTB(true);
            w.set_FLUSHFB(true);
            w.set_UNLOCK(true);
            w.set_TXTRIG(0);
            w.set_RXTRIG(0);
        });
        program(regs, b);
        Ok(Self {
            _claim: claim,
            regs,
            state: T::state(),
            hw,
            timeout: config.timeout,
            line,
            _phantom: PhantomData,
        })
    }

    /// Spin until `ready` yields a value, surfacing any error first.
    fn wait_blocking<T>(&self, mut ready: impl FnMut(&I3C) -> Option<T>) -> Result<T, Error> {
        let mut deadline = self.timeout.start();
        loop {
            self.check_error()?;
            if let Some(value) = ready(&self.regs) {
                return Ok(value);
            }
            deadline.tick().map_err(|_| Error::Timeout)?;
        }
    }

    fn clear_status(&self) {
        self.regs
            .MSTATUS()
            .write_value(pac::peripherals::i3c::I3C_MSTATUS(
                (1 << 8) | (1 << 9) | (1 << 10) | (1 << 15),
            ));
        self.regs
            .MERRWARN()
            .write_value(pac::peripherals::i3c::I3C_MERRWARN(u32::MAX));
    }

    fn check_error(&self) -> Result<(), Error> {
        let e = self.regs.MERRWARN().read();
        if e.NACK() {
            return Err(Error::Nack);
        }
        if e.URUN() {
            return Err(Error::Underrun);
        }
        if e.WRABT() {
            return Err(Error::WriteAbort);
        }
        if e.TERM() {
            return Err(Error::Terminated);
        }
        if e.OREAD() || e.OWRITE() {
            return Err(Error::Fifo);
        }
        if e.MSGERR() || e.INVREQ() || e.HPAR() || e.HCRC() {
            return Err(Error::Protocol);
        }
        if e.TIMEOUT() {
            return Err(Error::Timeout);
        }
        Ok(())
    }

    fn start(&self, address: u8, read: bool, len: usize, mode: BusMode) -> Result<(), Error> {
        if address >= 0x80 || len > MAX_READ_CHUNK {
            return Err(Error::InvalidArgument);
        }
        self.regs.MCTRL().write(|w| {
            w.set_REQUEST(REQUEST_START);
            w.set_TYPE(mode.type_bits());
            w.set_DIR(read);
            w.set_ADDR(address);
            // Zero encodes 256 bytes for reads.
            w.set_RDTERM((len & 0xff) as u8);
        });
        self.wait_control()
    }

    fn wait_control(&self) -> Result<(), Error> {
        self.wait_blocking(|r| r.MSTATUS().read().MCTRLDONE().then_some(()))?;
        self.regs.MSTATUS().write(|w| w.set_MCTRLDONE(true));
        Ok(())
    }

    fn wait_tx(&self) -> Result<(), Error> {
        self.wait_blocking(|r| r.MSTATUS().read().TXNOTFULL().then_some(()))
    }

    fn wait_rx(&self) -> Result<u8, Error> {
        self.wait_blocking(|r| {
            r.MSTATUS()
                .read()
                .RXPEND()
                .then(|| r.MRDATAB().read().VALUE())
        })
    }

    fn wait_complete(&self) -> Result<(), Error> {
        self.wait_blocking(|r| r.MSTATUS().read().COMPLETE().then_some(()))?;
        self.regs.MSTATUS().write(|w| w.set_COMPLETE(true));
        Ok(())
    }

    fn stop(&self, mode: BusMode) -> Result<(), Error> {
        self.regs
            .MCONFIG()
            .modify(|w| w.set_ODSTOP(mode == BusMode::I2c));
        self.regs.MCTRL().write(|w| {
            w.set_REQUEST(REQUEST_STOP);
            w.set_TYPE(mode.type_bits());
        });
        self.wait_control()
    }

    fn write_part(&self, address: u8, bytes: &[u8], mode: BusMode) -> Result<(), Error> {
        self.start(address, false, 0, mode)?;
        if let Some((last, rest)) = bytes.split_last() {
            for &byte in rest {
                self.wait_tx()?;
                self.regs
                    .MWDATAB()
                    .write_value(I3C_MWDATAB(u32::from(byte)));
            }
            self.wait_tx()?;
            self.regs
                .MWDATABE()
                .write_value(I3C_MWDATABE(u32::from(*last)));
            self.wait_complete()?;
        }
        Ok(())
    }

    fn read_part(&self, address: u8, bytes: &mut [u8], mode: BusMode) -> Result<(), Error> {
        if bytes.is_empty() {
            return Err(Error::InvalidArgument);
        }
        for chunk in bytes.chunks_mut(MAX_READ_CHUNK) {
            self.start(address, true, chunk.len(), mode)?;
            for byte in chunk {
                *byte = self.wait_rx()?;
            }
        }
        Ok(())
    }

    /// Blocking private write followed by STOP.
    pub fn blocking_write(
        &mut self,
        address: u8,
        bytes: &[u8],
        mode: BusMode,
    ) -> Result<(), Error> {
        self.clear_status();
        let guard = RecoverGuard::new(self.regs, mode);
        self.write_part(address, bytes, mode)?;
        self.stop(mode)?;
        guard.defuse();
        Ok(())
    }

    /// Blocking private read followed by STOP.
    pub fn blocking_read(
        &mut self,
        address: u8,
        bytes: &mut [u8],
        mode: BusMode,
    ) -> Result<(), Error> {
        self.clear_status();
        let guard = RecoverGuard::new(self.regs, mode);
        self.read_part(address, bytes, mode)?;
        self.stop(mode)?;
        guard.defuse();
        Ok(())
    }

    /// Blocking write/read with a repeated START.
    pub fn blocking_write_read(
        &mut self,
        address: u8,
        write: &[u8],
        read: &mut [u8],
        mode: BusMode,
    ) -> Result<(), Error> {
        self.clear_status();
        let guard = RecoverGuard::new(self.regs, mode);
        self.write_part(address, write, mode)?;
        self.read_part(address, read, mode)?;
        self.stop(mode)?;
        guard.defuse();
        Ok(())
    }

    /// Execute a repeated-start transaction and emit one final STOP.
    pub fn blocking_transaction(
        &mut self,
        address: u8,
        operations: &mut [Operation<'_>],
        mode: BusMode,
    ) -> Result<(), Error> {
        if operations.is_empty() {
            return Ok(());
        }
        self.clear_status();
        let guard = RecoverGuard::new(self.regs, mode);
        for operation in operations {
            match operation {
                Operation::Read(bytes) => self.read_part(address, bytes, mode)?,
                Operation::Write(bytes) => self.write_part(address, bytes, mode)?,
            }
        }
        self.stop(mode)?;
        guard.defuse();
        Ok(())
    }

    /// Send one broadcast CCC with no defining byte.
    pub fn broadcast_ccc(&mut self, command: u8) -> Result<(), Error> {
        self.blocking_write(0x7e, &[command], BusMode::I3cSdr)
    }

    /// Reset target dynamic addresses with the broadcast RSTDAA CCC.
    pub fn reset_daa(&mut self) -> Result<(), Error> {
        self.broadcast_ccc(0x06)
    }

    /// Run ENTDAA and assign consecutive dynamic addresses.
    ///
    /// The slice bounds the number of devices accepted. The returned count can
    /// be smaller when fewer targets participate.
    pub fn daa(&mut self, devices: &mut [DeviceInfo], first_address: u8) -> Result<usize, Error> {
        if first_address == 0
            || first_address >= 0x7e
            || first_address as usize + devices.len() >= 0x7e
        {
            return Err(Error::InvalidArgument);
        }
        self.clear_status();
        self.regs.MCTRL().write(|w| w.set_REQUEST(REQUEST_DAA));

        let mut assigned = 0;
        for device in devices {
            let complete = self.wait_blocking(|r| {
                let status = r.MSTATUS().read();
                if status.COMPLETE() {
                    return Some(true);
                }
                // MSTATUS.STATE = 0b101 while the controller is in DAA.
                (status.MCTRLDONE() && status.STATE() == 5).then_some(false)
            })?;
            if complete {
                return Ok(assigned);
            }

            let mut payload = [0u8; 8];
            for byte in &mut payload {
                *byte = self.wait_blocking(|r| {
                    (!r.MDATACTRL().read().RXEMPTY()).then(|| r.MRDATAB().read().VALUE())
                })?;
            }
            let address = first_address + assigned as u8;
            *device = DeviceInfo {
                manufacturer_id: u16::from_be_bytes([payload[0], payload[1]]) >> 1,
                random_pid: payload[1] & 1 != 0,
                part_number: u32::from_be_bytes([payload[2], payload[3], payload[4], payload[5]]),
                bcr: payload[6],
                dcr: payload[7],
                dynamic_address: address,
            };
            self.regs
                .MWDATAB()
                .write_value(I3C_MWDATAB(u32::from(address)));
            self.regs.MCTRL().write(|w| w.set_REQUEST(REQUEST_DAA));
            assigned += 1;
        }
        Ok(assigned)
    }
}

impl I3c<'_, Async> {
    async fn wait_async(
        &self,
        mask: u32,
        ready: impl Fn(&Self) -> Option<Result<(), Error>>,
    ) -> Result<(), Error> {
        poll_fn(|cx| {
            if let Some(result) = ready(self) {
                return Poll::Ready(result);
            }
            self.state.waker.register(cx.waker());
            self.regs
                .MINTSET()
                .write_value(pac::peripherals::i3c::I3C_MINTSET(mask));
            if let Some(result) = ready(self) {
                return Poll::Ready(result);
            }
            Poll::Pending
        })
        .await
    }

    async fn start_async(
        &self,
        address: u8,
        read: bool,
        len: usize,
        mode: BusMode,
    ) -> Result<(), Error> {
        if address >= 0x80 || len > MAX_READ_CHUNK {
            return Err(Error::InvalidArgument);
        }
        self.regs.MCTRL().write(|w| {
            w.set_REQUEST(REQUEST_START);
            w.set_TYPE(mode.type_bits());
            w.set_DIR(read);
            w.set_ADDR(address);
            w.set_RDTERM((len & 0xff) as u8);
        });
        self.wait_async((1 << 9) | (1 << 15), |s| match s.check_error() {
            Err(e) => Some(Err(e)),
            Ok(()) if s.regs.MSTATUS().read().MCTRLDONE() => Some(Ok(())),
            Ok(()) => None,
        })
        .await
    }

    async fn write_part_async(
        &self,
        address: u8,
        bytes: &[u8],
        mode: BusMode,
    ) -> Result<(), Error> {
        self.start_async(address, false, 0, mode).await?;
        if let Some((last, rest)) = bytes.split_last() {
            for &byte in rest {
                self.wait_async((1 << 12) | (1 << 15), |s| match s.check_error() {
                    Err(e) => Some(Err(e)),
                    Ok(()) if s.regs.MSTATUS().read().TXNOTFULL() => Some(Ok(())),
                    Ok(()) => None,
                })
                .await?;
                self.regs
                    .MWDATAB()
                    .write_value(I3C_MWDATAB(u32::from(byte)));
            }
            self.wait_async((1 << 12) | (1 << 15), |s| match s.check_error() {
                Err(e) => Some(Err(e)),
                Ok(()) if s.regs.MSTATUS().read().TXNOTFULL() => Some(Ok(())),
                Ok(()) => None,
            })
            .await?;
            self.regs
                .MWDATABE()
                .write_value(I3C_MWDATABE(u32::from(*last)));
            self.wait_async((1 << 10) | (1 << 15), |s| match s.check_error() {
                Err(e) => Some(Err(e)),
                Ok(()) if s.regs.MSTATUS().read().COMPLETE() => Some(Ok(())),
                Ok(()) => None,
            })
            .await?;
        }
        Ok(())
    }

    async fn read_part_async(
        &self,
        address: u8,
        bytes: &mut [u8],
        mode: BusMode,
    ) -> Result<(), Error> {
        if bytes.is_empty() {
            return Err(Error::InvalidArgument);
        }
        for chunk in bytes.chunks_mut(MAX_READ_CHUNK) {
            self.start_async(address, true, chunk.len(), mode).await?;
            for byte in chunk {
                self.wait_async((1 << 11) | (1 << 15), |s| match s.check_error() {
                    Err(e) => Some(Err(e)),
                    Ok(()) if s.regs.MSTATUS().read().RXPEND() => Some(Ok(())),
                    Ok(()) => None,
                })
                .await?;
                *byte = self.regs.MRDATAB().read().VALUE();
            }
        }
        Ok(())
    }

    async fn stop_async(&self, mode: BusMode) -> Result<(), Error> {
        self.regs
            .MCONFIG()
            .modify(|w| w.set_ODSTOP(mode == BusMode::I2c));
        self.regs.MCTRL().write(|w| {
            w.set_REQUEST(REQUEST_STOP);
            w.set_TYPE(mode.type_bits());
        });
        self.wait_async((1 << 9) | (1 << 15), |s| match s.check_error() {
            Err(e) => Some(Err(e)),
            Ok(()) if s.regs.MSTATUS().read().MCTRLDONE() => Some(Ok(())),
            Ok(()) => None,
        })
        .await
    }

    /// Async private write followed by STOP.
    pub async fn write(&mut self, address: u8, bytes: &[u8], mode: BusMode) -> Result<(), Error> {
        self.clear_status();
        let guard = RecoverGuard::new(self.regs, mode);
        self.write_part_async(address, bytes, mode).await?;
        self.stop_async(mode).await?;
        guard.defuse();
        Ok(())
    }

    /// Async private read followed by STOP.
    pub async fn read(
        &mut self,
        address: u8,
        bytes: &mut [u8],
        mode: BusMode,
    ) -> Result<(), Error> {
        self.clear_status();
        let guard = RecoverGuard::new(self.regs, mode);
        self.read_part_async(address, bytes, mode).await?;
        self.stop_async(mode).await?;
        guard.defuse();
        Ok(())
    }

    /// Async write/read with a repeated START.
    pub async fn write_read(
        &mut self,
        address: u8,
        write: &[u8],
        read: &mut [u8],
        mode: BusMode,
    ) -> Result<(), Error> {
        self.clear_status();
        let guard = RecoverGuard::new(self.regs, mode);
        self.write_part_async(address, write, mode).await?;
        self.read_part_async(address, read, mode).await?;
        self.stop_async(mode).await?;
        guard.defuse();
        Ok(())
    }

    /// Async repeated-start transaction.
    pub async fn transaction(
        &mut self,
        address: u8,
        operations: &mut [Operation<'_>],
        mode: BusMode,
    ) -> Result<(), Error> {
        if operations.is_empty() {
            return Ok(());
        }
        self.clear_status();
        let guard = RecoverGuard::new(self.regs, mode);
        for operation in operations {
            match operation {
                Operation::Read(bytes) => self.read_part_async(address, bytes, mode).await?,
                Operation::Write(bytes) => self.write_part_async(address, bytes, mode).await?,
            }
        }
        self.stop_async(mode).await?;
        guard.defuse();
        Ok(())
    }
}

/// Disables the controller and the line [`I3c::new`] enabled. A transfer
/// cannot be in flight here: it borrows the driver, and a dropped async one
/// has already returned the controller to idle through its recovery guard.
impl<M: crate::mode::Mode> Drop for I3c<'_, M> {
    fn drop(&mut self) {
        if let Some(line) = self.line {
            crate::interrupt::disable_line(line);
        }
        self.regs
            .MINTCLR()
            .write_value(pac::peripherals::i3c::I3C_MINTCLR(u32::MAX));
        self.regs.MCONFIG().write(|w| w.set_MSTENA(0));
    }
}

/// Reprograms the bus rates and the timeout between transfers. On error
/// nothing changes.
impl<M: crate::mode::Mode> SetConfig for I3c<'_, M> {
    type Config = Config;
    type ConfigError = ConfigError;

    fn set_config(&mut self, config: &Config) -> Result<(), ConfigError> {
        let b = baud(self.hw, config)?;
        self.regs.MCONFIG().write(|w| w.set_MSTENA(0));
        program(self.regs, b);
        self.timeout = config.timeout;
        Ok(())
    }
}

/// Program the dividers and enable the controller. `MSTENA` must be clear.
fn program(r: I3C, b: Baud) {
    r.MCONFIG().write(|w| {
        w.set_PPBAUD(b.pp);
        w.set_ODBAUD(b.od);
        w.set_I2CBAUD(b.i2c);
        w.set_ODHPP(true);
        // `DISTO = 0` keeps the hardware transfer timeout enabled.
        w.set_DISTO(false);
        w.set_MSTENA(MASTER_ON);
    });
}

/// Upper bound on status polls while waiting for a recovery STOP. Drop cannot
/// await or read a clock, so this is a spin count: comfortably more than one
/// open-drain byte plus STOP at the slowest supported I2C rate.
const RECOVERY_SPINS: u32 = 200_000;

/// Return the controller to idle after a failed or abandoned transfer.
///
/// Follows `embassy-mcxa`'s `blocking_remediation`: drop whatever the FIFOs
/// still hold, then, if the controller has not returned to idle (a NACK, or a
/// transfer dropped mid-flight, leaves it holding the bus), emit a STOP and
/// give it time to complete.
fn recover(r: I3C, mode: BusMode) {
    r.MINTCLR()
        .write_value(pac::peripherals::i3c::I3C_MINTCLR(u32::MAX));
    r.MDATACTRL().modify(|w| {
        w.set_FLUSHTB(true);
        w.set_FLUSHFB(true);
    });
    let clear = || {
        r.MSTATUS().write_value(pac::peripherals::i3c::I3C_MSTATUS(
            (1 << 8) | (1 << 9) | (1 << 10) | (1 << 15),
        ));
        r.MERRWARN()
            .write_value(pac::peripherals::i3c::I3C_MERRWARN(u32::MAX));
    };
    clear();
    if r.MSTATUS().read().STATE() != 0 {
        r.MCONFIG().modify(|w| w.set_ODSTOP(mode == BusMode::I2c));
        r.MCTRL().write(|w| {
            w.set_REQUEST(REQUEST_STOP);
            w.set_TYPE(mode.type_bits());
        });
        let mut spins = RECOVERY_SPINS;
        while spins > 0 && !r.MSTATUS().read().MCTRLDONE() {
            spins -= 1;
        }
    }
    clear();
}

/// Runs [`recover`] when dropped unless [`defuse`](Self::defuse)d, so an
/// error propagated with `?` and an async transfer dropped mid-flight both
/// leave the controller idle and the bus released.
struct RecoverGuard {
    regs: I3C,
    mode: BusMode,
    armed: bool,
}

impl RecoverGuard {
    fn new(regs: I3C, mode: BusMode) -> Self {
        Self {
            regs,
            mode,
            armed: true,
        }
    }

    /// The transfer completed cleanly; skip recovery.
    fn defuse(mut self) {
        self.armed = false;
    }
}

impl Drop for RecoverGuard {
    fn drop(&mut self) {
        if self.armed {
            recover(self.regs, self.mode);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Config, HwConfig, baud};

    fn test_hw(clock_hz: u32) -> HwConfig {
        HwConfig {
            clock_hz,
            push_pull_hz: 4_000_000,
            i2c_hz: 400_000,
        }
    }

    #[test]
    fn common_clock_plan_fits() {
        let b = baud(test_hw(24_000_000), &Config::default()).unwrap();
        assert!(b.pp <= 15);
    }

    #[test]
    fn impossible_push_pull_rate_is_rejected() {
        let hw = HwConfig {
            push_pull_hz: 10_000_000,
            ..test_hw(1_000_000)
        };
        assert!(baud(hw, &Config::default()).is_err());
    }

    #[test]
    fn open_drain_cannot_exceed_push_pull_clock() {
        let config = Config {
            open_drain_hz: 20_000_000,
            ..Config::default()
        };
        assert!(baud(test_hw(24_000_000), &config).is_err());
    }
}
