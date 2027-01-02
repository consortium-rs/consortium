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

//! A tiny logging facade that forwards to `defmt`, `tracing`, both, or
//! neither, chosen by Cargo features.
//!
//! Consortium spans `no_std` firmware (which logs with `defmt`) and `std`
//! host-side tooling such as the config codegen (which logs with `tracing`).
//! This module lets a single call site — `consortium_core::log::trace!(...)` —
//! compile against whichever backend the build turns on:
//!
//! - `log-defmt` routes each macro to the matching `defmt` macro.
//! - `log-tracing` routes each macro to the matching `tracing` macro.
//! - With both enabled, every event is emitted to both backends.
//! - With neither enabled, the macros expand to nothing.
//!
//! # Format syntax
//!
//! The portable subset is a format string plus positional arguments —
//! `trace!("channel {} lowered", name)` — or Rust-style implicit captures —
//! `trace!("channel {name} lowered")`. Implicit captures are normalized to
//! indexed arguments before being forwarded, because `defmt` does not parse
//! them itself. Each argument must implement the traits both backends require
//! (`defmt::Format` for `defmt`, `core::fmt::Display`/`Debug` for `tracing`).
//! Backend-specific extensions (`defmt`'s `{=u8}` type hints, `tracing`'s
//! structured fields) are only valid when that backend is the sole one enabled.
//!
//! Log arguments must be side-effect free: when no backend is enabled the
//! macros expand to nothing and the arguments are never evaluated.
//!
//! # Features
//!
//! The backends are `consortium-core` features; the macros are exported at the
//! crate root and re-exported here.
//!
//! - `log-defmt` — forward to the `defmt` logging macros. No direct `defmt`
//!   dependency is needed at the call site: this module re-exports `defmt` (the
//!   re-export exists only when the feature is on, so it is not linked here)
//!   and the dispatch macro binds it into scope for the expansion.
//! - `log-tracing` — forward to the `tracing` logging macros.
//!   `tracing`'s macros are `$crate`-hygienic, so no direct dependency is
//!   needed beyond `consortium-core`.
//!
//! Neither backend leaks its *name* into the call site, so enabling one on
//! `consortium-core` alone resolves. That matters under Cargo feature unification: one
//! workspace member turning on `consortium-core/log-defmt` switches the facade for
//! *every* member sharing the build, including ones whose own `defmt` feature
//! is off and which therefore have no `defmt` in their extern prelude.
//!
//! Names are only half of it, though. With the `defmt` backend live, every
//! logged argument needs a `defmt::Format` impl, and a crate that gates its
//! impls on its *own* `defmt` feature will not have emitted them — foreign
//! types such as `anyhow::Error` cannot have them at all. Gate those impls with
//! [`when_defmt!`](when_defmt) so they track the backend, and, for the types
//! that can never implement it, keep `consortium-core/log-defmt` out of any `default`
//! feature so a host build never switches the backend on by accident.

#[doc(hidden)]
pub use consortium_macros::expand_captures as __expand_captures;

// Each backend is re-exported twice, because the two re-exports do different
// jobs and neither substitutes for the other.
//
// The macros are aliased *by name* (`__defmt_info`, …) because that is the
// reliable way to make them resolvable through `$crate::…` from a downstream
// crate: a bare crate re-export does not reliably expose a `#[macro_export]`
// macro by path across crates.
//
// The crate itself is re-exported because naming the macro is only half of it —
// the macro's *expansion* also has to resolve. See [`defmt`].

/// Re-export of the `defmt` crate, so the facade can supply the name itself.
///
/// Aliasing the level macros is not sufficient on its own. `defmt`'s
/// proc-macros emit *bare* `defmt::export::…` paths (not `::defmt::…`, and not
/// `$crate`-relative — a proc-macro cannot synthesize `$crate`), and those
/// tokens carry call-site hygiene, so they resolve in the module that wrote the
/// log call. A crate with `consortium-core/log-defmt` enabled but no `defmt` of its
/// own has no such name, which is the feature-unification failure this
/// re-export exists to prevent. [`__defmt`] binds it as `defmt` in the block it
/// expands into; that `use` shares call-site hygiene with the emitted paths, so
/// they resolve to it.
///
/// Downstream crates should reach `defmt` items through this re-export rather
/// than through a direct dependency. A crate that writes its own
/// `defmt::Format` impls still needs a direct `defmt` dependency for the trait
/// path, gated on its own `defmt` feature, so the impls track the same feature
/// that selects the backend.
#[cfg(feature = "log-defmt")]
pub use defmt;
#[cfg(feature = "log-defmt")]
#[doc(hidden)]
pub use defmt::{
    debug as __defmt_debug, error as __defmt_error, info as __defmt_info, panic as __defmt_panic,
    trace as __defmt_trace, warn as __defmt_warn,
};
#[cfg(feature = "log-tracing")]
#[doc(hidden)]
pub use tracing::{
    debug as __tracing_debug, error as __tracing_error, info as __tracing_info,
    trace as __tracing_trace, warn as __tracing_warn,
};

