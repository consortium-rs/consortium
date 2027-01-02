#![no_std]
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

//! `no_std` peripheral drivers for STM32MP2 firmware.
//!
//! Call [`init`] once to obtain [`Peripherals`]. Generated Consortium startup
//! does this for you. Pass assigned handles to drivers and bind async interrupts
//! with [`bind_interrupts!`]. See [`claim`] for access control and [`dma`] for
//! typed DMA requests.
//!
//! Choose one chip feature, `stm32mp25x` (default), `stm32mp23x` or `stm32mp21x`.
//! Disable default features when changing chips. Enable `rt` for application vectors.
//!
//! **docs.rs shows STM32MP25 only.** Peripherals, pins and signals differ on the other
//! chips. For those, run `cargo doc --no-deps --no-default-features` with the chip
//! feature and `--target thumbv8m.main-none-eabihf`.
//!
//! Use cut 2 silicon. Verify RIF grants for peripherals, pins and DMA before access. A denied access can reset the board.
//!
//! [Consortium guide](https://book.csti.dev/content/guide/runtime.html)

#[cfg(test)]
extern crate std;

pub use consortium_hal as hal;
/// Driver mode typestate: [`mode::Blocking`] or [`mode::Async`].
pub use consortium_hal::mode;
/// Ownership handle and marker trait for peripheral singletons, re-exported so
/// drivers in other crates can name them without depending on Embassy directly.
pub use consortium_hal::{Assigned, IntoAssigned, Peri, PeripheralType};
pub use consortium_pac_stm32mp2 as pac;

// Peripheral singletons and their driver bindings, generated from the chip
// databases by `scripts/pac/gen_peripherals.py`. Chip features are mutually
// exclusive; enabling several is a duplicate-definition error, matching the PAC.
// `stm32mp23x` shares the PAC's STM32MP257 interrupt table but has its own map.
#[cfg(feature = "stm32mp25x")]
#[path = "peripherals/stm32mp25.rs"]
mod chip;
#[cfg(feature = "stm32mp23x")]
#[path = "peripherals/stm32mp23.rs"]
mod chip;
#[cfg(feature = "stm32mp21x")]
#[path = "peripherals/stm32mp21.rs"]
mod chip;

#[cfg(any(feature = "stm32mp21x", feature = "stm32mp23x", feature = "stm32mp25x"))]
pub use chip::{Peripherals, peripherals, signal};

/// Take the chip's peripheral singletons.
///
/// # Panics
///
/// Panics if called more than once — the singletons are exactly that, and
/// handing them out twice would let two drivers claim the same registers.
///
/// On STM32MP23/25 it also panics on cut 1 silicon (`DBGMCU_IDCODE.REV_ID`
/// `0x1000`), which this HAL does not support: cut 1 lacks HPDMA requests
/// 166–183 and has 16-entry USART FIFOs where the drivers assume 64. The check
/// runs on the Cortex-M33 only; the CM0+ skips it, since its reach to DBGMCU is
/// unverified. STM32MP21 has no cut 1 and is not checked.
#[cfg(any(feature = "stm32mp21x", feature = "stm32mp23x", feature = "stm32mp25x"))]
pub fn init() -> Peripherals {
    #[cfg(all(
        any(feature = "stm32mp23x", feature = "stm32mp25x"),
        target_arch = "arm",
        target_os = "none"
    ))]
    silicon::refuse_cut1();
    Peripherals::take()
}

/// STM32MP23/25 silicon-revision check, built for the firmware targets and the
/// host tests of its decoding.
#[cfg(all(
    any(feature = "stm32mp23x", feature = "stm32mp25x"),
    any(test, all(target_arch = "arm", target_os = "none"))
))]
mod silicon {
    /// `DBGMCU_IDCODE`: `REV_ID` in bits 31:16, `DEV_ID` in bits 11:0.
    #[cfg(all(target_arch = "arm", target_os = "none"))]
    const DBGMCU_IDCODE: usize = 0x4A01_0000;
    /// Armv6-M/Armv8-M `SCB.CPUID`, readable from either security state.
    #[cfg(all(target_arch = "arm", target_os = "none"))]
    const SCB_CPUID: usize = 0xE000_ED00;
    /// `CPUID.PARTNO` of the Cortex-M33.
    const PARTNO_CORTEX_M33: u32 = 0xD21;
    /// `REV_ID` of cut 1 (ST's `IS_DEVICE_REV_A()`).
    const REV_ID_CUT1: u32 = 0x1000;

