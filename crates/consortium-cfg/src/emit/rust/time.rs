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

//! Sealed Embassy time-driver code generation for controller cores.
//!
//! Firmware used to hand-write the time-driver bring-up, its interrupt vector,
//! and the `defmt::timestamp!` source in `main.rs`. Those are chip-specific, so
//! they cannot live in the (chip-agnostic) `#[consortium_runtime_mcu::main]`
//! macro; instead the generated `init` drives a chip HAL `timer_driver::bringup`
//! and this module emits the matching vector + timestamp into
//! `consortium.gen.rs`. See [`TimeDriverCodegen`].
//!
//! Legalization checks and reserves the timer for each controller core.

use proc_macro2::TokenStream;
use quote::quote;
use syn::parse_str;

/// The module-scope fragments the sealed time driver contributes to one
/// controller core's generated module. All are empty when the driver is
/// absent on the core.
pub struct TimeDriverCodegen {
    /// `defmt::timestamp!` source. Empty unless a `[dbg.<core>]` logger makes
    /// `defmt` present on this core.
    pub timestamp: TokenStream,
    /// The timer interrupt vector, forwarding to the HAL's `on_timer_interrupt`.
    ///
    /// A bare `#[interrupt]` item: the caller places it in the generated vector
    /// module, which supplies the `interrupt` import the attribute expands
    /// against and the `target_arch = "arm"` gate.
    pub isr: TokenStream,
    /// The `init`-body statement that brings the driver up (calls the HAL
    /// `timer_driver::bringup`).
    pub bringup: TokenStream,
}

impl TimeDriverCodegen {
    /// An all-empty set, for cores without a reserved timer.
    fn empty() -> Self {
        Self {
            timestamp: quote! {},
            isr: quote! {},
            bringup: quote! {},
        }
    }
}

/// Build the sealed time-driver fragments for one controller core.
///
/// * `hal_crate` — the chip HAL crate path (`::consortium_hal_*`).
/// * `timer` — the timer reserved in the IR, if the core has one.
/// * `dbg_present` — whether this core has a logger and needs a timestamp source.
pub fn time_driver_codegen(
    hal_crate: &str,
    timer: Option<&str>,
    dbg_present: bool,
) -> TimeDriverCodegen {
    let Some(timer) = timer else {
        return TimeDriverCodegen::empty();
    };
    let hal: syn::Path = parse_str(hal_crate).expect("hal_crate must be a valid path");

    // `bringup` consumes the timer's peripheral singleton, so the reservation
    // is enforced by the type system: nothing else can build a driver over it.
    let timer = quote::format_ident!("{timer}");
    let require_owner = (hal_crate == "::consortium_hal_stm32mp2")
        .then(|| quote! { .expect("time driver timer is not owned by this core") });
    let bringup = quote! {
        #hal::timer_driver::bringup(__p.#timer)#require_owner;
        ::consortium_runtime_mcu::log::trace!("consortium controller init: time driver up");
    };

    // cortex-m-rt's `#[interrupt]` names the line by its PAC `Interrupt`
    // variant, which is what puts the handler in that slot of the vector table.
    // The bare-metal gate and the `interrupt` import come from the vector module
    // the caller places this in.
    let isr = quote! {
        #[#hal::interrupt]
        fn #timer() {
            #hal::timer_driver::on_timer_interrupt();
        }
    };

    // `defmt` requires exactly one timestamp source per binary. Emit it only
    // when `defmt` is actually linked (a `[dbg.<core>]` logger is present) and
    // only for bare-metal builds, so the host harness stays `defmt`-free.
    let timestamp = if dbg_present {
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
    };

    TimeDriverCodegen {
        timestamp,
        isr,
        bringup,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emits_the_reserved_timer() {
        let time = time_driver_codegen("::consortium_hal_stm32mp2", Some("TIM2"), true);
        assert!(time.bringup.to_string().contains("bringup (__p . TIM2)"));
        assert!(time.isr.to_string().contains("fn TIM2 ()"));
        assert!(!time.timestamp.is_empty());
    }

    #[test]
    fn skips_a_core_without_a_reserved_timer() {
        let time = time_driver_codegen("::consortium_hal_stm32mp2", None, true);
        assert!(time.bringup.is_empty());
        assert!(time.isr.is_empty());
        assert!(time.timestamp.is_empty());
    }
}
