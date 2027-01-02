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

//! I3C controller driver for the STM32MP2 I3C peripheral.
//!
//! The register sequencing follows STM32CubeMP2's LL/HAL implementation.
//! Controller-mode I3C SDR, legacy I2C, broadcast CCC, repeated starts, and
//! dynamic address assignment are supported.
//!
//! Select an instance by handing its peripheral singleton to a constructor.
//! [`I3c::new_blocking`] needs nothing else and gives an `I3c<'d, Blocking>`
//! with the blocking transfers. [`I3c::new`] also takes the binding that
//! proves the instance's vector reaches [`InterruptHandler`], and gives an
//! `I3c<'d, Async>` that adds the async ones:
//!
//! ```ignore
//! consortium_hal_stm32mp2::bind_interrupts!(struct Irqs {
//!     I3C1 => i3c::InterruptHandler<peripherals::I3C1>;
//! });
//!
//! let p = consortium_hal_stm32mp2::init();
//! let hw = i3c::HwConfig { push_pull_hz: 4_000_000, i2c_hz: 400_000 };
//! // SAFETY: The clock and bus rates match this instance's platform setup.
//! let mut i3c = unsafe { I3c::new_raw(p.I3C1, Irqs, hw, 64_000_000, i3c::Config::default()) }?;
//! i3c.write(0x30, &[0x00], i3c::BusMode::I3cSdr).await?;
//! ```
//!
//! The async constructor enables the line, and dropping the driver disables
//! the peripheral and that line again. A driver borrows its singleton for
//! `'d`, so `I3c::new_blocking(p.I3C1.reborrow(), …)` hands the instance back
//! when the driver goes out of scope. [`SetConfig`] changes the open-drain rate and
//! the timeout of a live driver.
//!
//! Every blocking wait is bounded by [`Config::timeout`] and fails with
//! [`Error::Timeout`] if the bus stalls.

use core::future::poll_fn;
use core::marker::PhantomData;
use core::task::Poll;

use embassy_embedded_hal::SetConfig;
use embassy_hal_internal::Peri;
use embassy_sync::waitqueue::AtomicWaker;
use pac::peripherals::i3c::{I3C, I3C_CR, I3C_DEVRX, I3C_TDR};

use crate::hal::interrupt::typelevel::{Binding, Handler, InterruptSignal};
use crate::hal::line::Line;
use crate::hal::timeout::Timeout;
use crate::mode::{Async, Blocking};
use crate::pac;

const MTYPE_I3C_PRIVATE: u8 = 2;
const MTYPE_I2C_PRIVATE: u8 = 4;
const MTYPE_BROADCAST_CCC: u8 = 6;
const MAX_TRANSFER: usize = u16::MAX as usize;

/// Protocol used for a private transfer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum BusMode {
    /// I3C single-data-rate private transfer.
    #[default]
    I3cSdr,
    /// Legacy I2C private transfer.
    I2c,
}

