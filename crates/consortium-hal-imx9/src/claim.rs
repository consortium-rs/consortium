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

//! Clock and pad ownership through the installed platform backend.

pub use consortium_hal::claim::{Backend, ClaimBackend, ClaimError, ClockKey};

use consortium_hal::claim::Claims;

use crate::pinctrl::{Mux, PadError, PadId, PinConfig};

/// Reserve one slot per listed gate, including shared keys.
#[cfg(feature = "mimx93")]
const SLOTS: usize = crate::chip::LPCG.len();
#[cfg(not(feature = "mimx93"))]
const SLOTS: usize = crate::chip::SCMI_CLOCKS.len();

static CLAIMS: Claims<SLOTS> = Claims::new();

/// Install the backend for generated initialization. Returns it unchanged if one
/// is already installed or a claim is held.
pub fn install(backend: Backend) -> Result<(), Backend> {
    CLAIMS.install(backend)
}

/// Recover the backend. Refused with [`ClaimError::Busy`] while it is serving a
/// call or any claim is held.
pub fn take() -> Result<Backend, ClaimError> {
    CLAIMS.take()
}

/// A singleton with a clock key in the chip's peripheral map.
pub trait Claimable: crate::PeripheralType {
    const CLOCK_KEY: ClockKey;
}

#[cfg(feature = "mimx93")]
macro_rules! lpcg_keys {
    ($($instance:ident => $offset:literal,)*) => {
        $(impl crate::claim::Claimable for crate::peripherals::$instance {
            const CLOCK_KEY: crate::claim::ClockKey = crate::claim::ClockKey($offset);
        })*

        #[cfg(test)]
        #[test]
        fn claim_keys_match_lpcg_table() {
            $(assert_eq!(
                Some(<crate::peripherals::$instance as crate::claim::Claimable>::CLOCK_KEY.0),
                crate::clock::lpcg(stringify!($instance)),
                stringify!($instance),
            );)*
        }
    };
}
#[cfg(feature = "mimx93")]
pub(crate) use lpcg_keys;

/// i.MX 95/952: each instance's own System Manager clock id. Generated from the
/// chip dump for every root that is not shared, which is exactly what
/// [`crate::clock`] lets the seam gate.
#[cfg(not(feature = "mimx93"))]
macro_rules! scmi_keys {
    ($($instance:ident => $id:literal,)*) => {
        $(impl crate::claim::Claimable for crate::peripherals::$instance {
            const CLOCK_KEY: crate::claim::ClockKey = crate::claim::ClockKey($id);
        })*

        #[cfg(test)]
        #[test]
        fn claim_keys_match_scmi_table() {
            $(assert_eq!(
                Some(<crate::peripherals::$instance as crate::claim::Claimable>::CLOCK_KEY.0),
                crate::clock::key(stringify!($instance)),
                stringify!($instance),
            );)*
        }
    };
}
#[cfg(not(feature = "mimx93"))]
pub(crate) use scmi_keys;

/// A controller driver whose singleton may own a clock gate: an LPCG on
/// i.MX 93, a System Manager clock on i.MX 95/952.
pub(crate) trait Clocked {
    const KEY: Option<u32>;
}

macro_rules! clocked {
    ($instance:ident) => {
        impl crate::claim::Clocked for crate::peripherals::$instance {
            const KEY: Option<u32> = crate::clock::key(stringify!($instance));
        }

        impl crate::clock::Clocked for crate::peripherals::$instance {
            const NAME: &'static str = stringify!($instance);
        }
    };
}
pub(crate) use clocked;

pub(crate) fn enable<T: Clocked>() -> Result<Claim, ClaimError> {
    Claim::acquire(T::KEY.map(ClockKey))
}

pub(crate) struct BankClock(ClockKey);

impl BankClock {
    pub(crate) const fn new(key: ClockKey) -> Self {
        Self(key)
    }

    pub(crate) fn enable(&self) -> Result<Claim, ClaimError> {
        Claim::acquire(Some(self.0))
    }
}

/// A held reference to a peripheral clock gate.
#[must_use = "dropping a claim releases the clock gate"]
pub struct Claim(Option<ClockKey>);

impl Claim {
    fn acquire(key: Option<ClockKey>) -> Result<Self, ClaimError> {
        if let Some(key) = key {
            CLAIMS.enable(key, || Err(ClaimError::NoBackend))?;
        }
        Ok(Self(key))
    }

    pub(crate) fn retain(&self) -> Self {
        if let Some(key) = self.0 {
            CLAIMS.retain(key);
        }
        Self(self.0)
    }

    #[cfg(test)]
    pub(crate) const fn unclaimed() -> Self {
        Self(None)
    }
}

impl Drop for Claim {
    fn drop(&mut self) {
        if let Some(key) = self.0 {
            let _ = CLAIMS.disable(key, || Err(ClaimError::NoBackend));
        }
    }
}

/// Apply the route using the installed backend.
pub(crate) unsafe fn apply_pad(pad: PadId, mux: Mux, config: &[PinConfig]) -> Result<(), PadError> {
    // SAFETY: The caller owns the pad, and the route is valid for it.
    unsafe { CLAIMS.apply_pad(pad, mux, config, || Err(PadError::NoApplier)) }
}

/// Register backend for the all-secure i.MX 93 opt-out.
#[cfg(feature = "mimx93")]
pub struct Registers {
    #[cfg(all(target_arch = "arm", target_os = "none"))]
    gates: [Option<(ClockKey, crate::clock::GateState)>; SLOTS],
}

