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

//! Sealed Embassy time-driver code generation for controller cores.
//!
//! The generated module installs the chip HAL's driver, and on STM32MP2 takes its
//! timer claim and wires its platform interrupt; i.MX bring-up delegates those to
//! its HAL.
//! A core on its SysTick (SUP-D5) installs the chip HAL's `systick` driver and
//! defines the `SysTick` exception vector.
//!
//! Legalization checks and reserves the timer for each controller core.

use proc_macro2::TokenStream;
use quote::quote;
use syn::parse_str;

/// What backs a controller core's time driver.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TimeBase {
    /// A timer peripheral, by its singleton name.
    Timer(String),
    /// The core's own SysTick, which is no chip resource (SUP-D5).
    SysTick,
}

/// The module-scope fragments the sealed time driver contributes to one
/// controller core's generated module. All are empty when the driver is
/// absent on the core.
pub struct TimeDriverCodegen {
    /// Embassy driver registration.
    pub registration: TokenStream,
    /// `defmt::timestamp!` source. Empty unless a `[dbg.<core>]` logger makes
    /// `defmt` present on this core.
    pub timestamp: TokenStream,
    /// The timer interrupt vector, forwarding to the selected Embassy driver.
    ///
    /// A bare `#[interrupt]` item: the caller places it in the generated vector
    /// module, which supplies the `interrupt` import the attribute expands
    /// against and the `target_arch = "arm"` gate.
    pub isr: TokenStream,
    /// The `init`-body code that starts the time base and enables its interrupt.
    pub bringup: TokenStream,
    /// Whether `bringup` moves a singleton out of the chip HAL's `__p`.
    pub takes_singleton: bool,
}

impl TimeDriverCodegen {
    /// An all-empty set, for cores without a reserved timer.
    fn empty() -> Self {
        Self {
            registration: quote! {},
            timestamp: quote! {},
            isr: quote! {},
            bringup: quote! {},
            takes_singleton: false,
        }
    }
}

