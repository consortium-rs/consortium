// A stand-in chip HAL for the interrupt-binding tests, included at the root of
// each test crate. It has the shape the real chip HALs give the macros: a
// `pac::Interrupt` enum, generated singletons, an `interrupt::typelevel`
// module, and driver modules whose `lines!` declare their signals.
//
// LPI2C1/2 have lines of their own. LPSPI9/10 are steered sources that share
// the IRQSTEER output on line 227, like i.MX 952's LPSPI9. LPI2C3 has no
// `impl_signals!`, so it has no line on this core.

#[allow(dead_code)]
mod pac {
    #[allow(non_camel_case_types)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Interrupt {
        LPI2C1 = 23,
        LPI2C2 = 24,
        IRQSTEER_3 = 227,
    }
}

consortium_hal::peripherals!(LPI2C1, LPI2C2, LPI2C3, LPSPI9, LPSPI10);

#[allow(dead_code)]
mod interrupt {
    use core::sync::atomic::{AtomicU16, Ordering};

    use consortium_hal::interrupt::InterruptController;
    use consortium_hal::line::Irq;

    pub use crate::pac::Interrupt;

    /// The last line the stand-in controller was asked to enable.
    pub static ENABLED: AtomicU16 = AtomicU16::new(u16::MAX);

    /// A stand-in controller: it records enables and answers nothing else.
    pub struct Controller;

    // SAFETY: test-only; it touches no hardware.
    unsafe impl InterruptController for Controller {
        unsafe fn enable(irq: Irq) {
            ENABLED.store(irq.0, Ordering::Relaxed);
        }
        fn disable(_: Irq) {}
        fn is_enabled(irq: Irq) -> bool {
            ENABLED.load(Ordering::Relaxed) == irq.0
        }
        fn pend(_: Irq) {}
        fn unpend(_: Irq) {}
        fn is_pending(_: Irq) -> bool {
            false
        }
        unsafe fn set_priority(_: Irq, _: u8) {}
        fn priority(_: Irq) -> u8 {
            0
        }
    }

    pub mod typelevel {
        consortium_hal::typelevel_interrupts!(crate; LPI2C1, LPI2C2, IRQSTEER_3);
    }
}

/// A driver over one line per instance, counting its handler's calls.
#[allow(dead_code)]
mod i2c {
    use core::marker::PhantomData;
    use core::sync::atomic::{AtomicU32, Ordering};

    use consortium_hal::Peri;
    use consortium_hal::interrupt::typelevel::{Binding, Handler, InterruptSignal};
    use consortium_hal::line::Line;

    consortium_hal::lines! {
        /// Interrupt lines of the stand-in block.
        pub struct Lines {
            /// Its one line.
            irq,
        }
    }

    pub trait Instance: InterruptSignal<signal::irq> {
        /// Which `CALLS` slot this instance's handler counts in.
        const SLOT: usize;
    }

    pub static CALLS: [AtomicU32; 4] = [const { AtomicU32::new(0) }; 4];

    pub struct InterruptHandler<T>(PhantomData<T>);

    impl<T: Instance> Handler<T::Interrupt> for InterruptHandler<T> {
        unsafe fn on_interrupt() {
            CALLS[T::SLOT].fetch_add(1, Ordering::Relaxed);
        }
    }

    /// The shape of an async constructor: it needs the binding, and returns
    /// the line it would enable.
    pub fn new_async<T: Instance>(
        _peri: Peri<'_, T>,
        _irqs: impl Binding<T::Interrupt, InterruptHandler<T>>,
    ) -> Line {
        T::LINE
    }
}

/// The same driver shape for the steered instances.
#[allow(dead_code)]
mod spi {
    use core::marker::PhantomData;

    use consortium_hal::interrupt::typelevel::{Handler, InterruptSignal};

    consortium_hal::lines! {
        /// Interrupt lines of the stand-in SPI block.
        pub struct Lines {
            /// Its one line.
            irq,
        }
    }

    pub trait Instance: InterruptSignal<signal::irq> {
        const SLOT: usize;
    }

    pub struct InterruptHandler<T>(PhantomData<T>);

    impl<T: Instance> Handler<T::Interrupt> for InterruptHandler<T> {
        unsafe fn on_interrupt() {
            super::i2c::CALLS[T::SLOT].fetch_add(1, core::sync::atomic::Ordering::Relaxed);
        }
    }
}

#[allow(unused_imports)]
mod bindings {
    use consortium_hal::line::Line;

    consortium_hal::impl_signals!(crate, i2c, LPI2C1, { irq: Line::Nvic(23) => LPI2C1 });
    consortium_hal::impl_signals!(crate, i2c, LPI2C2, { irq: Line::Nvic(24) => LPI2C2 });
    consortium_hal::impl_signals!(crate, spi, LPSPI9, { irq: Line::steered(200, 3, 227) => IRQSTEER_3 });
    consortium_hal::impl_signals!(crate, spi, LPSPI10, { irq: Line::steered(201, 3, 227) => IRQSTEER_3 });

    impl crate::i2c::Instance for crate::peripherals::LPI2C1 {
        const SLOT: usize = 0;
    }
    impl crate::i2c::Instance for crate::peripherals::LPI2C2 {
        const SLOT: usize = 1;
    }
    impl crate::spi::Instance for crate::peripherals::LPSPI9 {
        const SLOT: usize = 2;
    }
    impl crate::spi::Instance for crate::peripherals::LPSPI10 {
        const SLOT: usize = 3;
    }
}
