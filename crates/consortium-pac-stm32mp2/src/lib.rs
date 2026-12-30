#![no_std]

//! Generated register access and interrupt definitions for STM32MP2.
//!
//! Choose exactly one chip feature, `stm32mp257` (default) or `stm32mp21`.
//! Disable defaults before selecting another chip. MP23 and MP25 use `stm32mp257`. The PAC interrupt table covers the M33. Supply CM0+ vectors separately.
//!
//! **docs.rs shows STM32MP25 only.** For STM32MP21, run
//! `cargo doc --no-deps --no-default-features` with the `stm32mp21` feature.
//!
//! [`peripherals`] contains register blocks, [`common`] the register accessors and
//! [`interrupts`] the selected interrupt map. Enable `rt` for vector integration.
//! Use `consortium-hal-stm32mp2` for drivers that manage peripheral ownership.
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

pub mod common;
pub mod interrupts;
#[cfg(any(feature = "stm32mp21", feature = "stm32mp257"))]
pub mod peripherals;
