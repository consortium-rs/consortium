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

//! The SCMI agent in generated controller `init()` (SUP-C3.1).
//!
//! On i.MX 95/952 the System Manager owns clocks and pads, and the M7 asks for
//! them over SCMI. Generated `init()` builds the agent from the chip database's
//! `platform.scmi` record ([`ScmiAgent`]) right after the chip HAL hands out its
//! singletons, and before the time driver, the IPC doorbells or any driver:
//!
//! 1. the MU window singleton becomes the doorbell, through the chip HAL's
//!    `bell::mu`, so nothing else can build one over it;
//! 2. the record's SMT buffer, at this core's peripheral alias, becomes the
//!    channel, with the System Manager's CRC32 where the record says so;
//! 3. one blocking, polled BASE `PROTOCOL_VERSION` proves the platform answers.
//!    A board whose System Manager does not is misconfigured, and `init()`
//!    panics naming the doorbell;
//! 4. the client goes into a `SharedClient`, and its `ScmiClaims` handle, given
//!    the chip HAL's `pinctrl::IOMUXC` layout, is installed as the chip HAL's
//!    claim backend. `assign_pins!` in the same `init()` then routes each pad
//!    through the System Manager (SUP-C3.2);
//! 5. `Peripherals::PLATFORM` is the `ScmiPlatform` handle: the async
//!    `consortium_hal::pmi` providers over the same client, completing by the
//!    doorbell when the record says the platform rings it.

use proc_macro2::{Literal, TokenStream};
use quote::quote;
use syn::Path;

use crate::analysis::scmi::ScmiAgent;

