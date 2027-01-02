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

//! Linux runtime for Consortium applications using Tokio, remoteproc and UIO.
//!
//! Call the generated `init(Config::default())?` from your async entry point.
//! Keep the returned peripherals alive while using channels and the debug console.
//! Connect each channel before traffic. The entry macro logs an error return and
//! exits with a nonzero status.
//!
//! On Linux, [`remoteproc`] controls firmware and `uio` (feature `ipc-shm`) maps device windows.
//! [`irq`] dispatches readiness to registered services on Unix.
//!
//! [Consortium guide](https://book.csti.dev/content/guide/runtime.html)

// This crate is Linux-only in production: remoteproc, UIO, TEE, and the entry
// macros all target the A-core Linux runtime. The exception is [`irq`], the
// portable user-space half of the UIO interrupt protocol, which is gated
// `cfg(unix)` so its socketpair-backed tests run on macOS as well as Linux.
// Every other item below is gated `cfg(target_os = "linux")` individually,
// replacing the former crate-level `#![cfg(target_os = "linux")]`.

#[cfg(unix)]
pub mod irq;

#[cfg(target_os = "linux")]
pub mod remoteproc;
#[cfg(all(target_os = "linux", feature = "ipc-shm"))]
pub mod uio;

/// Logging facade re-export for generated AP code. The pipeline emits
/// `::consortium_runtime_app::log::trace!(...)` in the generated `init`, routed
/// here to `tracing`, so endpoint crates need no direct logging dependency.
#[cfg(target_os = "linux")]
pub mod log {
    pub use consortium_core::log::{debug, error, info, trace, warn};
}

#[cfg(all(target_os = "linux", feature = "dbg", feature = "ipc-shm"))]
pub mod dbg_console;

#[cfg(all(target_os = "linux", feature = "ipc-shm"))]
pub use consortium_core;
#[cfg(all(target_os = "linux", feature = "ipc"))]
pub use consortium_core::ipc;
#[cfg(all(target_os = "linux", feature = "ipc-shm"))]
pub use consortium_ipc_memory as ipc_transport;

#[cfg(all(target_os = "linux", feature = "dbg"))]
pub use consortium_dbg_memory as dbg;
#[cfg(feature = "decode")]
pub mod decoder;
#[cfg(all(feature = "dbg-rpmsg", target_os = "linux"))]
pub mod rpmsg_console;

#[cfg(all(target_os = "linux", feature = "tee"))]
pub use consortium_tee as tee;

/// Entry-point macros. Applications write `#[consortium_runtime_app::main]` on
/// their `async fn main()` returning `()` or `Result<(), E: Debug>`.
#[cfg(all(target_os = "linux", feature = "macros"))]
pub use consortium_macros::app_main as main;

/// Install the application's tracing subscriber.
///
/// Idempotent: an already-installed global subscriber is left in place.
#[cfg(target_os = "linux")]
pub fn init_tracing() {
    use tracing_subscriber::{EnvFilter, fmt};
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    let _ = fmt().with_env_filter(filter).try_init();
}

/// Runtime glue for the entry macro.
#[cfg(all(target_os = "linux", feature = "macros"))]
#[doc(hidden)]
pub mod __rt {
    /// Outcomes accepted from a Consortium entry body.
    pub trait MainOutcome {
        /// Report failure and terminate, or return for a successful unit value.
        fn __consortium_report(self);
    }

    impl MainOutcome for () {
        fn __consortium_report(self) {}
    }

    impl<E: ::core::fmt::Debug> MainOutcome for ::core::result::Result<(), E> {
        fn __consortium_report(self) {
            if let ::core::result::Result::Err(error) = self {
                __consortium_main_fail(error);
            }
        }
    }

    /// Install tracing, log a failed entry outcome, and exit non-zero.
    pub fn __consortium_main_fail<E: ::core::fmt::Debug>(error: E) -> ! {
        crate::init_tracing();
        crate::log::error!("consortium main failed: {:?}", error);
        ::std::process::exit(1);
    }
}

/// Include the endpoint module selected by `consortium_builder::build_script::configure()`.
#[macro_export]
macro_rules! include_generated {
    () => {
        include!(concat!(env!("CSTI_OUT_DIR"), "/consortium.gen.rs"));
    };
}