    /// Whether `cpuid` is the Cortex-M33's, the core the check is known to
    /// work on (read non-secure on an STM32MP257F-DK, 2026-12-02).
    pub(crate) const fn is_cortex_m33(cpuid: u32) -> bool {
        (cpuid >> 4) & 0xFFF == PARTNO_CORTEX_M33
    }

    /// Whether `idcode` names cut 1 silicon.
    pub(crate) const fn is_cut1(idcode: u32) -> bool {
        idcode >> 16 == REV_ID_CUT1
    }

    /// Panic on cut 1, before any driver can program a cut 2 assumption.
    #[cfg(all(target_arch = "arm", target_os = "none"))]
    pub(crate) fn refuse_cut1() {
        // SAFETY: SCB.CPUID is an architecturally defined, always-present
        // read-only register; reading it has no side effect.
        let cpuid = unsafe { core::ptr::read_volatile(SCB_CPUID as *const u32) };
        if !is_cortex_m33(cpuid) {
            return;
        }
        // SAFETY: DBGMCU_IDCODE is a read-only identification register the
        // non-secure M33 can read (hardware log, 2026-12-02); no singleton
        // owns it and the read has no side effect.
        let idcode = unsafe { core::ptr::read_volatile(DBGMCU_IDCODE as *const u32) };
        assert!(
            !is_cut1(idcode),
            "STM32MP2 cut 1 silicon (DBGMCU_IDCODE.REV_ID 0x1000) is not supported"
        );
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn recognizes_cut1_by_rev_id() {
            // Read from an STM32MP257F-DK (cut 2) on 2026-12-02.
            assert!(!is_cut1(0x2000_6505));
            assert!(is_cut1(0x1000_6505));
            assert!(!is_cut1(0x2100_6505));
        }

        #[test]
        fn checks_only_the_cortex_m33() {
            assert!(is_cortex_m33(0x410F_D210));
            // Cortex-M0+.
            assert!(!is_cortex_m33(0x410C_C601));
        }
    }
}

/// Interrupt lines for the selected chip, re-exported from the PAC for direct
/// HAL consumers.
pub use pac::interrupts;
pub use pac::interrupts::Interrupt;

/// The `#[interrupt]` attribute macro, available when the `rt` feature is on.
///
/// This is `cortex_m_rt`'s attribute alone. The PAC's `interrupt` re-export also
/// carries a type alias, and the type-namespace `interrupt` is now
/// [`mod interrupt`](mod@interrupt), whose re-exported variants satisfy the
/// attribute's `interrupt::NAME` check.
#[cfg(feature = "rt")]
pub use cortex_m_rt::interrupt;

pub mod interrupt;
pub mod nvic;

/// Bind interrupt lines to driver handlers and emit their vectors.
///
/// ```rust,ignore
/// bind_interrupts!(struct Irqs {
///     LPI2C1 => i2c::InterruptHandler<peripherals::LPI2C1>;
/// });
/// ```
///
/// Each entry defines the line's vector, which calls every listed handler in
/// order, and proves the binding to async constructors through
/// [`interrupt::typelevel::Binding`]. See `consortium_hal::bind_interrupts!`.
#[macro_export]
macro_rules! bind_interrupts {
    ($($body:tt)*) => {
        $crate::hal::bind_interrupts!($crate; $($body)*);
    };
}

pub mod adc;

pub mod bell;

pub mod can;

pub mod claim;

pub mod dma;

pub mod gpio;
pub mod pinctrl;

pub mod i2c;

pub mod i3c;

pub mod lptim;

pub mod rcc;

pub mod rif;

pub mod spi;

pub mod systick;

pub mod timer_driver;

pub mod timer;

pub mod uart;

pub mod uid;

pub mod watchdog;
