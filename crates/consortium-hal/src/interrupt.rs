//! Typed interrupt bindings: a driver that needs an interrupt can demand proof
//! that the application forwards it.
//!
//! This is Embassy's `interrupt_mod!` / `bind_interrupts!` model, forked the way
//! [`peripherals!`](crate::peripherals) was. The traits live here once, and each
//! chip HAL's generated peripheral map declares one zero-sized type per
//! interrupt line with [`typelevel_interrupts!`](crate::typelevel_interrupts).
//! The fork exists for two reasons. Our PACs re-export their own `#[interrupt]`
//! attribute rather than `cortex_m_rt`'s. And on the i.MX 95/952 CM7 a source
//! can be an IRQSTEER input rather than a line, which Embassy has no notion of.
//!
//! # The pieces
//!
//! - [`typelevel::Interrupt`]: one type per NVIC line, carrying its number.
//! - [`typelevel::Handler<I>`]: a driver's interrupt entry for line `I`.
//! - [`typelevel::Binding<I, H>`]: proof that line `I`'s vector calls `H`. Only
//!   [`bind_interrupts!`](crate::bind_interrupts) implements it, alongside the
//!   vector it emits.
//! - [`typelevel::InterruptSignal<S>`]: which line signal `S` of a peripheral
//!   arrives on. The generated maps implement it for every signal that reaches
//!   this core, through [`impl_signals!`](crate::impl_signals). A steered source's
//!   line is its IRQSTEER output's.
//!
//! An async driver constructor takes `impl Binding<T::Interrupt, Handler<T>>`.
//! Forgetting to forward the interrupt then fails to compile, instead of leaving
//! an `.await` that never returns.
//!
//! # Several handlers on one line
//!
//! A line can carry several sources: every channel of an eDMA controller shares
//! its error line, and an IRQSTEER output carries up to 64 inputs.
//! `bind_interrupts!` accepts a list of handlers per line and calls each in
//! order, so every handler must ignore the flags it did not enable.

use cortex_m::interrupt::InterruptNumber;

use crate::nvic;

/// Type-level interrupt infrastructure.
///
/// Application code rarely names this module: [`bind_interrupts!`](crate::bind_interrupts)
/// does. Each chip HAL's `interrupt::typelevel` module re-exports it beside the
/// chip's own line types.
pub mod typelevel {
    use crate::PeripheralType;
    use crate::line::Line;
    use crate::nvic::{self, Irq};

    /// A type-level NVIC line.
    ///
    /// Implemented by the zero-sized types [`typelevel_interrupts!`](crate::typelevel_interrupts)
    /// declares, one per line in the chip PAC's interrupt table.
    ///
    /// # Safety
    ///
    /// [`IRQ`](Self::IRQ) must be the external interrupt number of the vector
    /// whose symbol is the implementing type's name, since
    /// [`bind_interrupts!`](crate::bind_interrupts) defines that symbol.
    pub unsafe trait Interrupt: 'static {
        /// The line's external interrupt number.
        const IRQ: Irq;

        /// Enable (unmask) the line.
        ///
        /// # Safety
        ///
        /// As for [`nvic::enable`]: the line's handler must be installed, and
        /// enabling it may break mask-based critical sections.
        #[inline]
        unsafe fn enable() {
            // SAFETY: forwarded to the caller.
            unsafe { nvic::enable(Self::IRQ) }
        }

        /// Disable (mask) the line.
        #[inline]
        fn disable() {
            nvic::disable(Self::IRQ);
        }

        /// Whether the line is enabled.
        #[inline]
        fn is_enabled() -> bool {
            nvic::is_enabled(Self::IRQ)
        }

        /// Set the line pending in software.
        #[inline]
        fn pend() {
            nvic::pend(Self::IRQ);
        }

        /// Clear the line's pending state.
        #[inline]
        fn unpend() {
            nvic::unpend(Self::IRQ);
        }

        /// Whether the line is pending.
        #[inline]
        fn is_pending() -> bool {
            nvic::is_pending(Self::IRQ)
        }

        /// Set the line's raw 8-bit priority (see [`nvic::set_priority`]).
        ///
        /// # Safety
        ///
        /// Changing priorities may break priority-based critical sections.
        #[inline]
        unsafe fn set_priority(priority: u8) {
            // SAFETY: forwarded to the caller.
            unsafe { nvic::set_priority(Self::IRQ, priority) }
        }