// Backend dispatch. `#[cfg]` *inside* an exported macro's body is resolved
// against the *calling* crate's features, not `consortium-core`'s, so the
// selection must happen where it can see core's features: on the definitions of the
// `__defmt`/`__tracing` dispatch macros, gated once each. When a backend is off,
// its dispatch is the no-op arm. The public level macros carry no `#[cfg]`.

/// Routes a level to the aliased `defmt` macro, or nothing when `defmt` is off.
///
/// Each arm expands to a block that first binds the crate's [`defmt`]
/// re-export as `defmt`,
/// which is what lets the bare `defmt::export::…` paths in the expansion
/// resolve without a `defmt` dependency at the call site. The binding is scoped
/// to the block, so it neither collides with nor shadows a `defmt` the calling
/// crate already has in scope.
#[cfg(feature = "log-defmt")]
#[doc(hidden)]
#[macro_export]
macro_rules! __defmt {
    (trace, $($a:tt)*) => {{ use $crate::log::defmt; $crate::log::__defmt_trace!($($a)*) }};
    (debug, $($a:tt)*) => {{ use $crate::log::defmt; $crate::log::__defmt_debug!($($a)*) }};
    (info,  $($a:tt)*) => {{ use $crate::log::defmt; $crate::log::__defmt_info!($($a)*) }};
    (warn,  $($a:tt)*) => {{ use $crate::log::defmt; $crate::log::__defmt_warn!($($a)*) }};
    (error, $($a:tt)*) => {{ use $crate::log::defmt; $crate::log::__defmt_error!($($a)*) }};
}
#[cfg(not(feature = "log-defmt"))]
#[doc(hidden)]
#[macro_export]
macro_rules! __defmt {
    ($level:ident, $($a:tt)*) => {{}};
}

/// Emits the items it wraps only when the `log-defmt` backend is enabled.
///
/// The item-position counterpart to the level macros, and gated the same way:
/// on the *macro definition*, so the items track the `log-defmt`
/// feature rather than the calling crate's.
///
/// That distinction is the point. A `defmt::Format` impl gated on the calling
/// crate's own `defmt` feature goes missing exactly when feature unification
/// turns the backend on from elsewhere — the log call sites then expand to
/// `defmt` code that demands `Format` impls which were never emitted. Gating
/// the impls on the backend instead keeps the two in step no matter which
/// member enabled it.
///
/// Name `defmt` items through the [`defmt`] re-export, so the block needs no
/// direct dependency:
///
/// ```ignore
/// consortium_core::log::when_defmt! {
///     impl consortium_core::log::defmt::Format for Chan {
///         fn format(&self, f: consortium_core::log::defmt::Formatter<'_>) {
///             // `defmt::write!` expands to bare `defmt::…` paths, so bind the
///             // re-export in the body they expand into.
///             use consortium_core::log::defmt;
///             defmt::write!(f, "Chan({=u8})", self.0)
///         }
///     }
/// }
/// ```
#[cfg(feature = "log-defmt")]
#[macro_export]
macro_rules! when_defmt {
    ($($item:tt)*) => { $($item)* };
}

/// Drops the items it wraps, because the `log-defmt` backend is disabled.
#[cfg(not(feature = "log-defmt"))]
#[macro_export]
macro_rules! when_defmt {
    ($($item:tt)*) => {};
}

