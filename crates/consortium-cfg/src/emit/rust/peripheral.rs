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
//! Emits the `Irqs` interrupt bindings ([`Peripherals::bindings`]) and NVIC
//! priorities for manifest-owned HAL peripherals.
//!
//! Drivers take the chip HAL's peripheral singletons rather than MMIO bases, so
//! generated `init` moves only declared fields out of `hal::init()`. Bases no
//! longer appear here — the HAL's generated bindings own them — but singleton names
//! and interrupt numbers still come from the per-core chip map
//! ([`crate::chipmap`]). All emitted items are gated to `target_arch = "arm"`
//! because they reference the chip HAL crate, which the host trybuild harness
//! never links.

use std::collections::{BTreeMap, BTreeSet};

use consortium_data::chipmap::Steering;
use consortium_data::config::VisibleCore;
use proc_macro2::{Ident, Span, TokenStream};
use quote::quote;

use crate::emit::rust::interrupt::InterruptLine;

/// A driver handler and the CPU line that delivers its interrupt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeripheralInterrupt {
    pub(crate) line: InterruptLine,
    pub(crate) steering: Option<Steering>,
    pub(crate) handler: PeripheralHandler,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PeripheralHandler {
    Driver(&'static str),
    BufferedUart,
    DmaError(String),
    /// A GPIO edge handler, typed on the pad (STM32MP2 EXTI) or the port
    /// (i.MX RGPIO). Pins of one i.MX port share one binding.
    Gpio(String),
}

/// One owned peripheral instance to bring up on its core.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeripheralInstance {
    /// Core that owns (and constructs) this peripheral.
    pub owner: VisibleCore,
    /// Config key used in manifest diagnostics (e.g. `lpi2c1`).
    pub key: String,
    /// Chip HAL peripheral singleton for this instance, spelled as the chip
    /// database does (e.g. `LPI2C1`). Names the type the driver is handed.
    pub singleton: String,
    pub(crate) assignment: super::assignment::DriverAssignment,
    /// Interrupt handlers used by the async driver.
    pub interrupts: Vec<PeripheralInterrupt>,
}

/// Every owned peripheral instance across cores, plus the chip HAL crate path
/// the generated handles are typed against.
#[derive(Debug, Clone)]
pub struct Peripherals {
    /// Chip HAL crate path, e.g. `::consortium_hal_imx9`.
    pub hal_crate: String,
    /// Instances for every core; [`Peripherals::initialize`] filters by core.
    pub instances: Vec<PeripheralInstance>,
    pub(crate) gpios: Vec<super::assignment::GpioAssignment>,
    pub(crate) family: crate::target::Family,
}