        /// The line's raw 8-bit priority.
        #[inline]
        fn priority() -> u8 {
            nvic::priority(Self::IRQ)
        }
    }

    /// A driver's handler for interrupt line `I`.
    ///
    /// Drivers implement this and require a [`Binding`] for it, so the compiler
    /// checks that the application's vector for `I` calls it.
    pub trait Handler<I: Interrupt> {
        /// The interrupt entry.
        ///
        /// # Safety
        ///
        /// Call this only from the vector of `I` when the handler's source
        /// may need servicing.
        unsafe fn on_interrupt();
    }

    /// Proof that the vector of line `I` calls handler `H`.
    ///
    /// Use [`bind_interrupts!`](crate::bind_interrupts), which implements this
    /// beside the vector it emits, rather than an `unsafe impl` of your own.
    ///
    /// # Safety
    ///
    /// The vector of `I` must call `H::on_interrupt()` every time `I` fires
    /// with the handler's source pending. A shared vector can either test the
    /// source before dispatch or let the handler check its own flags.
    #[diagnostic::on_unimplemented(
        message = "`{Self}` does not bind interrupt line `{I}` to `{H}`",
        label = "no `bind_interrupts!` entry for this line and handler",
        note = "add `<LINE> => <Handler>;` to the `bind_interrupts!` that defines `{Self}`, or use the generated `Irqs`, which binds every manifest-owned async driver",
        note = "the handler must match the driver: for example, a `BufferedUart` needs `uart::BufferedInterruptHandler`, the other async UART drivers `uart::InterruptHandler`"
    )]
    pub unsafe trait Binding<I: Interrupt, H: Handler<I>> {}

    /// The line a peripheral's interrupt signal `S` reaches this core on.
    ///
    /// `S` is one of the uninhabited markers a driver's
    /// [`lines!`](crate::lines) declaration emits in its `signal` module, such
    /// as `i2c::signal::irq`. The generated peripheral maps implement this,
    /// through [`impl_signals!`](crate::impl_signals), for each signal that
    /// reaches this core. A peripheral that does not implement it for `S` has no
    /// such line here, so no driver can bind it.
    ///
    /// # Safety
    ///
    /// [`LINE`](Self::LINE) must be the signal's line on this core, and
    /// `Self::Interrupt::IRQ` must be `LINE.cpu_line()`. `impl_signals!`
    /// checks the second at compile time.
    pub unsafe trait InterruptSignal<S>: PeripheralType {
        /// The NVIC line that delivers the signal: the source's own, or for a
        /// steered source the IRQSTEER output's.
        type Interrupt: Interrupt;
        /// How the signal reaches the core, as [`Line`] data.
        const LINE: Line;
    }
}

/// NVIC operations on a value-level interrupt, such as a variant of the chip
/// PAC's `Interrupt` enum: `interrupt::LPI2C1.set_priority(0x80)`.
///
/// Implemented for every [`InterruptNumber`]. These are the [`nvic`] helpers as
/// methods.
pub trait InterruptExt: InterruptNumber + Copy {
    /// Enable (unmask) the interrupt.
    ///
    /// # Safety
    ///
    /// As for [`nvic::enable`].
    #[inline]
    unsafe fn enable(self) {
        // SAFETY: forwarded to the caller.
        unsafe { nvic::enable(self) }
    }

    /// Disable (mask) the interrupt.
    #[inline]
    fn disable(self) {
        nvic::disable(self);
    }

    /// Whether the interrupt is enabled.
    #[inline]
    fn is_enabled(self) -> bool {
        nvic::is_enabled(self)
    }

    /// Set the interrupt pending in software.
    #[inline]
    fn pend(self) {
        nvic::pend(self);
    }

    /// Clear the interrupt's pending state.
    #[inline]
    fn unpend(self) {
        nvic::unpend(self);
    }

    /// Whether the interrupt is pending.
    #[inline]
    fn is_pending(self) -> bool {
        nvic::is_pending(self)
    }

    /// Set the raw 8-bit priority (see [`nvic::set_priority`]).
    ///
    /// # Safety
    ///
    /// Changing priorities may break priority-based critical sections.
    #[inline]
    unsafe fn set_priority(self, priority: u8) {
        // SAFETY: forwarded to the caller.
        unsafe { nvic::set_priority(self, priority) }
    }

    /// The raw 8-bit priority.
    #[inline]
    fn priority(self) -> u8 {
        nvic::priority(self)
    }
}

impl<T: InterruptNumber + Copy> InterruptExt for T {}

