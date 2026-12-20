#![no_std]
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

//! Consortium HAL for i.MX 9 family devices.
//!
//! Peripherals are owned, not addressed. [`init`] hands out the chip's
//! singletons once as a [`Peripherals`] struct, and each driver's constructor
//! consumes the one it drives:
//!
//! ```ignore
//! let p = consortium_hal_imx9::init();
//! let hw = i2c::HwConfig { clock_hz: 24_000_000, frequency: 100_000 };
//! // SAFETY: The clock and SCL rates match this instance's platform setup.
//! let i2c = unsafe { consortium_hal_imx9::i2c::I2c::new_blocking_raw(p.LPI2C1, hw, i2c::Config::default()) }?;
//! ```
//!
//! Because the base address and NVIC line travel with the singleton, no driver
//! takes its peripheral base as an argument. Safe constructors take an
//! [`Assigned`] singleton. Bring-up that runs
//! outside [`init`] — a second-stage loader, a test harness — can still reach a
//! peripheral through `peripherals::<NAME>::steal()`, which carries the
//! exclusivity obligation the safe path discharges.
//!
//! # Place in the architecture
//!
//! **Support.** Every driver for one chip family, over its PAC. It depends on the kernel
//! (`consortium-core`, `consortium-hal`) and its own PAC, and implements the kernel's seams
//! on its own types so other layers can take its drivers without naming the chip:
//!
//! | Kernel seam                               | Implemented here by                                     |
//! | ----------------------------------------- | ------------------------------------------------------- |
//! | `interrupt::InterruptController`          | `nvic::Nvic`, exposed as `interrupt::Controller`        |
//! | `bus::can::{CanTx, CanRx}`                | `can::CanTx<'_, Async>`, `can::CanRx<'_, Async>`        |
//! | `embedded-io-async` `Read`/`Write`        | `uart::Uart`, `uart::BufferedUart` and their halves     |
//!
//! Its constructors claim their clock gates through the kernel's `claim` seam, whose backend
//! (a PMI backend, or this crate's own register path) generated `init()` installs.
//!
//! No transport, PMI backend or expansion crate depends on it. They meet it only in a
//! composition root (generated `init()`, the firmware crate), which passes its drivers in.
//!
//! The development notes' Architecture page describes the layers and their rules.
//!
//! # Layering
//!
//! ```text
//! consortium-core, consortium-hal   kernel: Peri, peripherals!, Line, Irq, seams
//!   └── consortium-hal-imx9          (this crate) drivers, nvic, generated singletons
//!         └── consortium-pac-imx9    register blocks, Interrupt, vector table
//! ```
//!
//! Both are re-exported ([`hal`], [`pac`]), so a firmware crate needs one dependency.
//! [`interrupts`], [`Interrupt`], and — behind `rt` — the `interrupt` attribute macro
//! come straight from the PAC.
//!
//! # Drivers
//!
//! `adc`, `can`, `dma`, `gpio`, `i2c`, `i3c`, `irqsteer`, `lptmr`, `spi`,
//! `timer`, `uart`, and `watchdog` are always compiled, as in Embassy: a binary
//! pays only for the drivers it constructs, and which core owns a peripheral is
//! the manifest's and the singletons' business, not the feature set's.
//!
//! `irqsteer` exists on i.MX 95/952 only: it routes the CM7's steered sources
//! (a driver `Instance`'s `Line::Steered` lines) through the IRQSTEER combiner.
//!
//! `timer_driver` is the Embassy time driver over LPIT1; `consortium-cfg` always
//! emits its bring-up into a controller core's generated `init()`.
//!
//! # Chip selection
//!
//! `mimx93`, `mimx95`, or `mimx952` — **exactly one**. They select which generated
//! singleton map is mounted and are forwarded to the PAC so its register and interrupt
//! definitions match; enabling two is a duplicate-definition error.
//!
//! Default is `mimx95`. **A dependent selecting `mimx93` or `mimx952` must set
//! `default-features = false`**, or `mimx95` comes along too and the PAC's `Interrupt`
//! enum becomes ambiguous.
//!
//! `mimx952` is a separate die, not an i.MX 95 variant: it has its own singleton
//! map and interrupt table, because its WAKEUP-domain instances sit at other
//! addresses. It shares i.MX 95's System Manager clock model (so [`clock`]
//! gates and reads rates over SCMI, through the generated snapshot) and its
//! eDMA request numbers; LPIT1's rate is read at boot rather than assumed. Its
//! MU doorbell lives in `consortium-core`'s
//! `bell::mu`, with MU7/MU8 at their i.MX 952 addresses. It has not run on
//! hardware.
//!
//! # Interrupts are the application's
//!
//! The application owns the vector table. Every driver with an async path (ADC,
//! CAN, DMA, I2C, I3C, the low-power timer, SPI and UART) uses typed bindings,
//! which define the vector and let the async constructor enable its line, and so
//! do GPIO edges. The lines reach the NVIC through [`nvic::Nvic`], this crate's
//! implementation of the kernel's `InterruptController`, which
//! [`interrupt::Controller`] names for every generated line type.
//!
//! ```rust,ignore
//! consortium_hal_imx9::bind_interrupts!(struct UartIrqs {
//!     LPUART2 => uart::BufferedInterruptHandler<peripherals::LPUART2>;
//! });
//! let hw = uart::HwConfig { clock_hz: clock_hz, device: None };
//! // SAFETY: These settings match the platform setup for this UART.
//! let uart = unsafe { uart::BufferedUart::new_raw(p.LPUART2, UartIrqs, hw, uart::Config::default(), rx_ring) }?;
//! ```
//!
//! I2C also uses [`bind_interrupts!`].
//!
//! ```rust,ignore
//! consortium_hal_imx9::bind_interrupts!(struct Irqs {
//!     LPI2C1 => i2c::InterruptHandler<peripherals::LPI2C1>;
//! });
//! let hw = i2c::HwConfig { clock_hz: clock_hz, frequency: 100_000 };
//! // SAFETY: The clock and SCL rates match this instance's platform setup.
//! let i2c = unsafe { I2c::new_raw(p.LPI2C1, Irqs, hw, i2c::Config::default()) }?;
//! ```
//!
//! Enable `rt` for the PAC vector table that these vectors land in. Constructors take
//! `Peri<'d, T>`, so a reborrowed singleton can build a driver, drop it, and build it
//! again.
//!
//! # Generated code
//!
//! `src/peripherals/<chip>.rs` is generated by `scripts/pac/gen_peripherals.py` from
//! the same `consortium-data` chip dumps that feed `gen_interrupts.py`. It declares the
//! singletons and invokes each driver's `impl_<driver>!` macro with that instance's
//! base and every interrupt line it raises — so the generated file is **data only** and the driver module
//! owns the logic. Re-run the generator after changing a chip dump rather than editing
//! it.
//!
//! One wrinkle: i.MX9 eDMA channels have no dump entry, so the generator synthesizes
//! `<CONTROLLER>_CH<n>` singletons from the layout table in `dma.rs`.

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

pub mod watchdog;
