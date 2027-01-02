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

//! The clock and pad claim seam shared by every chip HAL.
//!
//! A controller core does not own the clock tree on any supported family. It asks
//! for a clock gate to be opened and closed, and for its pads to be routed. Who
//! answers is the backend: the chip's own registers (STM32MP2), the secure stage's
//! CMSE services (i.MX 93), or the System Manager over SCMI (i.MX 95/952).
//! **No backend changes a clock rate or parent.** Rates belong to the board's
//! firmware or to Linux, and drivers read them.
//!
//! The edges point one way: backends depend on this crate, and no chip HAL depends
//! on a backend. Each chip HAL holds one [`Claims`] slot. Generated `init()` (or
//! user code) installs a backend there, and driver constructors claim through it.
//! When no backend is installed, the chip HAL's fallback answers. On STM32MP2 that is
//! the built-in register path; on i.MX 95/952 it is [`ClaimError::NoBackend`].
//!
//! The seam counts references per [`ClockKey`], so a gate several instances share
//! is opened by the first claim and closed by the last release. The backend sees
//! only those two edges. The calls are blocking, because constructors are
//! synchronous.

use core::cell::RefCell;

use critical_section::Mutex;

use crate::pinctrl::{Mux, PadApplier, PadError, PadId, PinConfig};

/// A chip's identifier for a clock gate: an RCC gate index on STM32MP2, an LPCG
/// offset on i.MX 93, a System Manager clock id on i.MX 95/952.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct ClockKey(pub u32);

/// Why a claim was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[non_exhaustive]
pub enum ClaimError {
    /// The platform does not grant this resource to the current core: the RIF CID
    /// filter names another compartment, or the secure stage's table has no entry.
    NotGranted,
    /// No backend is installed and the chip has no built-in one.
    NoBackend,
    /// The backend is serving another claim, or claims are outstanding where the
    /// operation needs none.
    Busy,
    /// The backend did not answer in time.
    TimedOut,
    /// The backend refused with its own status code (an SCMI status, for example).
    Denied(i32),
    /// The backend could not complete the exchange: its channel to the platform
    /// failed or the answer broke the protocol. Not a refusal.
    Failed,
}

impl core::fmt::Display for ClaimError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::NotGranted => f.write_str("resource is not granted to this core"),
            Self::NoBackend => f.write_str("no claim backend is installed"),
            Self::Busy => f.write_str("claim backend is busy"),
            Self::TimedOut => f.write_str("claim backend timed out"),
            Self::Denied(status) => write!(f, "claim denied with status {status}"),
            Self::Failed => f.write_str("claim backend exchange failed"),
        }
    }
}

impl core::error::Error for ClaimError {}

/// A blocking clock-gate and pad backend.
///
/// Implementations only open and close gates. They never change a rate or a parent.
pub trait ClaimBackend: PadApplier {
    /// Open the gate. Called once per key, on the first claim.
    fn clock_enable(&mut self, key: ClockKey) -> Result<(), ClaimError>;

    /// Close the gate. Called once per key, on the last release.
    fn clock_disable(&mut self, key: ClockKey) -> Result<(), ClaimError>;
}

/// An installed backend.
pub type Backend = &'static mut (dyn ClaimBackend + Send);

enum Slot {
    Empty,
    Ready(Backend),
    InUse,
}

#[derive(Clone, Copy)]
struct Count {
    key: ClockKey,
    users: u16,
}

struct State<const N: usize> {
    slot: Slot,
    counts: [Option<Count>; N],
}

impl<const N: usize> State<N> {
    fn held(&self) -> bool {
        self.counts.iter().any(Option::is_some)
    }

    fn find(&mut self, key: ClockKey) -> Option<&mut Count> {
        self.counts
            .iter_mut()
            .flatten()
            .find(|count| count.key == key)
    }

    fn insert(&mut self, key: ClockKey) {
        let free = consortium_core::log::unwrap!(
            self.counts.iter_mut().find(|count| count.is_none()),
            "claim table is full"
        );
        *free = Some(Count { key, users: 1 });
    }