/// Declare a chip's type-level interrupts: one uninhabited type per line,
/// implementing [`typelevel::Interrupt`].
///
/// `scripts/pac/gen_peripherals.py` emits the invocation into each chip HAL's
/// `peripherals/<chip>.rs`, listing every line of the chip PAC's `Interrupt`
/// enum. The first argument is the HAL's `crate` token, which the expansion uses
/// to reach that enum as `crate::interrupt::Interrupt`, so the number of each
/// type is the PAC's own and cannot drift from it.
#[macro_export]
macro_rules! typelevel_interrupts {
    ($hal:tt; $($irq:ident),* $(,)?) => {
        $(
            #[doc = concat!("The `", stringify!($irq), "` line, as a type.")]
            #[allow(non_camel_case_types)]
            #[derive(Debug)]
            pub enum $irq {}

            // SAFETY: the number is the chip PAC's own variant of the same name,
            // and the vector table's symbol for it is that name.
            unsafe impl $crate::interrupt::typelevel::Interrupt for $irq {
                const IRQ: $crate::nvic::Irq =
                    $crate::nvic::Irq($hal::interrupt::Interrupt::$irq as u16);
            }
        )*
    };
}

/// Implement [`typelevel::InterruptSignal`] for each line of one generated
/// `impl_<driver>!` invocation.
///
/// Each driver's `impl_<driver>!` macro forwards its line list here as
/// `impl_signals!(crate, <module>, <INSTANCE>, { field: line => LINE_TYPE, ... })`.
/// `<module>` is the driver module that declared its `Lines` with
/// [`lines!`](crate::lines), so `crate::<module>::signal::<field>` is the signal
/// marker. `LINE_TYPE` is the line's type in `crate::interrupt::typelevel`: the
/// source's own line, or its IRQSTEER output's. A compile-time assertion checks
/// that type's number against the `Line` value beside it.
#[macro_export]
macro_rules! impl_signals {
    ($hal:tt, $module:ident, $instance:ident, { $($field:ident: $line:expr => $irq:ident),* $(,)? }) => {
        $(
            // SAFETY: `$line` is the signal's line as the generator read it from
            // the chip dump, and the assertion below ties `$irq` to it.
            unsafe impl $crate::interrupt::typelevel::InterruptSignal<$hal::$module::signal::$field>
                for $hal::peripherals::$instance
            {
                type Interrupt = $hal::interrupt::typelevel::$irq;
                const LINE: $crate::line::Line = $line;
            }

            const _: () = ::core::assert!(
                <$hal::interrupt::typelevel::$irq as $crate::interrupt::typelevel::Interrupt>::IRQ.0
                    == $crate::line::Line::cpu_line($line).0,
                concat!(
                    stringify!($instance), "'s `", stringify!($field), "` line is not `",
                    stringify!($irq), "` in the chip PAC's interrupt table",
                ),
            );
        )*
    };
}

/// Bind interrupt lines to driver handlers, and emit their vectors.
///
/// Each chip HAL wraps this as its own `bind_interrupts!`, which passes its
/// `$crate` first. Application code calls the HAL's:
///
/// ```rust,ignore
/// consortium_hal_imx9::bind_interrupts!(struct Irqs {
///     LPI2C1 => i2c::InterruptHandler<peripherals::LPI2C1>;
///     IRQSTEER_3 => spi::InterruptHandler<peripherals::LPSPI9>, dma::InterruptHandler<peripherals::EDMA5_3_CH0>;
/// });
/// ```
///
/// For each line it defines the vector symbol (`extern "C" fn LPI2C1()`), which
/// calls each listed handler in order, and implements
/// [`typelevel::Binding`] for the struct. Pass the struct (it is `Copy`) to every
/// async constructor whose line it binds. A line can be bound in one place only:
/// a second binding is a duplicate-symbol link error, as two `#[interrupt]`
/// functions are.
#[macro_export]
macro_rules! bind_interrupts {
    ($hal:tt; $(#[$attr:meta])* $vis:vis struct $name:ident {
        $(
            $(#[cfg($cond:meta)])?
            $irq:ident => $($handler:ty),+ $(,)?;
        )*
    }) => {
        $(#[$attr])*
        #[derive(Clone, Copy, Debug)]
        $vis struct $name;

        $(
            #[allow(non_snake_case)]
            #[unsafe(no_mangle)]
            $(#[cfg($cond)])?
            unsafe extern "C" fn $irq() {
                $(
                    // SAFETY: this is the vector of `$irq`, so it runs exactly
                    // when `$irq` fires.
                    unsafe {
                        <$handler as $crate::interrupt::typelevel::Handler<
                            $hal::interrupt::typelevel::$irq,
                        >>::on_interrupt();
                    }
                )+
            }

            $(#[cfg($cond)])?
            const _: () = {
                $(
                    // SAFETY: the vector just above calls this handler every
                    // time `$irq` fires.
                    unsafe impl $crate::interrupt::typelevel::Binding<
                        $hal::interrupt::typelevel::$irq,
                        $handler,
                    > for $name {}
                )+
            };
        )*
    };
}