/// Routes a level to the aliased `tracing` macro, or nothing when it is off.
#[cfg(feature = "log-tracing")]
#[doc(hidden)]
#[macro_export]
macro_rules! __tracing {
    (trace, $($a:tt)*) => { $crate::log::__tracing_trace!($($a)*) };
    (debug, $($a:tt)*) => { $crate::log::__tracing_debug!($($a)*) };
    (info,  $($a:tt)*) => { $crate::log::__tracing_info!($($a)*) };
    (warn,  $($a:tt)*) => { $crate::log::__tracing_warn!($($a)*) };
    (error, $($a:tt)*) => { $crate::log::__tracing_error!($($a)*) };
}

#[cfg(not(feature = "log-tracing"))]
#[doc(hidden)]
#[macro_export]
macro_rules! __tracing {
    ($level:ident, $($a:tt)*) => {{}};
}

// When both backends are disabled, still expand the portable format arguments
// so variables referenced only by a log call count as used. The false branch
// ensures argument expressions are never evaluated at runtime.
#[cfg(not(any(feature = "log-defmt", feature = "log-tracing")))]
#[doc(hidden)]
#[macro_export]
macro_rules! __disabled {
    ($($a:tt)*) => {{
        #[allow(clippy::all)]
        if false {
            let _ = core::format_args!($($a)*);
        }
    }};
}
#[cfg(any(feature = "log-defmt", feature = "log-tracing"))]
#[doc(hidden)]
#[macro_export]
macro_rules! __disabled {
    ($($a:tt)*) => {{}};
}

/// Logs at the `trace` level to every enabled backend. See the
/// [crate docs](crate) for the portable format syntax.
#[macro_export]
macro_rules! trace {
    ($($arg:tt)*) => {{
        $crate::log::__expand_captures!(($crate::__log) (trace) ($($arg)*));
    }};
}

/// Logs at the `debug` level to every enabled backend.
#[macro_export]
macro_rules! debug {
    ($($arg:tt)*) => {{
        $crate::log::__expand_captures!(($crate::__log) (debug) ($($arg)*));
    }};
}

/// Logs at the `info` level to every enabled backend.
#[macro_export]
macro_rules! info {
    ($($arg:tt)*) => {{
        $crate::log::__expand_captures!(($crate::__log) (info) ($($arg)*));
    }};
}

/// Logs at the `warn` level to every enabled backend.
#[macro_export]
macro_rules! warn {
    ($($arg:tt)*) => {{
        $crate::log::__expand_captures!(($crate::__log) (warn) ($($arg)*));
    }};
}

/// Logs at the `error` level to every enabled backend.
#[macro_export]
macro_rules! error {
    ($($arg:tt)*) => {{
        $crate::log::__expand_captures!(($crate::__log) (error) ($($arg)*));
    }};
}

#[doc(hidden)]
#[macro_export]
macro_rules! __log {
    ($level:ident, $($arg:tt)*) => {{
        $crate::__defmt!($level, $($arg)*);
        $crate::__tracing!($level, $($arg)*);
        $crate::__disabled!($($arg)*);
    }};
}

// This function is never run: it keeps implicit-capture expansion type-checked
// for the no-backend, tracing, defmt, and combined feature configurations
// without requiring a linked defmt global logger in tests.
#[cfg(test)]
#[allow(dead_code)]
fn implicit_capture_compiles_for_enabled_backends() {
    let channel = 3u8;
    crate::info!("captured channel {channel}");
}

// Exercised with the `tracing` backend only: a `defmt`-enabled test binary would
// need a linked `#[defmt::global_logger]`, which a plain unit test cannot supply.
#[cfg(all(test, feature = "log-tracing", not(feature = "log-defmt")))]
mod tests {
    // The macros forward the portable subset (format string + positional args)
    // to the enabled backend; here that is `tracing`. This exercises each level
    // and each supported arity so a broken expansion fails to compile.
    #[test]
    fn every_level_forwards() {
        let name = "cm33";
        let channel = 3u8;

        crate::trace!("no args");
        crate::debug!("one arg {}", name);
        crate::info!("two args {} {}", name, channel);
        crate::warn!("warn {}", channel);
        crate::error!("error {}", name);
        crate::error!("captured channel {channel} for {name}");
        crate::error!("captured {name} then positional {}", channel);
    }
}

#[doc(inline)]
pub use crate::{debug, error, info, trace, warn, when_defmt};

