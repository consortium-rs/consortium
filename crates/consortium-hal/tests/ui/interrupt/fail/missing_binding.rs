//! `Irqs` binds LPI2C2, so building an LPI2C1 driver with it is an error.

include!("../../../support/mini_hal.rs");

consortium_hal::bind_interrupts!(crate; struct Irqs {
    LPI2C2 => i2c::InterruptHandler<peripherals::LPI2C2>;
});

fn main() {
    // SAFETY: the only handle to LPI2C1 in this program.
    let _ = i2c::new_async(unsafe { peripherals::LPI2C1::steal() }, Irqs);
}
