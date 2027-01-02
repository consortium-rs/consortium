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

//! Pad identity, mux metadata, and electrical configuration.

use crate::{Peri, PeripheralType};

/// One electrical setting for a pin.
///
/// The common subset every backend is expected to understand, plus
/// [`Vendor`](Self::Vendor) for anything platform-specific.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[non_exhaustive]
pub enum PinConfig {
    /// No pull resistor.
    BiasDisable,
    /// Enable the pull-up.
    PullUp,
    /// Enable the pull-down.
    PullDown,
    /// Open-drain output.
    OpenDrain,
    /// Push-pull output.
    PushPull,
    /// Drive strength, in the backend's unit.
    DriveStrength(u32),
    /// Slew rate, in the backend's unit.
    SlewRate(u32),
    /// Schmitt-trigger input on or off.
    InputSchmitt(bool),
    /// A platform-specific setting: `kind` and `value` are passed to the
    /// backend unchanged (an SCMI backend sends them as one type/value pair).
    Vendor {
        /// Backend-defined configuration type.
        kind: u8,
        /// Backend-defined value.
        value: u32,
    },
}

/// Portable pad output speed. The chip HAL maps each grade to register fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Speed {
    Low,
    Medium,
    High,
    VeryHigh,
}

/// Physical pad metadata. The bank address is populated for STM32 GPIO pads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct PadId {
    pub name: &'static str,
    pub bank: Option<(usize, u8)>,
}

/// A generated pad singleton.
///
/// # Safety
///
/// Its identity must describe the unique physical pad owned by the singleton.
pub unsafe trait Pad: PeripheralType {
    const ID: PadId;
}

/// How a signal is routed to a pad.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Mux {
    Af(u8),
    Additional,
    Analog,
    Gpio,
    Iomuxc {
        mux: u16,
        mode: u8,
        input: Option<(u16, u8)>,
        config: u16,
        sion: bool,
    },
}

/// How a chip lays out its i.MX IOMUXC, for a backend that applies
/// [`Mux::Iomuxc`] routes without writing the registers itself (the i.MX 95/952
/// System Manager over SCMI).
///
/// The chip HAL supplies it; the backend reads nothing else chip-specific.
#[derive(Clone, Copy, Debug)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct IomuxcLayout {
    /// Offset of the first input-select (daisy) register. The route's input
    /// offset minus this, over four, is the daisy id.
    pub daisy_base: u16,
    /// The pad-control `(mask, value)` the settings write: bits outside `mask`
    /// keep their current value.
    pub pad_control: PadControl,
}

/// Encode settings as the pad-control `(mask, value)` they write.
pub type PadControl = fn(&[PinConfig]) -> Result<(u32, u32), PadError>;

/// A legal route between a pad and a peripheral signal.
///
/// # Safety
///
/// The mux must describe the actual route for this pad, peripheral and signal.
pub unsafe trait PinFor<T, S>: Pad {
    const MUX: Mux;
}

/// Errors from a pad applier.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[non_exhaustive]
pub enum PadError {
    UnsupportedMux,
    UnsupportedConfig(PinConfig),
    NoApplier,
    ApplierBusy,
    Denied(i32),
    TimedOut,
    /// The backend could not complete the exchange with whoever applies the
    /// route (a transport or protocol fault). Not a refusal.
    Failed,
    /// The GPIO bank clock could not be claimed before accessing the pad.
    BankClock(crate::claim::ClaimError),
}

impl PadError {
    /// Report a refusal or configuration error against the manifest entry.
    pub fn panic_for(&self, entry: impl core::fmt::Display) -> ! {
        match self {
            Self::Denied(_)
            | Self::BankClock(
                crate::claim::ClaimError::NotGranted | crate::claim::ClaimError::Denied(_),
            ) => panic!("{entry}: not granted"),
            error => panic!("{entry}: {error:?}"),
        }
    }
}

/// A failure to route one signal in an `assign_pins!` invocation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct AssignError {
    /// The signal key written in the invocation (for example, `TX`).
    pub signal: &'static str,
    pub pad: PadId,
    pub error: PadError,
}

