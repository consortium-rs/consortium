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

//! Address-bound I2C devices.

use embedded_hal::i2c::{AddressMode, Operation};

use super::{DeviceError, SharedBus};

/// The address reserved for this device by the platform.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeviceHwConfig<A: AddressMode> {
    pub address: A,
}

/// The platform's assignment of one I2C device.
pub struct Device<A: AddressMode = u8> {
    hw: DeviceHwConfig<A>,
}

impl<A: AddressMode> Device<A> {
    /// # Safety
    ///
    /// The address must match the platform's device assignment and fit its
    /// address width. Use `u8` for seven bits or `u16` for ten bits.
    #[doc(hidden)]
    pub const unsafe fn new(hw: DeviceHwConfig<A>) -> Self {
        Self { hw }
    }
}

/// A device with a fixed address on a shared I2C controller.
pub struct I2cDevice<'a, B, A: AddressMode = u8> {
    bus: &'a SharedBus<B>,
    hw: DeviceHwConfig<A>,
}

impl<'a, B, A: AddressMode> I2cDevice<'a, B, A> {
    pub fn new(bus: &'a SharedBus<B>, device: Device<A>) -> Self {
        Self { bus, hw: device.hw }
    }
}

impl<B: embedded_hal::i2c::I2c<A>, A: AddressMode + Copy> I2cDevice<'_, B, A> {
    pub fn blocking_transaction(
        &mut self,
        operations: &mut [Operation<'_>],
    ) -> Result<(), DeviceError<B::Error>> {
        self.bus
            .try_lock()
            .map_err(|_| DeviceError::Busy)?
            .transaction(self.hw.address, operations)
            .map_err(DeviceError::Bus)
    }

    pub fn blocking_read(&mut self, bytes: &mut [u8]) -> Result<(), DeviceError<B::Error>> {
        self.blocking_transaction(&mut [Operation::Read(bytes)])
    }

    pub fn blocking_write(&mut self, bytes: &[u8]) -> Result<(), DeviceError<B::Error>> {
        self.blocking_transaction(&mut [Operation::Write(bytes)])
    }

    pub fn blocking_write_read(
        &mut self,
        write: &[u8],
        read: &mut [u8],
    ) -> Result<(), DeviceError<B::Error>> {
        self.blocking_transaction(&mut [Operation::Write(write), Operation::Read(read)])
    }
}

impl<B: embedded_hal_async::i2c::I2c<A>, A: AddressMode + Copy> I2cDevice<'_, B, A> {
    pub async fn transaction(
        &mut self,
        operations: &mut [Operation<'_>],
    ) -> Result<(), DeviceError<B::Error>> {
        self.bus
            .lock()
            .await
            .transaction(self.hw.address, operations)
            .await
            .map_err(DeviceError::Bus)
    }

    pub async fn read(&mut self, bytes: &mut [u8]) -> Result<(), DeviceError<B::Error>> {
        self.transaction(&mut [Operation::Read(bytes)]).await
    }

    pub async fn write(&mut self, bytes: &[u8]) -> Result<(), DeviceError<B::Error>> {
        self.transaction(&mut [Operation::Write(bytes)]).await
    }

    pub async fn write_read(
        &mut self,
        write: &[u8],
        read: &mut [u8],
    ) -> Result<(), DeviceError<B::Error>> {
        self.transaction(&mut [Operation::Write(write), Operation::Read(read)])
            .await
    }
}

/// An unshifted I²C address and its address width.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Address {
    /// Seven-bit address in the low seven bits.
    Seven(u8),
    /// Ten-bit address in the low ten bits.
    Ten(u16),
}

impl Address {
    pub const fn is_valid(self) -> bool {
        match self {
            Self::Seven(address) => address <= 0x7f,
            Self::Ten(address) => address <= 0x3ff,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::convert::Infallible;
    use embedded_hal::i2c::{ErrorType, I2c};

    #[derive(Default)]
    struct Bus(Option<u16>);

    impl ErrorType for Bus {
        type Error = Infallible;
    }

    impl I2c<u16> for Bus {
        fn transaction(
            &mut self,
            address: u16,
            operations: &mut [Operation<'_>],
        ) -> Result<(), Self::Error> {
            assert!(matches!(
                operations,
                [Operation::Write(bytes), Operation::Read(_)] if *bytes == [1]
            ));
            self.0 = Some(address);
            Ok(())
        }
    }

    #[test]
    fn uses_assigned_ten_bit_address_and_reports_contention() {
        let bus = SharedBus::new(Bus::default());
        // SAFETY: This address belongs to the sole device on the fake bus.
        let device = unsafe { Device::new(DeviceHwConfig { address: 0x28d_u16 }) };
        let mut dev = I2cDevice::new(&bus, device);
        let guard = bus.try_lock().unwrap();
        assert_eq!(
            dev.blocking_write_read(&[1], &mut [0]),
            Err(DeviceError::Busy)
        );
        drop(guard);
        dev.blocking_write_read(&[1], &mut [0]).unwrap();
        assert_eq!(bus.try_lock().unwrap().0, Some(0x28d));
    }
}
