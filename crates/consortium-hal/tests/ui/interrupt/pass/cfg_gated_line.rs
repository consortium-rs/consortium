//! A `#[cfg]` on a line drops its vector and its binding together.

include!("../../../support/mini_hal.rs");

consortium_hal::bind_interrupts!(crate; struct Irqs {
    LPI2C1 => i2c::InterruptHandler<peripherals::LPI2C1>;
    #[cfg(any())]
    LPI2C2 => i2c::InterruptHandler<peripherals::LPI2C2>;
});

fn main() {
    // SAFETY: the only handle to LPI2C1 in this program.
    let _ = i2c::new_async(unsafe { peripherals::LPI2C1::steal() }, Irqs);
}