impl AssignError {
    /// Report the failure against the manifest peripheral entry.
    pub fn panic_for(&self, peripheral: &str) -> ! {
        struct SignalKey(&'static str);
        impl core::fmt::Display for SignalKey {
            fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
                use core::fmt::Write;
                for ch in self.0.chars() {
                    f.write_char(ch.to_ascii_lowercase())?;
                }
                Ok(())
            }
        }
        let signal = SignalKey(self.signal.strip_prefix('_').unwrap_or(self.signal));
        self.error
            .panic_for(format_args!("{peripheral}.pin.{signal}"))
    }
}

/// Capture the consumed pad's identity before invoking a typed route.
#[doc(hidden)]
pub fn with_pad<P: Pad, T>(
    signal: &'static str,
    pad: Peri<'static, P>,
    assign: impl FnOnce(Peri<'static, P>) -> Result<T, PadError>,
) -> Result<T, AssignError> {
    assign(pad).map_err(|error| AssignError {
        signal,
        pad: P::ID,
        error,
    })
}

/// A blocking pin-control backend.
pub trait PadApplier {
    /// Apply the route and settings in order.
    ///
    /// # Safety
    ///
    /// The caller owns the pad, and the mux describes a valid route for it on
    /// this platform.
    unsafe fn apply(&mut self, pad: PadId, mux: Mux, configs: &[PinConfig])
    -> Result<(), PadError>;
}

/// Consume the pad and configure it for a signal of the borrowed peripheral.
pub fn assign_with<T: PeripheralType, S, P: PinFor<T, S>>(
    applier: &mut (impl PadApplier + ?Sized),
    _owner: &Peri<'_, T>,
    _pad: Peri<'static, P>,
    config: &[PinConfig],
) -> Result<(), PadError> {
    // SAFETY: The consumed pad owns this identity and PinFor supplies its route.
    unsafe { applier.apply(P::ID, P::MUX, config) }
}

/// Used by the chip HALs to export their common assignment syntax.
#[doc(hidden)]
#[macro_export]
macro_rules! __assign_pins {
    ($chip:ident; with $applier:expr, $owner:expr, { $($key:ident : $pad:expr $(=> [$($cfg:expr),* $(,)?])?),* $(,)? }) => {{
        (|| -> ::core::result::Result<(), $crate::pinctrl::AssignError> {
            let owner = $owner;
            let applier = $applier;
            $($crate::pinctrl::with_pad(stringify!($key), $pad, |pad| {
                $chip::pinctrl::assign_with::<_, $chip::signal::$key, _>(
                    &mut *applier, owner, pad, &[$($($cfg),*)?],
                )
            })?;)*
            Ok(())
        })()
    }};
    ($chip:ident; $owner:expr, { $($key:ident : $pad:expr $(=> [$($cfg:expr),* $(,)?])?),* $(,)? }) => {{
        (|| -> ::core::result::Result<(), $crate::pinctrl::AssignError> {
            let owner = $owner;
            $($crate::pinctrl::with_pad(stringify!($key), $pad, |pad| {
                $chip::pinctrl::assign::<_, $chip::signal::$key, _>(
                    owner, pad, &[$($($cfg),*)?],
                )
            })?;)*
            Ok(())
        })()
    }};
}

/// Supply a pad identity from the generated chip database.
#[doc(hidden)]
#[macro_export]
macro_rules! __pad {
    ($chip:ident; $pad:ident, $bank:expr) => {
        // SAFETY: The generated record identifies this singleton's physical pad.
        unsafe impl $crate::pinctrl::Pad for $chip::peripherals::$pad {
            const ID: $crate::pinctrl::PadId = $crate::pinctrl::PadId {
                name: stringify!($pad),
                bank: $bank,
            };
        }
    };
}

/// Supply a pin route from the generated chip database.
#[doc(hidden)]
#[macro_export]
macro_rules! __pin_for {
    ($chip:ident; $pad:ident, $owner:ident, $signal:ident, $($mux:tt)*) => {
        // SAFETY: The database supplies this pad's route to this instance and signal.
        unsafe impl $crate::pinctrl::PinFor<$chip::peripherals::$owner, $chip::signal::$signal>
            for $chip::peripherals::$pad
        {
            const MUX: $crate::pinctrl::Mux = $crate::pinctrl::Mux::$($mux)*;
        }
    };
}