/// The poll budget every blocking SCMI exchange in `init()` and in the claim
/// seam may spend: the HAL's default driver budget.
fn timeout(hal: &Path) -> TokenStream {
    quote! { #hal::hal::timeout::Timeout::DEFAULT }
}

/// The doorbell type the agent rings.
fn bell_type(agent: &ScmiAgent) -> TokenStream {
    agent.doorbell.as_type(agent.side)
}

/// The type of `Peripherals::PLATFORM`, emitted as the `PlatformProvider` alias.
pub(crate) fn provider_alias(agent: &ScmiAgent) -> TokenStream {
    let bell = bell_type(agent);
    quote! {
        /// The System Manager's platform-management providers
        /// (`consortium_hal::pmi`), as handed out in `Peripherals::PLATFORM`.
        #[cfg(target_arch = "arm")]
        pub type PlatformProvider = ::consortium_pmi_scmi::ScmiPlatform<
            'static,
            ::consortium_core::UncachedRegion,
            #bell,
        >;
    }
}

/// The statements that build the agent and install its claim backend. They
/// leave the shared client in `__scmi` for `Peripherals::PLATFORM`.
pub(crate) fn initialize(agent: &ScmiAgent, hal: &Path) -> TokenStream {
    let bell = bell_type(agent);
    let singleton = agent.singleton();
    let base = Literal::usize_suffixed(agent.shmem_base as usize);
    let length = Literal::usize_suffixed(agent.shmem_length as usize);
    let a2p = Literal::u8_suffixed(agent.a2p);
    let name = &agent.agent;
    let window = singleton.to_string();
    let check = if agent.crc32 {
        quote! { ::consortium_pmi_scmi::SmtCheck::Crc32 }
    } else {
        quote! { ::consortium_pmi_scmi::SmtCheck::None }
    };
    let completion = if agent.doorbell_completion {
        quote! { ::consortium_pmi_scmi::Completion::Doorbell(__a2p) }
    } else {
        quote! { ::consortium_pmi_scmi::Completion::Poll }
    };
    let timeout = timeout(hal);
    let refused = format!("{window}: the SCMI doorbell's clock claim was refused: {{:?}}");
    let silent = format!(
        "SCMI agent {name}: System Manager did not answer on {window} \
         (BASE PROTOCOL_VERSION: {{:?}})"
    );
    let window_error = format!("SCMI agent {name}: the SMT buffer is unusable: {{:?}}");
    let line_error = format!(
        "SCMI agent {name}: line {} is not a doorbell line",
        agent.a2p
    );
    quote! {
        let __scmi: &'static ::consortium_pmi_scmi::SharedClient<
            ::consortium_core::UncachedRegion,
            #bell,
        > = {
            static __SCMI: ::consortium_runtime_mcu::static_cell::StaticCell<
                ::consortium_pmi_scmi::SharedClient<::consortium_core::UncachedRegion, #bell>,
            > = ::consortium_runtime_mcu::static_cell::StaticCell::new();
            static __CLAIMS: ::consortium_runtime_mcu::static_cell::StaticCell<
                ::consortium_pmi_scmi::ScmiClaims<
                    'static,
                    ::consortium_core::UncachedRegion,
                    #bell,
                >,
            > = ::consortium_runtime_mcu::static_cell::StaticCell::new();
            let __bell: #bell = #hal::bell::mu(__p.#singleton)
                .unwrap_or_else(|error| panic!(#refused, error));
            /// SAFETY: `base..base + length` is the `platform.scmi` record's
            /// request channel at this core's peripheral alias. The System
            /// Manager grants it to this agent, `consortium-cfg` keeps every
            /// other user off it (CFG0702), and it is Device memory, which is
            /// never cached.
            let __region = unsafe {
                ::consortium_core::UncachedRegion::new(#base as *mut u8, #length)
            };
            let __smt = ::consortium_pmi_scmi::Smt::with_check(__region, #check)
                .unwrap_or_else(|error| panic!(#window_error, error));
            let __a2p = ::consortium_core::Chan::new::<#bell>(#a2p)
                .unwrap_or_else(|_| panic!(#line_error));
            let mut __client = ::consortium_pmi_scmi::Client::new(
                __smt,
                __bell,
                __a2p,
                ::consortium_pmi_scmi::Completion::Poll,
            );
            let mut __deadline = #timeout.start();
            let __version = __client
                .blocking_protocol_version(::consortium_pmi_scmi::ProtocolId::BASE, || {
                    __deadline.tick().is_err()
                })
                .unwrap_or_else(|error| panic!(#silent, error));
            ::consortium_runtime_mcu::log::trace!(
                "consortium controller init: SCMI agent {} on {}, BASE v{}.{}",
                #name, #window, __version.major(), __version.minor()
            );
            __client.set_completion(#completion);
            let __shared = __SCMI.init(::consortium_pmi_scmi::SharedClient::new(__client));
            let __backend = __CLAIMS.init(
                __shared.claims(#timeout).with_iomuxc(#hal::pinctrl::IOMUXC),
            );
            assert!(#hal::claim::install(__backend).is_ok(), "claim backend already installed");
            __shared
        };
    }
}

#[cfg(test)]
mod tests {
    use consortium_cfg_common::database::HardwareDoorbellPeripheralType;

    use super::*;
    use crate::emit::rust::ipc::{DoorbellMeta, DoorbellRingerSide};

    fn agent(crc32: bool, doorbell_completion: bool) -> ScmiAgent {
        ScmiAgent {
            agent: "M7".into(),
            doorbell: DoorbellMeta {
                r#type: HardwareDoorbellPeripheralType::Mu,
                id: Some(5),
            },
            side: DoorbellRingerSide::Primary,
            a2p: 0,
            doorbell_completion,
            shmem_base: 0x4461_1000,
            shmem_length: 0x80,
            crc32,
            irq: Some(205),
        }
    }

    #[test]
    fn the_record_decides_the_check_and_the_completion() {
        let hal: Path = syn::parse_str("::consortium_hal_imx9").unwrap();
        let tokens = initialize(&agent(true, true), &hal).to_string();
        assert!(tokens.contains("bell :: mu (__p . MU5_MUA)"));
        assert!(tokens.contains("1147211776usize as * mut u8 , 128usize"));
        assert!(tokens.contains("SmtCheck :: Crc32"));
        assert!(
            tokens.contains(
                "set_completion (:: consortium_pmi_scmi :: Completion :: Doorbell (__a2p))"
            )
        );
        // The probe is polled whatever the record says.
        assert!(tokens.contains("Client :: new (__smt , __bell , __a2p , :: consortium_pmi_scmi :: Completion :: Poll ,)"));
        assert!(tokens.contains("System Manager did not answer on MU5_MUA"));

        let tokens = initialize(&agent(false, false), &hal).to_string();
        assert!(tokens.contains("SmtCheck :: None"));
        assert!(tokens.contains("set_completion (:: consortium_pmi_scmi :: Completion :: Poll)"));
    }

    #[test]
    fn only_a_doorbell_completed_agent_needs_a_vector() {
        let core = consortium_cfg_common::config::VisibleCore::Mcore(
            consortium_cfg_common::config::McoreName::Cm7,
        );
        let bell = agent(true, true).bell(core).unwrap();
        assert_eq!(bell.channels, [0]);
        assert_eq!(bell.irq[&core].number, 205);
        assert_eq!(bell.side[&core], DoorbellRingerSide::Primary);
        assert!(agent(true, false).bell(core).is_none());
    }
}