    fn remove(&mut self, key: ClockKey) {
        if let Some(count) = self
            .counts
            .iter_mut()
            .find(|count| count.is_some_and(|count| count.key == key))
        {
            *count = None;
        }
    }
}

/// A chip HAL's claim slot: the installed backend and the per-key reference counts.
///
/// `N` bounds how many distinct keys can be held at once. Exceeding it is a sizing
/// bug in the chip HAL and panics.
pub struct Claims<const N: usize> {
    state: Mutex<RefCell<State<N>>>,
}

impl<const N: usize> Default for Claims<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> Claims<N> {
    /// An empty slot with no claims held.
    pub const fn new() -> Self {
        Self {
            state: Mutex::new(RefCell::new(State {
                slot: Slot::Empty,
                counts: [None; N],
            })),
        }
    }

    /// Install the backend. Returns it unchanged if one is already installed or a
    /// claim is held, since that claim's release would then reach the wrong backend.
    pub fn install(&self, backend: Backend) -> Result<(), Backend> {
        critical_section::with(|cs| {
            let mut state = self.state.borrow_ref_mut(cs);
            if matches!(state.slot, Slot::Empty) && !state.held() {
                state.slot = Slot::Ready(backend);
                Ok(())
            } else {
                Err(backend)
            }
        })
    }

    /// Remove the backend. Refused with [`ClaimError::Busy`] while it is serving a
    /// call or any claim is held.
    pub fn take(&self) -> Result<Backend, ClaimError> {
        critical_section::with(|cs| {
            let mut state = self.state.borrow_ref_mut(cs);
            match state.slot {
                Slot::Empty => Err(ClaimError::NoBackend),
                Slot::InUse => Err(ClaimError::Busy),
                Slot::Ready(_) if state.held() => Err(ClaimError::Busy),
                Slot::Ready(_) => match core::mem::replace(&mut state.slot, Slot::Empty) {
                    Slot::Ready(backend) => Ok(backend),
                    _ => consortium_core::log::unreachable!(),
                },
            }
        })
    }

    /// Claim `key`. The first claim opens the gate through the backend, or through
    /// `fallback` when none is installed. `fallback` runs inside a critical section.
    pub fn enable(
        &self,
        key: ClockKey,
        fallback: impl FnOnce() -> Result<(), ClaimError>,
    ) -> Result<(), ClaimError> {
        let backend = critical_section::with(|cs| {
            let mut state = self.state.borrow_ref_mut(cs);
            if let Some(count) = state.find(key) {
                count.users = consortium_core::log::unwrap!(
                    count.users.checked_add(1),
                    "claim reference count overflow"
                );
                return Ok(None);
            }
            match core::mem::replace(&mut state.slot, Slot::InUse) {
                Slot::Ready(backend) => Ok(Some(backend)),
                Slot::Empty => {
                    state.slot = Slot::Empty;
                    fallback()?;
                    state.insert(key);
                    Ok(None)
                }
                Slot::InUse => Err(ClaimError::Busy),
            }
        })?;
        let Some(backend) = backend else {
            return Ok(());
        };
        // The backend may block (an SCMI exchange), so it runs outside the section.
        let result = backend.clock_enable(key);
        critical_section::with(|cs| {
            let mut state = self.state.borrow_ref_mut(cs);
            state.slot = Slot::Ready(backend);
            if result.is_ok() {
                state.insert(key);
            }
        });
        result
    }

    /// Add a reference to a key that is already held. Never calls a backend.
    ///
    /// # Panics
    ///
    /// Panics if `key` is not held.
    pub fn retain(&self, key: ClockKey) {
        critical_section::with(|cs| {
            let mut state = self.state.borrow_ref_mut(cs);
            let count = consortium_core::log::unwrap!(
                state.find(key),
                "retained a clock that is not claimed"
            );
            count.users = consortium_core::log::unwrap!(
                count.users.checked_add(1),
                "claim reference count overflow"
            );
        });
    }

