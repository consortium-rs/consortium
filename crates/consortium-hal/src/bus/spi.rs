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

//! Per-device SPI settings and transaction ownership.

use embedded_hal::delay::DelayNs;
pub use embedded_hal::spi::{MODE_0, MODE_1, MODE_2, MODE_3};

use embedded_hal::spi::{ErrorKind, ErrorType, Mode, Operation};

use super::SharedBus;
use crate::gpio::Polarity;

/// Fixed SPI electrical and timing settings for a device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct DeviceHwConfig {
    pub mode: Mode,
    pub lsb_first: bool,
    pub frequency: u32,
    pub polarity: Polarity,
}

/// A device's exclusive GPIO output or controller chip-select index.
pub enum ChipSelect<C> {
    Gpio(C),
    Hardware(u8),
}

/// The chip select and the settings assigned to a single SPI peripheral device.
pub struct Device<C> {
    select: ChipSelect<C>,
    hw: DeviceHwConfig,
}

impl<C> Device<C> {
    /// # Safety
    ///
    /// The settings and chip-select identity must match the platform assignment.
    /// A hardware chip select must be reserved exclusively for this device.
    #[doc(hidden)]
    pub const unsafe fn new(select: ChipSelect<C>, hw: DeviceHwConfig) -> Self {
        Self { select, hw }
    }
}

/// GPIO operations shared by chip HALs.
#[doc(hidden)]
pub trait Select {
    fn assert(&mut self);
    fn release(&mut self);
}

struct Selected<'a, C: Select>(Option<&'a mut C>);

impl<C: Select> Drop for Selected<'_, C> {
    fn drop(&mut self) {
        if let Some(pin) = &mut self.0 {
            pin.release();
        }
    }
}

/// Failure to perform a device transaction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum DeviceError<E, C> {
    /// The controller reported a transfer failure.
    Bus(E),
    /// The controller cannot apply the device settings.
    Configuration(C),
    /// A blocking caller found the bus held by another device.
    Busy,
    /// A timed delay requires a delay provider.
    MissingDelay,
    /// The native chip-select index, polarity, or GPIO routing is unavailable.
    UnsupportedChipSelect,
    /// The controller cannot hold native chip select for this delay placement.
    UnsupportedDelay,
    /// The requested transaction exceeds the controller's frame counter.
    TransactionTooLong,
}

impl<E: embedded_hal::spi::Error, C: core::fmt::Debug> embedded_hal::spi::Error
    for DeviceError<E, C>
{
    fn kind(&self) -> ErrorKind {
        match self {
            Self::Bus(error) => error.kind(),
            _ => ErrorKind::Other,
        }
    }
}

type ResultFor<B> = Result<(), DeviceError<<B as ErrorType>::Error, <B as DeviceBus>::ConfigError>>;

/// The blocking transaction path implemented by a chip SPI driver.
#[doc(hidden)]
pub trait DeviceBus: ErrorType {
    type ConfigError: core::fmt::Debug;

