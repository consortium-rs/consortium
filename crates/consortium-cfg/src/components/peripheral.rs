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

//! Peripheral bring-up code generation.
//!
//! Emits the manifest-owned HAL singleton allowlist, configuration constants,
//! the `Irqs` interrupt bindings ([`Peripherals::bindings`]), and NVIC
//! priorities.
//!
//! Drivers take the chip HAL's peripheral singletons rather than MMIO bases, so
//! generated `init` moves only declared fields out of `hal::init()`. Bases no
//! longer appear here — the HAL's generated bindings own them — but singleton names
//! and interrupt numbers still come from the per-core chip map
//! ([`crate::chipmap`]). All emitted items are gated to `target_arch = "arm"`
//! because they reference the chip HAL crate, which the host trybuild harness
//! never links.

use consortium_cfg_common::config::VisibleCore;
use proc_macro2::{Ident, Span, TokenStream};
use quote::quote;

use crate::components::irq::InterruptLine;

/// A codegen-supported peripheral kind, resolved for one instance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PeripheralKind {
    /// I2C master: functional clock (Hz), bus frequency (Hz), and its interrupt
    /// line.
    ///
    /// The line is the single source for both the generated binding's name
    /// and the NVIC priority. Keeping a second, ungated copy of the
    /// name here is what let the two disagree: the vector would be spelled from
    /// the chip map while the enable came from the PAC-gated
    /// [`InterruptLine`], so a core the PAC does not describe got a handler in
    /// the wrong table slot.
    I2c {
        clock_hz: u32,
        frequency: u32,
        irq: InterruptLine,
    },
    /// GPIO port (no interrupt bring-up yet).
    Gpio,
    /// A declared singleton with no Consortium-owned driver policy.
    Other,
}

/// One owned peripheral instance to bring up on its core.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeripheralInstance {
    /// Core that owns (and constructs) this peripheral.
    pub owner: VisibleCore,
    /// Config key, used verbatim as the handle field/ident (e.g. `lpi2c1`).
    pub key: String,
    /// Chip HAL peripheral singleton for this instance, spelled as the chip
    /// database does (e.g. `LPI2C1`). Names the type the driver is handed.
    pub singleton: String,
    /// The resolved driver kind and its parameters.
    pub kind: PeripheralKind,
}

/// Every owned peripheral instance across cores, plus the chip HAL crate path
/// the generated handles are typed against.
#[derive(Debug, Clone)]
pub struct Peripherals {
    /// Chip HAL crate path, e.g. `::consortium_hal_imx9`.
    pub hal_crate: String,
    /// Instances for every core; [`Peripherals::initialize`] filters by core.
    pub instances: Vec<PeripheralInstance>,
}

impl Peripherals {
    /// Emit the peripheral bring-up module for `core`, or `None` when that core
    /// owns no codegen-supported peripherals (so the generated file is
    /// unchanged for peripheral-free cores).
    pub fn initialize(&self, core: VisibleCore) -> Option<TokenStream> {
        let owned: Vec<&PeripheralInstance> =
            self.instances.iter().filter(|p| p.owner == core).collect();
        let hal: syn::Path =
            syn::parse_str(&self.hal_crate).expect("hal_crate must be a valid path");
        let mut fields = Vec::new();
        let mut constants = Vec::new();

        for instance in owned {
            let singleton = ident(&instance.singleton);
            fields.push(quote! {
                pub #singleton: #hal::Peri<'static, #hal::peripherals::#singleton>
            });

            match &instance.kind {
                PeripheralKind::I2c {
                    clock_hz,
                    frequency,
                    ..
                } => {
                    let clock_const = ident(&format!("{}_CLOCK_HZ", instance.singleton));
                    let frequency_const = ident(&format!("{}_FREQUENCY", instance.singleton));
                    constants.push(quote! {
                        pub const #clock_const: u32 = #clock_hz;
                        pub const #frequency_const: u32 = #frequency;
                    });
                }
                PeripheralKind::Gpio | PeripheralKind::Other => {}
            }
        }

        Some(quote! {
            /// Peripheral singletons this endpoint is allowed to construct.
            ///
            /// This type deliberately has no `Drop` implementation so fields may
            /// be moved into drivers independently.
            #[cfg(target_arch = "arm")]
            #[allow(non_snake_case)]
            pub struct Peripherals {
                #(#fields,)*
            }

            #(#constants)*
        })
    }

