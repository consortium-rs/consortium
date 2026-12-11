//! Clock-gate and pad claims through the shared seam.
//!
//! The installed backend answers pad routes now. On i.MX 93 it will be
//! `consortium-pmi-cmse`'s CMSE services and on i.MX 95/952
//! `consortium-pmi-scmi`'s System Manager agent; neither changes a clock rate.
//! Per-instance clock keys (`Claimable`) arrive with those backends (C10.5, C11.3).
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