// ── Panics and assertions (the `fmt.rs` shim, SUP-D2) ───────────────────────
//
// Embassy's HALs carry a private `fmt.rs` whose `panic!`, `assert!` and `unwrap!`
// go through `defmt` when it is linked, so a firmware image formats its panics with
// `defmt` instead of pulling in `core::fmt`. These are that shim, shared.
//
// Without the `log-defmt` backend every macro forwards to `core`'s own, so host
// and `tracing` builds behave exactly as the standard macros do. With it, each one
// panics through `defmt::panic!` and asks no `defmt::Format` of the values it
// checks: the message names the failing expression instead of printing it. That is
// deliberate. Feature unification can switch the backend on for a crate whose own
// `defmt` feature, and so its `Format` derives, is off (see the module docs); a
// shim that demanded `Format` would then stop that crate compiling. The caller's
// own format arguments follow the same rules as the level macros.

/// The value `unwrap!` takes apart: an `Option` or a `Result`.
#[doc(hidden)]
pub trait __Unwrap {
    type Value;
    type Error: core::fmt::Debug;
    fn __into_result(self) -> Result<Self::Value, Self::Error>;
}

/// `unwrap!` on `None`.
#[doc(hidden)]
#[derive(Debug)]
pub struct __NoneError;

impl<T> __Unwrap for Option<T> {
    type Value = T;
    type Error = __NoneError;
    #[inline]
    fn __into_result(self) -> Result<T, __NoneError> {
        self.ok_or(__NoneError)
    }
}

impl<T, E: core::fmt::Debug> __Unwrap for Result<T, E> {
    type Value = T;
    type Error = E;
    #[inline]
    fn __into_result(self) -> Result<T, E> {
        self
    }
}

#[cfg(feature = "log-defmt")]
#[doc(hidden)]
#[macro_export]
macro_rules! __fmt_panic_with {
    (panic, $($a:tt)*) => {{ use $crate::log::defmt; $crate::log::__defmt_panic!($($a)*) }};
}
#[cfg(not(feature = "log-defmt"))]
#[doc(hidden)]
#[macro_export]
macro_rules! __fmt_panic_with {
    (panic, $($a:tt)*) => { ::core::panic!($($a)*) };
}

/// `panic!` through `defmt` when it is the backend, else `core::panic!`.
#[doc(hidden)]
#[macro_export]
macro_rules! __fmt_panic {
    () => { $crate::__fmt_panic!("explicit panic") };
    ($($arg:tt)+) => {
        $crate::log::__expand_captures!(($crate::__fmt_panic_with) (panic) ($($arg)+))
    };
}

/// `unreachable!` through the shim.
#[doc(hidden)]
#[macro_export]
macro_rules! __fmt_unreachable {
    () => { $crate::__fmt_panic!("internal error: entered unreachable code") };
    ($($arg:tt)+) => { $crate::__fmt_panic!($($arg)+) };
}

/// `todo!` through the shim.
#[doc(hidden)]
#[macro_export]
macro_rules! __fmt_todo {
    () => { $crate::__fmt_panic!("not yet implemented") };
    ($($arg:tt)+) => { $crate::__fmt_panic!($($arg)+) };
}

#[cfg(feature = "log-defmt")]
#[doc(hidden)]
#[macro_export]
macro_rules! __fmt_assert {
    ($cond:expr $(,)?) => {
        if !$cond {
            $crate::__fmt_panic!("assertion failed: {}", ::core::stringify!($cond));
        }
    };
    ($cond:expr, $($arg:tt)+) => {
        if !$cond {
            $crate::__fmt_panic!($($arg)+);
        }
    };
}
#[cfg(not(feature = "log-defmt"))]
#[doc(hidden)]
#[macro_export]
macro_rules! __fmt_assert {
    ($($arg:tt)*) => { ::core::assert!($($arg)*) };
}

#[cfg(feature = "log-defmt")]
#[doc(hidden)]
#[macro_export]
macro_rules! __fmt_assert_eq {
    ($left:expr, $right:expr $(,)?) => {
        match (&$left, &$right) {
            (left, right) => {
                if !(*left == *right) {
                    $crate::__fmt_panic!(
                        "assertion failed: `{} == {}`",
                        ::core::stringify!($left),
                        ::core::stringify!($right)
                    );
                }
            }
        }
    };
    ($left:expr, $right:expr, $($arg:tt)+) => {
        match (&$left, &$right) {
            (left, right) => {
                if !(*left == *right) {
                    $crate::__fmt_panic!($($arg)+);
                }
            }
        }
    };
}
#[cfg(not(feature = "log-defmt"))]
#[doc(hidden)]
#[macro_export]
macro_rules! __fmt_assert_eq {
    ($($arg:tt)*) => { ::core::assert_eq!($($arg)*) };
}

