#![no_std]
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

//! Controller firmware runtime for Embassy and Linux remoteproc.
//!
//! The `main` attribute supplies the executor entry point. Call generated
//! `init` explicitly to configure local hardware. Connect individual endpoints
//! afterward. An error return logs the failure and parks the core.
//!
//! See [`rsc_table`] for remoteproc resource records and [`mpu`] for Cortex-M
//! memory attributes. Use `static_buf!` for static transport scratch space.
//!
//! [Consortium guide](https://book.csti.dev/content/guide/runtime.html)

pub mod mpu;
pub mod rsc_table;

/// Logging facade re-export for generated controller code. The pipeline emits
/// `::consortium_runtime_mcu::log::trace!(...)` in the generated `init`, routed
/// to `defmt` when this crate's `defmt` feature is on (and the firmware crate
/// depends on `defmt`), otherwise a no-op.
pub mod log {
    pub use consortium_core::log::{debug, error, info, trace, warn};
}

#[cfg(feature = "dbg")]
pub use consortium_dbg_memory as dbg;
#[cfg(feature = "logger")]
pub mod logger;
#[cfg(all(target_os = "none", feature = "panic-handler"))]
mod panic;
#[cfg(feature = "dbg-rpmsg")]
pub use consortium_dbg_rpmsg as dbg_rpmsg;

#[cfg(feature = "ipc-can")]
pub use consortium_ipc_can;

pub use consortium_core;

#[cfg(feature = "ipc-shm")]
pub use consortium_ipc_memory;

#[cfg(feature = "ipc-uart")]
pub use consortium_ipc_uart;

/// Entry-point macros. Firmware writes `#[consortium_runtime_mcu::main]` on its
/// `async fn main(spawner: Spawner)` returning `()` or `Result<(), E: Debug>`.
#[cfg(feature = "macros")]
pub use consortium_macros::mcu_main as main;

/// Runtime glue for the entry macro.
#[cfg(feature = "macros")]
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

    /// Log a failed entry outcome and park the controller core.
    pub fn __consortium_main_fail<E: ::core::fmt::Debug>(error: E) -> ! {
        #[cfg(feature = "defmt")]
        crate::log::error!(
            "consortium main failed: {:?}",
            ::defmt::Debug2Format(&error)
        );
        #[cfg(not(feature = "defmt"))]
        let _ = error;
        loop {
            ::cortex_m::asm::wfi();
        }
    }
}

/// Macro for declaring a static scratch buffer with proper alignment.
///
/// # Example
///
/// ```ignore
/// static_buf!(MY_BUF, 1024);  // Declares static mut MY_BUF: [u8; 1024]
/// ```
#[macro_export]
macro_rules! static_buf {
    ($name:ident, $size:expr) => {
        static $name: $crate::static_cell::StaticCell<[u8; $size]> =
            $crate::static_cell::StaticCell::new([0u8; $size]);
    };
}

pub use static_cell;

/// Include the endpoint module selected by `consortium_builder::build_script::configure()`.
#[macro_export]
macro_rules! include_generated {
    () => {
        include!(concat!(env!("CSTI_OUT_DIR"), "/consortium.gen.rs"));
    };
}
