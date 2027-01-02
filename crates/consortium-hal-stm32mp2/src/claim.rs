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

//! Clock-gate and pad claims through the shared seam.
//!
//! Driver constructors claim the RCC gate of the instance they consume, and the
//! returned [`Claim`] releases it when the driver is dropped. Safe constructors also
//! [`check`] the instance's RIF CID filter first, so an instance granted to another
//! compartment is refused before any register is touched.
//!
//! STM32MP2 has a built-in backend, used when nothing is [`install`]ed: the claim
//! writes the gate's `PERxCFGR` enable bit through [`rcc::enable`](crate::rcc), and
//! pads go through the GPIO registers. Generated `init()` installs nothing on this
//! family. No path changes a clock rate: TF-A/OP-TEE program the tree.

pub use consortium_hal::claim::{Backend, ClaimBackend, ClaimError, ClockKey};

use consortium_hal::claim::Claims;

use crate::rcc::{Gate, Gated};

/// Distinct gates one core can hold at once. RCC has about 120; a controller core
/// drives far fewer.
const SLOTS: usize = 32 + 12; // Up to twelve additional GPIO banks.

static CLAIMS: Claims<SLOTS> = Claims::new();

/// Install a backend in place of the built-in register path. Returns it unchanged
/// if one is installed or any claim is held.
pub fn install(backend: Backend) -> Result<(), Backend> {
    CLAIMS.install(backend)
}

/// Remove the installed backend. Refused with [`ClaimError::Busy`] while any claim
/// is held.
pub fn take() -> Result<Backend, ClaimError> {
    CLAIMS.take()
}

/// Check that the instance's RIF CID filter grants it to this core.
///
/// Disabled filtering is accepted (with a `defmt` warning); another static CID or
/// semaphore filtering is [`ClaimError::NotGranted`].
pub fn check<T: crate::rif::Peripheral>() -> Result<(), ClaimError> {
    crate::rif::require_peripheral::<T>().map_err(|_| ClaimError::NotGranted)
}

/// The seam's key for an RCC gate: its index in the chip's gate table.
pub const fn key(gate: Gate) -> ClockKey {
    ClockKey(gate.index() as u32)
}

/// Claim the instance's RCC gate. The first claim of a gate opens it.
///
/// This does not check the RIF CID filter; safe constructors call [`check`] first.
/// The built-in path cannot fail, so an error comes only from an installed backend.
pub fn enable<T: Gated>() -> Result<Claim, ClaimError> {
    enable_gate(T::RCC)
}

pub(crate) fn enable_gate(gate: Gate) -> Result<Claim, ClaimError> {
    CLAIMS.enable(key(gate), || {
        open(gate);
        Ok(())
    })?;
    Ok(Claim { gate })
}

/// Claim a GPIO bank by the base supplied by the generated pad or bank binding.
pub(crate) fn gpio_bank(base: usize) -> Result<Option<Claim>, ClaimError> {
    crate::chip::gpio_gate(base).map(enable_gate).transpose()
}

// MP25 reuses the M33 singleton map on the CM0+, where GPIOZ has no RCC gate.
#[cfg(feature = "stm32mp25x")]
pub(crate) fn is_cortex_m0_plus() -> bool {
    #[cfg(all(target_arch = "arm", target_os = "none"))]
    {
        // SAFETY: SCB.CPUID is an architecturally defined read-only register.
        let cpuid = unsafe { core::ptr::read_volatile(0xE000_ED00 as *const u32) };
        cpuid >> 4 & 0xFFF == 0xC60
    }
    #[cfg(not(all(target_arch = "arm", target_os = "none")))]
    false
}

/// Apply a pad route through the installed backend, or the GPIO registers.
///
/// # Safety
///
/// The caller owns the pad, and `mux` describes a valid route for it.
pub(crate) unsafe fn apply_pad(
    pad: consortium_hal::pinctrl::PadId,
    mux: consortium_hal::pinctrl::Mux,
    config: &[consortium_hal::pinctrl::PinConfig],
) -> Result<(), consortium_hal::pinctrl::PadError> {
    use consortium_hal::pinctrl::PadApplier;
    let registers = || {
        // SAFETY: Forwarded from the caller.
        unsafe { crate::pinctrl::Registers.apply(pad, mux, config) }
    };
    // SAFETY: Forwarded from the caller.
    unsafe { CLAIMS.apply_pad(pad, mux, config, registers) }
}

#[cfg(all(target_arch = "arm", target_os = "none"))]
fn open(gate: Gate) {
    // SAFETY: The constructor consumed a singleton of an instance behind this gate,
    // and safe constructors checked its RIF grant. Shared gates are reference
    // counted by the seam and by `rcc::enable`.
    unsafe { crate::rcc::enable(gate) };
}

#[cfg(all(target_arch = "arm", target_os = "none"))]
fn close(gate: Gate) {
    // SAFETY: The last claim of this gate is being released, so no driver uses
    // the hardware behind it. `rcc::disable` restores the enable bit it found.
    unsafe { crate::rcc::disable(gate) };
}

// Host builds have no RCC to write; drivers run against fake register images.
#[cfg(not(all(target_arch = "arm", target_os = "none")))]
fn open(_gate: Gate) {}

#[cfg(not(all(target_arch = "arm", target_os = "none")))]
fn close(_gate: Gate) {}

/// A held reference to an RCC gate. Dropping it releases the reference, and the
/// last release closes the gate.
#[must_use = "dropping a claim releases the clock gate"]
pub struct Claim {
    gate: Gate,
}

impl Claim {
    /// The claimed gate.
    pub const fn gate(&self) -> Gate {
        self.gate
    }

    /// Take a second reference to the same gate, for a driver half. Never calls a
    /// backend.
    pub(crate) fn duplicate(&self) -> Self {
        CLAIMS.retain(key(self.gate));
        Self { gate: self.gate }
    }
}

impl core::fmt::Debug for Claim {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Claim")
            .field("gate", &self.gate.index())
            .finish()
    }
}

impl Drop for Claim {
    fn drop(&mut self) {
        let gate = self.gate;
        // A failed close leaves the gate open, which is safe; the reference is gone.
        let _ = CLAIMS.disable(key(gate), || {
            close(gate);
            Ok(())
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::peripherals::{FDCAN1, FDCAN2, TIM2};

    #[test]
    fn shared_gates_share_one_key() {
        assert_eq!(key(FDCAN1::RCC), key(FDCAN2::RCC));
        assert_ne!(key(FDCAN1::RCC), key(TIM2::RCC));
    }

    #[test]
    fn a_duplicate_is_a_second_reference() {
        // Releasing a gate that is not held panics, so dropping both proves the
        // duplicate took its own reference.
        let tim = enable::<TIM2>().unwrap();
        let half = tim.duplicate();
        drop(tim);
        drop(half);
    }
}
