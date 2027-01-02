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

//! `no_std` peripheral drivers for NXP i.MX 9 firmware.
//!
//! Call [`init`] once to obtain [`Peripherals`]. Generated Consortium startup
//! does this for you. Pass assigned handles to drivers and bind async interrupts
//! with [`bind_interrupts!`]. See [`claim`] for access control and [`dma`] for
//! typed DMA requests.
//!
//! Choose one chip feature, `mimx95` (default), `mimx93` or `mimx952`.
//! Disable default features when changing chips. Enable `rt` for application vectors.
//!
//! **docs.rs shows i.MX 95 only.** Peripherals, pins and signals differ on the other
//! chips. For those, run `cargo doc --no-deps --no-default-features` with the chip
//! feature and `--target thumbv8m.main-none-eabihf` for `mimx93` or
//! `--target thumbv7em-none-eabihf` for `mimx952`.
//!
//! On i.MX 93 install the CMSE or secure register backend before claiming peripherals. On i.MX 95/952 use SCMI and check IRQSTEER routing on the M7.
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
pub use consortium_pac_imx9 as pac;

// Peripheral singletons and their driver bindings, generated from the chip
// databases by `scripts/pac/gen_peripherals.py`. Chip features are mutually
// exclusive: each mounts a different singleton map, so they cannot be unified.
// Diagnosed here so the error names the mistake rather than surfacing as a
// duplicate `mod chip`; the `not(mimx95)` below keeps this the only diagnostic.
#[cfg(any(
    all(feature = "mimx93", feature = "mimx95"),
    all(feature = "mimx93", feature = "mimx952"),
    all(feature = "mimx95", feature = "mimx952"),
))]
compile_error!(
    "chip features are mutually exclusive; enable exactly one of: `mimx93`, `mimx95`, \
     `mimx952`. A dependency selecting a non-default chip must set \
     `default-features = false`."
);

#[cfg(feature = "mimx95")]
#[path = "peripherals/imx95.rs"]
mod chip;
#[cfg(all(feature = "mimx952", not(feature = "mimx95")))]
#[path = "peripherals/imx952.rs"]
mod chip;
#[cfg(all(feature = "mimx93", not(feature = "mimx95"), not(feature = "mimx952")))]
#[path = "peripherals/imx93.rs"]
mod chip;

#[cfg(any(feature = "mimx93", feature = "mimx95", feature = "mimx952"))]
pub use chip::{Peripherals, peripherals, signal};

/// Take the chip's peripheral singletons.
///
/// # Panics
///
/// Panics if called more than once — the singletons are exactly that, and
/// handing them out twice would let two drivers claim the same registers.
#[cfg(any(feature = "mimx93", feature = "mimx95", feature = "mimx952"))]
pub fn init() -> Peripherals {
    Peripherals::take()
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

pub mod clock;

pub mod adc;

pub mod bell;

pub mod can;

pub mod claim;

pub mod dma;

pub mod gpio;
pub mod pinctrl;

pub mod i2c;

pub mod i3c;

#[cfg(any(feature = "mimx95", feature = "mimx952"))]
pub mod irqsteer;

pub mod lptmr;

pub mod spi;

pub mod systick;

pub mod timer_driver;

pub mod timer;

pub mod uart;

pub mod uid;

pub mod watchdog;