    fn configure_device(
        &mut self,
        hw: DeviceHwConfig,
        select: Option<u8>,
        operations: &[Operation<'_, u8>],
    ) -> ResultFor<Self>;

    fn device_transaction<D: DelayNs>(
        &mut self,
        operations: &mut [Operation<'_, u8>],
        delay: &mut Option<D>,
    ) -> ResultFor<Self>;
}

/// The asynchronous transaction path implemented by an interrupt-driven SPI driver.
#[doc(hidden)]
pub trait AsyncDeviceBus: DeviceBus {
    #[allow(async_fn_in_trait)]
    async fn device_transaction_async<D: embedded_hal_async::delay::DelayNs>(
        &mut self,
        operations: &mut [Operation<'_, u8>],
        delay: &mut Option<D>,
    ) -> ResultFor<Self>;
}

/// A device built without a delay provider.
pub enum NoDelay {}

impl DelayNs for NoDelay {
    fn delay_ns(&mut self, _: u32) {
        match *self {}
    }
}

impl embedded_hal_async::delay::DelayNs for NoDelay {
    async fn delay_ns(&mut self, _: u32) {
        match *self {}
    }
}

/// An SPI device that holds the bus from configuration through chip-select release.
pub struct SpiDevice<'a, B, C, D = NoDelay> {
    bus: &'a SharedBus<B>,
    select: ChipSelect<C>,
    hw: DeviceHwConfig,
    delay: Option<D>,
}

impl<'a, B, C: Select> SpiDevice<'a, B, C> {
    /// Build a device. To execute transactions containing timed delays, also
    /// supply a delay provider with [`Self::with_delay`].
    pub fn new(bus: &'a SharedBus<B>, device: impl Into<Device<C>>) -> Self {
        let Device { mut select, hw } = device.into();
        if let ChipSelect::Gpio(pin) = &mut select {
            pin.release();
        }
        Self {
            bus,
            select,
            hw,
            delay: None,
        }
    }

    pub fn with_delay<D>(self, delay: D) -> SpiDevice<'a, B, C, D> {
        SpiDevice {
            bus: self.bus,
            select: self.select,
            hw: self.hw,
            delay: Some(delay),
        }
    }
}

impl<B, C: Select, D> SpiDevice<'_, B, C, D> {
    fn hardware_select(&self) -> Option<u8> {
        match self.select {
            ChipSelect::Gpio(_) => None,
            ChipSelect::Hardware(index) => Some(index),
        }
    }
}

impl<C: Select> ChipSelect<C> {
    fn assert(&mut self) -> Selected<'_, C> {
        match self {
            Self::Hardware(_) => Selected(None),
            Self::Gpio(pin) => {
                pin.assert();
                Selected(Some(pin))
            }
        }
    }
}

impl<B: DeviceBus, C, D> ErrorType for SpiDevice<'_, B, C, D> {
    type Error = DeviceError<B::Error, B::ConfigError>;
}

impl<B: DeviceBus, C: Select, D: DelayNs> embedded_hal::spi::SpiDevice for SpiDevice<'_, B, C, D> {
    fn transaction(&mut self, operations: &mut [Operation<'_, u8>]) -> ResultFor<B> {
        if self.delay.is_none() && needs_delay(operations) {
            return Err(DeviceError::MissingDelay);
        }
        let mut bus = self.bus.try_lock().map_err(|_| DeviceError::Busy)?;
        bus.configure_device(self.hw, self.hardware_select(), operations)?;
        let _selected = self.select.assert();
        bus.device_transaction(operations, &mut self.delay)
    }
}

