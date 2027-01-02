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

//! Apply generated pin routes without taking ownership of the peripheral.

pub use consortium_hal::pinctrl::{
    AssignError, Mux, Pad, PadApplier, PadError, PadId, PinConfig, PinFor, Speed, assign_with,
};

use crate::{Peri, PeripheralType};

/// Assign peripheral signal pins. Each pad is consumed.
///
/// Pass `with &mut applier,` before the owner to use an explicit backend.
#[macro_export]
macro_rules! assign_pins {
    ($($pins:tt)*) => {{
        use $crate as __chip;
        $crate::hal::__assign_pins!(__chip; $($pins)*)
    }};
}

use crate::pac::peripherals::gpio::GPIO;

/// Translate a portable GPIO speed grade to its STM32 OSPEEDR setting.
pub const fn speed(grade: Speed) -> PinConfig {
    PinConfig::SlewRate(match grade {
        Speed::Low => 0,
        Speed::Medium => 1,
        Speed::High => 2,
        Speed::VeryHigh => 3,
    })
}

/// Apply a typed pin route through the installed claim backend, or the GPIO
/// registers when none is installed.
pub fn assign<T: PeripheralType, S, P: PinFor<T, S>>(
    _owner: &Peri<'_, T>,
    _pad: Peri<'static, P>,
    config: &[PinConfig],
) -> Result<(), PadError> {
    // The bank is needed while programming GPIO registers for the alternate route.
    let _claim = if let Some((base, _)) = P::ID.bank {
        crate::claim::gpio_bank(base).map_err(PadError::BankClock)?
    } else {
        None
    };
    // SAFETY: The consumed pad owns this identity and PinFor supplies its route.
    unsafe { crate::claim::apply_pad(P::ID, P::MUX, config) }
}

pub(crate) struct Registers;

impl PadApplier for Registers {
    unsafe fn apply(&mut self, pad: PadId, mux: Mux, config: &[PinConfig]) -> Result<(), PadError> {
        let (base, pin) = pad.bank.ok_or(PadError::UnsupportedMux)?;
        // SAFETY: The generated pad identity supplies the GPIO bank base.
        let port = unsafe { GPIO::from_ptr(base as *mut ()) };
        apply(port, pin, mux, config)
    }
}

pub(crate) fn apply(port: GPIO, pin: u8, mux: Mux, config: &[PinConfig]) -> Result<(), PadError> {
    let mut bias = None;
    let mut drive = None;
    let mut speed = None;
    for &setting in config {
        match setting {
            PinConfig::BiasDisable => bias = Some(0),
            PinConfig::PullUp => bias = Some(1),
            PinConfig::PullDown => bias = Some(2),
            PinConfig::PushPull => drive = Some(0),
            PinConfig::OpenDrain => drive = Some(1),
            PinConfig::SlewRate(rate @ 0..=3) => speed = Some(rate),
            _ => return Err(PadError::UnsupportedConfig(setting)),
        }
    }
    if matches!(mux, Mux::Iomuxc { .. }) {
        return Err(PadError::UnsupportedMux);
    }

    // Other owned pads may share this port's registers with us.
    critical_section::with(|_| {
        let shift = u32::from(pin) * 2;
        if let Some(value) = bias {
            port.PUPDR().modify(|w| field(&mut w.0, shift, 3, value));
        }
        if let Some(value) = drive {
            port.OTYPER()
                .modify(|w| field(&mut w.0, u32::from(pin), 1, value));
        }
        if let Some(value) = speed {
            port.OSPEEDR().modify(|w| field(&mut w.0, shift, 3, value));
        }
        match mux {
            Mux::Af(af) => {
                port.AFR(usize::from(pin / 8))
                    .modify(|w| field(w, u32::from(pin % 8) * 4, 15, u32::from(af)));
                set_mode(port, pin, 2);
            }
            Mux::Analog => set_mode(port, pin, 3),
            Mux::Gpio => set_mode(port, pin, 0),
            Mux::Additional => {}
            Mux::Iomuxc { .. } => consortium_core::log::unreachable!(),
        }
    });
    Ok(())
}

fn field(word: &mut u32, shift: u32, mask: u32, value: u32) {
    *word = (*word & !(mask << shift)) | (value << shift);
}

// Call inside a critical section for shared-bank read-modify-write.
pub(crate) fn set_mode(port: GPIO, pin: u8, mode: u32) {
    port.MODER()
        .modify(|w| field(&mut w.0, u32::from(pin) * 2, 3, mode));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn configures_high_af_and_electrical_fields_without_touching_other_pins() {
        let mut words = [u32::MAX; 12];
        // SAFETY: The backing array covers every GPIO register used by apply.
        let port = unsafe { GPIO::from_ptr(words.as_mut_ptr().cast()) };
        apply(
            port,
            9,
            Mux::Af(7),
            &[
                PinConfig::PullUp,
                PinConfig::OpenDrain,
                PinConfig::SlewRate(1),
            ],
        )
        .unwrap();
        assert_eq!(words[0], u32::MAX ^ (1 << 18));
        assert_eq!(words[1], u32::MAX);
        assert_eq!(words[2], u32::MAX ^ (2 << 18));
        assert_eq!(words[3], u32::MAX ^ (2 << 18));
        assert_eq!(words[8], u32::MAX);
        assert_eq!(words[9], u32::MAX ^ (8 << 4));
    }

    #[test]
    fn unsupported_setting_leaves_registers_unchanged() {
        let mut words = [0u32; 12];
        // SAFETY: The backing array covers every GPIO register used by apply.
        let port = unsafe { GPIO::from_ptr(words.as_mut_ptr().cast()) };
        let invalid = PinConfig::InputSchmitt(true);
        assert_eq!(
            apply(port, 1, Mux::Af(7), &[PinConfig::PullUp, invalid]),
            Err(PadError::UnsupportedConfig(invalid))
        );
        assert_eq!(words, [0; 12]);
    }
}
