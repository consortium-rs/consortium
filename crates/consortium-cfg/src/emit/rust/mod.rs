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

//! Emits the generated Rust module for one endpoint.

use std::collections::HashMap;

use consortium_data::config::VisibleCore;
use proc_macro2::TokenStream;

use crate::analysis::Analyses;

pub mod address;
pub(crate) mod assignment;
mod clocks;
pub mod debug;
pub mod doorbell;
pub mod executor;
pub mod interrupt;
pub mod ipc;
pub mod memory_x;
pub mod peripheral;
pub mod region;
mod rpmsg;
pub(crate) mod scmi;
pub mod time;
mod wired;

use debug::{DebugLogs, ElfLocation};
use ipc::ShmNode;

/// Generates the per-core IPC initialization module.
///
/// Every core gets channel markers, instance bindings, and a transport
/// installer restricted to the transceivers it participates in.
///
/// The AP additionally emits `Config`, platform `Peripherals`, and a
/// fallible synchronous `init` that opens the declared [`UioDevice`]s.
///
/// [`UioDevice`]: crate::analysis::UioDevice
pub fn initialize(analyses: &Analyses, core: VisibleCore, ty_crate: &syn::Path) -> TokenStream {
    initialize_core(analyses, &analyses.cores.debug, core, ty_crate)
}

/// Emits the AP module using the firmware ELF locations resolved by the builder.
pub fn initialize_application(
    analyses: &Analyses,
    ty_crate: &syn::Path,
    elf_paths: &HashMap<VisibleCore, ElfLocation>,
) -> TokenStream {
    let debug = analyses
        .cores
        .debug
        .clone()
        .with_resolved_elf_paths(elf_paths);
    initialize_core(analyses, &debug, VisibleCore::Ap, ty_crate)
}

