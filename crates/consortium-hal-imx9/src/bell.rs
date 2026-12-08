// Copyright 2026 Ethan Wu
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

//! Firmware constructors for i.MX 9 doorbells.

use consortium_core::{
    Primary, Secondary, Side,
    bell::{
        BellHw,
        mu::{Mu, MuDoorbell},
    },
};

use crate::{Peri, PeripheralType, clock, peripherals};

trait SealedMuWindow {}

/// A peripheral singleton naming one MU register window.
#[allow(private_bounds)]
pub trait MuWindow: PeripheralType + SealedMuWindow {
    /// The window this singleton names, MUA ([`Primary`]) or MUB ([`Secondary`]).
    type Side: Side;
    /// 1-based MU instance number.
    const INSTANCE: usize;
    /// LPCG clock-gate offset to open before first access, where the chip has one.
    const LPCG: Option<u32>;
}

macro_rules! impl_mu {
    ($instance:ident, $side:ty, $number:expr) => {
        impl SealedMuWindow for peripherals::$instance {}

        impl MuWindow for peripherals::$instance {
            type Side = $side;
            const INSTANCE: usize = $number;
            const LPCG: Option<u32> = clock::lpcg(stringify!($instance));
        }
    };
}

// The i.MX93 CM33 reaches both windows of MU1/MU2 and drives side B.
#[cfg(feature = "mimx93")]
impl_mu!(MU1_MUA, Primary, 1);
#[cfg(feature = "mimx93")]
impl_mu!(MU1_MUB, Secondary, 1);
#[cfg(feature = "mimx93")]
impl_mu!(MU2_MUA, Primary, 2);
#[cfg(feature = "mimx93")]
impl_mu!(MU2_MUB, Secondary, 2);

// Both i.MX95 and i.MX952 grant the CM7 MU5 side A and MU7/MU8 side B.
#[cfg(any(feature = "mimx95", feature = "mimx952"))]
impl_mu!(MU5_MUA, Primary, 5);
#[cfg(any(feature = "mimx95", feature = "mimx952"))]
impl_mu!(MU7_MUB, Secondary, 7);
#[cfg(any(feature = "mimx95", feature = "mimx952"))]
impl_mu!(MU8_MUB, Secondary, 8);

/// Create a doorbell over MU instance `N`, window `S`, consuming its singleton.
///
/// The window is checked by the trait bound, and the instance number is checked
/// at compile time.
pub fn mu<S: Side, const N: usize, T: MuWindow<Side = S>>(
    _peri: Peri<'static, T>,
) -> MuDoorbell<S, N> {
    const {
        assert!(
            T::INSTANCE == N,
            "MuDoorbell instance number does not match the peripheral singleton",
        );
    }
    // On i.MX93 the gate may be closed unless Linux has claimed the MU.
    clock::ungate(T::LPCG);
    // SAFETY: the consumed singleton proves ownership of the physical window
    // selected by S and N. A caller stealing the singleton for a second bell
    // must use disjoint lines. Shared enable-register writes are serialized.
    unsafe { MuDoorbell::new_mapped(Mu::<S, N>::PHYS_BASE) }
}
