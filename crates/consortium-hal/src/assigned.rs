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

//! Ownership of a peripheral together with its platform configuration.

use crate::{Peri, PeripheralType};

/// A peripheral singleton with a hardware configuration type.
pub trait Instance: PeripheralType {
    type Hw;
}

/// A peripheral and the platform configuration applied to that same instance.
pub struct Assigned<'d, T: PeripheralType, H = <T as Instance>::Hw, C = ()> {
    peri: Peri<'d, T>,
    hw: H,
    _claim: C,
}

impl<'d, T: PeripheralType, H> Assigned<'d, T, H> {
    /// Attach the platform assignment to a singleton.
    ///
    /// # Safety
    ///
    /// The configuration must match this instance's manifest entry and platform
    /// setup, including pad routes, clocks, access grants and exclusive memory
    /// reservations used by the driver.
    #[doc(hidden)]
    pub const unsafe fn new(peri: Peri<'d, T>, hw: H) -> Self {
        Self {
            peri,
            hw,
            _claim: (),
        }
    }

    #[doc(hidden)]
    pub fn into_parts(self) -> (Peri<'d, T>, H) {
        (self.peri, self.hw)
    }
}

impl<'d, T: PeripheralType, H, C> Assigned<'d, T, H, C> {
    /// Attach a resource claim to a platform assignment.
    ///
    /// # Safety
    ///
    /// The platform must satisfy the requirements of [`Assigned::new`], and
    /// `claim` must cover the resources used by the assignment.
    #[doc(hidden)]
    pub const unsafe fn new_claimed(peri: Peri<'d, T>, hw: H, claim: C) -> Self {
        Self {
            peri,
            hw,
            _claim: claim,
        }
    }

    /// Borrow the singleton and copy its hardware configuration.
    ///
    /// A driver built from the reborrow, and every half split from that driver,
    /// borrows this binding, so none of them can outlive it: returning one from the
    /// block that owns the field fails with "does not live long enough". To keep a
    /// driver or a split half beyond that scope, build it from the owned field
    /// instead of a reborrow.
    pub fn reborrow(&mut self) -> Assigned<'_, T, H, C>
    where
        H: Copy,
        C: Default,
    {
        Assigned {
            peri: self.peri.reborrow(),
            hw: self.hw,
            _claim: C::default(),
        }
    }

    /// The configuration supplied for this instance.
    pub fn hardware(&self) -> &H {
        &self.hw
    }

    #[doc(hidden)]
    pub fn peripheral(&self) -> &T {
        &self.peri
    }

    /// The same assignment with its configuration converted, keeping the claim.
    ///
    /// # Safety
    ///
    /// `f` must return a configuration that [`Assigned::new`]'s contract holds
    /// for: one that describes how the platform was actually set up for this
    /// instance. Safe constructors trust it, so a forged setting (an STM32MP2
    /// CAN message-RAM window, say) lets safe code reach memory it was never
    /// given. Only re-typing a mode or recording a setting the caller has just
    /// applied keeps the contract.
    #[doc(hidden)]
    pub unsafe fn map_hardware<H2>(self, f: impl FnOnce(H) -> H2) -> Assigned<'d, T, H2, C> {
        Assigned {
            peri: self.peri,
            hw: f(self.hw),
            _claim: self._claim,
        }
    }
}

mod sealed {
    pub trait Sealed {}
}

/// The argument type of every safe constructor: an [`Assigned`] singleton.
///
/// Only [`Assigned`] implements it. Constructors take `impl IntoAssigned` rather
/// than `Assigned` itself so that passing a bare [`Peri`] reports why it is
/// refused and what to use instead, rather than a type mismatch.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not an `Assigned` singleton",
    label = "safe constructors take the `Assigned` field of the generated `Peripherals`",
    note = "a bare `Peri` carries no hardware configuration and no proof that the platform was set up for it",
    note = "use the field of the generated `Peripherals`; for bring-up without a manifest, call the driver's `unsafe` `*_raw` constructor (`new_raw`, `new_blocking_raw`, ...) with an explicit `HwConfig`"
)]
pub trait IntoAssigned: sealed::Sealed {
    /// The `Assigned` type this argument is.
    type Assigned;

    /// Convert into the `Assigned` singleton.
    fn into_assigned(self) -> Self::Assigned;
}

impl<T: PeripheralType, H, C> sealed::Sealed for Assigned<'_, T, H, C> {}

impl<'d, T: PeripheralType, H, C> IntoAssigned for Assigned<'d, T, H, C> {
    type Assigned = Self;

    fn into_assigned(self) -> Self {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Copy)]
    struct Example;

    impl PeripheralType for Example {}
    impl Instance for Example {
        type Hw = u32;
    }

    #[test]
    fn reborrow_preserves_the_instance_configuration() {
        // SAFETY: This test owns the example singleton.
        let peri = unsafe { Peri::new_unchecked(Example) };
        // SAFETY: The example has no hardware and only this test configures it.
        let mut assigned = unsafe { Assigned::new(peri, 42) };
        let (_, copied) = assigned.reborrow().into_parts();
        assert_eq!(copied, 42);
        assert_eq!(assigned.into_parts().1, 42);
    }
}
