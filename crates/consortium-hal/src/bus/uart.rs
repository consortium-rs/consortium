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

//! Probe-time settings for the device attached to one UART.

/// An attached UART device's default and maximum baud rates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct DeviceHwConfig {
    pub baud: u32,
    pub max_baud: Option<u32>,
}

/// Payload bits per character, exclusive of parity and stop bits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[repr(u8)]
pub enum DataBits {
    Seven = 7,
    #[default]
    Eight = 8,
    Nine = 9,
    Ten = 10,
}

/// Parity bit appended to each character.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Parity {
    #[default]
    None,
    Even,
    Odd,
}

/// Stop-bit duration.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum StopBits {
    Half,
    #[default]
    One,
    OneAndHalf,
    Two,
}

/// UART hardware flow control.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum FlowControl {
    #[default]
    None,
    RtsCts,
}

/// Driver-enable signal polarity for an RS-485 transceiver.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum DePolarity {
    #[default]
    ActiveHigh,
    ActiveLow,
}

/// Automatic RS-485 driver enable during transmission.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct DriverEnable {
    pub polarity: DePolarity,
    /// Sample clocks between asserting DE and the start bit.
    pub assert_time: u8,
    /// Sample clocks between the last stop bit and deasserting DE.
    pub deassert_time: u8,
}

/// Sampling clocks per bit. Low-power STM32 UARTs use their own baud generator.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Oversampling {
    #[default]
    By16,
    By8,
}

/// UART line settings. The default is 115200 baud, eight data bits, no parity
/// and one stop bit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Config {
    pub baudrate: u32,
    pub data_bits: DataBits,
    pub parity: Parity,
    pub stop_bits: StopBits,
    pub flow_control: FlowControl,
    pub driver_enable: Option<DriverEnable>,
    pub half_duplex: bool,
    pub swap_rx_tx: bool,
    pub invert_rx: bool,
    pub invert_tx: bool,
    pub oversampling: Oversampling,
    pub detect_break: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            baudrate: 115_200,
            data_bits: DataBits::Eight,
            parity: Parity::None,
            stop_bits: StopBits::One,
            flow_control: FlowControl::None,
            driver_enable: None,
            half_duplex: false,
            swap_rx_tx: false,
            invert_rx: false,
            invert_tx: false,
            oversampling: Oversampling::By16,
            detect_break: false,
        }
    }
}

/// Proof that the RTS and CTS signals are routed for UART instance `T`.
pub struct RtsCts<T>(core::marker::PhantomData<T>);

impl<T> RtsCts<T> {
    /// # Safety
    /// The platform must have routed this instance's RTS and CTS pads and must
    /// keep those routes reserved for this UART assignment.
    #[doc(hidden)]
    pub const unsafe fn new() -> Self {
        Self(core::marker::PhantomData)
    }
}

/// Proof that the automatic driver-enable signal is routed for UART instance `T`.
pub struct De<T>(core::marker::PhantomData<T>);

impl<T> De<T> {
    /// # Safety
    /// The platform must have routed this instance's DE (or transmit RTS) pad
    /// and must keep that route reserved for this UART assignment.
    #[doc(hidden)]
    pub const unsafe fn new() -> Self {
        Self(core::marker::PhantomData)
    }
}