/// Build the sealed time-driver fragments for one controller core.
///
/// * `hal_crate` — the chip HAL crate path (`::consortium_hal_*`).
/// * `base` — what backs the time driver, if the core has one.
/// * `dbg_present` — whether this core has a logger and needs a timestamp source.
pub fn time_driver_codegen(
    hal_crate: &str,
    base: Option<&TimeBase>,
    dbg_present: bool,
) -> TimeDriverCodegen {
    let Some(base) = base else {
        return TimeDriverCodegen::empty();
    };
    let hal: syn::Path = parse_str(hal_crate).expect("hal_crate must be a valid path");
    let timestamp = timestamp(dbg_present);
    let timer = match base {
        TimeBase::Timer(timer) => timer,
        TimeBase::SysTick => return systick(&hal, timestamp),
    };

    let timer = quote::format_ident!("{timer}");
    let (registration, init, handler) = if hal_crate == "::consortium_hal_stm32mp2" {
        (
            quote! {
                #[cfg(target_arch = "arm")]
                #hal::time_driver!(__CONSORTIUM_TIME_DRIVER);
            },
            quote! {
                let __timer_irq = #hal::Interrupt::#timer;
                #hal::nvic::disable(__timer_irq);
                #hal::nvic::unpend(__timer_irq);
                #hal::claim::check::<#hal::peripherals::#timer>()
                    .expect("time driver timer is not owned by this core");
                let __timer_claim = #hal::claim::enable::<#hal::peripherals::#timer>()
                    .expect("could not claim the time driver clock");
                /// SAFETY: the RIF grant was checked before claiming the gate,
                /// and the generated timer interrupt stays masked during setup.
                unsafe {
                    __CONSORTIUM_TIME_DRIVER.init_timer(
                        __p.#timer,
                        #hal::peripherals::#timer::frequency(),
                        __timer_claim,
                    );
                }
                /// SAFETY: the reserved vector is masked during startup, before
                /// any priority-based critical section depends on this line.
                unsafe { #hal::nvic::set_priority(__timer_irq, 0x80) };
                /// SAFETY: the generated vector forwards to the installed timer driver.
                unsafe { #hal::nvic::enable(__timer_irq) };
            },
            quote! { super::__CONSORTIUM_TIME_DRIVER.on_interrupt(); },
        )
    } else {
        (
            quote! {
                #[cfg(target_arch = "arm")]
                #hal::time_driver!(__CONSORTIUM_TIME_DRIVER);
            },
            quote! { #hal::timer_driver::bringup(__p.#timer); },
            quote! { #hal::timer_driver::on_timer_interrupt(); },
        )
    };
    let bringup = quote! {
        #init
        ::consortium_runtime_mcu::log::trace!("consortium controller init: time driver up");
    };

    // The NVIC enable and vector use the same named PAC interrupt.
    let isr = quote! {
        #[#hal::interrupt]
        fn #timer() {
            #handler
        }
    };

    TimeDriverCodegen {
        registration,
        timestamp,
        isr,
        bringup,
        takes_singleton: true,
    }
}

/// The fragments for a core whose SysTick backs the time driver: the chip HAL's
/// `systick` driver at the core clock, and the `SysTick` exception vector. The
/// exception is not an NVIC line, so the vector is a plain `extern "C"` symbol, the
/// name cortex-m-rt's vector table links, as `bind_interrupts!` defines its vectors.
fn systick(hal: &syn::Path, timestamp: TokenStream) -> TimeDriverCodegen {
    TimeDriverCodegen {
        registration: quote! {
            #[cfg(target_arch = "arm")]
            #hal::systick_time_driver!(__CONSORTIUM_TIME_DRIVER);
        },
        timestamp,
        isr: quote! {
            #[unsafe(no_mangle)]
            #[allow(non_snake_case)]
            extern "C" fn SysTick() {
                super::__CONSORTIUM_TIME_DRIVER.on_interrupt();
            }
        },
        bringup: quote! {
            let __core_hz = #hal::systick::core_frequency();
            /// SAFETY: generated `init` runs once, and nothing else in the
            /// firmware's generated code uses SysTick.
            unsafe { #hal::systick::start(&__CONSORTIUM_TIME_DRIVER, __core_hz, 0x80) };
            ::consortium_runtime_mcu::log::trace!("consortium controller init: time driver up");
        },
        takes_singleton: false,
    }
}

/// `defmt` requires exactly one timestamp source per binary. Emit it only when
/// `defmt` is actually linked (a `[dbg.<core>]` logger is present) and only for
/// bare-metal builds, so the host harness stays `defmt`-free.
fn timestamp(dbg_present: bool) -> TokenStream {
    if dbg_present {
        quote! {
            #[cfg(target_arch = "arm")]
            defmt::timestamp!("{=u32}", {
                use ::core::sync::atomic::{AtomicU32, Ordering};
                static COUNT: AtomicU32 = AtomicU32::new(0);
                COUNT.fetch_add(1, Ordering::Relaxed)
            });
        }
    } else {
        quote! {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emits_the_reserved_timer() {
        let time = time_driver_codegen(
            "::consortium_hal_stm32mp2",
            Some(&TimeBase::Timer("TIM2".into())),
            true,
        );
        assert!(time.registration.to_string().contains("time_driver !"));
        let init = time.bringup.to_string();
        let check = init.find("claim :: check").unwrap();
        let claim = init.find("claim :: enable").unwrap();
        let start = init.find("init_timer").unwrap();
        let enable = init.find("nvic :: enable").unwrap();
        assert!(check < claim && claim < start && start < enable);
        assert!(init.contains("TIM2 :: frequency ()"));
        assert!(time.isr.to_string().contains("fn TIM2 ()"));
        assert!(
            time.isr
                .to_string()
                .contains("__CONSORTIUM_TIME_DRIVER . on_interrupt ()")
        );
        assert!(!time.timestamp.is_empty());
    }

    #[test]
    fn emits_the_systick_driver() {
        for hal in ["::consortium_hal_stm32mp2", "::consortium_hal_imx9"] {
            let time = time_driver_codegen(hal, Some(&TimeBase::SysTick), false);
            assert!(
                time.registration
                    .to_string()
                    .contains("systick_time_driver !")
            );
            let init = time.bringup.to_string();
            let clock = init.find("systick :: core_frequency ()").unwrap();
            let start = init.find("systick :: start").unwrap();
            assert!(clock < start);
            assert!(!time.takes_singleton);
            let isr = time.isr.to_string();
            assert!(isr.contains("extern \"C\" fn SysTick ()"));
            assert!(isr.contains("__CONSORTIUM_TIME_DRIVER . on_interrupt ()"));
            assert!(time.timestamp.is_empty());
        }
    }

    #[test]
    fn skips_a_core_without_a_reserved_timer() {
        let time = time_driver_codegen("::consortium_hal_stm32mp2", None, true);
        assert!(time.registration.is_empty());
        assert!(time.bringup.is_empty());
        assert!(time.isr.is_empty());
        assert!(time.timestamp.is_empty());
    }
}
