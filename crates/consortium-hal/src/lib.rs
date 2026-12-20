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

//! Shared HAL vocabulary for Consortium chip support crates: the peripheral
//! singleton machinery, interrupt lines and bindings, and a handful of narrow
//! traits. It is part of Consortium's contract kernel: chip-agnostic and
//! architecture-neutral, with every register access in a chip HAL.
//!
//! This crate is deliberately small. It holds only what the chip HALs
//! (`consortium-hal-imx9`, `consortium-hal-stm32mp2`) and their generated code need
//! to *agree* on. Every register layout, clock tree, and driver lives in a chip HAL,
//! because that is where the differences are and a shared trait that tried to
//! abstract them would either leak or lie.
//!
//! # Place in the architecture
//!
//! **Contract kernel**, the firmware-side part of it. The crate declares the seams a chip
//! HAL implements for another layer's sake (`InterruptController`, `bus::can`, `claim`,
//! the `pmi` provider traits) and the singleton and binding machinery every chip HAL
//! shares. It depends only on `consortium-core`.
//!
//! | Who                                       | Uses it to                                                  |
//! | ----------------------------------------- | ----------------------------------------------------------- |
//! | Chip HALs (`-hal-imx9`, `-hal-stm32mp2`)  | implement the seams on their own types, with no newtypes    |
//! | PMI backends (`-pmi-scmi`, `-pmi-cmse`)   | implement `claim::ClaimBackend` and the `pmi` providers     |
//! | `consortium-ipc-transport-fdcan`          | take any chip's CAN halves through `bus::can`               |
//! | Generated `consortium.gen.rs`, firmware   | install the claim backend and bind interrupts               |
//!
//! Nothing here touches a register or names an architecture: the NVIC is each chip HAL's
//! `nvic` module.
//!
//! The development notes' Architecture page describes the layers and their rules.
//!
//! # Peripherals are owned, not addressed
//!
//! The load-bearing idea here is that a driver takes ownership of a peripheral
//! rather than an address. [`peripherals!`] declares a chip's zero-sized singleton
//! markers and the `Peripherals` struct that hands them out **once**; a driver
//! constructor consumes the one it drives:
//!
//! ```rust,ignore
//! let p = consortium_hal_imx9::init();
//! use consortium_hal_imx9::i2c;
//! let hw = i2c::HwConfig { clock_hz: 24_000_000, frequency: 100_000 };
//! // SAFETY: These rates match the I2C instance's platform setup.
//! let i2c = unsafe { i2c::I2c::new_blocking_raw(p.LPI2C1, hw, i2c::Config::default()) }?;
//! ```
//!
//! Because the base address and NVIC line travel with the singleton, no driver takes
//! its peripheral base as an argument. Safe constructors take an [`Assigned`]
//! singleton. `peripherals::<NAME>::steal()` is the
//! escape hatch for bring-up outside `init()`, and it carries the exclusivity
//! obligation the safe path discharges.
//!
//! Per-instance driver state hangs off the marker rather than a named `static`, so an
//! application binds an interrupt as
//! `LPI2C1 => i2c::InterruptHandler<peripherals::LPI2C1>` in
//! [`bind_interrupts!`] rather than naming a global.
//!
//! # Traits
//!
//! | Trait               | Answers                                              |
//! | ------------------- | ---------------------------------------------------- |
//! | [`Peripheral`]      | What is this instance called in generated metadata?    |
//! | [`ClockControl`]    | Enable and reset the peripheral clock.                 |
//! | [`InterruptSource`] | Which interrupt line does it raise?                    |
//! | [`MonotonicTimer`]  | Read ticks and program the next alarm.                 |
//!
//! [`MonotonicTimer`] is what a chip HAL's Embassy time driver is built on
//! (STM32MP2 TIM2, i.MX9 LPIT1); `consortium-cfg` emits its bring-up into the
//! generated `init()` of every controller core with a supported timer.
//!
//! The [`line`](mod@line) module says how a source reaches the core: its own CPU line
//! ([`line::Irq`]), or an IRQSTEER input on the i.MX 95/952 CM7. The [`interrupt`]
//! module holds the typed bindings ([`bind_interrupts!`], `Binding`, `Handler`)
//! that let an async driver require its interrupt to be forwarded, and the
//! [`InterruptController`](interrupt::InterruptController) seam through which they
//! mask and enable lines; each chip HAL implements it for its CPU (the NVIC on
//! Cortex-M, in the chip HAL's `nvic` module). [`mode`] is the `Blocking`/`Async`
//! typestate that goes with them.
//! The [`claim`] module is the clock and pad claim seam: a backend slot each chip
//! HAL holds, with per-key reference counts, that gates and ungates but never
//! changes a rate. The [`timeout`] module bounds the
//! drivers' blocking status polls so a stuck bus surfaces as an error. The [`pmi`]
//! module holds the platform-management provider traits (clock, pin control,
//! power, reset) that user code calls on a backend such as `consortium-pmi-scmi`.
//!
//! # Features
//!
//! Interfaces this crate defines are always compiled; items defined in terms of
//! another crate's traits are opt-in. `can` adds `bus::can` (over `embedded-can`),
//! and `embedded-hal` adds `bus::i2c`, `bus::spi` and `gpio::Error`'s
//! `embedded_hal` impl (over `embedded-hal` and `embedded-hal-async`). Both chip
//! HALs enable both; `consortium-ipc-transport-fdcan` enables `can`.
//!
//! # `Peri` and `PeripheralType`
//!
//! Both are re-exported from `embassy_hal_internal`, so chip HALs and their
//! dependents (the PMI backends, generated code) can name a singleton
//! handle without taking an Embassy dependency of their own.
//!
//! `no_std`. Features: `defmt` derives `defmt::Format` on the shared types, and
//! `std` makes [`pmi::MaybeSend`] require `Send`.