    /// The `Irqs` binding struct for `core`'s owned peripherals, or nothing
    /// when none of them has a line to bind.
    ///
    /// Each entry binds a line's PAC `Interrupt` variant to its driver's
    /// `InterruptHandler`. The chip HAL's `bind_interrupts!` defines the
    /// vector and implements the `Binding` the async constructor asks for, so
    /// firmware writes `I2c::new(p.LPI2C1, Irqs, …)`. The constructor, not
    /// generated `init`, enables the line, so a driver built blocking leaves
    /// it masked. Each entry carries the chip-map guard
    /// ([`InterruptLine::guard`]).
    ///
    /// A core the PAC's shipped interrupt table does not describe is skipped,
    /// exactly as [`BellA::vectors`](crate::components::bella::BellA::vectors)
    /// skips its doorbells: its line has no typelevel interrupt to bind, and
    /// binding the variant would resolve through the *covered* core's table
    /// (`I2C8` is 212 on STM32MP2's CM33 but 15 on its CM0+). Such a core keeps
    /// writing its vectors by hand, and [`nvic`](Self::nvic) still enables its
    /// raw line.
    pub fn bindings(&self, core: VisibleCore) -> TokenStream {
        let hal: syn::Path =
            syn::parse_str(&self.hal_crate).expect("hal_crate must be a valid path");
        let hal_tokens: TokenStream = self
            .hal_crate
            .parse()
            .expect("hal crate path is a valid token stream");
        let (guards, entries): (Vec<_>, Vec<_>) = self
            .instances
            .iter()
            .filter(|instance| instance.owner == core)
            .filter_map(|instance| {
                let PeripheralKind::I2c { irq, .. } = &instance.kind else {
                    return None;
                };
                let line = ident(irq.variant.as_ref()?);
                let singleton = ident(&instance.singleton);
                let guard = irq.guard(&hal_tokens).map(|guard| {
                    quote! {
                        #[cfg(target_arch = "arm")]
                        #guard
                    }
                });
                Some((
                    guard,
                    quote! {
                        #line => #hal::i2c::InterruptHandler<#hal::peripherals::#singleton>;
                    },
                ))
            })
            .unzip();
        if entries.is_empty() {
            return quote! {};
        }
        quote! {
            #(#guards)*
            #[cfg(target_arch = "arm")]
            #hal::bind_interrupts!(
                /// Interrupt bindings for this endpoint's manifest-owned
                /// peripherals. Pass `Irqs` to each driver's async constructor.
                pub struct Irqs {
                    #(#entries)*
                }
            );
        }
    }

    /// NVIC statements for the lines of `core`'s owned peripherals.
    ///
    /// A line [`bindings`](Self::bindings) binds only gets its priority: the
    /// driver's async constructor enables it. A line on a core the PAC does not
    /// describe has no binding, so it is also enabled here, through the HAL's
    /// raw-number carrier, for the firmware's hand-written vector.
    pub fn nvic(&self, core: VisibleCore) -> TokenStream {
        let hal: TokenStream = self
            .hal_crate
            .parse()
            .expect("hal crate path is a valid token stream");
        let statements = self.instances.iter().filter_map(|instance| {
            if instance.owner != core {
                return None;
            }
            let PeripheralKind::I2c { irq, .. } = &instance.kind else {
                return None;
            };
            let (line, _) = irq.tokens(&hal)?;
            Some(if irq.variant.is_some() {
                quote! {
                    /// SAFETY: no driver has enabled the line yet, so no
                    /// priority-based critical section depends on it.
                    unsafe { #hal::hal::nvic::set_priority(#line, 0x80u8) };
                }
            } else {
                quote! {
                    /// SAFETY: the interrupt comes from the validated chip map,
                    /// and the firmware installs its vector by hand.
                    unsafe {
                        #hal::hal::nvic::set_priority(#line, 0x80u8);
                        #hal::hal::nvic::enable(#line);
                    }
                }
            })
        });
        quote! { #(#statements)* }
    }

    /// The singleton idents `peripherals` takes on `core`, in parameter order,
    /// so `init` can spell the matching `hal::init()` fields.
    pub fn arguments(&self, core: VisibleCore) -> Vec<Ident> {
        self.instances
            .iter()
            .filter(|p| p.owner == core)
            .map(|p| ident(&p.singleton))
            .collect()
    }
}

/// Build a Rust identifier from a config key or symbol, sanitizing characters
/// the manifest allows but Rust does not.
fn ident(raw: &str) -> Ident {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            out.push(ch);
        } else {
            out.push('_');
        }
    }
    if out.is_empty() || out.starts_with(|ch: char| ch.is_ascii_digit()) {
        out.insert(0, '_');
    }
    Ident::new(&out, Span::call_site())
}