    /// Release `key`. The last release closes the gate through the backend, or
    /// through `fallback` when none is installed. The reference is gone even if
    /// closing fails.
    ///
    /// # Panics
    ///
    /// Panics if `key` is not held.
    pub fn disable(
        &self,
        key: ClockKey,
        fallback: impl FnOnce() -> Result<(), ClaimError>,
    ) -> Result<(), ClaimError> {
        let backend = critical_section::with(|cs| {
            let mut state = self.state.borrow_ref_mut(cs);
            let count = consortium_core::log::unwrap!(
                state.find(key),
                "released a clock that is not claimed"
            );
            count.users -= 1;
            if count.users > 0 {
                return Ok(None);
            }
            state.remove(key);
            match core::mem::replace(&mut state.slot, Slot::InUse) {
                Slot::Ready(backend) => Ok(Some(backend)),
                Slot::Empty => {
                    state.slot = Slot::Empty;
                    fallback().map(|()| None)
                }
                Slot::InUse => Err(ClaimError::Busy),
            }
        })?;
        let Some(backend) = backend else {
            return Ok(());
        };
        let result = backend.clock_disable(key);
        critical_section::with(|cs| self.state.borrow_ref_mut(cs).slot = Slot::Ready(backend));
        result
    }

    /// Apply a pad route through the backend, or through `fallback` when none is
    /// installed. `fallback` runs outside any critical section.
    ///
    /// # Safety
    ///
    /// The caller owns the pad, and `mux` describes a valid route for it.
    pub unsafe fn apply_pad(
        &self,
        pad: PadId,
        mux: Mux,
        config: &[PinConfig],
        fallback: impl FnOnce() -> Result<(), PadError>,
    ) -> Result<(), PadError> {
        let backend = critical_section::with(|cs| {
            let mut state = self.state.borrow_ref_mut(cs);
            match core::mem::replace(&mut state.slot, Slot::InUse) {
                Slot::Ready(backend) => Ok(Some(backend)),
                Slot::Empty => {
                    state.slot = Slot::Empty;
                    Ok(None)
                }
                Slot::InUse => Err(PadError::ApplierBusy),
            }
        })?;
        let Some(backend) = backend else {
            return fallback();
        };
        // SAFETY: Forwarded from the caller.
        let result = unsafe { backend.apply(pad, mux, config) };
        critical_section::with(|cs| self.state.borrow_ref_mut(cs).slot = Slot::Ready(backend));
        result
    }
}

#[cfg(test)]
mod tests {
    extern crate std;

    use std::{boxed::Box, vec::Vec};

    use super::*;

    #[derive(Default)]
    struct Fake {
        calls: Vec<(&'static str, u32)>,
        refuse: Option<u32>,
    }

    impl PadApplier for Fake {
        unsafe fn apply(
            &mut self,
            _pad: PadId,
            _mux: Mux,
            _config: &[PinConfig],
        ) -> Result<(), PadError> {
            self.calls.push(("pad", 0));
            Ok(())
        }
    }

    impl ClaimBackend for Fake {
        fn clock_enable(&mut self, key: ClockKey) -> Result<(), ClaimError> {
            self.calls.push(("enable", key.0));
            if self.refuse == Some(key.0) {
                Err(ClaimError::Denied(-3))
            } else {
                Ok(())
            }
        }

        fn clock_disable(&mut self, key: ClockKey) -> Result<(), ClaimError> {
            self.calls.push(("disable", key.0));
            Ok(())
        }
    }

    fn fake(refuse: Option<u32>) -> (&'static mut Fake, *const Fake) {
        let fake = Box::leak(Box::new(Fake {
            calls: Vec::new(),
            refuse,
        }));
        let ptr = &raw const *fake;
        (fake, ptr)
    }

    fn never() -> Result<(), ClaimError> {
        panic!("fallback used with a backend installed")
    }

