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

//! Bind RPMsg services to the same singleton bundle as CIPC.
use super::ipc::{DoorbellMeta, codec_path, doorbell_param};
use crate::{analysis::Analyses, ir::RpmsgChannel};
use consortium_data::{config::VisibleCore, database::HardwareDoorbellPeripheralType};
use proc_macro2::{Ident, TokenStream};
use quote::{format_ident, quote};

#[derive(Default)]
pub(super) struct Bindings {
    pub markers: Vec<Ident>,
    pub items: TokenStream,
    pub install: TokenStream,
    pub logger: TokenStream,
    pub singleton: Option<Ident>,
    pub block: Option<String>,
    pub variant: TokenStream,
    pub from: TokenStream,
}

pub(super) fn bindings(analyses: &Analyses, core: VisibleCore, shared: &syn::Path) -> Bindings {
    let host = core == VisibleCore::Ap;
    let links: Vec<_> = analyses
        .linux
        .rpmsg
        .iter()
        .filter(|link| {
            if host {
                !link.host_foreign
            } else {
                link.core == core && !link.remote_foreign
            }
        })
        .collect();
    let Some(first) = links.first() else {
        return Bindings::default();
    };
    let mut out = Bindings::default();
    let (transport, error, gate) = if host {
        (
            quote!(::consortium_ipc_rpmsg::linux::Linux),
            quote!(::consortium_ipc_rpmsg::linux::Error),
            quote!(),
        )
    } else {
        let count = links.len() + usize::from(links.iter().any(|link| link.debug.is_some()));
        firmware(
            &mut out,
            first,
            &links,
            &analyses.cores.peripherals.hal_crate,
            analyses.linux.memory.remoteproc[&core].secure_stage,
        );
        (
            quote!(::consortium_ipc_rpmsg::remote::Channel<'static,__RpmsgHw,16,#count>),
            quote!(::consortium_ipc_rpmsg::remote::Error),
            quote!(#[cfg(target_arch = "arm")]),
        )
    };
    let debug = (!host).then(|| quote! {#[cfg_attr(target_os="none",defmt(Debug2Format))]});
    out.variant = quote! {Rpmsg(#debug #error),};
    out.from = quote! {
        #gate
        impl From<#error> for ConsortiumError {
            fn from(e: #error) -> Self { Self::Rpmsg(e) }
        }
    };
    for link in links {
        let marker = format_ident!("{}", link.name.to_ascii_uppercase());
        let cmd = format_ident!("{}", link.host_type);
        let reading = format_ident!("{}", link.remote_type);
        let (tx, rx, side) = if host {
            (cmd, reading, quote!(::consortium_core::Primary))
        } else {
            (reading, cmd, quote!(::consortium_core::Secondary))
        };
        let mtu = link.mtu as usize;
        let codec = codec_path(link.codec, link.mtu);
        let name = &link.service;
        let (hash, params) = if link.host_foreign || link.remote_foreign {
            (quote!(0), quote!(::consortium_ipc_rpmsg::Params::Foreign))
        } else {
            (
                quote!(::consortium_core::ipc::fingerprint::<Self,#side>(#mtu)),
                quote!(::consortium_ipc_rpmsg::Params::Consortium(
                    Self::FINGERPRINT
                )),
            )
        };
        let open = if host {
            let index = link.index;
            let addr = link
                .address
                .map_or_else(|| quote!(None), |addr| quote!(Some(#addr)));
            quote!(::consortium_ipc_rpmsg::linux::Linux::new(#index,#name,#addr))
        } else {
            let addr = link.address.expect("resolved local address");
            quote!(__rpmsg_device().await?.channel(#addr,#name)?)
        };
        out.install.extend(quote! {
            <channels::#marker as ::consortium_ipc_memory::SealedInstance>::install(None);
        });
        out.items.extend(quote! {
            #gate
            ::consortium_ipc_memory::impl_endpoint!(#marker, #shared::#tx, #shared::#rx, #codec, #mtu);
            #gate
            impl ::consortium_ipc_memory::Instance for channels::#marker {
                type Transport = #transport;
                type ConnectError = #error;
                const MTU: usize = #mtu;
                const FINGERPRINT: u64 = #hash;
                async fn establish(
                    installed: Option<Self::Transport>,
                ) -> Result<(Self::Transport, ::consortium_core::Chan, ::consortium_core::Chan), Self::ConnectError> {
                    let mut transport = match installed {
                        Some(existing) => existing,
                        None => #open,
                    };
                    ::consortium_core::Connect::connect(&mut transport, #params).await?;
                    /// SAFETY: each RPMsg transport represents exactly one logical
                    /// channel. The RPMsg address is carried separately on the wire.
                    let chan = unsafe { ::consortium_core::Chan::new_unchecked(0) };
                    Ok((transport, chan, chan))
                }
                fn reunite(
                    tx: <Self::Transport as ::consortium_core::Split>::Tx,
                    rx: <Self::Transport as ::consortium_core::Split>::Rx,
                ) -> Result<Self::Transport, Self::ConnectError> {
                    <#transport>::reunite(tx, rx)
                }
            }
        });
        out.markers.push(marker);
    }
    out
}

fn firmware(
    out: &mut Bindings,
    first: &RpmsgChannel,
    links: &[&RpmsgChannel],
    hal: &str,
    secure_stage: bool,
) {
    let driver = if secure_stage {
        out.items.extend(quote! {
            #[cfg(target_arch = "arm")]
            ::consortium_runtime_mcu::rpmsg_table_veneers!();
        });
        quote!(__rpmsg_secure_driver())
    } else {
        quote!(::consortium_runtime_mcu::rsc_table::rpmsg().and_then(|t| t.driver()))
    };
    let bus = &first.bus;
    let meta: DoorbellMeta = bus.doorbell.parse().expect("validated mailbox");
    let side = first.controller_side();
    let singleton = meta.singleton(side);
    let param = doorbell_param(&singleton);
    let hal: syn::Path = syn::parse_str(hal).unwrap();
    let id = meta.id.unwrap_or(1) as usize;
    let model = format_ident!("{}", meta.r#type.to_string());
    let family = format_ident!("{}", meta.r#type.to_string().to_lowercase());
    let claim = (meta.r#type == HardwareDoorbellPeripheralType::Mu)
        .then(|| quote!(.expect("MU clock claim refused")));
    let count = links.len() + usize::from(links.iter().any(|link| link.debug.is_some()));
    let debug = links.iter().find_map(|link| link.debug);
    let addresses = links
        .iter()
        .map(|c| c.address.expect("local address"))
        .chain(debug.map(|(address, _)| address));
    if let Some((address, mtu)) = debug {
        out.items.extend(quote! {
            #[cfg(target_arch="arm")]
            type __DebugQueue = ::consortium_runtime_mcu::dbg_rpmsg::Queue<
                ::consortium_ipc_rpmsg::remote::ChannelTx<'static,__RpmsgHw,16,#count>>;
            #[cfg(target_arch="arm")]
            static __DEBUG_QUEUE: __DebugQueue = __DebugQueue::new(#mtu);
            #[cfg(target_arch="arm")]
            #[::embassy_executor::task]
            async fn __consortium_drain() {
                if let Ok(device) = __rpmsg_device().await
                    && let Ok(channel) = device.channel(#address, "rpmsg-raw") {
                    let _ = __DEBUG_QUEUE.run(channel).await;
                }
            }
        });
        out.logger = quote! {
            static WRITER: ::consortium_runtime_mcu::static_cell::StaticCell<&'static __DebugQueue> =
                ::consortium_runtime_mcu::static_cell::StaticCell::new();
            ::consortium_runtime_mcu::logger::ConsortiumLogger::install(WRITER.init(&__DEBUG_QUEUE));
        };
    }
    let lines = bus.lines;
    let [tx, rx, pool] = bus.windows.map(|window| {
        let base = window.base as usize;
        let len = window.length as usize;
        quote! {::consortium_ipc_rpmsg::remote::Mapping{
            da:#base as u64,
            region: ::consortium_core::UncachedRegion::new(#base as *mut u8,#len),
        }}
    });
    out.singleton = Some(singleton);
    out.block = Some(bus.doorbell.clone());
    let bell = meta.as_type(side);
    let side = format_ident!("{side:?}");
    out.install.extend(quote! {
        let mailbox: #bell = #hal::bell::#family(#param)#claim;
        __CONSORTIUM_RPMSG.install(mailbox.hw().clone());
    });
    out.items.extend(quote! {
        #[cfg(target_arch = "arm")]
        type __RpmsgHw = ::consortium_core::bell::#family::#model<::consortium_core::#side, #id>;
        #[cfg(target_arch = "arm")]
        static __CONSORTIUM_RPMSG: ::consortium_ipc_rpmsg::remote::Bus<__RpmsgHw, #count> =
            ::consortium_ipc_rpmsg::remote::Bus::new();
        #[cfg(target_arch = "arm")]
        async fn __rpmsg_device() -> Result<
            &'static ::consortium_ipc_rpmsg::remote::RpmsgRemote<__RpmsgHw, 16, #count>,
            ::consortium_ipc_rpmsg::remote::Error,
        > {
            /// SAFETY: this bus exclusively owns the claimed mailbox and the
            /// non-cacheable BSP reservations. Driver readiness precedes access.
            unsafe {
                __CONSORTIUM_RPMSG.ready(
                    [#(#lines),*],
                    [#(#addresses),*],
                    || #driver.map(|d| (d.features, d.rings)),
                    || ::consortium_ipc_rpmsg::remote::Memory {
                        rings: [#tx, #rx],
                        buffers: #pool,
                        align: 16,
                    },
                ).await
            }
        }
    });
}