#[cfg(feature = "log-defmt")]
#[doc(hidden)]
#[macro_export]
macro_rules! __fmt_assert_ne {
    ($left:expr, $right:expr $(,)?) => {
        match (&$left, &$right) {
            (left, right) => {
                if *left == *right {
                    $crate::__fmt_panic!(
                        "assertion failed: `{} != {}`",
                        ::core::stringify!($left),
                        ::core::stringify!($right)
                    );
                }
            }
        }
    };
    ($left:expr, $right:expr, $($arg:tt)+) => {
        match (&$left, &$right) {
            (left, right) => {
                if *left == *right {
                    $crate::__fmt_panic!($($arg)+);
                }
            }
        }
    };
}
#[cfg(not(feature = "log-defmt"))]
#[doc(hidden)]
#[macro_export]
macro_rules! __fmt_assert_ne {
    ($($arg:tt)*) => { ::core::assert_ne!($($arg)*) };
}

/// `debug_assert!` through the shim: checked only with `debug_assertions`.
#[doc(hidden)]
#[macro_export]
macro_rules! __fmt_debug_assert {
    ($($arg:tt)*) => { if ::core::cfg!(debug_assertions) { $crate::__fmt_assert!($($arg)*); } };
}

/// `debug_assert_eq!` through the shim.
#[doc(hidden)]
#[macro_export]
macro_rules! __fmt_debug_assert_eq {
    ($($arg:tt)*) => { if ::core::cfg!(debug_assertions) { $crate::__fmt_assert_eq!($($arg)*); } };
}

/// `debug_assert_ne!` through the shim.
#[doc(hidden)]
#[macro_export]
macro_rules! __fmt_debug_assert_ne {
    ($($arg:tt)*) => { if ::core::cfg!(debug_assertions) { $crate::__fmt_assert_ne!($($arg)*); } };
}

#[cfg(feature = "log-defmt")]
#[doc(hidden)]
#[macro_export]
macro_rules! __fmt_unwrap {
    ($value:expr $(,)?) => {
        match $crate::log::__Unwrap::__into_result($value) {
            ::core::result::Result::Ok(value) => value,
            ::core::result::Result::Err(_) => {
                $crate::__fmt_panic!("unwrap of `{}` failed", ::core::stringify!($value))
            }
        }
    };
    ($value:expr, $($arg:tt)+) => {
        match $crate::log::__Unwrap::__into_result($value) {
            ::core::result::Result::Ok(value) => value,
            ::core::result::Result::Err(_) => $crate::__fmt_panic!($($arg)+),
        }
    };
}
#[cfg(not(feature = "log-defmt"))]
#[doc(hidden)]
#[macro_export]
macro_rules! __fmt_unwrap {
    ($value:expr $(,)?) => {
        match $crate::log::__Unwrap::__into_result($value) {
            ::core::result::Result::Ok(value) => value,
            ::core::result::Result::Err(error) => ::core::panic!(
                "unwrap of `{}` failed: {:?}",
                ::core::stringify!($value),
                error
            ),
        }
    };
    ($value:expr, $($arg:tt)+) => {
        match $crate::log::__Unwrap::__into_result($value) {
            ::core::result::Result::Ok(value) => value,
            ::core::result::Result::Err(error) => ::core::panic!(
                "{}: {:?}",
                ::core::format_args!($($arg)+),
                error
            ),
        }
    };
}

/// Panics, through `defmt` when it is the logging backend.
///
/// The same arguments as [`core::panic!`], in the portable format subset.
#[doc(inline)]
pub use crate::__fmt_panic as panic;

/// Panics with "entered unreachable code", through the shim.
#[doc(inline)]
pub use crate::__fmt_unreachable as unreachable;

/// Panics with "not yet implemented", through the shim.
#[doc(inline)]
pub use crate::__fmt_todo as todo;