impl BusMode {
    const fn message_type(self) -> u8 {
        match self {
            Self::I3cSdr => MTYPE_I3C_PRIVATE,
            Self::I2c => MTYPE_I2C_PRIVATE,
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
    /// The claim was refused: the RIF CID filter grants the instance to another
    /// compartment, or an installed claim backend refused its clock gate.
    NotGranted(crate::claim::ClaimError),
    /// A requested frequency is zero or outside the eight-bit timing range.
    InvalidFrequency,
}

/// I3C transfer error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[non_exhaustive]
pub enum Error {
    /// Target address was not acknowledged.
    AddressNack,
    /// Data was not acknowledged.
    DataNack,
    /// FIFO overrun or underrun.
    Fifo,
    /// A protocol or parity error occurred.
    Protocol,
    /// A target ended a read before the requested length.
    Terminated,
    /// Address or buffer arguments are invalid.
    InvalidArgument,
    /// A blocking wait ran out of its [`Timeout`] budget.
    Timeout,
}

/// Platform-owned hardware configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct HwConfig {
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
    /// Poll budget of every blocking wait (one FIFO slot, one byte, frame
    /// completion).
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
struct Timing {
    pp_low: u8,
    i3c_high: u8,
    od_low: u8,
    i2c_high: u8,
}

fn half_period(clock_hz: u32, frequency: u32) -> Result<u8, ConfigError> {
    if clock_hz == 0 || frequency == 0 || frequency > clock_hz / 2 {
        return Err(ConfigError::InvalidFrequency);
    }
    let divisor = frequency
        .checked_mul(2)
        .ok_or(ConfigError::InvalidFrequency)?;
    let clocks = clock_hz.div_ceil(divisor);
    if !(1..=255).contains(&clocks) {
        return Err(ConfigError::InvalidFrequency);
    }
    Ok(clocks as u8)
}

fn timing(hw: HwConfig, clock_hz: u32, config: &Config) -> Result<Timing, ConfigError> {
    Ok(Timing {
        pp_low: half_period(clock_hz, hw.push_pull_hz)?,
        i3c_high: half_period(clock_hz, hw.push_pull_hz)?,
        od_low: half_period(clock_hz, config.open_drain_hz)?,
        i2c_high: half_period(clock_hz, hw.i2c_hz)?,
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

    /// Mask active transfer interrupts and wake the pending operation.
    fn on_interrupt(&self, r: I3C) {
        let events = r.EVR().read();
        let enables = r.IER().read();
        let fire = (enables.TXFNFIE() && events.TXFNFF())
            || (enables.RXFNEIE() && events.RXFNEF())
            || (enables.FCIE() && events.FCF())
            || (enables.RXTGTENDIE() && events.RXTGTENDF())
            || (enables.ERRIE() && events.ERRF());
        if fire {
            r.IER().modify(|w| {
                w.set_TXFNFIE(false);
                w.set_RXFNEIE(false);
                w.set_FCIE(false);
                w.set_RXTGTENDIE(false);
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
    fn regs() -> I3C;
    /// This instance's dedicated interrupt state.
    fn state() -> &'static State;
}

::consortium_hal::lines! {
    /// Interrupt lines of an I3C instance.
    pub struct Lines {
        /// This instance's interrupt line.
        irq,
    }
}

/// An I3C instance the [`I3c`] driver can drive.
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
macro_rules! impl_i3c {
    ($instance:ident, $base:expr, $lines:tt) => {
        ::consortium_hal::impl_signals!(crate, i3c, $instance, $lines);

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
    /// A DMA channel that can serve `T`'s I3C transmit request.
    TxDma
);
crate::dma::dma_trait!(
    /// A DMA channel that can serve `T`'s I3C receive request.
    RxDma
);

crate::dma::dma_trait!(
    /// A DMA channel that can serve `T`'s I3C command-FIFO request.
    CmdDma
);

crate::dma::dma_trait!(
    /// A DMA channel that can serve `T`'s I3C status-FIFO request.
    StatusDma
);

/// The interrupt handler of instance `T`, for [`bind_interrupts!`](crate::bind_interrupts).
///
/// It clears every transfer interrupt enable once a source that is both
/// enabled and asserted fires, and wakes the waiting transfer. A call with
/// nothing of its own pending, such as one on a [`Blocking`] driver, which
/// enables none, does nothing.
pub struct InterruptHandler<T: Instance> {
    _instance: PhantomData<T>,
}

impl<T: Instance + InterruptSignal<signal::irq>> Handler<T::Interrupt> for InterruptHandler<T> {
    unsafe fn on_interrupt() {
        T::state().on_interrupt(T::regs());
    }
}

/// Controller over one STM32MP2 I3C instance, borrowed for `'d`.
///
/// `M` is [`Blocking`] or [`Async`]; see the [module docs](self).
pub struct I3c<'d, M: crate::mode::Mode> {
    /// The RCC gate, released after [`Drop`] has disabled the controller.
    _claim: crate::claim::Claim,
    regs: I3C,
    state: &'static State,
    hw: HwConfig,
    clock_hz: u32,
    timeout: Timeout,
    /// The line [`I3c::new`] enabled, which [`Drop`] disables. `None` for a
    /// [`Blocking`] driver.
    line: Option<Line>,
    _phantom: PhantomData<(&'d mut (), M)>,
}

impl<'d> I3c<'d, Blocking> {
    /// Configure an instance as a polling controller.
    ///
    /// The driver reads the instance's kernel clock and claims its RCC gate. The
    /// platform must leave the instance pinned out. Nothing is touched if
    /// `config` does not fit the timing fields.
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
        Self::new_inner(peri, hw, clock_hz, config, None)
    }
}

impl<'d> I3c<'d, Async> {
    /// Configure an instance as an interrupt-driven controller, and enable its
    /// line.
    ///
    /// `_irqs` is the [`bind_interrupts!`](crate::bind_interrupts) struct that
    /// routes the instance's line to [`InterruptHandler<T>`]. Otherwise as
    /// [`I3c::new_blocking`].
    ///
    /// ```compile_fail,E0277
    /// use consortium_hal_stm32mp2::i3c::{self, Config, I3c};
    /// use consortium_hal_stm32mp2::peripherals::{I3C1, I3C2};
    /// use consortium_hal_stm32mp2::{Peri, bind_interrupts};
    ///
    /// bind_interrupts!(struct Irqs {
    ///     I3C2 => i3c::InterruptHandler<I3C2>;
    /// });
    ///
    /// fn new(peri: Peri<'static, I3C1>) {
    ///     let hw = consortium_hal_stm32mp2::i3c::HwConfig { push_pull_hz: 4_000_000, i2c_hz: 400_000 };
    ///     // SAFETY: These are the fixture’s kernel and bus rates.
    ///     let _ = unsafe { I3c::new_raw(peri, Irqs, hw, 64_000_000, Config::default()) };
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
        let i3c = Self::new_inner(peri, hw, clock_hz, config, Some(T::LINE))?;
        // SAFETY: `_irqs` proves the line's vector calls `InterruptHandler<T>`,
        // and `new_inner` cleared every transfer interrupt enable.
        unsafe { crate::interrupt::enable_line(T::LINE) };
        Ok(i3c)
    }
}

impl<'d, M: crate::mode::Mode> I3c<'d, M> {
    fn new_inner<T: Instance>(
        peri: Peri<'d, T>,
        hw: HwConfig,
        clock_hz: u32,
        config: Config,
        line: Option<Line>,
    ) -> Result<Self, ConfigError> {
        let t = timing(hw, clock_hz, &config)?;
        let claim = crate::claim::enable::<T>().map_err(ConfigError::NotGranted)?;
        // Owning the singleton for `'d` is what makes exclusive register
        // access safe; it is consumed here and handed back when `'d` ends.
        let _ = peri;
        let regs = T::regs();
        regs.CFGR().modify(|w| w.set_EN(false));
        disable_interrupts(regs);
        program(regs, t);
        Ok(Self {
            _claim: claim,
            regs,
            state: T::state(),
            hw,
            clock_hz,
            timeout: config.timeout,
            line,
            _phantom: PhantomData,
        })
    }

    /// Spin until `ready` yields a result, surfacing any error first.
    fn wait_blocking<T>(
        &self,
        mut ready: impl FnMut(&I3C) -> Option<Result<T, Error>>,
    ) -> Result<T, Error> {
        let mut deadline = self.timeout.start();
        loop {
            self.check_error()?;
            if let Some(result) = ready(&self.regs) {
                return result;
            }
            deadline.tick().map_err(|_| Error::Timeout)?;
        }
    }

    fn clear_events(&self) {
        self.regs.CEVR().write(|w| {
            w.set_CFCF(true);
            w.set_CRXTGTENDF(true);
            w.set_CERRF(true);
        });
        self.regs.CFGR().modify(|w| {
            w.set_RXFLUSH(true);
            w.set_TXFLUSH(true);
            w.set_CFLUSH(true);
            w.set_SFLUSH(true);
        });
    }

    fn check_error(&self) -> Result<(), Error> {
        if !self.regs.EVR().read().ERRF() {
            return Ok(());
        }
        let e = self.regs.SER().read();
        self.regs.CEVR().write(|w| w.set_CERRF(true));
        if e.ANACK() {
            Err(Error::AddressNack)
        } else if e.DNACK() {
            Err(Error::DataNack)
        } else if e.DOVR() || e.COVR() {
            Err(Error::Fifo)
        } else {
            Err(Error::Protocol)
        }
    }

    fn descriptor(
        address: u8,
        read: bool,
        len: usize,
        mode: BusMode,
        stop: bool,
    ) -> Result<I3C_CR, Error> {
        if address >= 0x80 || len > MAX_TRANSFER {
            return Err(Error::InvalidArgument);
        }
        let mut cr = I3C_CR(0);
        cr.set_DCNT(len as u16);
        cr.set_RNW(read);
        cr.set_ADD(address);
        cr.set_MTYPE(mode.message_type());
        cr.set_MEND(stop);
        Ok(cr)
    }

    fn wait_tx(&self) -> Result<(), Error> {
        self.wait_blocking(|r| r.EVR().read().TXFNFF().then_some(Ok(())))
    }

    fn wait_rx(&self) -> Result<u8, Error> {
        self.wait_blocking(|r| {
            let e = r.EVR().read();
            if e.RXFNEF() {
                return Some(Ok(r.RDR().read().RDB0()));
            }
            e.RXTGTENDF().then_some(Err(Error::Terminated))
        })
    }

    fn wait_complete(&self) -> Result<(), Error> {
        self.wait_blocking(|r| r.EVR().read().FCF().then_some(Ok(())))?;
        self.regs.CEVR().write(|w| w.set_CFCF(true));
        Ok(())
    }

    fn write_part(
        &self,
        address: u8,
        bytes: &[u8],
        mode: BusMode,
        stop: bool,
    ) -> Result<(), Error> {
        self.regs
            .CR()
            .write_value(Self::descriptor(address, false, bytes.len(), mode, stop)?);
        for &byte in bytes {
            self.wait_tx()?;
            self.regs.TDR().write_value(I3C_TDR(u32::from(byte)));
        }
        self.wait_complete()
    }

    fn read_part(
        &self,
        address: u8,
        bytes: &mut [u8],
        mode: BusMode,
        stop: bool,
    ) -> Result<(), Error> {
        if bytes.is_empty() {
            return Err(Error::InvalidArgument);
        }
        self.regs
            .CR()
            .write_value(Self::descriptor(address, true, bytes.len(), mode, stop)?);
        for byte in bytes {
            *byte = self.wait_rx()?;
        }
        self.wait_complete()
    }

    /// Blocking private write followed by STOP.
    pub fn blocking_write(
        &mut self,
        address: u8,
        bytes: &[u8],
        mode: BusMode,
    ) -> Result<(), Error> {
        self.clear_events();
        let guard = FlushGuard::new(self.regs);
        let result = self.write_part(address, bytes, mode, true);
        if result.is_ok() {
            guard.defuse();
        }
        result
    }

    /// Blocking private read followed by STOP.
    pub fn blocking_read(
        &mut self,
        address: u8,
        bytes: &mut [u8],
        mode: BusMode,
    ) -> Result<(), Error> {
        self.clear_events();
        let guard = FlushGuard::new(self.regs);
        let result = self.read_part(address, bytes, mode, true);
        if result.is_ok() {
            guard.defuse();
        }
        result
    }

    /// Blocking write/read with a repeated START.
    pub fn blocking_write_read(
        &mut self,
        address: u8,
        write: &[u8],
        read: &mut [u8],
        mode: BusMode,
    ) -> Result<(), Error> {
        self.clear_events();
        let guard = FlushGuard::new(self.regs);
        self.write_part(address, write, mode, false)?;
        let result = self.read_part(address, read, mode, true);
        if result.is_ok() {
            guard.defuse();
        }
        result
    }

    /// Execute a repeated-start transaction.
    pub fn blocking_transaction(
        &mut self,
        address: u8,
        operations: &mut [Operation<'_>],
        mode: BusMode,
    ) -> Result<(), Error> {
        self.clear_events();
        let guard = FlushGuard::new(self.regs);
        let count = operations.len();
        for (index, operation) in operations.iter_mut().enumerate() {
            let stop = index + 1 == count;
            match operation {
                Operation::Read(bytes) => self.read_part(address, bytes, mode, stop)?,
                Operation::Write(bytes) => self.write_part(address, bytes, mode, stop)?,
            }
        }
        guard.defuse();
        Ok(())
    }

    fn ccc_descriptor(command: u8, stop: bool) -> I3C_CR {
        I3C_CR(
            (u32::from(command) << 16)
                | (u32::from(MTYPE_BROADCAST_CCC) << 27)
                | (u32::from(stop) << 31),
        )
    }

    /// Send a broadcast CCC without a defining byte.
    pub fn broadcast_ccc(&mut self, command: u8) -> Result<(), Error> {
        self.clear_events();
        let guard = FlushGuard::new(self.regs);
        self.regs
            .CR()
            .write_value(Self::ccc_descriptor(command, true));
        let result = self.wait_complete();
        if result.is_ok() {
            guard.defuse();
        }
        result
    }

    /// Reset all target dynamic addresses.
    pub fn reset_daa(&mut self) -> Result<(), Error> {
        self.broadcast_ccc(0x06)
    }

    /// Run ENTDAA and assign consecutive dynamic addresses.
    ///
    /// STM32MP2 exposes four controller device-table slots, so at most four
    /// devices can be retained by this driver.
    pub fn daa(&mut self, devices: &mut [DeviceInfo], first_address: u8) -> Result<usize, Error> {
        if devices.len() > 4
            || first_address == 0
            || first_address >= 0x7e
            || first_address as usize + devices.len() >= 0x7e
        {
            return Err(Error::InvalidArgument);
        }
        self.clear_events();
        self.regs.CFGR().modify(|w| w.set_NOARBH(false));
        self.regs.CR().write_value(Self::ccc_descriptor(0x07, true));

        let mut assigned = 0;
        for (slot, device) in devices.iter_mut().enumerate() {
            let complete = self.wait_blocking(|r| {
                let events = r.EVR().read();
                if events.FCF() {
                    return Some(Ok(true));
                }
                events.TXFNFF().then_some(Ok(false))
            })?;
            if complete {
                self.regs.CEVR().write(|w| w.set_CFCF(true));
                return Ok(assigned);
            }

            let mut payload = [0u8; 8];
            for byte in &mut payload {
                *byte = self.wait_rx()?;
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
            self.regs.TDR().write_value(I3C_TDR(u32::from(address)));
            self.regs.DEVRX(slot).write_value({
                let mut entry = I3C_DEVRX(0);
                entry.set_DA(address);
                entry
            });
            assigned += 1;
        }
        Ok(assigned)
    }
}

impl I3c<'_, Async> {
    async fn wait_async(
        &self,
        arm: fn(&I3C),
        ready: impl Fn(&Self) -> Option<Result<(), Error>>,
    ) -> Result<(), Error> {
        poll_fn(|cx| {
            if let Some(result) = ready(self) {
                return Poll::Ready(result);
            }
            self.state.waker.register(cx.waker());
            critical_section::with(|_| arm(&self.regs));
            if let Some(result) = ready(self) {
                return Poll::Ready(result);
            }
            Poll::Pending
        })
        .await
    }

    async fn wait_tx_async(&self) -> Result<(), Error> {
        self.wait_async(
            |r| {
                r.IER().modify(|w| {
                    w.set_TXFNFIE(true);
                    w.set_ERRIE(true);
                });
            },
            |s| match s.check_error() {
                Err(e) => Some(Err(e)),
                Ok(()) if s.regs.EVR().read().TXFNFF() => Some(Ok(())),
                Ok(()) => None,
            },
        )
        .await
    }

    async fn wait_rx_async(&self) -> Result<u8, Error> {
        self.wait_async(
            |r| {
                r.IER().modify(|w| {
                    w.set_RXFNEIE(true);
                    w.set_RXTGTENDIE(true);
                    w.set_ERRIE(true);
                });
            },
            |s| match s.check_error() {
                Err(e) => Some(Err(e)),
                Ok(()) if s.regs.EVR().read().RXFNEF() => Some(Ok(())),
                Ok(()) if s.regs.EVR().read().RXTGTENDF() => Some(Err(Error::Terminated)),
                Ok(()) => None,
            },
        )
        .await?;
        Ok(self.regs.RDR().read().RDB0())
    }

    async fn wait_complete_async(&self) -> Result<(), Error> {
        self.wait_async(
            |r| {
                r.IER().modify(|w| {
                    w.set_FCIE(true);
                    w.set_ERRIE(true);
                });
            },
            |s| match s.check_error() {
                Err(e) => Some(Err(e)),
                Ok(()) if s.regs.EVR().read().FCF() => Some(Ok(())),
                Ok(()) => None,
            },
        )
        .await?;
        self.regs.CEVR().write(|w| w.set_CFCF(true));
        Ok(())
    }

    async fn write_part_async(
        &self,
        address: u8,
        bytes: &[u8],
        mode: BusMode,
        stop: bool,
    ) -> Result<(), Error> {
        self.regs
            .CR()
            .write_value(Self::descriptor(address, false, bytes.len(), mode, stop)?);
        for &byte in bytes {
            self.wait_tx_async().await?;
            self.regs.TDR().write_value(I3C_TDR(u32::from(byte)));
        }
        self.wait_complete_async().await
    }

    async fn read_part_async(
        &self,
        address: u8,
        bytes: &mut [u8],
        mode: BusMode,
        stop: bool,
    ) -> Result<(), Error> {
        if bytes.is_empty() {
            return Err(Error::InvalidArgument);
        }
        self.regs
            .CR()
            .write_value(Self::descriptor(address, true, bytes.len(), mode, stop)?);
        for byte in bytes {
            *byte = self.wait_rx_async().await?;
        }
        self.wait_complete_async().await
    }

    /// Async private write followed by STOP.
    pub async fn write(&mut self, address: u8, bytes: &[u8], mode: BusMode) -> Result<(), Error> {
        self.clear_events();
        let guard = FlushGuard::new(self.regs);
        let result = self.write_part_async(address, bytes, mode, true).await;
        if result.is_ok() {
            guard.defuse();
        }
        result
    }

    /// Async private read followed by STOP.
    pub async fn read(
        &mut self,
        address: u8,
        bytes: &mut [u8],
        mode: BusMode,
    ) -> Result<(), Error> {
        self.clear_events();
        let guard = FlushGuard::new(self.regs);
        let result = self.read_part_async(address, bytes, mode, true).await;
        if result.is_ok() {
            guard.defuse();
        }
        result
    }

    /// Async write/read with a repeated START.
    pub async fn write_read(
        &mut self,
        address: u8,
        write: &[u8],
        read: &mut [u8],
        mode: BusMode,
    ) -> Result<(), Error> {
        self.clear_events();
        let guard = FlushGuard::new(self.regs);
        self.write_part_async(address, write, mode, false).await?;
        let result = self.read_part_async(address, read, mode, true).await;
        if result.is_ok() {
            guard.defuse();
        }
        result
    }

    /// Async repeated-start transaction.
    pub async fn transaction(
        &mut self,
        address: u8,
        operations: &mut [Operation<'_>],
        mode: BusMode,
    ) -> Result<(), Error> {
        self.clear_events();
        let guard = FlushGuard::new(self.regs);
        let count = operations.len();
        for (index, operation) in operations.iter_mut().enumerate() {
            let stop = index + 1 == count;
            match operation {
                Operation::Read(bytes) => self.read_part_async(address, bytes, mode, stop).await?,
                Operation::Write(bytes) => {
                    self.write_part_async(address, bytes, mode, stop).await?
                }
            }
        }
        guard.defuse();
        Ok(())
    }
}

/// Return the controller to a clean state after a failed or abandoned
/// transfer: mask its interrupts, flush every FIFO, and clear the latched
/// events.
///
/// Disables the peripheral and the line [`I3c::new`] enabled. A transfer
/// cannot be in flight here: it borrows the driver, and a dropped async one
/// has already flushed the controller through its guard.
impl<M: crate::mode::Mode> Drop for I3c<'_, M> {
    fn drop(&mut self) {
        if let Some(line) = self.line {
            crate::interrupt::disable_line(line);
        }
        critical_section::with(|_| disable_interrupts(self.regs));
        self.regs.CFGR().modify(|w| w.set_EN(false));
    }
}

/// Reprograms the bus rates and the timeout between transfers. On error
/// nothing changes.
impl<M: crate::mode::Mode> SetConfig for I3c<'_, M> {
    type Config = Config;
    type ConfigError = ConfigError;

    fn set_config(&mut self, config: &Config) -> Result<(), ConfigError> {
        let t = timing(self.hw, self.clock_hz, config)?;
        self.regs.CFGR().modify(|w| w.set_EN(false));
        program(self.regs, t);
        self.timeout = config.timeout;
        Ok(())
    }
}

/// Program the bus timings and enable the controller. `CFGR.EN` must be clear.
fn program(r: I3C, t: Timing) {
    r.TIMINGR0().write(|w| {
        w.set_SCLL_PP(t.pp_low);
        w.set_SCLH_I3C(t.i3c_high);
        w.set_SCLL_OD(t.od_low);
        w.set_SCLH_I2C(t.i2c_high);
    });
    r.TIMINGR1().write(|w| {
        // Conservative controller bus-free/available timings.
        w.set_AVAL(t.od_low);
        w.set_FREE(t.od_low);
    });
    r.TIMINGR2().write(|w| {
        w.set_STALLT(true);
        w.set_STALLD(true);
        w.set_STALLC(true);
        w.set_STALLA(true);
        w.set_STALL(0xff);
    });
    r.CFGR().write(|w| {
        w.set_CRINIT(true);
        w.set_EN(true);
    });
}

/// Clear every transfer interrupt enable the async path sets.
fn disable_interrupts(r: I3C) {
    r.IER().modify(|w| {
        w.set_TXFNFIE(false);
        w.set_RXFNEIE(false);
        w.set_FCIE(false);
        w.set_RXTGTENDIE(false);
        w.set_ERRIE(false);
    });
}

/// The controller ends a message by itself on a FIFO underrun or overrun, so a
/// transfer dropped mid-message does not hold the bus. A repeated-start
/// sequence abandoned *between* messages (a descriptor without `MEND`) still
/// leaves the bus held until the next transfer's first message; ending it with
/// a bare STOP is not implemented.
fn flush(r: I3C) {
    disable_interrupts(r);
    r.CFGR().modify(|w| {
        w.set_RXFLUSH(true);
        w.set_TXFLUSH(true);
        w.set_CFLUSH(true);
        w.set_SFLUSH(true);
    });
    r.CEVR().write(|w| {
        w.set_CFCF(true);
        w.set_CRXTGTENDF(true);
        w.set_CERRF(true);
    });
}

/// Runs [`flush`] when dropped unless [`defuse`](Self::defuse)d, covering both
/// an error propagated with `?` and an async transfer dropped mid-flight.
struct FlushGuard {
    regs: I3C,
    armed: bool,
}

impl FlushGuard {
    fn new(regs: I3C) -> Self {
        Self { regs, armed: true }
    }

    /// The transfer completed cleanly; skip the flush.
    fn defuse(mut self) {
        self.armed = false;
    }
}

impl Drop for FlushGuard {
    fn drop(&mut self) {
        if self.armed {
            flush(self.regs);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Blocking, BusMode, Config, HwConfig, I3c, timing};

    fn test_hw() -> HwConfig {
        HwConfig {
            push_pull_hz: 4_000_000,
            i2c_hz: 400_000,
        }
    }

    #[test]
    fn common_timing_fits() {
        let timing = timing(test_hw(), 64_000_000, &Config::default()).unwrap();
        assert!(timing.pp_low > 0);
        assert!(timing.od_low >= timing.pp_low);
    }

    #[test]
    fn descriptor_matches_st_encoding() {
        let cr = I3c::<Blocking>::descriptor(0x30, true, 16, BusMode::I3cSdr, true).unwrap();
        assert_eq!(cr.DCNT(), 16);
        assert_eq!(cr.ADD(), 0x30);
        assert!(cr.RNW());
        assert!(cr.MEND());
    }
}