impl Peripherals {
    /// The `Irqs` binding struct for `core`'s owned peripherals, or nothing
    /// when none of them has a line to bind.
    ///
    /// Each CPU line gets one vector even when several peripherals share it.
    /// IRQSTEER vectors dispatch only pending inputs. Handlers on a shared
    /// input or direct line check their active state and interrupt flags.
    ///
    /// On cores without a PAC interrupt table the firmware supplies vectors.
    pub fn bindings(&self, core: VisibleCore) -> TokenStream {
        let hal: TokenStream = self.hal_crate.parse().expect("valid HAL crate path");
        let mut vectors = BTreeMap::new();
        let mut dma_errors = BTreeSet::new();
        let mut gpio_handlers = BTreeSet::new();
        for instance in self.interrupt_owners(core) {
            let singleton = ident(instance.0);
            for irq in instance.1 {
                let Some(variant) = &irq.line.variant else {
                    continue;
                };
                let handler = match &irq.handler {
                    PeripheralHandler::Driver(module) => {
                        let module = ident(module);
                        quote! { #hal::#module::InterruptHandler<#hal::peripherals::#singleton> }
                    }
                    PeripheralHandler::BufferedUart => {
                        quote! { #hal::uart::BufferedInterruptHandler<#hal::peripherals::#singleton> }
                    }
                    PeripheralHandler::DmaError(controller) => {
                        // All channels of a controller use the same associated
                        // type, so only one Binding impl and call are needed.
                        if !dma_errors.insert(controller) {
                            continue;
                        }
                        quote! { <#hal::peripherals::#singleton as #hal::dma::Instance>::ErrorHandler }
                    }
                    PeripheralHandler::Gpio(target) => {
                        if !gpio_handlers.insert(target) {
                            continue;
                        }
                        let target = ident(target);
                        quote! { #hal::gpio::InterruptHandler<#hal::peripherals::#target> }
                    }
                };
                let (_, handlers): &mut (_, Vec<_>) = vectors
                    .entry(variant)
                    .or_insert_with(|| (&irq.line, Vec::new()));
                handlers.push((irq.steering, handler));
            }
        }
        if vectors.is_empty() {
            return TokenStream::new();
        }
        let mut guards = Vec::new();
        let mut entries = Vec::new();
        let mut routed = Vec::new();
        for (variant, (line, handlers)) in vectors {
            let variant = ident(variant);
            guards.push(line.guard(&hal).map(|guard| {
                quote! {
                    #[cfg(target_arch = "arm")]
                    #guard
                }
            }));
            if let Some(output) = handlers
                .iter()
                .find_map(|(route, _)| route.map(|r| r.output))
            {
                routed.push(irqsteer_vector(&hal, &variant, output, handlers));
            } else {
                let handlers = handlers.into_iter().map(|(_, handler)| handler);
                entries.push(quote! { #variant => #(#handlers),*; });
            }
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
            #(#routed)*
        }
    }

    /// Each of `core`'s peripheral singletons and GPIO pads with the lines its
    /// handlers take.
    fn interrupt_owners(
        &self,
        core: VisibleCore,
    ) -> impl Iterator<Item = (&str, &[PeripheralInterrupt])> {
        let instances = self
            .instances
            .iter()
            .filter(move |instance| instance.owner == core)
            .map(|instance| (instance.singleton.as_str(), instance.interrupts.as_slice()));
        let gpios = self
            .gpios
            .iter()
            .filter(move |gpio| gpio.owner == core)
            .filter_map(|gpio| {
                let (_, interrupt) = gpio.interrupt.as_ref()?;
                Some((gpio.pad.name.as_str(), core::slice::from_ref(interrupt)))
            });
        instances.chain(gpios)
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
        let mut seen = BTreeSet::new();
        let statements = self
            .interrupt_owners(core)
            .flat_map(|(_, interrupts)| interrupts)
            .filter_map(|interrupt| {
                let irq = &interrupt.line;
                if !seen.insert(irq.number) {
                    return None;
                }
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
}

/// Emit one IRQSTEER output vector and its typed bindings.
fn irqsteer_vector(
    hal: &TokenStream,
    variant: &Ident,
    output: u8,
    handlers: Vec<(Option<Steering>, TokenStream)>,
) -> TokenStream {
    let line = quote! { #hal::interrupt::typelevel::#variant };
    let traits = quote! { #hal::interrupt::typelevel };
    let mut inputs: BTreeMap<u16, Vec<_>> = BTreeMap::new();
    let mut direct = Vec::new();
    let mut bindings = Vec::new();
    for (route, handler) in handlers {
        bindings.push(quote! {
            /// SAFETY: the vector dispatches this handler whenever its source is pending.
            unsafe impl #traits::Binding<#line, #handler> for Irqs {}
        });
        let call = quote! {
            /// SAFETY: this is the vector for the handler's CPU line.
            unsafe { <#handler as #traits::Handler<#line>>::on_interrupt() };
        };
        if let Some(route) = route {
            inputs.entry(route.input).or_default().push(call);
        } else {
            direct.push(call);
        }
    }
    let inputs = inputs
        .into_iter()
        .map(|(input, calls)| quote! { #input => { #(#calls)* } });
    quote! {
        #[cfg(target_arch = "arm")]
        #[allow(non_snake_case)]
        #[unsafe(no_mangle)]
        unsafe extern "C" fn #variant() {
            #(#direct)*
            for input in #hal::irqsteer::pending(#output) {
                match input {
                    #(#inputs,)*
                    _ => {}
                }
            }
        }
        #[cfg(target_arch = "arm")]
        const _: () = { #(#bindings)* };
    }
}

/// Build a Rust identifier from a config key or symbol, sanitizing characters
/// the manifest allows but Rust does not.
pub(super) fn ident(raw: &str) -> Ident {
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
    use consortium_data::config::McoreName;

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
            family: crate::target::Family::Stm32mp2,
            gpios: Vec::new(),
            instances: vec![PeripheralInstance {
                owner,
                key: "i2c8".to_string(),
                singleton: "I2C8".to_string(),
                assignment: Default::default(),
                interrupts: vec![PeripheralInterrupt {
                    line: irq,
                    steering: None,
                    handler: PeripheralHandler::Driver("i2c"),
                }],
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