#[cfg(test)]
mod tests {
    use super::*;
    use consortium_cfg_common::config::McoreName;

    fn cm33() -> VisibleCore {
        VisibleCore::Mcore(McoreName::Cm33)
    }

    fn cm0p() -> VisibleCore {
        VisibleCore::Mcore(McoreName::Cm0p)
    }

    /// One owned I2C whose line may or may not be named by the PAC.
    fn peripherals(owner: VisibleCore, irq: InterruptLine) -> Peripherals {
        Peripherals {
            hal_crate: "::consortium_hal_stm32mp2".to_string(),
            instances: vec![PeripheralInstance {
                owner,
                key: "i2c8".to_string(),
                singleton: "I2C8".to_string(),
                kind: PeripheralKind::I2c {
                    clock_hz: 24_000_000,
                    frequency: 100_000,
                    irq,
                },
            }],
        }
    }

    #[test]
    fn binds_a_guarded_line_for_a_pac_covered_core() {
        let line = InterruptLine {
            number: 212,
            variant: Some("I2C8".to_string()),
        };
        let ir = peripherals(cm33(), line);
        let tokens = ir.bindings(cm33()).to_string();

        assert!(
            tokens.contains(":: consortium_hal_stm32mp2 :: bind_interrupts !"),
            "{tokens}"
        );
        assert!(
            tokens.contains(
                "I2C8 => :: consortium_hal_stm32mp2 :: i2c :: InterruptHandler < \
                 :: consortium_hal_stm32mp2 :: peripherals :: I2C8 >"
            ),
            "{tokens}"
        );
        // The guard ties the variant to the number the chip map gave it.
        assert!(
            tokens.contains(":: consortium_hal_stm32mp2 :: Interrupt :: I2C8 as u16 == 212u16")
        );
        // The constructor enables the line; `init` only sets its priority.
        let nvic = ir.nvic(cm33()).to_string();
        assert!(nvic.contains("set_priority"), "{nvic}");
        assert!(!nvic.contains("nvic :: enable"), "{nvic}");
    }

    /// STM32MP2's CM0+ is not described by the PAC's interrupt table: `I2C8` is
    /// line 15 there and 212 on the CM33 the PAC ships. Binding `I2C8` would
    /// install the handler in the CM33's slot while the CM0+ line fired, so the
    /// interrupt would never be delivered. Nothing may be bound; the firmware
    /// installs the vector.
    #[test]
    fn binds_nothing_for_a_core_the_pac_does_not_describe() {
        let ir = peripherals(cm0p(), InterruptLine::new(15));

        assert!(ir.bindings(cm0p()).is_empty());
        // The NVIC enable still happens, through the raw-number carrier.
        let nvic = ir.nvic(cm0p()).to_string();
        assert!(nvic.contains("hal :: nvic :: enable"), "{nvic}");
        assert!(nvic.contains("Irq (15u16)"), "{nvic}");
        assert!(!nvic.contains("Interrupt ::"), "{nvic}");
    }

    #[test]
    fn bindings_are_scoped_to_the_owning_core() {
        let line = InterruptLine {
            number: 212,
            variant: Some("I2C8".to_string()),
        };
        assert!(peripherals(cm33(), line).bindings(cm0p()).is_empty());
    }
}