impl<B: AsyncDeviceBus, C: Select, D: embedded_hal_async::delay::DelayNs>
    embedded_hal_async::spi::SpiDevice for SpiDevice<'_, B, C, D>
{
    async fn transaction(&mut self, operations: &mut [Operation<'_, u8>]) -> ResultFor<B> {
        if self.delay.is_none() && needs_delay(operations) {
            return Err(DeviceError::MissingDelay);
        }
        let mut bus = self.bus.lock().await;
        bus.configure_device(self.hw, self.hardware_select(), operations)?;
        let _selected = self.select.assert();
        bus.device_transaction_async(operations, &mut self.delay)
            .await
    }
}

fn needs_delay(operations: &[Operation<'_, u8>]) -> bool {
    operations
        .iter()
        .any(|op| matches!(op, Operation::DelayNs(ns) if *ns != 0))
}

/// Count the SPI frames an operation clocks.
#[doc(hidden)]
pub fn word_count(operation: &Operation<'_, u8>) -> usize {
    match operation {
        Operation::Read(words) => words.len(),
        Operation::Write(words) => words.len(),
        Operation::Transfer(read, write) => read.len().max(write.len()),
        Operation::TransferInPlace(words) => words.len(),
        Operation::DelayNs(_) => 0,
    }
}

/// One transfer action presented to the chip driver.
#[doc(hidden)]
pub enum Frame<'a> {
    Word(u8, Option<&'a mut u8>),
    Delay(u32),
}

/// Flatten operations into frames while retaining separate transmit and receive lengths.
#[doc(hidden)]
pub fn frames<'a>(operations: &'a mut [Operation<'_, u8>]) -> impl Iterator<Item = Frame<'a>> {
    operations.iter_mut().flat_map(|operation| {
        let (read, write, in_place, delay): (&mut [u8], &[u8], _, _) = match operation {
            Operation::Read(words) => (words, &[], false, None),
            Operation::Write(words) => (&mut [], words, false, None),
            Operation::Transfer(read, write) => (read, write, false, None),
            Operation::TransferInPlace(words) => (words, &[], true, None),
            Operation::DelayNs(ns) => (&mut [], &[], false, Some(*ns)),
        };
        let len = read.len().max(write.len());
        let mut rx = read.iter_mut();
        let mut tx = write.iter().copied();
        (0..len)
            .map(move |_| {
                let slot = rx.next();
                let byte = if in_place {
                    slot.as_deref().copied()
                } else {
                    tx.next()
                };
                Frame::Word(byte.unwrap_or(0), slot)
            })
            .chain(delay.into_iter().map(Frame::Delay))
    })
}

/// Publish the same device and chip-select constructors on each chip HAL.
#[doc(hidden)]
#[macro_export]
macro_rules! __spi_device {
    ($chip:ident) => {
        pub use $crate::bus::SharedBus;
        pub use $crate::bus::spi::{DeviceError, DeviceHwConfig};

        /// A GPIO or native chip select on this SPI controller.
        pub type ChipSelect<'d> = $crate::bus::spi::ChipSelect<$chip::gpio::Output<'d>>;

        /// The chip select and settings for one manifest device.
        pub struct Device<'d>($crate::bus::spi::Device<$chip::gpio::Output<'d>>);

        impl<'d> Device<'d> {
            /// Assign a GPIO chip select with the given device settings.
            ///
            /// # Safety
            ///
            /// The pin and settings must belong to this device on its platform.
            #[doc(hidden)]
            pub unsafe fn new_gpio(
                pin: $chip::gpio::Assigned<'d, $chip::gpio::OutputMode>,
                hw: DeviceHwConfig,
            ) -> Self {
                let pin = $chip::gpio::Output::new_inactive(pin);
                // SAFETY: The caller supplies the platform assignment.
                Self(unsafe { $crate::bus::spi::Device::new(ChipSelect::Gpio(pin), hw) })
            }

            /// Assign a controller chip-select line with the given settings.
            ///
            /// # Safety
            ///
            /// The line must be reserved for this device and configured in its controller.
            #[doc(hidden)]
            pub const unsafe fn new_hardware(index: u8, hw: DeviceHwConfig) -> Self {
                // SAFETY: The caller supplies the platform assignment.
                Self(unsafe { $crate::bus::spi::Device::new(ChipSelect::Hardware(index), hw) })
            }
        }

        impl<'d> From<Device<'d>> for $crate::bus::spi::Device<$chip::gpio::Output<'d>> {
            fn from(device: Device<'d>) -> Self {
                device.0
            }
        }

        /// A transaction-scoped device on a shared SPI controller.
        pub type SpiDevice<'a, 'd, M, D = $crate::bus::spi::NoDelay> =
            $crate::bus::spi::SpiDevice<'a, Spi<'d, M>, $chip::gpio::Output<'d>, D>;

        impl $crate::bus::spi::Select for $chip::gpio::Output<'_> {
            fn assert(&mut self) {
                self.set_active();
            }
            fn release(&mut self) {
                self.set_inactive();
            }
        }
    };
}

#[cfg(test)]
mod tests {
    extern crate std;

    use core::cell::RefCell;
    use core::convert::Infallible;
    use core::pin::pin;
    use core::task::{Context, Poll, Waker};
    use std::vec::Vec;

    use super::*;