    #[test]
    fn counts_references_and_calls_the_backend_on_edges_only() {
        let claims = Claims::<4>::new();
        let (backend, seen) = fake(None);
        assert!(claims.install(backend).is_ok());
        claims.enable(ClockKey(7), never).unwrap();
        claims.enable(ClockKey(7), never).unwrap();
        claims.retain(ClockKey(7));
        claims.enable(ClockKey(9), never).unwrap();
        claims.disable(ClockKey(7), never).unwrap();
        claims.disable(ClockKey(7), never).unwrap();
        claims.disable(ClockKey(9), never).unwrap();
        claims.disable(ClockKey(7), never).unwrap();
        // SAFETY: The backend is leaked and only read after the last call.
        let calls = unsafe { &(*seen).calls };
        assert_eq!(
            calls.as_slice(),
            [("enable", 7), ("enable", 9), ("disable", 9), ("disable", 7)]
        );
    }

    #[test]
    fn a_refusal_holds_nothing() {
        let claims = Claims::<4>::new();
        let (backend, _) = fake(Some(5));
        assert!(claims.install(backend).is_ok());
        assert_eq!(
            claims.enable(ClockKey(5), never),
            Err(ClaimError::Denied(-3))
        );
        // Nothing is held, so the backend can be taken back.
        assert!(claims.take().is_ok());
    }

    #[test]
    fn without_a_backend_the_fallback_answers() {
        let claims = Claims::<2>::new();
        let mut opened = 0;
        claims
            .enable(ClockKey(1), || {
                opened += 1;
                Ok(())
            })
            .unwrap();
        claims.enable(ClockKey(1), || unreachable!()).unwrap();
        assert_eq!(opened, 1);
        assert_eq!(
            claims.enable(ClockKey(2), || Err(ClaimError::NoBackend)),
            Err(ClaimError::NoBackend)
        );
        claims.disable(ClockKey(1), || unreachable!()).unwrap();
        let mut closed = false;
        claims
            .disable(ClockKey(1), || {
                closed = true;
                Ok(())
            })
            .unwrap();
        assert!(closed);
    }

    #[test]
    fn install_and_take_are_refused_while_claims_are_held() {
        let claims = Claims::<2>::new();
        claims.enable(ClockKey(3), || Ok(())).unwrap();
        let (backend, _) = fake(None);
        let backend = claims.install(backend).unwrap_err();
        claims.disable(ClockKey(3), || Ok(())).unwrap();
        assert!(claims.install(backend).is_ok());
        claims.enable(ClockKey(3), never).unwrap();
        assert_eq!(claims.take().err(), Some(ClaimError::Busy));
        claims.disable(ClockKey(3), never).unwrap();
        assert!(claims.take().is_ok());
        assert_eq!(claims.take().err(), Some(ClaimError::NoBackend));
    }

    #[test]
    fn a_claim_made_from_inside_the_backend_is_busy() {
        static CLAIMS: Claims<2> = Claims::new();

        struct Reentrant;
        impl PadApplier for Reentrant {
            unsafe fn apply(
                &mut self,
                _pad: PadId,
                _mux: Mux,
                _config: &[PinConfig],
            ) -> Result<(), PadError> {
                Ok(())
            }
        }
        impl ClaimBackend for Reentrant {
            fn clock_enable(&mut self, _key: ClockKey) -> Result<(), ClaimError> {
                assert_eq!(CLAIMS.enable(ClockKey(2), never), Err(ClaimError::Busy));
                assert_eq!(CLAIMS.take().err(), Some(ClaimError::Busy));
                Ok(())
            }
            fn clock_disable(&mut self, _key: ClockKey) -> Result<(), ClaimError> {
                Ok(())
            }
        }

        assert!(CLAIMS.install(Box::leak(Box::new(Reentrant))).is_ok());
        CLAIMS.enable(ClockKey(1), never).unwrap();
        let pad = PadId {
            name: "TEST",
            bank: None,
        };
        // SAFETY: The fake backend performs no hardware access.
        unsafe { CLAIMS.apply_pad(pad, Mux::Gpio, &[], || unreachable!()) }.unwrap();
        CLAIMS.disable(ClockKey(1), never).unwrap();
    }
}