#[cfg(feature = "mimx93")]
impl Registers {
    /// # Safety
    ///
    /// The firmware must be running secure and own the CCM and IOMUXC registers
    /// of the resources it claims. Use one register backend per core.
    pub const unsafe fn new() -> Self {
        Self {
            #[cfg(all(target_arch = "arm", target_os = "none"))]
            gates: [const { None }; SLOTS],
        }
    }
}

#[cfg(feature = "mimx93")]
impl ClaimBackend for Registers {
    fn clock_enable(&mut self, key: ClockKey) -> Result<(), ClaimError> {
        #[cfg(all(target_arch = "arm", target_os = "none"))]
        {
            if !crate::chip::LPCG.iter().any(|&(_, offset)| offset == key.0) {
                return Err(ClaimError::NotGranted);
            }
            let slot = self
                .gates
                .iter_mut()
                .find(|slot| slot.is_none())
                .ok_or(ClaimError::Busy)?;
            *slot = Some((key, crate::clock::open_gate(key.0)));
            Ok(())
        }
        #[cfg(not(all(target_arch = "arm", target_os = "none")))]
        {
            let _ = key;
            Err(ClaimError::NoBackend)
        }
    }

    fn clock_disable(&mut self, key: ClockKey) -> Result<(), ClaimError> {
        #[cfg(all(target_arch = "arm", target_os = "none"))]
        {
            let slot = self
                .gates
                .iter_mut()
                .find(|slot| slot.as_ref().is_some_and(|(held, _)| *held == key))
                .ok_or(ClaimError::NotGranted)?;
            consortium_core::log::unwrap!(slot.take()).1.restore();
            Ok(())
        }
        #[cfg(not(all(target_arch = "arm", target_os = "none")))]
        {
            let _ = key;
            Err(ClaimError::NoBackend)
        }
    }
}

#[cfg(feature = "mimx93")]
impl consortium_hal::pinctrl::PadApplier for Registers {
    unsafe fn apply(&mut self, pad: PadId, mux: Mux, config: &[PinConfig]) -> Result<(), PadError> {
        // SAFETY: The backend is constructed in the secure opt-out; the caller owns the pad.
        unsafe { crate::pinctrl::apply_registers(pad, mux, config) }
    }
}

#[cfg(all(test, not(feature = "mimx93")))]
mod tests {
    use super::*;
    use consortium_hal::pinctrl::PadApplier;

    #[test]
    fn installed_backend_is_recovered_after_an_applier_error() {
        struct Denied;
        impl PadApplier for Denied {
            unsafe fn apply(
                &mut self,
                _pad: PadId,
                _mux: Mux,
                _config: &[PinConfig],
            ) -> Result<(), PadError> {
                assert_eq!(take().err(), Some(ClaimError::Busy));
                Err(PadError::Denied(-3))
            }
        }
        impl ClaimBackend for Denied {
            fn clock_enable(&mut self, _key: ClockKey) -> Result<(), ClaimError> {
                Err(ClaimError::Denied(-3))
            }
            fn clock_disable(&mut self, _key: ClockKey) -> Result<(), ClaimError> {
                Ok(())
            }
        }

        let pad = PadId {
            name: "TEST",
            bank: None,
        };
        // SAFETY: The slot is empty, so this path performs no hardware access.
        let missing = unsafe { apply_pad(pad, Mux::Gpio, &[]) };
        assert_eq!(missing, Err(PadError::NoApplier));

        assert!(install(std::boxed::Box::leak(std::boxed::Box::new(Denied))).is_ok());
        // SAFETY: The fake backend performs no hardware access.
        let result = unsafe { apply_pad(pad, Mux::Gpio, &[]) };
        assert_eq!(result, Err(PadError::Denied(-3)));
        assert!(take().is_ok());
    }
}

#[cfg(all(test, feature = "mimx93"))]
mod imx93_tests {
    use super::*;
    use consortium_hal::pinctrl::PadApplier;
    use std::sync::atomic::{AtomicU32, Ordering};

    #[test]
    fn clock_claim_requires_a_backend_and_split_halves_share_it() {
        static ENABLED: AtomicU32 = AtomicU32::new(0);
        struct Fake;
        impl PadApplier for Fake {
            unsafe fn apply(&mut self, _: PadId, _: Mux, _: &[PinConfig]) -> Result<(), PadError> {
                unreachable!()
            }
        }
        impl ClaimBackend for Fake {
            fn clock_enable(&mut self, key: ClockKey) -> Result<(), ClaimError> {
                assert_eq!(key.0, 0x8500);
                assert_eq!(ENABLED.fetch_add(1, Ordering::Relaxed), 0);
                Ok(())
            }

            fn clock_disable(&mut self, key: ClockKey) -> Result<(), ClaimError> {
                assert_eq!(key.0, 0x8500);
                assert_eq!(ENABLED.fetch_sub(1, Ordering::Relaxed), 1);
                Ok(())
            }
        }

        assert_eq!(
            enable::<crate::peripherals::MU1_MUB>().err(),
            Some(ClaimError::NoBackend)
        );
        assert!(install(std::boxed::Box::leak(std::boxed::Box::new(Fake))).is_ok());
        let first = enable::<crate::peripherals::MU1_MUB>().unwrap();
        let second = enable::<crate::peripherals::MU2_MUB>().unwrap();
        let retained = second.retain();
        drop(first);
        drop(second);
        assert_eq!(ENABLED.load(Ordering::Relaxed), 1);
        drop(retained);
        assert_eq!(ENABLED.load(Ordering::Relaxed), 0);
        assert!(take().is_ok());
    }
}