fn initialize_core(
    analyses: &Analyses,
    debug: &DebugLogs,
    core: VisibleCore,
    ty_crate: &syn::Path,
) -> TokenStream {
    use quote::{format_ident, quote};

    let uio_ident = format_ident!("uio");

    // A core only constructs the transceivers it participates in.
    let participating: Vec<_> = analyses
        .cores
        .ipc
        .transceivers()
        .iter()
        .filter(|t| t.channel_primary.0 == core || t.channel_secondary.0 == core)
        .cloned()
        .collect();
    // Peripheral singletons only exist for cores with a bundled chip map;
    // the doorbell falls back to its mapped-base constructor elsewhere.
    let available = analyses
        .cores
        .core_peripherals
        .get(&core)
        .map(Vec::as_slice)
        .unwrap_or_default();
    let rpmsg = rpmsg::bindings(analyses, core, ty_crate);
    let wired = wired::bindings(analyses, core, ty_crate);
    let endpoints = ipc::initialize_all(
        &ShmNode::new(participating.clone()),
        core,
        &uio_ident,
        ty_crate,
        &analyses.cores.peripherals.hal_crate,
        available,
        (&rpmsg, &wired),
    );

    match core {
        // The AP falls through to its UIO/`init` bring-up below.
        VisibleCore::Ap => {}
        // Cortex-M controllers additionally get an `init` entry point that
        // programs the MPU and NVIC before constructing the endpoints.
        VisibleCore::Mcore(_) => {
            let mut doorbells =
                ShmNode::new(participating.clone()).doorbell_singletons(core, available);
            doorbells.extend(rpmsg.singleton.clone());
            return controller_init(analyses, debug, core, endpoints, doorbells, &rpmsg, &wired);
        }
        // Other controller families (Cortex-R, RISC-V) have no Cortex-M
        // MPU/NVIC weave yet; emit just the endpoint module.
        _ => return endpoints,
    }

    // `UioDevice::open_named(name, base, enable_irq)` for each declared
    // device, in `analyses.linux.uio.devices` order — the order the generated `uio[i]` indices
    // refer to. The kernel's `uioN` numbering is probe order and differs
    // between device trees, so each device is looked up by the
    // `linux,uio-name` its DTS node carries, with its first window's
    // physical base as the fallback key. Opened handles are Arc-owned by
    // platform resources and cloned into each transport that uses one of
    // their mappings.
    let opens = analyses.linux.uio.devices.iter().map(|(name, device)| {
        let enable_irq = device.irq.is_some();
        let base = u64::from(device.mmap.first().map_or(0, |(base, _)| *base));
        quote! {
            ::std::sync::Arc::new(
                ::consortium_runtime_app::uio::UioDevice::open_named(
                    #name,
                    #base,
                    #enable_irq && config.uio_irqs,
                )?
            )
        }
    });
    // Literal device count for the generated `init` trace line.
    let uio_count = analyses.linux.uio.devices.len();

    // The AP host console for the coprocessor debug rings, if any. Its field
    // is declared *before* `uio` so its threads/handles drop (and stop
    // touching the mappings) before the `UioDevice`s unmap them.
    let host = debug.initialize_host(&uio_ident);
    let (rp_field, rp_name, rp_init) = debug
        .rpmsg_host()
        .map(|h| {
            let field = h.field;
            let name = h.field_name;
            (quote!(#field,), quote!(#name,), h.init)
        })
        .unwrap_or_default();
    let (dbg_field, dbg_field_name, dbg_init, dbg_error_arm) = match &host {
        Some(host) => {
            let field = &host.field;
            let name = &host.field_name;
            let init = &host.init;
            (
                quote! { #field, },
                quote! { #name, },
                quote! { #init },
                quote! {
                    Dbg(::consortium_runtime_app::dbg_console::DbgConsoleError),
                },
            )
        }
        None => (quote! {}, quote! {}, quote! {}, quote! {}),
    };
    let dbg_from = if host.is_some() {
        quote! {
            impl ::core::convert::From<::consortium_runtime_app::dbg_console::DbgConsoleError>
                for ConsortiumInitError
            {
                fn from(e: ::consortium_runtime_app::dbg_console::DbgConsoleError) -> Self {
                    ConsortiumInitError::Dbg(e)
                }
            }
        }
    } else {
        quote! {}
    };

    let rpmsg_variant = &rpmsg.variant;
    let rpmsg_from = &rpmsg.from;
    quote! {
        #endpoints

        /// Aggregate bring-up error for [`init`].
        ///
        /// The variant payloads are surfaced through `Debug` in the
        /// consuming binary (a downstream crate this module is `include!`d
        /// into), which dead-code analysis cannot see, so allow the
        /// otherwise-"never read" fields.
        #[derive(Debug)]
        #[allow(dead_code)]
        enum ConsortiumInitError {
            /// Opening or mapping a UIO device failed.
            Uio(::consortium_runtime_app::uio::UioDeviceError),
            #dbg_error_arm
        }

        impl ::core::convert::From<::consortium_runtime_app::uio::UioDeviceError>
            for ConsortiumInitError
        {
            fn from(e: ::consortium_runtime_app::uio::UioDeviceError) -> Self {
                ConsortiumInitError::Uio(e)
            }
        }

        #dbg_from

        /// Runtime bring-up policy. Every enabled manifest step defaults on.
        #[non_exhaustive]
        pub struct Config {
            pub tracing: bool,
            pub uio_irqs: bool,
            pub dbg_console: bool,
        }

        impl ::core::default::Default for Config {
            fn default() -> Self {
                Self { tracing: true, uio_irqs: true, dbg_console: true }
            }
        }

        /// Platform resources owned by the application endpoint.
        ///
        /// This type deliberately has no `Drop` implementation so fields can
        /// be moved independently. The debug field is declared first so it
        /// stops touching mappings before the UIO devices unmap.
        pub struct Peripherals {
            #dbg_field
            #rp_field
            pub #uio_ident: ::std::vec::Vec<
                ::std::sync::Arc<::consortium_runtime_app::uio::UioDevice>
            >,
        }

        fn init(
            config: Config,
        ) -> ::core::result::Result<(Peripherals, Channels), ConsortiumInitError> {
            if config.tracing {
                ::consortium_runtime_app::init_tracing();
            }
            ::consortium_runtime_app::log::trace!(
                "consortium init: opening {} uio device(s)", #uio_count
            );
            let #uio_ident = ::std::vec![ #(#opens),* ];
            ::consortium_runtime_app::log::trace!(
                "consortium init: installing ipc endpoints"
            );
            __consortium_install_channels(&#uio_ident)?;
            let channels = Channels::take();
            #dbg_init
            #rp_init
            ::consortium_runtime_app::log::trace!("consortium init: resources ready");
            ::core::result::Result::Ok((
                Peripherals { #dbg_field_name #rp_name #uio_ident },
                channels,
            ))
        }

        /// Error union suitable for `#[consortium_runtime_app::main]`.
        ///
        /// `MainOutcome` reports the payload through derived `Debug`, which
        /// dead-code analysis intentionally does not count as a field read.
        #[derive(Debug)]
        #[allow(dead_code)]
        enum ConsortiumError {
            Init(ConsortiumInitError),
            Connect(::consortium_ipc_memory::ConnectError),
            #rpmsg_variant
        }
        #rpmsg_from

        impl ::core::convert::From<ConsortiumInitError> for ConsortiumError {
            fn from(e: ConsortiumInitError) -> Self { Self::Init(e) }
        }

        impl ::core::convert::From<::consortium_ipc_memory::ConnectError>
            for ConsortiumError
        {
            fn from(e: ::consortium_ipc_memory::ConnectError) -> Self {
                Self::Connect(e)
            }
        }
    }
}

/// Wraps a Cortex-M endpoint module with its Embassy-shaped resource types
/// and synchronous `init`.
///
/// The generated `init`:
///
/// - resets the CDBG ring via `ConsortiumLogger::init(base, len)` when a
///   `[dbg.<core>]` logger is present, so the first `defmt` frame lands in a
///   fresh descriptor;
/// - programs one Normal, shareable, non-cacheable MPU carveout per
///   distinct uncached shared IPC region (cacheable windows retain the
///   default write-back attributes and use explicit maintenance), for the
///   Cortex-M families that ship a [`consortium_runtime_mcu::mpu`] helper
///   (ARMv7-M/ARMv8-M). ARMv6-M (`cm0p`) has no data cache and no helper, so
///   it gets NVIC setup only;
/// - invalidates and enables the Cortex-M7 data cache when at least one IPC
///   window uses `config.cache = true`;
/// - unmasks every doorbell NVIC line visible to this core (via
///   [`BellA::nvic_enable`](crate::analysis::vector_table::BellA::nvic_enable));
/// - brings up the sealed Embassy time driver (its timer vector and
///   `defmt::timestamp!` are emitted alongside) when a timer is reserved for
///   this core; and
/// - installs each unsplit IPC transport behind its channel instance; and
/// - returns the peripheral and channel singleton allowlists.
///
/// The platform resource surface is gated to `target_arch = "arm"` so host
/// trybuild can compile the portable instance declarations.
fn controller_init(
    analyses: &Analyses,
    debug: &DebugLogs,
    core: VisibleCore,
    endpoints: proc_macro2::TokenStream,
    doorbell_arguments: Vec<syn::Ident>,
    rpmsg: &rpmsg::Bindings,
    wired: &wired::Bindings,
) -> proc_macro2::TokenStream {
    use quote::quote;

    let wired_install = &wired.install;
    let wired_variant = &wired.variant;
    let wired_from = &wired.from;
    let setup = analyses.cores.controllers.get(&core);
    let uncached = setup.map_or(&[][..], |setup| setup.uncached.as_slice());
    let mpu_stmts: Vec<_> = uncached
        .iter()
        .enumerate()
        .map(|(region, &(base, size))| {
            let region = region as u8;
            quote! {
                /// SAFETY: `init` holds exclusive privileged MPU access during
                /// bring-up; `base`/`size` are this core's validated shared
                /// region from the Consortium hardware layout.
                unsafe {
                    ::consortium_runtime_mcu::mpu::disable_cache(
                        &mut __core.MPU,
                        #region,
                        #base,
                        #size,
                    );
                    ::consortium_runtime_mcu::log::trace!(
                        "consortium controller init: MPU carveout {} base={:#010x} size={:#010x}",
                        #region, #base, #size
                    );
                }
            }
        })
        .collect();
    let enables_dcache = setup.is_some_and(|setup| setup.enable_dcache);
    let enable_dcache = if enables_dcache {
        quote! {
            // `enable_dcache` is idempotent and invalidates all cache lines
            // before setting SCB.CCR.DC, so a reset-started CM7 cannot retain
            // stale data while switching to cached shared-window access.
            __core.SCB.enable_dcache(&mut __core.CPUID);
            ::consortium_runtime_mcu::log::trace!(
                "consortium controller init: Cortex-M7 data cache enabled"
            );
        }
    } else {
        quote! {}
    };

    // MPU carveouts need `MPU`; D-cache bring-up needs `SCB` and `CPUID`.
    // NVIC unmasking is a free function, so a core needing neither skips the
    // steal entirely.
    let steal = if mpu_stmts.is_empty() && !enables_dcache {
        quote! {}
    } else {
        quote! {
            /// SAFETY: `init` runs once during controller bring-up, in
            /// privileged mode, before any other code touches the MPU or
            /// cache-control peripherals.
            let mut __core = unsafe { ::cortex_m::Peripherals::steal() };
        }
    };

    // The doorbell NVIC priority/unpend/enable statements for this core.
    let nvic = analyses
        .vectors
        .doorbells
        .nvic_enable(&core, &analyses.cores.peripherals.hal_crate);

    let stage = analyses
        .imx93_stage
        .as_ref()
        .filter(|(owner, _)| *owner == core)
        .map(|(_, stage)| stage);
    let imx93 = analyses
        .linux
        .memory
        .remoteproc
        .get(&core)
        .is_some_and(|layout| layout.compatible == "fsl,imx93-cm33");
    let scmi_agent = analyses.scmi.get(&core);
    let platform = if stage.is_some() {
        assignment::Platform::Cmse
    } else if scmi_agent.is_some() {
        assignment::Platform::Scmi
    } else {
        assignment::Platform::Mmio
    };
    // Peripheral singleton allowlist and interrupt bindings.
    let assignment = analyses
        .cores
        .peripherals
        .assignment(core, platform, &wired.consumed);
    let peripheral_def = assignment.definition;
    let (early_pins, peripheral_init) = if imx93 {
        (assignment.init, TokenStream::new())
    } else {
        (TokenStream::new(), assignment.init)
    };
    let wired_resources = assignment.consumed;
    let peripheral_value = assignment.value;
    let has_peripherals = assignment.takes_singletons;
    let peripheral_bindings = analyses.cores.peripherals.bindings(core);
    let peripheral_nvic = analyses.cores.peripherals.nvic(core);

    // A `[dbg.<core>]` logger means `defmt` is linked: reset the CDBG ring
    // first thing (before any trace) and emit a `defmt::timestamp!` source.
    let dbg_ring = debug.ring(core);
    let dbg_present = dbg_ring.is_some() || !rpmsg.logger.is_empty();
    let queue_init = &rpmsg.logger;
    let spawner = (!queue_init.is_empty()).then(|| quote!(, spawner: ::embassy_executor::Spawner));
    let spawn = (!queue_init.is_empty()).then(|| {
        quote! {
            if config.logger {
                spawner.spawn(__consortium_drain().expect("debug task already started"));
            }
        }
    });
    // Reset the CDBG ring on every boot so a warm reset does not leave a
    // stale, valid-looking descriptor behind. Must run before the first
    // `defmt` frame below.
    let logger_init = dbg_ring
        .map(|ring| ring.initialize_controller())
        .unwrap_or_default();

    // Embassy registration, timer initialization and vector, and the logger's timestamp.
    let time = crate::emit::rust::time::time_driver_codegen(
        &analyses.cores.peripherals.hal_crate,
        analyses.cores.time_drivers.get(&core),
        dbg_present,
    );
    let crate::emit::rust::time::TimeDriverCodegen {
        registration: time_registration,
        timestamp,
        isr: time_isr,
        bringup: time_bringup,
        takes_singleton: time_takes_singleton,
    } = time;

    // The chip HAL's singletons are taken once and then moved out field by
    // field: to the doorbells, the time driver, and `peripherals()`. Cores
    // that need none of them skip the call, so `init` stays free of an
    // unused binding (and of the HAL's once-only panic).
    let hal: syn::Path = syn::parse_str(&analyses.cores.peripherals.hal_crate)
        .expect("hal_crate must be a valid path");
    let (clock_policy, clock_field, clock_default, clock_init) =
        if let Some(setup) = analyses.clocks.get(&core) {
            (
                quote! { #[cfg(target_arch = "arm")] pub use #hal::rcc::ClockCheck; },
                quote! { pub clock_check: ClockCheck, },
                quote! { clock_check: ClockCheck::default(), },
                clocks::initialize(setup, &hal),
            )
        } else if imx93 {
            (
                quote! { #[cfg(target_arch = "arm")] pub use #hal::clock::ClockCheck; },
                quote! { pub clock_check: ClockCheck, },
                quote! { clock_check: ClockCheck::default(), },
                clocks::check_ccm(&analyses.imx93_clocks, &hal),
            )
        } else if scmi_agent.is_some() {
            let snapshot = analyses
                .scmi_clocks
                .get(&core)
                .map(|clocks| clocks::scmi_snapshot(clocks, &hal))
                .unwrap_or_default();
            (
                quote! { #[cfg(target_arch = "arm")] pub use #hal::clock::ClockCheck; },
                quote! { pub clock_check: ClockCheck, },
                quote! { clock_check: ClockCheck::default(), },
                snapshot,
            )
        } else {
            Default::default()
        };
    let hal_peripherals = if has_peripherals
        || !doorbell_arguments.is_empty()
        || time_takes_singleton
        || scmi_agent.is_some()
    {
        quote! {
            ::consortium_runtime_mcu::log::trace!("before chip init");
            let __p = #hal::init();
            ::consortium_runtime_mcu::log::trace!("after chip init");
        }
    } else {
        quote! {}
    };

    // Every vector this core owns goes in one module. cortex-m-rt's
    // `#[interrupt]` expands to a `interrupt::<NAME>;` existence check, so
    // the attribute needs an `interrupt` path in scope — importing it here
    // rather than at the include site keeps the generated file from
    // depending on (or colliding with) the firmware crate's own `use`.
    // Vectors are bare-metal only: the host trybuild harness never links the
    // chip `rt` vector table, matching the `init` gate.
    let mut vectors = analyses.vectors.doorbells.vectors_with_rpmsg(
        &core,
        &analyses.cores.peripherals.hal_crate,
        rpmsg.block.as_deref(),
    );
    if !time_isr.is_empty() {
        vectors.insert(0, time_isr);
    }
    let executors = analyses
        .cores
        .executors
        .get(&core)
        .map(Vec::as_slice)
        .unwrap_or_default();
    let hal_tokens = quote! { #hal };
    vectors.extend(executor::vectors(executors, &hal_tokens));
    let executor_module = executor::module(executors, &hal_tokens);
    let executor_nvic = executor::nvic(executors, &hal_tokens);
    let vectors = if vectors.is_empty() {
        quote! {}
    } else {
        quote! {
            /// Interrupt vectors for this endpoint's generated bring-up.
            #[cfg(target_arch = "arm")]
            mod __consortium_vectors {
                // Unused when the only vector is the SysTick exception.
                #[allow(unused_imports)]
                use #hal::interrupt;

                #(#vectors)*
            }
        }
    };

    let (stage, claim_init) = if let Some(stage) = stage {
        let version = stage.expected_version();
        let table = stage.render();
        (
            quote! {
                #table
                #[cfg(all(target_arch = "arm", target_os = "none"))]
                __consortium_secure_stage!();
            },
            quote! {
                static __BACKEND: ::consortium_runtime_mcu::static_cell::StaticCell<::consortium_pmi_cmse::Cmse> =
                    ::consortium_runtime_mcu::static_cell::StaticCell::new();
                /// SAFETY: The linked stage is the CM33 reset entry and handed over to this code in non-secure state.
                let __platform = unsafe { ::consortium_pmi_cmse::Cmse::new() }
                    .with_rate_reader(#hal::clock::live_lpcg_rate);
                let version = __platform.version();
                assert_eq!((u32::from(version.abi) << 24) | version.table, #version, "CMSE table version mismatch");
                let __backend = __BACKEND.init(__platform);
                assert!(#hal::claim::install(__backend).is_ok(), "claim backend already installed");
            },
        )
    } else if imx93 {
        (
            TokenStream::new(),
            quote! {
                static __BACKEND: ::consortium_runtime_mcu::static_cell::StaticCell<#hal::claim::Registers> =
                    ::consortium_runtime_mcu::static_cell::StaticCell::new();
                /// SAFETY: The secure-stage opt-out boots this CM33 firmware in secure state.
                let __backend = __BACKEND.init(unsafe { #hal::claim::Registers::new() });
                assert!(#hal::claim::install(__backend).is_ok(), "claim backend already installed");
            },
        )
    } else {
        (TokenStream::new(), TokenStream::new())
    };
    // The SCMI agent takes its MU window from the HAL bundle, so it is built
    // right after `#hal::init()` and before anything that claims a clock.
    let (scmi_alias, scmi_init) = scmi_agent.map_or_else(Default::default, |agent| {
        (scmi::provider_alias(agent), scmi::initialize(agent, &hal))
    });
    let ccm_snapshot = imx93.then(|| quote! { #hal::clock::Clocks::snapshot().install(); });
    let rpmsg_variant = &rpmsg.variant;
    let rpmsg_from = &rpmsg.from;
    quote! {
        #endpoints
        #stage

        #timestamp
        #time_registration
        #vectors
        #executor_module
        #peripheral_bindings
        #clock_policy
        #scmi_alias

        /// Runtime bring-up policy. Enabled manifest steps default on.
        #[cfg(target_arch = "arm")]
        #[non_exhaustive]
        pub struct Config {
            pub logger: bool,
            pub mpu: bool,
            pub nvic: bool,
            #clock_field
        }

        #[cfg(target_arch = "arm")]
        impl ::core::default::Default for Config {
            fn default() -> Self {
                Self { logger: true, mpu: true, nvic: true, #clock_default }
            }
        }

        /// Brings up synchronous platform resources and installs each
        /// unconnected IPC transport into its generated endpoint state.
        #[cfg(target_arch = "arm")]
        fn init(config: Config #spawner) -> (Peripherals, Channels) {
            #claim_init
            if config.logger { #logger_init #queue_init }
            ::consortium_runtime_mcu::log::trace!("consortium controller init: mpu/nvic bring-up");
            #steal
            if config.mpu { #(#mpu_stmts)* }
            #enable_dcache
            if config.nvic {
                #nvic
                #peripheral_nvic
                #executor_nvic
            }
            #hal_peripherals
            #scmi_init
            #early_pins
            #ccm_snapshot
            #clock_init
            #time_bringup
            __consortium_install_channels(#(__p.#doorbell_arguments),*);
            #spawn
            let channels = Channels::take();
            #peripheral_init
            #wired_resources
            #wired_install
            let peripherals = #peripheral_value;
            ::consortium_runtime_mcu::log::trace!("consortium controller init: resources ready");
            (peripherals, channels)
        }

        /// Error union suitable for `#[consortium_runtime_mcu::main]`.
        #[cfg(target_arch = "arm")]
        #[cfg_attr(target_os = "none", derive(Debug, defmt::Format))]
        #[cfg_attr(not(target_os = "none"), derive(Debug))]
        #[allow(dead_code)]
        enum ConsortiumError {
            Connect(::consortium_ipc_memory::ConnectError),
            #rpmsg_variant
            #wired_variant
        }
        #rpmsg_from
        #wired_from

        #[cfg(target_arch = "arm")]
        impl ::core::convert::From<::consortium_ipc_memory::ConnectError>
            for ConsortiumError
        {
            fn from(e: ::consortium_ipc_memory::ConnectError) -> Self {
                Self::Connect(e)
            }
        }

        #peripheral_def
    }
}
