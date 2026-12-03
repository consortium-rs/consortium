//! LPI2C1's handler is for its own line, so binding it to LPI2C2's vector is
//! an error.

include!("../../../support/mini_hal.rs");

consortium_hal::bind_interrupts!(crate; struct Irqs {
    LPI2C2 => i2c::InterruptHandler<peripherals::LPI2C1>;
});

fn main() {}
