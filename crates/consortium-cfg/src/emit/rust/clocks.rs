// SPDX-License-Identifier: Apache-2.0

use proc_macro2::TokenStream;
use quote::quote;

use crate::{
    analysis::clocks::{CcmChecks, CcmNode, ClockSetup, RccNode, ScmiClocks},
    ir::ClockSetting,
};

pub(super) fn initialize(setup: &ClockSetup, hal: &syn::Path) -> TokenStream {
    let input_names = ["hse", "lse", "audio", "spdif"];
    let inputs = input_names
        .into_iter()
        .zip(setup.inputs)
        .filter_map(|(name, rate)| {
            let name = quote::format_ident!("{name}");
            rate.map(|hz| quote! { #name: #hz, })
        });
    let rates = setup.rates.iter().map(|(name, hz)| {
        let node = node(*name, hal);
        quote! { (#node, #hz) }
    });
    let checks = if setup.checks.is_empty() {
        quote! {}
    } else {
        let rows = setup.checks.iter().map(|(name, selector, min, max)| {
            let node = node(*selector, hal);
            quote! { (#name, #node, #min, #max) }
        });
        quote! {
            for (name, node, min, max) in [#(#rows),*] {
                let measured = __clocks.frequency(node);
                if measured == 0 || measured < min || measured > max {
                    ::consortium_runtime_mcu::log::error!(
                        "clock {}: expected {}..={} Hz, measured {} Hz",
                        name, min, max, measured
                    );
                    if matches!(config.clock_check, ClockCheck::Panic) {
                        panic!("clock {}: expected {}..={} Hz, measured {} Hz", name, min, max, measured);
                    }
                }
            }
        }
    };
    let plls = if setup.plls.is_empty() {
        quote! {}
    } else {
        let rows = setup.plls.iter().map(|(pll, source, setting)| {
            let ClockSetting::Stm32Pll {
                frefdiv,
                fbdiv,
                frac,
                postdiv1,
                postdiv2,
            } = setting
            else {
                unreachable!("PLL check requires STM32 PLL settings");
            };
            let source = node(*source, hal);
            quote! {
                (#pll, #hal::rcc::PllConfig { source: #source, frefdiv: #frefdiv,
                    fbdiv: #fbdiv, frac: #frac, postdiv1: #postdiv1, postdiv2: #postdiv2 })
            }
        });
        quote! {
            for (pll, expected) in [#(#rows),*] {
                if __clocks.pll_config(pll) != Some(expected) {
                    ::consortium_runtime_mcu::log::error!("PLL{}: live configuration differs from the manifest", pll);
                    if matches!(config.clock_check, ClockCheck::Panic) {
                        panic!("PLL{}: live configuration differs from the manifest", pll);
                    }
                }
            }
        }
    };
    let clock_check = if checks.is_empty() && plls.is_empty() {
        quote! {}
    } else {
        quote! {
            if !matches!(config.clock_check, ClockCheck::Off) {
                let __clocks = #hal::rcc::Clocks::live();
                #checks
                #plls
            }
        }
    };
    quote! {
        static __CLOCK_SNAPSHOT: #hal::rcc::Snapshot = #hal::rcc::Snapshot {
            inputs: #hal::rcc::Inputs { #(#inputs)* ..#hal::rcc::Inputs::DEFAULT },
            rates: &[#(#rates),*],
        };
        #hal::rcc::install_snapshot(&__CLOCK_SNAPSHOT);
        #clock_check
    }
}

pub(super) fn check_ccm(checks: &CcmChecks, hal: &syn::Path) -> TokenStream {
    if checks.is_empty() {
        return TokenStream::new();
    }
    let rows = checks.iter().map(|(name, node, min, max)| {
        let read = match node {
            CcmNode::Root(index) => quote!(#hal::clock::root_frequency(#index)),
            CcmNode::Source(name) => quote!(#hal::clock::source_frequency(#name)),
        };
        let (min, max) = (u64::from(*min), u64::from(*max));
        quote! { (#name, #min, #max, #read) }
    });
    quote! {
        if !matches!(config.clock_check, ClockCheck::Off) {
            for (name, min, max, rate) in [#(#rows),*] {
                let measured = rate.map_or(0, |rate| rate.whole_hz());
                if measured == 0 || measured < min || measured > max {
                    ::consortium_runtime_mcu::log::error!(
                        "clock {}: expected {}..={} Hz, measured {} Hz (0 = unavailable)",
                        name, min, max, measured
                    );
                    if matches!(config.clock_check, ClockCheck::Panic) {
                        panic!("clock {}: expected {}..={} Hz, measured {} Hz (0 = unavailable)", name, min, max, measured);
                    }
                }
            }
        }
    }
}

/// The i.MX 95/952 rate snapshot (SUP-C3.3): read every clock the core uses
/// with a polled `CLOCK_RATE_GET` through the SCMI agent `__scmi` built just
/// before, check the manifest's rates, and install it in the chip HAL before
/// the time driver and any driver read it.
///
/// A refused or unanswered read panics naming the node: the System Manager
/// answers `CLOCK_RATE_GET` for every clock id, so a failure is a broken
/// platform, not a missing right. `clock_check = Off` skips only the
/// comparison, since `frequency()` needs the values.
pub(super) fn scmi_snapshot(clocks: &ScmiClocks, hal: &syn::Path) -> TokenStream {
    if clocks.reads.is_empty() {
        return TokenStream::new();
    }
    let reads = clocks
        .reads
        .iter()
        .map(|(id, name)| quote! { (#name, #id) });
    let checks = if clocks.checks.is_empty() {
        quote! {}
    } else {
        let rows = clocks.checks.iter().map(|(name, id, min, max)| {
            let (min, max) = (u64::from(*min), u64::from(*max));
            quote! { (#name, #id, #min, #max) }
        });
        quote! {
            if !matches!(config.clock_check, ClockCheck::Off) {
                for (name, id, min, max) in [#(#rows),*] {
                    let measured = __clocks.get(id).unwrap_or(0);
                    if measured == 0 || measured < min || measured > max {
                        ::consortium_runtime_mcu::log::error!(
                            "clock {}: expected {}..={} Hz, measured {} Hz",
                            name, min, max, measured
                        );
                        if matches!(config.clock_check, ClockCheck::Panic) {
                            panic!("clock {}: expected {}..={} Hz, measured {} Hz", name, min, max, measured);
                        }
                    }
                }
            }
        }
    };
    let timeout = quote! { #hal::hal::timeout::Timeout::DEFAULT };
    quote! {
        {
            let __rates = __scmi.claims(#timeout);
            let mut __clocks = #hal::clock::Clocks::new();
            for (name, id) in [#(#reads),*] {
                let hz = __rates
                    .clock_rate(#hal::hal::pmi::ClockId(id))
                    .unwrap_or_else(|error| {
                        panic!("clock {}: CLOCK_RATE_GET {} failed: {:?}", name, id, error)
                    });
                ::consortium_runtime_mcu::log::trace!(
                    "consortium controller init: clock {} (SCMI {}) = {} Hz", name, id, hz
                );
                __clocks.set(id, hz);
            }
            #checks
            __clocks.install();
        }
    }
}

fn node(node: RccNode, hal: &syn::Path) -> TokenStream {
    let variant = match node {
        RccNode::Hse => quote!(Hse),
        RccNode::Hsi => quote!(Hsi),
        RccNode::Msi => quote!(Msi),
        RccNode::Lsi => quote!(Lsi),
        RccNode::Lse => quote!(Lse),
        RccNode::Audio => quote!(Audio),
        RccNode::Spdif => quote!(Spdif),
        RccNode::Pll(pll) => quote!(Pll(#pll)),
        RccNode::Flexgen(channel) => quote!(Flexgen(#channel)),
        RccNode::LsMcu => quote!(LsMcu),
        RccNode::Apb(bus) => quote!(Apb(#bus)),
        RccNode::TimerGroup(group) => quote!(TimerGroup(#group)),
        RccNode::Adc { second } => quote!(AdcKernel { second: #second }),
        RccNode::Dts => quote!(Dts),
        RccNode::Rtc => quote!(Rtc),
        RccNode::RtcHse => quote!(RtcHse),
    };
    quote!(#hal::rcc::Clock::#variant)
}