/// [`core::assert!`] through the shim. Under `defmt` the message names the condition.
#[doc(inline)]
pub use crate::__fmt_assert as assert;

/// [`core::assert_eq!`] through the shim. Under `defmt` the message names both
/// operands instead of printing them, so they need no `defmt::Format`.
#[doc(inline)]
pub use crate::__fmt_assert_eq as assert_eq;

/// [`core::assert_ne!`] through the shim, with the same `defmt` rule as `assert_eq!`.
#[doc(inline)]
pub use crate::__fmt_assert_ne as assert_ne;

/// [`core::debug_assert!`] through the shim.
#[doc(inline)]
pub use crate::__fmt_debug_assert as debug_assert;

/// [`core::debug_assert_eq!`] through the shim.
#[doc(inline)]
pub use crate::__fmt_debug_assert_eq as debug_assert_eq;

/// [`core::debug_assert_ne!`] through the shim.
#[doc(inline)]
pub use crate::__fmt_debug_assert_ne as debug_assert_ne;

/// Unwraps an `Option` or a `Result`, panicking through the shim.
///
/// `unwrap!(value)` or `unwrap!(value, "message {}", arg)`. Without `defmt` the
/// panic prints the error with `Debug`, as `Result::unwrap` does; under `defmt` it
/// names the expression and asks nothing of the error type.
#[doc(inline)]
pub use crate::__fmt_unwrap as unwrap;

// Never run: keeps every shim macro's expansion type-checked for whichever backend
// the build enables, including `defmt` on a firmware target. The values are not
// `defmt::Format`, which is the point: the shim must not ask it of them.
#[cfg(test)]
#[allow(dead_code, clippy::eq_op, unreachable_code)]
fn shim_compiles_for_enabled_backends(flag: bool, value: Option<u8>, result: Result<u8, ()>) -> u8 {
    struct Opaque(u8);
    impl PartialEq for Opaque {
        fn eq(&self, other: &Self) -> bool {
            self.0 == other.0
        }
    }
    impl core::fmt::Debug for Opaque {
        fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
            f.write_str("Opaque")
        }
    }
    let channel = 3u8;
    crate::log::assert!(flag);
    crate::log::assert!(flag, "flag off on channel {}", channel);
    crate::log::assert_eq!(Opaque(1), Opaque(1));
    crate::log::assert_eq!(Opaque(1), Opaque(1), "channel {channel}");
    crate::log::assert_ne!(Opaque(1), Opaque(2));
    crate::log::debug_assert!(flag);
    crate::log::debug_assert_eq!(channel, 3);
    crate::log::debug_assert_ne!(channel, 4);
    let a = crate::log::unwrap!(value);
    let b = crate::log::unwrap!(result, "no result on channel {}", channel);
    if flag {
        crate::log::unreachable!();
    }
    if a == 0 {
        crate::log::todo!();
    }
    if b == 0 {
        crate::log::panic!("channel {channel} failed");
    }
    a + b
}

#[cfg(all(test, not(feature = "log-defmt")))]
mod shim_tests {
    #[test]
    fn unwrap_passes_values_through() {
        assert_eq!(crate::log::unwrap!(Some(3u8)), 3);
        assert_eq!(crate::log::unwrap!(Ok::<u8, ()>(4), "never {}", 1), 4);
    }

    #[test]
    #[should_panic(expected = "unwrap of `None::<u8>` failed: __NoneError")]
    fn unwrap_of_none_names_the_expression() {
        let _ = crate::log::unwrap!(None::<u8>);
    }

    #[test]
    #[should_panic(expected = "bad channel 7: \"io\"")]
    fn unwrap_with_message_appends_the_error() {
        let channel = 7;
        let _ = crate::log::unwrap!(Err::<u8, _>("io"), "bad channel {}", channel);
    }

    #[test]
    #[should_panic(expected = "assertion `left == right` failed")]
    fn assert_eq_forwards_to_core() {
        crate::log::assert_eq!(1, 2);
    }

    #[test]
    #[should_panic(expected = "entered unreachable code")]
    fn unreachable_panics() {
        crate::log::unreachable!();
    }

    #[test]
    fn passing_assertions_are_silent() {
        crate::log::assert!(true);
        crate::log::assert_ne!(1, 2);
        crate::log::debug_assert_eq!(2, 2);
    }
}
