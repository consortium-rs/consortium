//! A binding for another instance's line does not prove this one's.

use consortium_hal_imx9::i2c::{self, Config, I2c};
use consortium_hal_imx9::peripherals::{LPI2C1, LPI2C2};
use consortium_hal_imx9::{Peri, bind_interrupts};

bind_interrupts!(struct Irqs {
    LPI2C2 => i2c::InterruptHandler<LPI2C2>;
});

fn new(peri: Peri<'static, LPI2C1>) {
    let _ = I2c::new(peri, Irqs, 24_000_000, Config::default());
}

fn main() {
    let _ = new;
}
