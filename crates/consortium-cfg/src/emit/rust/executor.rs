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

//! Interrupt-mode Embassy executors (`[executor.<name>]`, SUP-D2).
//!
//! Each executor is a `static` `embassy_executor::InterruptExecutor` in the
//! generated `executors` module, its vector in `__consortium_vectors`, and its
//! priority in `init()`. The firmware starts it with `executors::<name>()`,
//! which returns the `SendSpawner` to spawn its tasks onto. The firmware crate
//! enables `embassy-executor`'s `executor-interrupt` feature.

use proc_macro2::{Ident, Span, TokenStream};
use quote::quote;

/// One checked `[executor.<name>]` on its core.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Executor {
    /// Manifest name, a Rust identifier.
    pub name: String,
    /// The PAC `Interrupt` variant the executor runs from.
    pub interrupt: String,
    /// NVIC priority byte.
    pub priority: u8,
}

impl Executor {
    fn statik(&self) -> Ident {
        Ident::new(
            &format!("__{}", self.name.to_ascii_uppercase()),
            Span::call_site(),
        )
    }

    fn interrupt(&self) -> Ident {
        Ident::new(&self.interrupt, Span::call_site())
    }
}

/// The `executors` module: one `static` and one start function per executor.
pub fn module(executors: &[Executor], hal: &TokenStream) -> TokenStream {
    if executors.is_empty() {
        return TokenStream::new();
    }
    let items = executors.iter().map(|executor| {
        let statik = executor.statik();
        let start = Ident::new(&executor.name, Span::call_site());
        let interrupt = executor.interrupt();
        let doc = format!(
            " Starts executor `{}` on `{}` and returns its spawner. Panics if it was already started.",
            executor.name, executor.interrupt
        );
        quote! {
            pub(super) static #statik: ::embassy_executor::InterruptExecutor =
                ::embassy_executor::InterruptExecutor::new();

            #[doc = #doc]
            pub fn #start() -> ::embassy_executor::SendSpawner {
                #statik.start(#hal::Interrupt::#interrupt)
            }
        }
    });
    quote! {
        /// Interrupt-mode executors from the manifest's `[executor.*]` tables.
        #[cfg(target_arch = "arm")]
        pub mod executors {
            #(#items)*
        }
    }
}

/// One vector per executor, for `__consortium_vectors`.
pub fn vectors(executors: &[Executor], hal: &TokenStream) -> Vec<TokenStream> {
    executors
        .iter()
        .map(|executor| {
            let statik = executor.statik();
            let interrupt = executor.interrupt();
            quote! {
                #[#hal::interrupt]
                fn #interrupt() {
                    /// SAFETY: this is the executor's own vector, the only caller of
                    /// `on_interrupt` for it.
                    unsafe { super::executors::#statik.on_interrupt() };
                }
            }
        })
        .collect()
}

/// Each executor's NVIC priority, set in `init()` before any executor starts.
pub fn nvic(executors: &[Executor], hal: &TokenStream) -> TokenStream {
    let statements = executors.iter().map(|executor| {
        let interrupt = executor.interrupt();
        let priority = executor.priority;
        quote! {
            /// SAFETY: the executor has not started, so its line is masked and no
            /// priority-based critical section depends on it.
            unsafe { #hal::nvic::set_priority(#hal::Interrupt::#interrupt, #priority) };
        }
    });
    quote! { #(#statements)* }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn executor_owns_its_static_vector_and_priority() {
        let hal: TokenStream = "::consortium_hal_stm32mp2".parse().unwrap();
        let executors = [Executor {
            name: "fast".into(),
            interrupt: "SPI8".into(),
            priority: 0x40,
        }];
        let module = module(&executors, &hal).to_string();
        assert!(module.contains("static __FAST : :: embassy_executor :: InterruptExecutor"));
        assert!(module.contains("pub fn fast () -> :: embassy_executor :: SendSpawner"));
        assert!(
            module.contains("__FAST . start (:: consortium_hal_stm32mp2 :: Interrupt :: SPI8)")
        );
        let vector = vectors(&executors, &hal)[0].to_string();
        assert!(vector.contains("fn SPI8 ()"));
        assert!(vector.contains("super :: executors :: __FAST . on_interrupt ()"));
        let nvic = nvic(&executors, &hal).to_string();
        assert!(
            nvic.contains("set_priority (:: consortium_hal_stm32mp2 :: Interrupt :: SPI8 , 64u8)")
        );
    }

    #[test]
    fn no_executor_emits_nothing() {
        let hal: TokenStream = "::consortium_hal_imx9".parse().unwrap();
        assert!(module(&[], &hal).is_empty());
        assert!(vectors(&[], &hal).is_empty());
        assert!(nvic(&[], &hal).is_empty());
    }
}
