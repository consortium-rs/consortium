// SPDX-License-Identifier: Apache-2.0

//! Install dedicated controller links after pin assignment and clock setup.
use super::ipc::codec_path;
use crate::{analysis::Analyses, target::Family};
use consortium_data::config::{
    VisibleCore,
    ipc::{UartDma, WiredConfig, WiredRole},
};
use proc_macro2::{Ident, TokenStream};
use quote::{format_ident, quote};
use std::collections::BTreeSet;

#[derive(Default)]
pub(super) struct Bindings {
    pub consumed: BTreeSet<String>,
    pub install: TokenStream,
    pub markers: Vec<Ident>,
    pub items: TokenStream,
    pub variant: TokenStream,
    pub from: TokenStream,
}

pub(super) fn bindings(a: &Analyses, core: VisibleCore, shared: &syn::Path) -> Bindings {
    let mut out = Bindings::default();
    let peripherals = &a.cores.peripherals;
    let hal: syn::Path = syn::parse_str(&peripherals.hal_crate).expect("HAL path");
    let mut errors = BTreeSet::new();
    for link in &a.cores.wired {
        if !peripherals
            .instances
            .iter()
            .any(|p| p.owner == core && p.singleton == link.peripheral)
        {
            continue;
        }
        let marker = format_ident!("{}", link.name.to_ascii_uppercase());
        let tx = format_ident!("{}", link.tx);
        let rx = format_ident!("{}", link.rx);
        let mtu = usize::from(link.mtu);
        let codec = codec_path(link.codec, link.mtu.into());
        let side = match link.role {
            WiredRole::Primary => quote!(::consortium_core::Primary),
            WiredRole::Secondary => quote!(::consortium_core::Secondary),
        };
        let port = format_ident!("{}", link.peripheral);
        out.consumed.insert(link.peripheral.clone());
        let mode = quote!(#hal::mode::Async);
        let (kind, chan, transport, open) = match &link.config {
            WiredConfig::Can {
                tx_id,
                rx_id,
                extended,
                bitrate,
                data_bitrate,
            } => {
                let id = |n: u32| {
                    if *extended {
                        quote!(Id::Extended(ExtendedId::new(#n).unwrap()))
                    } else {
                        let n = n as u16;
                        quote!(Id::Standard(StandardId::new(#n).unwrap()))
                    }
                };
                let tx_id = id(*tx_id);
                let rx_id = id(*rx_id);
                let (size, new) = if let Some(rate) = data_bitrate {
                    (
                        64usize,
                        quote! {
                            let mut fd = #hal::can::FdConfig::default();
                            fd.data_bitrate = #rate;
                            #hal::can::Can::new_fd(#port, Irqs, cfg, fd)
                        },
                    )
                } else {
                    (8usize, quote!(#hal::can::Can::new(#port, Irqs, cfg)))
                };
                (
                    "Can",
                    0u8,
                    quote!(::consortium_runtime_mcu::consortium_ipc_can::CanTransport<
                    #hal::can::CanTx<'static, #mode, #size>, #hal::can::CanRx<'static, #mode, #size>>),
                    quote! {
                        use ::consortium_runtime_mcu::consortium_ipc_can::{
                            CanTransport, rx_buf_len, embedded_can::*,
                        };
                        static RX: StaticCell<[u8; rx_buf_len(#mtu)]> = StaticCell::new();
                        let transport = CanTransport::new_filtered(
                            chan, #tx_id, #rx_id, RX.init([0; rx_buf_len(#mtu)]), #mtu,
                            |filters| {
                                let mut cfg = #hal::can::Config::default();
                                cfg.bitrate = #bitrate;
                                cfg.filters = filters;
                                let controller = { #new }?;
                                Ok::<_, #hal::can::ConfigError>(controller.split())
                            },
                        ).expect("CAN IPC setup");
                    },
                )
            }
            WiredConfig::Uart {
                chan,
                baud,
                rts_cts,
                dma,
            } => {
                let new = if *rts_cts {
                    quote! {
                        /// SAFETY: Both flow-control routes are assigned exclusively to this UART.
                        let pins = unsafe { #hal::uart::RtsCts::<#hal::peripherals::#port>::new() };
                        #hal::uart::Uart::new_with_rtscts(#port, pins, Irqs, cfg)
                    }
                } else {
                    quote!(#hal::uart::Uart::new(#port, Irqs, cfg))
                };
                let (rx_ty, ring) = if let Some(dma) = dma {
                    out.consumed.insert(dma.channel.clone());
                    (
                        quote!(#hal::uart::RingBufferedUartRx<'static, 'static>),
                        dma_ring(&hal, &port, dma, peripherals.family),
                    )
                } else {
                    (quote!(#hal::uart::UartRx<'static, #mode>), quote!())
                };
                (
                    "Uart",
                    *chan,
                    quote!(::consortium_runtime_mcu::consortium_ipc_uart::UartTransport<#rx_ty, #hal::uart::UartTx<'static, #mode>>),
                    quote! {
                        use ::consortium_runtime_mcu::consortium_ipc_uart::{UartTransport, rx_buf_len, tx_buf_len};
                        static RX: StaticCell<[u8; rx_buf_len(#mtu)]> = StaticCell::new();
                        static TX: StaticCell<[u8; tx_buf_len(#mtu)]> = StaticCell::new();
                        let mut cfg = #hal::uart::Config::default();
                        cfg.baudrate = #baud;
                        let (tx, rx) = { #new }.expect("UART IPC setup").split();
                        #ring
                        let transport = UartTransport::new(
                            chan, rx, tx,
                            RX.init([0; rx_buf_len(#mtu)]),
                            TX.init([0; tx_buf_len(#mtu)]),
                            #mtu,
                        ).expect("UART IPC buffers");
                    },
                )
            }
        };
        let module = format_ident!("{}", kind.to_ascii_lowercase());
        let ipc = format_ident!("consortium_ipc_{}", module);
        let error = quote!(::consortium_runtime_mcu::#ipc::Error<#hal::#module::Error>);
        if errors.insert(kind) {
            let variant = format_ident!("{}", kind);
            out.variant.extend(
                quote!(#variant(#[cfg_attr(target_os = "none", defmt(Debug2Format))] #error),),
            );
            out.from.extend(quote! {
                #[cfg(target_arch = "arm")]
                impl From<#error> for ConsortiumError {
                    fn from(error: #error) -> Self { Self::#variant(error) }
                }
            });
        }
        out.install.extend(quote! {{
            use ::consortium_runtime_mcu::static_cell::StaticCell;
            /// SAFETY: UART accepts every byte and CAN uses one local channel.
            let chan = unsafe { ::consortium_core::Chan::new_unchecked(#chan) };
            #open
            <channels::#marker as ::consortium_ipc_memory::SealedInstance>::install(Some(transport));
        }});
        out.items.extend(quote! {
            #[cfg(target_arch = "arm")]
            ::consortium_ipc_memory::impl_endpoint!(#marker, #shared::#tx, #shared::#rx, #codec, #mtu);
            #[cfg(target_arch = "arm")]
            impl ::consortium_ipc_memory::Instance for channels::#marker {
                type Transport = #transport;
                type ConnectError = #error;
                const MTU: usize = #mtu;
                const FINGERPRINT: u64 = ::consortium_core::ipc::fingerprint::<Self, #side>(#mtu);
                async fn establish(
                    installed: Option<Self::Transport>,
                ) -> Result<(Self::Transport, ::consortium_core::Chan, ::consortium_core::Chan), Self::ConnectError> {
                    let mut transport = installed.expect("wired endpoint installed by init");
                    ::consortium_core::Connect::connect(&mut transport, Self::FINGERPRINT).await?;
                    let chan = transport.chan();
                    Ok((transport, chan, chan))
                }
                fn reunite(
                    tx: <Self::Transport as ::consortium_core::Split>::Tx,
                    rx: <Self::Transport as ::consortium_core::Split>::Rx,
                ) -> Result<Self::Transport, Self::ConnectError> {
                    Ok(<#transport>::reunite(tx, rx))
                }
            }
        });
        out.markers.push(marker);
    }
    out
}

fn dma_ring(hal: &syn::Path, port: &Ident, dma: &UartDma, family: Family) -> TokenStream {
    let channel = format_ident!("{}", dma.channel);
    let base = dma.memory.base as usize;
    let length = dma.memory.length as usize;
    let (node, ring) = if family == Family::Stm32mp2 {
        (
            quote!(, node),
            quote! {
                let (head, ring) = storage.split_at_mut(32);
                /// SAFETY: The aligned first 32 bytes are reserved for this channel's link node.
                let node = unsafe {
                    &mut *head.as_mut_ptr().cast::<::core::mem::MaybeUninit<#hal::dma::DmaNode>>()
                }.write(#hal::dma::DmaNode::new());
            },
        )
    } else {
        (quote!(), quote!(let ring = storage;))
    };
    quote! {
        static DMA: StaticCell<#hal::dma::DmaChannel<'static, #hal::peripherals::#channel, #hal::mode::Async>> = StaticCell::new();
        let dma = DMA.init(#hal::dma::DmaChannel::new(#channel, Irqs).expect("UART RX DMA claim"));
        /// SAFETY: The manifest reserves this aligned, non-overlapping SRAM window
        /// for this DMA receiver. Init consumes the channel exactly once.
        let storage = unsafe { ::core::slice::from_raw_parts_mut(#base as *mut u8, #length) };
        #ring
        /// SAFETY: The board supplies DMA-visible SRAM mapped uncached by the MPU.
        let rx = unsafe {
            rx.into_ring_buffered::<#hal::peripherals::#port, #hal::peripherals::#channel>(
                dma, ring #node
            )
        }.expect("UART RX ring");
    }
}