    struct Bus<'a>(&'a RefCell<Vec<u32>>);
    struct Pin<'a>(&'a RefCell<Vec<u32>>);

    impl ErrorType for Bus<'_> {
        type Error = Infallible;
    }

    impl DeviceBus for Bus<'_> {
        type ConfigError = Infallible;

        fn configure_device(
            &mut self,
            hw: DeviceHwConfig,
            _: Option<u8>,
            _: &[Operation<'_, u8>],
        ) -> ResultFor<Self> {
            self.0.borrow_mut().push(hw.frequency);
            Ok(())
        }

        fn device_transaction<D: DelayNs>(
            &mut self,
            _: &mut [Operation<'_, u8>],
            _: &mut Option<D>,
        ) -> ResultFor<Self> {
            self.0.borrow_mut().push(2);
            Ok(())
        }
    }

    impl AsyncDeviceBus for Bus<'_> {
        async fn device_transaction_async<D: embedded_hal_async::delay::DelayNs>(
            &mut self,
            _: &mut [Operation<'_, u8>],
            _: &mut Option<D>,
        ) -> ResultFor<Self> {
            self.0.borrow_mut().push(2);
            core::future::pending().await
        }
    }

    impl Select for Pin<'_> {
        fn assert(&mut self) {
            self.0.borrow_mut().push(1);
        }
        fn release(&mut self) {
            self.0.borrow_mut().push(0);
        }
    }

    fn device<'a>(events: &'a RefCell<Vec<u32>>, frequency: u32) -> Device<Pin<'a>> {
        let hw = DeviceHwConfig {
            frequency,
            polarity: Polarity::ActiveLow,
            mode: embedded_hal::spi::MODE_3,
            lsb_first: false,
        };
        // SAFETY: The fake GPIO is assigned only to this test device.
        unsafe { Device::new(ChipSelect::Gpio(Pin(events)), hw) }
    }

    #[test]
    fn configuration_and_selection_are_transaction_scoped() {
        let events = RefCell::new(Vec::new());
        let bus = SharedBus::new(Bus(&events));
        let mut first = SpiDevice::new(&bus, device(&events, 1_000_000));
        let mut second = SpiDevice::new(&bus, device(&events, 4_000_000));
        events.borrow_mut().clear();
        let guard = bus.try_lock().unwrap();
        assert_eq!(
            embedded_hal::spi::SpiDevice::write(&mut first, &[3]),
            Err(DeviceError::Busy)
        );
        drop(guard);
        embedded_hal::spi::SpiDevice::write(&mut first, &[3]).unwrap();
        embedded_hal::spi::SpiDevice::write(&mut second, &[3]).unwrap();
        assert_eq!(&*events.borrow(), &[1_000_000, 1, 2, 0, 4_000_000, 1, 2, 0]);
    }

    #[test]
    fn cancelling_async_transfer_releases_chip_select_and_bus() {
        let events = RefCell::new(Vec::new());
        let bus = SharedBus::new(Bus(&events));
        let mut dev = SpiDevice::new(&bus, device(&events, 1_000_000));
        events.borrow_mut().clear();
        {
            let transfer = embedded_hal_async::spi::SpiDevice::write(&mut dev, &[3]);
            let mut transfer = pin!(transfer);
            assert_eq!(
                transfer
                    .as_mut()
                    .poll(&mut Context::from_waker(Waker::noop())),
                Poll::Pending
            );
            assert!(bus.try_lock().is_err());
        }
        assert!(bus.try_lock().is_ok());
        assert_eq!(&*events.borrow(), &[1_000_000, 1, 2, 0]);
    }

    #[test]
    fn frames_preserve_transfer_lengths_and_in_place_transmit_bytes() {
        let mut read = [0; 2];
        let mut in_place = [3, 4];
        let mut ops = [
            Operation::Transfer(&mut read, &[1]),
            Operation::DelayNs(10),
            Operation::TransferInPlace(&mut in_place),
        ];
        let mut sent = Vec::new();
        for frame in frames(&mut ops) {
            match frame {
                Frame::Word(tx, Some(rx)) => {
                    sent.push(tx);
                    *rx = tx + 10;
                }
                Frame::Word(_, None) => unreachable!(),
                Frame::Delay(ns) => assert_eq!(ns, 10),
            }
        }
        assert_eq!(sent, [1, 0, 3, 4]);
        assert_eq!(read, [11, 10]);
        assert_eq!(in_place, [13, 14]);
    }
}
