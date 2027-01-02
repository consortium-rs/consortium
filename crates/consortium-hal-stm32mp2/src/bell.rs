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

//! Firmware constructors for STM32MP2 doorbells.

#[cfg(any(feature = "stm32mp23x", feature = "stm32mp25x"))]
use consortium_core::bell::hsem::{Hsem, HsemDoorbell};
use consortium_core::{
    Side,
    bell::{
        BellHw,
        ipcc::{Ipcc, IpccDoorbell},
    },
};

use crate::{Peri, PeripheralType, peripherals};

trait SealedIpccWindow {}

/// A peripheral singleton naming one IPCC instance.
#[allow(private_bounds)]
pub trait IpccWindow: PeripheralType + SealedIpccWindow {
    /// 1-based IPCC instance number.
    const INSTANCE: usize;
}

macro_rules! impl_ipcc {
    ($instance:ident, $number:expr) => {
        impl SealedIpccWindow for peripherals::$instance {}

        impl IpccWindow for peripherals::$instance {
            const INSTANCE: usize = $number;
        }
    };
}

impl_ipcc!(IPCC1, 1);
// STM32MP25 adds the CM0+'s SmartRun IPCC2.
#[cfg(feature = "stm32mp25x")]
impl_ipcc!(IPCC2, 2);

/// Create a doorbell over IPCC instance `N`, bank `S`, consuming its singleton.
///
/// The instance number is checked at compile time. The instance's RCC gate is
/// claimed for the rest of the program, since a doorbell is never torn down.
///
/// # Panics
///
/// Panics if an installed claim backend refuses the gate. The built-in backend
/// cannot refuse; IPCC channels carry their own RIF settings, so there is no
/// RIFSC check here.
pub fn ipcc<S: Side, const N: usize, T: IpccWindow + crate::rcc::Gated>(
    _peri: Peri<'static, T>,
) -> IpccDoorbell<S, N> {
    const {
        assert!(
            T::INSTANCE == N,
            "IpccDoorbell instance number does not match the peripheral singleton",
        );
    }
    claim_forever::<T>();
    // SAFETY: the consumed singleton proves ownership of instance N. PHYS_BASE
    // preserves the register model's security alias. A caller stealing the
    // singleton for a second bell must use disjoint channels.
    unsafe { IpccDoorbell::new_mapped(Ipcc::<S, N>::PHYS_BASE) }
}

/// Create a doorbell over the HSEM block, bank `S`, consuming its singleton.
///
/// HSEM has one instance, so `N` must be `1`.
#[cfg(any(feature = "stm32mp23x", feature = "stm32mp25x"))]
///
/// # Panics
///
/// As for [`ipcc`].
pub fn hsem<S: Side, const N: usize>(
    _peri: Peri<'static, peripherals::HSEM>,
) -> HsemDoorbell<S, N> {
    claim_forever::<peripherals::HSEM>();
    // SAFETY: the consumed singleton proves ownership of HSEM. Evaluating
    // PHYS_BASE checks N and preserves the register model's security alias.
    // A caller stealing the singleton for a second bell must use disjoint semaphores.
    unsafe { HsemDoorbell::new_mapped(Hsem::<S, N>::PHYS_BASE) }
}

fn claim_forever<T: crate::rcc::Gated>() {
    let claim =
        consortium_core::log::unwrap!(crate::claim::enable::<T>(), "doorbell clock claim refused");
    core::mem::forget(claim);
}
