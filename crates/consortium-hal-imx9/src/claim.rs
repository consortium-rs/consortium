//! Clock-gate and pad claims through the shared seam.
//!
//! The installed backend answers pad routes now. On i.MX 93 it will be
//! `consortium-pmi-cmse`'s CMSE services and on i.MX 95/952
//! `consortium-pmi-scmi`'s System Manager agent; neither changes a clock rate.
//! i.MX 93's LPCG keys are generated now. GPIO banks use them through this seam.
//!
//! With nothing installed, i.MX 93 routes pads through the secure IOMUXC alias,
//! and i.MX 95/952 refuses with [`PadError::NoApplier`]: the System Manager owns
//! its pads.

pub use consortium_hal::claim::{Backend, ClaimBackend, ClaimError, ClockKey};

use consortium_hal::claim::Claims;

use crate::pinctrl::{Mux, PadError, PadId, PinConfig};

/// Distinct clock keys one core can hold at once.
const SLOTS: usize = 32;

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

pub(crate) struct BankClock {
    key: ClockKey,
    #[cfg(all(feature = "mimx93", target_arch = "arm", target_os = "none"))]
    previous: critical_section::Mutex<core::cell::Cell<Option<crate::clock::GateState>>>,
}

impl BankClock {
    pub(crate) const fn new(key: ClockKey) -> Self {
        Self {
            key,
            #[cfg(all(feature = "mimx93", target_arch = "arm", target_os = "none"))]
            previous: critical_section::Mutex::new(core::cell::Cell::new(None)),
        }
    }

    pub(crate) fn enable(&'static self) -> Result<Claim, ClaimError> {
        CLAIMS.enable(self.key, || {
            #[cfg(all(feature = "mimx93", target_arch = "arm", target_os = "none"))]
            critical_section::with(|cs| {
                self.previous
                    .borrow(cs)
                    .set(Some(crate::clock::open_gate(self.key.0)));
            });
            Ok(())
        })?;
        Ok(Claim(self))
    }
}

/// A held reference to a GPIO bank's clock gate.
#[must_use = "dropping a claim releases the clock gate"]
pub struct Claim(&'static BankClock);

impl Drop for Claim {
    fn drop(&mut self) {
        let _ = CLAIMS.disable(self.0.key, || {
            #[cfg(all(feature = "mimx93", target_arch = "arm", target_os = "none"))]
            critical_section::with(|cs| {
                self.0.previous.borrow(cs).take().unwrap().restore();
            });
            Ok(())
        });
    }
}

/// Apply a pad route through the installed backend, or the chip's fallback.
///
/// # Safety
///
/// The caller owns the pad, and `mux` describes a valid route for it.
pub(crate) unsafe fn apply_pad(pad: PadId, mux: Mux, config: &[PinConfig]) -> Result<(), PadError> {
    let fallback = || {
        #[cfg(feature = "mimx93")]
        {
            // SAFETY: Forwarded from the caller.
            unsafe { crate::pinctrl::apply_registers(pad, mux, config) }
        }
        #[cfg(not(feature = "mimx93"))]
        {
            // TODO(SUP-C3.3): `consortium-pmi-scmi`'s claim backend applies i.MX 95/952
            // pads with SCMI PINCTRL. The System Manager owns IOMUXC, so this core
            // has no register fallback: without that backend every pad is refused.
            Err(PadError::NoApplier)
        }
    };
    // SAFETY: Forwarded from the caller.
    unsafe { CLAIMS.apply_pad(pad, mux, config, fallback) }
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
