//! LPI2C3 has no line on this core, so it has no async constructor at all.

include!("../../../support/mini_hal.rs");

consortium_hal::bind_interrupts!(crate; struct Irqs {
    LPI2C1 => i2c::InterruptHandler<peripherals::LPI2C1>;
});

fn main() {
    // SAFETY: the only handle to LPI2C3 in this program.
    let _ = i2c::new_async(unsafe { peripherals::LPI2C3::steal() }, Irqs);
}
