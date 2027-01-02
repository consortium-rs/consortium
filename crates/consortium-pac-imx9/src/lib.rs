#![no_std]

//! Generated register access and interrupt definitions for NXP i.MX 9.
//!
//! Choose exactly one chip feature, `mimx95` (default), `mimx93`, `mimx937` or `mimx952`.
//! Disable defaults before selecting another chip. i.MX 937 and 952 each have their own interrupt map and distinct register layouts for several blocks.
//!
//! **`mimx937` is best effort.** NXP has published no i.MX 937 reference manual, so
//! its interrupts and registers come from NXP's MCUX headers alone. Nothing has been
//! checked against a manual or run on silicon.
//!
//! **docs.rs shows i.MX 95 only.** For another chip, run
//! `cargo doc --no-deps --no-default-features` with its feature.
//!
//! [`peripherals`] contains register blocks, [`common`] the register accessors and
//! [`interrupts`] the selected interrupt map. Enable `rt` for vector integration.
//! Use `consortium-hal-imx9` for drivers that manage peripheral ownership.
//!
//! [Consortium guide](https://book.csti.dev/content/guide/runtime.html)

// Generated register code carries a single SAFETY contract per accessor and is
// not hand-edited; exempt it from the per-op unsafe lint discipline and from
// doc/style lints that the generator does not emit.
#![allow(
    clippy::derivable_impls,
    clippy::empty_docs,
    clippy::erasing_op,
    clippy::identity_op,
    clippy::missing_safety_doc,
    clippy::multiple_unsafe_ops_per_block,
    clippy::undocumented_unsafe_blocks,
    clippy::unnecessary_cast
)]

// Chip features select different generated interrupt tables and linker
// fragments, so they cannot be unified. Diagnosed here so the error names the
// mistake instead of surfacing as a duplicate `Interrupt` enum.
#[cfg(any(
    all(feature = "mimx93", feature = "mimx937"),
    all(feature = "mimx93", feature = "mimx95"),
    all(feature = "mimx93", feature = "mimx952"),
    all(feature = "mimx937", feature = "mimx95"),
    all(feature = "mimx937", feature = "mimx952"),
    all(feature = "mimx95", feature = "mimx952"),
))]
compile_error!(
    "chip features are mutually exclusive; enable exactly one of: `mimx93`, `mimx937`, \
     `mimx95`, `mimx952`. A dependency selecting a non-default chip must set \
     `default-features = false`."
);

pub mod common;
pub mod interrupts;
#[cfg(any(
    feature = "mimx93",
    feature = "mimx937",
    feature = "mimx95",
    feature = "mimx952"
))]
pub mod peripherals;
