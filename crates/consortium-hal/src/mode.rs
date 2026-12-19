//! Driver mode typestate.
//!
//! A driver built without an interrupt binding is `Driver<'d, Blocking>` and
//! has only its polling methods. One built with a binding is
//! `Driver<'d, Async>` and also has the `async` ones, so an async call on a
//! driver whose interrupt nobody forwards is a compile error.

mod sealed {
    pub trait Sealed {}
}

/// A driver mode: [`Blocking`] or [`Async`]. Sealed.
pub trait Mode: sealed::Sealed {}

/// Polling only: built with `new_blocking`, no interrupt binding.
#[derive(Debug)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Blocking {}

/// Interrupt-driven: built with `new` and a binding, so its async methods can
/// park on the driver's waker.
#[derive(Debug)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Async {}

impl sealed::Sealed for Blocking {}
impl sealed::Sealed for Async {}
impl Mode for Blocking {}
impl Mode for Async {}
