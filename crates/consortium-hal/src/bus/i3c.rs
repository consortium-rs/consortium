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

//! Identity and dynamic address binding for a declared I3C target.

/// I3C identity supplied by the platform.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct DeviceHwConfig {
    pub static_address: Option<u8>,
    pub pid: Option<u64>,
    pub assigned_address: Option<u8>,
}

/// A discovered target did not match the expected identity or address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum BindError {
    IdentityMismatch,
    AddressMismatch,
    InvalidAddress,
    MissingStaticAddress,
}

impl DeviceHwConfig {
    #[doc(hidden)]
    pub fn check_discovered(self, address: u8, pid: u64) -> Result<(), BindError> {
        if !(0x08..0x7e).contains(&address) {
            return Err(BindError::InvalidAddress);
        }
        if self.pid.is_some_and(|expected| expected != pid) {
            return Err(BindError::IdentityMismatch);
        }
        if self
            .assigned_address
            .is_some_and(|expected| expected != address)
        {
            return Err(BindError::AddressMismatch);
        }
        Ok(())
    }
}

/// The platform's assignment of one I3C device.
pub struct Device {
    hw: DeviceHwConfig,
    preassigned: bool,
}

impl Device {
    /// # Safety
    ///
    /// This identity must match the device declaration. If specified, its
    /// assigned address must have been programmed during bus bring-up.
    #[doc(hidden)]
    pub const unsafe fn new(hw: DeviceHwConfig) -> Self {
        Self {
            hw,
            preassigned: true,
        }
    }

    /// Declare the expected identity. DAA must bind its address before transfers.
    #[doc(hidden)]
    pub const fn from_manifest(hw: DeviceHwConfig) -> Self {
        Self {
            hw,
            preassigned: false,
        }
    }

    #[doc(hidden)]
    pub const fn assigned_address(&self) -> Option<u8> {
        if self.preassigned {
            self.hw.assigned_address
        } else {
            None
        }
    }

    #[doc(hidden)]
    pub const fn into_hw(self) -> DeviceHwConfig {
        self.hw
    }
}

/// Define the I3C device handle beside the controller's transaction methods.
#[doc(hidden)]
#[macro_export]
macro_rules! __i3c_device {
    () => {
        pub use $crate::bus::i3c::{BindError, Device, DeviceHwConfig};
        pub use $crate::bus::{DeviceError, SharedBus};

        /// One address-bound device on a shared I3C controller.
        pub struct I3cDevice<'a, 'd, M: $crate::mode::Mode> {
            bus: &'a SharedBus<I3c<'d, M>>,
            hw: DeviceHwConfig,
            address: Option<u8>,
            mode: BusMode,
        }

        impl<'a, 'd, M: $crate::mode::Mode> I3cDevice<'a, 'd, M> {
            /// Build an I3C target handle using the address assigned at bring-up.
            /// A target without a preassigned address can be bound after DAA.
            pub const fn new(bus: &'a SharedBus<I3c<'d, M>>, device: Device) -> Self {
                let address = device.assigned_address();
                let hw = device.into_hw();
                Self {
                    bus,
                    hw,
                    address,
                    mode: BusMode::I3cSdr,
                }
            }

            /// Build a legacy I2C target handle using its static address.
            pub fn new_legacy(
                bus: &'a SharedBus<I3c<'d, M>>,
                device: Device,
            ) -> Result<Self, BindError> {
                let hw = device.into_hw();
                let address = hw.static_address.ok_or(BindError::MissingStaticAddress)?;
                if address >= 0x80 {
                    return Err(BindError::InvalidAddress);
                }
                Ok(Self {
                    bus,
                    hw,
                    address: Some(address),
                    mode: BusMode::I2c,
                })
            }

            /// Bind a target returned by dynamic address assignment.
            ///
            /// # Safety
            ///
            /// The discovery result must still describe this device on this bus.
            /// If the manifest describes only a static address, the caller must
            /// identify the discovered target before binding it.
            pub unsafe fn bind_discovered(&mut self, info: &DeviceInfo) -> Result<(), BindError> {
                if self.mode != BusMode::I3cSdr {
                    return Err(BindError::IdentityMismatch);
                }
                self.hw.check_discovered(info.dynamic_address, info.pid())?;
                self.address = Some(info.dynamic_address);
                Ok(())
            }

            /// Invalidate a dynamic address before resetting address assignment.
            pub fn clear_dynamic_address(&mut self) {
                if self.mode == BusMode::I3cSdr {
                    self.address = None;
                }
            }

            pub fn blocking_transaction(
                &mut self,
                operations: &mut [Operation<'_>],
            ) -> Result<(), DeviceError<Error>> {
                let address = self.address.ok_or(DeviceError::UnassignedAddress)?;
                self.bus
                    .try_lock()
                    .map_err(|_| DeviceError::Busy)?
                    .blocking_transaction(address, operations, self.mode)
                    .map_err(DeviceError::Bus)
            }

            pub fn blocking_read(&mut self, bytes: &mut [u8]) -> Result<(), DeviceError<Error>> {
                self.blocking_transaction(&mut [Operation::Read(bytes)])
            }

            pub fn blocking_write(&mut self, bytes: &[u8]) -> Result<(), DeviceError<Error>> {
                self.blocking_transaction(&mut [Operation::Write(bytes)])
            }

            pub fn blocking_write_read(
                &mut self,
                write: &[u8],
                read: &mut [u8],
            ) -> Result<(), DeviceError<Error>> {
                self.blocking_transaction(&mut [Operation::Write(write), Operation::Read(read)])
            }
        }

        impl I3cDevice<'_, '_, $crate::mode::Async> {
            pub async fn transaction(
                &mut self,
                operations: &mut [Operation<'_>],
            ) -> Result<(), DeviceError<Error>> {
                let address = self.address.ok_or(DeviceError::UnassignedAddress)?;
                self.bus
                    .lock()
                    .await
                    .transaction(address, operations, self.mode)
                    .await
                    .map_err(DeviceError::Bus)
            }

            pub async fn read(&mut self, bytes: &mut [u8]) -> Result<(), DeviceError<Error>> {
                self.transaction(&mut [Operation::Read(bytes)]).await
            }

            pub async fn write(&mut self, bytes: &[u8]) -> Result<(), DeviceError<Error>> {
                self.transaction(&mut [Operation::Write(bytes)]).await
            }

            pub async fn write_read(
                &mut self,
                write: &[u8],
                read: &mut [u8],
            ) -> Result<(), DeviceError<Error>> {
                self.transaction(&mut [Operation::Write(write), Operation::Read(read)])
                    .await
            }
        }
    };
}