mod assigned;
pub use assigned::{Assigned, Instance, IntoAssigned};
pub mod bus;
pub mod claim;
pub mod gpio;
pub mod interrupt;
pub mod line;
pub mod mode;
pub mod pinctrl;
pub mod pmi;
#[cfg(feature = "time-driver")]
pub mod time;
pub mod timeout;

/// Ownership handle and marker trait for peripheral singletons, re-exported so
/// chip HALs and their dependents can name them without depending on Embassy
/// directly.
pub use embassy_hal_internal::{Peri, PeripheralType};

/// Declare a chip's peripheral singletons and the `Peripherals` struct that
/// hands them out once.
///
/// This is `embassy_hal_internal::peripherals!` with two deliberate changes:
///
/// - **No per-type `defmt::Format` derive.** Consortium's chips have hundreds of
///   peripherals, and the derive emits a `.defmt.*` link section per type; on a
///   `defmt`-enabled host build that overruns the Mach-O section limit and the
///   HAL stops compiling on macOS. The markers are zero-sized and never
///   formatted, so nothing is lost.
/// - **No `#[unsafe(no_mangle)]` on the once-guard.** Two chip HALs can end up in
///   one binary (the `consortium-cfg` UI tests link both), and an unmangled
///   guard symbol would collide between them.
///
/// Invoke it at the chip HAL's crate root; `scripts/pac/gen_peripherals.py`
/// emits the invocation.
#[macro_export]
macro_rules! peripherals {
    ($($(#[$cfg:meta])? $name:ident),* $(,)?) => {
        /// Zero-sized marker types for the peripheral singletons.
        pub mod peripherals {
            $(
                $(#[$cfg])?
                #[allow(non_camel_case_types)]
                #[doc = concat!(stringify!($name), " peripheral")]
                #[derive(Debug)]
                pub struct $name {
                    _private: (),
                }

                $(#[$cfg])?
                impl $name {
                    /// Unsafely create an instance of this peripheral out of thin
                    /// air.
                    ///
                    /// # Safety
                    ///
                    /// You must ensure that you're only using one instance of
                    /// this type at a time.
                    #[inline]
                    pub const unsafe fn steal() -> $crate::Peri<'static, Self> {
                        // SAFETY: forwarded to the caller, who guarantees this
                        // is the only live instance of the peripheral.
                        unsafe { $crate::Peri::new_unchecked(Self { _private: () }) }
                    }
                }

                $(#[$cfg])?
                impl ::core::marker::Copy for $name {}

                $(#[$cfg])?
                impl ::core::clone::Clone for $name {
                    fn clone(&self) -> Self {
                        *self
                    }
                }

                $(#[$cfg])?
                impl $crate::PeripheralType for $name {}
            )*
        }

        /// Every peripheral singleton this chip exposes to the running core.
        ///
        /// Obtained once from the HAL's `init()`.
        #[allow(non_snake_case)]
        pub struct Peripherals {
            $(
                #[doc = concat!(stringify!($name), " peripheral")]
                $(#[$cfg])?
                pub $name: $crate::Peri<'static, peripherals::$name>,
            )*
        }

        impl Peripherals {
            /// Returns all the peripherals *once*.
            ///
            /// # Panics
            ///
            /// Panics if called more than once.
            #[inline]
            pub(crate) fn take() -> Self {
                ::critical_section::with(|_| {
                    static mut TAKEN: bool = false;

                    // SAFETY: inside a critical section, so this is the only
                    // access to `TAKEN` for its duration.
                    unsafe {
                        if TAKEN {
                            panic!("the chip's peripherals have already been taken");
                        }
                        TAKEN = true;
                        Self::steal()
                    }
                })
            }

            /// Unsafely create an instance of every peripheral out of thin air.
            ///
            /// # Safety
            ///
            /// You must ensure that you're only using one instance of each type
            /// at a time.
            #[inline]
            pub unsafe fn steal() -> Self {
                Self {
                    $(
                        $(#[$cfg])?
                        // SAFETY: forwarded to the caller, who guarantees each
                        // peripheral has only one live instance.
                        $name: unsafe { peripherals::$name::steal() },
                    )*
                }
            }
        }
    };
}

/// Marker for a concrete peripheral instance.
pub trait Peripheral {
    /// Human-readable peripheral name used by generated chip metadata.
    const NAME: &'static str;
}

/// How generated initialization handles a live clock outside the expected range.
#[derive(Clone, Copy, Debug)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum ClockCheck {
    Panic,
    Log,
    Off,
}

impl Default for ClockCheck {
    fn default() -> Self {
        if cfg!(debug_assertions) {
            Self::Panic
        } else {
            Self::Log
        }
    }
}

/// Minimal clock/reset hooks for chip-specific peripheral drivers.
pub trait ClockControl {
    /// Enable the peripheral clock.
    fn enable(&self);

    /// Reset the peripheral when the chip supports a local reset.
    fn reset(&self);
}

/// Interrupt source that can be bound by board startup code.
pub trait InterruptSource {
    /// Human-readable interrupt name.
    const INTERRUPT: &'static str;
}

/// Minimal monotonic timer abstraction shared by chip HAL time drivers.
pub trait MonotonicTimer {
    /// Return monotonically increasing ticks.
    fn now(&self) -> u64;

    /// Program the next hardware alarm.
    fn set_alarm(&self, at: u64) -> bool;
}
